//! Colours of texts and of the words on title cards.

mod common;

use common::{added, assert_colour, assert_matches_reference, colour_at, ms};
use editor::{
    AspectRatio, Background, ClipKind, Colours, Edit, Editor, Item, Picture, Size, Text, TextStyle,
    TitleCard,
};

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};
const UPRIGHT: Size = Size {
    width: 360,
    height: 640,
};
const TEAL: [u8; 3] = [0x1f, 0x5c, 0x63];
const RED: [u8; 3] = [230, 40, 40];
const YELLOW: [u8; 3] = [240, 220, 40];
const WHITE: [u8; 3] = [255; 3];

fn colours(text: Option<[u8; 3]>, background: Option<Background>) -> Colours {
    Colours { text, background }
}

fn chosen() -> Colours {
    colours(Some(RED), Some(Background::Colour(YELLOW)))
}

fn card(style: TextStyle, colours: Colours) -> TitleCard {
    TitleCard {
        font: Default::default(),
        animation: Default::default(),
        text: "HHHH".into(),
        style,
        background: TEAL,
        colours,
    }
}

/// An editor whose film is one title card.
fn with_card(card: TitleCard) -> Editor {
    let mut editor = Editor::new().unwrap();
    let edit = Edit::InsertTitleCard {
        playhead: ms(0),
        card,
    };
    added(&mut editor, edit);
    editor
}

/// An editor whose film is a card without words, with `text` over it.
fn with_text(text: Text) -> (Editor, editor::TextId) {
    let mut editor = with_card(TitleCard {
        background: TEAL,
        ..TitleCard::default()
    });
    let edit = Edit::AddText { at: ms(0), text };
    let Some(Item::Text(id)) = editor.apply(edit).unwrap() else {
        panic!("no text was added");
    };
    (editor, id)
}

fn text(style: TextStyle, colours: Colours) -> Text {
    Text {
        words: "HHHH".into(),
        style,
        colours,
        ..Text::default()
    }
}

fn picture(editor: &mut Editor) -> Picture {
    editor.picture_at(ms(1000), PREVIEW).unwrap()
}

/// How many pixels are about this colour.
fn count(picture: &Picture, colour: [u8; 3]) -> usize {
    let close = |x, y| {
        let found = colour_at(picture, x, y);
        found.iter().zip(colour).all(|(f, c)| f.abs_diff(c) <= 12)
    };
    let size = picture.size;
    (0..size.height)
        .flat_map(|y| (0..size.width).map(move |x| (x, y)))
        .filter(|&(x, y)| close(x, y))
        .count()
}

#[test]
fn the_words_of_a_text_are_drawn_in_the_chosen_colour() {
    let (mut editor, _) = with_text(text(TextStyle::Big, colours(Some(RED), None)));

    let shown = picture(&mut editor);

    assert!(count(&shown, RED) > 500);
    assert_eq!(count(&shown, WHITE), 0);
}

#[test]
fn a_chosen_background_lies_behind_the_words_of_every_style() {
    for style in TextStyle::ALL {
        let (mut editor, _) = with_text(text(style, chosen()));

        let shown = picture(&mut editor);

        assert!(count(&shown, YELLOW) > 1000, "{style:?}");
        assert!(count(&shown, RED) > 200, "{style:?}");
    }
}

#[test]
fn the_box_of_a_style_can_be_taken_away() {
    let without = colours(None, Some(Background::Without));
    let (mut editor, _) = with_text(text(TextStyle::LowerThird, without));

    let shown = picture(&mut editor);

    assert_eq!(count(&shown, WHITE), 0);
    // The dark words are still there.
    assert!(count(&shown, TextStyle::LowerThird.own_colours().0) > 100);
}

#[test]
fn a_style_has_its_own_colours_until_others_are_chosen() {
    assert_eq!(TextStyle::Plain.own_colours(), (WHITE, None));
    assert_eq!(
        TextStyle::LowerThird.own_colours(),
        ([0x18, 0x22, 0x26], Some(WHITE))
    );
    assert_eq!(TextStyle::Box.own_colours(), (WHITE, Some([0, 0, 0])));
}

#[test]
fn picking_a_style_forgets_the_chosen_colours() {
    let mut words = text(TextStyle::Big, chosen());
    words.restyle(TextStyle::Box);
    assert_eq!(words.style, TextStyle::Box);
    assert_eq!(words.colours, Colours::default());

    let mut title = card(TextStyle::Big, chosen());
    title.restyle(TextStyle::Big);
    assert_eq!(title.colours, Colours::default());
    // The colour of the card is not one of the style's.
    assert_eq!(title.background, TEAL);
}

#[test]
fn the_words_of_a_title_card_have_colours_too() {
    let mut editor = with_card(card(TextStyle::Plain, chosen()));

    let shown = picture(&mut editor);

    assert_colour(&shown, 8, 8, TEAL);
    assert!(count(&shown, YELLOW) > 1000);
    assert!(count(&shown, RED) > 200);
    assert_matches_reference(&shown, "title_card_colours");
}

#[test]
fn coloured_texts_fit_an_upright_film() {
    let (mut editor, _) = with_text(text(TextStyle::Big, chosen()));
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Tall))
        .unwrap();

    let shown = editor.picture_at(ms(1000), UPRIGHT).unwrap();

    assert_matches_reference(&shown, "text_colours_upright");
}

#[test]
fn trying_several_colours_is_one_step_that_undo_and_redo_restore() {
    let (mut editor, id) = with_text(text(TextStyle::Plain, Colours::default()));
    let before = picture(&mut editor);

    for colour in [YELLOW, WHITE, RED] {
        let mut to = editor.layout().text(id).unwrap().text.clone();
        to.colours.text = Some(colour);
        editor.begin_step();
        editor.apply(Edit::SetText { text: id, to }).unwrap();
    }
    editor.end_step();
    let after = picture(&mut editor);
    assert!(count(&after, RED) > 100);

    editor.undo();
    assert_eq!(
        editor.layout().text(id).unwrap().text.colours,
        Colours::default()
    );
    assert_eq!(picture(&mut editor).bgra, before.bgra);
    editor.redo();
    assert_eq!(picture(&mut editor).bgra, after.bgra);
}

#[test]
fn colours_survive_saving_and_opening() {
    let dir = common::folder("colours_saved");
    let project = dir.join("film.clint");
    let mut editor = with_card(card(
        TextStyle::Box,
        colours(Some(RED), Some(Background::Without)),
    ));
    let edit = Edit::AddText {
        at: ms(0),
        text: text(TextStyle::Plain, chosen()),
    };
    editor.apply(edit).unwrap();
    editor.save_as(&project).unwrap();

    let mut opened = Editor::new().unwrap();
    opened.open(&project).unwrap();

    assert_eq!(opened.layout().clips, editor.layout().clips);
    assert_eq!(opened.layout().texts, editor.layout().texts);
    assert_eq!(opened.layout().texts[0].text.colours, chosen());
}

#[test]
fn a_project_from_before_colours_could_be_chosen_looks_as_it_did() {
    let dir = common::folder("colours_older");
    let project = dir.join("old.clint");
    let old = serde_json::json!({
        "version": 4,
        "main_track": [{
            "id": 1, "kind": "title_card", "text": "HHHH", "style": "box",
            "background": TEAL, "length_us": 3_000_000,
        }],
        "texts": [{
            "id": 2, "clip": 1, "point_us": 0, "words": "below", "style": "lower_third",
        }],
        "next_id": 2,
    });
    std::fs::write(&project, old.to_string()).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();

    let layout = editor.layout();
    let ClipKind::TitleCard(opened) = &layout.clips[0].kind else {
        panic!("not a title card");
    };
    assert_eq!(opened.colours, Colours::default());
    assert_eq!(layout.texts[0].text.colours, Colours::default());
}

#[test]
fn copies_and_parts_keep_their_colours() {
    let mut editor = with_card(card(TextStyle::Plain, chosen()));
    let clip = editor.layout().clips[0].id;
    let edit = Edit::AddText {
        at: ms(0),
        text: text(TextStyle::Box, chosen()),
    };
    editor.apply(edit).unwrap();

    editor.apply(Edit::Split { at: ms(1500) }).unwrap();
    editor.apply(Edit::Duplicate { clips: vec![clip] }).unwrap();
    editor.copy(&[Item::Clip(clip)]);
    editor.apply(Edit::Paste { at: ms(5000) }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.clips.len(), 4);
    for clip in &layout.clips {
        let ClipKind::TitleCard(card) = &clip.kind else {
            panic!("not a title card");
        };
        assert_eq!(card.colours, chosen());
    }
    assert_eq!(layout.texts.len(), 3);
    assert!(layout.texts.iter().all(|t| t.text.colours == chosen()));
}
