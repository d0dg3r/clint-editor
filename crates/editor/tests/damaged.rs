//! Files and pictures that cannot be read must not end the program.

mod common;

use editor::{Edit, EditError, Editor, OpenError, PictureError, Size};
use std::path::Path;
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 320,
    height: 180,
};

/// Ten pictures, each with its own grey and each decodable on its own (Motion JPEG).
fn counting_video(path: &Path) {
    let codec = ["-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj420p"];
    common::video(path, (320, 180), 10, &codec, |frame, _, _| [grey(frame); 3]);
}

fn grey(frame: u32) -> u8 {
    u8::try_from(30 + frame * 20).unwrap()
}

/// Overwrites the data of the chosen pictures with zeros.
fn damage(path: &Path, frames: &[usize]) {
    let output = common::tool("ffprobe")
        .args(["-select_streams", "v", "-show_entries", "packet=pos,size"])
        .args(["-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success());
    let packets: Vec<(usize, usize)> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let mut fields = line.split(',').map(|f| f.parse().unwrap());
            let size = fields.next().unwrap();
            (fields.next().unwrap(), size)
        })
        .collect();
    let mut bytes = std::fs::read(path).unwrap();
    for &frame in frames {
        let (start, size) = packets[frame];
        bytes[start..start + size].fill(0);
    }
    std::fs::write(path, bytes).unwrap();
}

fn grey_shown_at(editor: &mut Editor, frame: u32) -> u8 {
    let time = Duration::from_secs_f64(f64::from(frame) / 30.0);
    let picture = editor.picture_at(time, PREVIEW).unwrap();
    common::colour_at(&picture, 160, 90)[0]
}

#[track_caller]
fn assert_grey(found: u8, frame: u32) {
    assert!(
        found.abs_diff(grey(frame)) <= 3,
        "grey is {found}, expected that of picture {frame}, {}",
        grey(frame)
    );
}

#[test]
fn a_picture_that_cannot_be_decoded_is_skipped() {
    let file = common::folder("damaged_picture").join("counting.mov");
    counting_video(&file);
    damage(&file, &[0, 5]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddVideo(file)).unwrap();

    // The picture before stays on; at the very start there is none, so the next one shows.
    assert_grey(grey_shown_at(&mut editor, 5), 4);
    assert_grey(grey_shown_at(&mut editor, 6), 6);
    assert_grey(grey_shown_at(&mut editor, 0), 1);
}

#[test]
fn a_video_without_a_single_decodable_picture_gives_an_error() {
    let file = common::folder("all_damaged").join("counting.mov");
    counting_video(&file);
    damage(&file, &(0..10).collect::<Vec<_>>());
    let mut editor = Editor::new().unwrap();

    // Refusing it on import would be right too; crashing would not.
    if editor.apply(Edit::AddVideo(file.clone())).is_ok() {
        let result = editor.picture_at(Duration::ZERO, PREVIEW);
        assert_eq!(
            result.unwrap_err(),
            PictureError::CannotDecode { path: file }
        );
    }
}

#[test]
fn a_file_that_is_no_video_or_photo_is_refused_and_changes_nothing() {
    let dir = common::folder("no_video");
    let text = dir.join("notes.txt");
    std::fs::write(&text, "not a video\n".repeat(100)).unwrap();
    let junk = dir.join("junk.mp4");
    std::fs::write(&junk, [7u8; 5000]).unwrap();
    let sound = dir.join("sound.wav");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "sine=duration=1", "-y"])
        .arg(&sound)
        .status()
        .unwrap();
    assert!(status.success());
    let mut editor = Editor::new().unwrap();

    for (path, reason) in [
        (dir.join("missing.mp4"), OpenError::Unreadable),
        (junk, OpenError::Unreadable),
        (text, OpenError::NoVideo),
        (sound, OpenError::Sound),
    ] {
        let result = editor.apply(Edit::AddVideo(path.clone()));

        assert_eq!(result, Err(EditError::CannotOpen { path, reason }));
    }
    assert!(editor.layout().clips.is_empty());
}

/// What a header says about the length is not to be trusted: the curve is as long as
/// the sound that is there.
#[test]
fn a_waveform_ends_with_the_sound_whatever_the_file_says() {
    let file = common::folder("short_waveform").join("cut.mka");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=100"])
        .args(["-c:a", "pcm_s16le", "-y"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(status.success());
    let contents = std::fs::read(&file).unwrap();
    std::fs::write(&file, &contents[..contents.len() / 10]).unwrap();

    let waveform = editor::Waveforms::default().of(&file).unwrap();

    let seconds = waveform.peaks.len() / editor::PEAKS_PER_SECOND as usize;
    assert!((9..=12).contains(&seconds), "{seconds}");
}
