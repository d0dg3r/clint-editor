//! Videos played slower or faster.

mod common;

use common::counting::{self, assert_frame};
use common::sound::{peak, video_with_sound, zero_crossing_pitch};
use common::{added, ms};
use editor::{CHANNELS, ClipId, Edge, Edit, EditError, Editor, Item, Speed, Text, TitleCard};
use std::path::Path;
use std::time::Duration;

/// The counting video, followed by one second of red.
fn film(test: &str) -> (Editor, ClipId, ClipId) {
    let dir = common::folder(test);
    let red = dir.join("red.mp4");
    common::video(&red, (64, 36), 30, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    let first = added(&mut editor, Edit::AddMedia(counting::video(&dir)));
    let second = added(&mut editor, Edit::AddMedia(red));
    (editor, first, second)
}

/// Which picture of the counting video the film shows at a film time.
#[track_caller]
fn text(editor: &mut Editor, at: Duration) {
    let text = Text {
        words: "Here".into(),
        length: ms(600),
        ..Text::default()
    };
    editor.apply(Edit::AddText { at, text }).unwrap();
}

/// Each text as (its clip, start in milliseconds, length in milliseconds).
fn texts(editor: &Editor) -> Vec<(ClipId, u128, u128)> {
    (editor.layout().texts.iter())
        .map(|t| (t.clip, t.start.as_millis(), t.text.length.as_millis()))
        .collect()
}

fn set_speed(editor: &mut Editor, clip: ClipId, speed: Speed) {
    editor.apply(Edit::SetSpeed { clip, speed }).unwrap();
}

#[test]
fn a_new_speed_changes_the_film_length_and_moves_the_clips_behind() {
    let (mut editor, first, _) = film("speed_length");

    let length_and_next = |editor: &mut Editor, speed| {
        set_speed(editor, first, speed);
        let layout = editor.layout();
        assert_eq!(layout.clips[0].speed, speed);
        assert_eq!(layout.clips[1].start, layout.clips[0].length);
        (layout.clips[0].length, layout.length)
    };

    assert_eq!(
        length_and_next(&mut editor, Speed::Half),
        (ms(4000), ms(5000))
    );
    assert_eq!(
        length_and_next(&mut editor, Speed::Quadruple),
        (ms(500), ms(1500))
    );
    assert_eq!(
        length_and_next(&mut editor, Speed::Double),
        (ms(1000), ms(2000))
    );
    assert_eq!(
        length_and_next(&mut editor, Speed::Normal),
        (ms(2000), ms(3000))
    );
    set_speed(&mut editor, first, Speed::OneAndHalf);
    assert_eq!(
        editor.layout().clips[0].length,
        Duration::from_nanos(1_333_333_333)
    );
}

#[test]
fn slower_and_faster_clips_show_the_picture_of_that_moment() {
    let (mut editor, first, _) = film("speed_picture");

    // Frame 30 of the source lies one second into it.
    set_speed(&mut editor, first, Speed::Half);
    assert_frame(&mut editor, ms(2000), 30);
    assert_frame(&mut editor, ms(3900), 58);
    set_speed(&mut editor, first, Speed::Double);
    assert_frame(&mut editor, ms(500), 30);
    set_speed(&mut editor, first, Speed::Quadruple);
    assert_frame(&mut editor, ms(250), 30);
}

#[test]
fn a_text_stays_on_its_picture_and_keeps_its_length() {
    let (mut editor, first, second) = film("speed_anchor");
    text(&mut editor, ms(1000));
    text(&mut editor, ms(2500));

    set_speed(&mut editor, first, Speed::Half);
    assert_eq!(texts(&editor), [(first, 2000, 600), (second, 4500, 600)]);
    set_speed(&mut editor, first, Speed::Quadruple);
    assert_eq!(texts(&editor), [(first, 250, 600), (second, 1000, 600)]);

    // A text added now is on the picture seen at that moment.
    text(&mut editor, ms(375));
    set_speed(&mut editor, first, Speed::Normal);
    assert_eq!(texts(&editor)[2], (first, 1500, 600));
}

#[test]
fn a_changed_clip_is_trimmed_at_points_of_its_content() {
    let (mut editor, first, _) = film("speed_trim");
    set_speed(&mut editor, first, Speed::Double);
    let trim = |editor: &mut Editor, edge, to| {
        let clip = first;
        editor.apply(Edit::Trim { clip, edge, to }).unwrap();
        editor.layout().clips[0].clone()
    };

    let clip = trim(&mut editor, Edge::Start, ms(1000));
    assert_eq!(
        (clip.content.clone(), clip.length),
        (ms(1000)..ms(2000), ms(500))
    );
    assert_frame(&mut editor, Duration::ZERO, 30);
    // No shorter than 0.2 s of film.
    let clip = trim(&mut editor, Edge::End, ms(0));
    assert_eq!(
        (clip.content.clone(), clip.length),
        (ms(1000)..ms(1400), ms(200))
    );
}

#[test]
fn a_changed_clip_is_split_at_the_picture_shown_and_both_parts_keep_the_speed() {
    let (mut editor, first, _) = film("speed_split");
    set_speed(&mut editor, first, Speed::Half);
    text(&mut editor, ms(3000));

    let second = added(&mut editor, Edit::Split { at: ms(2000) });

    let layout = editor.layout();
    let parts: Vec<_> = (layout.clips[..2].iter())
        .map(|c| (c.speed, c.start, c.content.clone()))
        .collect();
    assert_eq!(
        parts,
        [
            (Speed::Half, ms(0), ms(0)..ms(1000)),
            (Speed::Half, ms(2000), ms(1000)..ms(2000)),
        ]
    );
    assert_eq!(texts(&editor), [(second, 3000, 600)]);
    assert_frame(&mut editor, ms(2000), 30);
    // Too near the end of a part, in film time.
    set_speed(&mut editor, first, Speed::Quadruple);
    assert_eq!(
        editor.apply(Edit::Split { at: ms(100) }),
        Err(EditError::NoRoomToSplit)
    );
}

#[test]
fn only_a_video_has_a_speed() {
    let mut editor = Editor::new().unwrap();
    let card = TitleCard::default();
    let playhead = Duration::ZERO;
    let clip = added(&mut editor, Edit::InsertTitleCard { playhead, card });
    let speed = Speed::Double;

    assert_eq!(
        editor.apply(Edit::SetSpeed { clip, speed }),
        Err(EditError::Gone)
    );
    assert_eq!(editor.layout().length, ms(3000));
}

#[test]
fn the_speed_is_saved_and_can_be_undone() {
    let (mut editor, first, _) = film("speed_saved");
    let file = common::folder("speed_saved_project").join("film.clint");
    set_speed(&mut editor, first, Speed::OneAndHalf);
    editor.save_as(&file).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&file).unwrap();
    assert_eq!(reopened.layout().clips[0].speed, Speed::OneAndHalf);
    assert_eq!(reopened.layout().length, editor.layout().length);

    assert!(editor.undo());
    assert_eq!(editor.layout().clips[0].speed, Speed::Normal);
    assert!(editor.redo());
    assert_eq!(editor.layout().clips[0].speed, Speed::OneAndHalf);
}

const SECOND: usize = 48_000;

/// Four seconds of video: 440 Hz at first, silence after `tone_ends` seconds.
fn tone_then_silence(dir: &Path, tone_ends: u32) -> (Editor, ClipId) {
    let file = dir.join("tone.mov");
    let tone = format!("0.5*sin(2*PI*440*t)*lt(t\\,{tone_ends})");
    let both = format!("{tone}|{tone}");
    let codec = ["-c:a", "pcm_s16le", "-f", "mov"];
    video_with_sound(&file, 4, &both, 48_000, &codec);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(file));
    (editor, clip)
}

/// The left channel of the whole film.
fn heard(editor: &Editor) -> Vec<f32> {
    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    samples.into_iter().step_by(CHANNELS).collect()
}

/// The time of the last sample that is clearly heard.
fn silent_from(samples: &[f32]) -> f64 {
    let last = samples.iter().rposition(|s| s.abs() > 0.1).unwrap_or(0);
    last as f64 / SECOND as f64
}

#[test]
fn the_sound_follows_the_speed_and_keeps_its_pitch() {
    let (mut editor, clip) = tone_then_silence(&common::folder("speed_sound"), 2);

    for speed in Speed::ALL {
        set_speed(&mut editor, clip, speed);
        let samples = heard(&editor);

        let film = 4.0 / speed.factor();
        assert!((samples.len() as f64 / SECOND as f64 - film).abs() < 0.001);
        // Half of the source is tone, so half of the clip is.
        let ends = silent_from(&samples);
        assert!(
            (ends - film / 2.0).abs() < 0.02,
            "{speed:?}: the tone ends at {ends} s instead of {}",
            film / 2.0
        );
        let middle = &samples[SECOND / 10..(film / 2.0 * SECOND as f64) as usize - SECOND / 10];
        assert!(
            zero_crossing_pitch(middle).abs_diff(440) <= 8,
            "{speed:?}: {} Hz",
            zero_crossing_pitch(middle)
        );
        // Full to the end, without holes.
        for tenth in middle.as_chunks::<{ SECOND / 20 }>().0 {
            assert!(peak(tenth) > 0.3, "{speed:?}: {}", peak(tenth));
        }
    }
}

#[test]
fn a_trimmed_changed_clip_sounds_from_its_new_start() {
    let (mut editor, clip) = tone_then_silence(&common::folder("speed_sound_trim"), 2);
    set_speed(&mut editor, clip, Speed::Double);

    let (edge, to) = (Edge::Start, ms(1000));
    editor.apply(Edit::Trim { clip, edge, to }).unwrap();

    // One second of tone is left, played in half of one.
    let ends = silent_from(&heard(&editor));
    assert!((ends - 0.5).abs() < 0.08, "the tone ends at {ends} s");
}

#[test]
fn the_sound_of_a_changed_clip_is_the_same_read_in_pieces_or_from_the_middle() {
    let (mut editor, clip) = tone_then_silence(&common::folder("speed_sound_pieces"), 4);
    set_speed(&mut editor, clip, Speed::OneAndHalf);
    let film = editor.film();
    let whole = heard(&editor);

    let mut in_pieces = Vec::new();
    let mut mix = film.sound();
    let mut at = 0;
    while at < film.samples() {
        let mut piece = vec![0.0; (film.samples() - at).min(2400) as usize * CHANNELS];
        mix.read(at, &mut piece).unwrap();
        at += (piece.len() / CHANNELS) as u64;
        in_pieces.extend(piece.into_iter().step_by(CHANNELS));
    }
    assert!(in_pieces == whole);

    let mut middle = vec![0.0; SECOND / 2 * CHANNELS];
    film.sound().read(SECOND as u64, &mut middle).unwrap();
    let middle: Vec<f32> = middle.into_iter().step_by(CHANNELS).collect();
    assert!(peak(&middle) > 0.3);
    assert!(zero_crossing_pitch(&middle).abs_diff(440) <= 8);
}

#[test]
fn a_pinned_sound_stays_on_its_picture_and_sounds_as_long_as_before() {
    let (mut editor, clip) = tone_then_silence(&common::folder("speed_pinned"), 4);
    let path = common::folder("speed_pinned_sound").join("noise.wav");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "sine=duration=1", "-y"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let at = ms(2000);
    let Some(Item::Sound(sound)) = editor.apply(Edit::AddSound { path, at }).unwrap() else {
        panic!("no sound was added");
    };
    let pinned = true;
    editor.apply(Edit::PinSound { sound, pinned }).unwrap();

    set_speed(&mut editor, clip, Speed::Double);

    let placed = editor.layout().sounds[0].clone();
    assert_eq!((placed.start, placed.length), (ms(1000), ms(1000)));
}

/// What a split of a changed clip must not be heard in: something like speech, with a pitch
/// that moves and syllables; something like music; and a steady tone.
const SIGNALS: [(&str, &str); 3] = [
    (
        "speech",
        "0.25*(sin(2*PI*(130*t+3*sin(2*PI*0.9*t)))\
         +0.6*sin(4*PI*(130*t+3*sin(2*PI*0.9*t)))\
         +0.4*sin(10*PI*(130*t+3*sin(2*PI*0.9*t))))*pow(sin(2*PI*1.7*t)\\,2)\
         +0.01*(random(0)-0.5)",
    ),
    (
        "music",
        "0.15*(sin(2*PI*220*t)+sin(2*PI*277.18*t)+sin(2*PI*329.63*t))\
         +0.2*sin(2*PI*880*t)*exp(-4*mod(t\\,0.5))",
    ),
    ("tone", "0.5*sin(2*PI*440*t)"),
];

const CHANGED: [Speed; 4] = [
    Speed::Half,
    Speed::OneAndHalf,
    Speed::Double,
    Speed::Quadruple,
];

/// A video of 24 seconds of one of the signals.
fn signal(dir: &Path, name: &str, expression: &str) -> (Editor, ClipId) {
    let file = common::sound::video_file(&dir.join(format!("{name}.mov")), 24, expression);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(file));
    (editor, clip)
}

/// How loud the loudest difference is, in dB below full scale.
fn difference(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    let most = a
        .iter()
        .zip(b)
        .fold(0.0f32, |most, (a, b)| most.max((a - b).abs()));
    20.0 * most.max(1e-9).log10()
}

#[test]
fn a_split_and_a_trim_of_a_changed_clip_are_not_heard() {
    let dir = common::folder("speed_sound_split");
    for (name, expression) in SIGNALS {
        let (mut editor, clip) = signal(&dir, name, expression);
        for speed in CHANGED {
            set_speed(&mut editor, clip, speed);
            let whole = heard(&editor);
            let length = editor.layout().length;

            // Many places, from the last to the first, so that each splits the first clip.
            for part in (1..12u32).rev() {
                let at = length * part / 12 + ms(u64::from(part) * 7 % 100);
                editor.apply(Edit::Split { at }).unwrap();
            }
            let split = heard(&editor);
            let worst = difference(&whole, &split);
            assert!(worst < -60.0, "{name} {speed:?}: split, {worst} dB");
            // Also where reading begins at a part.
            let film = editor.film();
            for clip in &editor.layout().clips[1..] {
                let at = (clip.start.as_nanos() * SECOND as u128 / 1_000_000_000) as usize + 240;
                let mut piece = vec![0.0; 4800 * CHANNELS];
                film.sound().read(at as u64, &mut piece).unwrap();
                let piece: Vec<f32> = piece.into_iter().step_by(CHANNELS).collect();
                let worst = difference(&whole[at..at + 4800], &piece);
                assert!(worst < -60.0, "{name} {speed:?}: from a part, {worst} dB");
            }

            // A part from which the start is trimmed sounds as it did there.
            let part = editor.layout().clips[5].clone();
            let (edge, to) = (Edge::Start, part.content.start + ms(100));
            editor
                .apply(Edit::Trim {
                    clip: part.id,
                    edge,
                    to,
                })
                .unwrap();
            let trimmed = heard(&editor);
            let lost = whole.len() - trimmed.len();
            let sample =
                |time: Duration| (time.as_nanos() * SECOND as u128 / 1_000_000_000) as usize;
            let after = sample(part.start) + 2;
            let worst = difference(&whole[after + lost..], &trimmed[after..]);
            assert!(worst < -60.0, "{name} {speed:?}: trimmed, {worst} dB");

            while editor.undo() && editor.layout().clips.len() > 1 {}
            set_speed(&mut editor, clip, speed);
        }
    }
}

#[test]
fn a_jump_into_a_changed_clip_sounds_as_playing_through() {
    let dir = common::folder("speed_sound_jump");
    for (name, expression) in SIGNALS {
        let (mut editor, clip) = signal(&dir, name, expression);
        for speed in CHANGED {
            set_speed(&mut editor, clip, speed);
            let whole = heard(&editor);
            let film = editor.film();
            let mut mix = film.sound();
            // Forward and back, over short and long ways.
            for part in [5, 2, 11, 7, 8, 1, 10, 0] {
                let at = (whole.len() * part / 12 + part * 331).min(whole.len() - 4800);
                let mut piece = vec![0.0; 4800 * CHANNELS];
                mix.read(at as u64, &mut piece).unwrap();
                let piece: Vec<f32> = piece.into_iter().step_by(CHANNELS).collect();
                let worst = difference(&whole[at..at + 4800], &piece);
                assert!(worst < -60.0, "{name} {speed:?}: at {at}, {worst} dB");
            }
        }
    }
}
