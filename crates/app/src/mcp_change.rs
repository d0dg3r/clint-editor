//! Turns an agent's change into an `Edit`, and into a sentence the window can show.
//! Setting a comment or asking for recognition waits for consent, like every other change.
//! The agent cannot start the microphone.

use crate::messages;
use crate::transport::clock;
use editor::{
    Animation, AspectRatio, Background, Borders, ClipId, Colours, Corner, Edge, Edit, Editor,
    Effect, Item, Layout, Levels, Movement, OverlayId, Place, ShownPart, SoundId, Speed, Text,
    TextFont, TextId, TextStyle, TitleCard, Transition, TransitionKind,
};
use rmcp::schemars::JsonSchema;
use rust_i18n::t;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::Hash;
use std::path::PathBuf;
use std::time::Duration;

/// What an agent asks to change. Fields that a kind does not need may be left out.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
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
    /// The font of a text or title card: `neutral`, `serif`, `handwriting`, `poster`,
    /// `rounded` or `typewriter`. A `style` keeps the chosen font.
    pub font: Option<String>,
    /// How a text or the words of a title card appear and leave: none, rise, typewriter or pop.
    pub animation: Option<String>,
    /// Red, green, blue behind the words of a title card.
    pub background: Option<[u8; 3]>,
    /// For `set_shown_part`: left, top, width and height of the part of the picture that
    /// is shown, as shares from 0 to 1, before the clip is rotated. Left out, the whole
    /// picture is shown again.
    pub part: Option<[f32; 4]>,
    /// For `set_movement`: `none`, `zoom_in`, `zoom_out`, `left` or `right`.
    pub movement: Option<String>,
    /// Red, green, blue of the words of a text or title card. A `style` in the same
    /// request gives the style's own colours first.
    pub text_colour: Option<[u8; 3]>,
    /// The box behind those words: red, green, blue, or `none` for no box.
    pub text_background: Option<TextBackground>,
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

/// A colour, or the word `none`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(untagged)]
pub enum TextBackground {
    Colour([u8; 3]),
    Named(String),
}

/// One thing in the film, such as `clip` 3.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct Named {
    pub item: String,
    pub id: u64,
}

/// The edit this request names, and the sentence the person sees before answering.
pub fn asked(
    request: &ChangeRequest,
    editor: &mut Editor,
    playhead: Duration,
) -> Result<(Edit, String), String> {
    let layout = &editor.layout();
    let edit = edit_of(request, layout, playhead)?;
    let consent = consent_of(request, &edit, layout, playhead);
    // What would fail is refused now, with the reason, and the person is not asked.
    editor
        .check(&edit)
        .map_err(|error| messages::edit(&error))?;
    Ok((edit, consent))
}

/// The edit this request names, if the film can name everything it needs.
pub fn edit_of(
    request: &ChangeRequest,
    layout: &Layout,
    playhead: Duration,
) -> Result<Edit, String> {
    only_what_belongs(request)?;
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
            card: title_card(request, TitleCard::default())?,
        }),
        "set_title_card" => {
            let clip = clip_id(layout, need(request.clip, "clip")?)?;
            let current = match &layout.clip(clip).ok_or_else(gone)?.kind {
                editor::ClipKind::TitleCard(card) => card.clone(),
                _ => return Err(gone()),
            };
            Ok(Edit::SetTitleCard {
                clip,
                card: title_card(request, current)?,
            })
        }
        "add_text" => {
            let mut text = Text {
                words: request.words.clone().unwrap_or_default(),
                style: text_style(request.style.as_deref())?,
                animation: match request.animation.as_deref() {
                    Some(name) => animation(name)?,
                    None => Animation::None,
                },
                ..Text::default()
            };
            colour(request, &mut text.colours)?;
            font(request, &mut text.font)?;
            Ok(Edit::AddText {
                at: at(request)?,
                text,
            })
        }
        "set_text" => {
            let id = text_id(layout, need(request.text, "text")?)?;
            let mut to = layout.text(id).ok_or_else(gone)?.text.clone();
            if let Some(words) = &request.words {
                to.words = words.clone();
            }
            if request.style.is_some() {
                to.restyle(text_style(request.style.as_deref())?);
            }
            colour(request, &mut to.colours)?;
            font(request, &mut to.font)?;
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
            if let Some(name) = request.animation.as_deref() {
                to.animation = animation(name)?;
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
        "delete" => Ok(Edit::Delete(match &request.items {
            None => vec![item(layout, request)?],
            Some(items) => named_items(layout, items)?,
        })),
        "trim" => Ok(Edit::Trim {
            clip: clip_id(layout, need(request.clip, "clip")?)?,
            edge: edge(request)?,
            to: to_time(request)?,
        }),
        "split" => Ok(Edit::Split { at: at(request)? }),
        "copy" => {
            let items = match &request.items {
                None => vec![item(layout, request)?],
                Some(items) => clips_named(layout, items)?
                    .ok_or_else(|| t!("only_clips_together").into_owned())?
                    .into_iter()
                    .map(Item::Clip)
                    .collect(),
            };
            match items[..] {
                [Item::Transition(_)] => Err(t!("mcp_change_unknown").into_owned()),
                _ => Ok(Edit::CopyTo {
                    items,
                    at: at(request)?,
                }),
            }
        }
        "duplicate" => Ok(Edit::Duplicate {
            clips: match &request.items {
                None => vec![clip_id(layout, need(request.clip, "clip")?)?],
                Some(items) => clips_named(layout, items)?
                    .ok_or_else(|| t!("only_clips_together").into_owned())?,
            },
        }),
        "move_clip" => {
            let clips = match &request.items {
                None => vec![clip_id(layout, need(request.clip, "clip")?)?],
                Some(items) => {
                    clips_named(layout, items)?.ok_or_else(|| t!("move_only_clips").into_owned())?
                }
            };
            let to = need(request.index, "index")?;
            Ok(Edit::MoveClips { clips, to })
        }
        "set_levels" => {
            let item = item(layout, request)?;
            let current = match item {
                Item::Clip(id) => layout.clip(id).map(|clip| clip.levels),
                Item::Sound(id) => layout.sound(id).map(|sound| sound.levels),
                _ => None,
            };
            Ok(Edit::SetLevels {
                item,
                levels: Levels {
                    volume: request.volume.unwrap_or(100),
                    ..current.unwrap_or_default()
                },
            })
        }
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
        "set_shown_part" => {
            let clip = clip_id(layout, need(request.clip, "clip")?)?;
            if layout.clip(clip).ok_or_else(gone)?.source().is_none() {
                return Err(t!("mcp_title_card_whole").into_owned());
            }
            let part = request.part.map_or(ShownPart::WHOLE, ShownPart::new);
            Ok(Edit::SetShownPart { clip, part })
        }
        "set_movement" => {
            let clip = clip_id(layout, need(request.clip, "clip")?)?;
            let kind = &layout.clip(clip).ok_or_else(gone)?.kind;
            if !matches!(kind, editor::ClipKind::Photo { .. }) {
                return Err(t!("mcp_only_photos_move").into_owned());
            }
            let movement = movement(request.movement.as_deref().unwrap_or(""))?;
            Ok(Edit::SetMovement { clip, movement })
        }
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

/// The fields a kind of change takes, `None` for a kind that is not offered.
fn fields_of(kind: &str) -> Option<&'static [&'static str]> {
    const TITLE_CARD: &[&str] = &[
        "at_ms",
        "clip",
        "words",
        "style",
        "background",
        "text_colour",
        "text_background",
        "font",
        "animation",
    ];
    Some(match kind {
        "add_comment" | "insert_media" | "add_sound" | "add_overlay" => &["path", "at_ms"],
        "add_media" => &["path"],
        "recognise_comment" | "recognize_comment" => &["sound"],
        // All but the first: a new card has no number yet.
        "insert_title_card" => &[
            "at_ms",
            "words",
            "style",
            "background",
            "text_colour",
            "text_background",
            "font",
            "animation",
        ],
        // All but the first: a card is where it is.
        "set_title_card" => TITLE_CARD.split_at(1).1,
        "add_text" => &[
            "at_ms",
            "words",
            "style",
            "font",
            "animation",
            "text_colour",
            "text_background",
        ],
        "set_text" => &[
            "text",
            "words",
            "style",
            "font",
            "animation",
            "text_colour",
            "text_background",
            "length_ms",
            "opacity",
            "fade_in_ms",
            "fade_out_ms",
            "scale",
            "position_x",
            "position_y",
        ],
        "move_text" => &["text", "to_ms"],
        "set_overlay" => &[
            "overlay",
            "length_ms",
            "volume",
            "opacity",
            "fade_in_ms",
            "fade_out_ms",
            "size",
            "corner",
            "position_x",
            "position_y",
        ],
        "move_overlay" => &["overlay", "to_ms"],
        "raise_overlay" | "lower_overlay" => &["overlay"],
        "delete" => &["item", "id", "items"],
        "trim" => &["clip", "edge", "to_ms"],
        "split" => &["at_ms"],
        "copy" => &["item", "id", "items", "at_ms"],
        "duplicate" => &["clip", "items"],
        "move_clip" => &["clip", "items", "index"],
        "set_levels" => &["item", "id", "volume"],
        "set_effect" => &["clip", "effect"],
        "set_adjustments" => &["clip", "brightness", "contrast", "saturation"],
        "set_length" => &["clip", "length_ms"],
        "set_aspect_ratio" => &["ratio"],
        "set_borders" => &["clip", "borders"],
        "rotate" => &["clip"],
        "set_shown_part" => &["clip", "part"],
        "set_movement" => &["clip", "movement"],
        "set_speed" => &["clip", "speed"],
        "set_transition" => &["clip", "transition", "length_ms"],
        "set_transition_kind" => &["clip", "transition"],
        "pin_sound" => &["sound", "pinned"],
        "move_sound" => &["sound", "to_ms"],
        "trim_sound" => &["sound", "edge", "to_ms"],
        "relocate" => &["from", "to"],
        _ => return None,
    })
}

/// Refuses a field that the change would leave alone: the agent would think that it had
/// asked for something.
fn only_what_belongs(request: &ChangeRequest) -> Result<(), String> {
    let Some(taken) = fields_of(&request.kind) else {
        return Ok(());
    };
    let asked = serde_json::to_value(request).map_err(|error| error.to_string())?;
    let given = asked.as_object().into_iter().flatten();
    let other: Vec<&str> = given
        .filter(|(name, value)| *name != "kind" && !value.is_null())
        .map(|(name, _)| name.as_str())
        .filter(|name| !taken.contains(name))
        .collect();
    match other.is_empty() {
        true => Ok(()),
        false => Err(t!(
            "mcp_change_field",
            kind = request.kind,
            names = other.join(", ")
        )
        .into_owned()),
    }
}

/// What the window shows before the person accepts or refuses, about a film laid out as
/// `layout`.
fn describe(edit: &Edit, layout: &Layout) -> String {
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
            let sentence = t!("mcp_want_title_card", words = card.text.clone());
            let more = card_changes(&TitleCard::default(), card);
            format!("{sentence}{more}").into()
        }
        Edit::SetTitleCard { clip, card } => {
            let now = layout.clip(*clip).and_then(|clip| match &clip.kind {
                editor::ClipKind::TitleCard(card) => Some(card),
                _ => None,
            });
            let now = now.unwrap_or(card);
            let words = card.text.clone();
            let sentence = match now.text == words {
                true => t!("mcp_want_change_title_card", words = words),
                false => t!("mcp_want_set_title_card", words = words),
            };
            let more = card_changes(now, card);
            format!("{sentence}{more}").into()
        }
        Edit::AddText { at, text } => {
            let sentence = t!(
                "mcp_want_add_text",
                words = text.words.clone(),
                time = clock(*at)
            );
            let mut plain = Text::default();
            plain.restyle(TextStyle::default());
            let more = text_changes(&plain, &text.clone().within());
            format!("{sentence}{more}").into()
        }
        Edit::SetText { text, to } => {
            let to = to.clone().within();
            let now = layout.text(*text).map(|placed| &placed.text);
            let now = now.unwrap_or(&to);
            let words = to.words.clone();
            let sentence = match now.words == words {
                true => t!("mcp_want_change_text", words = words),
                false => t!("mcp_want_set_text", words = words),
            };
            let more = text_changes(now, &to);
            format!("{sentence}{more}").into()
        }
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
        Edit::Delete(items) => match items[..] {
            [item, ..] if named_once(items) == 1 => {
                t!("mcp_want_delete", what = item_name(item))
            }
            _ => t!("mcp_want_delete_several", count = named_once(items)),
        },
        Edit::Trim { .. } => t!("mcp_want_trim"),
        Edit::Split { at } => t!("mcp_want_split", time = clock(*at)),
        Edit::Duplicate { clips } => match named_once(clips) {
            1 => t!("mcp_want_duplicate"),
            count => t!("mcp_want_duplicate_clips", count = count),
        },
        Edit::Paste { at } => t!("mcp_want_paste", time = clock(*at)),
        Edit::CopyTo { items, at } => match items[..] {
            [Item::Clip(_), ..] if named_once(items) == 1 => {
                t!("mcp_want_copy_clip", time = clock(*at))
            }
            [item, ..] if named_once(items) == 1 => {
                t!("mcp_want_copy", what = item_name(item), time = clock(*at))
            }
            _ => t!(
                "mcp_want_copy_clips",
                count = named_once(items),
                time = clock(*at)
            ),
        },
        Edit::MoveClips { clips, to } => return move_consent(layout, clips, *to),
        Edit::SetLevels { .. } => t!("mcp_want_levels"),
        Edit::SetEffect { .. } => t!("mcp_want_effect"),
        Edit::SetAdjustments { .. } => t!("mcp_want_adjustments"),
        Edit::SetLength { .. } => t!("mcp_want_set_length"),
        Edit::SetAspectRatio(_) => t!("mcp_want_aspect"),
        Edit::SetBorders { .. } => t!("mcp_want_borders"),
        Edit::Rotate { .. } => t!("mcp_want_rotate"),
        Edit::SetShownPart { part, .. } if *part == ShownPart::WHOLE => {
            t!("mcp_want_whole_picture")
        }
        Edit::SetShownPart { .. } => t!("mcp_want_shown_part"),
        Edit::SetMovement { movement: None, .. } => t!("mcp_want_no_movement"),
        Edit::SetMovement { .. } => t!("mcp_want_movement"),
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

fn consent_of(request: &ChangeRequest, edit: &Edit, layout: &Layout, playhead: Duration) -> String {
    if let Edit::CopyTo { items, at } = edit
        && *at >= layout.length
    {
        return copy_past_the_end(layout, items, *at);
    }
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
    describe(edit, layout)
}

/// What the sentence about a text adds: everything but its words that is to change.
fn text_changes(now: &Text, to: &Text) -> String {
    let length = |length: Duration| messages::seconds(length);
    let changes = [
        (now.style != to.style)
            .then(|| t!("mcp_want_style", style = messages::style_name(to.style))),
        (now.font != to.font).then(|| t!("mcp_want_font")),
        (now.colours != to.colours).then(|| t!("mcp_want_colours")),
        (now.opacity != to.opacity).then(|| t!("mcp_want_opacity", percent = to.opacity)),
        (now.length != to.length).then(|| t!("mcp_want_shown_for", length = length(to.length))),
        (now.fade_in != to.fade_in).then(|| t!("mcp_want_fade_in", length = length(to.fade_in))),
        (now.fade_out != to.fade_out)
            .then(|| t!("mcp_want_fade_out", length = length(to.fade_out))),
        (now.scale != to.scale).then(|| t!("mcp_want_size")),
        (now.position != to.position).then(|| t!("mcp_want_position")),
    ];
    let animated = animation_wanted(now.animation, to.animation);
    format!("{}{animated}", sentences(changes))
}

/// The same for a title card.
fn card_changes(now: &TitleCard, to: &TitleCard) -> String {
    let coloured = now.colours != to.colours || now.background != to.background;
    let changes = [
        (now.style != to.style)
            .then(|| t!("mcp_want_style", style = messages::style_name(to.style))),
        (now.font != to.font).then(|| t!("mcp_want_font")),
        coloured.then(|| t!("mcp_want_colours")),
    ];
    let animated = animation_wanted(now.animation, to.animation);
    format!("{}{animated}", sentences(changes))
}

/// The sentences there are, each after a space.
fn sentences<const N: usize>(changes: [Option<Cow<'_, str>>; N]) -> String {
    let said = changes.into_iter().flatten();
    said.map(|sentence| format!(" {sentence}")).collect()
}

/// The consent for moving clips: it names where they go, `to` other clips being in front of
/// them then.
fn move_consent(layout: &Layout, clips: &[ClipId], to: usize) -> String {
    let count = named_once(clips);
    let others: Vec<_> = (layout.clips.iter())
        .filter(|clip| !clips.contains(&clip.id))
        .collect();
    let said = match to.checked_sub(1) {
        None if count == 1 => t!("mcp_want_move_clip_start"),
        None => t!("mcp_want_move_clips_start", count = count),
        Some(_) if to >= others.len() => match count {
            1 => t!("mcp_want_move_clip_end"),
            count => t!("mcp_want_move_clips_end", count = count),
        },
        // Named by a time at which the clip in front is shown.
        Some(before) => {
            let time = clock(others[before].start + others[before].length / 2);
            match count {
                1 => t!("mcp_want_move_clip", time = time),
                count => t!("mcp_want_move_clips", count = count, time = time),
            }
        }
    };
    said.into_owned()
}

/// The consent for a copy asked for behind the end of a film: it names where the copy
/// really goes. Clips come at the end, and so does what needs a clip; a sound that is not
/// pinned lies where it was asked for.
fn copy_past_the_end(layout: &Layout, items: &[Item], at: Duration) -> String {
    match items {
        [Item::Clip(_), ..] if named_once(items) == 1 => t!("mcp_want_copy_clip_end").into_owned(),
        [Item::Clip(_), ..] => {
            t!("mcp_want_copy_clips_end", count = named_once(items)).into_owned()
        }
        &[item, ..] => {
            let free = matches!(item, Item::Sound(id)
                if layout.sound(id).is_some_and(|sound| sound.clip.is_none()));
            let at = if free { at } else { layout.length };
            let items = items.to_vec();
            describe(&Edit::CopyTo { items, at }, layout)
        }
        [] => t!("mcp_change_unknown").into_owned(),
    }
}

/// How many different things are named.
fn named_once<T: Eq + Hash>(named: &[T]) -> usize {
    named.iter().collect::<HashSet<_>>().len()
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

/// The things that `items` name.
fn named_items(layout: &Layout, items: &[Named]) -> Result<Vec<Item>, String> {
    if items.is_empty() {
        return Err(t!("mcp_change_missing", name = "items").into_owned());
    }
    items
        .iter()
        .map(|named| named_item(layout, Some(&named.item), named.id))
        .collect()
}

/// The clips that `items` stand for, `None` if they hold anything else.
fn clips_named(layout: &Layout, items: &[Named]) -> Result<Option<Vec<ClipId>>, String> {
    Ok(layout.clips_carrying(&named_items(layout, items)?))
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
        Some("transition") => {
            let clip = clip_id(layout, id)?;
            let placed = layout.clip(clip).and_then(|clip| clip.transition);
            placed.map(|_| Item::Transition(clip)).ok_or_else(gone)
        }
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

fn title_card(request: &ChangeRequest, mut card: TitleCard) -> Result<TitleCard, String> {
    if let Some(words) = &request.words {
        card.text = words.clone();
    }
    if request.style.is_some() {
        card.restyle(text_style(request.style.as_deref())?);
    }
    if let Some(background) = request.background {
        card.background = background;
    }
    colour(request, &mut card.colours)?;
    font(request, &mut card.font)?;
    if let Some(name) = request.animation.as_deref() {
        card.animation = animation(name)?;
    }
    Ok(card)
}

/// Takes over the font that the request names.
fn font(request: &ChangeRequest, font: &mut TextFont) -> Result<(), String> {
    if let Some(name) = &request.font {
        *font = named(name, t!("mcp_unknown_font"))?;
    }
    Ok(())
}

/// Takes over the colours of the words that the request names.
fn colour(request: &ChangeRequest, colours: &mut Colours) -> Result<(), String> {
    if let Some(text) = request.text_colour {
        colours.text = Some(text);
    }
    colours.background = match &request.text_background {
        None => colours.background,
        Some(TextBackground::Colour(colour)) => Some(Background::Colour(*colour)),
        Some(TextBackground::Named(name)) if name == "none" => Some(Background::Without),
        Some(TextBackground::Named(_)) => return Err(t!("mcp_unknown_background").into_owned()),
    };
    Ok(())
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

/// The value that the project file, and with it MCP, knows by this name; `unknown` for
/// any other.
fn named<T: DeserializeOwned>(name: &str, unknown: Cow<'_, str>) -> Result<T, String> {
    serde_json::from_value(name.into()).map_err(|_| unknown.into_owned())
}

fn animation(name: &str) -> Result<Animation, String> {
    named(name, t!("mcp_unknown_animation"))
}

/// What the sentence about a text adds when its animation is to change from `from`.
fn animation_wanted(from: Animation, to: Animation) -> String {
    if from == to {
        return String::new();
    }
    let sentence = match to {
        Animation::None => t!("mcp_want_animation_none"),
        Animation::Rise => t!("mcp_want_animation_rise"),
        Animation::Typewriter => t!("mcp_want_animation_typewriter"),
        Animation::Pop => t!("mcp_want_animation_pop"),
    };
    format!(" {sentence}")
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

fn movement(name: &str) -> Result<Option<Movement>, String> {
    match name {
        "none" => Ok(None),
        _ => named(name, t!("mcp_unknown_movement")).map(Some),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn request(json: serde_json::Value) -> ChangeRequest {
        serde_json::from_value(json).unwrap()
    }

    /// Two cards of three seconds with a text on the first.
    fn film() -> Editor {
        let mut editor = Editor::new().unwrap();
        for at in [0, 3000] {
            let edit = Edit::InsertTitleCard {
                playhead: millis(at),
                card: TitleCard::default(),
            };
            editor.apply(edit).unwrap();
        }
        let text = Text {
            words: "Hello".into(),
            ..Text::default()
        };
        let edit = Edit::AddText {
            at: millis(1000),
            text,
        };
        editor.apply(edit).unwrap();
        editor
    }

    #[test]
    fn an_animation_is_asked_for_and_said_to_the_person() {
        let mut editor = film();
        let id = editor.layout().texts[0].id.number();
        let change = request(serde_json::json!({
            "kind": "set_text", "text": id, "animation": "typewriter",
        }));
        let add = request(serde_json::json!({
            "kind": "add_text", "words": "Bye", "at_ms": 0, "animation": "pop",
        }));

        let (edit, consent) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        let (_, adding) = asked(&add, &mut editor, Duration::ZERO).unwrap();

        assert!(matches!(edit, Edit::SetText { to, .. } if to.animation == Animation::Typewriter));
        assert!(consent.ends_with("typed letter by letter."), "{consent}");
        assert!(adding.ends_with("pop up and shrink away."), "{adding}");
    }

    #[test]
    fn an_animation_that_is_not_offered_is_refused() {
        let mut editor = film();
        let id = editor.layout().texts[0].id.number();
        let change = request(serde_json::json!({
            "kind": "set_text", "text": id, "animation": "spin",
        }));

        assert!(asked(&change, &mut editor, Duration::ZERO).is_err());
    }

    #[test]
    fn a_copy_asked_for_behind_the_end_is_not_said_to_go_there() {
        let mut editor = film();
        let layout = editor.layout();
        let clip = layout.clips[0].id.number();
        let text = layout.texts[0].id.number();
        for (item, id) in [("clip", clip), ("text", text)] {
            let request = request(serde_json::json!({
                "kind": "copy", "item": item, "id": id, "at_ms": 90_000,
            }));

            let (_, consent) = asked(&request, &mut editor, Duration::ZERO).unwrap();

            assert!(!consent.contains(&clock(millis(90_000))), "{consent}");
        }
    }

    #[test]
    fn a_transition_that_is_not_there_cannot_be_named() {
        let mut editor = film();
        let layout = editor.layout();
        let clip = layout.clips[0].id.number();
        let request = request(serde_json::json!({
            "kind": "delete",
            "items": [
                {"item": "transition", "id": clip},
                {"item": "text", "id": layout.texts[0].id.number()},
            ],
        }));

        let refused = asked(&request, &mut editor, Duration::ZERO);

        assert_eq!(refused.map(|(_, consent)| consent), Err(gone()));
    }

    /// A second of silence as a WAV file of its own.
    fn sound_file(name: &str) -> PathBuf {
        let (rate, bytes) = (8000u32, 16000u32);
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1u16, 1].map(u16::to_le_bytes).concat());
        wav.extend([rate, rate * 2].map(u32::to_le_bytes).concat());
        wav.extend([2u16, 16].map(u16::to_le_bytes).concat());
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(wav.len() + bytes as usize, 0);
        let path = std::env::temp_dir().join(format!("clint-{name}-{}.wav", std::process::id()));
        std::fs::write(&path, wav).unwrap();
        path
    }

    #[test]
    fn a_change_that_cannot_be_carried_out_is_refused_before_asking() {
        let mut editor = film();
        let path = sound_file("refused");
        let added = editor.apply(Edit::AddSound {
            path: path.clone(),
            at: millis(1000),
        });
        let Ok(Some(Item::Sound(sound))) = added else {
            panic!("no sound was added: {added:?}");
        };
        let pinned = true;
        editor.apply(Edit::PinSound { sound, pinned }).unwrap();
        let layout = editor.layout();
        let clip = layout.clips[0].id.number();
        for json in [
            // A pinned sound has no clip to start over behind the end.
            serde_json::json!({
                "kind": "copy", "item": "sound", "id": sound.number(), "at_ms": 90_000,
            }),
            // A title card has no speed.
            serde_json::json!({"kind": "set_speed", "clip": clip, "speed": "double"}),
            serde_json::json!({"kind": "split", "at_ms": 90_000}),
        ] {
            let said = asked(&request(json.clone()), &mut editor, Duration::ZERO);

            assert!(said.is_err(), "{json} would ask: {said:?}");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_consent_for_moving_clips_names_where_they_go() {
        let mut editor = film();
        let edit = Edit::InsertTitleCard {
            playhead: millis(3000),
            card: TitleCard::default(),
        };
        editor.apply(edit).unwrap();
        let clips: Vec<u64> = (editor.layout().clips.iter())
            .map(|clip| clip.id.number())
            .collect();
        let item = |id: u64| serde_json::json!({"item": "clip", "id": id});
        let mut consent = |json: serde_json::Value| {
            asked(&request(json), &mut editor, Duration::ZERO)
                .unwrap()
                .1
        };

        for (moved, items) in [
            ("a clip", vec![item(clips[2])]),
            ("2 clips", vec![item(clips[1]), item(clips[2])]),
        ] {
            let at = |index: usize| serde_json::json!({"kind": "move_clip", "items": items, "index": index});
            let first = consent(at(0));
            assert!(
                first.contains("to the start of the film"),
                "{moved}: {first}"
            );
            // Behind the only clip in front, shown at 0:01.5 as things are now.
            if items.len() == 1 {
                let between = consent(at(1));
                let place = format!("behind the clip at {}", clock(millis(1500)));
                assert!(between.contains(&place), "{moved}: {between}");
            }
            let last = consent(at(9));
            assert!(last.contains("to the end of the film"), "{moved}: {last}");
        }
    }

    #[test]
    fn colours_are_asked_for_on_a_text_and_on_a_title_card() {
        let mut editor = film();
        let layout = editor.layout();
        let text = layout.texts[0].id.number();
        let clip = layout.clips[0].id.number();
        let change = request(serde_json::json!({
            "kind": "set_text", "text": text, "style": "big",
            "text_colour": [1, 2, 3], "text_background": [4, 5, 6],
        }));
        let (edit, consent) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        assert!(consent.contains("Hello"), "{consent}");
        assert_eq!(
            consent,
            "Change the text \"Hello\". It is to have the style \"Big\". It is to have other colours."
        );
        editor.apply(edit).unwrap();
        let chosen = editor.layout().texts[0].text.colours;
        assert_eq!(chosen.text, Some([1, 2, 3]));
        assert_eq!(chosen.background, Some(Background::Colour([4, 5, 6])));

        // Naming a style gives its own colours again.
        let change = request(serde_json::json!({
            "kind": "set_text", "text": text, "style": "big",
        }));
        let (edit, _) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        editor.apply(edit).unwrap();
        assert_eq!(editor.layout().texts[0].text.colours, Default::default());

        let change = request(serde_json::json!({
            "kind": "set_title_card", "clip": clip, "text_background": "none",
        }));
        let (edit, consent) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        assert_eq!(
            consent,
            "Change the title card \"\". It is to have other colours."
        );
        let Edit::SetTitleCard { card, .. } = edit else {
            panic!("not a change of the card");
        };
        assert_eq!(card.colours.background, Some(Background::Without));

        let change = request(serde_json::json!({
            "kind": "add_text", "at_ms": 0, "words": "x", "text_background": "pink",
        }));
        assert!(asked(&change, &mut editor, Duration::ZERO).is_err());
    }

    #[test]
    fn a_font_is_asked_for_on_a_text_and_on_a_title_card() {
        let mut editor = film();
        let layout = editor.layout();
        let text = layout.texts[0].id.number();
        let clip = layout.clips[0].id.number();
        let change = request(serde_json::json!({
            "kind": "set_text", "text": text, "font": "handwriting",
        }));
        let (edit, consent) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        assert_eq!(
            consent,
            "Change the text \"Hello\". It is to have another font."
        );
        editor.apply(edit).unwrap();
        assert_eq!(editor.layout().texts[0].text.font, TextFont::Handwriting);

        let change = request(serde_json::json!({
            "kind": "set_text", "text": text, "font": "serif", "text_colour": [1, 2, 3],
        }));
        let (_, consent) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        assert_eq!(
            consent,
            "Change the text \"Hello\". It is to have another font. It is to have other colours."
        );

        // An animation asked for along with it is named as well.
        let change = request(serde_json::json!({
            "kind": "set_text", "text": text, "font": "serif", "animation": "pop",
        }));
        let (_, consent) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        assert_eq!(
            consent,
            "Change the text \"Hello\". It is to have another font. It is to pop up and shrink away."
        );

        let change = request(serde_json::json!({
            "kind": "set_title_card", "clip": clip, "font": "typewriter",
        }));
        let (edit, consent) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        assert_eq!(
            consent,
            "Change the title card \"\". It is to have another font."
        );
        let Edit::SetTitleCard { card, .. } = edit else {
            panic!("not a change of the card");
        };
        assert_eq!(card.font, TextFont::Typewriter);

        let change = request(serde_json::json!({
            "kind": "add_text", "at_ms": 0, "words": "x", "font": "rounded",
        }));
        let (edit, _) = asked(&change, &mut editor, Duration::ZERO).unwrap();
        let Edit::AddText { text, .. } = edit else {
            panic!("not a new text");
        };
        assert_eq!(text.font, TextFont::Rounded);

        let change = request(serde_json::json!({
            "kind": "add_text", "at_ms": 0, "words": "x", "font": "comic",
        }));
        assert!(asked(&change, &mut editor, Duration::ZERO).is_err());
    }

    #[test]
    fn everything_that_changes_of_a_text_is_said_to_the_person() {
        let mut editor = film();
        let id = editor.layout().texts[0].id.number();
        let mut consent = |json: serde_json::Value| {
            asked(&request(json), &mut editor, Duration::ZERO)
                .unwrap()
                .1
        };

        let said = consent(serde_json::json!({
            "kind": "set_text", "text": id, "text_colour": [1, 2, 3], "opacity": 0,
            "length_ms": 500,
        }));
        for part in ["Hello", "other colours", "0 % opaque", "shown for 0.5 s"] {
            assert!(said.contains(part), "{part}: {said}");
        }

        let said = consent(serde_json::json!({
            "kind": "set_text", "text": id, "words": "Bye", "style": "big", "font": "serif",
            "fade_in_ms": 500, "fade_out_ms": 1000, "scale": 2.0, "position_x": 0.1,
        }));
        for part in [
            "to \"Bye\"",
            "style \"Big\"",
            "another font",
            "fade in over 0.5 s",
            "fade out over 1.0 s",
            "another size",
            "another place",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert!(!said.contains("opaque"), "{said}");
        // Beyond what can be shown, so nothing of it changes.
        let said = consent(serde_json::json!({"kind": "set_text", "text": id, "opacity": 300}));
        assert!(!said.contains("opaque"), "{said}");
    }

    #[test]
    fn what_a_new_text_or_title_card_looks_like_is_said_to_the_person() {
        let mut editor = film();
        for json in [
            serde_json::json!({"kind": "add_text", "at_ms": 0, "words": "x",
                "style": "box", "font": "serif", "text_colour": [1, 2, 3]}),
            serde_json::json!({"kind": "insert_title_card", "at_ms": 0, "words": "x",
                "style": "box", "font": "serif", "background": [1, 2, 3]}),
        ] {
            let said = asked(&request(json), &mut editor, Duration::ZERO)
                .unwrap()
                .1;
            for part in ["style \"Box\"", "another font", "other colours"] {
                assert!(said.contains(part), "{part}: {said}");
            }
        }
    }

    #[test]
    fn a_title_card_takes_an_animation_and_the_person_is_told() {
        let mut editor = film();
        let clip = editor.layout().clips[0].id.number();
        for json in [
            serde_json::json!({"kind": "set_title_card", "clip": clip, "animation": "pop"}),
            serde_json::json!({"kind": "insert_title_card", "at_ms": 0, "animation": "pop"}),
        ] {
            let (edit, said) = asked(&request(json), &mut editor, Duration::ZERO).unwrap();

            let (Edit::SetTitleCard { card, .. } | Edit::InsertTitleCard { card, .. }) = edit
            else {
                panic!("not a title card: {edit:?}");
            };
            assert_eq!(card.animation, Animation::Pop);
            assert!(said.contains("pop"), "{said}");
        }
    }

    #[test]
    fn a_style_that_a_title_card_does_not_have_is_refused() {
        let mut editor = film();
        let clip = editor.layout().clips[0].id.number();
        for json in [
            serde_json::json!({"kind": "set_title_card", "clip": clip, "style": "huge"}),
            serde_json::json!({"kind": "insert_title_card", "at_ms": 0, "style": "huge"}),
        ] {
            let said = asked(&request(json), &mut editor, Duration::ZERO);

            assert!(said.is_err(), "{said:?}");
        }
    }

    #[test]
    fn a_field_that_does_not_belong_to_the_change_is_refused() {
        let mut editor = film();
        let id = editor.layout().texts[0].id.number();
        let change = request(serde_json::json!({
            "kind": "set_text", "text": id, "words": "Bye", "background": [1, 2, 3],
        }));

        let said = asked(&change, &mut editor, Duration::ZERO).map(|(_, consent)| consent);

        assert!(
            matches!(&said, Err(why) if why.contains("background") && why.contains("set_text")),
            "{said:?}"
        );
    }

    #[test]
    fn what_cannot_move_or_be_cut_out_is_said_to_the_agent() {
        let mut editor = film();
        let clip = editor.layout().clips[0].id.number();
        for (json, why) in [
            (
                serde_json::json!({"kind": "set_movement", "clip": clip, "movement": "left"}),
                "Only a photo",
            ),
            (
                serde_json::json!({"kind": "set_shown_part", "clip": clip}),
                "title card",
            ),
        ] {
            let said = asked(&request(json), &mut editor, Duration::ZERO).map(|(_, said)| said);

            assert!(
                matches!(&said, Err(error) if error.contains(why)),
                "{said:?}"
            );
        }
    }
}
