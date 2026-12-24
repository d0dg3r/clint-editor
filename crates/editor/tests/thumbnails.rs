//! The small pictures of the film strip, made apart from the editor.

mod common;

use editor::{Editor, Look, PictureError, Size};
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
        let first = thumbnails.picture(&file, Duration::ZERO, 0, Look::default(), SMALL);
        let later = thumbnails.picture(
            &file,
            Duration::from_millis(1500),
            0,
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

    let result = thumbnails.picture(&file, Duration::ZERO, 0, Look::default(), SMALL);

    assert_eq!(
        result.map(|picture| picture.size),
        Err(PictureError::CannotDecode { path: file })
    );
}
