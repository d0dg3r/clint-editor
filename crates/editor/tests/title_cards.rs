//! Title cards: clips that show only words on a background.

mod common;

use common::{assert_colour, assert_matches_reference, colour_at};
use editor::{
    AspectRatio, ClipId, ClipKind, Edge, Edit, Editor, Item, Picture, Size, TextStyle, TitleCard,
};
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};
const TEAL: [u8; 3] = [0x1f, 0x5c, 0x63];

fn card(text: &str, style: TextStyle) -> TitleCard {
    TitleCard {
        font: Default::default(),
        animation: Default::default(),
        text: text.into(),
        style,
        background: TEAL,
        colours: Default::default(),
    }
}

fn add(editor: &mut Editor, card: TitleCard) -> ClipId {
    let edit = Edit::InsertTitleCard {
        playhead: Duration::ZERO,
        card,
    };
    let Some(Item::Clip(id)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    id
}

fn shown(card: TitleCard) -> Picture {
    let mut editor = Editor::new().unwrap();
    add(&mut editor, card);
    editor.picture_at(Duration::ZERO, PREVIEW).unwrap()
}

/// Left, top, right, bottom of everything that is not background.
fn drawn(picture: &Picture) -> [u32; 4] {
    let mut bounds = [u32::MAX, u32::MAX, 0, 0];
    for y in 0..picture.size.height {
        for x in 0..picture.size.width {
            if colour_at(picture, x, y)
                .iter()
                .zip(TEAL)
                .any(|(f, b)| f.abs_diff(b) > 30)
            {
                bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x),
                    bounds[3].max(y),
                ];
            }
        }
    }
    assert!(bounds[0] <= bounds[2], "nothing is drawn");
    bounds
}

fn seconds(n: f64) -> Duration {
    Duration::from_secs_f64(n)
}

#[test]
fn a_title_card_is_added_as_the_first_clip_of_a_film() {
    let mut editor = Editor::new().unwrap();
    let id = add(&mut editor, card("Summer", TextStyle::Plain));

    let layout = editor.layout();
    assert_eq!(layout.clips.len(), 1);
    assert_eq!(layout.clips[0].id, id);
    assert_eq!(layout.clips[0].source(), None);
    assert_eq!(layout.length, seconds(3.0));
    assert!(editor.missing().is_empty());
    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    assert_colour(&picture, 8, 8, TEAL);
    assert_colour(&picture, 632, 352, TEAL);
}

#[test]
fn a_title_card_is_inserted_behind_the_clip_at_the_playhead() {
    let mut editor = Editor::new().unwrap();
    let first = add(&mut editor, card("one", TextStyle::Plain));
    let third = add(&mut editor, card("three", TextStyle::Plain));
    let second = add(&mut editor, card("two", TextStyle::Plain));

    let ids: Vec<ClipId> = editor.layout().clips.iter().map(|c| c.id).collect();
    assert_eq!(ids, [first, second, third]);
}

#[test]
fn text_style_and_background_can_be_changed_and_undone() {
    let mut editor = Editor::new().unwrap();
    let clip = add(&mut editor, card("Before", TextStyle::Plain));
    let before = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    let changed = TitleCard {
        font: Default::default(),
        animation: Default::default(),
        text: "After".into(),
        style: TextStyle::Big,
        background: [0x8a, 0x3b, 0x2e],
        colours: Default::default(),
    };

    editor
        .apply(Edit::SetTitleCard {
            clip,
            card: changed.clone(),
        })
        .unwrap();

    assert_eq!(editor.layout().clips[0].kind, ClipKind::TitleCard(changed));
    let after = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    assert_colour(&after, 8, 8, [0x8a, 0x3b, 0x2e]);
    assert_ne!(after.bgra, before.bgra);
    assert!(editor.undo());
    let undone = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    assert_eq!(undone.bgra, before.bgra);
}

#[test]
fn the_length_of_a_title_card_can_be_set() {
    let mut editor = Editor::new().unwrap();
    let first = add(&mut editor, card("one", TextStyle::Plain));
    add(&mut editor, card("two", TextStyle::Plain));
    let set = |editor: &mut Editor, length| {
        editor
            .apply(Edit::SetLength {
                clip: first,
                length,
            })
            .unwrap();
        let layout = editor.layout();
        (layout.clips[0].length, layout.clips[1].start)
    };

    assert_eq!(set(&mut editor, seconds(7.5)), (seconds(7.5), seconds(7.5)));
    // Never so short that it cannot be seen or so long that it is a mistake.
    assert_eq!(set(&mut editor, Duration::ZERO).0, seconds(0.2));
    assert_eq!(set(&mut editor, seconds(1e9)).0, seconds(60.0));
}

#[test]
fn a_dragged_length_is_one_undo_step() {
    let mut editor = Editor::new().unwrap();
    let clip = add(&mut editor, card("one", TextStyle::Plain));
    for length in [4.0, 5.0, 6.0] {
        editor.begin_step();
        let length = seconds(length);
        editor.apply(Edit::SetLength { clip, length }).unwrap();
    }
    editor.end_step();

    assert!(editor.undo());
    assert_eq!(editor.layout().length, seconds(3.0));
}

#[test]
fn title_cards_survive_saving() {
    let dir = common::folder("saved_card");
    let file = dir.join("film.clint");
    let mut editor = Editor::new().unwrap();
    editor.resume(&dir).unwrap();
    let written = card("Grüße\naus Zürich", TextStyle::LowerThird);
    add(&mut editor, written.clone());
    editor.save_as(&file).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&file).unwrap();

    assert_eq!(editor.layout().clips[0].kind, ClipKind::TitleCard(written));
    assert_eq!(editor.layout().length, seconds(3.0));
    assert!(editor.missing().is_empty());
}

#[test]
fn each_style_looks_as_in_its_reference_picture() {
    for (style, name) in [
        (TextStyle::Plain, "card_plain"),
        (TextStyle::Box, "card_box"),
        (TextStyle::LowerThird, "card_lower_third"),
        (TextStyle::Big, "card_big"),
    ] {
        let picture = shown(card("Grüße aus Zürich\nÄÖÜ äöü ß", style));
        assert_matches_reference(&picture, name);
    }
}

#[test]
fn the_fonts_cover_european_alphabets() {
    // Latin with accents, Greek, Cyrillic, Armenian, Georgian.
    let picture = shown(card(
        "Ærø Łódź Įdomu Ħal Þór Ș Ğ İ Ő Ů Ŵ\nΚαλημέρα Ωμέγα\nПривіт Ђурђевдан Ўсё\nԲարեւ Ձեզ\nგამარჯობა",
        TextStyle::Plain,
    ));
    assert_matches_reference(&picture, "card_alphabets");
}

#[test]
fn a_long_line_is_wrapped_and_shown_completely() {
    let long = "A very long line of words that cannot fit across the picture ".repeat(3);
    for style in TextStyle::ALL {
        let [left, top, right, bottom] = drawn(&shown(card(&long, style)));
        assert!(left > 10 && right < 630, "{style:?}: {left}..{right}");
        assert!(top > 0 && bottom < 359, "{style:?}: {top}..{bottom}");
        // Several lines, not one.
        assert!(bottom - top > 70, "{style:?}: only {}", bottom - top);
    }
}

#[test]
fn a_title_card_stays_readable_in_an_upright_film() {
    let upright = AspectRatio::Tall.size(360);
    let long = "A very long line of words that cannot fit across the picture ".repeat(3);
    for style in TextStyle::ALL {
        let mut editor = Editor::new().unwrap();
        add(&mut editor, card(&long, style));
        let tall = Edit::SetAspectRatio(AspectRatio::Tall);
        editor.apply(tall).unwrap();

        let picture = editor.picture_at(Duration::ZERO, upright).unwrap();

        let [left, top, right, bottom] = drawn(&picture);
        assert!(left > 5 && right < 354, "{style:?}: {left}..{right}");
        assert!(top > 0 && bottom < 639, "{style:?}: {top}..{bottom}");
        // Wrapped to the narrow picture, at the same size as in a wide one.
        assert!(bottom - top > 150, "{style:?}: only {}", bottom - top);
    }
}

#[test]
fn a_word_longer_than_a_line_is_broken() {
    let picture = shown(card(&"W".repeat(80), TextStyle::Plain));
    let [left, top, right, bottom] = drawn(&picture);
    assert!(left > 10 && right < 630, "{left}..{right}");
    assert!(bottom - top > 40);
}

#[test]
fn more_lines_than_fit_are_drawn_smaller() {
    let lines: Vec<String> = (1..=30).map(|n| format!("Line {n}")).collect();
    for style in TextStyle::ALL {
        let [_, top, _, bottom] = drawn(&shown(card(&lines.join("\n"), style)));
        assert!(top > 0 && bottom < 359, "{style:?}: {top}..{bottom}");
    }
}

#[test]
fn the_text_keeps_its_place_in_a_larger_picture() {
    let mut editor = Editor::new().unwrap();
    add(
        &mut editor,
        card("Summer at the lake", TextStyle::LowerThird),
    );
    let small = drawn(&editor.picture_at(Duration::ZERO, PREVIEW).unwrap());
    let large = Size {
        width: 1920,
        height: 1080,
    };
    let large = drawn(&editor.picture_at(Duration::ZERO, large).unwrap());

    for (small, large) in small.iter().zip(large) {
        assert!(
            (*small as i64 - large as i64 / 3).abs() <= 3,
            "{small} {large}"
        );
    }
}

#[test]
fn a_card_without_text_shows_only_its_background() {
    let picture = shown(card("  \n", TextStyle::Box));
    assert!(
        picture
            .bgra
            .chunks(4)
            .all(|p| p == [TEAL[2], TEAL[1], TEAL[0], 255])
    );
}

#[test]
fn a_title_card_is_trimmed_and_split_like_a_photo() {
    let mut editor = Editor::new().unwrap();
    let written = card("Chapter", TextStyle::Box);
    let clip = add(&mut editor, written.clone());

    editor
        .apply(Edit::Trim {
            clip,
            edge: Edge::End,
            to: seconds(5.0),
        })
        .unwrap();
    assert_eq!(editor.layout().length, seconds(5.0));
    editor.apply(Edit::Split { at: seconds(2.0) }).unwrap();

    let layout = editor.layout();
    let parts: Vec<_> = layout.clips.iter().map(|c| (&c.kind, c.length)).collect();
    let kind = ClipKind::TitleCard(written);
    assert_eq!(parts, [(&kind, seconds(2.0)), (&kind, seconds(3.0))]);
}
