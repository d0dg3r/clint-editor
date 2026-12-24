//! Sounds pinned to a clip follow the anchor rules of ADR 0001; the others keep their film
//! time.

mod common;

use editor::{ClipId, Edge, Edit, EditError, Editor, Item, SoundId, TitleCard};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A tone of `seconds`.
fn tone(path: PathBuf, seconds: u32) -> PathBuf {
    let source = format!("sine=frequency=500:duration={seconds}");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", &source, "-c:a", "pcm_s16le", "-y"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg failed for {path:?}");
    path
}

fn clip(editor: &mut Editor, edit: Edit) -> ClipId {
    let Some(Item::Clip(id)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    id
}

/// Two title cards of three seconds.
fn two_cards() -> (Editor, ClipId, ClipId) {
    let mut editor = Editor::new().unwrap();
    let ids = [0, 3000].map(|at| {
        clip(
            &mut editor,
            Edit::InsertTitleCard {
                playhead: ms(at),
                card: TitleCard::default(),
            },
        )
    });
    (editor, ids[0], ids[1])
}

fn sound(editor: &mut Editor, path: &Path, at: u64) -> SoundId {
    let edit = Edit::AddSound {
        path: path.to_owned(),
        at: ms(at),
    };
    let Some(Item::Sound(id)) = editor.apply(edit).unwrap() else {
        panic!("no sound was added");
    };
    id
}

fn pin(editor: &mut Editor, sound: SoundId, pinned: bool) {
    editor.apply(Edit::PinSound { sound, pinned }).unwrap();
}

/// Each sound as (the clip it is pinned to, where it starts in milliseconds).
fn placed(editor: &Editor) -> Vec<(Option<ClipId>, u128)> {
    let layout = editor.layout();
    let sounds = layout.sounds.iter();
    sounds.map(|s| (s.clip, s.start.as_millis())).collect()
}

/// A pinned and an unpinned sound of one second, both from `at` on.
fn side_by_side(editor: &mut Editor, dir: &Path, at: u64) -> (SoundId, SoundId) {
    let file = tone(dir.join("tone.wav"), 1);
    let pinned = sound(editor, &file, at);
    let free = sound(editor, &file, at);
    pin(editor, pinned, true);
    (pinned, free)
}

#[test]
fn pinning_and_unpinning_do_not_move_a_sound() {
    let dir = common::folder("pin_switch");
    let (mut editor, first, second) = two_cards();
    let file = tone(dir.join("tone.wav"), 1);
    let id = sound(&mut editor, &file, 4000);
    assert_eq!(placed(&editor), [(None, 4000)], "off by default");

    pin(&mut editor, id, true);
    assert_eq!(placed(&editor), [(Some(second), 4000)]);

    // Also after it has followed its clip, and when its point is cut away.
    editor
        .apply(Edit::MoveClip {
            clip: second,
            to: 0,
        })
        .unwrap();
    pin(&mut editor, id, false);
    assert_eq!(placed(&editor), [(None, 1000)]);
    editor.apply(Edit::MoveClip { clip: first, to: 0 }).unwrap();
    assert_eq!(placed(&editor), [(None, 1000)]);
}

#[test]
fn a_sound_that_starts_past_the_end_cannot_be_pinned() {
    let dir = common::folder("pin_past_end");
    let (mut editor, _, _) = two_cards();
    let file = tone(dir.join("tone.wav"), 1);
    let id = sound(&mut editor, &file, 7000);

    let edit = Edit::PinSound {
        sound: id,
        pinned: true,
    };
    assert_eq!(editor.apply(edit), Err(EditError::NoClip));
    assert_eq!(placed(&editor), [(None, 7000)]);
}

#[test]
fn a_pinned_sound_moves_with_its_clip_and_an_unpinned_one_stays() {
    let dir = common::folder("pin_move");
    let (mut editor, first, second) = two_cards();
    side_by_side(&mut editor, &dir, 4000);

    editor
        .apply(Edit::MoveClip {
            clip: second,
            to: 0,
        })
        .unwrap();
    assert_eq!(placed(&editor), [(Some(second), 1000), (None, 4000)]);

    editor.apply(Edit::MoveClip { clip: first, to: 0 }).unwrap();
    editor
        .apply(Edit::SetLength {
            clip: first,
            length: ms(5000),
        })
        .unwrap();
    assert_eq!(placed(&editor), [(Some(second), 6000), (None, 4000)]);
}

#[test]
fn trimming_keeps_a_pinned_sound_on_its_picture() {
    let dir = common::folder("pin_trim");
    let mut editor = Editor::new().unwrap();
    let file = dir.join("red.mp4");
    common::video(&file, (64, 36), 90, common::H264, |_, _, _| common::RED);
    let video = clip(&mut editor, Edit::AddMedia(file));
    side_by_side(&mut editor, &dir, 1500);
    let trim = |editor: &mut Editor, to| {
        let edge = Edge::Start;
        let clip = video;
        editor.apply(Edit::Trim { clip, edge, to }).unwrap();
        placed(editor)
    };

    assert_eq!(
        trim(&mut editor, ms(1000)),
        [(Some(video), 500), (None, 1500)]
    );
    // Its point is cut away: it moves to the clip's new start, and back with it.
    assert_eq!(
        trim(&mut editor, ms(2000)),
        [(Some(video), 0), (None, 1500)]
    );
    assert_eq!(
        trim(&mut editor, ms(0)),
        [(Some(video), 1500), (None, 1500)]
    );
}

#[test]
fn splitting_sends_a_pinned_sound_to_the_half_with_its_point() {
    let dir = common::folder("pin_split");
    let (mut editor, first, _) = two_cards();
    side_by_side(&mut editor, &dir, 2000);

    let second = clip(&mut editor, Edit::Split { at: ms(1000) });
    assert_eq!(placed(&editor), [(Some(second), 2000), (None, 2000)]);

    editor
        .apply(Edit::MoveClip {
            clip: second,
            to: 0,
        })
        .unwrap();
    assert_eq!(placed(&editor), [(Some(second), 1000), (None, 2000)]);
    assert_ne!(first, second);
}

#[test]
fn a_pinned_sound_is_deleted_with_its_clip_and_undo_restores_it() {
    let dir = common::folder("pin_delete");
    let (mut editor, _, second) = two_cards();
    let (pinned, free) = side_by_side(&mut editor, &dir, 4000);
    assert_eq!(editor.layout().anchored_to(second), [Item::Sound(pinned)]);

    editor.apply(Edit::Delete(Item::Clip(second))).unwrap();
    assert_eq!(placed(&editor), [(None, 4000)]);
    assert_eq!(editor.layout().sounds[0].id, free);

    assert!(editor.undo());
    assert_eq!(placed(&editor), [(Some(second), 4000), (None, 4000)]);
}

#[test]
fn moving_a_pinned_sound_pins_it_to_the_clip_it_then_starts_over() {
    let dir = common::folder("pin_drag");
    let (mut editor, first, second) = two_cards();
    let (pinned, _) = side_by_side(&mut editor, &dir, 4000);

    editor
        .apply(Edit::MoveSound {
            sound: pinned,
            to: ms(500),
        })
        .unwrap();
    assert_eq!(placed(&editor), [(Some(first), 500), (None, 4000)]);

    editor.apply(Edit::MoveClip { clip: first, to: 1 }).unwrap();
    assert_eq!(placed(&editor), [(Some(first), 3500), (None, 4000)]);

    // Past the end of the film it stays with the last clip, as a text does.
    editor
        .apply(Edit::MoveSound {
            sound: pinned,
            to: ms(9000),
        })
        .unwrap();
    assert_eq!(placed(&editor), [(Some(first), 5999), (None, 4000)]);
    assert_eq!(second, editor.layout().clips[0].id);
}

#[test]
fn trimming_the_start_of_a_pinned_sound_keeps_the_rest_at_its_film_time() {
    let dir = common::folder("pin_trim_sound");
    let (mut editor, first, second) = two_cards();
    let file = tone(dir.join("long.wav"), 4);
    let id = sound(&mut editor, &file, 2000);
    pin(&mut editor, id, true);
    let trim = |editor: &mut Editor, edge, to| {
        let sound = id;
        editor.apply(Edit::TrimSound { sound, edge, to }).unwrap();
        placed(editor)
    };

    // Its start is over the second clip afterwards.
    assert_eq!(
        trim(&mut editor, Edge::Start, ms(1500)),
        [(Some(second), 3500)]
    );
    assert_eq!(
        trim(&mut editor, Edge::Start, ms(500)),
        [(Some(first), 2500)]
    );
    assert_eq!(
        trim(&mut editor, Edge::End, ms(2000)),
        [(Some(first), 2500)]
    );
}

#[test]
fn the_start_of_a_pinned_sound_is_not_trimmed_past_the_end_of_the_film() {
    let dir = common::folder("pin_trim_past_end");
    let (mut editor, _, second) = two_cards();
    let file = tone(dir.join("long.wav"), 4);
    let id = sound(&mut editor, &file, 5000);
    pin(&mut editor, id, true);

    editor
        .apply(Edit::TrimSound {
            sound: id,
            edge: Edge::Start,
            to: ms(3000),
        })
        .unwrap();

    assert_eq!(placed(&editor), [(Some(second), 5999)]);
    assert_eq!(editor.layout().sounds[0].content.start, ms(999));
}

#[test]
fn a_pin_is_kept_with_the_project() {
    let dir = common::folder("pin_saved");
    let (mut editor, _, second) = two_cards();
    side_by_side(&mut editor, &dir, 4000);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(placed(&reopened), [(Some(second), 4000), (None, 4000)]);
}
