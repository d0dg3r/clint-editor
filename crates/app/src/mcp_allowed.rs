//! What an agent's request may ask for. One rule for all of them: what the film would not
//! take as it was asked is refused, with the kind of thing or the range that would do. The
//! editor itself puts a value outside its range to the nearest one that can be shown, which
//! neither the question nor the answer would say.

use crate::mcp_change::ChangeRequest;
use editor::{
    Adjustments, ClipKind, Edge, Edit, Editor, LOUDEST, Layout, OVERLAY_SIZE, Outcome, PlacedClip,
    SHOWN_LENGTH, TEXT_SCALE, TRANSITION_LENGTH,
};
use rust_i18n::t;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Video,
    Photo,
    TitleCard,
}

/// The kinds of clip a change of a clip takes, `None` if it takes all of them.
fn takes(request: &ChangeRequest) -> Option<&'static [Kind]> {
    use Kind::{Photo, TitleCard, Video};
    Some(match request.kind.as_str() {
        "set_title_card" => &[TitleCard],
        "set_borders" | "rotate" | "set_shown_part" | "set_effect" | "set_adjustments" => {
            &[Video, Photo]
        }
        "set_movement" => &[Photo],
        "set_speed" | "recognise_clip" | "recognize_clip" => &[Video],
        "set_length" => &[Photo, TitleCard],
        // Only a video has a sound of its own.
        "set_levels" if request.item.as_deref() == Some("clip") => &[Video],
        _ => return None,
    })
}

fn clip_numbered(layout: &Layout, number: Option<u64>) -> Option<&PlacedClip> {
    layout
        .clips
        .iter()
        .find(|clip| Some(clip.id.number()) == number)
}

/// Refuses a change that names the wrong kind of thing. A thing that is not there at all
/// is left to be found out where the change is made.
pub fn right_kind(request: &ChangeRequest, layout: &Layout) -> Result<(), String> {
    let refused = |said: std::borrow::Cow<'_, str>| Err(said.into_owned());
    let named = match request.kind.as_str() {
        "set_levels" => request.id,
        _ => request.clip,
    };
    let clip = clip_numbered(layout, named);
    if let (Some(taken), Some(clip)) = (takes(request), clip) {
        let kind = match clip.kind {
            ClipKind::Video { .. } => Kind::Video,
            ClipKind::Photo { .. } => Kind::Photo,
            ClipKind::TitleCard(_) => Kind::TitleCard,
        };
        if !taken.contains(&kind) {
            let right = match taken {
                [Kind::Video] => t!("mcp_right_videos"),
                [Kind::Photo] => t!("mcp_right_photos"),
                [Kind::TitleCard] => t!("mcp_right_title_cards"),
                [Kind::Video, Kind::Photo] => t!("mcp_right_videos_and_photos"),
                _ => t!("mcp_right_photos_and_title_cards"),
            };
            let actual = match kind {
                Kind::Video => t!("mcp_is_video"),
                Kind::Photo => t!("mcp_is_photo"),
                Kind::TitleCard => t!("mcp_is_title_card"),
            };
            return refused(t!(
                "mcp_wrong_clip",
                kind = request.kind,
                right = right,
                number = clip.id.number(),
                actual = actual
            ));
        }
    }
    match request.kind.as_str() {
        "set_levels" if !matches!(request.item.as_deref(), Some("clip" | "sound")) => {
            refused(t!("mcp_levels_of"))
        }
        // Only a sound that is not a comment gives way to speech.
        "set_levels"
            if request.quieter_during_speech.is_some()
                && (request.item.as_deref() == Some("clip")
                    || (layout.sounds.iter())
                        .any(|sound| Some(sound.id.number()) == request.id && sound.comment)) =>
        {
            refused(t!("mcp_quieter_only_sounds"))
        }
        "set_transition" | "set_transition_kind"
            if clip.is_some_and(|clip| layout.longest_transition(clip.id).is_none())
                && !matches!(request.transition.as_deref(), None | Some("" | "none")) =>
        {
            refused(t!("mcp_last_clip"))
        }
        "recognise_comment" | "recognize_comment" => {
            let sound =
                (layout.sounds.iter()).find(|sound| Some(sound.id.number()) == request.sound);
            match sound {
                Some(sound) if !sound.comment => refused(t!("mcp_not_a_comment")),
                _ => Ok(()),
            }
        }
        "recognise_clip" | "recognize_clip"
            if (clip.and_then(PlacedClip::source))
                .is_some_and(|video| !editor::has_sound(video)) =>
        {
            refused(t!("mcp_clip_has_no_sound"))
        }
        "set_overlay" => {
            let image = (layout.overlays.iter())
                .any(|overlay| Some(overlay.id.number()) == request.overlay && overlay.photo);
            match image && request.volume.is_some() {
                true => refused(t!("mcp_image_has_no_sound")),
                false => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

fn outside(name: &str, least: impl ToString, most: impl ToString) -> String {
    t!(
        "mcp_out_of_range",
        name = name,
        least = least.to_string(),
        most = most.to_string()
    )
    .into_owned()
}

fn check<T: PartialOrd + ToString + Copy>(
    name: &str,
    value: Option<T>,
    least: T,
    most: T,
) -> Result<(), String> {
    match value {
        Some(value) if !(least..=most).contains(&value) => Err(outside(name, least, most)),
        _ => Ok(()),
    }
}

fn ms(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// Refuses a value outside what the film takes.
pub fn within_range(request: &ChangeRequest, layout: &Layout) -> Result<(), String> {
    let limit = Adjustments::LIMIT;
    check("brightness", request.brightness, -limit, limit)?;
    check("contrast", request.contrast, -limit, limit)?;
    check("saturation", request.saturation, -limit, limit)?;
    check("volume", request.volume, 0, LOUDEST)?;
    check("opacity", request.opacity, 0, 100)?;
    let (least, most) = TEXT_SCALE.into_inner();
    check("scale", request.scale, least, most)?;
    let (least, most) = OVERLAY_SIZE.into_inner();
    check("size", request.size, least, most)?;
    check("position_x", request.position_x, 0.0, 1.0)?;
    check("position_y", request.position_y, 0.0, 1.0)?;
    if request.corner.is_some() && (request.position_x.or(request.position_y)).is_some() {
        return Err(t!("mcp_corner_or_position").into_owned());
    }
    if let Some([left, top, width, height]) = request.part {
        let smallest = editor::ShownPart::SMALLEST;
        let side = |length: f32| (smallest..=1.0).contains(&length);
        // The sum of two decimals may be a hair more than 1.
        let inside = |at: f32, length: f32| at >= 0.0 && at + length <= 1.000_01;
        if !(side(width) && side(height) && inside(left, width) && inside(top, height)) {
            return Err(t!("mcp_part_outside", smallest = smallest.to_string()).into_owned());
        }
    }
    check_lengths(request, layout)?;
    if request.kind == "move_clip" {
        let moved = match &request.items {
            None => 1,
            Some(items) => {
                let named = items.iter().filter(|named| named.item == "clip");
                let mut numbers: Vec<u64> = named.map(|named| named.id).collect();
                numbers.sort_unstable();
                numbers.dedup();
                numbers.len()
            }
        };
        check(
            "index",
            request.index,
            0,
            layout.clips.len().saturating_sub(moved),
        )?;
    }
    // Where something is put, unlike a sound, which may lie anywhere.
    if matches!(
        request.kind.as_str(),
        "insert_media" | "insert_title_card" | "add_text" | "add_overlay"
    ) {
        check("at_ms", request.at_ms, 0, ms(layout.length))?;
    }
    Ok(())
}

/// The lengths of time, which depend on what they are asked of.
fn check_lengths(request: &ChangeRequest, layout: &Layout) -> Result<(), String> {
    let shortest = ms(*SHOWN_LENGTH.start());
    let longest = ms(*SHOWN_LENGTH.end());
    // The least and most it can be, and how long the thing is now.
    let (least, most, now) = match request.kind.as_str() {
        "set_length" => (shortest, longest, Duration::ZERO),
        "set_text" => {
            let text = (layout.texts.iter()).find(|text| Some(text.id.number()) == request.text);
            let length = text.map_or(Duration::ZERO, |text| text.text.length);
            (shortest, longest, length)
        }
        "set_overlay" => {
            let overlay = (layout.overlays.iter())
                .find(|overlay| Some(overlay.id.number()) == request.overlay);
            let Some(overlay) = overlay else {
                return Ok(());
            };
            let now = overlay.settings.length;
            match overlay.photo {
                true => (shortest, longest, now),
                false => {
                    let source = ms(overlay.source_length);
                    (shortest.min(source), source, now)
                }
            }
        }
        "set_transition" => {
            let clip = clip_numbered(layout, request.clip);
            let fits = clip.and_then(|clip| layout.longest_transition(clip.id));
            let (least, most) = TRANSITION_LENGTH.into_inner();
            let most = fits.map_or(most, |fits| most.min(fits).max(least));
            (ms(least), ms(most), Duration::ZERO)
        }
        _ => return Ok(()),
    };
    check("length_ms", request.length_ms, least, most)?;
    // A fade takes no longer than what fades.
    let length = request.length_ms.unwrap_or(ms(now));
    check("fade_in_ms", request.fade_in_ms, 0, length)?;
    check("fade_out_ms", request.fade_out_ms, 0, length)
}

/// The film time or point of the source that `edit` was to put something at, and where
/// that is in `after`. `None` for an edit without one.
fn landed(edit: &Edit, before: &Layout, after: &Layout) -> Option<Duration> {
    match edit {
        Edit::Trim { clip, edge, .. } => {
            let (was, is) = (before.clip(*clip)?, after.clip(*clip)?);
            Some(match (&is.kind, edge) {
                (ClipKind::Video { .. }, Edge::Start) => is.content.start,
                (ClipKind::Video { .. }, Edge::End) => is.content.end,
                // A photo or title card: the time cut off, or how long it is shown.
                (_, Edge::Start) => was.length.saturating_sub(is.length),
                (_, Edge::End) => is.length,
            })
        }
        Edit::TrimSound { sound, edge, .. } => {
            let content = &after.sound(*sound)?.content;
            Some(match edge {
                Edge::Start => content.start,
                Edge::End => content.end,
            })
        }
        Edit::MoveText { text, .. } => Some(after.text(*text)?.start),
        Edit::MoveOverlay { overlay, .. } => Some(after.overlay(*overlay)?.start),
        Edit::MoveSound { sound, .. } => Some(after.sound(*sound)?.start),
        _ => None,
    }
}

/// `edit` with another time.
fn at_time(edit: &Edit, time: Duration) -> Edit {
    let mut edit = edit.clone();
    if let Edit::Trim { to, .. }
    | Edit::TrimSound { to, .. }
    | Edit::MoveText { to, .. }
    | Edit::MoveOverlay { to, .. }
    | Edit::MoveSound { to, .. } = &mut edit
    {
        *to = time;
    }
    edit
}

/// Refuses a time that would not be kept. The range is what comes of asking for the very
/// first and for a very late time, so that the editor's rules are nowhere said twice.
pub fn lands_where_asked(
    request: &ChangeRequest,
    edit: &Edit,
    editor: &mut Editor,
) -> Result<(), String> {
    let Some(asked) = request.to_ms.map(Duration::from_millis) else {
        return Ok(());
    };
    let before = editor.layout();
    let mut tried = |time| {
        let after = match editor.try_out(&at_time(edit, time)).ok()? {
            Outcome::Changes(after) => *after,
            // Also a time that only leads to where the thing already is.
            Outcome::Nothing => before.clone(),
            Outcome::Unknown => return None,
        };
        landed(edit, &before, &after)
    };
    // What cannot be done at all is refused by the caller, with the reason.
    let Some(got) = tried(asked) else {
        return Ok(());
    };
    // Times of a film with another speed may differ by a rounding.
    if got.abs_diff(asked) <= Duration::from_millis(1) {
        return Ok(());
    }
    let first = tried(Duration::ZERO).unwrap_or_default();
    let last = tried(Duration::from_secs(1_000_000)).unwrap_or_default();
    Err(outside(
        "to_ms",
        first.as_micros().div_ceil(1000),
        last.as_millis(),
    ))
}
