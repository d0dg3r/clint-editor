//! After a comment sound is on the film, Whisper writes what was said as texts.
//! The stand-in programs are shell scripts, as the export stand-ins are.

#![cfg(unix)]

mod common;

use common::{ms, started, two_cards};
use editor::{
    Background, Colours, Edit, Editor, Item, RecognitionError, SoundId, Text, TextFont, TextStyle,
};
use std::path::{Path, PathBuf};

fn tone(path: PathBuf, seconds: u32) -> PathBuf {
    // A tone that comes and goes like syllables, which stands out as speech does.
    let source =
        format!("aevalsrc='0.5*sin(2*PI*500*t)*(0.55+0.45*sin(2*PI*4*t))':s=48000:d={seconds}");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", &source, "-c:a", "pcm_s16le", "-y"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg failed for {path:?}");
    path
}

fn stand_in(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/media")
        .join(name)
}

fn with_whisper(editor: &mut Editor, dir: &Path) {
    let model = dir.join("ggml-base.bin");
    std::fs::write(&model, b"stand-in model").unwrap();
    editor.use_whisper(stand_in("whisper-stretches.sh"));
    editor.use_whisper_model(model);
}

fn comment(editor: &mut Editor, path: &Path, at: u64) -> SoundId {
    let edit = Edit::AddComment {
        path: path.to_owned(),
        at: ms(at),
    };
    let Some(Item::Sound(id)) = editor.apply(edit).unwrap() else {
        panic!("no comment sound was added");
    };
    id
}

/// A recording places the sound and writes its texts as one undo step.
fn recorded(editor: &mut Editor, path: &Path, at: u64) -> SoundId {
    editor.begin_step();
    let id = comment(editor, path, at);
    editor.apply(Edit::RecogniseComment { sound: id }).unwrap();
    editor.end_step();
    id
}

#[test]
fn recognised_stretches_become_texts_as_long_as_the_stretch() {
    let dir = common::folder("recognition_stretches");
    let (mut editor, _, second) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);

    recorded(&mut editor, &file, 4000);

    let layout = editor.layout();
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hello");
    assert_eq!(layout.texts[0].start, ms(4000));
    assert_eq!(layout.texts[0].text.length, ms(800));
    assert_eq!(layout.texts[0].text.animation, editor::Animation::None);
    assert_eq!(layout.texts[0].clip, second);
    assert_eq!(layout.texts[1].text.words, "there");
    assert_eq!(layout.texts[1].start, ms(4800));
    assert_eq!(layout.texts[1].text.length, ms(1200));
    assert_eq!(layout.texts[1].clip, second);
    let look = Text::default();
    for placed in &layout.texts {
        assert_eq!(placed.text.style, look.style);
        assert_eq!(placed.text.position, look.position);
        assert_eq!(placed.text.scale, look.scale);
        assert_eq!(placed.text.opacity, look.opacity);
        assert_eq!(placed.text.fade_in, look.fade_in);
        assert_eq!(placed.text.fade_out, look.fade_out);
    }
}

#[test]
fn a_recognised_text_can_be_edited_like_any_other_text() {
    let dir = common::folder("recognition_edit");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    recorded(&mut editor, &file, 4000);

    let id = editor.layout().texts[0].id;
    let mut words = editor.layout().texts[0].text.clone();
    words.words = "Hallo".into();
    editor
        .apply(Edit::SetText {
            text: id,
            to: words,
        })
        .unwrap();

    assert_eq!(editor.layout().texts[0].text.words, "Hallo");
}

#[test]
fn recognition_failure_leaves_the_sound_and_adds_no_texts() {
    let dir = common::folder("recognition_failed");
    let (mut editor, _, second) = two_cards();
    with_whisper(&mut editor, &dir);
    editor.use_whisper(stand_in("failing-whisper.sh"));
    let file = tone(dir.join("spoken.wav"), 2);

    recorded(&mut editor, &file, 4000);

    assert_eq!(editor.layout().sounds.len(), 1);
    assert_eq!(editor.layout().sounds[0].clip, Some(second));
    assert!(editor.layout().texts.is_empty());
    assert_eq!(editor.recognition_problem(), Some(RecognitionError::Failed));
}

#[test]
fn a_missing_program_leaves_the_sound_and_adds_no_texts() {
    let dir = common::folder("recognition_no_program");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    editor.use_whisper(dir.join("no-such-whisper"));
    let file = tone(dir.join("spoken.wav"), 2);

    recorded(&mut editor, &file, 4000);

    assert_eq!(editor.layout().sounds.len(), 1);
    assert!(editor.layout().texts.is_empty());
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::NoProgram)
    );
}

#[test]
fn a_failed_first_download_leaves_the_sound_and_adds_no_texts() {
    let dir = common::folder("recognition_download");
    let data = dir.join("data");
    let mut editor = started(&data);
    editor
        .apply(Edit::InsertTitleCard {
            playhead: ms(0),
            card: editor::TitleCard::default(),
        })
        .unwrap();
    editor.use_whisper(stand_in("whisper-stretches.sh"));
    editor.use_whisper_model_url("http://127.0.0.1:1/ggml-base.bin");
    let file = tone(dir.join("spoken.wav"), 2);

    recorded(&mut editor, &file, 0);

    assert_eq!(editor.layout().sounds.len(), 1);
    assert!(editor.layout().texts.is_empty());
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::Download)
    );
    assert!(!data.join("whisper").join("ggml-base.bin").is_file());
}

#[test]
fn a_failed_model_check_leaves_the_sound_and_adds_no_texts() {
    let dir = common::folder("recognition_model_check");
    let data = dir.join("data");
    let mut editor = started(&data);
    editor
        .apply(Edit::InsertTitleCard {
            playhead: ms(0),
            card: editor::TitleCard::default(),
        })
        .unwrap();
    editor.use_whisper(stand_in("whisper-stretches.sh"));
    let model = data.join("whisper").join("ggml-base.bin");
    std::fs::create_dir_all(model.parent().unwrap()).unwrap();
    std::fs::write(&model, b"not the model").unwrap();
    let file = tone(dir.join("spoken.wav"), 2);

    recorded(&mut editor, &file, 0);

    assert_eq!(editor.layout().sounds.len(), 1);
    assert!(editor.layout().texts.is_empty());
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::ModelCheck)
    );
}

#[test]
fn a_download_does_not_write_where_another_one_does() {
    let dir = common::folder("recognition_two_downloads");
    let data = dir.join("data");
    let mut editor = started(&data);
    editor
        .apply(Edit::InsertTitleCard {
            playhead: ms(0),
            card: editor::TitleCard::default(),
        })
        .unwrap();
    editor.use_whisper(stand_in("whisper-stretches.sh"));
    let served = dir.join("served.bin");
    std::fs::write(&served, b"not the model").unwrap();
    editor.use_whisper_model_url(format!("file://{}", served.display()));
    // What another download under way would be in the way of.
    let folder = data.join("whisper");
    std::fs::create_dir_all(folder.join("ggml-base.part")).unwrap();
    let file = tone(dir.join("spoken.wav"), 2);

    recorded(&mut editor, &file, 0);

    // The file came through, and is only found to be the wrong one.
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::ModelCheck)
    );
}

#[test]
fn with_the_model_present_recognition_needs_no_network() {
    let dir = common::folder("recognition_offline");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    editor.use_whisper_model_url("http://127.0.0.1:1/ggml-base.bin");
    let file = tone(dir.join("spoken.wav"), 2);

    recorded(&mut editor, &file, 4000);

    assert_eq!(editor.layout().texts.len(), 2);
    assert_eq!(editor.recognition_problem(), None);
}

#[test]
fn recording_the_sound_and_its_texts_are_one_undo_step() {
    let dir = common::folder("recognition_undo");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    recorded(&mut editor, &file, 4000);
    assert_eq!(editor.layout().sounds.len(), 1);
    assert_eq!(editor.layout().texts.len(), 2);

    assert!(editor.undo());
    assert!(editor.layout().sounds.is_empty());
    assert!(editor.layout().texts.is_empty());
    assert!(editor.redo());
    assert_eq!(editor.layout().sounds.len(), 1);
    assert_eq!(editor.layout().texts.len(), 2);
}

#[test]
fn the_project_remembers_which_texts_came_from_which_comment() {
    let dir = common::folder("recognition_from_sound");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let first = tone(dir.join("one.wav"), 2);
    let second = tone(dir.join("two.wav"), 2);
    let one = recorded(&mut editor, &first, 500);
    let two = recorded(&mut editor, &second, 4000);

    let layout = editor.layout();
    assert_eq!(layout.texts.len(), 4);
    assert!(
        layout
            .texts
            .iter()
            .take(2)
            .all(|text| text.from_sound == Some(one))
    );
    assert!(
        layout
            .texts
            .iter()
            .skip(2)
            .all(|text| text.from_sound == Some(two))
    );
}

#[test]
fn saving_and_opening_keeps_the_texts_of_a_comment() {
    let dir = common::folder("recognition_saved");
    let (mut editor, _, second) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = recorded(&mut editor, &file, 4000);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    assert_eq!(json["version"], 6);

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    let layout = reopened.layout();
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hello");
    assert_eq!(layout.texts[0].clip, second);
    assert_eq!(layout.texts[0].from_sound, Some(sound));
    assert_eq!(layout.texts[1].from_sound, Some(sound));
}

#[test]
fn an_older_project_without_comment_texts_still_opens() {
    let dir = common::folder("recognition_older");
    let project = dir.join("old.clint");
    let old = serde_json::json!({
        "version": 1,
        "main_track": [{
            "id": 1,
            "kind": "title_card",
            "text": "Hi",
            "length_us": 3_000_000
        }],
        "next_id": 1
    });
    std::fs::write(&project, old.to_string()).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();

    assert_eq!(editor.layout().clips.len(), 1);
    assert!(editor.layout().texts.is_empty());
}

#[test]
fn an_ordinary_added_sound_is_not_recognised() {
    let dir = common::folder("recognition_ordinary");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("voice-over.wav"), 2);

    editor
        .apply(Edit::AddSound {
            path: file,
            at: ms(1000),
        })
        .unwrap();

    assert_eq!(editor.layout().sounds.len(), 1);
    assert!(editor.layout().sounds[0].clip.is_none());
    assert!(editor.layout().texts.is_empty());
}

/// An agent sets a comment: it is pinned and marked, and texts wait for recognition.
#[test]
fn an_agent_set_comment_is_pinned_and_not_recognised_until_asked() {
    let dir = common::folder("recognition_agent_set");
    let (mut editor, _, second) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);

    let sound = comment(&mut editor, &file, 4000);

    let layout = editor.layout();
    assert_eq!(layout.sounds.len(), 1);
    assert_eq!(layout.sounds[0].clip, Some(second));
    assert!(layout.sounds[0].comment);
    assert!(layout.texts.is_empty());

    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hello");
    assert_eq!(layout.texts[0].clip, second);
    assert!(
        layout
            .texts
            .iter()
            .all(|text| text.from_sound == Some(sound))
    );
}

/// Recognition on a comment set from a sound file writes texts, without a microphone.
#[test]
fn recognition_writes_texts_for_a_comment_set_from_a_sound_file() {
    let dir = common::folder("recognition_from_file");
    let (mut editor, _, second) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = comment(&mut editor, &file, 4000);

    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.sounds[0].clip, Some(second));
    assert!(layout.sounds[0].comment);
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hello");
    assert_eq!(layout.texts[0].clip, second);
    assert_eq!(layout.texts[1].text.words, "there");
    assert!(
        layout
            .texts
            .iter()
            .all(|text| text.from_sound == Some(sound))
    );
}

/// An ordinary sound from a file is not recognised, even if recognition is asked for.
#[test]
fn an_ordinary_sound_set_from_a_file_is_not_recognised() {
    let dir = common::folder("recognition_ordinary_file");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("music.wav"), 2);
    let Some(Item::Sound(sound)) = editor
        .apply(Edit::AddSound {
            path: file,
            at: ms(1000),
        })
        .unwrap()
    else {
        panic!("no sound was added");
    };

    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    assert_eq!(editor.layout().sounds.len(), 1);
    assert!(editor.layout().sounds[0].clip.is_none());
    assert!(!editor.layout().sounds[0].comment);
    assert!(editor.layout().texts.is_empty());
}

#[test]
fn a_silent_recording_still_adds_nothing() {
    let dir = common::folder("recognition_silent");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = dir.join("silent.wav");
    let status = common::tool("ffmpeg")
        .args([
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "1",
            "-c:a",
            "pcm_s16le",
            "-y",
        ])
        .arg(&file)
        .status()
        .unwrap();
    assert!(status.success());

    let edit = Edit::AddComment {
        path: file,
        at: ms(1000),
    };
    assert_eq!(editor.apply(edit), Err(editor::EditError::Silent));
    assert!(editor.layout().sounds.is_empty());
    assert!(editor.layout().texts.is_empty());
}

#[test]
fn texts_of_a_comment_stay_on_the_same_clip_as_the_sound() {
    let dir = common::folder("recognition_same_clip");
    let (mut editor, first, _) = two_cards();
    with_whisper(&mut editor, &dir);
    // The comment starts near the end of the first card; the second stretch would
    // otherwise fall on the next card.
    let file = tone(dir.join("spoken.wav"), 2);
    recorded(&mut editor, &file, 2500);

    let layout = editor.layout();
    assert_eq!(layout.sounds[0].clip, Some(first));
    assert_eq!(layout.texts.len(), 2);
    assert!(layout.texts.iter().all(|text| text.clip == first));
}

#[test]
fn recognition_again_replaces_the_texts_of_that_comment_even_after_an_edit() {
    let dir = common::folder("recognition_again");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = recorded(&mut editor, &file, 4000);

    let id = editor.layout().texts[0].id;
    let mut words = editor.layout().texts[0].text.clone();
    words.words = "Hallo".into();
    editor
        .apply(Edit::SetText {
            text: id,
            to: words,
        })
        .unwrap();
    assert_eq!(editor.layout().texts[0].text.words, "Hallo");

    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hello");
    assert_eq!(layout.texts[1].text.words, "there");
    assert!(
        layout
            .texts
            .iter()
            .all(|text| text.from_sound == Some(sound))
    );
    assert_eq!(layout.sounds.len(), 1);
}

#[test]
fn one_undo_after_recognition_again_brings_the_previous_texts_back() {
    let dir = common::folder("recognition_again_undo");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = recorded(&mut editor, &file, 4000);

    let id = editor.layout().texts[0].id;
    let mut words = editor.layout().texts[0].text.clone();
    words.words = "Hallo".into();
    editor
        .apply(Edit::SetText {
            text: id,
            to: words,
        })
        .unwrap();

    editor.apply(Edit::RecogniseComment { sound }).unwrap();
    assert_eq!(editor.layout().texts[0].text.words, "Hello");

    assert!(editor.undo());
    let layout = editor.layout();
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hallo");
    assert_eq!(layout.texts[1].text.words, "there");
    assert_eq!(layout.sounds.len(), 1);
    assert!(editor.redo());
    assert_eq!(editor.layout().texts[0].text.words, "Hello");
}

#[test]
fn a_failed_second_run_leaves_the_previous_texts_and_the_sound() {
    let dir = common::folder("recognition_again_failed");
    let (mut editor, _, second) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = recorded(&mut editor, &file, 4000);

    let id = editor.layout().texts[0].id;
    let mut words = editor.layout().texts[0].text.clone();
    words.words = "Hallo".into();
    editor
        .apply(Edit::SetText {
            text: id,
            to: words,
        })
        .unwrap();

    editor.use_whisper(stand_in("failing-whisper.sh"));
    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.sounds.len(), 1);
    assert_eq!(layout.sounds[0].clip, Some(second));
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hallo");
    assert_eq!(layout.texts[1].text.words, "there");
    assert_eq!(editor.recognition_problem(), Some(RecognitionError::Failed));
}

#[test]
fn recognition_again_does_not_run_on_an_ordinary_sound() {
    let dir = common::folder("recognition_again_ordinary");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("voice-over.wav"), 2);
    let Some(Item::Sound(sound)) = editor
        .apply(Edit::AddSound {
            path: file,
            at: ms(1000),
        })
        .unwrap()
    else {
        panic!("no sound was added");
    };

    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    assert_eq!(editor.layout().sounds.len(), 1);
    assert!(!editor.layout().sounds[0].comment);
    assert!(editor.layout().texts.is_empty());
    assert_eq!(editor.recognition_problem(), None);
}

#[test]
fn unpinning_a_comment_leaves_its_texts() {
    let dir = common::folder("recognition_unpin_texts");
    let (mut editor, _, second) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = recorded(&mut editor, &file, 4000);
    assert_eq!(editor.layout().texts.len(), 2);

    editor
        .apply(Edit::PinSound {
            sound,
            pinned: false,
        })
        .unwrap();

    let layout = editor.layout();
    assert_eq!(layout.sounds[0].clip, None);
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].text.words, "Hello");
    assert_eq!(layout.texts[0].clip, second);
    assert_eq!(layout.texts[1].clip, second);
    assert!(
        layout
            .texts
            .iter()
            .all(|text| text.from_sound == Some(sound))
    );
}

#[test]
fn recognition_again_leaves_other_texts_alone() {
    let dir = common::folder("recognition_again_others");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let first = tone(dir.join("one.wav"), 2);
    let second = tone(dir.join("two.wav"), 2);
    let one = recorded(&mut editor, &first, 500);
    let two = recorded(&mut editor, &second, 4000);
    editor
        .apply(Edit::AddText {
            at: ms(1000),
            text: Text {
                words: "Title".into(),
                ..Text::default()
            },
        })
        .unwrap();

    editor.apply(Edit::RecogniseComment { sound: one }).unwrap();

    let layout = editor.layout();
    let of_one: Vec<_> = layout
        .texts
        .iter()
        .filter(|text| text.from_sound == Some(one))
        .collect();
    let of_two: Vec<_> = layout
        .texts
        .iter()
        .filter(|text| text.from_sound == Some(two))
        .collect();
    let hand: Vec<_> = layout
        .texts
        .iter()
        .filter(|text| text.from_sound.is_none())
        .collect();
    assert_eq!(of_one.len(), 2);
    assert_eq!(of_two.len(), 2);
    assert_eq!(of_two[0].text.words, "Hello");
    assert_eq!(hand.len(), 1);
    assert_eq!(hand[0].text.words, "Title");
}

#[test]
fn a_version_2_project_with_comment_texts_still_opens() {
    let dir = common::folder("recognition_version_2");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = recorded(&mut editor, &file, 4000);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    json["version"] = serde_json::json!(2);
    if let Some(sounds) = json["sounds"].as_array_mut() {
        for sound in sounds {
            sound.as_object_mut().unwrap().remove("comment");
        }
    }
    std::fs::write(&project, json.to_string()).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();
    reopened.use_whisper(stand_in("whisper-stretches.sh"));
    reopened.use_whisper_model(dir.join("ggml-base.bin"));

    let layout = reopened.layout();
    assert_eq!(layout.texts.len(), 2);
    assert_eq!(layout.texts[0].from_sound, Some(sound));
    assert!(layout.sounds[0].comment);

    reopened.apply(Edit::RecogniseComment { sound }).unwrap();
    assert_eq!(reopened.layout().texts.len(), 2);
    assert_eq!(reopened.layout().texts[0].text.words, "Hello");
}

#[test]
fn after_a_failed_first_run_recognition_can_run_again() {
    let dir = common::folder("recognition_again_after_fail");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    editor.use_whisper(stand_in("failing-whisper.sh"));
    let file = tone(dir.join("spoken.wav"), 2);
    let sound = recorded(&mut editor, &file, 4000);
    assert!(editor.layout().texts.is_empty());
    assert!(editor.layout().sounds[0].comment);

    editor.use_whisper(stand_in("whisper-stretches.sh"));
    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    assert_eq!(editor.layout().texts.len(), 2);
    assert_eq!(editor.layout().texts[0].text.words, "Hello");
    assert_eq!(editor.recognition_problem(), None);
}

#[test]
fn recognition_again_keeps_the_look_the_texts_of_the_comment_share() {
    let dir = common::folder("recognition_again_look");
    let (mut editor, _, _) = two_cards();
    with_whisper(&mut editor, &dir);
    let sound = recorded(&mut editor, &tone(dir.join("spoken.wav"), 2), 4000);
    let colours = Colours {
        text: Some([250, 220, 0]),
        background: Some(Background::Without),
    };
    let texts = editor.layout().texts;
    for (placed, style) in texts.iter().zip([TextStyle::Big, TextStyle::Plain]) {
        let text = Text {
            style,
            colours,
            font: TextFont::Serif,
            ..placed.text.clone()
        };
        editor
            .apply(Edit::SetText {
                text: placed.id,
                to: text,
            })
            .unwrap();
    }

    editor.apply(Edit::RecogniseComment { sound }).unwrap();

    let texts = editor.layout().texts;
    assert_eq!(texts.len(), 2);
    for placed in texts {
        assert_eq!(placed.text.colours, colours);
        assert_eq!(placed.text.font, TextFont::Serif);
        // The two had different styles.
        assert_eq!(placed.text.style, Text::default().style);
    }
}
