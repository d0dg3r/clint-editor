//! Music that is quieter while someone speaks, measured in the mix.

mod common;

use common::ms;
use editor::{Edit, Editor, Item, Levels, SoundId};
use std::path::{Path, PathBuf};
use std::time::Duration;

const CHANNELS: usize = 2;
const RATE: usize = 48_000;
/// The window the level of the music is measured in, in seconds: 22 waves of the tone.
const WINDOW: f64 = 0.05;
/// The level of the tone the music is made of, as a mean over its waves: its peaks reach
/// 0.2, and a mono file keeps its level on both sides.
const MUSIC: f64 = 0.2 * std::f64::consts::FRAC_1_SQRT_2;

fn music_file(path: &Path, seconds: u32) -> PathBuf {
    sound_file(path, seconds, "0.2*sin(2*PI*440*t)")
}

/// A mono file whose samples an `aevalsrc` expression gives.
fn sound_file(path: &Path, seconds: u32, expression: &str) -> PathBuf {
    let source = format!("aevalsrc='{expression}':s=48000:d={seconds}");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", &source, "-c:a", "pcm_f32le", "-y"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
    path.to_owned()
}

/// A tone that comes and goes like syllables, during the given seconds only.
fn speech(level: f32, during: &[(f32, f32)]) -> String {
    let spans: Vec<String> = during
        .iter()
        .map(|(from, to)| format!("gte(t,{from})*lt(t,{to})"))
        .collect();
    format!(
        "{level}*sin(2*PI*700*t)*(0.55+0.45*sin(2*PI*4*t))*({})",
        spans.join("+")
    )
}

/// A video with sound, whose samples an `aevalsrc` expression gives.
fn video_file(path: &Path, seconds: u32, expression: &str) -> PathBuf {
    common::sound::video_with_sound(
        path,
        seconds,
        &format!("{expression}|{expression}"),
        48_000,
        &["-c:a", "pcm_s16le", "-f", "mov"],
    );
    path.to_owned()
}

fn added_sound(editor: &mut Editor, path: PathBuf, at: Duration) -> SoundId {
    let Some(Item::Sound(id)) = editor.apply(Edit::AddSound { path, at }).unwrap() else {
        panic!("no sound was added");
    };
    id
}

fn set(editor: &mut Editor, item: Item, change: impl FnOnce(&mut Levels)) {
    let mut levels = match item {
        Item::Clip(id) => editor.layout().clip(id).unwrap().levels,
        Item::Sound(id) => editor.layout().sound(id).unwrap().levels,
        _ => panic!("no levels"),
    };
    change(&mut levels);
    editor.apply(Edit::SetLevels { item, levels }).unwrap();
}

fn quieter(editor: &mut Editor, sound: SoundId) {
    set(editor, Item::Sound(sound), |levels| {
        levels.quieter_during_speech = true;
    });
}

/// The mix of the film, once everything is measured.
fn heard(editor: &Editor) -> Vec<f32> {
    editor.loudness().wait();
    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    samples
}

/// What a sound adds to the film: the mix with it, less the mix without it.
fn part_of(editor: &mut Editor, sound: SoundId) -> Vec<f32> {
    let with = heard(editor);
    set(editor, Item::Sound(sound), |levels| levels.volume = 0);
    let without = heard(editor);
    assert!(editor.undo());
    with.iter().zip(&without).map(|(a, b)| a - b).collect()
}

/// How loud the tone of the music is around `at` seconds, in dB against how it was made.
fn db(music: &[f32], at: f64) -> f64 {
    let from = ((at * RATE as f64) as usize) * CHANNELS;
    let piece = &music[from..from + (WINDOW * RATE as f64) as usize * CHANNELS];
    let power: f64 = piece.iter().map(|&s| f64::from(s).powi(2)).sum();
    10.0 * (power / piece.len() as f64 / MUSIC.powi(2)).log10()
}

fn assert_db(music: &[f32], at: f64, expected: f64) {
    let found = db(music, at);
    assert!(
        (found - expected).abs() < 0.5,
        "{found} dB at {at} s, expected {expected}"
    );
}

/// The largest change of level from one window to the next, between two times.
fn steepest(music: &[f32], from: f64, to: f64) -> f64 {
    let windows = ((to - from) / WINDOW) as usize;
    (1..windows)
        .map(|k| {
            let at = from + k as f64 * WINDOW;
            (db(music, at) - db(music, at - WINDOW)).abs()
        })
        .fold(0.0, f64::max)
}

/// A film of a video with the given sound, with music under all of it.
fn film(dir: &Path, seconds: u32, expression: &str) -> (Editor, SoundId) {
    let video = video_file(&dir.join("clip.mov"), seconds, expression);
    let music = music_file(&dir.join("music.wav"), seconds);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let music = added_sound(&mut editor, music, Duration::ZERO);
    (editor, music)
}

/// Speech from 4 to 7 s and from 8 to 10 s of a clip of 16 s.
fn talk() -> String {
    speech(0.3, &[(4.0, 7.0), (8.0, 10.0)])
}

#[test]
fn music_is_lower_during_speech_and_back_afterwards() {
    let dir = common::folder("quieter_talk");
    let (mut editor, music) = film(&dir, 16, &talk());

    quieter(&mut editor, music);
    let part = part_of(&mut editor, music);

    for at in [0.0, 2.0, 3.5] {
        assert_db(&part, at, 0.0);
    }
    // Lowered by the first word, and through the pause of one second.
    for at in [4.0, 5.5, 7.0, 7.5, 7.95, 9.9] {
        assert_db(&part, at, -12.0);
    }
    for at in [11.2, 13.0, 15.9] {
        assert_db(&part, at, 0.0);
    }
    // It sinks before the first word and rises after the last one, without a jump.
    let (sinking, rising) = (db(&part, 3.75), db(&part, 10.5));
    assert!((-9.0..-3.0).contains(&sinking), "{sinking}");
    assert!((-9.0..-3.0).contains(&rising), "{rising}");
    let steepest = steepest(&part, 0.0, 15.9);
    assert!(steepest < 2.0, "{steepest} dB within {WINDOW} s");
}

#[test]
fn quiet_background_noise_does_not_lower_the_music() {
    let dir = common::folder("quieter_noise");
    // About -46 dB, and a hum of -23 dB below what speech is made of.
    let noise = "0.008*(2*random(0)-1)+0.1*sin(2*PI*50*t)";
    let (mut editor, music) = film(&dir, 8, noise);

    quieter(&mut editor, music);
    let part = part_of(&mut editor, music);

    for tenth in 0..79 {
        assert_db(&part, f64::from(tenth) / 10.0, 0.0);
    }
}

#[test]
fn loud_rumble_below_speech_does_not_lower_the_music() {
    let dir = common::folder("quieter_rumble");
    let rumble = "0.4*sin(2*PI*40*t)+0.2*sin(2*PI*80*t)";
    let (mut editor, music) = film(&dir, 8, rumble);

    quieter(&mut editor, music);

    assert_db(&part_of(&mut editor, music), 4.0, 0.0);
}

#[test]
fn a_short_knock_does_not_lower_the_music() {
    let dir = common::folder("quieter_knock");
    let knock = "0.8*(2*random(0)-1)*gte(t,3)*lt(t,3.15)";
    let (mut editor, music) = film(&dir, 8, knock);

    quieter(&mut editor, music);
    let part = part_of(&mut editor, music);

    for at in [2.8, 3.3, 3.6] {
        assert_db(&part, at, 0.0);
    }
}

#[test]
fn noise_that_is_reduced_away_does_not_lower_the_music() {
    let dir = common::folder("quieter_reduced");
    // Loud enough to lower the music as it was recorded.
    let (mut editor, music) = film(&dir, 16, "0.12*(2*random(0)-1)");
    let clip = Item::Clip(editor.layout().clips[0].id);
    quieter(&mut editor, music);
    assert_db(&part_of(&mut editor, music), 8.0, -12.0);

    set(&mut editor, clip, |levels| {
        levels.noise = editor::NoiseReduction::Strong;
    });

    assert_db(&part_of(&mut editor, music), 8.0, 0.0);
    assert!(editor.undo());
    assert_db(&part_of(&mut editor, music), 8.0, -12.0);
}

#[test]
fn it_is_off_until_switched_on() {
    let dir = common::folder("quieter_off");
    let (mut editor, music) = film(&dir, 8, &speech(0.3, &[(2.0, 6.0)]));

    assert!(!editor.layout().sounds[0].levels.quieter_during_speech);
    assert_db(&part_of(&mut editor, music), 4.0, 0.0);
}

#[test]
fn the_volume_and_fades_of_the_person_still_apply() {
    let dir = common::folder("quieter_levels");
    let (mut editor, music) = film(&dir, 16, &talk());

    set(&mut editor, Item::Sound(music), |levels| {
        levels.volume = 50;
        levels.fade_out = ms(4000);
    });
    quieter(&mut editor, music);
    // Not `part_of`, which silences by the volume that is tested here.
    let with = heard(&editor);
    editor
        .apply(Edit::Delete(vec![Item::Sound(music)]))
        .unwrap();
    let without = heard(&editor);
    let part: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - b).collect();

    assert_db(&part, 2.0, -6.0);
    assert_db(&part, 5.0, -18.0);
    // Half way through the fade out.
    assert_db(&part, 13.975, -12.0);
}

#[test]
fn what_cannot_be_heard_does_not_lower_the_music_and_the_volume_counts() {
    let dir = common::folder("quieter_muted");
    let (mut editor, music) = film(&dir, 8, &speech(0.3, &[(2.0, 6.0)]));
    let clip = Item::Clip(editor.layout().clips[0].id);
    quieter(&mut editor, music);

    set(&mut editor, clip, |levels| levels.volume = 0);
    assert_db(&part_of(&mut editor, music), 4.0, 0.0);
    // So far down that it is no louder than a noise.
    set(&mut editor, clip, |levels| levels.volume = 2);
    assert_db(&part_of(&mut editor, music), 4.0, 0.0);
    set(&mut editor, clip, |levels| levels.volume = 100);
    assert_db(&part_of(&mut editor, music), 4.0, -12.0);
}

#[test]
fn a_comment_and_an_overlay_lower_the_music_but_other_sounds_do_not() {
    let dir = common::folder("quieter_speakers");
    let (mut editor, music) = film(&dir, 20, "0");
    let other = sound_file(&dir.join("other.wav"), 2, &speech(0.3, &[(0.0, 2.0)]));
    let words = sound_file(&dir.join("words.wav"), 2, &speech(0.3, &[(0.0, 2.0)]));
    let inset = video_file(&dir.join("inset.mov"), 2, &speech(0.3, &[(0.0, 2.0)]));
    added_sound(&mut editor, other, ms(3000));
    let comment = Edit::AddComment {
        path: words,
        at: ms(9000),
    };
    editor.apply(comment).unwrap();
    let overlay = Edit::AddOverlay {
        path: inset,
        at: ms(15_000),
    };
    editor.apply(overlay).unwrap();

    quieter(&mut editor, music);
    let part = part_of(&mut editor, music);

    assert_db(&part, 4.0, 0.0);
    assert_db(&part, 10.0, -12.0);
    assert_db(&part, 16.0, -12.0);
}

#[test]
fn a_comment_and_a_clip_have_no_such_switch() {
    let dir = common::folder("quieter_no_switch");
    let (mut editor, _) = film(&dir, 8, "0");
    let words = sound_file(&dir.join("words.wav"), 2, &speech(0.3, &[(0.0, 2.0)]));
    let comment = Edit::AddComment {
        path: words,
        at: ms(1000),
    };
    let Some(Item::Sound(comment)) = editor.apply(comment).unwrap() else {
        panic!("no comment was added");
    };
    let clip = editor.layout().clips[0].id;
    let before = heard(&editor);

    quieter(&mut editor, comment);
    set(&mut editor, Item::Clip(clip), |levels| {
        levels.quieter_during_speech = true;
    });

    let layout = editor.layout();
    assert!(!layout.sound(comment).unwrap().levels.quieter_during_speech);
    assert!(!layout.clips[0].levels.quieter_during_speech);
    assert!(heard(&editor) == before);
}

#[test]
fn several_pieces_of_music_and_one_that_starts_in_the_middle_of_speech() {
    let dir = common::folder("quieter_several");
    let (mut editor, first) = film(&dir, 16, &talk());
    let late = music_file(&dir.join("late.wav"), 10);
    let late = added_sound(&mut editor, late, ms(5000));
    quieter(&mut editor, first);
    quieter(&mut editor, late);

    let part = part_of(&mut editor, late);
    // Already low when it begins, and back with the other one.
    assert_db(&part, 5.0, -12.0);
    assert_db(&part, 9.0, -12.0);
    assert_db(&part, 12.0, 0.0);
    assert_db(&part_of(&mut editor, first), 5.0, -12.0);
}

#[test]
fn a_split_and_seeking_do_not_change_what_is_heard() {
    let dir = common::folder("quieter_split");
    let (mut editor, music) = film(&dir, 16, &talk());
    quieter(&mut editor, music);
    let whole = heard(&editor);

    // In the middle of speech, and in a pause, off the tenths of the measurement.
    for at in [ms(5033), ms(7450)] {
        editor.apply(Edit::Split { at }).unwrap();
    }
    assert!(heard(&editor) == whole);

    // Read from anywhere, it is the same to the sample.
    let film = editor.film();
    let mut sound = film.sound();
    for from in [3 * RATE + 117, 10 * RATE + 7, 0, 5 * RATE] {
        let mut piece = vec![0.0; 1000 * CHANNELS];
        sound.read(from as u64, &mut piece).unwrap();
        assert!(piece == whole[from * CHANNELS..(from + 1000) * CHANNELS]);
    }
}

#[test]
fn a_transition_between_two_speaking_clips_keeps_the_music_down() {
    let dir = common::folder("quieter_transition");
    let first = video_file(&dir.join("first.mov"), 6, &speech(0.3, &[(0.0, 6.0)]));
    let second = video_file(&dir.join("second.mov"), 6, &speech(0.3, &[(0.0, 6.0)]));
    let music = music_file(&dir.join("music.wav"), 12);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(first)).unwrap();
    editor.apply(Edit::AddMedia(second)).unwrap();
    let clip = editor.layout().clips[0].id;
    let transition = Some(editor::Transition::default());
    editor
        .apply(Edit::SetTransition { clip, transition })
        .unwrap();
    let music = added_sound(&mut editor, music, Duration::ZERO);
    quieter(&mut editor, music);

    let part = part_of(&mut editor, music);

    for at in [4.9, 5.5, 6.0, 7.0] {
        assert_db(&part, at, -12.0);
    }
}

#[test]
fn a_faster_clip_lowers_the_music_where_its_words_are_heard() {
    let dir = common::folder("quieter_speed");
    let (mut editor, music) = film(&dir, 16, &speech(0.3, &[(8.0, 12.0)]));
    let clip = editor.layout().clips[0].id;
    let speed = editor::Speed::Double;
    editor.apply(Edit::SetSpeed { clip, speed }).unwrap();
    quieter(&mut editor, music);

    let part = part_of(&mut editor, music);

    assert_db(&part, 3.0, 0.0);
    assert_db(&part, 4.2, -12.0);
    assert_db(&part, 5.8, -12.0);
    assert_db(&part, 7.5, 0.0);
}

#[test]
fn undo_redo_saving_and_copying_keep_it() {
    let dir = common::folder("quieter_saved");
    let data = dir.join("data");
    let video = video_file(&dir.join("clip.mov"), 10, &speech(0.3, &[(2.0, 4.0)]));
    let music = music_file(&dir.join("music.wav"), 5);
    let mut editor = common::started(&data);
    editor.apply(Edit::AddMedia(video)).unwrap();
    let music = added_sound(&mut editor, music, Duration::ZERO);
    let on = |editor: &Editor| -> Vec<bool> {
        let sounds = editor.layout().sounds;
        sounds
            .iter()
            .map(|s| s.levels.quieter_during_speech)
            .collect()
    };
    let before = heard(&editor);

    quieter(&mut editor, music);
    let after = heard(&editor);
    assert!(before != after);
    assert!(editor.undo());
    assert_eq!(on(&editor), [false]);
    assert!(heard(&editor) == before);
    assert!(editor.redo());
    assert!(heard(&editor) == after);

    let items = vec![Item::Sound(music)];
    let at = ms(5000);
    editor.apply(Edit::CopyTo { items, at }).unwrap();
    assert_eq!(on(&editor), [true, true]);
    let copied = heard(&editor);
    editor.finish_saving().unwrap();
    drop(editor);

    let editor = common::started(&data);
    assert_eq!(on(&editor), [true, true]);
    assert!(heard(&editor) == copied);
}

#[test]
fn a_project_from_before_opens_with_the_music_as_it_was() {
    let dir = common::folder("quieter_older");
    let data = dir.join("data");
    let project = dir.join("film.clint");
    let (video, music) = (
        video_file(&dir.join("clip.mov"), 5, &speech(0.3, &[(1.0, 3.0)])),
        music_file(&dir.join("music.wav"), 5),
    );
    let mut editor = common::started(&data);
    editor.apply(Edit::AddMedia(video)).unwrap();
    added_sound(&mut editor, music, Duration::ZERO);
    editor.save_as(&project).unwrap();
    let recorded = heard(&editor);
    drop(editor);
    let text = std::fs::read_to_string(&project).unwrap();
    let older = text.replace("\"version\": 6", "\"version\": 5");
    assert!(!older.contains("quieter_during"), "{older}");
    std::fs::write(&project, older).unwrap();

    let mut editor = common::started(&data);
    editor.open(&project).unwrap();

    assert!(!editor.layout().sounds[0].levels.quieter_during_speech);
    assert!(heard(&editor) == recorded);
}

#[test]
fn an_export_waits_for_the_measurement_and_sounds_like_the_preview() {
    let dir = common::folder("quieter_export");
    // The speech is so quiet in the clip that it hardly adds to the exported music.
    let (mut editor, music) = film(&dir, 20, &speech(0.03, &[(8.0, 12.0)]));
    quieter(&mut editor, music);

    // Without waiting.
    let target = dir.join("film.mp4");
    let cancel = std::sync::atomic::AtomicBool::new(false);
    editor.export(&target).run(&cancel, |_| {}).unwrap();

    let decoded = common::tool("ffmpeg")
        .arg("-i")
        .arg(&target)
        .args(["-vn", "-f", "f32le", "-ar", "48000", "-ac", "2", "-"])
        .output()
        .unwrap();
    let exported: Vec<f32> = (decoded.stdout.as_chunks::<4>().0.iter())
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    let preview = heard(&editor);
    for at in [2.0, 7.0, 10.0, 15.0] {
        let (out, here) = (db(&exported, at), db(&preview, at));
        assert!((out - here).abs() < 0.5, "{out} and {here} dB at {at} s");
    }
    assert!(db(&preview, 10.0) < db(&preview, 2.0) - 9.0);
}

#[test]
fn faint_noise_and_speech_that_only_evening_makes_loud_do_not_lower_the_sound() {
    // Judged as recorded, with the volume: neither is loud enough to be speech.
    for (name, expression) in [
        ("noise", "0.017*(2*random(0)-1)".to_owned()),
        ("faint", speech(0.008, &[(4.0, 7.0)])),
    ] {
        let dir = common::folder(&format!("quieter_evened_{name}"));
        let (mut editor, music) = film(&dir, 16, &expression);
        let clip = editor.layout().clips[0].id;
        set(&mut editor, Item::Clip(clip), |levels| levels.even = true);
        quieter(&mut editor, music);

        let part = part_of(&mut editor, music);

        for at in [1.0, 5.0, 6.0, 12.0] {
            assert_db(&part, at, 0.0);
        }
    }
}
