//! Photos that zoom and pan slowly while they are shown.

mod common;

use common::{
    BLUE, GREEN, RED, YELLOW, added, assert_colour, assert_matches_reference, colour_at, ms,
    quarters,
};
use editor::FrameRate;
use editor::{
    AspectRatio, Borders, ClipId, Edit, Editor, Item, Movement, Picture, Preset, ShownPart, Size,
    TransitionKind,
};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};

/// A film of one photo, shown for four seconds.
fn film_of(test: &str, name: &str, pixel: impl Fn(u32, u32) -> [u8; 3]) -> (Editor, ClipId) {
    let file = common::folder(test).join(name);
    common::photo(&file, (1920, 1080), pixel);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(file));
    (editor, clip)
}

/// Green with a red frame of a twentieth of each side.
fn framed(x: u32, y: u32) -> [u8; 3] {
    match (96..1824).contains(&x) && (54..1026).contains(&y) {
        true => GREEN,
        false => RED,
    }
}

/// Upright bands: red, then a wide green one, then blue; the outer two a sixth each.
fn banded(x: u32, _: u32) -> [u8; 3] {
    match x {
        ..320 => RED,
        320..1600 => GREEN,
        _ => BLUE,
    }
}

fn movement(editor: &mut Editor, clip: ClipId, movement: Option<Movement>) {
    editor.apply(Edit::SetMovement { clip, movement }).unwrap();
}

fn picture(editor: &mut Editor, at: Duration) -> Picture {
    editor.picture_at(at, PREVIEW).unwrap()
}

#[track_caller]
fn assert_edges(editor: &mut Editor, at: Duration, expected: [[u8; 3]; 2]) {
    let picture = picture(editor, at);
    assert_colour(&picture, 10, 180, expected[0]);
    assert_colour(&picture, 630, 180, expected[1]);
}

/// The last picture of the four seconds at 30.
const END: Duration = Duration::from_millis(3966);

#[test]
fn a_photo_stands_still_until_a_movement_is_chosen() {
    let (mut editor, _) = film_of("movement_none", "framed.png", framed);

    assert_eq!(editor.layout().clips[0].movement, None);
    assert_eq!(
        picture(&mut editor, ms(0)).bgra,
        picture(&mut editor, END).bgra
    );
}

#[test]
fn zooming_in_starts_at_the_whole_picture_and_zooming_out_ends_there() {
    let (mut editor, clip) = film_of("movement_zoom", "framed.png", framed);

    movement(&mut editor, clip, Some(Movement::ZoomIn));
    assert_edges(&mut editor, ms(0), [RED, RED]);
    assert_edges(&mut editor, END, [GREEN, GREEN]);

    movement(&mut editor, clip, Some(Movement::ZoomOut));
    assert_edges(&mut editor, ms(0), [GREEN, GREEN]);
    assert_edges(&mut editor, END, [RED, RED]);
}

#[test]
fn the_view_goes_to_the_left_or_to_the_right() {
    let (mut editor, clip) = film_of("movement_pan", "banded.png", banded);

    movement(&mut editor, clip, Some(Movement::Left));
    assert_edges(&mut editor, ms(0), [GREEN, BLUE]);
    assert_edges(&mut editor, END, [RED, GREEN]);

    movement(&mut editor, clip, Some(Movement::Right));
    assert_edges(&mut editor, ms(0), [RED, GREEN]);
    assert_edges(&mut editor, END, [GREEN, BLUE]);
}

#[test]
fn only_a_photo_moves() {
    let mut editor = Editor::new().unwrap();
    let card = added(
        &mut editor,
        Edit::InsertTitleCard {
            playhead: ms(0),
            card: Default::default(),
        },
    );
    let refused = editor.apply(Edit::SetMovement {
        clip: card,
        movement: Some(Movement::ZoomIn),
    });
    assert!(refused.is_err());
    assert_eq!(editor.layout().clips[0].movement, None);
}

/// The middle row of a picture, as brightness.
fn row(picture: &Picture) -> Vec<f64> {
    let y = picture.size.height / 2;
    (0..picture.size.width)
        .map(|x| f64::from(colour_at(picture, x, y)[1]))
        .collect()
}

/// Pictures of the middle row at every picture of a rate, over the whole of a clip.
fn rows(editor: &mut Editor, rate: u32) -> Vec<Vec<f64>> {
    let film = editor.film();
    let mut pictures = film.pictures(PREVIEW);
    (0..4 * rate)
        .map(|n| {
            let at = Duration::from_secs_f64(f64::from(n) / f64::from(rate));
            row(&pictures.at(at).unwrap())
        })
        .collect()
}

/// A wave of upright stripes, 64 pixels of the photo long.
const WAVE: f64 = 64.0;

fn wave(x: u32, _: u32) -> [u8; 3] {
    let phase = f64::from(x) / WAVE * std::f64::consts::TAU;
    [(128.0 + 100.0 * phase.sin()).round() as u8; 3]
}

/// A pan shows the stripes 1600 pixels of the photo wide in 640, and passes 320 of them.
/// Every step from one picture to the next is as far as every other, to a fraction of a
/// pixel of the film.
#[test]
fn a_pan_moves_a_fine_pattern_by_even_steps_at_30_and_60() {
    let (mut editor, clip) = film_of("movement_steps", "wave.png", wave);
    movement(&mut editor, clip, Some(Movement::Right));
    let length = WAVE * 640.0 / 1600.0;

    for rate in [30, 60] {
        // Where the wave stands, from its phase over ten of its lengths.
        let phases: Vec<f64> = rows(&mut editor, rate)
            .iter()
            .map(|row| {
                let (sine, cosine) = (0..256).fold((0.0, 0.0), |(s, c), x| {
                    let angle = x as f64 / length * std::f64::consts::TAU;
                    let value = row[x + 192];
                    (s + value * angle.sin(), c + value * angle.cos())
                });
                f64::atan2(-cosine, sine) / std::f64::consts::TAU * length
            })
            .collect();
        let expected = 320.0 * 0.4 / f64::from(4 * rate);
        let steps: Vec<f64> = phases
            .windows(2)
            .map(|pair| (pair[1] - pair[0] + length * 1.5) % length - length / 2.0)
            .collect();
        let (low, high) = steps
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &s| (l.min(s), h.max(s)));
        println!("pan at {rate}: steps from {low:.4} to {high:.4}, expected {expected:.4}");
        // The view goes right, so the stripes pass to the left.
        assert!((low + expected).abs() < 0.04 && (high + expected).abs() < 0.04);
    }
}

/// An edge in the left tenth of the photo moves outwards as the view comes closer, and
/// never stands or jumps.
#[test]
fn a_zoom_moves_an_edge_by_even_steps_at_30_and_60() {
    let (mut editor, clip) = film_of("movement_zoom_steps", "edge.png", |x, _| {
        // Soft over 16 pixels, so that its place is known to a fraction of a pixel.
        [((f64::from(x) - 184.0) / 16.0 * 255.0).clamp(0.0, 255.0) as u8; 3]
    });
    movement(&mut editor, clip, Some(Movement::ZoomIn));

    for rate in [30, 60] {
        // The place of the edge: how much of the row before it is dark.
        let places: Vec<f64> = rows(&mut editor, rate)
            .iter()
            .map(|row| row[..160].iter().map(|v| 1.0 - v / 255.0).sum())
            .collect();
        let steps: Vec<f64> = places.windows(2).map(|p| p[0] - p[1]).collect();
        // From 64 pixels off the left, and so 256 from the middle, outwards by a factor
        // of 1.2 in all, and so by the same factor from picture to picture.
        let mean = 256.0 * 0.2 / f64::from(4 * rate);
        let (low, high) = steps
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &s| (l.min(s), h.max(s)));
        println!("zoom at {rate}: steps from {low:.4} to {high:.4}, mean about {mean:.4}");
        assert!(low > mean * 0.75 && high < mean * 1.3);
    }
}

/// Stripes far finer than the film's pixels stay near grey while they move: a pixel that
/// covers three of them is a third or two thirds white. Taken at single places they would
/// flicker between black and white.
#[test]
fn detail_finer_than_the_film_s_pixels_does_not_flicker_while_it_moves() {
    let (mut editor, clip) = film_of("movement_flicker", "fine.png", |x, _| {
        [(x % 2 * 255) as u8; 3]
    });

    for way in [Movement::Left, Movement::ZoomIn] {
        movement(&mut editor, clip, Some(way));
        let far = rows(&mut editor, 30)
            .iter()
            .flat_map(|row| row[8..632].iter().map(|v| (v - 127.5).abs()))
            .fold(0.0, f64::max);
        println!("{way:?}: at most {far} from grey");
        assert!(far < 48.0, "{way:?}: {far}");
    }
}

#[test]
fn another_length_changes_the_pace_and_not_the_path() {
    let (mut editor, clip) = film_of("movement_length", "banded.png", banded);
    movement(&mut editor, clip, Some(Movement::Left));
    let after_a_quarter = picture(&mut editor, ms(1000)).bgra;
    assert_ne!(picture(&mut editor, ms(0)).bgra, after_a_quarter);

    let length = Duration::from_secs(8);
    editor.apply(Edit::SetLength { clip, length }).unwrap();

    assert_eq!(picture(&mut editor, ms(2000)).bgra, after_a_quarter);
}

#[test]
fn both_photos_keep_moving_through_a_transition() {
    let (mut editor, first) = film_of("movement_transition", "banded.png", banded);
    let file = common::folder("movement_transition_second").join("banded.png");
    common::photo(&file, (1920, 1080), banded);
    let second = added(&mut editor, Edit::AddMedia(file));
    movement(&mut editor, first, Some(Movement::Left));
    movement(&mut editor, second, Some(Movement::Left));
    editor
        .apply(Edit::SetTransitionKind {
            clip: first,
            kind: TransitionKind::Wipe,
        })
        .unwrap();
    let layout = editor.layout();
    let from = layout.clips[1].start;
    let length = layout.clips[0].end() - from;

    // A wipe shows the new clip on the left and the old one on the right. Half way through
    // one second of transition, the old one is seven eighths through its movement and the
    // new one an eighth: red has all but left the new one, and blue has not yet come into
    // sight on the right of the old one. Still photos would show red and blue there.
    assert_eq!(length, Duration::from_secs(1));
    let picture = picture(&mut editor, from + length / 2);
    assert_colour(&picture, 60, 180, GREEN);
    assert_colour(&picture, 600, 180, GREEN);
}

/// Left and right are as the viewer sees them, also when the clip is turned.
#[test]
fn a_turned_photo_moves_as_it_is_seen() {
    // Bands from top to bottom, which a quarter turn clockwise makes upright: the bottom
    // of the photo comes to the left.
    let (mut editor, clip) = film_of("movement_turned", "rows.png", |_, y| match y {
        ..180 => BLUE,
        180..900 => GREEN,
        _ => RED,
    });
    editor.apply(Edit::Rotate { clip }).unwrap();
    let borders = Borders::Crop;
    editor.apply(Edit::SetBorders { clip, borders }).unwrap();

    movement(&mut editor, clip, Some(Movement::Left));

    assert_edges(&mut editor, ms(0), [GREEN, BLUE]);
    assert_edges(&mut editor, END, [RED, GREEN]);
}

/// The movement stays within the part that was chosen.
#[test]
fn a_part_of_a_photo_moves_within_itself() {
    let (mut editor, clip) = film_of("movement_part", "quarters.png", |x, y| {
        quarters(1920, 1080)(0, x, y)
    });
    let part = ShownPart::new([0.5, 0.0, 0.5, 0.5]);
    editor.apply(Edit::SetShownPart { clip, part }).unwrap();

    for way in Movement::ALL {
        movement(&mut editor, clip, Some(way));
        for at in [ms(0), ms(2000), END] {
            let picture = picture(&mut editor, at);
            for (x, y) in [(3, 3), (636, 3), (3, 356), (636, 356)] {
                assert_colour(&picture, x, y, GREEN);
            }
        }
    }
}

#[test]
fn while_the_part_is_chosen_the_photo_stands_still() {
    let (mut editor, clip) = film_of("movement_choosing", "framed.png", framed);
    movement(&mut editor, clip, Some(Movement::ZoomIn));

    let mut choosing = editor.film().choosing_part(clip).pictures(PREVIEW);

    let end = choosing.at(END).unwrap();
    assert_eq!(choosing.at(ms(0)).unwrap().bgra, end.bgra);
    assert_colour(&end, 10, 180, RED);
}

fn movements(editor: &Editor) -> Vec<Option<Movement>> {
    (editor.layout().clips.iter())
        .map(|clip| clip.movement)
        .collect()
}

#[test]
fn a_movement_is_undone_saved_and_goes_with_copies() {
    let (mut editor, clip) = film_of("movement_kept", "framed.png", framed);
    let left = Some(Movement::Left);
    movement(&mut editor, clip, left);
    assert!(editor.undo());
    assert_eq!(movements(&editor), [None]);
    assert!(editor.redo());
    assert_eq!(movements(&editor), [left]);

    editor.apply(Edit::Split { at: ms(2000) }).unwrap();
    editor.apply(Edit::Duplicate { clips: vec![clip] }).unwrap();
    assert!(editor.copy(&[Item::Clip(clip)]));
    editor.apply(Edit::Paste { at: ms(0) }).unwrap();
    assert_eq!(movements(&editor), [left; 4]);

    let project = common::folder("movement_saved").join("film.clint");
    editor.save_as(&project).unwrap();
    drop(editor);
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert_eq!(movements(&editor), [left; 4]);

    // Nothing of it is written for a photo that stands still, as in older projects.
    for clip in editor
        .layout()
        .clips
        .iter()
        .map(|c| c.id)
        .collect::<Vec<_>>()
    {
        movement(&mut editor, clip, None);
    }
    editor.save_as(&project).unwrap();
    assert_eq!(movements(&editor), [None; 4]);
    assert!(
        !std::fs::read_to_string(&project)
            .unwrap()
            .contains("movement\"")
    );
}

#[test]
fn the_picture_at_several_times_also_vertically() {
    let (mut editor, clip) = film_of("movement_reference", "quarters.png", |x, y| {
        match framed(x, y) {
            RED => YELLOW,
            _ => quarters(1920, 1080)(0, x, y),
        }
    });
    movement(&mut editor, clip, Some(Movement::ZoomOut));
    for (at, name) in [
        (0, "movement_zoom_out_start"),
        (2000, "movement_zoom_out_half"),
    ] {
        assert_matches_reference(&picture(&mut editor, ms(at)), name);
    }

    movement(&mut editor, clip, Some(Movement::Right));
    let borders = Borders::Crop;
    editor.apply(Edit::SetBorders { clip, borders }).unwrap();
    let tall = AspectRatio::Tall.size(360);
    for (at, name) in [(0, "movement_tall_start"), (3000, "movement_tall_later")] {
        let picture = editor.picture_at(ms(at), tall).unwrap();
        assert_matches_reference(&picture, name);
    }
}

/// The exported file shows at each time what the preview shows there.
#[test]
fn the_export_moves_as_the_preview_does_at_30_and_60() {
    let (mut editor, clip) = film_of("movement_export", "banded.png", banded);
    movement(&mut editor, clip, Some(Movement::Left));
    let dir = common::folder("movement_exported");
    let program = Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));

    for rate in [FrameRate::Thirty, FrameRate::Sixty] {
        let file = dir.join("film.mp4");
        editor
            .export(&file)
            .with_ffmpeg(&program)
            .with_preset(Preset::Small)
            .with_frame_rate(rate)
            .run(&AtomicBool::new(false), |_| {})
            .unwrap();
        let output = common::tool("ffmpeg")
            .arg("-i")
            .arg(&file)
            .args([
                "-vf",
                "scale=640:360:in_color_matrix=bt709:in_range=tv,crop=640:1:0:180",
            ])
            .args([
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-",
            ])
            .output()
            .unwrap();
        let rows: Vec<&[u8]> = output.stdout.chunks(640 * 3).collect();
        assert_eq!(rows.len() as u64, 4 * u64::from(rate.per_second()));
        let mut ends = Vec::new();
        for n in [0, rows.len() / 3, rows.len() * 3 / 4] {
            let at = rate.frame_time(n as u64);
            let shown = picture(&mut editor, at);
            // Where the green band ends, in each.
            let blue = |x: &usize| rows[n][x * 3 + 2] > 128;
            let exported = (0..640).find(blue).unwrap_or(640);
            let seen = (0..640)
                .find(|&x| colour_at(&shown, x, 180)[2] > 128)
                .unwrap_or(640);
            ends.push(seen);
            assert!(
                exported.abs_diff(seen as usize) <= 1,
                "picture {n}: {exported} and {seen}"
            );
        }
        // The view goes left, so the end of the band moves right.
        assert!(ends.is_sorted_by(|a, b| a < b), "{ends:?}");
    }
}

#[test]
fn splitting_a_moving_photo_does_not_change_the_film() {
    for (i, which) in Movement::ALL.into_iter().enumerate() {
        let (mut editor, clip) = film_of(&format!("movement_split_{i}"), "framed.png", framed);
        movement(&mut editor, clip, Some(which));
        let times = [0, 700, 1300, 1966, 2000, 2600, 3000, 3500, 3966].map(ms);
        let shown = |editor: &mut Editor| times.map(|time| picture(editor, time).bgra);
        let whole = shown(&mut editor);

        editor.apply(Edit::Split { at: ms(2000) }).unwrap();
        editor.apply(Edit::Split { at: ms(3000) }).unwrap();

        assert!(shown(&mut editor) == whole, "{which:?}");

        let project = common::folder("movement_split_saved").join("film.clint");
        editor.save_as(&project).unwrap();
        let mut opened = Editor::new().unwrap();
        opened.open(&project).unwrap();
        assert!(shown(&mut opened) == whole, "{which:?} opened again");

        // A copy of a half moves as that half does.
        let half = opened.layout().clips[1].id;
        assert!(opened.copy(&[Item::Clip(half)]));
        opened.apply(Edit::Paste { at: ms(4000) }).unwrap();
        opened.apply(Edit::Duplicate { clips: vec![half] }).unwrap();
        let of_half = picture(&mut opened, ms(2600)).bgra;
        for (index, start) in [(2, 3000), (4, 5000)] {
            assert_eq!(opened.layout().clips[index].start, ms(start));
            let copy = picture(&mut opened, ms(start + 600)).bgra;
            assert!(copy == of_half, "{which:?} copy at {start}");
        }

        // Choosing a movement again starts it anew.
        movement(&mut opened, half, Some(which));
        let again = picture(&mut opened, ms(2000)).bgra;
        assert!(again == whole[0], "{which:?} chosen again");
    }
}
