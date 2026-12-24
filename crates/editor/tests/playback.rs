//! Which source picture is shown at which film time, read one picture after the other.

mod common;

use editor::{Edit, Editor, Film, Size};

const SMALL: Size = Size {
    width: 320,
    height: 180,
};

/// Every picture of a test video has its own grey, so a neighbouring picture is noticed.
fn grey(source_frame: u64) -> u8 {
    u8::try_from(16 + source_frame * 3).unwrap()
}

#[track_caller]
fn assert_source_frame(picture: &editor::Picture, source_frame: u64, film_frame: u64) {
    let found = common::colour_at(picture, 160, 90)[0];
    assert!(
        found.abs_diff(grey(source_frame)) <= 1,
        "film picture {film_frame} has grey {found}, expected {} of source picture {source_frame}",
        grey(source_frame)
    );
}

#[test]
fn videos_with_other_frame_rates_play_at_their_own_speed() {
    let dir = common::folder("frame_rates");
    for rate in [24, 60] {
        let file = dir.join(format!("{rate}.mp4"));
        let count = |frame, _, _| [grey(u64::from(frame)); 3];
        common::video_at(&file, rate, (320, 180), rate, common::H264, count);
        let mut editor = Editor::new().unwrap();
        editor.apply(Edit::AddMedia(file)).unwrap();
        let film = editor.film();
        assert_eq!(film.frames(), 30);

        let mut pictures = film.pictures(SMALL);
        for frame in 0..film.frames() {
            let picture = pictures.frame(frame).unwrap();
            // The last source picture that begins at or before the film picture.
            assert_source_frame(&picture, frame * u64::from(rate) / 30, frame);
        }
    }
}

#[test]
fn a_cut_shows_the_next_clip_from_its_first_picture() {
    let dir = common::folder("cut_pictures");
    let mut editor = Editor::new().unwrap();
    // 31 pictures are not a whole number of microseconds.
    for name in ["a", "b", "c"] {
        let file = dir.join(format!("{name}.mp4"));
        let count = |frame, _, _| [grey(u64::from(frame)); 3];
        common::video(&file, (320, 180), 31, common::H264, count);
        editor.apply(Edit::AddMedia(file)).unwrap();
    }
    let film = editor.film();
    assert_eq!(film.frames(), 93);

    let mut pictures = film.pictures(SMALL);
    for frame in 0..film.frames() {
        let picture = pictures.frame(frame).unwrap();
        assert_source_frame(&picture, frame % 31, frame);
        assert_eq!(Film::frame_of(Film::frame_time(frame)), frame);
    }
    // Jumping back into an earlier clip and forward again.
    for frame in [45, 3, 92, 30, 31, 0] {
        assert_source_frame(&pictures.frame(frame).unwrap(), frame % 31, frame);
    }
}

#[test]
fn the_key_picture_is_the_last_one_that_needs_no_other_pictures() {
    let file = common::folder("key_pictures").join("counting.mp4");
    let codec = [common::H264, &["-g", "20"]].concat();
    common::video(&file, (320, 180), 60, &codec, |frame, _, _| {
        [grey(u64::from(frame)); 3]
    });
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(file)).unwrap();
    let mut pictures = editor.film().pictures(SMALL);

    for (frame, key) in [(0, 0), (19, 0), (20, 20), (55, 40), (33, 20)] {
        let picture = pictures.key_frame_at(Film::frame_time(frame)).unwrap();
        assert_source_frame(&picture, key, frame);
        // The exact picture follows from there.
        assert_source_frame(&pictures.frame(frame).unwrap(), frame, frame);
    }
}

#[test]
fn an_edit_does_not_change_a_film_that_was_taken_before() {
    let file = common::folder("film_snapshot").join("red.mp4");
    common::video(&file, (320, 180), 30, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(file.clone())).unwrap();
    let before = editor.film();

    editor.apply(Edit::AddMedia(file)).unwrap();

    assert_eq!(before.frames(), 30);
    assert_eq!(editor.film().frames(), 60);
}
