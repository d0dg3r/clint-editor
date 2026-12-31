//! Turns an agent's change into an `Edit`, and into a sentence the window can show.
//! Setting a comment or asking for recognition waits for consent, like every other change.
//! The agent cannot start the microphone.

use crate::messages;
use crate::transport::clock;
use editor::{
    AspectRatio, Borders, ClipId, Corner, Edge, Edit, Effect, Item, Layout, Levels, OverlayId,
    Place, SoundId, Speed, Text, TextId, TextStyle, TitleCard, Transition, TransitionKind,
};
use rmcp::schemars::JsonSchema;
use rust_i18n::t;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

/// What an agent asks to change. Fields that a kind does not need may be left out.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct ChangeRequest {
    /// What to do, such as `add_text`, `delete`, `duplicate` or `split`. `copy` takes
    /// `item`, `id` and `at_ms`: a new copy of that clip behind the one shown then, of
    /// anything else from then on. `copy`, `duplicate` and `move_clip` take `items`
    /// instead, to act on several clips at once.
    pub kind: String,
    pub path: Option<String>,
    pub at_ms: Option<u64>,
    pub to_ms: Option<u64>,
    pub length_ms: Option<u64>,
    pub words: Option<String>,
    pub clip: Option<u64>,
    pub text: Option<u64>,
    pub sound: Option<u64>,
    pub overlay: Option<u64>,
    pub item: Option<String>,
    pub id: Option<u64>,
    /// For `delete`: several things at once, instead of `item` and `id`. For `copy`,
    /// `duplicate` and `move_clip`: several clips, which keep their order; what is
    /// attached to them may be named as well. `index` of `move_clip` is the one the first
    /// of them has afterwards.
    pub items: Option<Vec<Named>>,
    pub edge: Option<String>,
    pub index: Option<usize>,
    pub pinned: Option<bool>,
    pub volume: Option<u32>,
    pub effect: Option<String>,
    pub brightness: Option<i8>,
    pub contrast: Option<i8>,
    pub saturation: Option<i8>,
    pub speed: Option<String>,
    pub ratio: Option<String>,
    pub borders: Option<String>,
    pub transition: Option<String>,
    pub style: Option<String>,
    pub background: Option<[u8; 3]>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub opacity: Option<u32>,
    pub fade_in_ms: Option<u64>,
    pub fade_out_ms: Option<u64>,
    pub scale: Option<f32>,
    pub size: Option<f32>,
    pub position_x: Option<f32>,
    pub position_y: Option<f32>,
    pub corner: Option<String>,
}

/// One thing in the film, such as `clip` 3.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct Named {
    pub item: String,
    pub id: u64,
}

/// The edit this request names, and the sentence the person sees before answering.
pub fn asked(
    request: &ChangeRequest,
    layout: &Layout,
    playhead: Duration,
) -> Result<(Edit, String), String> {
    let edit = edit_of(request, layout, playhead)?;
    let consent = consent_of(request, &edit, playhead);
    Ok((edit, consent))
}

/// The edit this request names, if the film can name everything it needs.
pub fn edit_of(
    request: &ChangeRequest,
    layout: &Layout,
    playhead: Duration,
) -> Result<Edit, String> {
    match request.kind.as_str() {
        "add_comment" => Ok(Edit::AddComment {
            path: path(request)?,
            at: playhead,
        }),
        "recognise_comment" | "recognize_comment" => Ok(Edit::RecogniseComment {
            sound: sound_id(layout, need(request.sound, "sound")?)?,
        }),
        "record" | "record_comment" | "start_recording" | "start_microphone" | "microphone" => {
            Err(t!("mcp_change_unknown").into_owned())
        }
        "add_media" => Ok(Edit::AddMedia(path(request)?)),
        "insert_media" => Ok(Edit::InsertMedia {
            path: path(request)?,
            playhead: at(request)?,
        }),
        "add_sound" => Ok(Edit::AddSound {
            path: path(request)?,
            at: at(request)?,
        }),
        "insert_title_card" => Ok(Edit::InsertTitleCard {
            playhead: at(request)?,
            card: title_card(request, TitleCard::default()),
        }),
        "set_title_card" => {
            let clip = clip_id(layout, need(request.clip, "clip")?)?;
            let current = match &layout.clip(clip).ok_or_else(gone)?.kind {
                editor::ClipKind::TitleCard(card) => card.clone(),
                _ => return Err(gone()),
            };
            Ok(Edit::SetTitleCard {
                clip,
                card: title_card(request, current),
            })
        }
        "add_text" => Ok(Edit::AddText {
            at: at(request)?,
            text: Text {
                words: request.words.clone().unwrap_or_default(),
                style: text_style(request.style.as_deref())?,
                ..Text::default()
            },
        }),
        "set_text" => {
            let id = text_id(layout, need(request.text, "text")?)?;
            let mut to = layout.text(id).ok_or_else(gone)?.text.clone();
            if let Some(words) = &request.words {
                to.words = words.clone();
            }
            if request.style.is_some() {
                to.style = text_style(request.style.as_deref())?;
            }
            if let Some(length) = request.length_ms {
                to.length = millis(length);
            }
            if let Some(opacity) = request.opacity {
                to.opacity = opacity;
            }
            if let Some(fade) = request.fade_in_ms {
                to.fade_in = millis(fade);
            }
            if let Some(fade) = request.fade_out_ms {
                to.fade_out = millis(fade);
            }
            if let Some(scale) = request.scale {
                to.scale = scale;
            }
            if request.position_x.is_some() || request.position_y.is_some() {
                let current = to.position.unwrap_or([0.5, 0.5]);
                to.position = Some([
                    request.position_x.unwrap_or(current[0]),
                    request.position_y.unwrap_or(current[1]),
                ]);
            }
            Ok(Edit::SetText { text: id, to })
        }
        "move_text" => Ok(Edit::MoveText {
            text: text_id(layout, need(request.text, "text")?)?,
            to: to_time(request)?,
        }),
        "add_overlay" => Ok(Edit::AddOverlay {
            path: path(request)?,
            at: at(request)?,
        }),
        "set_overlay" => {
            let id = overlay_id(layout, need(request.overlay, "overlay")?)?;
            let mut to = layout.overlay(id).ok_or_else(gone)?.settings.clone();
            if let Some(length) = request.length_ms {
                to.length = millis(length);
            }
            if let Some(volume) = request.volume {
                to.volume = volume;
            }
            if let Some(opacity) = request.opacity {
                to.opacity = opacity;
            }
            if let Some(fade) = request.fade_in_ms {
                to.fade_in = millis(fade);
            }
            if let Some(fade) = request.fade_out_ms {
                to.fade_out = millis(fade);
            }
            if let Some(size) = request.size {
                to.size = size;
            }
            if let Some(corner) = request.corner.as_deref() {
                to.place = Place::Corner(corner_of(corner)?);
            } else if request.position_x.is_some() || request.position_y.is_some() {
                let current = match to.place {
                    Place::Middle(at) => at,
                    Place::Corner(_) => [0.5, 0.5],
                };
                to.place = Place::Middle([
                    request.position_x.unwrap_or(current[0]),
                    request.position_y.unwrap_or(current[1]),
                ]);
            }
            Ok(Edit::SetOverlay { overlay: id, to })
        }
        "move_overlay" => Ok(Edit::MoveOverlay {
            overlay: overlay_id(layout, need(request.overlay, "overlay")?)?,
            to: to_time(request)?,
        }),
        "raise_overlay" => Ok(Edit::RaiseOverlay {
            overlay: overlay_id(layout, need(request.overlay, "overlay")?)?,
        }),
        "lower_overlay" => Ok(Edit::LowerOverlay {
            overlay: overlay_id(layout, need(request.overlay, "overlay")?)?,
        }),
        "delete" => match &request.items {
            None => Ok(Edit::Delete(item(layout, request)?)),
            Some(items) if items.is_empty() => {
                Err(t!("mcp_change_missing", name = "items").into_owned())
            }
            Some(items) => {
                let items = items
                    .iter()
                    .map(|named| named_item(layout, Some(&named.item), named.id));
                Ok(Edit::DeleteSeveral(items.collect::<Result<_, _>>()?))
            }
        },
        "trim" => Ok(Edit::Trim {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
            edge: edge(request)?,
            to: to_time(request)?,
        }),
        "split" => Ok(Edit::Split { at: at(request)? }),
        "copy" => {
            let item = match &request.items {
                None => item(layout, request)?,
                Some(items) => match clips_named(layout, items, "only_clips_together")?[..] {
                    [clip] => Item::Clip(clip),
                    ref clips => {
                        return Ok(Edit::CopySeveralTo {
                            clips: clips.to_vec(),
                            at: at(request)?,
                        });
                    }
                },
            };
            match item {
                Item::Transition(_) => Err(t!("mcp_change_unknown").into_owned()),
                item => Ok(Edit::CopyTo {
                    item,
                    at: at(request)?,
                }),
            }
        }
        "duplicate" => Ok(match &request.items {
            None => Edit::Duplicate {
                clip: clip_id(layout, need(request.clip, "clip")?)?,
            },
            Some(items) => match clips_named(layout, items, "only_clips_together")?[..] {
                [clip] => Edit::Duplicate { clip },
                ref clips => Edit::DuplicateSeveral(clips.to_vec()),
            },
        }),
        "move_clip" => {
            let clips = match &request.items {
                None => vec![clip_id(layout, need(request.clip, "clip")?)?],
                Some(items) => clips_named(layout, items, "move_only_clips")?,
            };
            let to = need(request.index, "index")?;
            Ok(match clips[..] {
                [clip] => Edit::MoveClip { clip, to },
                _ => Edit::MoveSeveral { clips, to },
            })
        }
        "set_levels" => Ok(Edit::SetLevels {
            item: item(layout, request)?,
            levels: Levels {
                volume: request.volume.unwrap_or(100),
                ..Levels::default()
            },
        }),
        "set_effect" => Ok(Edit::SetEffect {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
            effect: match request.effect.as_deref() {
                None | Some("") | Some("none") => None,
                Some(name) => Some(effect(name)?),
            },
        }),
        "set_adjustments" => {
            let clip = clip_id(layout, need(request.clip, "clip")?)?;
            let mut adjustments = layout.clip(clip).ok_or_else(gone)?.look.adjustments;
            if let Some(value) = request.brightness {
                adjustments.brightness = value;
            }
            if let Some(value) = request.contrast {
                adjustments.contrast = value;
            }
            if let Some(value) = request.saturation {
                adjustments.saturation = value;
            }
            Ok(Edit::SetAdjustments { clip, adjustments })
        }
        "set_length" => Ok(Edit::SetLength {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
            length: need(request.length_ms, "length_ms").map(millis)?,
        }),
        "set_aspect_ratio" => Ok(Edit::SetAspectRatio(ratio(
            request.ratio.as_deref().unwrap_or(""),
        )?)),
        "set_borders" => Ok(Edit::SetBorders {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
            borders: borders(request.borders.as_deref().unwrap_or(""))?,
        }),
        "rotate" => Ok(Edit::Rotate {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
        }),
        "set_speed" => Ok(Edit::SetSpeed {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
            speed: speed(request.speed.as_deref().unwrap_or(""))?,
        }),
        "set_transition" => {
            let clip = clip_id(layout, need(request.clip, "clip")?)?;
            let transition = match request.transition.as_deref() {
                None | Some("") | Some("none") => None,
                Some(name) => Some(Transition {
                    kind: transition_kind(name)?,
                    length: request
                        .length_ms
                        .map(millis)
                        .unwrap_or(Transition::default().length),
                }),
            };
            Ok(Edit::SetTransition { clip, transition })
        }
        "set_transition_kind" => Ok(Edit::SetTransitionKind {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
            kind: transition_kind(request.transition.as_deref().unwrap_or(""))?,
        }),
        "pin_sound" => Ok(Edit::PinSound {
            sound: sound_id(layout, need(request.sound, "sound")?)?,
            pinned: need(request.pinned, "pinned")?,
        }),
        "move_sound" => Ok(Edit::MoveSound {
            sound: sound_id(layout, need(request.sound, "sound")?)?,
            to: to_time(request)?,
        }),
        "trim_sound" => Ok(Edit::TrimSound {
            sound: sound_id(layout, need(request.sound, "sound")?)?,
            edge: edge(request)?,
            to: to_time(request)?,
        }),
        "relocate" => Ok(Edit::Relocate {
            from: PathBuf::from(need(request.from.clone(), "from")?),
            to: PathBuf::from(need(request.to.clone(), "to")?),
        }),
        _ => Err(t!("mcp_change_unknown").into_owned()),
    }
}

/// What the window shows before the person accepts or refuses.
pub fn describe(edit: &Edit) -> String {
    match edit {
        Edit::AddMedia(path) => t!("mcp_want_add_media", file = messages::file_name(path)),
        Edit::InsertMedia { path, playhead } => t!(
            "mcp_want_insert_media",
            file = messages::file_name(path),
            time = clock(*playhead)
        ),
        Edit::AddSound { path, at } => t!(
            "mcp_want_add_sound",
            file = messages::file_name(path),
            time = clock(*at)
        ),
        Edit::AddComment { path, at } => t!(
            "mcp_want_add_comment",
            file = messages::file_name(path),
            time = clock(*at)
        ),
        Edit::RecogniseComment { .. } => t!("mcp_want_recognise_comment"),
        Edit::InsertTitleCard { card, .. } => {
            t!("mcp_want_title_card", words = card.text.clone())
        }
        Edit::SetTitleCard { card, .. } => {
            t!("mcp_want_set_title_card", words = card.text.clone())
        }
        Edit::AddText { at, text } => t!(
            "mcp_want_add_text",
            words = text.words.clone(),
            time = clock(*at)
        ),
        Edit::SetText { to, .. } => t!("mcp_want_set_text", words = to.words.clone()),
        Edit::MoveText { to, .. } => t!("mcp_want_move_text", time = clock(*to)),
        Edit::AddOverlay { path, at } => t!(
            "mcp_want_add_overlay",
            file = messages::file_name(path),
            time = clock(*at)
        ),
        Edit::SetOverlay { .. } => t!("mcp_want_set_overlay"),
        Edit::MoveOverlay { to, .. } => t!("mcp_want_move_overlay", time = clock(*to)),
        Edit::RaiseOverlay { .. } => t!("mcp_want_raise_overlay"),
        Edit::LowerOverlay { .. } => t!("mcp_want_lower_overlay"),
        Edit::Delete(item) => t!("mcp_want_delete", what = item_name(*item)),
        Edit::DeleteSeveral(items) => {
            let count = items.iter().collect::<HashSet<_>>().len();
            t!("mcp_want_delete_several", count = count)
        }
        Edit::Trim { .. } => t!("mcp_want_trim"),
        Edit::Split { at } => t!("mcp_want_split", time = clock(*at)),
        Edit::Duplicate { .. } => t!("mcp_want_duplicate"),
        Edit::DuplicateSeveral(clips) => {
            t!("mcp_want_duplicate_clips", count = named_once(clips))
        }
        Edit::Paste { at } => t!("mcp_want_paste", time = clock(*at)),
        Edit::CopySeveralTo { clips, at } => t!(
            "mcp_want_copy_clips",
            count = named_once(clips),
            time = clock(*at)
        ),
        Edit::CopyTo {
            item: Item::Clip(_),
            at,
        } => t!("mcp_want_copy_clip", time = clock(*at)),
        Edit::CopyTo { item, at } => {
            t!("mcp_want_copy", what = item_name(*item), time = clock(*at))
        }
        Edit::MoveClip { .. } => t!("mcp_want_move_clip"),
        Edit::MoveSeveral { clips, .. } => t!("mcp_want_move_clips", count = named_once(clips)),
        Edit::SetLevels { .. } => t!("mcp_want_levels"),
        Edit::SetEffect { .. } => t!("mcp_want_effect"),
        Edit::SetAdjustments { .. } => t!("mcp_want_adjustments"),
        Edit::SetLength { .. } => t!("mcp_want_set_length"),
        Edit::SetAspectRatio(_) => t!("mcp_want_aspect"),
        Edit::SetBorders { .. } => t!("mcp_want_borders"),
        Edit::Rotate { .. } => t!("mcp_want_rotate"),
        Edit::SetSpeed { .. } => t!("mcp_want_speed"),
        Edit::SetTransition { .. } | Edit::SetTransitionKind { .. } => t!("mcp_want_transition"),
        Edit::PinSound { pinned: true, .. } => t!("mcp_want_pin"),
        Edit::PinSound { pinned: false, .. } => t!("mcp_want_unpin"),
        Edit::MoveSound { to, .. } => t!("mcp_want_move_sound", time = clock(*to)),
        Edit::TrimSound { .. } => t!("mcp_want_trim_sound"),
        Edit::Relocate { from, .. } => t!("mcp_want_relocate", file = messages::file_name(from)),
    }
    .into_owned()
}

fn consent_of(request: &ChangeRequest, edit: &Edit, playhead: Duration) -> String {
    if let Edit::AddComment { path, at } = edit {
        let named_elsewhere = request
            .at_ms
            .is_some_and(|ms| Duration::from_millis(ms) != playhead);
        if named_elsewhere {
            return t!(
                "mcp_want_add_comment_at_playhead",
                file = messages::file_name(path),
                time = clock(*at)
            )
            .into_owned();
        }
    }
    describe(edit)
}

fn named_once(clips: &[ClipId]) -> usize {
    clips.iter().collect::<HashSet<_>>().len()
}

fn item_name(item: Item) -> String {
    match item {
        Item::Clip(_) => t!("mcp_item_clip"),
        Item::Text(_) => t!("mcp_item_text"),
        Item::Sound(_) => t!("mcp_item_sound"),
        Item::Overlay(_) => t!("mcp_item_overlay"),
        Item::Transition(_) => t!("mcp_item_transition"),
    }
    .into_owned()
}

fn path(request: &ChangeRequest) -> Result<PathBuf, String> {
    Ok(PathBuf::from(need(request.path.clone(), "path")?))
}

fn at(request: &ChangeRequest) -> Result<Duration, String> {
    Ok(millis(need(request.at_ms, "at_ms")?))
}

fn to_time(request: &ChangeRequest) -> Result<Duration, String> {
    Ok(millis(need(request.to_ms, "to_ms")?))
}

fn millis(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn need<T>(value: Option<T>, name: &str) -> Result<T, String> {
    value.ok_or_else(|| t!("mcp_change_missing", name = name).into_owned())
}

fn gone() -> String {
    t!("error_gone").into_owned()
}

fn clip_id(layout: &Layout, number: u64) -> Result<ClipId, String> {
    layout
        .clips
        .iter()
        .find(|clip| clip.id.number() == number)
        .map(|clip| clip.id)
        .ok_or_else(gone)
}

fn text_id(layout: &Layout, number: u64) -> Result<TextId, String> {
    layout
        .texts
        .iter()
        .find(|text| text.id.number() == number)
        .map(|text| text.id)
        .ok_or_else(gone)
}

fn sound_id(layout: &Layout, number: u64) -> Result<SoundId, String> {
    layout
        .sounds
        .iter()
        .find(|sound| sound.id.number() == number)
        .map(|sound| sound.id)
        .ok_or_else(gone)
}

fn overlay_id(layout: &Layout, number: u64) -> Result<OverlayId, String> {
    layout
        .overlays
        .iter()
        .find(|overlay| overlay.id.number() == number)
        .map(|overlay| overlay.id)
        .ok_or_else(gone)
}

/// The clips that `items` stand for. `refusal` says why nothing is done if they hold
/// anything else.
fn clips_named(layout: &Layout, items: &[Named], refusal: &str) -> Result<Vec<ClipId>, String> {
    if items.is_empty() {
        return Err(t!("mcp_change_missing", name = "items").into_owned());
    }
    let items = items
        .iter()
        .map(|named| named_item(layout, Some(&named.item), named.id))
        .collect::<Result<Vec<_>, _>>()?;
    let clips = layout.clips_carrying(&items);
    clips.ok_or_else(|| t!(refusal).into_owned())
}

fn item(layout: &Layout, request: &ChangeRequest) -> Result<Item, String> {
    let id = need(request.id, "id")?;
    named_item(layout, request.item.as_deref(), id)
}

fn named_item(layout: &Layout, kind: Option<&str>, id: u64) -> Result<Item, String> {
    match kind {
        Some("clip") => Ok(Item::Clip(clip_id(layout, id)?)),
        Some("text") => Ok(Item::Text(text_id(layout, id)?)),
        Some("sound") => Ok(Item::Sound(sound_id(layout, id)?)),
        Some("overlay") => Ok(Item::Overlay(overlay_id(layout, id)?)),
        Some("transition") => Ok(Item::Transition(clip_id(layout, id)?)),
        _ => Err(t!("mcp_change_missing", name = "item").into_owned()),
    }
}

fn edge(request: &ChangeRequest) -> Result<Edge, String> {
    match request.edge.as_deref() {
        Some("start") => Ok(Edge::Start),
        Some("end") => Ok(Edge::End),
        _ => Err(t!("mcp_change_missing", name = "edge").into_owned()),
    }
}

fn corner_of(name: &str) -> Result<Corner, String> {
    match name {
        "top_left" => Ok(Corner::TopLeft),
        "top_right" => Ok(Corner::TopRight),
        "bottom_left" => Ok(Corner::BottomLeft),
        "bottom_right" => Ok(Corner::BottomRight),
        _ => Err(t!("mcp_unknown_corner").into_owned()),
    }
}

fn title_card(request: &ChangeRequest, mut card: TitleCard) -> TitleCard {
    if let Some(words) = &request.words {
        card.text = words.clone();
    }
    if request.style.is_some()
        && let Ok(style) = text_style(request.style.as_deref())
    {
        card.style = style;
    }
    if let Some(background) = request.background {
        card.background = background;
    }
    card
}

fn text_style(name: Option<&str>) -> Result<TextStyle, String> {
    match name {
        None => Ok(TextStyle::default()),
        Some("plain") => Ok(TextStyle::Plain),
        Some("box") => Ok(TextStyle::Box),
        Some("lower_third") => Ok(TextStyle::LowerThird),
        Some("big") => Ok(TextStyle::Big),
        Some(_) => Err(t!("mcp_unknown_style").into_owned()),
    }
}

fn effect(name: &str) -> Result<Effect, String> {
    match name {
        "black_and_white" => Ok(Effect::BlackAndWhite),
        "sepia" => Ok(Effect::Sepia),
        "warm" => Ok(Effect::Warm),
        "cool" => Ok(Effect::Cool),
        "vivid" => Ok(Effect::Vivid),
        "faded" => Ok(Effect::Faded),
        "film_noir" => Ok(Effect::FilmNoir),
        "old_film" => Ok(Effect::OldFilm),
        "soft" => Ok(Effect::Soft),
        "dream" => Ok(Effect::Dream),
        _ => Err(t!("mcp_unknown_effect").into_owned()),
    }
}

fn speed(name: &str) -> Result<Speed, String> {
    match name {
        "half" => Ok(Speed::Half),
        "normal" => Ok(Speed::Normal),
        "one_and_half" => Ok(Speed::OneAndHalf),
        "double" => Ok(Speed::Double),
        "quadruple" => Ok(Speed::Quadruple),
        _ => Err(t!("mcp_unknown_speed").into_owned()),
    }
}

fn ratio(name: &str) -> Result<AspectRatio, String> {
    match name {
        "wide" => Ok(AspectRatio::Wide),
        "standard" => Ok(AspectRatio::Standard),
        "square" => Ok(AspectRatio::Square),
        "tall" => Ok(AspectRatio::Tall),
        _ => Err(t!("mcp_unknown_ratio").into_owned()),
    }
}

fn borders(name: &str) -> Result<Borders, String> {
    match name {
        "blur" => Ok(Borders::Blur),
        "crop" => Ok(Borders::Crop),
        "black" => Ok(Borders::Black),
        _ => Err(t!("mcp_unknown_borders").into_owned()),
    }
}

fn transition_kind(name: &str) -> Result<TransitionKind, String> {
    match name {
        "fade" => Ok(TransitionKind::Fade),
        "through_black" => Ok(TransitionKind::ThroughBlack),
        "wipe" => Ok(TransitionKind::Wipe),
        "slide_in" => Ok(TransitionKind::SlideIn),
        "push" => Ok(TransitionKind::Push),
        "circle" => Ok(TransitionKind::Circle),
        "zoom" => Ok(TransitionKind::Zoom),
        "blur" => Ok(TransitionKind::Blur),
        _ => Err(t!("mcp_unknown_transition").into_owned()),
    }
}
