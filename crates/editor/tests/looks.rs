//! Picture effects and colour adjustments of a clip.

mod common;

use common::{RED, assert_matches_reference, colour_at};
use editor::{
    Adjustments, AspectRatio, Borders, ClipId, Edge, Edit, EditError, Editor, Effect, Item, Look,
    ShownPart, Size,
};
use std::path::Path;
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};

fn editor_with(file: &Path) -> (Editor, editor::ClipId) {
    let mut editor = Editor::new().unwrap();
    let added = editor.apply(Edit::AddMedia(file.to_owned())).unwrap();
    let Some(Item::Clip(clip)) = added else {
        panic!("no clip was added");
    };
    (editor, clip)
}

#[test]
fn an_effect_changes_the_picture_and_is_undone() {
    let file = common::folder("effect_undo").join("red.mp4");
    common::video(&file, (320, 180), 10, common::H264, |_, _, _| RED);
    let (mut editor, clip) = editor_with(&file);

    let effect = Some(Effect::BlackAndWhite);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();

    assert_eq!(editor.layout().clips[0].look.effect, effect);
    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    let [r, g, b] = colour_at(&picture, 320, 180);
    assert!(r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2, "{r} {g} {b}");

    assert!(editor.undo());
    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    common::assert_colour(&picture, 320, 180, RED);
}

/// A picture for the eye: colours, a ramp of greys, a dark corner and hard edges.
fn scene(_: u32, x: u32, y: u32) -> [u8; 3] {
    const BARS: [[u8; 3]; 8] = [
        [220, 30, 30],
        [230, 140, 40],
        [230, 220, 30],
        [30, 200, 30],
        [30, 190, 200],
        [30, 30, 220],
        [200, 60, 190],
        [200, 160, 130],
    ];
    match (y, x) {
        (0..72, _) => BARS[(x / 48) as usize],
        (72..144, _) => [(x * 255 / 383) as u8; 3],
        (_, 0..192) => [30, 26, 40],
        _ if (x / 12 + y / 12).is_multiple_of(2) => [235; 3],
        _ => [60; 3],
    }
}

/// Small, so that the references stay small, and such that no pixel lies on a boundary
/// between two grains.
const REFERENCE: Size = Size {
    width: 384,
    height: 216,
};

fn scene_film(test: &str) -> (Editor, editor::ClipId) {
    let file = common::folder(test).join("scene.mp4");
    common::video(&file, (384, 216), 10, common::H264, scene);
    editor_with(&file)
}

fn reference_picture(editor: &mut Editor) -> editor::Picture {
    editor.picture_at(Duration::ZERO, REFERENCE).unwrap()
}

/// How far two pictures of the same size are apart, on average and per channel.
fn difference(a: &editor::Picture, b: &editor::Picture) -> f64 {
    assert_eq!(a.size, b.size);
    let total: u64 = (a.bgra.iter().zip(&b.bgra))
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    total as f64 / a.bgra.len() as f64
}

#[test]
fn each_effect_has_its_own_picture() {
    let (mut editor, clip) = scene_film("effects");
    let mut seen = vec![reference_picture(&mut editor)];

    let names = [
        "black_and_white",
        "sepia",
        "warm",
        "cool",
        "vivid",
        "faded",
        "film_noir",
        "old_film",
        "soft",
        "dream",
    ];
    for (effect, name) in Effect::ALL.into_iter().zip(names) {
        let effect = Some(effect);
        editor.apply(Edit::SetEffect { clip, effect }).unwrap();

        let picture = reference_picture(&mut editor);

        assert_matches_reference(&picture, &format!("effect_{name}"));
        for (i, other) in seen.iter().enumerate() {
            assert!(difference(&picture, other) > 1.0, "{name} looks like {i}");
        }
        seen.push(picture);
    }
}

fn adjust(editor: &mut Editor, clip: editor::ClipId, adjustments: Adjustments) {
    editor
        .apply(Edit::SetAdjustments { clip, adjustments })
        .unwrap();
}

#[test]
fn each_adjustment_changes_the_picture_in_its_way() {
    let (mut editor, clip) = scene_film("adjustments");
    let plain = reference_picture(&mut editor);
    let none = Adjustments::default();
    let grey_ramp = |picture: &editor::Picture, x| i32::from(colour_at(picture, x, 108)[0]);
    let with = |editor: &mut Editor, name: &str, adjustments| {
        adjust(editor, clip, adjustments);
        let picture = reference_picture(editor);
        assert_matches_reference(&picture, name);
        picture
    };

    let brighter = Adjustments {
        brightness: 60,
        ..none
    };
    let brighter = with(&mut editor, "brighter", brighter);
    assert!(grey_ramp(&brighter, 96) > grey_ramp(&plain, 96) + 30);
    // The dark corner is lifted, white stays white.
    assert!(colour_at(&brighter, 40, 180)[0] > colour_at(&plain, 40, 180)[0] + 30);
    assert!(grey_ramp(&brighter, 383) >= 250);

    let more = Adjustments {
        contrast: 60,
        ..none
    };
    let more = with(&mut editor, "more_contrast", more);
    assert!(grey_ramp(&more, 96) < grey_ramp(&plain, 96) - 15);
    assert!(grey_ramp(&more, 288) > grey_ramp(&plain, 288) + 15);

    let grey = Adjustments {
        saturation: -100,
        ..none
    };
    let grey = with(&mut editor, "no_saturation", grey);
    let [r, g, b] = colour_at(&grey, 24, 36);
    assert!(r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2, "{r} {g} {b}");

    adjust(&mut editor, clip, none);
    assert!(difference(&reference_picture(&mut editor), &plain) < 0.1);
}

#[test]
fn adjustments_work_together_with_an_effect() {
    let (mut editor, clip) = scene_film("combined");
    let effect = Some(Effect::Sepia);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();
    let sepia = reference_picture(&mut editor);

    let adjustments = Adjustments {
        brightness: 40,
        contrast: 30,
        saturation: -50,
    };
    adjust(&mut editor, clip, adjustments);
    let picture = reference_picture(&mut editor);

    assert_eq!(editor.layout().clips[0].look.effect, effect);
    assert!(difference(&picture, &sepia) > 5.0);
    // Still sepia: warm from red to blue.
    let [r, g, b] = colour_at(&picture, 192, 108);
    assert!(r > g && g > b, "{r} {g} {b}");
    assert_matches_reference(&picture, "sepia_adjusted");
}

#[test]
fn values_beyond_the_limits_count_as_the_limit() {
    let (mut editor, clip) = scene_film("limits");
    let adjustments = Adjustments {
        brightness: 127,
        contrast: -128,
        saturation: 101,
    };

    adjust(&mut editor, clip, adjustments);

    let kept = editor.layout().clips[0].look.adjustments;
    assert_eq!(
        (kept.brightness, kept.contrast, kept.saturation),
        (100, -100, 100)
    );
}

#[test]
fn one_drag_of_a_slider_is_one_step_and_a_clip_that_is_gone_has_no_look() {
    let (mut editor, clip) = scene_film("drag_step");
    for brightness in [10, 30, 50] {
        editor.begin_step();
        let adjustments = Adjustments {
            brightness,
            ..Adjustments::default()
        };
        adjust(&mut editor, clip, adjustments);
    }
    editor.end_step();

    assert!(editor.undo());
    assert_eq!(editor.layout().clips[0].look.adjustments.brightness, 0);
    assert!(editor.redo());
    assert_eq!(editor.layout().clips[0].look.adjustments.brightness, 50);

    editor.apply(Edit::Delete(vec![Item::Clip(clip)])).unwrap();
    let effect = Some(Effect::Sepia);
    let result = editor.apply(Edit::SetEffect { clip, effect });
    assert_eq!(result, Err(EditError::Gone));
}

#[test]
fn the_look_is_saved_with_the_project() {
    let (mut editor, clip) = scene_film("saved_look");
    let effect = Some(Effect::Dream);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();
    let adjustments = Adjustments {
        brightness: -20,
        contrast: 15,
        saturation: 40,
    };
    adjust(&mut editor, clip, adjustments);
    let look = editor.layout().clips[0].look;
    let project = common::folder("saved_look_project").join("film.clint");

    editor.save_as(&project).unwrap();
    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(reopened.layout().clips[0].look, look);
}

/// The mean of a picture over blocks, which is what the eye sees from a distance.
fn blocks(picture: &editor::Picture) -> Vec<f64> {
    let (columns, rows) = (32, 18);
    let (w, h) = (picture.size.width / columns, picture.size.height / rows);
    let mut means = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let mut sum = [0u64; 3];
            for y in row * h..(row + 1) * h {
                for x in column * w..(column + 1) * w {
                    let colour = colour_at(picture, x, y);
                    for i in 0..3 {
                        sum[i] += u64::from(colour[i]);
                    }
                }
            }
            means.extend(sum.map(|sum| sum as f64 / f64::from(w * h)));
        }
    }
    means
}

/// The preview may be composed smaller than the export.
#[test]
fn effects_look_the_same_at_every_resolution() {
    let (mut editor, clip) = scene_film("resolutions");
    for effect in Effect::ALL {
        let effect = Some(effect);
        editor.apply(Edit::SetEffect { clip, effect }).unwrap();
        let mut at = |width, height| {
            let size = Size { width, height };
            blocks(&editor.picture_at(Duration::ZERO, size).unwrap())
        };
        let full = at(1920, 1080);

        for (width, height) in [(1280, 720), (640, 360)] {
            let smaller = at(width, height);

            let apart: f64 = (full.iter().zip(&smaller))
                .map(|(a, b)| (a - b).abs())
                .sum::<f64>()
                / full.len() as f64;
            assert!(apart < 2.0, "{effect:?} at {height}: {apart:.2}");
        }
    }
}

/// A blur measured in pixels would be twice as sharp in a picture twice as large.
#[test]
fn blur_is_as_wide_at_every_resolution() {
    let file = common::folder("blur_width").join("edge.mp4");
    common::video(&file, (640, 360), 5, common::H264, |_, x, _| {
        if x < 320 { [0; 3] } else { [240; 3] }
    });
    let (mut editor, clip) = editor_with(&file);
    for effect in [Effect::Soft, Effect::Dream] {
        let effect = Some(effect);
        editor.apply(Edit::SetEffect { clip, effect }).unwrap();
        // Just left of the edge, at the same place of the picture.
        let mut beside_edge = |height: u32| {
            let size = Size {
                width: height * 16 / 9,
                height,
            };
            let picture = editor.picture_at(Duration::ZERO, size).unwrap();
            let x = size.width / 2 - height / 180;
            i32::from(colour_at(&picture, x, height / 2)[0])
        };

        let small = beside_edge(360);
        let large = beside_edge(1080);

        assert!(small > 12, "{effect:?} does not blur: {small}");
        assert!(
            (small - large).abs() <= 8,
            "{effect:?}: {small} and {large}"
        );
    }
}

#[test]
fn a_thumbnail_can_show_a_look() {
    let file = common::folder("look_thumbnail").join("red.mp4");
    common::video(&file, (320, 180), 10, common::H264, |_, _, _| RED);
    let mut thumbnails = Editor::new().unwrap().thumbnails();
    let look = Look {
        effect: Some(Effect::BlackAndWhite),
        ..Look::default()
    };

    let picture = thumbnails
        .picture(&file, Duration::ZERO, 0, ShownPart::WHOLE, look, PREVIEW)
        .unwrap();

    let [r, g, b] = colour_at(&picture, 320, 180);
    assert!(r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2, "{r} {g} {b}");
}

/// A tall video in a wide film, which leaves room beside it.
fn tall_in_wide(name: &str, borders: Borders) -> (Editor, ClipId) {
    let file = common::folder(name).join("tall.mp4");
    common::video(&file, (180, 320), 5, common::H264, |_, _, _| RED);
    let (mut editor, clip) = editor_with(&file);
    let wide = Edit::SetAspectRatio(AspectRatio::Wide);
    editor.apply(wide).unwrap();
    editor.apply(Edit::SetBorders { clip, borders }).unwrap();
    (editor, clip)
}

/// Black bars beside a tall video are not part of the picture.
#[test]
fn a_look_leaves_the_black_bars_black() {
    let (mut editor, clip) = tall_in_wide("look_bars", Borders::Black);
    let effect = Some(Effect::Faded);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();

    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();

    common::assert_colour(&picture, 40, 180, [0; 3]);
}

/// The blurred borders are a copy of the picture, looks included.
#[test]
fn a_look_shows_in_the_blurred_borders_too() {
    let (mut editor, clip) = tall_in_wide("look_blur", Borders::Blur);
    let effect = Some(Effect::BlackAndWhite);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();

    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();

    let [r, g, b] = colour_at(&picture, 40, 180);
    assert!(r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2, "{r} {g} {b}");
    assert!(r > 10, "not black: {r}");
}

/// Vignette and grain belong to what is seen, not to what cropping cuts off.
#[test]
fn a_cropped_picture_has_the_look_of_one_that_fills_the_film() {
    let (mut editor, clip) = tall_in_wide("look_crop", Borders::Crop);
    let file = common::folder("look_full").join("wide.mp4");
    common::video(&file, (320, 180), 5, common::H264, |_, _, _| RED);
    let (mut full, full_clip) = editor_with(&file);
    let effect = Some(Effect::FilmNoir);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();
    let edit = Edit::SetEffect {
        clip: full_clip,
        effect,
    };
    full.apply(edit).unwrap();

    let cropped = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    let filling = full.picture_at(Duration::ZERO, PREVIEW).unwrap();

    let apart = difference(&cropped, &filling);
    assert!(apart < 1.0, "differs by {apart:.2} on average");
}

#[test]
fn both_parts_of_a_split_clip_and_a_trimmed_one_keep_the_look() {
    let file = common::folder("split_look").join("red.mp4");
    common::video(&file, (320, 180), 30, common::H264, |_, _, _| RED);
    let (mut editor, clip) = editor_with(&file);
    let effect = Some(Effect::Sepia);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();
    let adjustments = Adjustments {
        brightness: 25,
        ..Adjustments::default()
    };
    adjust(&mut editor, clip, adjustments);
    let look = editor.layout().clips[0].look;

    let at = editor.layout().length / 2;
    editor.apply(Edit::Split { at }).unwrap();
    let to = Duration::from_millis(20);
    let edge = Edge::Start;
    editor.apply(Edit::Trim { clip, edge, to }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.clips.len(), 2);
    assert!(layout.clips.iter().all(|clip| clip.look == look));
}

#[test]
fn a_photo_takes_effects_and_adjustments_like_a_video() {
    let file = common::folder("photo_look").join("scene.png");
    let photo = image::RgbImage::from_fn(384, 216, |x, y| image::Rgb(scene(0, x, y)));
    photo.save(&file).unwrap();
    let (mut editor, clip) = editor_with(&file);
    let plain = reference_picture(&mut editor);

    let effect = Some(Effect::BlackAndWhite);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();
    let grey = reference_picture(&mut editor);
    let adjustments = Adjustments {
        brightness: 60,
        ..Adjustments::default()
    };
    adjust(&mut editor, clip, adjustments);
    let brighter = reference_picture(&mut editor);

    let [r, g, b] = colour_at(&grey, 24, 36);
    assert!(r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2, "{r} {g} {b}");
    assert!(difference(&grey, &plain) > 5.0);
    assert!(colour_at(&brighter, 40, 180)[0] > colour_at(&grey, 40, 180)[0] + 20);

    // The previews to choose from show the photo too.
    let looks = [Look::default(), editor.layout().clips[0].look];
    let previews = editor
        .thumbnails()
        .pictures(
            &file,
            Duration::ZERO,
            0,
            ShownPart::WHOLE,
            &looks,
            REFERENCE,
        )
        .unwrap();
    assert!(difference(&previews[0], &plain) < 1.0);
    assert!(difference(&previews[1], &brighter) < 1.0);
}
