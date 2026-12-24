//! The sound of a film, pulled from the editor without any output device.

mod common;

use common::sound::{add_sound, peak, tone_video, video_with_sound, zero_crossing_pitch};
use editor::{CHANNELS, Edit, Editor, Film, SAMPLE_RATE, Size};

const SECOND: u64 = SAMPLE_RATE as u64;

/// The samples of the left channel from `start`, `length` long.
fn left(sound: &mut editor::SoundMix, start: u64, length: u64) -> Vec<f32> {
    let mut samples = vec![0.0; length as usize * CHANNELS];
    sound.read(start, &mut samples).unwrap();
    samples.into_iter().step_by(CHANNELS).collect()
}

#[test]
fn the_sound_of_two_videos_follows_without_a_gap_at_the_cut() {
    let dir = common::folder("sound_cut");
    let (low, high) = (dir.join("low.mp4"), dir.join("high.mp4"));
    tone_video(&low, 1, 400, 48_000, &["-c:a", "aac"]);
    // Another sample rate, so it has to be resampled.
    tone_video(&high, 1, 1000, 44_100, &["-c:a", "aac"]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddVideo(low)).unwrap();
    editor.apply(Edit::AddVideo(high)).unwrap();
    let film = editor.film();
    assert_eq!(film.samples(), 2 * SECOND);

    let whole = left(&mut film.sound(), 0, 2 * SECOND);

    // 10 ms on each side of the cut are as loud as the middle of the clips.
    let at_cut = SECOND as usize;
    for window in [at_cut - 480..at_cut, at_cut..at_cut + 480] {
        let loudest = peak(&whole[window.clone()]);
        assert!(loudest > 0.3, "{window:?} only reaches {loudest}");
    }
    let pitch = |from: usize| zero_crossing_pitch(&whole[from..from + 24_000]);
    assert!(pitch(12_000).abs_diff(400) <= 4, "{}", pitch(12_000));
    assert!(pitch(60_000).abs_diff(1000) <= 4, "{}", pitch(60_000));
}

/// Silence with a beep from 1.5 to 1.6 seconds.
const BEEP: &str = "0.8*sin(2*PI*1000*t)*between(t,1.5,1.6)";

/// The first sample from `from` on that is not silent.
fn onset(sound: &mut editor::SoundMix, from: u64) -> u64 {
    let samples = left(sound, from, 2 * SECOND);
    from + samples.iter().position(|s| s.abs() > 0.1).expect("no beep") as u64
}

/// The picture turns white in the same moment as the beep begins.
#[test]
fn sound_and_picture_stay_together_wherever_reading_starts() {
    let dir = common::folder("in_step");
    let white_at_beep = |frame, _, _| [if frame < 45 { 16 } else { 235 }; 3];
    // Containers and codecs shift timestamps in different ways.
    let kinds: [(&str, &[&str], u32); 4] = [
        ("aac.mp4", &["-c:a", "aac"], 44_100),
        ("opus.mkv", &["-c:a", "libopus"], 48_000),
        ("pcm.mov", &["-c:a", "pcm_s16le"], 48_000),
        // Camcorder recordings count their time from anywhere.
        (
            "late.ts",
            &["-c:a", "aac", "-output_ts_offset", "100"],
            48_000,
        ),
    ];
    for (name, codec, rate) in kinds {
        let silent = dir.join(format!("silent-{name}"));
        common::video(&silent, (320, 180), 90, common::H264, white_at_beep);
        let file = dir.join(name);
        add_sound(&silent, &file, 3, BEEP, rate, codec);
        let mut editor = Editor::new().unwrap();
        editor.apply(Edit::AddVideo(file.clone())).unwrap();
        // A second copy: the same must hold in a clip that does not start at zero.
        editor.apply(Edit::AddVideo(file)).unwrap();
        let film = editor.film();
        let second = editor.layout().clips[1].start;
        let second = (second.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as u64;

        let mut sound = film.sound();
        let mut pictures = film.pictures(Size {
            width: 64,
            height: 36,
        });
        let beep = 3 * SECOND / 2;
        // Forwards, backwards, into the run-up of the beep and right before it.
        for (from, expected) in [
            (0, beep),
            (second + SECOND, second + beep),
            (beep - 4800, beep),
            (second + beep - 100, second + beep),
            (SECOND, beep),
        ] {
            let found = onset(&mut sound, from);
            // Within 5 ms; lossy codecs smear the start a little.
            assert!(
                found.abs_diff(expected) <= 240,
                "{name}: reading from {from} hears the beep at {found}, expected {expected}"
            );
        }
        // The first film picture at or after the beep; 1600 samples make one picture.
        let flash = (second + beep).div_ceil(1600);
        for (frame, white) in [(flash, true), (flash - 1, false), (45, true), (44, false)] {
            let grey = common::colour_at(&pictures.frame(frame).unwrap(), 32, 18)[0];
            assert_eq!(grey > 128, white, "{name}: picture {frame} has grey {grey}");
        }
    }
}

#[test]
fn reading_in_pieces_gives_the_same_sound_as_reading_at_once() {
    let dir = common::folder("sound_pieces");
    let (first, second) = (dir.join("a.mp4"), dir.join("b.mp4"));
    let sweep = "0.4*sin(2*PI*(200+300*t)*t)";
    video_with_sound(&first, 1, sweep, 44_100, &["-c:a", "aac"]);
    video_with_sound(&second, 1, sweep, 22_050, &["-c:a", "aac", "-ac", "1"]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddVideo(first)).unwrap();
    editor.apply(Edit::AddVideo(second)).unwrap();
    let film = editor.film();

    let whole = left(&mut film.sound(), 0, 2 * SECOND);
    let mut sound = film.sound();
    let pieces: Vec<f32> = (0..2 * SECOND / 1600)
        .flat_map(|piece| left(&mut sound, piece * 1600, 1600))
        .collect();

    let different = whole.iter().zip(&pieces).position(|(a, b)| a != b);
    assert_eq!(different, None);
    assert!(peak(&whole[SECOND as usize + 4800..][..4800]) > 0.2);
}

#[test]
fn a_video_without_sound_is_silent_and_so_is_everything_past_the_end() {
    let dir = common::folder("sound_silent");
    let (mute, loud) = (dir.join("mute.mp4"), dir.join("loud.mp4"));
    common::video(&mute, (320, 180), 30, common::H264, |_, _, _| common::RED);
    tone_video(&loud, 1, 400, 48_000, &["-c:a", "aac"]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddVideo(mute)).unwrap();
    editor.apply(Edit::AddVideo(loud)).unwrap();

    let whole = left(&mut editor.film().sound(), 0, 3 * SECOND);

    let second = SECOND as usize;
    assert_eq!(peak(&whole[..second]), 0.0);
    assert!(peak(&whole[second..2 * second]) > 0.3);
    assert_eq!(peak(&whole[2 * second..]), 0.0);
}

#[test]
fn a_file_that_has_vanished_is_reported() {
    let file = common::folder("sound_vanished").join("tone.mp4");
    tone_video(&file, 1, 400, 48_000, &["-c:a", "aac"]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddVideo(file.clone())).unwrap();
    let film: Film = editor.film();
    std::fs::remove_file(&file).unwrap();

    let error = film.sound().read(0, &mut [0.0; 512]).unwrap_err();

    assert_eq!(error.path, file);
}
