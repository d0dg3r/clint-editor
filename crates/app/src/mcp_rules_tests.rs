//! What holds for every request of an agent: what the film would not take as asked is
//! refused before anyone is asked, and the question says where and what.

use crate::mcp_change::{self, ChangeRequest};
use editor::{Edit, Editor, TitleCard};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

/// A second of silence as a WAV file.
pub fn second_of_silence() -> Vec<u8> {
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
    wav
}

fn asked(editor: &mut Editor, request: Value) -> Result<String, String> {
    let request: ChangeRequest = serde_json::from_value(request).unwrap();
    mcp_change::asked(&request, editor, Duration::ZERO).map(|(_, question)| question)
}

/// A photo from 0 to 5 s and a title card from 5 to 8 s with a text on the photo.
fn film() -> (Editor, u64, u64, u64) {
    let mut editor = Editor::new().unwrap();
    let picture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../editor/tests/reference/borders_black.png");
    editor.apply(Edit::AddMedia(picture)).unwrap();
    let playhead = Duration::from_secs(4);
    let card = TitleCard {
        text: "End".into(),
        ..TitleCard::default()
    };
    editor
        .apply(Edit::InsertTitleCard { playhead, card })
        .unwrap();
    let text = editor::Text {
        words: "Hello".into(),
        ..Default::default()
    };
    let at = Duration::from_secs(1);
    editor.apply(Edit::AddText { at, text }).unwrap();
    let layout = editor.layout();
    let ids = [
        layout.clips[0].id.number(),
        layout.clips[1].id.number(),
        layout.texts[0].id.number(),
    ];
    (editor, ids[0], ids[1], ids[2])
}

#[test]
fn a_value_outside_its_range_is_refused_with_the_range() {
    let (mut editor, photo, card, text) = film();
    let cases = [
        (
            json!({"kind": "set_shown_part", "clip": photo, "part": [0.0, 0.0, 0.05, 0.05]}),
            "0.2",
        ),
        (
            json!({"kind": "set_shown_part", "clip": photo, "part": [0.9, 0.0, 0.5, 0.5]}),
            "0.2",
        ),
        (
            json!({"kind": "set_text", "text": text, "scale": 99}),
            "0.4 to 3",
        ),
        (
            json!({"kind": "set_text", "text": text, "position_x": 2}),
            "0 to 1",
        ),
        (
            json!({"kind": "set_text", "text": text, "opacity": 101}),
            "0 to 100",
        ),
        (
            json!({"kind": "set_text", "text": text, "length_ms": 90_000}),
            "200 to 60000",
        ),
        (
            json!({"kind": "set_text", "text": text, "fade_in_ms": 9000}),
            "fade_in_ms",
        ),
        (
            json!({"kind": "set_adjustments", "clip": photo, "contrast": 120}),
            "-100 to 100",
        ),
        (
            json!({"kind": "set_length", "clip": card, "length_ms": 10}),
            "200 to 60000",
        ),
        (
            json!({"kind": "set_transition", "clip": photo, "transition": "fade", "length_ms": 2000}),
            "200 to 1500",
        ),
        (
            json!({"kind": "move_clip", "clip": photo, "index": 7}),
            "0 to 1",
        ),
        (
            json!({"kind": "move_text", "text": text, "to_ms": 20_000}),
            "0 to",
        ),
        (
            json!({"kind": "trim", "clip": card, "edge": "end", "to_ms": 100}),
            "200 to 60000",
        ),
        (
            json!({"kind": "add_text", "words": "x", "at_ms": 90_000}),
            "0 to 7000",
        ),
    ];

    for (request, range) in cases {
        let said = asked(&mut editor, request.clone());

        match said {
            Err(said) => assert!(said.contains(range), "{request}: {said}"),
            Ok(question) => panic!("{request} asks: {question}"),
        }
    }
}

#[test]
fn the_wrong_kind_of_clip_is_refused_with_the_right_one() {
    let (mut editor, photo, card, _) = film();
    for (request, said) in [
        (
            json!({"kind": "set_title_card", "clip": photo, "words": "x"}),
            format!("`set_title_card` changes only title cards. Clip {photo} is a photo."),
        ),
        (
            json!({"kind": "rotate", "clip": card}),
            format!("`rotate` changes only videos and photos. Clip {card} is a title card."),
        ),
        (
            json!({"kind": "set_speed", "clip": photo, "speed": "double"}),
            format!("`set_speed` changes only videos. Clip {photo} is a photo."),
        ),
        (
            json!({"kind": "set_effect", "clip": card, "effect": "sepia"}),
            format!("`set_effect` changes only videos and photos. Clip {card} is a title card."),
        ),
    ] {
        assert_eq!(asked(&mut editor, request), Err(said));
    }
}

#[test]
fn a_change_that_changes_nothing_is_not_asked() {
    let (mut editor, photo, card, text) = film();
    for request in [
        json!({"kind": "set_text", "text": text, "words": "Hello", "font": "neutral"}),
        json!({"kind": "set_title_card", "clip": card, "words": "End"}),
        json!({"kind": "set_movement", "clip": photo, "movement": "none"}),
        json!({"kind": "set_shown_part", "clip": photo}),
        json!({"kind": "move_clip", "clip": photo, "index": 0}),
    ] {
        let said = asked(&mut editor, request.clone());

        let nothing = "The film is already like this, so nothing would change.";
        assert_eq!(said, Err(nothing.into()), "{request}");
    }
}

#[test]
fn the_question_says_where_and_what() {
    let (mut editor, photo, card, text) = film();
    for (request, question) in [
        (
            json!({"kind": "set_shown_part", "clip": photo, "part": [0.1, 0.2, 0.5, 0.4]}),
            "Change the photo at 0:02.0. Crop: 50 % wide and 40 % high, 10 % from the left and 20 % from the top.",
        ),
        (
            json!({"kind": "set_movement", "clip": photo, "movement": "zoom_in"}),
            "Change the photo at 0:02.0. Movement: Zoom in.",
        ),
        (
            json!({"kind": "set_text", "text": text, "font": "serif", "text_colour": [255, 210, 74]}),
            "Change the text \"Hello\" at 0:01.0. Font: Serif. Text colour: Yellow.",
        ),
        (
            json!({"kind": "set_title_card", "clip": card, "background": [1, 2, 3]}),
            "Change the title card \"End\" at 0:05.5. Background: #010203.",
        ),
        (
            json!({"kind": "set_text", "text": text, "scale": 1.5}),
            "Change the text \"Hello\" at 0:01.0. Size: 150 %.",
        ),
        (
            json!({"kind": "set_effect", "clip": photo, "effect": "sepia"}),
            "Change the photo at 0:02.0. Effect: Sepia.",
        ),
        (
            json!({"kind": "rotate", "clip": photo}),
            "Turn the photo at 0:02.0 by a quarter clockwise.",
        ),
        (
            json!({"kind": "trim", "clip": card, "edge": "end", "to_ms": 2000}),
            "Change the end of the title card \"End\" at 0:05.5. Length: 2.0 s.",
        ),
        (
            json!({"kind": "set_transition", "clip": photo, "transition": "wipe"}),
            "Change the transition behind the clip at 0:02.0. Kind: Wipe. Length: 1.0 s.",
        ),
        (
            json!({"kind": "delete", "item": "text", "id": text}),
            "Delete the text \"Hello\" at 0:01.0.",
        ),
    ] {
        assert_eq!(asked(&mut editor, request), Ok(question.into()));
    }
}

#[test]
fn a_time_past_what_there_is_is_refused_though_nothing_would_change() {
    let (mut editor, ..) = film();
    let file = std::env::temp_dir().join(format!("clint-past-{}.wav", std::process::id()));
    std::fs::write(&file, second_of_silence()).unwrap();
    let at = Duration::from_secs(1);
    let path = file.clone();
    editor.apply(Edit::AddSound { path, at }).unwrap();
    let sound = editor.layout().sounds[0].id.number();

    let request = json!({"kind": "trim_sound", "sound": sound, "edge": "end", "to_ms": 99_000});
    let said = asked(&mut editor, request);
    std::fs::remove_file(file).unwrap();

    assert_eq!(said, Err("`to_ms` must be from 200 to 1000.".into()));
}

#[test]
fn speech_can_be_asked_of_a_video_with_sound_only() {
    let (mut editor, photo, _, _) = film();

    let refused = asked(
        &mut editor,
        json!({"kind": "recognise_clip", "clip": photo}),
    );

    assert!(refused.unwrap_err().contains("video"));
}

#[test]
fn a_typed_text_lends_its_look_to_nothing() {
    let (mut editor, _, _, text) = film();

    let refused = asked(
        &mut editor,
        json!({"kind": "use_look_for_speech", "text": text}),
    );

    assert!(refused.unwrap_err().contains("typed"));
}

#[test]
fn the_question_about_the_look_for_speech_says_how_many_others_change() {
    let text = |id: u64, words: &str| json!({"id": id, "clip": 1, "point_us": 0, "words": words, "speech": true});
    let project = json!({
        "version": 6,
        "main_track": [{"id": 1, "kind": "title_card", "text": "Hi", "length_us": 3_000_000}],
        "texts": [text(2, "one"), text(3, "two"), text(4, "three")],
        "next_id": 5
    });
    let file = std::env::temp_dir().join(format!("clint-speech-look-{}.clint", std::process::id()));
    std::fs::write(&file, project.to_string()).unwrap();
    let mut editor = Editor::new().unwrap();
    editor.open(&file).unwrap();
    let mut to = editor.layout().texts[0].text.clone();
    to.opacity = 50;
    let id = editor.layout().texts[0].id;
    editor.apply(Edit::SetText { text: id, to }).unwrap();
    let before = editor.layout();

    let question = asked(
        &mut editor,
        json!({"kind": "use_look_for_speech", "text": 2}),
    )
    .unwrap();
    std::fs::remove_file(file).unwrap();

    assert!(
        question.contains("one") && question.contains("Other recognised texts: 2."),
        "{question}"
    );
    assert_eq!(editor.layout(), before, "asking changes nothing");
}
