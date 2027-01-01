//! The question the window shows before a person accepts or refuses an agent's change. It
//! says where the change is made, naming a thing by its kind and the time it is shown at,
//! and what it changes to, in the words and values the window itself uses.
//!
//! Every value stands as "Name: value.", so that no sentence has to agree in gender with
//! what it is about.

use crate::messages;
use crate::transport::clock;
use crate::view::colour_said;
use editor::{
    Background, ClipId, ClipKind, Colours, Edge, Edit, Item, Layout, Overlay, Place, PlacedClip,
    ShownPart, Text, TextStyle, TitleCard,
};
use rust_i18n::t;
use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::Hash;
use std::time::Duration;

/// The question about `edit`, made to a film laid out as `before`, which is laid out as
/// `after` then, where that is known without reading files.
pub fn question(edit: &Edit, before: &Layout, after: Option<&Layout>) -> String {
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
        Edit::RecogniseComment { sound } => {
            t!(
                "mcp_want_recognise_comment",
                what = sound_at(before, *sound)
            )
        }
        Edit::RecogniseClip { clip } => {
            let sentence = t!("mcp_want_recognise_clip", what = clip_at(before, *clip));
            let written = (before.texts.iter())
                .filter(|text| text.from_clip == Some(*clip))
                .count();
            match written {
                0 => sentence,
                count => with(
                    sentence,
                    vec![t!("mcp_replaced", count = count).into_owned()],
                ),
            }
        }
        // No request names it: it is what the window does when listening ends.
        Edit::WriteSpeech(_) => Default::default(),
        Edit::InsertTitleCard { playhead, card } => {
            let sentence = t!(
                "mcp_want_title_card",
                words = card.text.clone(),
                time = clock(*playhead)
            );
            with(sentence, card_changes(&TitleCard::default(), card))
        }
        Edit::SetTitleCard { clip, card } => {
            let now = match before.clip(*clip).map(|clip| &clip.kind) {
                Some(ClipKind::TitleCard(now)) => now,
                _ => card,
            };
            let mut changes = card_changes(now, card);
            if now.text != card.text {
                changes.insert(0, value(t!("mcp_words"), quoted(&card.text)));
            }
            with(change(clip_at(before, *clip)), changes)
        }
        Edit::AddText { at, text } => {
            let sentence = t!(
                "mcp_want_add_text",
                words = text.words.clone(),
                time = clock(*at)
            );
            let mut plain = Text::default();
            plain.restyle(TextStyle::default());
            with(sentence, text_changes(&plain, &text.clone().within()))
        }
        Edit::SetText { text, to } => {
            let to = to.clone().within();
            let now = before.text(*text).map_or(&to, |placed| &placed.text);
            let mut changes = text_changes(now, &to);
            if now.words != to.words {
                changes.insert(0, value(t!("mcp_words"), quoted(&to.words)));
            }
            with(change(text_at(before, *text)), changes)
        }
        Edit::UseLookForSpeech { text } => {
            let sentence = t!("mcp_want_speech_look", what = text_at(before, *text));
            let others = (before.texts.iter())
                .filter(|other| other.from_speech && other.id != *text)
                .count();
            with(
                sentence,
                vec![t!("mcp_speech_look_for", count = others).into_owned()],
            )
        }
        Edit::MoveText { text, to } => moved(text_at(before, *text), *to),
        Edit::MoveOverlay { overlay, to } => moved(overlay_at(before, *overlay), *to),
        Edit::MoveSound { sound, to } => moved(sound_at(before, *sound), *to),
        Edit::AddOverlay { path, at } => t!(
            "mcp_want_add_overlay",
            file = messages::file_name(path),
            time = clock(*at)
        ),
        Edit::SetOverlay { overlay, to } => {
            let now = before.overlay(*overlay).map_or(to, |now| &now.settings);
            let after = after.and_then(|after| after.overlay(*overlay));
            let to = after.map_or(to, |after| &after.settings);
            with(
                change(overlay_at(before, *overlay)),
                overlay_changes(now, to),
            )
        }
        Edit::RaiseOverlay { overlay } => t!(
            "mcp_want_raise_overlay",
            what = overlay_at(before, *overlay)
        ),
        Edit::LowerOverlay { overlay } => t!(
            "mcp_want_lower_overlay",
            what = overlay_at(before, *overlay)
        ),
        Edit::Delete(items) => match items[..] {
            [item, ..] if named_once(items) == 1 => {
                let sentence = t!("mcp_want_delete", what = item_at(before, item));
                let texts = match item {
                    Item::Sound(id) => before.texts_of_comment(id).len(),
                    _ => 0,
                };
                match texts {
                    0 => sentence,
                    count => with(
                        sentence,
                        vec![t!("mcp_texts_too", count = count).into_owned()],
                    ),
                }
            }
            _ => t!("mcp_want_delete_several", count = named_once(items)),
        },
        Edit::Trim { clip, edge, .. } => {
            let length = after.and_then(|after| after.clip(*clip));
            trimmed(
                clip_at(before, *clip),
                *edge,
                length.map(|clip| clip.length),
            )
        }
        Edit::TrimSound { sound, edge, .. } => {
            let length = after.and_then(|after| after.sound(*sound));
            trimmed(
                sound_at(before, *sound),
                *edge,
                length.map(|sound| sound.length),
            )
        }
        Edit::Split { at } => {
            // The clip goes by the time of the cut, which is one it is shown at.
            let what = before.clip_at(*at).map(|clip| named_at(clip, *at));
            t!("mcp_want_split", what = what.unwrap_or_default())
        }
        Edit::Duplicate { clips } => match named_once(clips) {
            1 => t!("mcp_want_duplicate", what = clip_at(before, clips[0])),
            count => t!("mcp_want_duplicate_clips", count = count),
        },
        Edit::Paste { at } => t!("mcp_want_paste", time = clock(*at)),
        Edit::CopyTo { items, at } => match items[..] {
            [Item::Clip(clip), ..] if named_once(items) == 1 => {
                let what = clip_at(before, clip);
                if *at >= before.length {
                    t!("mcp_want_copy_clip_end", what = what)
                } else {
                    t!("mcp_want_copy_clip", what = what, time = clock(*at))
                }
            }
            [Item::Clip(_), ..] if *at >= before.length => {
                t!("mcp_want_copy_clips_end", count = named_once(items))
            }
            [item, ..] if named_once(items) == 1 => {
                // Behind the end there is no clip to hang on but the last one; only a
                // sound that is not pinned lies where it was asked for.
                let free = matches!(item, Item::Sound(id)
                    if before.sound(id).is_some_and(|sound| sound.clip.is_none()));
                let at = if free { *at } else { before.length.min(*at) };
                t!(
                    "mcp_want_copy",
                    what = item_at(before, item),
                    time = clock(at)
                )
            }
            _ => t!(
                "mcp_want_copy_clips",
                count = named_once(items),
                time = clock(*at)
            ),
        },
        Edit::MoveClips { clips, to } => return move_question(before, clips, *to),
        Edit::SetLevels { item, levels } => {
            let now = match item {
                Item::Clip(id) => before.clip(*id).map(|clip| clip.levels),
                Item::Sound(id) => before.sound(*id).map(|sound| sound.levels),
                _ => None,
            };
            let now = now.unwrap_or_default();
            let mut changes = Vec::new();
            if now.volume != levels.volume {
                let volume = t!("mcp_percent", number = levels.volume);
                changes.push(value(t!("volume"), volume));
            }
            let switched = |on| match on {
                true => t!("mcp_on_value"),
                false => t!("mcp_off_value"),
            };
            if now.even != levels.even {
                changes.push(value(t!("even_loudness"), switched(levels.even)));
            }
            if now.quieter_during_speech != levels.quieter_during_speech {
                let said = switched(levels.quieter_during_speech);
                changes.push(value(t!("quieter_during_speech"), said));
            }
            if now.noise != levels.noise {
                let said = messages::noise_name(levels.noise);
                changes.push(value(t!("reduce_noise"), said));
            }
            with(change(item_at(before, *item)), changes)
        }
        Edit::EvenLoudness { on: true } => t!("mcp_want_even_all"),
        Edit::EvenLoudness { on: false } => t!("mcp_want_uneven_all"),
        Edit::SetEffect { clip, effect } => {
            let effect = messages::effect_name(*effect);
            with(
                change(clip_at(before, *clip)),
                vec![value(t!("effect"), effect)],
            )
        }
        Edit::SetAdjustments { clip, adjustments } => {
            let now = before.clip(*clip).map(|clip| clip.look.adjustments);
            let now = now.unwrap_or_default();
            let changes = [
                (now.brightness, adjustments.brightness, t!("brightness")),
                (now.contrast, adjustments.contrast, t!("contrast")),
                (now.saturation, adjustments.saturation, t!("saturation")),
            ];
            let changes = (changes.into_iter())
                .filter(|(now, to, _)| now != to)
                .map(|(_, to, name)| value(name, to.to_string()))
                .collect();
            with(change(clip_at(before, *clip)), changes)
        }
        Edit::SetLength { clip, length } => with(
            change(clip_at(before, *clip)),
            vec![value(t!("length"), messages::seconds(*length))],
        ),
        Edit::SetAspectRatio(ratio) => {
            let (width, height) = ratio.parts();
            t!("mcp_want_aspect", ratio = format!("{width}:{height}"))
        }
        Edit::SetBorders { clip, borders } => {
            let borders = match borders {
                editor::Borders::Blur => t!("borders_blur"),
                editor::Borders::Crop => t!("borders_crop"),
                editor::Borders::Black => t!("borders_black"),
            };
            with(
                change(clip_at(before, *clip)),
                vec![value(t!("empty_borders"), borders)],
            )
        }
        Edit::Rotate { clip } => t!("mcp_want_rotate", what = clip_at(before, *clip)),
        Edit::SetShownPart { clip, part } => {
            let turned = before.clip(*clip).map_or(0, |clip| clip.rotation);
            with(
                change(clip_at(before, *clip)),
                vec![value(t!("crop"), part_said(*part, turned))],
            )
        }
        Edit::SetMovement { clip, movement } => with(
            change(clip_at(before, *clip)),
            vec![value(t!("movement"), messages::movement_name(*movement))],
        ),
        Edit::SetSpeed { clip, speed } => {
            let factor = messages::decimal(&speed.factor().to_string());
            with(
                change(clip_at(before, *clip)),
                vec![value(t!("speed"), format!("{factor}×"))],
            )
        }
        Edit::SetTransition { clip, transition } => {
            let what = t!("mcp_the_transition", time = middle(before, *clip));
            match transition {
                None => t!("mcp_want_delete", what = what),
                Some(transition) => {
                    // Between short clips it is shorter than was asked for.
                    let made = after
                        .and_then(|after| after.clip(*clip))
                        .and_then(|clip| clip.transition);
                    let length = made.map_or(transition.length, |made| made.length);
                    let changes = vec![
                        value(
                            t!("transition_kind"),
                            messages::transition_name(transition.kind),
                        ),
                        value(t!("length"), messages::seconds(length)),
                    ];
                    with(change(what.into_owned()), changes)
                }
            }
        }
        Edit::SetTransitionKind { clip, kind } => {
            let what = t!("mcp_the_transition", time = middle(before, *clip));
            let kind = value(t!("transition_kind"), messages::transition_name(*kind));
            with(change(what.into_owned()), vec![kind])
        }
        Edit::PinSound { sound, pinned } => {
            let what = sound_at(before, *sound);
            match pinned {
                true => t!("mcp_want_pin", what = what),
                false => t!("mcp_want_unpin", what = what),
            }
        }
        Edit::Relocate { from, .. } => t!("mcp_want_relocate", file = messages::file_name(from)),
    }
    .into_owned()
}

/// The sentence, and behind it what is to change.
fn with<'a>(sentence: impl Into<Cow<'a, str>>, changes: Vec<String>) -> Cow<'a, str> {
    let mut said = sentence.into().into_owned();
    for change in changes {
        said.push(' ');
        said.push_str(&change);
    }
    said.into()
}

fn change(what: String) -> Cow<'static, str> {
    t!("mcp_want_change", what = what)
}

fn moved(what: String, to: Duration) -> Cow<'static, str> {
    t!("mcp_want_move", what = what, time = clock(to))
}

fn trimmed(what: String, edge: Edge, length: Option<Duration>) -> Cow<'static, str> {
    let sentence = match edge {
        Edge::Start => t!("mcp_want_trim_start", what = what),
        Edge::End => t!("mcp_want_trim_end", what = what),
    };
    let changes = length.map(|length| value(t!("length"), messages::seconds(length)));
    with(sentence, changes.into_iter().collect())
}

fn value(name: impl AsRef<str>, value: impl AsRef<str>) -> String {
    t!(
        "mcp_want_value",
        name = name.as_ref(),
        value = value.as_ref()
    )
    .into_owned()
}

fn quoted(words: &str) -> String {
    t!("mcp_quoted", words = words).into_owned()
}

/// The time by which a clip is named: one at which it is shown, and no other clip.
fn middle(layout: &Layout, clip: ClipId) -> String {
    let middle = layout.clip(clip).map(|clip| clip.start + clip.length / 2);
    clock(middle.unwrap_or_default())
}

fn clip_at(layout: &Layout, id: ClipId) -> String {
    let middle = |clip: &PlacedClip| named_at(clip, clip.start + clip.length / 2);
    layout.clip(id).map_or_else(String::new, middle)
}

/// A clip by its kind and a time at which it is shown.
fn named_at(clip: &PlacedClip, time: Duration) -> String {
    let time = clock(time);
    match &clip.kind {
        ClipKind::Photo { .. } => t!("mcp_the_photo", time = time),
        ClipKind::TitleCard(card) => {
            t!("mcp_the_title_card", words = card.text.clone(), time = time)
        }
        ClipKind::Video { .. } => t!("mcp_the_video", time = time),
    }
    .into_owned()
}

fn text_at(layout: &Layout, id: editor::TextId) -> String {
    let placed = layout.text(id);
    let words = placed.map_or_else(String::new, |text| text.text.words.clone());
    let time = clock(placed.map_or(Duration::ZERO, |text| text.start));
    t!("mcp_the_text", words = words, time = time).into_owned()
}

fn sound_at(layout: &Layout, id: editor::SoundId) -> String {
    let placed = layout.sound(id);
    let file = placed.map_or_else(String::new, |sound| messages::file_name(&sound.source));
    let time = clock(placed.map_or(Duration::ZERO, |sound| sound.start));
    t!("mcp_the_sound", file = file, time = time).into_owned()
}

fn overlay_at(layout: &Layout, id: editor::OverlayId) -> String {
    let placed = layout.overlay(id);
    let file = placed.map_or_else(String::new, |overlay| messages::file_name(&overlay.source));
    let time = clock(placed.map_or(Duration::ZERO, |overlay| overlay.start));
    t!("mcp_the_overlay", file = file, time = time).into_owned()
}

fn item_at(layout: &Layout, item: Item) -> String {
    match item {
        Item::Clip(id) => clip_at(layout, id),
        Item::Text(id) => text_at(layout, id),
        Item::Sound(id) => sound_at(layout, id),
        Item::Overlay(id) => overlay_at(layout, id),
        Item::Transition(clip) => {
            t!("mcp_the_transition", time = middle(layout, clip)).into_owned()
        }
    }
}

/// A shown part as the person sees it: in the picture turned as the clip is.
fn part_said(part: ShownPart, quarters: u8) -> String {
    if part == ShownPart::WHOLE {
        return t!("mcp_whole_picture").into_owned();
    }
    let percent = |share: f32| (share * 100.0).round().to_string();
    let [left, top, width, height] = part.turned(quarters).map(percent);
    t!(
        "mcp_part",
        width = width,
        height = height,
        left = left,
        top = top
    )
    .into_owned()
}

fn position_said([x, y]: [f32; 2]) -> String {
    let percent = |share: f32| (share * 100.0).round().to_string();
    t!("mcp_position", left = percent(x), top = percent(y)).into_owned()
}

fn colour_value(words: bool, colour: Option<[u8; 3]>) -> String {
    colour.map_or_else(
        || t!("mcp_as_the_style").into_owned(),
        |colour| colour_said(words, colour),
    )
}

/// What is to change about the colours of words and of the box behind them.
fn colour_changes(now: Colours, to: Colours) -> [Option<String>; 2] {
    let behind = match to.background {
        None => t!("mcp_as_the_style").into_owned(),
        Some(Background::Without) => t!("colour_none").into_owned(),
        Some(Background::Colour(colour)) => colour_said(false, colour),
    };
    [
        (now.text != to.text).then(|| value(t!("text_colour"), colour_value(true, to.text))),
        (now.background != to.background).then(|| value(t!("mcp_box"), behind)),
    ]
}

/// What the question about a text adds: everything but its words that is to change.
fn text_changes(now: &Text, to: &Text) -> Vec<String> {
    let seconds = |name: Cow<'_, str>, length| value(name, messages::seconds(length));
    let [text_colour, behind] = colour_changes(now.colours, to.colours);
    let changes = [
        (now.style != to.style).then(|| value(t!("style"), messages::style_name(to.style))),
        (now.font != to.font).then(|| value(t!("font"), messages::font_name(to.font))),
        text_colour,
        behind,
        (now.opacity != to.opacity)
            .then(|| value(t!("opacity"), t!("mcp_percent", number = to.opacity))),
        (now.length != to.length).then(|| seconds(t!("length"), to.length)),
        (now.fade_in != to.fade_in).then(|| seconds(t!("fade_in"), to.fade_in)),
        (now.fade_out != to.fade_out).then(|| seconds(t!("fade_out"), to.fade_out)),
        (now.scale != to.scale).then(|| {
            let number = (to.scale * 100.0).round();
            value(t!("mcp_size"), t!("mcp_percent", number = number))
        }),
        (now.position != to.position)
            .then(|| {
                to.position
                    .map(|at| value(t!("mcp_place"), position_said(at)))
            })
            .flatten(),
        animation_change(now.animation, to.animation),
    ];
    changes.into_iter().flatten().collect()
}

/// The same for a title card.
fn card_changes(now: &TitleCard, to: &TitleCard) -> Vec<String> {
    let [text_colour, behind] = colour_changes(now.colours, to.colours);
    let changes = [
        (now.style != to.style).then(|| value(t!("style"), messages::style_name(to.style))),
        (now.font != to.font).then(|| value(t!("font"), messages::font_name(to.font))),
        text_colour,
        behind,
        (now.background != to.background)
            .then(|| value(t!("mcp_card_colour"), colour_said(false, to.background))),
        animation_change(now.animation, to.animation),
    ];
    changes.into_iter().flatten().collect()
}

fn animation_change(from: editor::Animation, to: editor::Animation) -> Option<String> {
    let name = match to {
        editor::Animation::None => t!("animation_none"),
        editor::Animation::Rise => t!("animation_rise"),
        editor::Animation::Typewriter => t!("animation_typewriter"),
        editor::Animation::Pop => t!("animation_pop"),
    };
    (from != to).then(|| value(t!("animation"), name))
}

fn overlay_changes(now: &Overlay, to: &Overlay) -> Vec<String> {
    let percent = |number: u32| t!("mcp_percent", number = number);
    let share = |share: f32| percent((share * 100.0).round() as u32);
    let seconds = |name: Cow<'_, str>, length| value(name, messages::seconds(length));
    let place = match to.place {
        Place::Corner(corner) => {
            let name = match corner {
                editor::Corner::TopLeft => t!("corner_top_left"),
                editor::Corner::TopRight => t!("corner_top_right"),
                editor::Corner::BottomLeft => t!("corner_bottom_left"),
                editor::Corner::BottomRight => t!("corner_bottom_right"),
            };
            value(t!("corner"), name)
        }
        Place::Middle(at) => value(t!("mcp_place"), position_said(at)),
    };
    let changes = [
        (now.length != to.length).then(|| seconds(t!("length"), to.length)),
        (now.volume != to.volume).then(|| value(t!("volume"), percent(to.volume))),
        (now.opacity != to.opacity).then(|| value(t!("opacity"), percent(to.opacity))),
        (now.fade_in != to.fade_in).then(|| seconds(t!("fade_in"), to.fade_in)),
        (now.fade_out != to.fade_out).then(|| seconds(t!("fade_out"), to.fade_out)),
        (now.size != to.size).then(|| value(t!("mcp_size"), share(to.size))),
        (now.place != to.place).then_some(place),
    ];
    changes.into_iter().flatten().collect()
}

/// The question about moving clips: it names the clip, if it is one, and where it goes,
/// `to` other clips being in front of it then.
fn move_question(layout: &Layout, clips: &[ClipId], to: usize) -> String {
    let count = named_once(clips);
    let what = clips.first().map(|&clip| clip_at(layout, clip));
    let what = what.unwrap_or_default();
    let others: Vec<_> = (layout.clips.iter())
        .filter(|clip| !clips.contains(&clip.id))
        .collect();
    let said = match to.checked_sub(1) {
        None if count == 1 => t!("mcp_want_move_clip_start", what = what),
        None => t!("mcp_want_move_clips_start", count = count),
        Some(_) if to >= others.len() => match count {
            1 => t!("mcp_want_move_clip_end", what = what),
            count => t!("mcp_want_move_clips_end", count = count),
        },
        // Named by a time at which the clip in front is shown.
        Some(before) => {
            let time = middle(layout, others[before].id);
            match count {
                1 => t!("mcp_want_move_clip", what = what, time = time),
                count => t!("mcp_want_move_clips", count = count, time = time),
            }
        }
    };
    said.into_owned()
}

/// How many different things are named.
fn named_once<T: Eq + Hash>(named: &[T]) -> usize {
    named.iter().collect::<HashSet<_>>().len()
}
