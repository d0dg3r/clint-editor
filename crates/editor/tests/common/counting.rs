//! A video whose pictures can be told apart, so that a neighbouring one is noticed.

use editor::{Editor, Size};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Every picture of the video has its own grey.
pub fn grey(frame: u32) -> u8 {
    u8::try_from(16 + frame * 3).unwrap()
}

/// Two seconds of counting greys.
pub fn video(dir: &Path) -> PathBuf {
    let file = dir.join("counting.mp4");
    super::video(&file, (64, 36), 60, super::H264, |frame, _, _| {
        [grey(frame); 3]
    });
    file
}

/// The picture of the film at `time` is picture `frame` of the video.
#[track_caller]
pub fn assert_frame(editor: &mut Editor, time: Duration, frame: u32) {
    let size = Size {
        width: 64,
        height: 36,
    };
    let picture = editor.picture_at(time, size).unwrap();
    let found = super::colour_at(&picture, 32, 18)[0];
    assert!(
        found.abs_diff(grey(frame)) <= 1,
        "at {time:?} the grey is {found}, expected {} of frame {frame}",
        grey(frame)
    );
}
