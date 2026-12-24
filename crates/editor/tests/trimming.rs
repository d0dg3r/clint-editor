//! Trimming clips at their edges and splitting them.

mod common;

use editor::{ClipId, Edge, Edit, EditError, Editor, Item, Size};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SMALL: Size = Size {
    width: 64,
    height: 36,
};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Every picture of the video has its own grey, so a neighbouring picture is noticed.
fn grey(frame: u32) -> u8 {
    u8::try_from(16 + frame * 3).unwrap()
}

/// Two seconds of counting greys.
fn counting(dir: &Path) -> PathBuf {
    let file = dir.join("counting.mp4");
    common::video(&file, (64, 36), 60, common::H264, |frame, _, _| {
        [grey(frame); 3]
    });
    file
}

fn added(editor: &mut Editor, edit: Edit) -> ClipId {
    let Some(Item::Clip(id)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    id
}

/// The counting video, followed by one second of red.
fn film(test: &str) -> (Editor, ClipId, ClipId) {
    let dir = common::folder(test);
    let red = dir.join("red.mp4");
    common::video(&red, (64, 36), 30, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    let first = added(&mut editor, Edit::AddVideo(counting(&dir)));
    let second = added(&mut editor, Edit::AddVideo(red));
    (editor, first, second)
}

/// Each clip as (start, what is shown of its source) in milliseconds, and the film length.
fn track(editor: &Editor) -> (Vec<(u128, u128, u128)>, u128) {
    let layout = editor.layout();
    let clips = layout
        .clips
        .iter()
        .map(|clip| {
            (
                clip.start.as_millis(),
                clip.content.start.as_millis(),
                clip.content.end.as_millis(),
            )
        })
        .collect();
    (clips, layout.length.as_millis())
}

/// Which picture of the counting video the film shows at a film time.
#[track_caller]
fn assert_frame(editor: &mut Editor, time: Duration, frame: u32) {
    let picture = editor.picture_at(time, SMALL).unwrap();
    let found = common::colour_at(&picture, 32, 18)[0];
    assert!(
        found.abs_diff(grey(frame)) <= 1,
        "at {time:?} the grey is {found}, expected {} of frame {frame}",
        grey(frame)
    );
}

fn trim(clip: ClipId, edge: Edge, to: Duration) -> Edit {
    Edit::Trim { clip, edge, to }
}

#[test]
fn trimming_the_start_drops_the_beginning_and_the_next_clip_closes_up() {
    let (mut editor, first, _) = film("trim_start");

    editor.apply(trim(first, Edge::Start, ms(500))).unwrap();

    assert_eq!(
        track(&editor),
        (vec![(0, 500, 2000), (1500, 0, 1000)], 2500)
    );
    assert_frame(&mut editor, Duration::ZERO, 15);
    assert_frame(&mut editor, ms(1000), 45);
}

#[test]
fn trimming_the_end_drops_the_rest_and_the_next_clip_closes_up() {
    let (mut editor, first, _) = film("trim_end");

    editor.apply(trim(first, Edge::End, ms(800))).unwrap();

    assert_eq!(track(&editor), (vec![(0, 0, 800), (800, 0, 1000)], 1800));
    // The last moment of the clip shows its last picture, the next moment the next clip.
    let last = editor.layout().clips[0].last_moment();
    assert_frame(&mut editor, last, 23);
    let next = editor.picture_at(ms(800), SMALL).unwrap();
    common::assert_colour(&next, 32, 18, common::RED);
}

#[test]
fn trimmed_parts_can_be_brought_back_and_trimming_is_undone() {
    let (mut editor, first, _) = film("trim_back");
    let whole = track(&editor);
    editor.apply(trim(first, Edge::Start, ms(500))).unwrap();
    editor.apply(trim(first, Edge::End, ms(1500))).unwrap();
    let trimmed = track(&editor);
    assert_eq!(trimmed, (vec![(0, 500, 1500), (1000, 0, 1000)], 2000));

    editor
        .apply(trim(first, Edge::Start, Duration::ZERO))
        .unwrap();
    editor.apply(trim(first, Edge::End, ms(2000))).unwrap();
    assert_eq!(track(&editor), whole);

    editor.undo();
    editor.undo();
    assert_eq!(track(&editor), trimmed);
    assert_frame(&mut editor, Duration::ZERO, 15);
    editor.redo();
    editor.redo();
    assert_eq!(track(&editor), whole);
}

#[test]
fn a_clip_cannot_be_trimmed_beyond_its_source_or_down_to_nothing() {
    let (mut editor, first, _) = film("trim_limits");

    editor.apply(trim(first, Edge::End, ms(9000))).unwrap();
    assert_eq!(track(&editor).0[0], (0, 0, 2000));

    editor.apply(trim(first, Edge::Start, ms(9000))).unwrap();
    assert_eq!(track(&editor).0[0], (0, 1800, 2000));

    editor
        .apply(trim(first, Edge::Start, Duration::ZERO))
        .unwrap();
    editor
        .apply(trim(first, Edge::End, Duration::ZERO))
        .unwrap();
    assert_eq!(track(&editor), (vec![(0, 0, 200), (200, 0, 1000)], 1200));
}

#[test]
fn a_clip_that_is_no_longer_there_cannot_be_trimmed() {
    let (mut editor, first, _) = film("trim_gone");
    editor.apply(Edit::Delete(Item::Clip(first))).unwrap();

    let result = editor.apply(trim(first, Edge::End, ms(500)));

    assert_eq!(result, Err(EditError::Gone));
}

#[test]
fn splitting_makes_two_clips_that_show_what_the_one_showed() {
    let (mut editor, first, second) = film("split");
    editor.apply(trim(first, Edge::Start, ms(500))).unwrap();
    let before = track(&editor);

    let right = added(&mut editor, Edit::Split { at: ms(700) });

    assert_eq!(
        track(&editor),
        (
            vec![(0, 500, 1200), (700, 1200, 2000), (1500, 0, 1000)],
            2500
        )
    );
    let ids: Vec<ClipId> = editor.layout().clips.iter().map(|clip| clip.id).collect();
    assert_eq!(ids, [first, right, second]);
    assert_frame(&mut editor, Duration::ZERO, 15);
    assert_frame(&mut editor, ms(700), 36);
    assert_frame(&mut editor, ms(1000), 45);

    editor.undo();
    assert_eq!(track(&editor), before);
    assert_frame(&mut editor, ms(1000), 45);
    editor.redo();
    assert_eq!(track(&editor).0.len(), 3);
}

#[test]
fn where_there_is_no_room_nothing_is_split() {
    let (mut editor, _, _) = film("split_no_room");
    let before = track(&editor);

    // Too close to either edge, at a cut, at the end and past it.
    for time in [0, 100, 1900, 2000, 2150, 2900, 3000, 9000] {
        let result = editor.apply(Edit::Split { at: ms(time) });
        assert_eq!(result, Err(EditError::NoRoomToSplit), "at {time} ms");
    }

    assert_eq!(track(&editor), before);
    let empty = Editor::new()
        .unwrap()
        .apply(Edit::Split { at: Duration::ZERO });
    assert_eq!(empty, Err(EditError::NoRoomToSplit));
}

#[test]
fn a_point_in_a_clip_is_found_in_film_time_and_back() {
    let (mut editor, _, second) = film("conversion");
    editor.apply(trim(second, Edge::Start, ms(250))).unwrap();
    let layout = editor.layout();
    let clip = &layout.clips[1];

    assert_eq!(clip.film_time(ms(250)), ms(2000));
    assert_eq!(clip.film_time(ms(600)), ms(2350));
    assert_eq!(clip.content_at(ms(2350)), ms(600));
    // What is trimmed away counts as the clip's new start.
    assert_eq!(clip.film_time(ms(100)), ms(2000));
    assert_eq!(clip.film_time(ms(1000)), ms(2000));
}

#[test]
fn a_reopened_project_keeps_trims_and_splits() {
    let (mut editor, first, _) = film("trim_saved");
    let project = common::folder("trim_saved_project").join("film.clint");
    editor.apply(trim(first, Edge::End, ms(1500))).unwrap();
    editor.apply(Edit::Split { at: ms(500) }).unwrap();
    editor.save_as(&project).unwrap();
    let saved = track(&editor);

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(track(&reopened), saved);
    assert_frame(&mut reopened, ms(500), 15);
}
