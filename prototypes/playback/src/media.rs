//! Synthetic 1080p30 test clips. Every frame carries its number as a barcode in the
//! luma plane, so each decoder can be checked for landing on exactly the right frame.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const W: usize = 1920;
pub const H: usize = 1080;
pub const FPS: usize = 30;
pub const FRAMES: usize = 60 * FPS;
const CELL: usize = 16;

/// (name, encoder arguments). gop30 looks like a phone recording, gop250 like a web download.
pub const VARIANTS: [(&str, &[&str]); 3] = [
    ("h264-gop30", &["-c:v", "libx264", "-preset", "fast", "-b:v", "17M", "-g", "30", "-bf", "0"]),
    ("h264-gop250", &["-c:v", "libx264", "-preset", "fast", "-b:v", "8M", "-g", "250", "-bf", "3"]),
    ("hevc-gop30", &["-c:v", "libx265", "-preset", "veryfast", "-b:v", "10M", "-g", "30", "-tag:v", "hvc1", "-x265-params", "log-level=error"]),
];

pub fn dir() -> PathBuf {
    std::env::var_os("MEDIA_DIR").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("media"), PathBuf::from)
}

pub fn clips(variant: &str) -> [PathBuf; 3] {
    [0, 1, 2].map(|i| dir().join(format!("{variant}-{i}.mp4")))
}

pub fn read_barcode(luma: &[u8], stride: usize) -> usize {
    (0..12).fold(0, |n, bit| {
        let sample = luma[(CELL / 2) * stride + bit * CELL + CELL / 2];
        n | (usize::from(sample > 128) << bit)
    })
}

/// Smooth value noise, larger than the picture so that it can pan.
fn texture(seed: u32, w: usize, h: usize) -> Vec<u8> {
    let hash = |x: usize, y: usize, o: usize| {
        let mut n = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ (o as u32 * 97 + seed).wrapping_mul(2246822519);
        n = (n ^ (n >> 13)).wrapping_mul(1274126177);
        ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
    };
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let (mut v, mut amp) = (0.0, 0.5);
            for (o, cell) in [256usize, 64, 16, 4].into_iter().enumerate() {
                let (cx, cy) = (x / cell, y / cell);
                let (fx, fy) = ((x % cell) as f32 / cell as f32, (y % cell) as f32 / cell as f32);
                let a = hash(cx, cy, o) * (1.0 - fx) + hash(cx + 1, cy, o) * fx;
                let b = hash(cx, cy + 1, o) * (1.0 - fx) + hash(cx + 1, cy + 1, o) * fx;
                v += (a * (1.0 - fy) + b * fy) * amp;
                amp *= 0.5;
            }
            out[y * w + x] = (20.0 + v * 210.0) as u8;
        }
    }
    out
}

fn write_clip(path: &Path, seed: usize, args: &[&str]) {
    let mut child = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "1920x1080", "-r", "30", "-i", "-"])
        .args(args)
        .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg not found");
    let mut stdin = child.stdin.take().unwrap();
    let (tw, th) = (W + 512, H + 512);
    let tex = texture(seed as u32 * 7919 + 1, tw, th);
    let mut frame = vec![0u8; W * H * 3 / 2];
    let mut rng = 0x9e3779b9u32 + seed as u32;
    for k in 0..FRAMES {
        let t = k as f32 / 30.0 + seed as f32;
        let (ox, oy) = ((256.0 + 250.0 * (t * 0.7).sin()) as usize, (256.0 + 250.0 * (t * 0.5).cos()) as usize);
        let (bx, by) = (960.0 + 600.0 * (t * 1.9).cos(), 540.0 + 300.0 * (t * 2.3).sin());
        for y in 0..H {
            let row = &tex[(y + oy) * tw + ox..][..W];
            for (x, (dst, src)) in frame[y * W..][..W].iter_mut().zip(row).enumerate() {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                let grain = (rng >> 29) as u8; // sensor noise, keeps the bit rate honest
                let ball = (x as f32 - bx).powi(2) + (y as f32 - by).powi(2) < 120.0f32.powi(2);
                *dst = if ball { 215 } else { src + grain };
            }
        }
        let (u, v) = frame[W * H..].split_at_mut(W * H / 4);
        u.fill((128.0 + 50.0 * (t * 0.3 + seed as f32 * 2.0).sin()) as u8);
        v.fill((128.0 + 50.0 * (t * 0.4 + seed as f32 * 3.0).cos()) as u8);
        for bit in 0..12 {
            let level = if k >> bit & 1 == 1 { 235 } else { 16 };
            for y in 0..CELL {
                frame[y * W + bit * CELL..][..CELL].fill(level);
            }
        }
        stdin.write_all(&frame).unwrap();
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

pub fn ensure() {
    std::fs::create_dir_all(dir()).unwrap();
    std::thread::scope(|s| {
        for (name, args) in VARIANTS {
            for (i, path) in clips(name).into_iter().enumerate() {
                if !path.exists() {
                    println!("creating test clip {}", path.display());
                    s.spawn(move || {
                        let part = path.with_extension("part.mp4");
                        write_clip(&part, i, args);
                        std::fs::rename(&part, &path).unwrap();
                    });
                }
            }
        }
    });
}
