//! HDR test videos with known colours. Every number comes from the published formulas:
//! ITU-R BT.2100 (PQ, HLG, BT.2020), BT.2087 (BT.709 to BT.2020) and BT.2408 (reference
//! white is 203 cd/m²).

use super::tool;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;

/// The transfer curve a video is coded with.
#[derive(Debug, Clone, Copy)]
pub enum Curve {
    Hlg,
    Pq,
}

/// A colour of light: linear red, green and blue in BT.709, where 1 is the reference white.
pub type Light = [f64; 3];

/// Lossless, so that the colours are exactly those written.
pub const FFV1_10: &[&str] = &["-c:v", "ffv1", "-pix_fmt", "yuv420p10le"];

/// What an ordinary screen is to show for light up to where highlights are rolled off.
pub fn shown(light: Light) -> [u8; 3] {
    light.map(|value| (255.0 * value.powf(1.0 / 2.4)).round() as u8)
}

/// The BT.2100 signal of red, green and blue.
fn signal(curve: Curve, [r, g, b]: Light) -> [f64; 3] {
    // BT.2087: the same light in the primaries of BT.2020.
    let nits = [
        0.6274 * r + 0.3293 * g + 0.0433 * b,
        0.0691 * r + 0.9195 * g + 0.0114 * b,
        0.0164 * r + 0.0880 * g + 0.8956 * b,
    ]
    .map(|value| value * 203.0);
    match curve {
        Curve::Pq => nits.map(|nits| {
            let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
            let (c1, c2, c3) = (3424.0 / 4096.0, 2413.0 / 128.0, 2392.0 / 128.0);
            let power = (nits / 10000.0_f64).powf(m1);
            ((c1 + c2 * power) / (1.0 + c3 * power)).powf(m2)
        }),
        Curve::Hlg => {
            // The inverse of the picture a screen of 1000 cd/m² makes of the scene.
            let luminance = 0.2627 * nits[0] + 0.6780 * nits[1] + 0.0593 * nits[2];
            let scene = (luminance / 1000.0).powf(1.0 / 1.2);
            let (a, b, c) = (0.178_832_77, 0.284_668_92, 0.559_910_73);
            nits.map(|nits| {
                let e = if luminance > 0.0 {
                    nits / (1000.0 * scene.powf(0.2))
                } else {
                    0.0
                };
                if e <= 1.0 / 12.0 {
                    (3.0 * e).sqrt()
                } else {
                    a * (12.0 * e - b).ln() + c
                }
            })
        }
    }
}

/// Y, Cb and Cr in 10 bits, limited range, BT.2020.
fn codes(curve: Curve, light: Light) -> [u16; 3] {
    let [r, g, b] = signal(curve, light);
    let y = 0.2627 * r + 0.6780 * g + 0.0593 * b;
    let cb = (b - y) / 1.8814;
    let cr = (r - y) / 1.4746;
    [64.0 + 876.0 * y, 512.0 + 896.0 * cb, 512.0 + 896.0 * cr].map(|code| code.round() as u16)
}

/// Writes a video of `frames` pictures with one upright strip for each light, side by side.
pub fn video(
    path: &Path,
    curve: Curve,
    codec: &[&str],
    (width, height): (u32, u32),
    frames: u32,
    strips: &[Light],
) {
    video_through(path, curve, "", codec, (width, height), frames, strips);
}

/// Like `video`, with further filters between the tagged pictures and the encoder.
pub fn video_through(
    path: &Path,
    curve: Curve,
    filters: &str,
    codec: &[&str],
    (width, height): (u32, u32),
    frames: u32,
    strips: &[Light],
) {
    let transfer = match curve {
        Curve::Hlg => "arib-std-b67",
        Curve::Pq => "smpte2084",
    };
    let tags = format!(
        "setparams=color_primaries=bt2020:color_trc={transfer}:colorspace=bt2020nc:range=tv"
    );
    let mut child = tool("ffmpeg")
        .args(["-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-r", "30"])
        .args(["-s", &format!("{width}x{height}"), "-i", "-"])
        .args(["-vf", &format!("{tags}{filters}")])
        .args(codec)
        .arg("-y")
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("cannot run ffmpeg");
    let strips: Vec<_> = strips.iter().map(|&light| codes(curve, light)).collect();
    let mut picture = Vec::new();
    for (plane, (width, height)) in [
        (width, height),
        (width / 2, height / 2),
        (width / 2, height / 2),
    ]
    .into_iter()
    .enumerate()
    {
        for _ in 0..height {
            for x in 0..width {
                let strip = x as usize * strips.len() / width as usize;
                picture.extend(strips[strip][plane].to_le_bytes());
            }
        }
    }
    let mut stdin = child.stdin.take().unwrap();
    for _ in 0..frames {
        stdin.write_all(&picture).unwrap();
    }
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success(), "ffmpeg failed for {path:?}: {status}");
}
