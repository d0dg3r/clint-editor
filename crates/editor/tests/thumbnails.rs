//! The small pictures of the film strip, made apart from the editor.

mod common;

use editor::{Editor, Look, PictureError, ShownPart, Size};
use std::time::Duration;

const SMALL: Size = Size {
    width: 96,
    height: 54,
};

#[test]
fn a_thumbnail_shows_the_source_at_its_time_on_another_thread() {
    let dir = common::folder("thumbnail");
    let file = dir.join("red_then_green.mp4");
    common::video(&file, (64, 36), 60, common::H264, |frame, _, _| {
        if frame < 30 {
            common::RED
        } else {
            common::GREEN
        }
    });
    let editor = Editor::new().unwrap();
    let mut thumbnails = editor.thumbnails();

    // It does not borrow the editor, so the interface can go on using that.
    let (first, later) = std::thread::spawn(move || {
        let first = thumbnails.picture(
            &file,
            Duration::ZERO,
            0,
            ShownPart::WHOLE,
            Look::default(),
            SMALL,
        );
        let later = thumbnails.picture(
            &file,
            Duration::from_millis(1500),
            0,
            ShownPart::WHOLE,
            Look::default(),
            SMALL,
        );
        (first.unwrap(), later.unwrap())
    })
    .join()
    .unwrap();

    assert_eq!(first.size, SMALL);
    common::assert_colour(&first, 48, 27, common::RED);
    common::assert_colour(&later, 48, 27, common::GREEN);
}

#[test]
fn a_file_that_is_gone_gives_no_thumbnail() {
    let file = common::folder("thumbnail_gone").join("gone.mp4");
    let mut thumbnails = Editor::new().unwrap().thumbnails();

    let result = thumbnails.picture(
        &file,
        Duration::ZERO,
        0,
        ShownPart::WHOLE,
        Look::default(),
        SMALL,
    );

    assert_eq!(
        result.map(|picture| picture.size),
        Err(PictureError::CannotDecode { path: file })
    );
}

/// Each open video holds a decoder's memory, and on Windows its file stays locked.
#[cfg(target_os = "linux")]
#[test]
fn only_the_last_two_videos_stay_open() {
    let dir = common::folder("thumbnail_open");
    let mut thumbnails = Editor::new().unwrap().thumbnails();
    for number in 0..4 {
        let file = dir.join(format!("{number}.mp4"));
        common::video(&file, (64, 36), 5, common::H264, |_, _, _| common::RED);
        thumbnails
            .picture(
                &file,
                Duration::ZERO,
                0,
                ShownPart::WHOLE,
                Look::default(),
                SMALL,
            )
            .unwrap();
    }

    let open: std::collections::BTreeSet<_> = std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|entry| std::fs::read_link(entry.unwrap().path()).ok())
        .filter(|file| file.starts_with(&dir))
        .filter_map(|file| file.file_name().map(|name| name.to_owned()))
        .collect();
    assert_eq!(open, ["2.mp4".into(), "3.mp4".into()].into());
}
