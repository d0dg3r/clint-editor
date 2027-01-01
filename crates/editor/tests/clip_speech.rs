//! The speech of a video clip written as texts. Whisper is a stand-in, as for comments.

#![cfg(unix)]

mod common;

use common::{added, ms, video};
use editor::{
    AspectRatio, Background, ClipId, Colours, Edge, Edit, Editor, Item, RecognitionError,
    SpeechProgress, SpeechSource, Speed, Text, TextFont, TextStyle,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn stand_in(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/media")
        .join(name)
}

/// A video of `seconds` with this sound, given as an FFmpeg source.
fn video_with(path: PathBuf, seconds: u32, sound: &str) -> PathBuf {
    let silent = path.with_extension("silent.mp4");
    video(&silent, (64, 64), seconds * 30, &[], |_, _, _| common::RED);
    let status = common::tool("ffmpeg")
        .arg("-i")
        .arg(&silent)
        .args([
            "-f",
            "lavfi",
            "-i",
            sound,
            "-shortest",
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-y",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

/// Silent for the first three seconds, a tone afterwards: six seconds.
fn late_tone(dir: &Path) -> PathBuf {
    video_with(
        dir.join("late.mp4"),
        6,
        "aevalsrc='if(gte(t,3),0.5*sin(2*PI*500*t),0)':d=6:s=48000",
    )
}

/// An editor with one video clip and a Whisper that keeps what it hears.
fn with_clip(dir: &Path, path: PathBuf) -> (Editor, ClipId) {
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(path));
    let model = dir.join("ggml-base.bin");
    std::fs::write(&model, b"stand-in model").unwrap();
    editor.use_whisper(stand_in("whisper-heard.sh"));
    editor.use_whisper_model(model);
    (editor, clip)
}

fn recognise(editor: &mut Editor, clip: ClipId) {
    editor.apply(Edit::RecogniseClip { clip }).unwrap();
}

/// What the stand-in heard last, as its samples.
fn heard(dir: &Path) -> Vec<i16> {
    let bytes = std::fs::read(dir.join("heard.wav")).unwrap();
    let data = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
    (bytes[data..].as_chunks::<2>().0.iter())
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

fn trim(editor: &mut Editor, clip: ClipId, from: u64, to: u64) {
    for (edge, at) in [(Edge::Start, from), (Edge::End, to)] {
        let to = ms(at);
        editor.apply(Edit::Trim { clip, edge, to }).unwrap();
    }
}

fn words(editor: &Editor) -> Vec<String> {
    (editor.layout().texts.iter())
        .map(|text| text.text.words.clone())
        .collect()
}

#[test]
fn only_the_used_part_is_heard_and_the_texts_belong_to_the_clip() {
    let dir = common::folder("clip_speech_part");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    trim(&mut editor, clip, 2000, 5000);

    recognise(&mut editor, clip);

    assert_eq!(editor.recognition_problem(), None);
    let samples = heard(&dir);
    assert_eq!(samples.len(), 3 * 48_000);
    let loud = |part: &[i16]| part.iter().any(|s| s.unsigned_abs() > 8000);
    assert!(
        !loud(&samples[..47_000]),
        "the first second of the part is silent"
    );
    assert!(loud(&samples[52_000..]), "the tone follows");
    let layout = editor.layout();
    assert_eq!(words(&editor), ["Hello", "there"]);
    assert_eq!(layout.texts[0].start, ms(0));
    assert_eq!(layout.texts[0].text.length, ms(800));
    assert_eq!(layout.texts[1].start, ms(800));
    assert_eq!(layout.texts[1].text.length, ms(1200));
    for text in &layout.texts {
        assert_eq!(text.clip, clip);
        assert_eq!(text.from_clip, Some(clip));
        assert_eq!(text.from_sound, None);
        assert!(text.from_speech);
    }
}

#[test]
fn the_texts_fit_the_speech_at_any_speed() {
    for (speed, times) in [
        (Speed::Double, [0, 400, 600]),
        (Speed::Half, [0, 1600, 2400]),
    ] {
        let dir = common::folder(&format!("clip_speech_speed_{speed:?}"));
        let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
        editor.apply(Edit::SetSpeed { clip, speed }).unwrap();

        recognise(&mut editor, clip);

        // The plain sound of the source, not the stretched one.
        assert!(heard(&dir).len().abs_diff(6 * 48_000) < 2400);
        let texts = editor.layout().texts;
        assert_eq!(
            [texts[0].start, texts[1].start],
            [ms(times[0]), ms(times[1])]
        );
        assert_eq!(texts[1].text.length, ms(times[2]));
    }
}

#[test]
fn a_change_of_speed_takes_the_texts_along() {
    let dir = common::folder("clip_speech_speed_after");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    recognise(&mut editor, clip);
    editor
        .apply(Edit::AddText {
            at: ms(3000),
            text: Text {
                words: "Typed".into(),
                ..Text::default()
            },
        })
        .unwrap();

    editor
        .apply(Edit::SetSpeed {
            clip,
            speed: Speed::Double,
        })
        .unwrap();

    let texts = editor.layout().texts;
    assert_eq!([texts[0].start, texts[0].text.length], [ms(0), ms(400)]);
    assert_eq!([texts[1].start, texts[1].text.length], [ms(400), ms(600)]);
    assert_eq!(
        texts[2].text.length,
        ms(3000),
        "a typed text keeps its length"
    );
}

/// Lets the stand-in say this, as whisper-cli writes it.
fn says(dir: &Path, segments: serde_json::Value) {
    let file = serde_json::json!({ "transcription": segments });
    std::fs::write(dir.join("says.json"), file.to_string()).unwrap();
}

/// A segment with the tokens of these words, each from and to in milliseconds.
fn segment(words: &[(&str, u64, u64)]) -> serde_json::Value {
    let offsets = |from: u64, to: u64| serde_json::json!({ "from": from, "to": to });
    let text: String = words
        .iter()
        .map(|(word, _, _)| format!(" {word}"))
        .collect();
    let tokens: Vec<_> = words
        .iter()
        .map(|(word, from, to)| {
            serde_json::json!({ "text": format!(" {word}"), "offsets": offsets(*from, *to) })
        })
        .collect();
    serde_json::json!({
        "offsets": offsets(words[0].1, words[words.len() - 1].2),
        "text": text,
        "tokens": tokens,
    })
}

const SENTENCE: &str = "Today we walk down to the lake and look at the boats that have been \
    lying on the water since the early morning because the weather is finally fine again";

/// `SENTENCE` with a word every 100 ms.
fn long_segment() -> serde_json::Value {
    let words: Vec<(&str, u64, u64)> = (SENTENCE.split_whitespace().zip(0..))
        .map(|(word, i)| (word, 100 * i, 100 * i + 90))
        .collect();
    segment(&words)
}

/// How many lines each text takes, judged by how tall it is drawn: one line of the plain
/// style is about 0.091 of the shorter side.
fn heights(editor: &mut Editor) -> Vec<f32> {
    let texts = editor.layout().texts;
    let ratio = editor.layout().aspect_ratio;
    let size = ratio.size(1080);
    let line = 0.07 * 1.3 * size.width.min(size.height) as f32 / size.height as f32;
    (texts.iter())
        .map(|placed| {
            let area = editor.text_area(&placed.text, ratio.size(1080)).unwrap();
            area[3] / line
        })
        .collect()
}

#[test]
fn a_long_stretch_becomes_texts_of_at_most_two_lines_also_in_a_vertical_film() {
    let mut counts = Vec::new();
    for ratio in [AspectRatio::Wide, AspectRatio::Tall] {
        let dir = common::folder(&format!("clip_speech_long_{ratio:?}"));
        let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
        editor.apply(Edit::SetAspectRatio(ratio)).unwrap();
        says(&dir, serde_json::json!([long_segment()]));

        recognise(&mut editor, clip);

        let lines = heights(&mut editor);
        assert!(
            lines.iter().all(|&lines| lines < 2.3),
            "{ratio:?}: {lines:?}"
        );
        assert_eq!(words(&editor).join(" "), SENTENCE);
        let texts = editor.layout().texts;
        // Each starts with its first word and ends with its last one.
        for (text, before) in texts.iter().skip(1).zip(&texts) {
            let said_before = (texts.iter().take_while(|t| t.start < text.start))
                .map(|t| t.text.words.split(' ').count() as u64)
                .sum::<u64>();
            assert_eq!(text.start, ms(100 * said_before));
            assert_eq!(
                before.start + before.text.length,
                ms(100 * said_before - 10)
            );
        }
        // About equally long, not a word left over.
        let lengths: Vec<usize> = words(&editor).iter().map(String::len).collect();
        let (least, most) = (lengths.iter().min(), lengths.iter().max());
        assert!(most.unwrap() - least.unwrap() < 20, "{lengths:?}");
        counts.push(texts.len());
    }
    assert!(counts[0] >= 2 && counts[1] > counts[0], "{counts:?}");
}

#[test]
fn a_pause_starts_a_new_text_and_punctuation_does_not_stretch_one() {
    let dir = common::folder("clip_speech_pause");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    let mut first = segment(&[("Hello", 100, 500), ("again", 2600, 3000)]);
    // The comma is timed at the end of the pause behind the word.
    first["text"] = " Hello, again".into();
    first["tokens"] = serde_json::json!([
        { "text": " Hello", "offsets": { "from": 100, "to": 500 } },
        { "text": ",", "offsets": { "from": 2400, "to": 2600 } },
        { "text": " again", "offsets": { "from": 2600, "to": 3000 } },
    ]);
    says(&dir, serde_json::json!([first]));

    recognise(&mut editor, clip);

    let texts = editor.layout().texts;
    assert_eq!(words(&editor), ["Hello,", "again"]);
    assert_eq!([texts[0].start, texts[0].text.length], [ms(100), ms(400)]);
    assert_eq!([texts[1].start, texts[1].text.length], [ms(2600), ms(400)]);
}

#[test]
fn the_texts_sit_at_the_lower_edge() {
    let dir = common::folder("clip_speech_lower");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    says(&dir, serde_json::json!([long_segment()]));

    recognise(&mut editor, clip);

    let ratio = editor.layout().aspect_ratio;
    for placed in editor.layout().texts {
        let [left, top, width, height] = editor.text_area(&placed.text, ratio.size(1080)).unwrap();
        assert!((left + width / 2.0 - 0.5).abs() < 0.01);
        assert!(
            (top + height - 0.94).abs() < 0.01,
            "bottom at {}",
            top + height
        );
    }
}

#[test]
fn a_clip_without_speech_gets_no_texts_and_says_so() {
    let dir = common::folder("clip_speech_none");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    says(
        &dir,
        serde_json::json!([
            { "offsets": { "from": 0, "to": 900 }, "text": " [BLANK_AUDIO]" },
            { "offsets": { "from": 900, "to": 2000 }, "text": " (wind blowing)" },
            { "offsets": { "from": 2000, "to": 3000 }, "text": " ♪♪" },
        ]),
    );

    recognise(&mut editor, clip);

    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::NoSpeech)
    );
    assert!(editor.layout().texts.is_empty());

    // A silent part is not even listened to.
    std::fs::remove_file(dir.join("heard.wav")).unwrap();
    trim(&mut editor, clip, 0, 2000);
    recognise(&mut editor, clip);
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::NoSpeech)
    );
    assert!(!dir.join("heard.wav").exists());

    // Nor is a video without sound.
    let silent = dir.join("mute.mp4");
    video(&silent, (64, 64), 30, &[], |_, _, _| common::RED);
    assert!(!editor::has_sound(&silent));
    let mute = added(&mut editor, Edit::AddMedia(silent));
    recognise(&mut editor, mute);
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::NoSpeech)
    );
}

#[test]
fn a_failure_leaves_the_film_as_it_was() {
    let dir = common::folder("clip_speech_failed");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    recognise(&mut editor, clip);
    let before = editor.layout();

    editor.use_whisper(stand_in("failing-whisper.sh"));
    recognise(&mut editor, clip);

    assert_eq!(editor.recognition_problem(), Some(RecognitionError::Failed));
    assert_eq!(editor.layout(), before);
    assert!(
        editor.undo(),
        "the step before is the one that wrote the texts"
    );
    assert!(editor.layout().texts.is_empty());
}

#[test]
fn recognising_again_replaces_them_keeps_the_shared_look_and_is_one_step() {
    let dir = common::folder("clip_speech_again");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    recognise(&mut editor, clip);
    let colours = Colours {
        text: Some([250, 220, 0]),
        background: Some(Background::Without),
    };
    for (placed, style) in (editor.layout().texts)
        .into_iter()
        .zip([TextStyle::Big, TextStyle::Box])
    {
        let to = Text {
            words: "corrected".into(),
            style,
            colours,
            font: TextFont::Serif,
            ..placed.text
        };
        editor
            .apply(Edit::SetText {
                text: placed.id,
                to,
            })
            .unwrap();
    }
    let add = Edit::AddText {
        at: ms(4000),
        text: Text {
            words: "Typed".into(),
            ..Text::default()
        },
    };
    editor.apply(add).unwrap();
    // One moved elsewhere is still of this speech.
    let moved = editor.layout().texts[1].id;
    editor
        .apply(Edit::MoveText {
            text: moved,
            to: ms(5000),
        })
        .unwrap();

    recognise(&mut editor, clip);

    assert_eq!(words(&editor), ["Typed", "Hello", "there"]);
    for placed in &editor.layout().texts[1..] {
        assert_eq!(placed.text.colours, colours);
        assert_eq!(placed.text.font, TextFont::Serif);
        assert_eq!(placed.text.style, TextStyle::Plain, "the styles differed");
    }
    assert!(editor.undo());
    assert_eq!(words(&editor), ["corrected", "corrected", "Typed"]);
    assert!(editor.redo());
    assert_eq!(words(&editor), ["Typed", "Hello", "there"]);
}

#[test]
fn split_duplicate_and_paste_keep_track_of_whose_speech_it_is() {
    let dir = common::folder("clip_speech_copies");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    says(
        &dir,
        serde_json::json!([
            segment(&[("one", 500, 900)]),
            segment(&[("two", 4000, 4500)])
        ]),
    );
    recognise(&mut editor, clip);
    let before = editor.layout().texts;

    let Some(Item::Clip(second)) = editor.apply(Edit::Split { at: ms(3000) }).unwrap() else {
        panic!("nothing was split off");
    };

    let texts = editor.layout().texts;
    assert_eq!(
        [texts[0].start, texts[1].start],
        [before[0].start, before[1].start]
    );
    assert_eq!(texts[0].from_clip, Some(clip));
    assert_eq!(texts[1].from_clip, Some(second));

    // Each part recognises its own.
    says(&dir, serde_json::json!([segment(&[("again", 200, 600)])]));
    recognise(&mut editor, second);
    assert_eq!(words(&editor), ["one", "again"]);
    assert_eq!(editor.layout().texts[1].start, ms(3200));

    let clips = vec![clip];
    let Some(Item::Clip(copy)) = editor.apply(Edit::Duplicate { clips }).unwrap() else {
        panic!("no copy");
    };
    let of = |editor: &Editor, id| {
        (editor.layout().texts.iter())
            .filter(|text| text.from_clip == Some(id))
            .count()
    };
    assert_eq!([of(&editor, clip), of(&editor, copy)], [1, 1]);

    assert!(editor.copy(&[Item::Clip(copy)]));
    let at = editor.layout().length;
    let Some(Item::Clip(pasted)) = editor.apply(Edit::Paste { at }).unwrap() else {
        panic!("nothing pasted");
    };
    assert_eq!(of(&editor, pasted), 1);

    // A text alone belongs to no clip's speech, and stays marked as speech.
    let text = editor.layout().texts[0].id;
    let items = vec![Item::Text(text)];
    let Some(Item::Text(alone)) = editor
        .apply(Edit::CopyTo {
            items,
            at: ms(1000),
        })
        .unwrap()
    else {
        panic!("no text");
    };
    let layout = editor.layout();
    let alone = layout.text(alone).unwrap();
    assert_eq!(alone.from_clip, None);
    assert!(alone.from_speech);
}

#[test]
fn saving_and_opening_keeps_whose_speech_the_texts_are() {
    let dir = common::folder("clip_speech_saved");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    recognise(&mut editor, clip);
    let text = editor.layout().texts[0].id;
    let items = vec![Item::Text(text)];
    editor
        .apply(Edit::CopyTo {
            items,
            at: ms(3000),
        })
        .unwrap();
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    assert_eq!(json["version"], 6);

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(reopened.layout().texts, editor.layout().texts);
}

#[test]
fn a_project_from_before_says_which_texts_are_speech() {
    let dir = common::folder("clip_speech_older");
    let project = dir.join("old.clint");
    let text = |id: u64, words: &str| serde_json::json!({ "id": id, "clip": 1, "point_us": 0, "words": words });
    let mut spoken = text(2, "said");
    spoken["from_sound"] = 9.into();
    let old = serde_json::json!({
        "version": 5,
        "main_track": [{ "id": 1, "kind": "title_card", "text": "Hi", "length_us": 3_000_000 }],
        "texts": [spoken, text(3, "typed")],
        "next_id": 9
    });
    std::fs::write(&project, old.to_string()).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();

    let texts = editor.layout().texts;
    assert_eq!([texts[0].from_speech, texts[1].from_speech], [true, false]);
    assert_eq!(texts[0].from_clip, None);
}

#[test]
fn a_job_listens_apart_from_the_editor_and_writes_into_the_film_as_it_is_then() {
    let dir = common::folder("clip_speech_job");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    says(
        &dir,
        serde_json::json!([
            segment(&[("one", 500, 900)]),
            segment(&[("two", 4000, 4500)])
        ]),
    );
    let job = editor.speech_job(SpeechSource::Clip(clip)).unwrap();
    let mut told = Vec::new();
    let heard = std::thread::spawn(move || {
        let heard = job.run(&AtomicBool::new(false), |progress| told.push(progress));
        (heard, told)
    });
    // The film is changed while Whisper listens.
    trim(&mut editor, clip, 2000, 6000);
    let (heard, told) = heard.join().unwrap();
    assert_eq!(told.first(), Some(&SpeechProgress::Listening(0.0)));

    let heard = heard.unwrap();
    editor
        .apply(Edit::WriteSpeech(Box::new(heard.clone())))
        .unwrap();
    assert_eq!(words(&editor), ["two"]);
    assert_eq!(editor.layout().texts[0].start, ms(2000));

    // Nothing of what was heard is left in the used part: the texts stay.
    trim(&mut editor, clip, 2000, 3500);
    let before = editor.layout();
    let none = editor.apply(Edit::WriteSpeech(Box::new(heard.clone())));
    assert_eq!(none, Err(editor::EditError::Gone));
    assert_eq!(editor.layout(), before);

    editor.apply(Edit::Delete(vec![Item::Clip(clip)])).unwrap();
    let late = editor.apply(Edit::WriteSpeech(Box::new(heard)));
    assert_eq!(late, Err(editor::EditError::Gone));
}

#[test]
fn a_job_tells_how_far_it_is_and_can_be_cancelled() {
    let dir = common::folder("clip_speech_cancel");
    let (mut editor, clip) = with_clip(&dir, late_tone(&dir));
    editor.use_whisper(stand_in("whisper-slow.sh"));
    let job = editor.speech_job(SpeechSource::Clip(clip)).unwrap();
    let cancel = AtomicBool::new(false);
    let started = Instant::now();

    let result = job.run(&cancel, |progress| {
        if progress == SpeechProgress::Listening(0.4) {
            cancel.store(true, Ordering::Relaxed);
        }
    });

    assert_eq!(result.unwrap_err(), RecognitionError::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(30));
    assert!(editor.layout().texts.is_empty());
}
