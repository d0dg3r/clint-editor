//! Test media: short clips, generated with the `ffmpeg` program of the pinned build.

#![allow(dead_code)] // Each test file uses its own part.

use editor::{ClipId, Edit, Editor, Item, TitleCard};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub mod counting;
pub mod hdr;

pub const RED: [u8; 3] = [220, 30, 30];
pub const GREEN: [u8; 3] = [30, 200, 30];
pub const BLUE: [u8; 3] = [30, 30, 220];
pub const YELLOW: [u8; 3] = [230, 220, 30];

/// A new, empty folder for the files of one test.
pub fn folder(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs the pinned `ffmpeg` or `ffprobe` and returns its standard output.
pub fn tool(name: &str) -> Command {
    let dir = Path::new(env!("FFMPEG_DIR"));
    let mut command = Command::new(dir.join("bin").join(name));
    if cfg!(target_os = "linux") {
        command.env("LD_LIBRARY_PATH", dir.join("lib"));
    }
    command.args(["-hide_banner", "-loglevel", "error"]);
    command
}

/// H.264 in BT.709, as cameras write it. libopenh264 is the H.264 encoder of LGPL builds.
pub const H264: &[&str] = &["-c:v", "libopenh264", "-b:v", "4M", "-pix_fmt", "yuv420p"];

/// Writes a video at 30 fps; `pixel(frame, x, y)` gives the colour.
pub fn video(
    path: &Path,
    size: (u32, u32),
    frames: u32,
    codec: &[&str],
    pixel: impl Fn(u32, u32, u32) -> [u8; 3],
) {
    video_at(path, 30, size, frames, codec, pixel);
}

/// Like `video`, with `rate` pictures per second.
pub fn video_at(
    path: &Path,
    rate: u32,
    (width, height): (u32, u32),
    frames: u32,
    codec: &[&str],
    pixel: impl Fn(u32, u32, u32) -> [u8; 3],
) {
    let mut child = tool("ffmpeg")
        .args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-r",
            &rate.to_string(),
        ])
        .args(["-s", &format!("{width}x{height}"), "-i", "-"])
        .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv"])
        .args(["-colorspace", "bt709", "-color_range", "tv"])
        .args(codec)
        .args(["-movflags", "+write_colr", "-y"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("cannot run ffmpeg");
    let mut stdin = child.stdin.take().unwrap();
    for frame in 0..frames {
        let mut picture = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height {
            for x in 0..width {
                picture.extend(pixel(frame, x, y));
            }
        }
        stdin.write_all(&picture).unwrap();
    }
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success(), "ffmpeg failed for {path:?}: {status}");
}

/// Four differently coloured quarters, so turned or mirrored pictures are noticed:
/// red top left, green top right, blue bottom left, yellow bottom right.
pub fn quarters(width: u32, height: u32) -> impl Fn(u32, u32, u32) -> [u8; 3] {
    move |_, x, y| match (x < width / 2, y < height / 2) {
        (true, true) => RED,
        (false, true) => GREEN,
        (true, false) => BLUE,
        (false, false) => YELLOW,
    }
}

/// The colour of one pixel, as red, green, blue.
pub fn colour_at(picture: &editor::Picture, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * picture.size.width + x) * 4) as usize;
    let bgra = &picture.bgra[start..start + 4];
    [bgra[2], bgra[1], bgra[0]]
}

/// Video coding and graphics drivers shift colours a little.
#[track_caller]
pub fn assert_colour(picture: &editor::Picture, x: u32, y: u32, expected: [u8; 3]) {
    let found = colour_at(picture, x, y);
    let close = found.iter().zip(expected).all(|(f, e)| f.abs_diff(e) <= 12);
    assert!(close, "pixel {x},{y} is {found:?}, expected {expected:?}");
}

/// Compares with `tests/reference/<name>.png`. Allowed differences: a mean of 1 per channel,
/// and 0.5 % of the pixels off by more than 8 in some channel.
///
/// `UPDATE_REFERENCES=1 cargo test` writes the references anew; look at them before committing.
/// After a failure the actual and difference pictures are in `target/reference-failures`.
#[track_caller]
pub fn assert_matches_reference(picture: &editor::Picture, name: &str) {
    let actual = image::RgbImage::from_fn(picture.size.width, picture.size.height, |x, y| {
        image::Rgb(colour_at(picture, x, y))
    });
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/reference")
        .join(format!("{name}.png"));
    if std::env::var_os("UPDATE_REFERENCES").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        actual.save(&path).unwrap();
        return;
    }

    let failures = Path::new(env!("CARGO_TARGET_TMPDIR")).join("../reference-failures");
    let keep = |kind: &str, image: &image::RgbImage| {
        std::fs::create_dir_all(&failures).unwrap();
        image
            .save(failures.join(format!("{name}.{kind}.png")))
            .unwrap();
    };
    let reference = match image::open(&path) {
        Ok(reference) => reference.to_rgb8(),
        Err(error) => {
            keep("actual", &actual);
            panic!("cannot read {}: {error}", path.display());
        }
    };
    if reference.dimensions() != actual.dimensions() {
        keep("actual", &actual);
        panic!(
            "{name} is {:?}, the reference {:?}",
            actual.dimensions(),
            reference.dimensions()
        );
    }

    let mut total = 0u64;
    let mut far_off = 0u64;
    let difference = image::RgbImage::from_fn(actual.width(), actual.height(), |x, y| {
        let (a, b) = (actual.get_pixel(x, y).0, reference.get_pixel(x, y).0);
        let channels = [0, 1, 2].map(|i| a[i].abs_diff(b[i]));
        total += channels.iter().map(|&c| u64::from(c)).sum::<u64>();
        far_off += u64::from(channels.iter().any(|&c| c > 8));
        image::Rgb(channels.map(|c| c.saturating_mul(16)))
    });
    let pixels = u64::from(actual.width() * actual.height());
    let mean = total as f64 / (pixels * 3) as f64;
    let share = far_off as f64 / pixels as f64;
    if mean > 1.0 || share > 0.005 {
        keep("actual", &actual);
        keep("difference", &difference);
        panic!(
            "{name} differs: mean {mean:.2}, {:.2} % of the pixels far off",
            share * 100.0
        );
    }
}

pub mod sound;

/// Writes a picture file; its type follows from the name. `pixel(x, y)` gives the colour.
pub fn photo(path: &Path, (width, height): (u32, u32), pixel: impl Fn(u32, u32) -> [u8; 3]) {
    let mut child = tool("ffmpeg")
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
        .args(["-s", &format!("{width}x{height}"), "-i", "-"])
        .args(["-frames:v", "1", "-update", "1", "-q:v", "2", "-y"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("cannot run ffmpeg");
    let mut picture = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            picture.extend(pixel(x, y));
        }
    }
    child.stdin.take().unwrap().write_all(&picture).unwrap();
    assert!(
        child.wait().unwrap().success(),
        "ffmpeg failed for {path:?}"
    );
}

/// Adds to a JPEG the note a camera writes about how it was held (EXIF orientation 1 to 8).
pub fn hold_camera(path: &Path, orientation: u16) {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0".to_vec();
    // One entry: tag 0x0112, a 16-bit number, one of it.
    exif.extend([1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0]);
    exif.extend(orientation.to_le_bytes());
    exif.extend([0, 0, 0, 0, 0, 0]);
    let jpeg = std::fs::read(path).unwrap();
    let length = u16::try_from(exif.len() + 2).unwrap();
    let mut with = jpeg[..2].to_vec();
    with.extend([0xff, 0xe1]);
    with.extend(length.to_be_bytes());
    with.extend(exif);
    with.extend(&jpeg[2..]);
    std::fs::write(path, with).unwrap();
}

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Applies an edit that adds a clip and says which.
pub fn added(editor: &mut Editor, edit: Edit) -> ClipId {
    let Some(Item::Clip(id)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    id
}

/// Two title cards of three seconds.
pub fn two_cards() -> (Editor, ClipId, ClipId) {
    let mut editor = Editor::new().unwrap();
    let ids = [0, 3000].map(|at| {
        let edit = Edit::InsertTitleCard {
            playhead: ms(at),
            card: TitleCard::default(),
        };
        added(&mut editor, edit)
    });
    (editor, ids[0], ids[1])
}

/// An editor as the app starts it, with its data in `data`.
pub fn started(data: &Path) -> Editor {
    let mut editor = Editor::new().unwrap();
    editor.resume(data).unwrap();
    editor
}

/// The originals of the clips, in the order of the film.
pub fn sources(editor: &Editor) -> Vec<PathBuf> {
    let layout = editor.layout();
    layout
        .clips
        .iter()
        .filter_map(|clip| clip.source().map(Path::to_owned))
        .collect()
}
