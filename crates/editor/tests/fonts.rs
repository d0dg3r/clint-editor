//! Fonts of texts and of the words on title cards.

mod common;

use common::{added, assert_matches_reference, ms};
use editor::{
    AspectRatio, ClipKind, Edit, Editor, FontSamples, Item, Size, Text, TextFont, TextId,
    TextStyle, TitleCard,
};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

const TEAL: [u8; 3] = [0x1f, 0x5c, 0x63];
const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};

/// An editor whose film is a card without words, with `text` over it.
fn with_text(text: Text) -> (Editor, TextId) {
    let mut editor = Editor::new().unwrap();
    let card = Edit::InsertTitleCard {
        playhead: ms(0),
        card: TitleCard::default(),
    };
    added(&mut editor, card);
    let edit = Edit::AddText { at: ms(0), text };
    let Some(Item::Text(id)) = editor.apply(edit).unwrap() else {
        panic!("no text was added");
    };
    (editor, id)
}

fn words(words: &str, font: TextFont) -> Text {
    Text {
        words: words.into(),
        style: TextStyle::Big,
        font,
        ..Text::default()
    }
}

fn set_font(editor: &mut Editor, id: TextId, font: TextFont) {
    let mut to = editor.layout().text(id).unwrap().text.clone();
    to.font = font;
    editor.apply(Edit::SetText { text: id, to }).unwrap();
}

#[test]
fn every_font_draws_the_words_in_a_look_of_its_own() {
    let (mut editor, id) = with_text(words("Hamburg", TextFont::Neutral));

    let shown: Vec<Vec<u8>> = TextFont::ALL
        .into_iter()
        .map(|font| {
            set_font(&mut editor, id, font);
            editor.picture_at(ms(1000), PREVIEW).unwrap().bgra
        })
        .collect();

    for (i, picture) in shown.iter().enumerate() {
        let same = shown[i + 1..].iter().position(|other| other == picture);
        assert_eq!(same, None, "{:?}", TextFont::ALL[i]);
    }
}

/// A character no font has: what is drawn for it is what a missing letter looks like.
const MISSING: &str = "\u{E000}";
const HEIGHT: u32 = 64;

/// The Latin letters the neutral font has, and what else German needs.
fn letters(samples: &mut FontSamples) -> Vec<char> {
    let missing = samples.sample(TextFont::Neutral, MISSING, HEIGHT);
    let latin = [
        0x41..=0x5A,
        0x61..=0x7A,
        0xC0..=0x2AF,
        0x1E00..=0x1EFF,
        0x2C60..=0x2C7F,
        0xA720..=0xA7FF,
    ];
    let mut letters: Vec<char> = latin
        .into_iter()
        .flatten()
        .filter_map(char::from_u32)
        .filter(|c| c.is_alphabetic())
        .filter(|c| samples.sample(TextFont::Neutral, &c.to_string(), HEIGHT) != missing)
        .collect();
    letters.extend("ÄÖÜäöüßẞ„“‚‘»«–…€".chars());
    letters
}

#[test]
fn every_font_has_a_shape_for_every_latin_letter_of_the_neutral_one() {
    let mut samples = FontSamples::new();
    let letters = letters(&mut samples);
    // Latin-1 and the extended blocks, not only the alphabet.
    assert!(letters.len() > 800, "{}", letters.len());

    for font in TextFont::ALL {
        let missing = [
            samples.sample(font, MISSING, HEIGHT),
            samples.sample(TextFont::Neutral, MISSING, HEIGHT),
        ];
        let lacking: String = letters
            .iter()
            .filter(|letter| {
                let shown = samples.sample(font, &letter.to_string(), HEIGHT);
                missing.contains(&shown) || shown.is_none_or(|s| s.cover.iter().all(|&c| c == 0))
            })
            .collect();
        assert_eq!(lacking, "", "{font:?}");
    }
}

/// Whether the font's file has a shape for this one character, read from the file itself.
fn in_file(font: TextFont, letter: char) -> bool {
    let file = match font {
        TextFont::Neutral => "NotoSans-SemiBold",
        TextFont::Serif => "NotoSerif-SemiBold",
        TextFont::Handwriting => "Caveat-Variable",
        TextFont::Poster => "Anton-Regular",
        TextFont::Rounded => "Nunito-Variable",
        TextFont::Typewriter => "CourierPrime-Bold",
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fonts/{file}.ttf"));
    let data = std::fs::read(path).unwrap();
    let face = ttf_parser::Face::parse(&data, 0).unwrap();
    face.glyph_index(letter).is_some()
}

#[test]
fn every_letter_comes_whole_from_one_font_however_it_is_spelled() {
    let mut samples = FontSamples::new();
    let letters = letters(&mut samples);

    for font in TextFont::ALL {
        let (mut spelled, mut pieced) = (String::new(), String::new());
        for &letter in &letters {
            let composed = letter.to_string();
            let decomposed: String = composed.nfd().collect();
            let shown = samples.sample(font, &composed, HEIGHT);
            if composed != decomposed && samples.sample(font, &decomposed, HEIGHT) != shown {
                spelled.push(letter);
            }
            // A letter the font has no shape for is the neutral font's, accents and all.
            if !in_file(font, letter)
                && shown != samples.sample(TextFont::Neutral, &composed, HEIGHT)
            {
                pieced.push(letter);
            }
        }
        assert_eq!(
            spelled, "",
            "{font:?} draws these differently when decomposed"
        );
        assert_eq!(pieced, "", "{font:?} pieces these together");
    }
}

#[test]
fn an_accent_no_letter_is_made_with_comes_with_its_letter_from_the_neutral_font() {
    let mut samples = FontSamples::new();

    for font in TextFont::ALL {
        for letter in ["q\u{302}", "\u{1ECB}\u{302}"] {
            let neutral = samples.sample(TextFont::Neutral, letter, HEIGHT);
            assert_eq!(
                samples.sample(font, letter, HEIGHT),
                neutral,
                "{font:?} {letter}"
            );
        }
    }
}

#[test]
fn letters_spelled_in_pieces_leave_the_others_their_size() {
    let mut samples = FontSamples::new();
    let words = "Ẩn Ưu Ärger A B a o u";
    let decomposed: String = words.nfd().collect();

    for font in TextFont::ALL {
        let composed = samples.sample(font, words, HEIGHT);
        assert_eq!(
            samples.sample(font, &decomposed, HEIGHT),
            composed,
            "{font:?}"
        );
    }
}

#[test]
fn a_letter_a_font_lacks_is_the_neutral_one_also_within_a_word() {
    let mut samples = FontSamples::new();
    let mut width = |font, words: &str| samples.sample(font, words, HEIGHT).unwrap().width as i64;
    // Neither has the capital sharp s. Within a word it is as wide as on its own.
    for font in [TextFont::Handwriting, TextFont::Typewriter] {
        let inside = width(font, "nẞn") - width(font, "nn");
        let alone = width(font, "ẞẞ") - width(font, "ẞ");
        assert!((inside - alone).abs() <= 1, "{font:?}: {inside} {alone}");
    }
    let mut samples = FontSamples::new();
    assert_eq!(
        samples.sample(TextFont::Typewriter, "ẞ", HEIGHT),
        samples.sample(TextFont::Neutral, "ẞ", HEIGHT),
    );
}

fn card(font: TextFont) -> TitleCard {
    TitleCard {
        text: "Hamburg".into(),
        background: TEAL,
        font,
        ..TitleCard::default()
    }
}

#[test]
fn a_title_card_takes_another_font_too() {
    let mut editor = Editor::new().unwrap();
    let id = added(
        &mut editor,
        Edit::InsertTitleCard {
            playhead: ms(0),
            card: card(TextFont::Neutral),
        },
    );
    let before = editor.picture_at(ms(1000), PREVIEW).unwrap().bgra;

    let card = card(TextFont::Serif);
    editor.apply(Edit::SetTitleCard { clip: id, card }).unwrap();

    assert_ne!(editor.picture_at(ms(1000), PREVIEW).unwrap().bgra, before);
}

#[test]
fn picking_a_style_keeps_the_chosen_font() {
    let mut text = words("Hamburg", TextFont::Rounded);
    text.restyle(TextStyle::Box);
    assert_eq!(text.font, TextFont::Rounded);

    let mut title = card(TextFont::Poster);
    title.restyle(TextStyle::LowerThird);
    assert_eq!(title.font, TextFont::Poster);
}

#[test]
fn undo_and_redo_restore_the_font() {
    let (mut editor, id) = with_text(words("Hamburg", TextFont::Neutral));
    let before = editor.picture_at(ms(1000), PREVIEW).unwrap().bgra;
    set_font(&mut editor, id, TextFont::Typewriter);
    let after = editor.picture_at(ms(1000), PREVIEW).unwrap().bgra;

    editor.undo();
    assert_eq!(editor.picture_at(ms(1000), PREVIEW).unwrap().bgra, before);
    editor.redo();
    assert_eq!(editor.picture_at(ms(1000), PREVIEW).unwrap().bgra, after);
}

#[test]
fn fonts_survive_saving_and_opening() {
    let project = common::folder("fonts_saved").join("film.clint");
    let (mut editor, _) = with_text(words("Hamburg", TextFont::Handwriting));
    let clip = editor.layout().clips[0].id;
    let card = card(TextFont::Serif);
    editor.apply(Edit::SetTitleCard { clip, card }).unwrap();
    editor.save_as(&project).unwrap();

    let mut opened = Editor::new().unwrap();
    opened.open(&project).unwrap();

    assert_eq!(opened.layout().clips, editor.layout().clips);
    assert_eq!(opened.layout().texts, editor.layout().texts);
    assert_eq!(opened.layout().texts[0].text.font, TextFont::Handwriting);
}

#[test]
fn a_project_from_before_fonts_could_be_chosen_has_the_neutral_one() {
    let project = common::folder("fonts_older").join("old.clint");
    let old = serde_json::json!({
        "version": 4,
        "main_track": [{
            "id": 1, "kind": "title_card", "text": "HHHH", "style": "box",
            "background": TEAL, "length_us": 3_000_000,
        }],
        "texts": [{ "id": 2, "clip": 1, "point_us": 0, "words": "below" }],
        "next_id": 2,
    });
    std::fs::write(&project, old.to_string()).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();

    let layout = editor.layout();
    let ClipKind::TitleCard(opened) = &layout.clips[0].kind else {
        panic!("not a title card");
    };
    assert_eq!(opened.font, TextFont::Neutral);
    assert_eq!(layout.texts[0].text.font, TextFont::Neutral);
}

#[test]
fn copies_and_parts_keep_their_font() {
    let (mut editor, _) = with_text(words("Hamburg", TextFont::Rounded));
    let clip = editor.layout().clips[0].id;
    let card = card(TextFont::Poster);
    editor.apply(Edit::SetTitleCard { clip, card }).unwrap();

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
        assert_eq!(card.font, TextFont::Poster);
    }
    assert!(layout.texts.len() > 1);
    assert!(
        layout
            .texts
            .iter()
            .all(|t| t.text.font == TextFont::Rounded)
    );
}

/// A film of a card with one text in each font below each other.
fn specimen() -> Editor {
    let mut editor = Editor::new().unwrap();
    let card = TitleCard {
        background: TEAL,
        ..TitleCard::default()
    };
    let edit = Edit::InsertTitleCard {
        playhead: ms(0),
        card,
    };
    added(&mut editor, edit);
    for (i, font) in TextFont::ALL.into_iter().enumerate() {
        let text = Text {
            words: "Fürs Straßenfest ẞ".into(),
            font,
            position: Some([0.5, (i as f32 + 0.5) / 6.0]),
            ..Text::default()
        };
        editor.apply(Edit::AddText { at: ms(0), text }).unwrap();
    }
    editor
}

#[test]
fn the_fonts_look_as_they_did() {
    let shown = specimen().picture_at(ms(1000), PREVIEW).unwrap();

    assert_matches_reference(&shown, "fonts");
}

#[test]
fn the_fonts_fit_an_upright_film() {
    let mut editor = specimen();
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Tall))
        .unwrap();

    let size = Size {
        width: 360,
        height: 640,
    };
    let shown = editor.picture_at(ms(1000), size).unwrap();

    assert_matches_reference(&shown, "fonts_upright");
}

#[test]
fn letters_a_font_lacks_are_as_large_as_in_the_others() {
    let editor = Editor::new().unwrap();
    // How much wider four more letters that the handwriting lacks make a text.
    let widening = |font| {
        let width = |letters| {
            let text = words(&"Ợ".repeat(letters), font);
            editor.text_area(&text, PREVIEW).unwrap()[2]
        };
        width(8) - width(4)
    };

    let (handwritten, neutral) = (widening(TextFont::Handwriting), widening(TextFont::Neutral));

    assert!(
        (handwritten / neutral - 1.0).abs() < 0.08,
        "{handwritten} against {neutral}"
    );
}
