//! Changing the main track: inserting, deleting and reordering clips, undo and redo.

mod common;

use common::added;
use editor::{ClipId, Edit, EditError, Editor, Item, Size};
use std::path::PathBuf;
use std::time::Duration;

const SMALL: Size = Size {
    width: 64,
    height: 36,
};

fn seconds(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// Videos of one colour, 1, 2 and 3 seconds long.
fn videos(test: &str) -> [PathBuf; 3] {
    let dir = common::folder(test);
    [
        ("one.mp4", 1, common::RED),
        ("two.mp4", 2, common::GREEN),
        ("three.mp4", 3, common::BLUE),
    ]
    .map(|(name, length, colour)| {
        let file = dir.join(name);
        common::video(
            &file,
            (64, 36),
            30 * length,
            common::H264,
            move |_, _, _| colour,
        );
        file
    })
}

/// The main track as (file name, start, length) in seconds, and the film length.
fn track(editor: &Editor) -> (Vec<(String, u64, u64)>, u64) {
    let layout = editor.layout();
    let clips = layout
        .clips
        .iter()
        .map(|clip| {
            let name = clip
                .source()
                .unwrap()
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap();
            (name.to_owned(), clip.start.as_secs(), clip.length.as_secs())
        })
        .collect();
    (clips, layout.length.as_secs())
}

fn expected(clips: &[(&str, u64, u64)], length: u64) -> (Vec<(String, u64, u64)>, u64) {
    let clips = clips
        .iter()
        .map(|&(name, start, length)| (name.to_owned(), start, length))
        .collect();
    (clips, length)
}

/// A film of the three videos in order.
fn three_clips(editor: &mut Editor, test: &str) -> [ClipId; 3] {
    videos(test).map(|file| added(editor, Edit::AddMedia(file)))
}

#[test]
fn a_new_clip_is_inserted_after_the_clip_at_the_playhead() {
    let [one, two, three] = videos("insert_at_playhead");
    let mut editor = Editor::new().unwrap();
    let insert = |path: &PathBuf, playhead| Edit::InsertMedia {
        path: path.clone(),
        playhead,
    };

    added(&mut editor, insert(&one, Duration::ZERO));
    added(&mut editor, insert(&two, Duration::ZERO));
    let id = added(&mut editor, insert(&three, Duration::from_millis(500)));

    let order = [("one", 0, 1), ("three", 1, 3), ("two", 4, 2)];
    assert_eq!(track(&editor), expected(&order, 6));
    assert_eq!(editor.layout().clips[1].id, id);
}

#[test]
fn at_a_cut_and_past_the_end_the_new_clip_follows_the_clip_at_the_playhead() {
    let [one, two, three] = videos("insert_at_cut");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(one.clone())).unwrap();
    editor.apply(Edit::AddMedia(two)).unwrap();

    // At one second the second clip is shown, so the new one goes behind it.
    let playhead = seconds(1);
    editor
        .apply(Edit::InsertMedia {
            path: three,
            playhead,
        })
        .unwrap();
    editor
        .apply(Edit::InsertMedia {
            path: one,
            playhead: seconds(60),
        })
        .unwrap();

    let order = [("one", 0, 1), ("two", 1, 2), ("three", 3, 3), ("one", 6, 1)];
    assert_eq!(track(&editor), expected(&order, 7));
}

#[test]
fn deleting_a_clip_closes_the_gap() {
    let mut editor = Editor::new().unwrap();
    let [_, two, _] = three_clips(&mut editor, "delete");

    editor.apply(Edit::Delete(vec![Item::Clip(two)])).unwrap();

    assert_eq!(
        track(&editor),
        expected(&[("one", 0, 1), ("three", 1, 3)], 4)
    );
}

#[test]
fn a_moved_clip_takes_its_new_place_and_the_others_close_up() {
    let mut editor = Editor::new().unwrap();
    let [one, _, three] = three_clips(&mut editor, "move");

    let to_front = Edit::MoveClips {
        clips: vec![three],
        to: 0,
    };
    editor.apply(to_front).unwrap();
    let order = [("three", 0, 3), ("one", 3, 1), ("two", 4, 2)];
    assert_eq!(track(&editor), expected(&order, 6));

    // The index is the one the clip has afterwards; too large means the end.
    editor
        .apply(Edit::MoveClips {
            clips: vec![one],
            to: 9,
        })
        .unwrap();
    let order = [("three", 0, 3), ("two", 3, 2), ("one", 5, 1)];
    assert_eq!(track(&editor), expected(&order, 6));
}

#[test]
fn a_clip_that_is_no_longer_there_cannot_be_changed() {
    let mut editor = Editor::new().unwrap();
    let [one, _, _] = three_clips(&mut editor, "gone");
    editor.apply(Edit::Delete(vec![Item::Clip(one)])).unwrap();

    let again = editor.apply(Edit::Delete(vec![Item::Clip(one)]));
    let moved = editor.apply(Edit::MoveClips {
        clips: vec![one],
        to: 0,
    });

    assert_eq!(again, Err(EditError::Gone));
    assert_eq!(moved, Err(EditError::Gone));
    assert_eq!(
        track(&editor),
        expected(&[("two", 0, 2), ("three", 2, 3)], 5)
    );
}

#[test]
fn undo_and_redo_go_through_every_change() {
    let [one, two, three] = videos("undo_redo");
    let mut editor = Editor::new().unwrap();
    assert!(!editor.can_undo() && !editor.can_redo());
    editor.apply(Edit::AddMedia(one)).unwrap();
    editor.apply(Edit::AddMedia(two)).unwrap();
    let id = added(&mut editor, Edit::AddMedia(three));
    editor
        .apply(Edit::MoveClips {
            clips: vec![id],
            to: 0,
        })
        .unwrap();
    editor.apply(Edit::Delete(vec![Item::Clip(id)])).unwrap();

    let states = [
        expected(&[], 0),
        expected(&[("one", 0, 1)], 1),
        expected(&[("one", 0, 1), ("two", 1, 2)], 3),
        expected(&[("one", 0, 1), ("two", 1, 2), ("three", 3, 3)], 6),
        expected(&[("three", 0, 3), ("one", 3, 1), ("two", 4, 2)], 6),
        expected(&[("one", 0, 1), ("two", 1, 2)], 3),
    ];
    for state in states.iter().rev().skip(1) {
        assert!(editor.undo());
        assert_eq!(&track(&editor), state);
    }
    assert!(!editor.can_undo() && !editor.undo());

    for state in states.iter().skip(1) {
        assert!(editor.redo());
        assert_eq!(&track(&editor), state);
    }
    assert!(!editor.can_redo() && !editor.redo());
}

#[test]
fn a_new_change_ends_redo_but_one_that_changes_nothing_is_no_step() {
    let mut editor = Editor::new().unwrap();
    let [one, two, _] = three_clips(&mut editor, "no_step");
    editor.apply(Edit::Delete(vec![Item::Clip(two)])).unwrap();
    editor.undo();

    // Dropped where it was: nothing to undo, and redo stays.
    editor
        .apply(Edit::MoveClips {
            clips: vec![one],
            to: 0,
        })
        .unwrap();
    assert!(editor.can_redo());

    editor
        .apply(Edit::MoveClips {
            clips: vec![one],
            to: 1,
        })
        .unwrap();
    assert!(!editor.can_redo());
    editor.undo();
    assert_eq!(track(&editor).0[0].0, "one");
}

#[test]
fn a_restored_clip_keeps_its_name_and_picture_and_new_clips_get_other_names() {
    let mut editor = Editor::new().unwrap();
    let [_, two, three] = three_clips(&mut editor, "restored");
    editor.apply(Edit::Delete(vec![Item::Clip(two)])).unwrap();
    editor.undo();

    assert_eq!(editor.layout().clips[1].id, two);
    let picture = editor.picture_at(seconds(1), SMALL).unwrap();
    common::assert_colour(&picture, 32, 18, common::GREEN);

    let source = editor.layout().clips[0].source().unwrap().to_owned();
    editor.undo();
    let new = added(&mut editor, Edit::AddMedia(source));
    assert_ne!(new, three, "an id is never given out twice");
}

/// All changes of one movement of the mouse, such as dragging a slider, are one step.
#[test]
fn the_changes_of_one_gesture_are_undone_at_once() {
    let mut editor = Editor::new().unwrap();
    let [one, _, _] = three_clips(&mut editor, "gesture");
    let drag = |editor: &mut Editor, to| {
        editor.begin_step();
        editor
            .apply(Edit::MoveClips {
                clips: vec![one],
                to,
            })
            .unwrap();
    };

    drag(&mut editor, 1);
    drag(&mut editor, 2);
    editor.end_step();

    assert_eq!(track(&editor).0[2].0, "one");
    editor.undo();
    assert_eq!(track(&editor).0[0].0, "one");
    editor.redo();
    assert_eq!(track(&editor).0[2].0, "one");
}

#[test]
fn a_gesture_that_ends_where_it_began_is_no_step() {
    let mut editor = Editor::new().unwrap();
    let [one, two, _] = three_clips(&mut editor, "there_and_back");
    editor.apply(Edit::Delete(vec![Item::Clip(two)])).unwrap();
    editor.undo();

    editor.begin_step();
    editor
        .apply(Edit::MoveClips {
            clips: vec![one],
            to: 1,
        })
        .unwrap();
    editor
        .apply(Edit::MoveClips {
            clips: vec![one],
            to: 0,
        })
        .unwrap();
    editor.end_step();

    assert!(editor.can_redo(), "nothing changed, so redo stays");
    editor.undo();
    assert_eq!(track(&editor), expected(&[("one", 0, 1), ("two", 1, 2)], 3));
}

#[test]
fn undo_in_the_middle_of_a_gesture_takes_it_back_whole() {
    let mut editor = Editor::new().unwrap();
    let [one, _, _] = three_clips(&mut editor, "interrupted");

    editor.begin_step();
    editor
        .apply(Edit::MoveClips {
            clips: vec![one],
            to: 1,
        })
        .unwrap();
    editor
        .apply(Edit::MoveClips {
            clips: vec![one],
            to: 2,
        })
        .unwrap();
    assert!(editor.can_undo());
    editor.undo();

    assert_eq!(track(&editor).0[0].0, "one");
}

#[test]
fn a_cancelled_step_leaves_nothing_to_undo_or_redo() {
    let (mut editor, first, _) = common::two_cards();
    let text = editor
        .apply(Edit::AddText {
            at: seconds(1),
            text: editor::Text::default(),
        })
        .unwrap();
    let Some(Item::Text(text)) = text else {
        panic!("no text was added");
    };
    let start = |editor: &Editor| editor.layout().texts[0].start;
    // Something taken back, which can still be made again afterwards.
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
    editor.undo();

    editor.begin_step();
    for to in [2, 4] {
        let to = seconds(to);
        editor.apply(Edit::MoveText { text, to }).unwrap();
    }
    editor.cancel_step();

    assert_eq!(start(&editor), seconds(1));
    // What could be made again still can, and nothing of the step with it.
    assert!(editor.redo());
    assert!(editor.layout().texts.is_empty());
    editor.undo();
    assert_eq!(start(&editor), seconds(1));
    // The step before the cancelled one is the next to undo.
    editor.undo();
    assert!(editor.layout().texts.is_empty());
    assert_eq!(editor.layout().clips.len(), 2);
}
