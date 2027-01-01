//! What is read after a jump is what playing through gives.

mod common;

use common::sound::video_with_sound;
use editor::{CHANNELS, Edit, Editor};
use std::time::Duration;

const SECOND: usize = 48_000;

/// How far what is read after each jump is from what playing through gives, in dB of full
/// scale.
fn after_jumps(name: &str, rate: u32, codec: &[&str]) -> Vec<f64> {
    let dir = common::folder(&format!("seeking_{name}"));
    let video = dir.join(format!(
        "sound.{}",
        if name == "vorbis" || name.starts_with("mkv") {
            "mkv"
        } else {
            "mp4"
        }
    ));
    // Sweeping, so that no shift by a few samples goes unnoticed.
    let tone = "0.4*sin(2*PI*(300*t+60*t*t))";
    video_with_sound(&video, 8, &format!("{tone}|{tone}"), rate, codec);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let film = editor.film();
    let mut through = vec![0.0; film.samples() as usize * CHANNELS];
    let mut sound = film.sound();
    for (n, piece) in through.chunks_mut(1024 * CHANNELS).enumerate() {
        sound.read(n as u64 * 1024, piece).unwrap();
    }
    let mut jumping = film.sound();
    [5.3, 1.0, 1.05, 3.7, 0.0, 6.5, 2.2, 0.1, 0.31]
        .map(|at: f64| {
            let from = (at * SECOND as f64) as usize;
            let expected = &through[from * CHANNELS..][..SECOND / 5 * CHANNELS];
            let read = |mix: &mut editor::SoundMix| {
                let mut out = vec![0.0; SECOND / 5 * CHANNELS];
                mix.read(from as u64, &mut out).unwrap();
                out.iter()
                    .zip(expected)
                    .fold(0.0f32, |most, (a, b)| most.max((a - b).abs()))
            };
            let apart = read(&mut film.sound()).max(read(&mut jumping));
            20.0 * f64::from(apart).max(1e-9).log10()
        })
        .to_vec()
}

#[test]
fn a_jump_gives_what_playing_through_gives() {
    let formats: [(&str, u32, &[&str]); 10] = [
        ("pcm", 44_100, &["-c:a", "pcm_s16le", "-f", "mov"]),
        (
            "aac",
            48_000,
            &["-c:a", "aac", "-b:a", "192k", "-aac_pns", "0"],
        ),
        (
            "aac_44",
            44_100,
            &["-c:a", "aac", "-b:a", "192k", "-aac_pns", "0"],
        ),
        ("mp3", 44_100, &["-c:a", "libmp3lame", "-b:a", "192k"]),
        ("opus", 48_000, &["-c:a", "libopus", "-b:a", "128k"]),
        ("vorbis", 48_000, &["-c:a", "libvorbis"]),
        ("ac3", 48_000, &["-c:a", "ac3", "-b:a", "192k"]),
        ("flac", 44_100, &["-c:a", "flac", "-strict", "-2"]),
        (
            "mkv_aac",
            48_000,
            &["-c:a", "aac", "-b:a", "192k", "-aac_pns", "0"],
        ),
        (
            "mkv_aac_44",
            44_100,
            &["-c:a", "aac", "-b:a", "192k", "-aac_pns", "0"],
        ),
    ];
    let mut wrong = Vec::new();
    for (name, rate, codec) in formats {
        let apart = after_jumps(name, rate, codec);
        println!("{name}: {apart:.0?}");
        if apart.iter().any(|&apart| apart > -60.0) {
            wrong.push(name);
        }
    }
    assert!(wrong.is_empty(), "not the same after a jump: {wrong:?}");
}

#[test]
fn nothing_is_heard_at_a_cut_made_by_splitting() {
    let dir = common::folder("seeking_split");
    let video = dir.join("sound.mp4");
    let tone = "0.4*sin(2*PI*(300*t+60*t*t))";
    let codec = ["-c:a", "aac", "-b:a", "192k", "-aac_pns", "0"];
    video_with_sound(&video, 8, &format!("{tone}|{tone}"), 44_100, &codec);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let whole = |editor: &Editor| {
        let film = editor.film();
        let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
        film.sound().read(0, &mut samples).unwrap();
        samples
    };
    let unsplit = whole(&editor);

    let at = Duration::from_millis(3700);
    editor.apply(Edit::Split { at }).unwrap();
    let split = whole(&editor);

    assert_eq!(split.len(), unsplit.len());
    let most = split
        .iter()
        .zip(&unsplit)
        .fold(0.0f32, |most, (a, b)| most.max((a - b).abs()));
    assert!(most < 0.001, "{most}");
}
