//! The part of a clip's picture that the film shows.

mod common;

use common::{
    BLUE, GREEN, RED, YELLOW, added, assert_colour, assert_matches_reference, ms, quarters,
};
use editor::{
    AspectRatio, Borders, ClipId, Edit, EditError, Editor, Item, Look, Picture, ShownPart, Size,
    TransitionKind,
};
use std::path::PathBuf;
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};
const BLACK: [u8; 3] = [0, 0, 0];
// The four quarters of a picture, in the order of `common::quarters`.
fn quarter(left: f32, top: f32) -> ShownPart {
    ShownPart::new([left, top, 0.5, 0.5])
}

/// A video of four coloured quarters, and a film of it.
fn quartered(test: &str) -> (Editor, ClipId, PathBuf) {
    let file = common::folder(test).join("quarters.mp4");
    common::video(&file, (320, 180), 60, common::H264, quarters(320, 180));
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(file.clone()));
    (editor, clip, file)
}

fn show(editor: &mut Editor, clip: ClipId, part: ShownPart) {
    editor.apply(Edit::SetShownPart { clip, part }).unwrap();
}

fn picture(editor: &mut Editor, at: Duration) -> Picture {
    editor.picture_at(at, PREVIEW).unwrap()
}

/// Away from the edges of the film, which the colour of the next quarter may bleed into.
#[track_caller]
fn assert_all(picture: &Picture, colour: [u8; 3]) {
    let Size { width, height } = picture.size;
    for x in [width / 20, width / 2, width - width / 20] {
        for y in [height / 20, height / 2, height - height / 20] {
            assert_colour(picture, x, y, colour);
        }
    }
}

fn shown(editor: &Editor) -> Vec<ShownPart> {
    editor
        .layout()
        .clips
        .iter()
        .map(|clip| clip.shown)
        .collect()
}

#[test]
fn the_film_shows_the_chosen_part_and_the_whole_picture_again() {
    let (mut editor, clip, _) = quartered("part_shown");
    assert_eq!(shown(&editor), [ShownPart::WHOLE]);

    show(&mut editor, clip, quarter(0.5, 0.0));

    assert_all(&picture(&mut editor, ms(0)), GREEN);
    show(&mut editor, clip, ShownPart::WHOLE);
    let whole = picture(&mut editor, ms(0));
    assert_colour(&whole, 100, 90, RED);
    assert_colour(&whole, 540, 270, YELLOW);
}

/// The part is of the clip's picture, so turning the clip keeps what is shown.
#[test]
fn a_turned_clip_shows_the_same_part() {
    let (mut editor, clip, _) = quartered("part_turned");
    show(&mut editor, clip, quarter(0.0, 0.5));
    editor
        .apply(Edit::SetBorders {
            clip,
            borders: Borders::Black,
        })
        .unwrap();

    for _ in 0..4 {
        editor.apply(Edit::Rotate { clip }).unwrap();
        assert_colour(&picture(&mut editor, ms(0)), 320, 180, BLUE);
    }
}

/// A part of another shape than the film's has empty borders as a whole picture of that
/// shape would, and nothing of the rest of the picture shows in them.
#[test]
fn a_part_is_placed_as_a_picture_of_its_shape_would_be() {
    let (mut editor, clip, _) = quartered("part_placed");
    // The left half: 160 by 180 of the picture.
    show(&mut editor, clip, ShownPart::new([0.0, 0.0, 0.5, 1.0]));
    assert!(editor.layout().has_borders(clip));

    editor
        .apply(Edit::SetBorders {
            clip,
            borders: Borders::Black,
        })
        .unwrap();
    let black = picture(&mut editor, ms(0));
    assert_colour(&black, 200, 90, RED);
    assert_colour(&black, 440, 270, BLUE);
    assert_colour(&black, 40, 90, BLACK);
    assert_colour(&black, 600, 270, BLACK);
    assert_matches_reference(&black, "part_black_borders");

    editor
        .apply(Edit::SetBorders {
            clip,
            borders: Borders::Blur,
        })
        .unwrap();
    let blurred = picture(&mut editor, ms(0));
    // The blurred copy is of the part too: no green or yellow anywhere.
    for x in [10, 320, 630] {
        assert!(common::colour_at(&blurred, x, 20)[1] < 60);
    }
    assert_matches_reference(&blurred, "part_blurred_borders");

    editor
        .apply(Edit::SetBorders {
            clip,
            borders: Borders::Crop,
        })
        .unwrap();
    let cropped = picture(&mut editor, ms(0));
    assert_colour(&cropped, 10, 20, RED);
    assert_colour(&cropped, 630, 340, BLUE);
}

#[test]
fn the_vertical_picture_shows_the_part() {
    let (mut editor, clip, _) = quartered("part_vertical");
    show(&mut editor, clip, quarter(0.5, 0.0));
    editor
        .apply(Edit::SetBorders {
            clip,
            borders: Borders::Crop,
        })
        .unwrap();
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Tall))
        .unwrap();
    let upright = Size {
        width: 360,
        height: 640,
    };

    let picture = editor.picture_at(ms(0), upright).unwrap();

    assert_all(&picture, GREEN);
}

#[test]
fn both_clips_of_a_transition_show_their_parts() {
    let (mut editor, first, file) = quartered("part_transition");
    let second = added(&mut editor, Edit::AddMedia(file));
    show(&mut editor, first, quarter(0.5, 0.0));
    show(&mut editor, second, quarter(0.0, 0.5));
    editor
        .apply(Edit::SetTransitionKind {
            clip: first,
            kind: TransitionKind::Wipe,
        })
        .unwrap();
    let start = editor.layout().clips[1].start;
    let half = editor.layout().clips[0].end().saturating_sub(start) / 2;

    let changing = picture(&mut editor, start + half);

    let mut found = [40, 600].map(|x| common::colour_at(&changing, x, 180));
    found.sort();
    // One part is green, the other blue.
    assert!(found[0][1] > 180 && found[1][2] > 180, "{found:?}");
}

#[test]
fn thumbnails_show_the_part() {
    let (editor, _, file) = quartered("part_thumbnail");
    let size = Size {
        width: 160,
        height: 90,
    };

    let picture = editor
        .thumbnails()
        .picture(&file, ms(0), 0, quarter(0.5, 0.0), Look::default(), size)
        .unwrap();

    assert_all(&picture, GREEN);
}

#[test]
fn a_part_stays_within_the_picture_and_is_never_too_small() {
    let (mut editor, clip, _) = quartered("part_limits");

    show(&mut editor, clip, ShownPart::new([0.9, -0.5, 0.01, 3.0]));

    assert_eq!(shown(&editor)[0].fractions(), [0.8, 0.0, 0.2, 1.0]);
    assert_eq!(
        ShownPart::new([f32::NAN; 4]).fractions(),
        [0.0, 0.0, 0.2, 0.2]
    );
}

#[test]
fn splitting_duplicating_and_pasting_keep_the_part() {
    let (mut editor, clip, _) = quartered("part_split");
    show(&mut editor, clip, quarter(0.5, 0.0));

    editor.apply(Edit::Split { at: ms(1000) }).unwrap();
    editor.apply(Edit::Duplicate { clips: vec![clip] }).unwrap();
    assert!(editor.copy(&[Item::Clip(clip)]));
    editor.apply(Edit::Paste { at: ms(0) }).unwrap();

    assert_eq!(shown(&editor), [quarter(0.5, 0.0); 4]);
}

#[test]
fn undo_redo_and_the_project_file_keep_the_part() {
    let (mut editor, clip, _) = quartered("part_kept");
    show(&mut editor, clip, quarter(0.5, 0.0));

    assert!(editor.undo());
    assert_eq!(shown(&editor), [ShownPart::WHOLE]);
    assert!(editor.redo());
    assert_eq!(shown(&editor), [quarter(0.5, 0.0)]);

    let project = common::folder("part_kept_project").join("film.clint");
    editor.save_as(&project).unwrap();
    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();
    assert_eq!(shown(&reopened), [quarter(0.5, 0.0)]);
    assert_all(&picture(&mut reopened, ms(0)), GREEN);
}

#[test]
fn a_title_card_has_no_part_to_choose() {
    let (mut editor, card, _) = common::two_cards();

    let result = editor.apply(Edit::SetShownPart {
        clip: card,
        part: quarter(0.0, 0.0),
    });

    assert_eq!(result, Err(EditError::Gone));
}

#[test]
fn a_project_from_before_opens_with_whole_pictures() {
    let (mut editor, _, _) = quartered("part_from_before");
    let project = common::folder("part_from_before_project").join("film.clint");
    editor.save_as(&project).unwrap();
    drop(editor);
    // A whole picture is not written, so the file is as version 4 wrote it.
    let text = std::fs::read_to_string(&project).unwrap();
    assert!(!text.contains("shown"), "{text}");
    std::fs::write(&project, text.replace("\"version\": 6", "\"version\": 4")).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(shown(&reopened), [ShownPart::WHOLE]);
}

/// While the part is chosen, the whole picture is seen, with nothing over it.
#[test]
fn the_film_for_choosing_a_part_shows_the_whole_picture_of_one_clip() {
    let (mut editor, first, file) = quartered("part_choosing");
    added(&mut editor, Edit::AddMedia(file.clone()));
    show(&mut editor, first, quarter(0.5, 0.0));
    editor.apply(Edit::Rotate { clip: first }).unwrap();
    editor
        .apply(Edit::SetTransitionKind {
            clip: first,
            kind: TransitionKind::Fade,
        })
        .unwrap();
    editor
        .apply(Edit::AddText {
            at: ms(0),
            text: editor::Text {
                words: "Over it".into(),
                scale: 3.0,
                ..editor::Text::default()
            },
        })
        .unwrap();
    editor
        .apply(Edit::AddOverlay {
            path: file,
            at: ms(0),
        })
        .unwrap();
    let end = editor.layout().clips[0].last_moment();

    let film = editor.film().choosing_part(first);

    // Turned upright it lies in the middle, with black beside it rather than a blur.
    let area = editor.whole_picture_area(first).unwrap();
    for (found, expected) in area.into_iter().zip([0.342, 0.0, 0.316, 1.0]) {
        assert!((found - expected).abs() < 0.001, "{area:?}");
    }
    let mut pictures = film.pictures(PREVIEW);
    for time in [ms(1000), end] {
        let picture = pictures.at(time).unwrap();
        assert_colour(&picture, 280, 90, BLUE);
        assert_colour(&picture, 360, 90, RED);
        assert_colour(&picture, 280, 270, YELLOW);
        assert_colour(&picture, 360, 270, GREEN);
        assert_colour(&picture, 100, 180, BLACK);
    }
}

/// The frame on the preview lies on the turned picture.
#[test]
fn a_part_drawn_on_a_turned_picture_is_the_part_of_the_picture() {
    let drawn = [0.1, 0.2, 0.3, 0.4];
    for quarters in 0..4 {
        let part = ShownPart::from_turned(drawn, quarters);
        for (found, expected) in part.turned(quarters).into_iter().zip(drawn) {
            assert!((found - expected).abs() < 0.001, "{quarters}");
        }
    }
    assert_eq!(
        ShownPart::from_turned([0.0, 0.0, 0.5, 0.5], 1),
        quarter(0.0, 0.5)
    );
}

/// A shown part of a large photo keeps its own pixels, as far as the film has room for them.
#[test]
fn a_small_part_of_a_large_photo_stays_sharp() {
    let file = common::folder("part_sharp").join("stripes.png");
    // Upright stripes, two pixels black and two white. 1600 of the 8000 are shown.
    common::photo(&file, (8000, 4500), |x, _| match x % 4 {
        0 | 1 => [0, 0, 0],
        _ => [255, 255, 255],
    });
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(file));
    let full = Size {
        width: 1920,
        height: 1080,
    };
    // How many pixels along a row of the film are nearly black or nearly white.
    let sharp = |picture: &Picture| {
        let row = (0..full.width).map(|x| common::colour_at(picture, x, 540)[0]);
        row.filter(|&grey| !(60..=195).contains(&grey)).count()
    };
    // Seen whole first, as while the part is chosen.
    editor.picture_at(ms(0), full).unwrap();

    for side in [0.4, 0.2] {
        show(&mut editor, clip, ShownPart::new([0.4, 0.4, side, side]));

        let picture = editor.picture_at(ms(0), full).unwrap();

        // With the photo's own pixels two thirds of the row are, or more.
        if side == 0.2 {
            let found = sharp(&picture);
            assert!(found > 960, "{found} sharp pixels");
        }
    }
}
