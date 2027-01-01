//! The texts of a spoken comment hang on the comment (ADR 0006): each appears when its words
//! are heard, over whichever clip is shown then. Whisper is a stand-in.

#![cfg(unix)]

mod common;

use common::{added, ms};
use editor::{ClipId, Edit, Editor, Item, SoundId, TitleCard};
use std::path::{Path, PathBuf};

/// A tone that comes and goes like syllables, which stands out as speech does.
fn spoken(path: PathBuf) -> PathBuf {
    let source = "aevalsrc='0.5*sin(2*PI*500*t)*(0.55+0.45*sin(2*PI*4*t))':s=48000:d=8";
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", source, "-c:a", "pcm_s16le", "-y"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg failed for {path:?}");
    path
}

/// Lets the program hear one word at each of these places in the recording.
fn says(dir: &Path, words: &[(&str, u64)]) {
    let segments: Vec<_> = (words.iter())
        .map(|&(word, from)| {
            let offsets = serde_json::json!({ "from": from, "to": from + 500 });
            serde_json::json!({ "offsets": offsets, "text": format!(" {word}") })
        })
        .collect();
    let file = serde_json::json!({ "transcription": segments });
    std::fs::write(dir.join("says.json"), file.to_string()).unwrap();
}

/// Three title cards of three seconds, and a comment of eight from 1 s on, on the first,
/// whose words are said 0, 3 and 6 s into it.
struct Film {
    dir: PathBuf,
    editor: Editor,
    cards: [ClipId; 3],
    comment: SoundId,
}

fn film(name: &str) -> Film {
    let dir = common::folder(name);
    let mut editor = Editor::new().unwrap();
    let cards = std::array::from_fn(|index| {
        added(
            &mut editor,
            Edit::InsertTitleCard {
                playhead: ms(3000 * index as u64),
                card: TitleCard::default(),
            },
        )
    });
    let model = dir.join("ggml-base.bin");
    std::fs::write(&model, b"stand-in model").unwrap();
    let stand_in = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/whisper-heard.sh");
    editor.use_whisper(stand_in);
    editor.use_whisper_model(model);
    let file = spoken(dir.join("spoken.wav"));
    let edit = Edit::AddComment {
        path: file,
        at: ms(1000),
    };
    let Some(Item::Sound(comment)) = editor.apply(edit).unwrap() else {
        panic!("no comment was added");
    };
    let mut film = Film {
        dir,
        editor,
        cards,
        comment,
    };
    says(&film.dir, &[("one", 0), ("two", 3000), ("three", 6000)]);
    film.recognise();
    film
}

impl Film {
    fn recognise(&mut self) {
        let sound = self.comment;
        self.apply(Edit::RecogniseComment { sound });
        assert_eq!(self.editor.recognition_problem(), None);
    }

    fn apply(&mut self, edit: Edit) {
        self.editor.apply(edit).unwrap();
    }

    /// Each text that is shown, with the time it appears.
    fn texts(&self) -> Vec<(String, u64)> {
        (self.editor.layout().texts.iter())
            .map(|text| (text.text.words.clone(), text.start.as_millis() as u64))
            .collect()
    }

    fn id_of(&self, words: &str) -> editor::TextId {
        let layout = self.editor.layout();
        let text = layout.texts.iter().find(|text| text.text.words == words);
        text.expect("the text is shown").id
    }

    fn drag(&mut self, words: &str, to: u64) {
        let text = self.id_of(words);
        self.apply(Edit::MoveText { text, to: ms(to) });
    }

    fn move_comment(&mut self, to: u64) {
        let sound = self.comment;
        self.apply(Edit::MoveSound { sound, to: ms(to) });
    }
}

#[track_caller]
fn assert_texts(film: &Film, expected: &[(&str, u64)]) {
    let expected: Vec<_> = (expected.iter())
        .map(|&(words, at)| (words.to_owned(), at))
        .collect();
    assert_eq!(film.texts(), expected);
}

#[test]
fn each_text_appears_when_its_words_are_heard_over_whichever_clip_is_shown_then() {
    let film = film("comment_texts_over_clips");

    assert_texts(&film, &[("one", 1000), ("two", 4000), ("three", 7000)]);
    let lengths: Vec<_> = (film.editor.layout().texts.iter())
        .map(|text| text.text.length)
        .collect();
    assert_eq!(lengths, [ms(500); 3]);
}

#[test]
fn the_texts_move_with_the_comment() {
    let mut film = film("comment_texts_move");

    film.move_comment(2000);
    assert_texts(&film, &[("one", 2000), ("two", 5000), ("three", 8000)]);

    // The comment goes with its clip, and its words with it.
    let clip = film.cards[0];
    film.apply(Edit::MoveClips {
        clips: vec![clip],
        to: 1,
    });
    assert_texts(&film, &[("one", 5000), ("two", 8000)]);
}

#[test]
fn the_texts_of_a_comment_that_is_not_pinned_move_with_it_too() {
    let mut film = film("comment_texts_unpinned");
    let sound = film.comment;
    film.apply(Edit::PinSound {
        sound,
        pinned: false,
    });

    film.move_comment(500);
    assert_texts(&film, &[("one", 500), ("two", 3500), ("three", 6500)]);

    // Its clip goes, and they stay with the comment.
    let clip = film.cards[0];
    film.apply(Edit::Delete(vec![Item::Clip(clip)]));
    assert_texts(&film, &[("one", 500), ("two", 3500)]);
}

#[test]
fn clips_may_be_trimmed_under_the_words() {
    let mut film = film("comment_texts_clip_length");
    let clip = film.cards[1];
    film.apply(Edit::SetLength {
        clip,
        length: ms(1000),
    });

    // Only the film got shorter: the third word is past its end now.
    assert_texts(&film, &[("one", 1000), ("two", 4000)]);
    film.apply(Edit::SetLength {
        clip,
        length: ms(3000),
    });
    assert_texts(&film, &[("one", 1000), ("two", 4000), ("three", 7000)]);
}

#[test]
fn words_trimmed_off_the_comment_are_hidden_until_they_are_back() {
    let mut film = film("comment_texts_trimmed");
    let sound = film.comment;
    let trim = |film: &mut Film, edge, to| {
        let to = ms(to);
        film.apply(Edit::TrimSound { sound, edge, to });
    };

    trim(&mut film, editor::Edge::Start, 2000);
    assert_texts(&film, &[("two", 4000), ("three", 7000)]);
    trim(&mut film, editor::Edge::End, 5000);
    assert_texts(&film, &[("two", 4000)]);
    trim(&mut film, editor::Edge::Start, 0);
    trim(&mut film, editor::Edge::End, 8000);
    assert_texts(&film, &[("one", 1000), ("two", 4000), ("three", 7000)]);
}

#[test]
fn a_dragged_text_keeps_its_place_in_the_comment() {
    let mut film = film("comment_texts_dragged");

    film.drag("two", 5000);
    assert_texts(&film, &[("one", 1000), ("two", 5000), ("three", 7000)]);
    // Also before the comment starts.
    film.drag("one", 400);
    assert_texts(&film, &[("one", 400), ("two", 5000), ("three", 7000)]);

    film.move_comment(2000);
    assert_texts(&film, &[("one", 1400), ("two", 6000), ("three", 8000)]);

    // Trimming takes it by its words, wherever it was put.
    let sound = film.comment;
    let trim = Edit::TrimSound {
        sound,
        edge: editor::Edge::Start,
        to: ms(2000),
    };
    film.apply(trim);
    assert_texts(&film, &[("two", 6000), ("three", 8000)]);
}

#[test]
fn a_dragged_text_and_its_length_are_recognised_anew() {
    let mut film = film("comment_texts_dragged_again");
    film.drag("two", 5000);

    film.recognise();

    assert_texts(&film, &[("one", 1000), ("two", 4000), ("three", 7000)]);
}

#[test]
fn the_texts_are_deleted_with_the_comment() {
    let mut film = film("comment_texts_deleted");
    let sound = film.comment;
    let text = film.id_of("two");

    // Also when one of them is selected along with it.
    film.apply(Edit::Delete(vec![Item::Sound(sound), Item::Text(text)]));
    assert_texts(&film, &[]);

    assert!(film.editor.undo());
    assert_eq!(film.texts().len(), 3);
    let clip = film.cards[0];
    film.apply(Edit::Delete(vec![Item::Clip(clip)]));
    assert_texts(&film, &[]);
    // Nothing of them is left to come back on another clip.
    assert!(film.editor.undo());
    assert!(film.editor.redo());
    assert_texts(&film, &[]);
}

#[test]
fn a_clip_carries_the_texts_of_its_comment() {
    let mut film = film("comment_texts_carried");
    let [first, second, _] = film.cards;
    let texts = film.editor.layout().texts;
    let all: Vec<Item> = texts.iter().map(|text| Item::Text(text.id)).collect();

    let layout = film.editor.layout();
    // Over whichever clip they are seen, they belong where the comment does.
    let anchored = layout.anchored_to(first);
    assert!(all.iter().all(|text| anchored.contains(text)));
    assert!(layout.anchored_to(second).is_empty());

    film.apply(Edit::PinSound {
        sound: film.comment,
        pinned: false,
    });
    assert!(film.editor.layout().anchored_to(first).is_empty());
}

#[test]
fn a_copy_of_the_comment_has_texts_of_its_own() {
    let mut film = film("comment_texts_copied");
    let sound = film.comment;
    let items = vec![Item::Sound(sound)];

    let copy = film.editor.apply(Edit::CopyTo {
        items,
        at: ms(3000),
    });
    let Some(Item::Sound(copy)) = copy.unwrap() else {
        panic!("the copy of a sound is a sound");
    };

    let of = |film: &Film, sound| {
        let layout = film.editor.layout();
        (layout.texts.iter())
            .filter(|text| text.from_sound == Some(sound))
            .map(|text| text.start.as_millis())
            .collect::<Vec<_>>()
    };
    assert_eq!(of(&film, copy), [3000, 6000]);
    assert_eq!(of(&film, sound), [1000, 4000, 7000]);
}

#[test]
fn a_copy_of_the_clip_has_the_comment_with_its_texts() {
    let mut film = film("comment_texts_clip_copied");
    let [first, _, third] = film.cards;

    film.apply(Edit::Duplicate { clips: vec![first] });

    // The copy is the second clip, and its comment starts 1 s into it.
    let copy = film.editor.layout().sounds[1].id;
    let texts = film.editor.layout().texts;
    let of_copy: Vec<_> = (texts.iter())
        .filter(|text| text.from_sound == Some(copy))
        .map(|text| text.start.as_millis())
        .collect();
    assert_eq!(of_copy, [4000, 7000, 10_000]);
    assert_eq!(texts.len(), 6);
    assert_eq!(third, film.editor.layout().clips[3].id);
}

#[test]
fn a_cut_comment_brings_its_texts_along() {
    let mut film = film("comment_texts_cut");
    let sound = film.comment;
    assert!(film.editor.copy(&[Item::Sound(sound)]));
    film.apply(Edit::Delete(vec![Item::Sound(sound)]));

    film.apply(Edit::Paste { at: ms(2000) });

    assert_texts(&film, &[("one", 2000), ("two", 5000), ("three", 8000)]);
}

#[test]
fn a_text_copied_by_itself_stays_on_the_picture_it_is_put_on() {
    let mut film = film("comment_texts_one_copied");
    let text = film.id_of("one");
    film.apply(Edit::CopyTo {
        items: vec![Item::Text(text)],
        at: ms(5000),
    });

    film.move_comment(2000);

    let texts = film.texts();
    assert!(texts.contains(&("one".to_owned(), 5000)), "{texts:?}");
    assert!(texts.contains(&("one".to_owned(), 2000)), "{texts:?}");
}

#[test]
fn nothing_is_written_twice_for_words_that_are_not_seen() {
    let mut film = film("comment_texts_unseen_again");
    let clip = film.cards[2];
    film.apply(Edit::Delete(vec![Item::Clip(clip)]));
    assert_texts(&film, &[("one", 1000), ("two", 4000)]);

    film.recognise();
    added(
        &mut film.editor,
        Edit::InsertTitleCard {
            playhead: ms(6000),
            card: TitleCard::default(),
        },
    );

    assert_texts(&film, &[("one", 1000), ("two", 4000), ("three", 7000)]);
}

#[test]
fn a_dragged_comment_does_not_snap_to_its_own_texts() {
    let film = film("comment_texts_snap");
    let layout = film.editor.layout();

    let times = layout.snap_times(Some(Item::Sound(film.comment)), None);

    // The three cards.
    assert_eq!(times, [ms(0), ms(3000), ms(6000), ms(9000)]);
}

#[test]
fn saving_and_opening_keeps_them_on_the_comment() {
    let mut film = film("comment_texts_saved");
    film.drag("two", 5000);
    let project = film.dir.join("film.clint");
    film.editor.save_as(&project).unwrap();

    film.editor.open(&project).unwrap();
    film.move_comment(2000);

    assert_texts(&film, &[("one", 2000), ("two", 6000), ("three", 8000)]);
}

#[test]
fn texts_of_an_older_project_stay_put_until_the_speech_is_recognised_again() {
    let mut film = film("comment_texts_older");
    let project = film.dir.join("film.clint");
    film.editor.save_as(&project).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    // As written before: on a point of the first card.
    let card = json["main_track"][0]["id"].clone();
    let text = &mut json["texts"][0];
    let fields = text.as_object_mut().unwrap();
    fields.remove("comment_at_us");
    fields.insert("clip".into(), card);
    fields.insert("point_us".into(), 2_000_000.into());
    json["texts"].as_array_mut().unwrap().truncate(1);
    std::fs::write(&project, json.to_string()).unwrap();

    film.editor.open(&project).unwrap();
    film.move_comment(3000);
    assert_texts(&film, &[("one", 2000)]);

    film.recognise();
    assert_texts(&film, &[("one", 3000), ("two", 6000)]);
    // The third word is said past the end of the film.
    film.move_comment(1000);
    assert_texts(&film, &[("one", 1000), ("two", 4000), ("three", 7000)]);
}

#[test]
fn a_cut_comment_of_an_older_project_takes_its_texts_over() {
    let mut film = film("comment_texts_older_cut");
    let project = film.dir.join("film.clint");
    film.editor.save_as(&project).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    // As written before: on points of the first card.
    let card = json["main_track"][0]["id"].clone();
    for text in json["texts"].as_array_mut().unwrap() {
        let fields = text.as_object_mut().unwrap();
        fields.remove("comment_at_us");
        fields.insert("clip".into(), card.clone());
        fields.insert("point_us".into(), 1_000_000.into());
    }
    std::fs::write(&project, json.to_string()).unwrap();
    film.editor.open(&project).unwrap();

    let sound = film.comment;
    assert!(film.editor.copy(&[Item::Sound(sound)]));
    film.apply(Edit::Delete(vec![Item::Sound(sound)]));
    let pasted = film.editor.apply(Edit::Paste { at: ms(1000) }).unwrap();
    let Some(Item::Sound(pasted)) = pasted else {
        panic!("the comment was not pasted");
    };
    film.comment = pasted;
    film.recognise();

    assert_texts(&film, &[("one", 1000), ("two", 4000), ("three", 7000)]);
}

#[test]
fn a_text_dragged_late_stays_in_a_shorter_film_while_its_words_are_heard() {
    let mut film = film("comment_texts_dragged_late");
    let text = film.editor.layout().texts[0].id;
    let to = ms(8500);
    film.apply(Edit::MoveText { text, to });

    // The film ends at 7000 now; the first words are still said at 1000.
    let clip = film.cards[2];
    let length = ms(1000);
    film.apply(Edit::SetLength { clip, length });

    let layout = film.editor.layout();
    let shown = layout.text(text).expect("the text is gone");
    assert!(shown.start < layout.length && shown.start >= ms(6900));

    // It goes back where it was put.
    let length = ms(3000);
    film.apply(Edit::SetLength { clip, length });
    assert_eq!(film.editor.layout().text(text).unwrap().start, to);
}
