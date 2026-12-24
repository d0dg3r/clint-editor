//! Test videos with sound, and ways to look at samples.

use std::path::Path;

/// A grey 320 by 180 video of `seconds` whose sound is given by an `aevalsrc` expression.
pub fn video_with_sound(path: &Path, seconds: u32, expression: &str, rate: u32, codec: &[&str]) {
    let silent = path.with_extension("silent.mp4");
    super::video(&silent, (320, 180), seconds * 30, super::H264, |_, _, _| {
        [128; 3]
    });
    add_sound(&silent, path, seconds, expression, rate, codec);
}

/// Copies the picture of `video` into `path` and adds the sound.
pub fn add_sound(
    video: &Path,
    path: &Path,
    seconds: u32,
    expression: &str,
    rate: u32,
    codec: &[&str],
) {
    let source = format!("aevalsrc='{expression}':s={rate}:d={seconds}");
    let status = super::tool("ffmpeg")
        .arg("-i")
        .arg(video)
        .args(["-f", "lavfi", "-i", &source])
        .args(["-c:v", "copy"])
        .args(codec)
        .args(["-shortest", "-y"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg failed for {path:?}");
}

/// A video with a tone of `pitch` hertz at half of full scale.
pub fn tone_video(path: &Path, seconds: u32, pitch: u32, rate: u32, codec: &[&str]) {
    let expression = format!("0.5*sin(2*PI*{pitch}*t)");
    video_with_sound(path, seconds, &expression, rate, codec);
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

/// The pitch of a pure tone in hertz, at 48 kHz.
pub fn zero_crossing_pitch(samples: &[f32]) -> u32 {
    let rising = samples
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    (rising as f64 * 48_000.0 / samples.len() as f64).round() as u32
}
