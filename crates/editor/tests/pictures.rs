mod common;

use common::{BLUE, GREEN, RED, YELLOW, assert_colour, assert_matches_reference};
use editor::{Borders, Decoding, Edit, Editor, Item, Size};
use std::path::Path;
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};

fn editor_with(file: &Path) -> Editor {
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(file.to_owned())).unwrap();
    editor
}

#[test]
fn the_picture_of_a_video_is_the_right_way_up_with_its_own_colours() {
    let file = common::folder("right_way_up").join("quarters.mp4");
    common::video(
        &file,
        (320, 180),
        30,
        common::H264,
        common::quarters(320, 180),
    );

    let picture = editor_with(&file)
        .picture_at(Duration::ZERO, PREVIEW)
        .unwrap();

    assert_eq!(picture.size, PREVIEW);
    assert_colour(&picture, 160, 90, RED);
    assert_colour(&picture, 480, 90, GREEN);
    assert_colour(&picture, 160, 270, BLUE);
    assert_colour(&picture, 480, 270, YELLOW);
    assert_matches_reference(&picture, "quarters");
}

const BLACK: [u8; 3] = [0, 0, 0];

/// Every picture of the video has its own grey, so a neighbouring picture is noticed.
fn grey_of_frame(frame: u32) -> u8 {
    u8::try_from(16 + frame * 3).unwrap()
}

#[test]
fn a_film_time_shows_the_picture_of_the_video_at_that_time() {
    let file = common::folder("film_time").join("counting.mp4");
    // Two seconds with only two key frames, so most pictures are reached by decoding forward.
    let codec = [common::H264, &["-g", "45"]].concat();
    common::video(&file, (320, 180), 60, &codec, |frame, _, _| {
        [grey_of_frame(frame); 3]
    });
    let mut editor = editor_with(&file);

    // Out of order: going back has to work as well as going on.
    for frame in [0, 31, 59, 7, 44, 45, 46] {
        let time = Duration::from_secs_f64(f64::from(frame) / 30.0);
        let picture = editor.picture_at(time, PREVIEW).unwrap();
        let found = common::colour_at(&picture, 320, 180)[0];
        assert!(
            found.abs_diff(grey_of_frame(frame)) <= 1,
            "at frame {frame} the grey is {found}, expected {}",
            grey_of_frame(frame)
        );
    }
}

#[test]
fn a_second_video_follows_the_first_without_a_gap() {
    let dir = common::folder("second_video");
    let (first, second) = (dir.join("red.mp4"), dir.join("blue.mp4"));
    common::video(&first, (320, 180), 30, common::H264, |_, _, _| RED);
    common::video(&second, (320, 180), 30, common::H264, |_, _, _| BLUE);
    let mut editor = editor_with(&first);
    editor.apply(Edit::AddMedia(second)).unwrap();

    let before = editor
        .picture_at(Duration::from_millis(966), PREVIEW)
        .unwrap();
    let after = editor.picture_at(Duration::from_secs(1), PREVIEW).unwrap();

    assert_colour(&before, 320, 180, RED);
    assert_colour(&after, 320, 180, BLUE);
}

#[test]
fn the_picture_is_black_where_there_is_no_clip() {
    let file = common::folder("no_clip").join("red.mp4");
    common::video(&file, (320, 180), 30, common::H264, |_, _, _| RED);

    let empty = Editor::new()
        .unwrap()
        .picture_at(Duration::ZERO, PREVIEW)
        .unwrap();
    let past_the_end = editor_with(&file)
        .picture_at(Duration::from_secs(1), PREVIEW)
        .unwrap();

    assert_colour(&empty, 320, 180, BLACK);
    assert_colour(&past_the_end, 320, 180, BLACK);
}

#[test]
fn a_tall_video_gets_black_bars_at_the_sides() {
    let file = common::folder("tall").join("tall.mp4");
    common::video(
        &file,
        (180, 320),
        30,
        common::H264,
        common::quarters(180, 320),
    );

    let mut editor = Editor::new().unwrap();
    let added = editor.apply(Edit::AddMedia(file)).unwrap();
    let Some(Item::Clip(clip)) = added else {
        panic!("no clip was added");
    };
    let borders = Borders::Black;
    editor.apply(Edit::SetBorders { clip, borders }).unwrap();

    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();

    // 360 pixels high makes the video 202.5 wide, from 218.75 to 421.25.
    assert_colour(&picture, 214, 90, BLACK);
    assert_colour(&picture, 224, 90, RED);
    assert_colour(&picture, 416, 270, YELLOW);
    assert_colour(&picture, 426, 270, BLACK);
    assert_matches_reference(&picture, "tall");
}

/// Phones store the picture as the sensor sees it and note how to turn it.
/// `-display_rotation` is in degrees counter-clockwise.
#[test]
fn a_video_with_a_rotation_note_is_shown_turned() {
    let dir = common::folder("rotation");
    let stored = dir.join("stored.mp4");
    common::video(
        &stored,
        (320, 180),
        30,
        common::H264,
        common::quarters(320, 180),
    );
    // Stored:  red green      Turned by 90°, counter-clockwise:  green yellow
    //          blue yellow                                      red   blue
    let expected: [(&[&str], _); 4] = [
        (&["-display_rotation", "90"], [GREEN, YELLOW, RED, BLUE]),
        (&["-display_rotation", "180"], [YELLOW, BLUE, GREEN, RED]),
        (&["-display_rotation", "270"], [BLUE, RED, YELLOW, GREEN]),
        // Front cameras may note that the picture is mirrored.
        (&["-display_hflip"], [GREEN, RED, YELLOW, BLUE]),
    ];
    for (i, (note, [top_left, top_right, bottom_left, bottom_right])) in
        expected.into_iter().enumerate()
    {
        let file = dir.join(format!("turned{i}.mp4"));
        let status = common::tool("ffmpeg")
            .args(note)
            .arg("-i")
            .arg(&stored)
            .args(["-c", "copy", "-y"])
            .arg(&file)
            .status()
            .unwrap();
        assert!(status.success());

        // A square target shows both orientations large enough to probe.
        let square = Size {
            width: 320,
            height: 320,
        };
        let picture = editor_with(&file)
            .picture_at(Duration::ZERO, square)
            .unwrap();

        assert_colour(&picture, 120, 120, top_left);
        assert_colour(&picture, 200, 120, top_right);
        assert_colour(&picture, 120, 200, bottom_left);
        assert_colour(&picture, 200, 200, bottom_right);
    }
}

/// The renderer takes 8-bit 4:2:0 as it is; everything else is converted first.
/// Ten bits is what phones record in HDR mode.
#[test]
fn other_pixel_formats_show_the_same_colours() {
    let dir = common::folder("pixel_formats");
    for format in ["yuv420p10le", "yuv444p", "yuv422p", "bgr0"] {
        let file = dir.join(format!("{format}.mkv"));
        // An odd size: the colour planes of 4:2:0 are then rounded up.
        let codec = ["-c:v", "ffv1", "-pix_fmt", format];
        common::video(&file, (321, 181), 5, &codec, common::quarters(321, 181));

        let picture = editor_with(&file)
            .picture_at(Duration::ZERO, PREVIEW)
            .unwrap();

        assert_colour(&picture, 160, 90, RED);
        assert_colour(&picture, 480, 90, GREEN);
        assert_colour(&picture, 160, 270, BLUE);
        assert_colour(&picture, 480, 270, YELLOW);
    }
}

/// On a machine without a graphics card both editors decode on the CPU, which is fine.
#[test]
fn graphics_card_and_cpu_decoding_show_the_same_picture() {
    let file = common::folder("both_decoders").join("counting.mp4");
    common::video(
        &file,
        (640, 360),
        60,
        common::H264,
        common::quarters(640, 360),
    );
    let time = Duration::from_secs(1);
    let mut cpu_only = Editor::with_decoding(Decoding::CpuOnly).unwrap();
    cpu_only.apply(Edit::AddMedia(file.clone())).unwrap();

    let chosen = editor_with(&file).picture_at(time, PREVIEW).unwrap();
    let cpu = cpu_only.picture_at(time, PREVIEW).unwrap();

    assert_eq!(cpu.hardware_decoder, None);
    for (x, y) in [(160, 90), (480, 90), (160, 270), (480, 270)] {
        assert_colour(&chosen, x, y, common::colour_at(&cpu, x, y));
    }
}

/// CI has no graphics card. Run by hand on real machines: `cargo test -- --ignored`.
#[test]
#[ignore = "needs a graphics card that decodes H.264"]
fn the_graphics_card_decodes_where_it_can() {
    let file = common::folder("graphics_card").join("quarters.mp4");
    common::video(
        &file,
        (640, 360),
        30,
        common::H264,
        common::quarters(640, 360),
    );

    let picture = editor_with(&file)
        .picture_at(Duration::from_millis(500), PREVIEW)
        .unwrap();

    println!("decoded with {:?}", picture.hardware_decoder);
    assert!(picture.hardware_decoder.is_some());
    assert_colour(&picture, 160, 90, RED);
    assert_colour(&picture, 480, 270, YELLOW);
}

#[test]
fn a_large_video_shown_small_keeps_its_quarters() {
    let file = common::folder("large_shown_small").join("quarters.mp4");
    common::video(
        &file,
        (3840, 2160),
        5,
        common::H264,
        common::quarters(3840, 2160),
    );

    let picture = editor_with(&file)
        .picture_at(Duration::ZERO, PREVIEW)
        .unwrap();

    assert_eq!(picture.size, PREVIEW);
    assert_colour(&picture, 160, 90, RED);
    assert_colour(&picture, 480, 90, GREEN);
    assert_colour(&picture, 160, 270, BLUE);
    assert_colour(&picture, 480, 270, YELLOW);
}

/// CI has no graphics card. Run by hand on real machines: `cargo test -- --ignored`.
#[test]
#[ignore = "needs a graphics card that decodes H.264"]
fn the_graphics_card_shows_a_large_video_small() {
    let file = common::folder("graphics_card_large").join("quarters.mp4");
    common::video(
        &file,
        (3840, 2160),
        5,
        common::H264,
        common::quarters(3840, 2160),
    );

    let picture = editor_with(&file)
        .picture_at(Duration::from_millis(66), PREVIEW)
        .unwrap();

    println!("decoded with {:?}", picture.hardware_decoder);
    assert!(picture.hardware_decoder.is_some());
    assert_colour(&picture, 160, 90, RED);
    assert_colour(&picture, 480, 270, YELLOW);
}

/// Phones also record HEVC and AV1. AV1 takes another decoder on the CPU than on the card.
#[test]
fn hevc_and_av1_videos_show_their_picture() {
    // Made with `common::video` and libkvazaar on Linux: that encoder fails on Windows.
    let hevc = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/hevc.mp4");
    let av1 = common::folder("codecs").join("av1.mp4");
    let codec = ["-c:v", "libsvtav1", "-pix_fmt", "yuv420p"];
    common::video(&av1, (640, 360), 10, &codec, common::quarters(640, 360));
    for file in [hevc, av1] {
        for decoding in [Decoding::Auto, Decoding::CpuOnly] {
            let mut editor = Editor::with_decoding(decoding).unwrap();
            editor.apply(Edit::AddMedia(file.clone())).unwrap();

            let picture = editor
                .picture_at(Duration::from_millis(200), PREVIEW)
                .unwrap();

            assert_colour(&picture, 160, 90, RED);
            assert_colour(&picture, 480, 270, YELLOW);
        }
    }
}

/// Camcorder recordings (MPEG-TS) count their time from anywhere, not from zero,
/// and can only be searched roughly.
#[test]
fn a_video_whose_timestamps_start_late_is_shown_from_its_beginning() {
    let file = common::folder("late_start").join("counting.ts");
    let codec = [common::H264, &["-g", "45", "-output_ts_offset", "100"]].concat();
    common::video(&file, (320, 180), 60, &codec, |frame, _, _| {
        [grey_of_frame(frame); 3]
    });
    let mut editor = editor_with(&file);

    assert_eq!(editor.layout().length, Duration::from_secs(2));
    for frame in [0, 50, 20, 59] {
        let time = Duration::from_secs_f64(f64::from(frame) / 30.0);
        let picture = editor.picture_at(time, PREVIEW).unwrap();
        let found = common::colour_at(&picture, 320, 180)[0];
        assert!(
            found.abs_diff(grey_of_frame(frame)) <= 1,
            "at frame {frame} the grey is {found}, expected {}",
            grey_of_frame(frame)
        );
    }
}

/// Some cameras store narrow pixels and note that they are to be shown wider.
#[test]
fn a_video_with_non_square_pixels_is_shown_in_its_intended_shape() {
    let file = common::folder("wide_pixels").join("wide.mp4");
    // Stored 240 by 180, meant to be seen as 16:9.
    let codec = [common::H264, &["-aspect", "16:9"]].concat();
    common::video(&file, (240, 180), 10, &codec, common::quarters(240, 180));

    let picture = editor_with(&file)
        .picture_at(Duration::ZERO, PREVIEW)
        .unwrap();

    // No black bars: the picture reaches the left and right edge.
    assert_colour(&picture, 8, 90, RED);
    assert_colour(&picture, 632, 270, YELLOW);
}
