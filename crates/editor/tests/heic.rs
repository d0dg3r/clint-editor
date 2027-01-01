//! HEIC and AVIF photos, as phones save them: stored in tiles.

mod common;

use common::{BLUE, GREEN, RED, YELLOW, assert_colour};
use editor::{
    AspectRatio, Borders, ClipKind, Edit, EditError, Editor, Film, OpenError, Picture, Size,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};

fn test_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/media")
        .join(name)
}

fn shown(file: &Path) -> Picture {
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(file.to_owned())).unwrap();
    let kind = editor.layout().clips[0].kind.clone();
    assert!(matches!(kind, ClipKind::Photo { .. }), "{kind:?}");
    in_wide_with_bars(&mut editor);
    editor.picture_at(Duration::ZERO, PREVIEW).unwrap()
}

/// The film takes the first clip's shape; these tests look at the whole photo, in 16:9.
fn in_wide_with_bars(editor: &mut Editor) {
    let wide = Edit::SetAspectRatio(AspectRatio::Wide);
    editor.apply(wide).unwrap();
    let clips: Vec<_> = editor.layout().clips.iter().map(|clip| clip.id).collect();
    for clip in clips {
        let borders = Borders::Black;
        editor.apply(Edit::SetBorders { clip, borders }).unwrap();
    }
}

/// The test photos are 600 by 400: in the preview 540 by 360, with black bars of 50.
/// `corners`: top left, top right, bottom left, bottom right.
#[track_caller]
fn assert_upright_quarters(picture: &Picture, corners: [[u8; 3]; 4]) {
    // Points in all six tiles and next to every edge: nothing is missing or left over.
    let places = [
        ([60, 200, 310], [10, 170]),
        ([330, 500, 580], [10, 170]),
        ([60, 200, 310], [190, 350]),
        ([330, 500, 580], [190, 350]),
    ];
    for ((xs, ys), colour) in places.into_iter().zip(corners) {
        for x in xs {
            for y in ys {
                assert_colour(picture, x, y, colour);
            }
        }
    }
    assert_colour(picture, 40, 180, [0, 0, 0]);
    assert_colour(picture, 600, 180, [0, 0, 0]);
}

#[test]
fn a_tiled_heic_photo_appears_whole() {
    let picture = shown(&test_file("tiled.heic"));
    assert_upright_quarters(&picture, [RED, GREEN, BLUE, YELLOW]);
}

#[test]
fn a_tiled_avif_photo_appears_whole() {
    let picture = shown(&test_file("tiled.avif"));
    assert_upright_quarters(&picture, [RED, GREEN, BLUE, YELLOW]);
}

/// The shape is that of the whole photo as it was held, not of one of its square tiles.
#[test]
fn a_tiled_photo_selects_the_ratio_of_the_whole_photo() {
    for (name, ratio) in [
        ("tiled.heic", AspectRatio::Standard),
        ("tiled.avif", AspectRatio::Standard),
        ("rotated.heic", AspectRatio::Tall),
    ] {
        let mut editor = Editor::new().unwrap();
        editor.apply(Edit::AddMedia(test_file(name))).unwrap();

        assert_eq!(editor.layout().aspect_ratio, ratio, "{name}");
    }
}

/// Turned by a quarter, the photo is 240 by 360 in the preview, in the middle.
#[test]
fn a_heic_photo_is_turned_as_the_camera_was_held() {
    let picture = shown(&test_file("rotated.heic"));

    let places = [(210, 20), (430, 20), (210, 340), (430, 340)];
    for ((x, y), colour) in places.into_iter().zip([BLUE, RED, YELLOW, GREEN]) {
        assert_colour(&picture, x, y, colour);
    }
    assert_colour(&picture, 180, 180, [0, 0, 0]);
    assert_colour(&picture, 460, 180, [0, 0, 0]);
}

#[test]
fn a_mirrored_heic_photo_is_mirrored_back() {
    let picture = shown(&test_file("mirrored.heic"));
    assert_upright_quarters(&picture, [GREEN, RED, YELLOW, BLUE]);
}

/// iPhones record colours in Display P3, which the file says in a colour profile.
#[test]
fn a_heic_photo_in_display_p3_has_its_true_colours() {
    let picture = shown(&test_file("p3.heic"));

    // The stored numbers are (200, 80, 60) and (80, 180, 90); shown as they are, the
    // colours would be dull.
    assert_colour(&picture, 200, 180, [216, 69, 50]);
    assert_colour(&picture, 440, 180, [0, 182, 77]);
}

/// Android phones may say it with a number in the file instead of a profile.
#[test]
fn a_photo_tagged_as_display_p3_has_its_true_colours() {
    let file = common::folder("avif_p3").join("photo.avif");
    let status = common::tool("ffmpeg")
        .args([
            "-f",
            "lavfi",
            "-i",
            "color=0xC8503C:size=64x64:duration=0.04",
        ])
        .args([
            "-vf",
            "format=rgb24,scale=out_color_matrix=bt601:out_range=pc,format=yuv420p,\
             setparams=color_primaries=smpte432",
        ])
        .args(["-colorspace", "smpte170m", "-color_range", "pc"])
        .args(["-frames:v", "1", "-c:v", "libsvtav1", "-crf", "10", "-y"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(status.success());

    assert_colour(&shown(&file), 320, 180, [216, 69, 50]);
}

/// Small AVIF photos are not tiled.
#[test]
fn an_avif_photo_in_one_piece_is_added() {
    let file = common::folder("avif_single").join("photo.avif");
    common::photo(&file, (600, 400), |x, y| {
        common::quarters(600, 400)(0, x, y)
    });

    assert_upright_quarters(&shown(&file), [RED, GREEN, BLUE, YELLOW]);
}

#[test]
fn a_damaged_heic_photo_is_named_and_the_others_are_added() {
    let dir = common::folder("heic_damaged");
    let whole = std::fs::read(test_file("tiled.heic")).unwrap();
    // Cut off in the middle of the tiles, and early in the description of the file.
    let (cut, stump) = (dir.join("cut.heic"), dir.join("stump.heic"));
    std::fs::write(&cut, &whole[..whole.len() - 1000]).unwrap();
    std::fs::write(&stump, &whole[..200]).unwrap();
    let good = test_file("tiled.heic");
    let mut editor = Editor::new().unwrap();

    let added = editor.add_files(&[cut.clone(), good, stump.clone()], Duration::ZERO);

    assert_eq!(editor.layout().clips.len(), 1);
    let refused: Vec<_> = added
        .refused
        .iter()
        .map(|error| match error {
            EditError::CannotOpen { path, reason } => (path.clone(), reason.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        refused,
        [(cut, OpenError::Unreadable), (stump, OpenError::Unreadable)]
    );
}

#[test]
fn a_heic_photo_is_trimmed_split_saved_and_exported_like_any_photo() {
    let dir = common::folder("heic_film");
    let project = dir.join("film.clint");
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::AddMedia(test_file("tiled.heic")))
        .unwrap();
    let clip = editor.layout().clips[0].id;
    let length = Duration::from_secs(2);
    editor.apply(Edit::SetLength { clip, length }).unwrap();
    let at = Duration::from_secs(1);
    editor.apply(Edit::Split { at }).unwrap();
    in_wide_with_bars(&mut editor);
    editor.save_as(&project).unwrap();
    editor.save_status().wait();
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert!(editor.missing().is_empty());
    assert_eq!(editor.layout().clips.len(), 2);
    assert_eq!(editor.layout().length, length);

    let mut pictures = editor.film().pictures(PREVIEW);
    let picture = pictures.frame(Film::frame_of(Duration::from_millis(1500)));
    assert_upright_quarters(&picture.unwrap(), [RED, GREEN, BLUE, YELLOW]);

    let target = dir.join("film.mp4");
    let ffmpeg = Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    editor
        .export(&target)
        .with_ffmpeg(ffmpeg)
        .run(&Default::default(), |_| {})
        .unwrap();
    assert_upright_quarters(&shown_video(&target), [RED, GREEN, BLUE, YELLOW]);
}

/// The exported film is 16:9, so it fills the preview as it is.
fn shown_video(file: &Path) -> Picture {
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(file.to_owned())).unwrap();
    editor.picture_at(Duration::from_secs(1), PREVIEW).unwrap()
}

/// A photo looked at before is taken from those kept, the right way up.
#[test]
fn a_tiled_photo_looked_at_again_is_the_same_picture() {
    let mut editor = Editor::new().unwrap();
    for name in ["rotated.heic", "tiled.avif", "tiled.heic"] {
        editor.apply(Edit::AddMedia(test_file(name))).unwrap();
    }
    in_wide_with_bars(&mut editor);
    let mut at = |seconds| {
        let time = Duration::from_secs(seconds);
        editor.picture_at(time, PREVIEW).unwrap().bgra
    };
    let first = at(1);
    at(9);

    assert_eq!(at(1), first);
}
