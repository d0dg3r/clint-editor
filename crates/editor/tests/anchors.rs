//! Texts and the anchor rules of ADR 0001: a text belongs to a point in a clip's content.

mod common;

use editor::{
    AspectRatio, ClipId, Edge, Edit, EditError, Editor, Item, Picture, Size, Text, TextId,
    TextStyle, TitleCard,
};
use std::path::Path;
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn words(words: &str) -> Text {
    Text {
        words: words.into(),
        ..Text::default()
    }
}

fn clip(editor: &mut Editor, edit: Edit) -> ClipId {
    let Some(Item::Clip(id)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    id
}

fn text(editor: &mut Editor, at: Duration, written: &str) -> TextId {
    let edit = Edit::AddText {
        at,
        text: words(written),
    };
    let Some(Item::Text(id)) = editor.apply(edit).unwrap() else {
        panic!("no text was added");
    };
    id
}

/// Two videos of two seconds, the first red, the second blue.
fn two_videos(dir: &Path) -> (Editor, ClipId, ClipId) {
    let mut editor = Editor::new().unwrap();
    let ids = [("red.mp4", common::RED), ("blue.mp4", common::BLUE)].map(|(name, colour)| {
        let file = dir.join(name);
        common::video(&file, (64, 36), 60, common::H264, |_, _, _| colour);
        clip(&mut editor, Edit::AddVideo(file))
    });
    (editor, ids[0], ids[1])
}

/// Two title cards of three seconds: nothing has to be generated.
fn two_cards() -> (Editor, ClipId, ClipId) {
    let mut editor = Editor::new().unwrap();
    let ids = [0, 3000].map(|at| {
        clip(
            &mut editor,
            Edit::InsertTitleCard {
                playhead: ms(at),
                card: TitleCard::default(),
            },
        )
    });
    (editor, ids[0], ids[1])
}

/// Each text as (its anchor clip, where it starts in milliseconds).
fn placed(editor: &Editor) -> Vec<(ClipId, u128)> {
    let layout = editor.layout();
    let texts = layout.texts.iter();
    texts.map(|t| (t.clip, t.start.as_millis())).collect()
}

#[test]
fn a_text_is_added_at_the_playhead_and_belongs_to_the_clip_there() {
    let (mut editor, _, second) = two_cards();
    let id = text(&mut editor, ms(4000), "Hello");

    let layout = editor.layout();
    assert_eq!(layout.texts[0].id, id);
    assert_eq!(layout.texts[0].text.words, "Hello");
    assert_eq!(layout.texts[0].start, ms(4000));
    assert_eq!(layout.texts[0].text.length, ms(3000));
    assert_eq!(layout.texts[0].clip, second);
    assert_eq!(layout.length, ms(6000), "a text does not lengthen the film");
}

#[test]
fn a_text_at_the_very_end_of_the_film_starts_in_the_last_clip() {
    let (mut editor, _, second) = two_cards();
    text(&mut editor, ms(6000), "The end");

    // On its last picture, so that the export shows it too.
    assert_eq!(placed(&editor), [(second, 5966)]);
}

#[test]
fn a_text_needs_a_clip_to_belong_to() {
    let mut editor = Editor::new().unwrap();
    let edit = Edit::AddText {
        at: Duration::ZERO,
        text: words("Alone"),
    };
    assert_eq!(editor.apply(edit), Err(EditError::NoClip));
    assert!(!editor.can_undo());
}

#[test]
fn texts_move_with_their_anchor_clip() {
    let (mut editor, first, second) = two_cards();
    text(&mut editor, ms(4000), "Hello");

    editor
        .apply(Edit::MoveClip {
            clip: second,
            to: 0,
        })
        .unwrap();
    assert_eq!(placed(&editor), [(second, 1000)]);

    // Also when a clip before it gets longer or shorter.
    editor.apply(Edit::MoveClip { clip: first, to: 0 }).unwrap();
    editor
        .apply(Edit::SetLength {
            clip: first,
            length: ms(5000),
        })
        .unwrap();
    assert_eq!(placed(&editor), [(second, 6000)]);
}

#[test]
fn trimming_keeps_a_text_on_the_same_picture() {
    let dir = common::folder("anchor_trim");
    let (mut editor, first, _) = two_videos(&dir);
    text(&mut editor, ms(1500), "Here");
    let trim = |editor: &mut Editor, edge, to| {
        let clip = first;
        editor.apply(Edit::Trim { clip, edge, to }).unwrap();
        placed(editor)
    };

    assert_eq!(trim(&mut editor, Edge::Start, ms(1000)), [(first, 500)]);
    // Its point is cut away: it moves to the clip's new start.
    assert_eq!(trim(&mut editor, Edge::Start, ms(1800)), [(first, 0)]);
    // And back on its picture once that is there again.
    assert_eq!(trim(&mut editor, Edge::Start, ms(0)), [(first, 1500)]);
    assert_eq!(trim(&mut editor, Edge::End, ms(1200)), [(first, 0)]);
}

#[test]
fn splitting_sends_each_text_to_the_half_with_its_point() {
    let (mut editor, first, _) = two_cards();
    text(&mut editor, ms(500), "Before");
    text(&mut editor, ms(1000), "On the cut");
    text(&mut editor, ms(2500), "After");

    let second = clip(&mut editor, Edit::Split { at: ms(1000) });

    assert_eq!(
        placed(&editor),
        [(first, 500), (second, 1000), (second, 2500)]
    );
    // It belongs to that half: the half takes it along.
    editor
        .apply(Edit::MoveClip {
            clip: second,
            to: 0,
        })
        .unwrap();
    assert_eq!(
        placed(&editor),
        [(first, 2500), (second, 0), (second, 1500)]
    );
}

#[test]
fn splitting_a_video_leaves_texts_where_they_are() {
    let dir = common::folder("anchor_split");
    let (mut editor, first, _) = two_videos(&dir);
    text(&mut editor, ms(1500), "Late");
    editor
        .apply(Edit::Trim {
            clip: first,
            edge: Edge::Start,
            to: ms(500),
        })
        .unwrap();

    let second = clip(&mut editor, Edit::Split { at: ms(600) });

    assert_eq!(placed(&editor), [(second, 1000)]);
}

#[test]
fn a_text_whose_point_was_cut_away_goes_to_the_half_it_starts_in() {
    let dir = common::folder("anchor_split_cut");
    let (mut editor, first, _) = two_videos(&dir);
    text(&mut editor, ms(1900), "Trimmed away");
    editor
        .apply(Edit::Trim {
            clip: first,
            edge: Edge::End,
            to: ms(1500),
        })
        .unwrap();

    editor.apply(Edit::Split { at: ms(700) }).unwrap();

    assert_eq!(placed(&editor), [(first, 0)]);
}

#[test]
fn a_moved_text_belongs_to_the_clip_it_now_starts_over() {
    let (mut editor, first, second) = two_cards();
    let id = text(&mut editor, ms(1000), "Hello");

    editor
        .apply(Edit::MoveText {
            text: id,
            to: ms(3500),
        })
        .unwrap();
    assert_eq!(placed(&editor), [(second, 3500)]);

    editor.apply(Edit::MoveClip { clip: first, to: 1 }).unwrap();
    assert_eq!(placed(&editor), [(second, 500)]);
}

#[test]
fn a_deleted_clip_takes_its_texts_along_and_undo_brings_them_back() {
    let (mut editor, first, second) = two_cards();
    let kept = text(&mut editor, ms(500), "Stays");
    text(&mut editor, ms(3500), "Goes");
    text(&mut editor, ms(5000), "Goes too");
    let before = editor.layout();
    assert_eq!(before.anchored_to(second).len(), 2);
    assert_eq!(before.anchored_to(first), [Item::Text(kept)]);

    editor.apply(Edit::Delete(Item::Clip(second))).unwrap();
    assert_eq!(placed(&editor), [(first, 500)]);

    assert!(editor.undo());
    assert_eq!(editor.layout().texts, before.texts);
}

#[test]
fn a_text_can_be_changed_and_deleted() {
    let (mut editor, _, _) = two_cards();
    let id = text(&mut editor, ms(500), "Old");
    let changed = Text {
        words: "New".into(),
        length: ms(1500),
        ..Text::default()
    };

    editor
        .apply(Edit::SetText {
            text: id,
            to: changed.clone(),
        })
        .unwrap();
    assert_eq!(editor.layout().texts[0].text, changed);

    editor.apply(Edit::Delete(Item::Text(id))).unwrap();
    assert!(editor.layout().texts.is_empty());
    assert_eq!(
        editor.apply(Edit::Delete(Item::Text(id))),
        Err(EditError::Gone)
    );
}

#[test]
fn settings_stay_within_what_can_be_shown() {
    let (mut editor, _, _) = two_cards();
    let id = text(&mut editor, ms(500), "Hello");
    let wild = Text {
        length: Duration::ZERO,
        opacity: 500,
        scale: 100.0,
        position: Some([-1.0, f32::NAN]),
        fade_in: ms(9000),
        ..words("Hello")
    };

    editor.apply(Edit::SetText { text: id, to: wild }).unwrap();

    let text = editor.layout().texts[0].text.clone();
    assert_eq!(text.length, ms(200));
    assert_eq!(text.opacity, 100);
    assert_eq!(text.scale, *editor::TEXT_SCALE.end());
    assert_eq!(text.position, Some([0.0, 0.5]));
    assert_eq!(text.fade_in, ms(200));
}

#[test]
fn texts_that_overlap_are_in_lanes_of_their_own() {
    let (mut editor, _, _) = two_cards();
    text(&mut editor, ms(0), "one");
    text(&mut editor, ms(1000), "two");
    text(&mut editor, ms(3000), "three");

    let lanes: Vec<usize> = editor.layout().texts.iter().map(|t| t.lane).collect();
    assert_eq!(lanes, [0, 1, 0]);
}

#[test]
fn texts_and_their_anchors_survive_saving() {
    let dir = common::folder("saved_texts");
    let file = dir.join("film.clint");
    let mut editor = Editor::new().unwrap();
    editor.resume(&dir).unwrap();
    let card = |editor: &mut Editor, at| {
        clip(
            editor,
            Edit::InsertTitleCard {
                playhead: ms(at),
                card: TitleCard::default(),
            },
        )
    };
    card(&mut editor, 0);
    let second = card(&mut editor, 3000);
    let written = Text {
        words: "Grüße\naus Zürich".into(),
        style: TextStyle::LowerThird,
        position: Some([0.25, 0.75]),
        scale: 1.5,
        length: ms(1500),
        opacity: 80,
        fade_in: ms(300),
        fade_out: ms(400),
    };
    let edit = Edit::AddText {
        at: ms(4000),
        text: written.clone(),
    };
    editor.apply(edit).unwrap();
    editor.save_as(&file).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&file).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.texts[0].text, written);
    assert_eq!(placed(&editor), [(second, 4000)]);
    // A new one gets a name of its own.
    let id = text(&mut editor, ms(0), "new");
    assert_ne!(id, editor.layout().texts[0].id);
}

const SIZE: Size = Size {
    width: 320,
    height: 180,
};

fn picture(editor: &Editor, at: Duration) -> Picture {
    editor.film().pictures(SIZE).at(at).unwrap()
}

/// How bright the brightest pixel is.
fn brightest(picture: &Picture) -> u8 {
    let pixels = picture.bgra.chunks(4);
    pixels.map(|p| p[1]).max().unwrap()
}

#[test]
fn a_text_fades_in_and_out_over_the_picture() {
    let (mut editor, _, _) = two_cards();
    let id = text(&mut editor, ms(1000), "HELLO");
    let to = Text {
        length: ms(2000),
        fade_in: ms(1000),
        fade_out: ms(500),
        ..words("HELLO")
    };
    editor.apply(Edit::SetText { text: id, to }).unwrap();

    assert_eq!(brightest(&picture(&editor, ms(900))), 0, "before it");
    let half = brightest(&picture(&editor, ms(1500)));
    assert!((110..145).contains(&half), "half way in: {half}");
    assert_eq!(brightest(&picture(&editor, ms(2200))), 255);
    let leaving = brightest(&picture(&editor, ms(2750)));
    assert!((110..145).contains(&leaving), "half way out: {leaving}");
    assert_eq!(brightest(&picture(&editor, ms(3000))), 0, "after it");
}

#[test]
fn a_text_during_a_fade_looks_as_in_its_reference_picture() {
    let (mut editor, _, _) = two_cards();
    let card = TitleCard {
        text: String::new(),
        background: [0x1f, 0x5c, 0x63],
        ..TitleCard::default()
    };
    let clip = editor.layout().clips[0].id;
    editor.apply(Edit::SetTitleCard { clip, card }).unwrap();
    let id = text(&mut editor, ms(0), "Grüße aus Zürich");
    let to = Text {
        style: TextStyle::Box,
        position: Some([0.35, 0.7]),
        scale: 1.4,
        fade_in: ms(1000),
        ..words("Grüße aus Zürich")
    };
    editor.apply(Edit::SetText { text: id, to }).unwrap();

    common::assert_matches_reference(&picture(&editor, ms(500)), "text_fading");
}

#[test]
fn a_text_lies_where_the_editor_says() {
    let (mut editor, _, _) = two_cards();
    text(&mut editor, ms(0), "Hello");
    let mut shown = editor.layout().texts[0].text.clone();
    let area = editor.text_area(&shown, SIZE).unwrap();
    assert!((area[0] + area[2] / 2.0 - 0.5).abs() < 0.01, "{area:?}");

    shown.position = Some([0.25, 0.75]);
    shown.scale = 2.0;
    let moved = editor.text_area(&shown, SIZE).unwrap();
    assert!((moved[0] + moved[2] / 2.0 - 0.25).abs() < 0.01, "{moved:?}");
    assert!((moved[1] + moved[3] / 2.0 - 0.75).abs() < 0.01, "{moved:?}");
    assert!(moved[2] > area[2] * 1.8 && moved[3] > area[3] * 1.8);

    shown.words = " ".into();
    assert_eq!(editor.text_area(&shown, SIZE), None);
}

#[test]
fn the_player_asks_for_a_new_picture_when_only_a_text_changed() {
    let (mut editor, _, _) = two_cards();
    let mut player = editor::Player::new(editor.film(), SIZE);
    let id = text(&mut editor, ms(500), "Old");
    assert!(player.set_film(editor.film()), "a text was added");

    let to = words("New");
    editor.apply(Edit::SetText { text: id, to }).unwrap();
    assert!(player.set_film(editor.film()), "its words changed");
    assert!(!player.set_film(editor.film()), "nothing changed");
}

#[test]
fn a_text_stays_inside_the_picture_in_every_aspect_ratio() {
    let (mut editor, _, _) = two_cards();
    text(&mut editor, ms(0), "Grüße aus Zürich");
    let mut shown = editor.layout().texts[0].text.clone();
    for ratio in AspectRatio::ALL {
        let size = ratio.size(180);
        for (style, position, scale) in [
            (TextStyle::Plain, Some([0.0, 0.0]), 1.0),
            (TextStyle::Box, Some([1.0, 1.0]), 3.0),
            (TextStyle::Big, Some([1.0, 0.0]), 3.0),
            (TextStyle::LowerThird, None, 3.0),
        ] {
            (shown.style, shown.position, shown.scale) = (style, position, scale);
            let [left, top, width, height] = editor.text_area(&shown, size).unwrap();
            assert!(
                left >= 0.0 && top >= 0.0 && left + width <= 1.001 && top + height <= 1.001,
                "{ratio:?} {style:?}: {left} {top} {width} {height}"
            );
        }
    }
}
