//! Photos: adding them, the right way up, how long they are shown, and adding many files
//! at once.

mod common;

use common::{BLUE, GREEN, RED, YELLOW, assert_colour};
use editor::{
    Borders, ClipId, ClipKind, Edge, Edit, EditError, Editor, Film, Item, OpenError, SHOWN_LENGTH,
    Size,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};

fn seconds(n: f64) -> Duration {
    Duration::from_secs_f64(n)
}

fn plain(path: &Path, colour: [u8; 3]) {
    common::photo(path, (320, 180), move |_, _| colour);
}

fn added(editor: &mut Editor, path: &Path) -> ClipId {
    let Ok(Some(Item::Clip(id))) = editor.apply(Edit::AddMedia(path.to_owned())) else {
        panic!("{path:?} was not added");
    };
    id
}

/// Adds a photo with black beside it where it does not fill the film.
fn added_on_black(editor: &mut Editor, path: &Path) {
    let clip = added(editor, path);
    let borders = Borders::Black;
    editor.apply(Edit::SetBorders { clip, borders }).unwrap();
}

fn names(editor: &Editor) -> Vec<String> {
    let layout = editor.layout();
    let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
    layout
        .clips
        .iter()
        .map(|clip| name(clip.source().unwrap()))
        .collect()
}

#[test]
fn a_photo_is_added_like_a_video_and_shown_for_four_seconds() {
    let dir = common::folder("photo_added");
    let mut editor = Editor::new().unwrap();
    // A percent sign is not taken as the pattern of a picture sequence.
    for (name, colour) in [("a%d.jpg", RED), ("b.png", GREEN), ("c.bmp", BLUE)] {
        plain(&dir.join(name), colour);
        added(&mut editor, &dir.join(name));
    }

    let layout = editor.layout();
    assert_eq!(layout.length, seconds(12.0));
    let source = dir.join("a%d.jpg");
    assert_eq!(layout.clips[0].kind, ClipKind::Photo { source });
    for (time, colour) in [(0.0, RED), (3.9, RED), (4.0, GREEN), (11.9, BLUE)] {
        let picture = editor.picture_at(seconds(time), PREVIEW).unwrap();
        assert_colour(&picture, 320, 180, colour);
    }
}

#[test]
fn a_photo_is_the_right_way_up_however_the_camera_was_held() {
    let dir = common::folder("photo_orientation");
    let (r, g, b, y) = (RED, GREEN, BLUE, YELLOW);
    // What is shown top left, top right, bottom left and bottom right.
    let expected = [
        [r, g, b, y],
        [g, r, y, b],
        [y, b, g, r],
        [b, y, r, g],
        [r, b, g, y],
        [b, r, y, g],
        [y, g, b, r],
        [g, y, r, b],
    ];
    for (orientation, corners) in (1u16..).zip(expected) {
        let file = dir.join(format!("{orientation}.jpg"));
        common::photo(&file, (320, 180), move |x, y| {
            common::quarters(320, 180)(0, x, y)
        });
        common::hold_camera(&file, orientation);
        let mut editor = Editor::new().unwrap();
        added_on_black(&mut editor, &file);

        let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();

        // Turned by a quarter, the picture is narrow and stands in the middle.
        let xs = if orientation > 4 {
            [270, 370]
        } else {
            [160, 480]
        };
        let places = [(xs[0], 90), (xs[1], 90), (xs[0], 270), (xs[1], 270)];
        for ((x, y), colour) in places.into_iter().zip(corners) {
            assert_colour(&picture, x, y, colour);
        }
        if orientation > 4 {
            assert_colour(&picture, 100, 180, [0, 0, 0]);
        }
    }
}

#[test]
fn a_large_photo_keeps_its_shape_and_colours() {
    let file = common::folder("photo_large").join("large.png");
    common::photo(
        &file,
        (5001, 1001),
        |x, _| if x < 2500 { RED } else { BLUE },
    );
    let mut editor = Editor::new().unwrap();
    added_on_black(&mut editor, &file);

    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();

    assert_colour(&picture, 100, 180, RED);
    assert_colour(&picture, 540, 180, BLUE);
    assert_colour(&picture, 320, 60, [0, 0, 0]);
}

#[test]
fn the_length_of_a_photo_can_be_set_within_limits() {
    let dir = common::folder("photo_length");
    let (red, green) = (dir.join("red.jpg"), dir.join("green.jpg"));
    plain(&red, RED);
    plain(&green, GREEN);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, &red);
    added(&mut editor, &green);
    let mut set = |length| {
        editor.apply(Edit::SetLength { clip, length }).unwrap();
        (editor.layout().clips[0].length, editor.layout().length)
    };

    assert_eq!(set(seconds(1.5)), (seconds(1.5), seconds(5.5)));
    assert_eq!(set(Duration::ZERO).0, *SHOWN_LENGTH.start());
    assert_eq!(set(seconds(1000.0)).0, *SHOWN_LENGTH.end());

    // The preview follows, and so does undo.
    set(seconds(1.0));
    let picture = editor.picture_at(seconds(1.0), PREVIEW).unwrap();
    assert_colour(&picture, 320, 180, GREEN);
    editor.undo();
    assert_eq!(editor.layout().clips[0].length, *SHOWN_LENGTH.end());
}

#[test]
fn the_length_of_a_video_cannot_be_set() {
    let file = common::folder("video_length").join("red.mp4");
    common::video(&file, (64, 36), 30, common::H264, |_, _, _| RED);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, &file);

    let length = seconds(3.0);
    let result = editor.apply(Edit::SetLength { clip, length });

    assert_eq!(result, Err(EditError::FixedLength));
    assert_eq!(editor.layout().length, seconds(1.0));
}

/// A film with one clip, and files to add: two photos, a video and four that cannot be.
fn mixed(test: &str) -> (PathBuf, Editor, Vec<PathBuf>) {
    let dir = common::folder(test);
    let video = |name: &str| {
        let file = dir.join(name);
        common::video(&file, (64, 36), 30, common::H264, |_, _, _| BLUE);
        file
    };
    let (first, middle) = (video("first.mp4"), video("middle.mp4"));
    let (red, green) = (dir.join("red.jpg"), dir.join("green.png"));
    plain(&red, RED);
    plain(&green, GREEN);
    let text = dir.join("notes.txt");
    std::fs::write(&text, "not a video\n".repeat(100)).unwrap();
    let broken = dir.join("broken.jpg");
    std::fs::write(&broken, [0xff, 0xd8, 0xff, 0xe0, 1, 2, 3]).unwrap();
    let sound = dir.join("sound.wav");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "sine=duration=1", "-y"])
        .arg(&sound)
        .status()
        .unwrap();
    assert!(status.success());
    let mut editor = Editor::new().unwrap();
    added(&mut editor, &first);
    let files = vec![
        red,
        text,
        middle,
        broken,
        sound,
        green,
        dir.join("missing.jpg"),
    ];
    (dir, editor, files)
}

#[test]
fn several_files_are_added_in_order_and_the_bad_ones_are_named() {
    let (dir, mut editor, files) = mixed("mixed");

    let added = editor.add_files(&files, Duration::ZERO);

    assert_eq!(
        names(&editor),
        ["first.mp4", "red.jpg", "middle.mp4", "green.png"]
    );
    let clips: Vec<Item> = editor.layout().clips[1..]
        .iter()
        .map(|clip| Item::Clip(clip.id))
        .collect();
    // The sound recording is a sound, at the film time asked for.
    let sounds = editor.layout().sounds;
    assert_eq!((sounds.len(), sounds[0].start), (1, Duration::ZERO));
    let sound = Item::Sound(sounds[0].id);
    assert_eq!(added.items, [clips[0], clips[1], sound, clips[2]]);
    let refused = |name: &str, reason| EditError::CannotOpen {
        path: dir.join(name),
        reason,
    };
    assert_eq!(
        added.refused,
        [
            refused("notes.txt", OpenError::NoVideo),
            refused("broken.jpg", OpenError::Unreadable),
            refused("missing.jpg", OpenError::Unreadable),
        ]
    );
}

#[test]
fn several_files_are_one_undo_step() {
    let (_, mut editor, files) = mixed("one_step");
    editor.add_files(&files, Duration::ZERO);

    editor.undo();

    assert_eq!(names(&editor), ["first.mp4"]);
    editor.redo();
    assert_eq!(names(&editor).len(), 4);
}

#[test]
fn a_photo_in_a_film_has_a_picture_and_no_sound() {
    let file = common::folder("photo_film").join("red.jpg");
    plain(&file, RED);
    let mut editor = Editor::new().unwrap();
    added(&mut editor, &file);
    let film = editor.film();

    let picture = film.pictures(PREVIEW).frame(Film::frame_of(seconds(2.0)));
    assert_colour(&picture.unwrap(), 320, 180, RED);
    let mut samples = vec![1.0; 960];
    film.sound().read(48_000, &mut samples).unwrap();
    assert!(samples.iter().all(|&s| s == 0.0));
}

#[test]
fn a_saved_photo_keeps_its_length_and_can_be_found_again() {
    let dir = common::folder("photo_saved");
    let (file, moved) = (dir.join("red.jpg"), dir.join("moved.jpg"));
    plain(&file, RED);
    let video = dir.join("blue.mp4");
    common::video(&video, (64, 36), 30, common::H264, |_, _, _| BLUE);
    let project = dir.join("photos.clint");
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, &file);
    let length = seconds(2.5);
    editor.apply(Edit::SetLength { clip, length }).unwrap();
    editor.save_as(&project).unwrap();
    editor.save_status().wait();
    std::fs::rename(&file, &moved).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert_eq!(editor.missing(), std::slice::from_ref(&file));
    assert_eq!(editor.layout().length, length);

    let relocate = |to: &Path| Edit::Relocate {
        from: file.clone(),
        to: to.to_owned(),
    };
    let other = editor.apply(relocate(&video));
    assert_eq!(
        other,
        Err(EditError::OtherKind {
            path: video.clone()
        })
    );
    editor.apply(relocate(&moved)).unwrap();
    assert!(editor.missing().is_empty());
    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    assert_colour(&picture, 320, 180, RED);
}

#[test]
fn a_gif_is_a_photo_only_if_it_does_not_move() {
    let dir = common::folder("gif");
    let (still, moving) = (dir.join("still.gif"), dir.join("moving.gif"));
    plain(&still, RED);
    common::video(&moving, (64, 36), 30, &["-c:v", "gif"], |frame, _, _| {
        [frame as u8 * 8, 0, 0]
    });
    let mut editor = Editor::new().unwrap();
    added(&mut editor, &still);
    added(&mut editor, &moving);

    let layout = editor.layout();
    assert!(matches!(layout.clips[0].kind, ClipKind::Photo { .. }));
    assert!(matches!(layout.clips[1].kind, ClipKind::Video { .. }));
    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    assert_colour(&picture, 320, 180, RED);
}

/// The handles of a clip trim a photo too, but nothing is cut away: it just stays for
/// shorter or longer, and can be pulled as long again.
#[test]
fn trimming_and_splitting_a_photo_only_changes_how_long_it_is_shown() {
    let file = common::folder("photo_trim").join("red.jpg");
    plain(&file, RED);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, &file);
    let lengths = |editor: &Editor| -> Vec<(Duration, Duration)> {
        let clips = editor.layout().clips;
        clips.iter().map(|c| (c.content.start, c.length)).collect()
    };
    let mut trim = |edge, to| {
        editor.apply(Edit::Trim { clip, edge, to }).unwrap();
        lengths(&editor)
    };
    let shown = |length| vec![(Duration::ZERO, seconds(length))];

    assert_eq!(trim(Edge::Start, seconds(1.0)), shown(3.0));
    assert_eq!(trim(Edge::End, seconds(9.0)), shown(9.0));

    editor.apply(Edit::Split { at: seconds(3.0) }).unwrap();
    let parts = [
        (Duration::ZERO, seconds(3.0)),
        (Duration::ZERO, seconds(6.0)),
    ];
    assert_eq!(lengths(&editor), parts);
    let picture = editor.picture_at(seconds(8.0), PREVIEW).unwrap();
    assert_colour(&picture, 320, 180, RED);
}

/// Writes over a photo with one of another colour and the same number of bytes, and gives
/// the file the time it had or a later one.
fn repainted(path: &Path, colour: [u8; 3], changed_later: Duration) {
    let before = std::fs::metadata(path).unwrap();
    let time = before.modified().unwrap() + changed_later;
    plain(path, colour);
    assert_eq!(std::fs::metadata(path).unwrap().len(), before.len());
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

#[test]
fn a_photo_looked_at_again_is_decoded_again_only_if_its_file_changed() {
    let dir = common::folder("photo_looked_at_again");
    let mut editor = Editor::new().unwrap();
    for (name, colour) in [("a.bmp", RED), ("b.bmp", GREEN), ("c.bmp", BLUE)] {
        plain(&dir.join(name), colour);
        added_on_black(&mut editor, &dir.join(name));
    }
    let middle = |editor: &mut Editor, time: f64| {
        let picture = editor.picture_at(seconds(time), PREVIEW).unwrap();
        common::colour_at(&picture, PREVIEW.width / 2, PREVIEW.height / 2)
    };
    let first = middle(&mut editor, 1.0);
    middle(&mut editor, 9.0);

    // The file says it is as it was, so another colour would mean it was decoded anew.
    repainted(&dir.join("a.bmp"), YELLOW, Duration::ZERO);
    assert_eq!(middle(&mut editor, 1.0), first);

    middle(&mut editor, 9.0);
    repainted(&dir.join("a.bmp"), YELLOW, seconds(2.0));
    let picture = editor.picture_at(seconds(1.0), PREVIEW).unwrap();
    assert_colour(&picture, PREVIEW.width / 2, PREVIEW.height / 2, YELLOW);
}
