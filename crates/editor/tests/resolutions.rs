//! The preview may compose a film in less than full quality. It then has to look the same,
//! only less sharp: the same places, sizes and effects.

mod common;

use editor::{Adjustments, Edit, Editor, Effect, Item, Picture, Size, Text, TextStyle, TitleCard};
use editor::{Transition, TransitionKind};
use std::time::Duration;

const FULL: Size = Size {
    width: 1280,
    height: 720,
};
// The photo's edges fall between pixels in both sizes.
const HALF: Size = Size {
    width: 640,
    height: 360,
};

const BLOCK: usize = 16;

/// The picture at half its width and height, each pixel the mean of four.
fn halved(picture: &Picture) -> Vec<u8> {
    let (width, height) = (picture.size.width as usize, picture.size.height as usize);
    let at = |x: usize, y: usize, c: usize| u32::from(picture.bgra[(y * width + x) * 4 + c]);
    let mut out = Vec::new();
    for y in 0..height / 2 {
        for x in 0..width / 2 {
            for c in 0..4 {
                let sum = at(2 * x, 2 * y, c)
                    + at(2 * x + 1, 2 * y, c)
                    + at(2 * x, 2 * y + 1, c)
                    + at(2 * x + 1, 2 * y + 1, c);
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    out
}

/// Compares blocks of 16 by 16 pixels. Places are rounded to whole pixels, so an edge may
/// be one pixel of the smaller picture away, which changes the mean of its block by up to
/// 16. Anything moved or resized by two pixels or more changes it by up to twice that.
fn assert_look_alike(editor: &mut Editor, at: Duration, what: &str) {
    let full = editor.picture_at(at, FULL).unwrap();
    let half = editor.picture_at(at, HALF).unwrap();
    let full = halved(&full);
    let (width, height) = (HALF.width as usize, HALF.height as usize);
    let mean = |pixels: &[u8], left: usize, top: usize, c: usize| {
        let mut sum = 0;
        for y in top..(top + BLOCK).min(height) {
            for x in left..(left + BLOCK).min(width) {
                sum += i32::from(pixels[(y * width + x) * 4 + c]);
            }
        }
        sum / (BLOCK * BLOCK.min(height - top)) as i32
    };
    for top in (0..height).step_by(BLOCK) {
        for left in (0..width).step_by(BLOCK) {
            for c in 0..3 {
                let (a, b) = (mean(&full, left, top, c), mean(&half.bgra, left, top, c));
                assert!(
                    (a - b).abs() <= 24,
                    "{what}: {a} and {b} in the block at {left}, {top}"
                );
            }
        }
    }
}

/// A tall photo, so that there are borders, with shapes that would show a shift.
fn editor_with_photo(name: &str) -> (Editor, editor::ClipId) {
    let dir = common::folder(name);
    let photo = dir.join("tall.png");
    common::photo(&photo, (360, 480), |x, y| {
        match ((x / 60) % 2, (y / 60) % 2) {
            (0, 0) => common::RED,
            (1, 0) => common::GREEN,
            (0, 1) => common::BLUE,
            _ => common::YELLOW,
        }
    });
    let mut editor = Editor::new().unwrap();
    // A wide card before it: the first photo or video would set the film's shape.
    let card = TitleCard::default();
    let edit = Edit::InsertTitleCard {
        playhead: Duration::ZERO,
        card,
    };
    editor.apply(edit).unwrap();
    editor
        .apply(Edit::SetAspectRatio(editor::AspectRatio::Wide))
        .unwrap();
    let Some(Item::Clip(clip)) = editor.apply(Edit::AddMedia(photo)).unwrap() else {
        panic!("no clip was added");
    };
    (editor, clip)
}

/// Within the photo, which follows the card of three seconds.
const IN_PHOTO: Duration = Duration::from_secs(4);

#[test]
fn every_effect_looks_the_same_in_a_smaller_picture() {
    let (mut editor, clip) = editor_with_photo("resolutions_effects");
    let effects = [
        None,
        Some(Effect::Soft),
        Some(Effect::Dream),
        Some(Effect::OldFilm),
        Some(Effect::FilmNoir),
    ];
    let adjustments = Adjustments {
        brightness: 30,
        contrast: 20,
        saturation: -20,
    };
    editor
        .apply(Edit::SetAdjustments { clip, adjustments })
        .unwrap();
    for effect in effects {
        editor.apply(Edit::SetEffect { clip, effect }).unwrap();
        assert_look_alike(&mut editor, IN_PHOTO, &format!("{effect:?}"));
    }
}

#[test]
fn texts_and_overlays_lie_in_the_same_places_in_a_smaller_picture() {
    let (mut editor, _) = editor_with_photo("resolutions_texts");
    let dir = common::folder("resolutions_texts_overlay");
    let logo = dir.join("logo.png");
    common::photo(&logo, (160, 90), |_, _| common::GREEN);
    editor
        .apply(Edit::AddOverlay {
            path: logo,
            at: IN_PHOTO,
        })
        .unwrap();
    for style in [
        TextStyle::Plain,
        TextStyle::Box,
        TextStyle::LowerThird,
        TextStyle::Big,
    ] {
        let text = Text {
            words: "A long line of words that has to be broken into several lines".into(),
            style,
            ..Text::default()
        };
        let edit = Edit::AddText { at: IN_PHOTO, text };
        let Some(added) = editor.apply(edit).unwrap() else {
            panic!("no text was added");
        };
        assert_look_alike(
            &mut editor,
            IN_PHOTO + Duration::from_secs(1),
            &format!("{style:?}"),
        );
        editor.apply(Edit::Delete(vec![added])).unwrap();
    }
}

#[test]
fn every_transition_looks_the_same_in_a_smaller_picture() {
    let (mut editor, _) = editor_with_photo("resolutions_transitions");
    let card = editor.layout().clips[0].id;
    for kind in TransitionKind::ALL {
        let transition = Some(Transition {
            kind,
            length: Duration::from_secs(1),
        });
        let edit = Edit::SetTransition {
            clip: card,
            transition,
        };
        editor.apply(edit).unwrap();
        // A third into the change from the card of three seconds to the photo.
        assert_look_alike(
            &mut editor,
            Duration::from_millis(2330),
            &format!("{kind:?}"),
        );
    }
}
