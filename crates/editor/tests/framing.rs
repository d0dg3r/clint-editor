//! The film's aspect ratio, how a clip is placed in the picture, and rotation.

mod common;

use common::{BLUE, GREEN, RED, YELLOW, assert_colour, assert_matches_reference, colour_at};
use editor::{
    AspectRatio, Borders, ClipId, Edit, EditError, Editor, Item, Picture, Size, TextStyle,
    TitleCard,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};
const BLACK: [u8; 3] = [0, 0, 0];
/// The blurred copy behind a picture is darkened, so that the picture stands out.
const DIMMED_RED: [u8; 3] = [143, 20, 20];
const DIMMED_YELLOW: [u8; 3] = [150, 143, 20];

/// A photo of one colour.
fn photo(dir: &Path, width: u32, height: u32) -> PathBuf {
    let file = dir.join(format!("{width}x{height}.png"));
    common::photo(&file, (width, height), |_, _| RED);
    file
}

fn added(editor: &mut Editor, path: &Path) -> ClipId {
    let Ok(Some(Item::Clip(id))) = editor.apply(Edit::AddMedia(path.to_owned())) else {
        panic!("{path:?} was not added");
    };
    id
}

fn ratio(editor: &Editor) -> AspectRatio {
    editor.layout().aspect_ratio
}

#[test]
fn the_first_clip_selects_the_nearest_aspect_ratio() {
    let dir = common::folder("nearest_ratio");
    use AspectRatio::{Square, Standard, Tall, Wide};
    for ((width, height), expected) in [
        ((320, 180), Wide),
        ((640, 272), Wide),
        ((320, 240), Standard),
        // Cameras' 3:2 lies between, nearer to 4:3.
        ((300, 200), Standard),
        ((200, 200), Square),
        ((220, 200), Square),
        ((180, 320), Tall),
        // An upright 3:4 photo is nearer to the square than to 9:16.
        ((240, 320), Square),
        ((200, 320), Tall),
    ] {
        let mut editor = Editor::new().unwrap();
        assert_eq!(ratio(&editor), Wide);

        added(&mut editor, &photo(&dir, width, height));

        assert_eq!(ratio(&editor), expected, "{width}x{height}");
    }
}

/// Phones store the picture as the sensor sees it and note how to turn it.
#[test]
fn a_recording_made_upright_selects_the_tall_ratio() {
    let dir = common::folder("upright_ratio");
    let stored = dir.join("stored.mp4");
    common::video(&stored, (320, 180), 10, common::H264, |_, _, _| RED);
    let turned = dir.join("turned.mp4");
    let status = common::tool("ffmpeg")
        .args(["-display_rotation", "90", "-i"])
        .arg(&stored)
        .args(["-c", "copy", "-y"])
        .arg(&turned)
        .status()
        .unwrap();
    assert!(status.success());
    // A JPEG held on its side.
    let held = dir.join("held.jpg");
    common::photo(&held, (320, 180), |_, _| RED);
    common::hold_camera(&held, 6);
    // Narrow pixels, meant to be seen as 16:9.
    let wide_pixels = dir.join("wide_pixels.mp4");
    let codec = [common::H264, &["-aspect", "16:9"]].concat();
    common::video(&wide_pixels, (240, 180), 10, &codec, |_, _, _| RED);

    for (file, expected) in [
        (turned, AspectRatio::Tall),
        (held, AspectRatio::Tall),
        (wide_pixels, AspectRatio::Wide),
    ] {
        let mut editor = Editor::new().unwrap();
        added(&mut editor, &file);
        assert_eq!(ratio(&editor), expected, "{}", file.display());
    }
}

#[test]
fn the_aspect_ratio_stays_with_later_clips_and_can_be_changed_at_any_time() {
    let dir = common::folder("change_ratio");
    let (wide, tall) = (photo(&dir, 320, 180), photo(&dir, 180, 320));
    let mut editor = Editor::new().unwrap();
    let first = added(&mut editor, &wide);

    added(&mut editor, &tall);
    assert_eq!(ratio(&editor), AspectRatio::Wide);

    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Square))
        .unwrap();
    assert_eq!(ratio(&editor), AspectRatio::Square);
    assert!(editor.undo());
    assert_eq!(ratio(&editor), AspectRatio::Wide);
    assert!(editor.redo());

    // What was chosen stays, also when a new film is made of the emptied project.
    let second = editor.layout().clips[1].id;
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
    editor
        .apply(Edit::Delete(vec![Item::Clip(second)]))
        .unwrap();
    added(&mut editor, &tall);
    assert_eq!(ratio(&editor), AspectRatio::Square);
}

#[test]
fn without_a_choice_the_first_clip_of_an_emptied_film_selects_anew() {
    let dir = common::folder("ratio_anew");
    let mut editor = Editor::new().unwrap();
    let first = added(&mut editor, &photo(&dir, 320, 180));
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();

    added(&mut editor, &photo(&dir, 180, 320));

    assert_eq!(ratio(&editor), AspectRatio::Tall);
    assert!(editor.undo());
    assert!(editor.undo());
    assert_eq!(ratio(&editor), AspectRatio::Wide);
}

#[test]
fn a_ratio_chosen_before_the_first_clip_is_kept() {
    let dir = common::folder("ratio_first");
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Wide))
        .unwrap();

    added(&mut editor, &photo(&dir, 180, 320));

    assert_eq!(ratio(&editor), AspectRatio::Wide);
}

#[test]
fn choosing_the_ratio_the_film_has_is_no_step() {
    let dir = common::folder("same_ratio");
    let mut editor = Editor::new().unwrap();
    added(&mut editor, &photo(&dir, 320, 180));

    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Wide))
        .unwrap();

    assert!(editor.undo());
    assert!(editor.layout().clips.is_empty());
}

#[test]
fn the_aspect_ratio_is_saved_with_the_project() {
    let dir = common::folder("saved_ratio");
    let mut editor = Editor::new().unwrap();
    added(&mut editor, &photo(&dir, 180, 320));
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(ratio(&reopened), AspectRatio::Tall);
}

/// The short side is what a resolution such as 1080p names.
#[test]
fn an_aspect_ratio_has_a_size_for_every_resolution() {
    let sizes = AspectRatio::ALL.map(|ratio| {
        let size = ratio.size(1080);
        (size.width, size.height)
    });

    assert_eq!(
        sizes,
        [(1920, 1080), (1440, 1080), (1080, 1080), (1080, 1920)]
    );
    // Encoders take even numbers of pixels only.
    assert_eq!(AspectRatio::Wide.size(480).width, 854);
}

/// A film in 16:9 with one upright recording of four coloured quarters.
fn upright_in_a_wide_film(test: &str) -> (Editor, ClipId) {
    let file = common::folder(test).join("tall.mp4");
    common::video(
        &file,
        (180, 320),
        10,
        common::H264,
        common::quarters(180, 320),
    );
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Wide))
        .unwrap();
    let clip = added(&mut editor, &file);
    (editor, clip)
}

fn first_picture(editor: &mut Editor) -> Picture {
    editor.picture_at(Duration::ZERO, PREVIEW).unwrap()
}

fn set_borders(editor: &mut Editor, clip: ClipId, borders: Borders) {
    editor.apply(Edit::SetBorders { clip, borders }).unwrap();
}

/// The picture itself, upright in the middle: it reaches from 218.75 to 421.25.
#[track_caller]
fn assert_upright_in_the_middle(picture: &Picture) {
    assert_colour(picture, 240, 90, RED);
    assert_colour(picture, 400, 90, GREEN);
    assert_colour(picture, 240, 270, BLUE);
    assert_colour(picture, 400, 270, YELLOW);
}

#[test]
fn empty_borders_show_a_blurred_copy_of_the_picture() {
    let (mut editor, _) = upright_in_a_wide_film("blurred_borders");
    assert_eq!(editor.layout().clips[0].borders, Borders::Blur);

    let picture = first_picture(&mut editor);

    assert_upright_in_the_middle(&picture);
    // The copy fills the whole film, so its quarters meet in the middle of it.
    assert_colour(&picture, 40, 40, DIMMED_RED);
    assert_colour(&picture, 600, 320, DIMMED_YELLOW);
    // Where red and green meet in the copy, they run into each other.
    let [r, g, _] = colour_at(&picture, 320 - 110, 20);
    assert!(r > 40 && r < 143, "{r} {g}");
    assert_matches_reference(&picture, "borders_blur");
}

#[test]
fn borders_can_be_black() {
    let (mut editor, clip) = upright_in_a_wide_film("black_borders");

    set_borders(&mut editor, clip, Borders::Black);
    let picture = first_picture(&mut editor);

    assert_upright_in_the_middle(&picture);
    assert_colour(&picture, 214, 90, BLACK);
    assert_colour(&picture, 426, 270, BLACK);
    assert_matches_reference(&picture, "borders_black");
}

#[test]
fn a_clip_can_be_cropped_to_fill_the_film() {
    let (mut editor, clip) = upright_in_a_wide_film("cropped");

    set_borders(&mut editor, clip, Borders::Crop);
    let picture = first_picture(&mut editor);

    assert_colour(&picture, 8, 8, RED);
    assert_colour(&picture, 632, 8, GREEN);
    assert_colour(&picture, 8, 352, BLUE);
    assert_colour(&picture, 632, 352, YELLOW);
    assert_matches_reference(&picture, "borders_crop");
}

#[test]
fn borders_are_set_per_clip_and_are_kept() {
    let (mut editor, clip) = upright_in_a_wide_film("per_clip");
    let source = editor.layout().clips[0].source().unwrap().to_owned();
    added(&mut editor, &source);
    let borders = |editor: &Editor| {
        let clips = editor.layout().clips;
        clips.iter().map(|clip| clip.borders).collect::<Vec<_>>()
    };

    set_borders(&mut editor, clip, Borders::Crop);

    assert_eq!(borders(&editor), [Borders::Crop, Borders::Blur]);
    assert!(editor.undo());
    assert_eq!(borders(&editor), [Borders::Blur, Borders::Blur]);
    assert!(editor.redo());
    let project = common::folder("per_clip_project").join("film.clint");
    editor.save_as(&project).unwrap();
    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();
    assert_eq!(borders(&reopened), [Borders::Crop, Borders::Blur]);

    editor.apply(Edit::Delete(vec![Item::Clip(clip)])).unwrap();
    let result = editor.apply(Edit::SetBorders {
        clip,
        borders: Borders::Black,
    });
    assert_eq!(result, Err(EditError::Gone));
}

#[test]
fn borders_are_there_only_for_clips_that_do_not_fill_the_picture() {
    let dir = common::folder("which_clips");
    let mut editor = Editor::new().unwrap();
    let wide = added(&mut editor, &photo(&dir, 320, 180));
    // Less than one percent off counts as filling.
    let nearly = added(&mut editor, &photo(&dir, 322, 180));
    let tall = added(&mut editor, &photo(&dir, 180, 320));
    let has_borders =
        |editor: &Editor| [wide, nearly, tall].map(|clip| editor.layout().has_borders(clip));

    assert_eq!(has_borders(&editor), [false, false, true]);

    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Tall))
        .unwrap();
    assert_eq!(has_borders(&editor), [true, true, false]);

    // A clip that counts as filling reaches into the corners, without a line of black.
    set_borders(&mut editor, nearly, Borders::Black);
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Wide))
        .unwrap();
    let picture = editor.picture_at(Duration::from_secs(5), PREVIEW).unwrap();
    assert_colour(&picture, 0, 0, RED);
    assert_colour(&picture, 639, 359, RED);
}

/// The preview may be composed smaller than the export.
#[test]
fn the_blurred_copy_looks_the_same_at_every_resolution() {
    let (mut editor, _) = upright_in_a_wide_film("blur_resolutions");
    let mut beside_the_middle = |height: u32| {
        let size = Size {
            width: height * 16 / 9,
            height,
        };
        let picture = editor.picture_at(Duration::ZERO, size).unwrap();
        // The same places of the picture, near where red turns into blue in the copy.
        [3, 5, 7].map(|tenth| {
            i32::from(colour_at(&picture, size.width / 10, size.height * tenth / 10)[0])
        })
    };

    let small = beside_the_middle(360);
    let large = beside_the_middle(1080);

    for (small, large) in small.into_iter().zip(large) {
        assert!((small - large).abs() <= 8, "{small} and {large}");
    }
}

/// Four quarters in a 16:9 film: where they are after so many quarter turns clockwise,
/// top left, top right, bottom left, bottom right.
const TURNED: [[[u8; 3]; 4]; 4] = [
    [RED, GREEN, BLUE, YELLOW],
    [BLUE, RED, YELLOW, GREEN],
    [YELLOW, BLUE, GREEN, RED],
    [GREEN, YELLOW, RED, BLUE],
];

fn rotate(editor: &mut Editor, clip: ClipId) {
    editor.apply(Edit::Rotate { clip }).unwrap();
}

#[test]
fn a_video_is_rotated_in_quarter_turns() {
    let file = common::folder("rotate_video").join("quarters.mp4");
    common::video(
        &file,
        (320, 180),
        10,
        common::H264,
        common::quarters(320, 180),
    );
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, &file);

    for turns in [1, 2, 3, 0] {
        rotate(&mut editor, clip);

        assert_eq!(editor.layout().clips[0].rotation, turns);
        let picture = first_picture(&mut editor);
        let [top_left, top_right, bottom_left, bottom_right] = TURNED[usize::from(turns)];
        assert_colour(&picture, 280, 90, top_left);
        assert_colour(&picture, 360, 90, top_right);
        assert_colour(&picture, 280, 270, bottom_left);
        assert_colour(&picture, 360, 270, bottom_right);
        // On its side it no longer fills the film.
        assert_eq!(editor.layout().has_borders(clip), turns % 2 == 1);
        assert_matches_reference(&picture, &format!("rotated_{}", u32::from(turns) * 90));
    }
    assert!(editor.undo());
    assert_eq!(editor.layout().clips[0].rotation, 3);
}

/// The quarter turns of the user come on top of how the camera was held.
#[test]
fn a_photo_is_rotated_from_how_it_is_shown() {
    let dir = common::folder("rotate_photo");
    let file = dir.join("held.jpg");
    common::photo(&file, (320, 180), move |x, y| {
        common::quarters(320, 180)(0, x, y)
    });
    // Held so that it is shown turned by a quarter clockwise already.
    common::hold_camera(&file, 6);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, &file);
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Square))
        .unwrap();
    set_borders(&mut editor, clip, Borders::Crop);
    let square = Size {
        width: 360,
        height: 360,
    };

    rotate(&mut editor, clip);

    let picture = editor.picture_at(Duration::ZERO, square).unwrap();
    let [top_left, top_right, bottom_left, bottom_right] = TURNED[2];
    assert_colour(&picture, 90, 90, top_left);
    assert_colour(&picture, 270, 90, top_right);
    assert_colour(&picture, 90, 270, bottom_left);
    assert_colour(&picture, 270, 270, bottom_right);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();
    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();
    assert_eq!(reopened.layout().clips[0].rotation, 1);
}

#[test]
fn a_replacement_for_a_missing_file_brings_its_own_shape() {
    let dir = common::folder("relocated_shape");
    let (wide, tall) = (photo(&dir, 320, 180), photo(&dir, 180, 320));
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, &wide);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();
    std::fs::rename(&wide, dir.join("gone.png")).unwrap();
    editor.open(&project).unwrap();

    editor
        .apply(Edit::Relocate {
            from: wide,
            to: tall,
        })
        .unwrap();

    assert!(editor.layout().has_borders(clip));
    // The film keeps its ratio.
    assert_eq!(ratio(&editor), AspectRatio::Wide);
}

/// A title card has no shape of its own: it fills whatever the film is.
#[test]
fn a_title_card_selects_no_ratio_and_has_neither_borders_nor_rotation() {
    let dir = common::folder("card_first");
    let mut editor = Editor::new().unwrap();
    let edit = Edit::InsertTitleCard {
        playhead: Duration::ZERO,
        card: TitleCard {
            font: Default::default(),
            text: "Summer".into(),
            style: TextStyle::Plain,
            background: BLUE,
            colours: Default::default(),
            animation: Default::default(),
        },
    };
    let Ok(Some(Item::Clip(card))) = editor.apply(edit) else {
        panic!("no card was added");
    };
    assert_eq!(ratio(&editor), AspectRatio::Wide);

    added(&mut editor, &photo(&dir, 180, 320));

    assert_eq!(ratio(&editor), AspectRatio::Tall);
    assert!(!editor.layout().has_borders(card));
    let upright = Size {
        width: 360,
        height: 640,
    };
    let picture = editor.picture_at(Duration::ZERO, upright).unwrap();
    assert_colour(&picture, 8, 8, BLUE);
    assert_colour(&picture, 352, 632, BLUE);
    let result = editor.apply(Edit::Rotate { clip: card });
    assert_eq!(result, Err(EditError::Gone));
}

#[test]
fn a_clip_that_fills_the_film_still_has_borders_in_a_vertical_export() {
    let dir = common::folder("vertical_borders");
    let file = dir.join("wide.mp4");
    common::video(&file, (320, 180), 5, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(file)).unwrap();

    let layout = editor.layout();
    let id = layout.clips[0].id;

    assert!(!layout.has_borders(id));
    assert!(layout.has_borders_in(id, AspectRatio::Tall));
}
