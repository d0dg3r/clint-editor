//! The speech of a video clip written as texts. Whisper is a stand-in, as for comments.

#![cfg(unix)]

mod common;

use common::{added, ms, video};
use editor::{
    Animation, AspectRatio, Background, ClipId, Colours, Edge, Edit, Editor, Item,
    RecognitionError, SpeechProgress, SpeechSource, Speed, Text, TextFont, TextStyle,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn stand_in(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/media")
        .join(name)
}

/// A tone that comes and goes like syllables, which stands out as speech does.
const SYLLABLES: &str = "0.5*sin(2*PI*500*t)*(0.55+0.45*sin(2*PI*4*t))";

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

/// A video with sound that stands out all through.
fn syllables(path: PathBuf, seconds: u32) -> PathBuf {
    let sound = format!("aevalsrc='{SYLLABLES}':d={seconds}:s=48000");
    video_with(path, seconds, &sound)
}

/// Silent for the first three seconds, a tone afterwards: six seconds.
fn late_tone(dir: &Path) -> PathBuf {
    video_with(
        dir.join("late.mp4"),
        6,
        &format!("aevalsrc='if(gte(t,3),{SYLLABLES},0)':d=6:s=48000"),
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
    // Said where the tone is: from 3 s of the source, 1 s into the part.
    says(
        &dir,
        serde_json::json!([
            segment(&[("Hello", 1000, 1800)]),
            segment(&[("there", 1800, 3000)]),
        ]),
    );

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
    assert_eq!(layout.texts[0].start, ms(1000));
    assert_eq!(layout.texts[0].text.length, ms(800));
    assert_eq!(layout.texts[1].start, ms(1800));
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
        let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
        let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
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

// --- One look for all texts from speech ---------------------------------------------

/// A spoken comment from a film time on, recognised.
fn spoken_comment(editor: &mut Editor, dir: &Path, at: u64) {
    let path = dir.join("spoken.wav");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i"])
        .arg(format!("aevalsrc='{SYLLABLES}':s=48000:d=2"))
        .arg("-y")
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let edit = Edit::AddComment { path, at: ms(at) };
    let Some(Item::Sound(sound)) = editor.apply(edit).unwrap() else {
        panic!("no comment");
    };
    editor.apply(Edit::RecogniseComment { sound }).unwrap();
}

fn typed(editor: &mut Editor, at: u64) {
    let text = Text {
        words: "Typed".into(),
        ..Text::default()
    };
    editor.apply(Edit::AddText { at: ms(at), text }).unwrap();
}

/// Gives a text a look that differs from a fresh one in every part.
fn restyled(editor: &mut Editor, index: usize) -> Text {
    let placed = editor.layout().texts[index].clone();
    let to = Text {
        style: TextStyle::Box,
        colours: Colours {
            text: Some([250, 220, 0]),
            background: Some(Background::Colour([0, 0, 90])),
        },
        font: TextFont::Serif,
        scale: 1.5,
        position: Some([0.4, 0.2]),
        opacity: 60,
        fade_in: ms(200),
        fade_out: ms(100),
        animation: Animation::Rise,
        ..placed.text
    };
    editor
        .apply(Edit::SetText {
            text: placed.id,
            to: to.clone(),
        })
        .unwrap();
    to
}

fn use_for_speech(editor: &mut Editor, index: usize) {
    let text = editor.layout().texts[index].id;
    editor.apply(Edit::UseLookForSpeech { text }).unwrap();
}

/// Everything of a text but its words and length.
fn look_of(text: &Text) -> Text {
    Text {
        words: String::new(),
        length: ms(1000),
        position: None,
        ..text.clone()
    }
}

/// Where the middle of a text lies across the picture, and its lower edge.
fn lower_edge(editor: &Editor, text: &Text) -> [f32; 2] {
    let size = editor.layout().aspect_ratio.size(1080);
    let [left, top, width, height] = editor.text_area(text, size).unwrap();
    [left + width / 2.0, top + height]
}

#[track_caller]
fn assert_edges(editor: &Editor, texts: &[&Text], expected: [f32; 2]) {
    for text in texts {
        let edge = lower_edge(editor, text);
        assert!(
            (edge[0] - expected[0]).abs() < 0.003 && (edge[1] - expected[1]).abs() < 0.003,
            "{:?} lies at {edge:?}, not {expected:?}",
            text.words
        );
    }
}

#[test]
fn all_texts_from_speech_take_the_look_in_one_step() {
    let dir = common::folder("clip_speech_look_all");
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
    recognise(&mut editor, clip);
    spoken_comment(&mut editor, &dir, 3000);
    typed(&mut editor, 5000);
    let chosen = restyled(&mut editor, 0);
    let before = editor.layout().texts;
    assert_eq!(before.len(), 5);

    use_for_speech(&mut editor, 0);

    let after = editor.layout().texts;
    let edge = lower_edge(&editor, &chosen);
    for (was, is) in before.iter().zip(&after) {
        assert_eq!(is.text.words, was.text.words);
        assert_eq!((is.start, is.text.length), (was.start, was.text.length));
        if was.from_speech {
            assert_eq!(look_of(&is.text), look_of(&chosen), "{}", is.text.words);
            assert_edges(&editor, &[&is.text], edge);
        } else {
            assert_eq!(is, was, "a typed text stays");
        }
    }
    assert!(editor.undo());
    assert_eq!(editor.layout().texts, before);
    assert!(editor.redo());
    assert_eq!(editor.layout().texts, after);
}

#[test]
fn only_a_text_from_speech_lends_its_look() {
    let dir = common::folder("clip_speech_look_typed");
    let (mut editor, _) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
    typed(&mut editor, 1000);
    let text = editor.layout().texts[0].id;
    let before = editor.layout();

    let refused = editor.apply(Edit::UseLookForSpeech { text });

    assert_eq!(refused, Err(editor::EditError::NotSpeech));
    assert_eq!(editor.layout(), before);
    editor.apply(Edit::Delete(vec![Item::Text(text)])).unwrap();
    let gone = editor.apply(Edit::UseLookForSpeech { text });
    assert_eq!(gone, Err(editor::EditError::Gone));
}

#[test]
fn texts_of_one_and_two_lines_share_their_lower_edge() {
    for ratio in [AspectRatio::Wide, AspectRatio::Tall] {
        let dir = common::folder(&format!("clip_speech_look_edge_{ratio:?}"));
        let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
        let mut segments = vec![segment(&[("Yes", 0, 300)])];
        segments.push(long_segment());
        says(&dir, serde_json::json!(segments));
        recognise(&mut editor, clip);
        // Only the colour of the short one changes: nothing moves.
        let placed = editor.layout().texts[0].clone();
        let mut to = placed.text.clone();
        to.colours.text = Some([250, 220, 0]);
        editor
            .apply(Edit::SetText {
                text: placed.id,
                to,
            })
            .unwrap();
        editor.apply(Edit::SetAspectRatio(ratio)).unwrap();
        let source = editor.layout().texts[0].text.clone();
        let edge = lower_edge(&editor, &source);

        use_for_speech(&mut editor, 0);

        let texts = editor.layout().texts;
        let all: Vec<&Text> = texts.iter().map(|placed| &placed.text).collect();
        assert_edges(&editor, &all, edge);

        // Recognised anew, they lie there too.
        recognise(&mut editor, clip);
        let texts = editor.layout().texts;
        let all: Vec<&Text> = texts.iter().map(|placed| &placed.text).collect();
        assert_edges(&editor, &all, edge);
    }
}

#[test]
fn texts_recognised_later_take_the_look() {
    let dir = common::folder("clip_speech_look_later");
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
    recognise(&mut editor, clip);
    let chosen = restyled(&mut editor, 0);
    let edge = lower_edge(&editor, &chosen);
    use_for_speech(&mut editor, 0);
    // None is left to agree on anything.
    let all = editor.layout().texts;
    let items = all.iter().map(|text| Item::Text(text.id)).collect();
    editor.apply(Edit::Delete(items)).unwrap();

    recognise(&mut editor, clip);
    spoken_comment(&mut editor, &dir, 3000);

    let texts = editor.layout().texts;
    assert_eq!(texts.len(), 4);
    for placed in &texts {
        assert_eq!(look_of(&placed.text), look_of(&chosen), "{placed:?}");
        assert_edges(&editor, &[&placed.text], edge);
    }
}

#[test]
fn recognising_again_keeps_what_the_old_texts_agree_on_over_the_look() {
    let dir = common::folder("clip_speech_look_agreed");
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
    recognise(&mut editor, clip);
    let chosen = restyled(&mut editor, 0);
    use_for_speech(&mut editor, 0);
    // Both are made smaller and plain; only one is made fainter.
    for (index, opacity) in [(0, 30), (1, 60)] {
        let placed = editor.layout().texts[index].clone();
        let to = Text {
            scale: 0.8,
            animation: Animation::None,
            position: Some([0.5, 0.5]),
            opacity,
            ..placed.text
        };
        editor
            .apply(Edit::SetText {
                text: placed.id,
                to,
            })
            .unwrap();
    }

    recognise(&mut editor, clip);

    for placed in editor.layout().texts {
        assert_eq!(placed.text.scale, 0.8);
        assert_eq!(placed.text.animation, Animation::None);
        assert_eq!(placed.text.opacity, chosen.opacity, "they differed");
        assert_eq!(placed.text.style, chosen.style);
        let [_, y] = placed.text.position.unwrap();
        assert!((y - 0.5).abs() < 0.003, "{y}");
    }
}

#[test]
fn a_long_fade_fits_a_short_text() {
    let dir = common::folder("clip_speech_look_fade");
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
    says(
        &dir,
        serde_json::json!([
            segment(&[("long", 0, 4000)]),
            segment(&[("short", 5000, 5300)])
        ]),
    );
    recognise(&mut editor, clip);
    let placed = editor.layout().texts[0].clone();
    let to = Text {
        fade_in: ms(2000),
        ..placed.text
    };
    editor
        .apply(Edit::SetText {
            text: placed.id,
            to,
        })
        .unwrap();

    use_for_speech(&mut editor, 0);

    let short = editor.layout().texts[1].clone();
    assert_eq!(short.text.length, ms(300));
    assert_eq!(short.text.fade_in, ms(300));
}

#[test]
fn the_look_for_speech_is_saved_with_its_project_and_stays_with_it() {
    let dir = common::folder("clip_speech_look_saved");
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));
    recognise(&mut editor, clip);
    let plain = dir.join("plain.clint");
    editor.save_as(&plain).unwrap();
    let written = std::fs::read_to_string(&plain).unwrap();
    assert!(!written.contains(r#""speech_look""#), "nothing was chosen");
    // The named project goes on being saved; this copy stays as it is.
    let other = dir.join("other.clint");
    std::fs::copy(&plain, &other).unwrap();

    let chosen = restyled(&mut editor, 0);
    use_for_speech(&mut editor, 0);
    assert!(editor.copy(&[Item::Text(editor.layout().texts[0].id)]));
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();
    reopened.use_whisper(stand_in("whisper-heard.sh"));
    reopened.use_whisper_model(dir.join("ggml-base.bin"));
    recognise(&mut reopened, clip);
    for placed in reopened.layout().texts {
        assert_eq!(look_of(&placed.text), look_of(&chosen));
    }

    // Pasted into another project, the text looks as before; that project keeps its own.
    editor.open(&other).unwrap();
    editor.apply(Edit::Paste { at: ms(3000) }).unwrap();
    let pasted = editor.layout().texts.last().unwrap().clone();
    assert_eq!(look_of(&pasted.text), look_of(&chosen));
    let items = (editor.layout().texts.iter())
        .map(|text| Item::Text(text.id))
        .collect();
    editor.apply(Edit::Delete(items)).unwrap();
    recognise(&mut editor, clip);
    for placed in editor.layout().texts {
        assert_eq!(look_of(&placed.text), look_of(&Text::default()));
    }
}

// --- Words that are trimmed away ------------------------------------------------------

/// A clip of ten seconds with a word every two seconds from 0.5 s on, recognised.
fn five_words(dir: &Path) -> (Editor, ClipId) {
    let path = syllables(dir.join("ten.mp4"), 10);
    let (mut editor, clip) = with_clip(dir, path);
    says(
        dir,
        serde_json::json!([
            segment(&[("one", 500, 900)]),
            segment(&[("two", 2500, 2900)]),
            segment(&[("three", 4500, 4900)]),
            segment(&[("four", 6500, 6900)]),
            segment(&[("five", 8500, 8900)]),
        ]),
    );
    recognise(&mut editor, clip);
    (editor, clip)
}

fn starts(editor: &Editor) -> Vec<(String, Duration)> {
    (editor.layout().texts.iter())
        .map(|text| (text.text.words.clone(), text.start))
        .collect()
}

fn at(words: &[(&str, u64)]) -> Vec<(String, Duration)> {
    let placed = |&(word, start): &(&str, u64)| (word.to_owned(), ms(start));
    words.iter().map(placed).collect()
}

const ALL_FIVE: [(&str, u64); 5] = [
    ("one", 500),
    ("two", 2500),
    ("three", 4500),
    ("four", 6500),
    ("five", 8500),
];

#[test]
fn words_that_are_trimmed_away_are_not_shown_until_they_are_trimmed_back() {
    let dir = common::folder("clip_speech_hidden");
    let (mut editor, clip) = five_words(&dir);

    trim(&mut editor, clip, 4000, 10_000);
    assert_eq!(
        starts(&editor),
        at(&[("three", 500), ("four", 2500), ("five", 4500)])
    );
    trim(&mut editor, clip, 0, 6000);
    assert_eq!(
        starts(&editor),
        at(&[("one", 500), ("two", 2500), ("three", 4500)])
    );
    trim(&mut editor, clip, 0, 10_000);
    assert_eq!(starts(&editor), at(&ALL_FIVE));
}

#[test]
fn a_word_cut_into_is_shown_for_what_is_left_of_it() {
    let dir = common::folder("clip_speech_cut_into");
    let (mut editor, clip) = five_words(&dir);

    // "one" lasts from 0.5 to 0.9 s.
    trim(&mut editor, clip, 600, 10_000);
    let one = editor.layout().texts[0].clone();
    assert_eq!((one.start, one.text.length), (ms(0), ms(300)));
    // Another colour does not make it shorter for good.
    let to = Text {
        colours: Colours {
            text: Some([250, 220, 0]),
            background: None,
        },
        ..one.text
    };
    editor.apply(Edit::SetText { text: one.id, to }).unwrap();
    trim(&mut editor, clip, 0, 10_000);

    let one = &editor.layout().texts[0];
    assert_eq!((one.start, one.text.length), (ms(500), ms(400)));
}

#[test]
fn after_a_split_the_trimmed_words_are_with_the_half_they_are_said_in() {
    let dir = common::folder("clip_speech_split_trimmed");
    let (mut editor, clip) = five_words(&dir);
    trim(&mut editor, clip, 0, 5000);

    editor.apply(Edit::Split { at: ms(2000) }).unwrap();
    let second = editor.layout().clips[1].id;
    let to = ms(10_000);
    let edge = Edge::End;
    editor
        .apply(Edit::Trim {
            clip: second,
            edge,
            to,
        })
        .unwrap();

    assert_eq!(starts(&editor), at(&ALL_FIVE));
    let texts = editor.layout().texts;
    assert_eq!(texts[0].from_clip, Some(clip));
    for text in &texts[1..] {
        assert_eq!((text.clip, text.from_clip), (second, Some(second)));
    }
}

#[test]
fn recognising_a_trimmed_clip_again_leaves_the_words_outside_it() {
    let dir = common::folder("clip_speech_again_trimmed");
    let (mut editor, clip) = five_words(&dir);
    trim(&mut editor, clip, 4000, 10_000);
    says(&dir, serde_json::json!([segment(&[("new", 500, 900)])]));

    recognise(&mut editor, clip);

    assert_eq!(words(&editor), ["new"]);
    trim(&mut editor, clip, 0, 10_000);
    assert_eq!(words(&editor), ["one", "two", "new"]);
}

/// Two words of a comment of two seconds, from `at` in a clip of ten.
fn comment_of_two_words(dir: &Path, at: u64) -> (Editor, ClipId, editor::SoundId) {
    let path = syllables(dir.join("ten.mp4"), 10);
    let (mut editor, clip) = with_clip(dir, path);
    says(
        dir,
        serde_json::json!([segment(&[("one", 0, 400)]), segment(&[("two", 1500, 1900)]),]),
    );
    spoken_comment(&mut editor, dir, at);
    let sound = editor.layout().sounds[0].id;
    (editor, clip, sound)
}

#[test]
fn a_comments_words_on_trimmed_pictures_are_not_shown() {
    let dir = common::folder("clip_speech_comment_clip_trimmed");
    let (mut editor, clip, _) = comment_of_two_words(&dir, 2000);

    // The comment's point is cut away, so it moves to the clip's new start, and its words
    // are heard from there (ADR 0006).
    trim(&mut editor, clip, 3000, 10_000);
    assert_eq!(starts(&editor), at(&[("one", 0), ("two", 1500)]));
    // Behind the end of the film nothing is heard.
    trim(&mut editor, clip, 0, 3000);
    assert_eq!(starts(&editor), at(&[("one", 2000)]));
    trim(&mut editor, clip, 0, 10_000);
    assert_eq!(starts(&editor), at(&[("one", 2000), ("two", 3500)]));
}

#[test]
fn a_comments_words_that_are_trimmed_off_the_recording_are_not_shown() {
    let dir = common::folder("clip_speech_comment_sound_trimmed");
    let (mut editor, _, sound) = comment_of_two_words(&dir, 2000);

    let trim_sound = |editor: &mut Editor, edge, to| {
        let to = ms(to);
        editor.apply(Edit::TrimSound { sound, edge, to }).unwrap();
    };
    trim_sound(&mut editor, Edge::Start, 1000);
    assert_eq!(starts(&editor), at(&[("two", 3500)]));
    trim_sound(&mut editor, Edge::Start, 0);
    trim_sound(&mut editor, Edge::End, 1000);
    assert_eq!(starts(&editor), at(&[("one", 2000)]));
    trim_sound(&mut editor, Edge::End, 2000);
    assert_eq!(starts(&editor), at(&[("one", 2000), ("two", 3500)]));
}

// --- Stretches close together, splits while listening, cut fades --------------------

#[test]
fn stretches_closer_than_the_shortest_text_do_not_overlap() {
    let dir = common::folder("clip_speech_close");
    let path = syllables(dir.join("ten.mp4"), 10);
    let (mut editor, clip) = with_clip(&dir, path);
    says(
        &dir,
        serde_json::json!([
            segment(&[("one", 1000, 1050)]),
            segment(&[("two", 1080, 1120)]),
            segment(&[("three", 1150, 1190)]),
            segment(&[("four", 5000, 5400)]),
        ]),
    );

    recognise(&mut editor, clip);

    assert_eq!(words(&editor), ["one two three", "four"]);
}

#[test]
fn a_clip_split_while_it_is_listened_to_gets_texts_on_every_piece() {
    let dir = common::folder("clip_speech_split_meanwhile");
    let (mut editor, clip) = five_words(&dir);
    assert!(editor.undo(), "without texts yet");
    let job = editor.speech_job(SpeechSource::Clip(clip)).unwrap();
    let heard = job.run(&AtomicBool::new(false), |_| {}).unwrap();

    editor.apply(Edit::Split { at: ms(6000) }).unwrap();
    let second = editor.layout().clips[1].id;
    editor.apply(Edit::Split { at: ms(8000) }).unwrap();
    let third = editor.layout().clips[2].id;
    editor.apply(Edit::WriteSpeech(Box::new(heard))).unwrap();

    assert_eq!(starts(&editor), at(&ALL_FIVE));
    let of: Vec<_> = (editor.layout().texts.iter())
        .map(|text| (text.clip, text.from_clip.unwrap()))
        .collect();
    let on = |clip| (clip, clip);
    assert_eq!(of, [on(clip), on(clip), on(clip), on(second), on(third)]);
}

#[test]
fn a_fade_a_short_text_cuts_is_still_the_same_as_the_others() {
    let dir = common::folder("clip_speech_cut_fade");
    let path = syllables(dir.join("ten.mp4"), 10);
    let (mut editor, clip) = with_clip(&dir, path);
    says(&dir, serde_json::json!([segment(&[("long", 1000, 3000)])]));
    recognise(&mut editor, clip);
    let placed = editor.layout().texts[0].clone();
    let to = Text {
        fade_in: ms(600),
        ..placed.text
    };
    editor
        .apply(Edit::SetText {
            text: placed.id,
            to,
        })
        .unwrap();
    says(
        &dir,
        serde_json::json!([
            segment(&[("long", 1000, 3000)]),
            segment(&[("short", 5000, 5300)]),
        ]),
    );

    recognise(&mut editor, clip);
    recognise(&mut editor, clip);

    assert_eq!(editor.layout().texts[0].text.fade_in, ms(600));
}

/// Whisper writes sentences on steady noise, such as this one on a recording of it.
#[test]
fn a_stretch_that_does_not_stand_out_of_the_noise_gets_no_text() {
    let dir = common::folder("clip_speech_noise");
    let path = video_with(
        dir.join("noise.mp4"),
        6,
        "anoisesrc=color=pink:amplitude=0.1:duration=6:sample_rate=48000",
    );
    let (mut editor, clip) = with_clip(&dir, path);
    says(&dir, serde_json::json!([segment(&[("invented", 0, 4000)])]));

    recognise(&mut editor, clip);

    assert!(editor.layout().texts.is_empty());
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::NoSpeech)
    );
}

/// Where Whisper puts a sentence is no proof that it was not said: after a pause it can be
/// seconds off, in the quiet of the recording.
#[test]
fn a_sentence_that_whisper_puts_into_the_quiet_of_a_spoken_clip_stays() {
    let dir = common::folder("clip_speech_noise_and_words");
    let path = video_with(
        dir.join("both.mp4"),
        10,
        "aevalsrc='0.02*(2*random(0)-1)+0.3*sin(2*PI*700*t)*(0.55+0.45*sin(2*PI*4*t))\
         *between(t,6,8)':d=10:s=48000",
    );
    let (mut editor, clip) = with_clip(&dir, path);
    says(
        &dir,
        serde_json::json!([
            segment(&[("early", 500, 3500)]),
            segment(&[("said", 6200, 7800)]),
        ]),
    );

    recognise(&mut editor, clip);

    assert_eq!(words(&editor), ["early", "said"]);
}

/// Whisper's stretches can be long and mostly quiet.
#[test]
fn a_short_remark_in_a_long_quiet_stretch_gets_its_text() {
    let dir = common::folder("clip_speech_long_quiet");
    let path = video_with(
        dir.join("remark.mp4"),
        20,
        "aevalsrc='0.005*(2*random(0)-1)+0.3*sin(2*PI*700*t)*(0.55+0.45*sin(2*PI*4*t))\
         *between(t,1,2)':d=20:s=48000",
    );
    let (mut editor, clip) = with_clip(&dir, path);
    says(&dir, serde_json::json!([segment(&[("said", 0, 20000)])]));

    recognise(&mut editor, clip);

    assert_eq!(words(&editor), ["said"]);
}

/// Digital silence, as a muted part of a recording has it, is not the quiet that noise
/// would stand out of.
#[test]
fn noise_after_digital_silence_gets_no_text() {
    let dir = common::folder("clip_speech_silence_and_noise");
    let path = video_with(
        dir.join("muted.mp4"),
        8,
        "aevalsrc='gt(t,3)*0.1*(2*random(0)-1)':d=8:s=48000",
    );
    let (mut editor, clip) = with_clip(&dir, path);
    says(
        &dir,
        serde_json::json!([segment(&[("invented", 3500, 7000)])]),
    );

    recognise(&mut editor, clip);

    assert!(editor.layout().texts.is_empty());
    assert_eq!(
        editor.recognition_problem(),
        Some(RecognitionError::NoSpeech)
    );
}

/// A segment as the real program writes it: `offsets` are its guess, which is far off after
/// a quiet stretch, and `t_dtw` is where each word ends, in hundredths of a second, or -1.
fn segment_ending(offsets: (u64, u64), words: &[(&str, i64)]) -> serde_json::Value {
    let offsets = serde_json::json!({ "from": offsets.0, "to": offsets.1 });
    let text: String = words.iter().map(|(word, _)| format!(" {word}")).collect();
    let tokens: Vec<_> = (words.iter())
        .map(|(word, ends)| {
            serde_json::json!({ "text": format!(" {word}"), "offsets": offsets, "t_dtw": ends })
        })
        .collect();
    serde_json::json!({ "offsets": offsets, "text": text, "tokens": tokens })
}

/// A clip of eight seconds that is silent but for a tone from 3 to 4.5 s and from 6 to 7 s.
fn two_remarks(dir: &Path) -> PathBuf {
    let sound = format!("aevalsrc='if(between(t,3,4.5)+between(t,6,7),{SYLLABLES},0)':d=8:s=48000");
    video_with(dir.join("remarks.mp4"), 8, &sound)
}

/// When each text comes and goes, in milliseconds.
fn shown(editor: &Editor) -> Vec<(String, u64, u64)> {
    (editor.layout().texts.iter())
        .map(|placed| {
            let from = placed.start.as_millis() as u64;
            let to = (placed.start + placed.text.length).as_millis() as u64;
            (placed.text.words.clone(), from, to)
        })
        .collect()
}

#[track_caller]
fn assert_shown(editor: &Editor, expected: &[(&str, u64, u64)]) {
    let shown = shown(editor);
    let near = shown.len() == expected.len()
        && (shown.iter().zip(expected)).all(|(shown, expected)| {
            shown.0 == expected.0
                && shown.1.abs_diff(expected.1) <= 60
                && shown.2.abs_diff(expected.2) <= 60
        });
    assert!(near, "shown {shown:?}, expected {expected:?}");
}

/// What two_remarks gets when the program says `segments`.
fn recognised(name: &str, segments: serde_json::Value) -> Editor {
    let dir = common::folder(name);
    let (mut editor, clip) = with_clip(&dir, two_remarks(&dir));
    says(&dir, segments);
    recognise(&mut editor, clip);
    assert_eq!(editor.recognition_problem(), None);
    editor
}

#[test]
fn a_text_appears_with_its_words_after_a_quiet_stretch() {
    let editor = recognised(
        "clip_speech_times",
        serde_json::json!([
            segment_ending((0, 4600), &[("Good", 360), ("morning.", 445)]),
            segment_ending((4600, 8000), &[("Welcome", 695)]),
        ]),
    );

    assert_shown(
        &editor,
        &[("Good morning.", 3000, 4450), ("Welcome", 6000, 6950)],
    );
}

#[test]
fn a_time_in_the_quiet_moves_to_the_sound_after_it() {
    // The first word is put before anyone speaks.
    let editor = recognised(
        "clip_speech_times_early",
        serde_json::json!([
            segment_ending((0, 4600), &[("Good", 120), ("morning.", 445)]),
            segment_ending((4600, 8000), &[("Welcome", 695)]),
        ]),
    );

    assert_shown(
        &editor,
        &[("Good morning.", 3000, 4450), ("Welcome", 6000, 6950)],
    );
}

#[test]
fn words_without_a_time_of_their_own_share_the_time_there_is() {
    // The program puts several words at one moment, leaves one out, or goes backwards.
    for (name, times) in [
        ("same", [445, 445, 445]),
        ("none", [-1, -1, 445]),
        ("backwards", [600, 500, 445]),
    ] {
        let editor = recognised(
            &format!("clip_speech_times_{name}"),
            serde_json::json!([
                segment_ending(
                    (0, 4600),
                    &[
                        ("Good", times[0]),
                        ("early", times[1]),
                        ("morning.", times[2])
                    ]
                ),
                segment_ending((4600, 8000), &[("Welcome", 695)]),
            ]),
        );

        assert_shown(
            &editor,
            &[("Good early morning.", 3000, 4450), ("Welcome", 6000, 6950)],
        );
    }
}

#[test]
fn a_last_word_without_an_end_still_ends() {
    let editor = recognised(
        "clip_speech_times_last",
        serde_json::json!([
            segment_ending((0, 4600), &[("Good", 360), ("morning.", 445)]),
            segment_ending((4600, 7200), &[("Welcome", -1)]),
        ]),
    );

    assert_shown(
        &editor,
        &[("Good morning.", 3000, 4450), ("Welcome", 6000, 7000)],
    );
}

#[test]
fn the_program_is_asked_for_the_times_of_the_words() {
    let dir = common::folder("clip_speech_times_asked");
    let (mut editor, clip) = with_clip(&dir, syllables(dir.join("late.mp4"), 6));

    recognise(&mut editor, clip);

    let args = std::fs::read_to_string(dir.join("args")).unwrap();
    // The attention it uses by default cannot tell where a word ends.
    assert!(
        args.contains("-dtw base ") && args.contains(" -nfa"),
        "{args}"
    );
}

const BOTH_REMARKS: &[(&str, u64, u64)] = &[("Good morning.", 3000, 4450), ("Welcome", 6000, 6950)];

#[test]
fn an_end_put_in_the_pause_behind_its_segment_does_not_take_the_word_along() {
    let editor = recognised(
        "clip_speech_times_pause",
        serde_json::json!([
            segment_ending((0, 4600), &[("Good", 360), ("morning.", 580)]),
            segment_ending((4600, 8000), &[("Welcome", 695)]),
        ]),
    );

    assert_shown(&editor, BOTH_REMARKS);
}

#[test]
fn an_end_far_behind_its_segment_is_none() {
    let editor = recognised(
        "clip_speech_times_behind",
        serde_json::json!([
            segment_ending((0, 4600), &[("Good", 360), ("morning.", 690)]),
            segment_ending((4600, 8000), &[("Welcome", 695)]),
        ]),
    );

    assert_shown(&editor, BOTH_REMARKS);
}

#[test]
fn an_end_long_before_its_segment_takes_none_from_the_word_before() {
    let editor = recognised(
        "clip_speech_times_before",
        serde_json::json!([
            segment_ending((0, 4600), &[("Good", 360), ("morning.", 445)]),
            segment_ending((5800, 8000), &[("Welcome", 440), ("back", 695)]),
        ]),
    );

    assert_shown(
        &editor,
        &[("Good morning.", 3000, 4450), ("Welcome back", 6000, 6950)],
    );
}

#[test]
fn digital_silence_is_not_taken_for_the_quiet_of_the_recording() {
    let dir = common::folder("clip_speech_times_digital");
    // Two seconds of nothing at all, six of a quiet room, then a remark.
    let sound = format!(
        "aevalsrc='if(between(t,8,9.5),{SYLLABLES},gte(t,2)*0.004*(random(0)-0.5))':d=10:s=48000"
    );
    let (mut editor, clip) = with_clip(&dir, video_with(dir.join("room.mp4"), 10, &sound));
    says(
        &dir,
        serde_json::json!([segment_ending((0, 10_000), &[("Hello", 950)])]),
    );

    recognise(&mut editor, clip);

    assert_shown(&editor, &[("Hello", 8000, 9500)]);
}

/// A program from before it could say where a word ends answers with its usage and says
/// that all went well.
#[test]
fn an_older_program_still_recognises() {
    let dir = common::folder("clip_speech_old_program");
    let (mut editor, clip) = with_clip(&dir, two_remarks(&dir));
    editor.use_whisper(stand_in("whisper-old.sh"));
    says(
        &dir,
        serde_json::json!([
            segment(&[("Good", 3000, 4500)]),
            segment(&[("Welcome", 6000, 7000)]),
        ]),
    );

    recognise(&mut editor, clip);

    assert_eq!(editor.recognition_problem(), None);
    assert_eq!(editor.layout().texts.len(), 2);
}
