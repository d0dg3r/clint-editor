//! A file that stops being readable, as when a drive or a network share goes away, is not
//! taken for its end.

// The failure is made through `/proc`.
#![cfg(target_os = "linux")]

mod common;

use editor::{Edit, Editor, ExportError, PictureError, Size, SoundError};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

unsafe extern "C" {
    fn dup2(old: i32, new: i32) -> i32;
}

/// From now on every read through a handle that is open on `file` fails: each is turned
/// into a handle of the folder, which cannot be read.
fn break_reading(file: &Path) {
    let file = file.canonicalize().unwrap();
    let folder = File::open(file.parent().unwrap()).unwrap();
    let mut broken = 0;
    for entry in std::fs::read_dir("/proc/self/fd").unwrap() {
        let entry = entry.unwrap();
        if std::fs::read_link(entry.path()).is_ok_and(|target| target == file) {
            let number = entry.file_name().to_str().unwrap().parse().unwrap();
            assert_eq!(unsafe { dup2(folder.as_raw_fd(), number) }, number);
            broken += 1;
        }
    }
    assert!(broken > 0, "{} is not open", file.display());
}

/// Three seconds of noise, so that the file is far larger than what is read ahead.
fn noisy_video(path: &Path) {
    let silent = path.with_extension("silent.mp4");
    common::video(&silent, (320, 180), 90, common::H264, |frame, x, y| {
        let noise = (x * 7919 + y * 104_729 + frame * 1_299_709).wrapping_mul(2_654_435_761);
        [(noise >> 24) as u8, (noise >> 16) as u8, (noise >> 8) as u8]
    });
    common::sound::add_sound(&silent, path, 3, "random(0)-0.5", 48_000, &["-c:a", "aac"]);
}

fn film(test: &str) -> (PathBuf, PathBuf, Editor) {
    let dir = common::folder(test);
    let video = dir.join("noise.mp4");
    noisy_video(&video);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video.clone())).unwrap();
    (dir, video, editor)
}

#[test]
fn an_export_fails_and_keeps_the_old_film_if_a_file_cannot_be_read_any_more() {
    let (dir, video, editor) = film("read_error_export");
    let target = dir.join("film.mp4");
    std::fs::write(&target, "the old film").unwrap();
    let program = Path::new(env!("FFMPEG_DIR")).join("bin/ffmpeg");
    let mut broken = false;

    let result = editor
        .export(&target)
        .with_ffmpeg(program)
        .run(&AtomicBool::new(false), |_| {
            if !broken {
                break_reading(&video);
                broken = true;
            }
        });

    assert_eq!(
        result,
        Err(ExportError::Picture(PictureError::CannotRead {
            path: video.clone()
        }))
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "the old film");
}

#[test]
fn a_picture_is_not_made_from_what_was_read_before_the_failure() {
    let (_, video, editor) = film("read_error_picture");
    let mut pictures = editor.film().pictures(Size {
        width: 320,
        height: 180,
    });
    pictures.frame(0).unwrap();
    break_reading(&video);

    let failure = (1..90).find_map(|frame| pictures.frame(frame).err());

    assert_eq!(
        failure,
        Some(PictureError::CannotRead {
            path: video.clone()
        })
    );
    // Opened anew, it is read again.
    pictures.frame(60).unwrap();
}

#[test]
fn sound_that_cannot_be_read_any_more_is_an_error_not_silence() {
    let (_, video, editor) = film("read_error_sound");
    let mut sound = editor.film().sound();
    let mut part = vec![0.0; 9600];
    sound.read(0, &mut part).unwrap();
    break_reading(&video);

    let failure = (1..30).find_map(|tenth| sound.read(tenth * 4800, &mut part).err());

    assert_eq!(failure, Some(SoundError { path: video }));
}

/// How many handles of this process are open on `file`.
fn open_handles(file: &Path) -> usize {
    let file = file.canonicalize().unwrap();
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter(|entry| {
            let path = entry.as_ref().unwrap().path();
            std::fs::read_link(path).is_ok_and(|target| target == file)
        })
        .count()
}

#[test]
fn a_next_clip_that_cannot_be_opened_is_not_tried_again_and_again() {
    let dir = common::folder("read_errors_prepare");
    let [first, second] = ["first", "second"].map(|name| dir.join(format!("{name}.mp4")));
    let mut editor = Editor::new().unwrap();
    for file in [&first, &second] {
        common::video(file, (320, 180), 30, common::H264, |_, _, _| [90; 3]);
        editor.apply(Edit::AddMedia(file.clone())).unwrap();
    }
    let video = std::fs::read(&second).unwrap();
    std::fs::write(&second, b"no video").unwrap();
    let size = Size {
        width: 320,
        height: 180,
    };
    let mut pictures = editor.film().pictures(size);
    pictures.prepare(Duration::ZERO);
    std::fs::write(&second, video).unwrap();

    pictures.prepare(Duration::ZERO);
    assert_eq!(open_handles(&second), 0);

    // At the cut it is opened as usual.
    pictures.at(Duration::from_millis(1500)).unwrap();
    assert_eq!(open_handles(&second), 1);
}
