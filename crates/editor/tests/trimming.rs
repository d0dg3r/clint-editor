//! Trimming clips at their edges and splitting them.

mod common;

use common::sound::{add_sound, zero_crossing_pitch};
use editor::{CHANNELS, ClipId, Edge, Edit, EditError, Editor, Item, SAMPLE_RATE, Size};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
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

/// Two seconds of counting greys, with a key frame only every 1.5 seconds, and a tone that
/// changes from 400 to 1000 hertz after one second.
fn counting_with_tones(dir: &Path) -> PathBuf {
    let silent = dir.join("silent.mp4");
    let codec = [common::H264, &["-g", "45"]].concat();
    common::video(&silent, (64, 36), 60, &codec, |frame, _, _| {
        [grey(frame); 3]
    });
    let file = dir.join("tones.mp4");
    let tones = "0.5*sin(2*PI*(400+600*gte(t,1))*t)";
    add_sound(
        &silent,
        &file,
        2,
        tones,
        SAMPLE_RATE,
        &["-c:a", "pcm_s16le"],
    );
    file
}

/// The pitch of the left channel in the 100 ms from `start` on.
fn pitch(film: &editor::Film, start: Duration) -> u32 {
    let mut samples = vec![0.0; SAMPLE_RATE as usize / 10 * CHANNELS];
    let from = start.as_millis() as u64 * u64::from(SAMPLE_RATE) / 1000;
    film.sound().read(from, &mut samples).unwrap();
    let left: Vec<f32> = samples.into_iter().step_by(CHANNELS).collect();
    zero_crossing_pitch(&left)
}

#[track_caller]
fn assert_pitch(film: &editor::Film, start: u64, expected: u32) {
    let found = pitch(film, ms(start));
    assert!(
        found.abs_diff(expected) <= 10,
        "at {start} ms the pitch is {found}, expected {expected}"
    );
}

#[track_caller]
fn assert_grey(picture: &editor::Picture, frame: u32) {
    let found = common::colour_at(picture, 32, 18)[0];
    assert!(
        found.abs_diff(grey(frame)) <= 1,
        "the grey is {found}, expected {} of frame {frame}",
        grey(frame)
    );
}

#[test]
fn the_films_pictures_and_sound_begin_and_end_at_the_trimmed_edges() {
    let dir = common::folder("trimmed_film");
    let file = counting_with_tones(&dir);
    let mut editor = Editor::new().unwrap();
    let first = added(&mut editor, Edit::AddVideo(file.clone()));
    added(&mut editor, Edit::AddVideo(file));

    editor.apply(trim(first, Edge::Start, ms(1200))).unwrap();
    editor.apply(trim(first, Edge::End, ms(1700))).unwrap();
    let film = editor.film();

    let mut pictures = film.pictures(SMALL);
    assert_grey(&pictures.frame(0).unwrap(), 36);
    assert_grey(&pictures.frame(14).unwrap(), 50);
    assert_grey(&pictures.frame(15).unwrap(), 0);
    // While the playhead is dragged, a key picture stands in, but never one that is
    // trimmed away: the key frame before 1.3 s is at the start of the source.
    assert_grey(&pictures.key_frame_at(ms(100)).unwrap(), 39);
    // The first clip is heard from the second tone on, the next one from its beginning.
    assert_pitch(&film, 0, 1000);
    assert_pitch(&film, 400, 1000);
    assert_pitch(&film, 500, 400);
}

#[test]
fn splitting_changes_nothing_of_what_the_film_shows_and_plays() {
    let dir = common::folder("split_film");
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::AddVideo(counting_with_tones(&dir)))
        .unwrap();
    let whole = editor.film();

    editor.apply(Edit::Split { at: ms(700) }).unwrap();
    let split = editor.film();

    let (mut before, mut after) = (whole.pictures(SMALL), split.pictures(SMALL));
    for frame in [0, 20, 21, 22, 59] {
        assert_eq!(
            before.frame(frame).unwrap().bgra,
            after.frame(frame).unwrap().bgra,
            "picture {frame}"
        );
    }
    let sound = |film: &editor::Film| {
        let mut samples = vec![0.0; 2 * SAMPLE_RATE as usize * CHANNELS];
        film.sound().read(0, &mut samples).unwrap();
        samples
    };
    assert!(sound(&whole) == sound(&split), "the sound differs");
}

#[test]
fn a_trimmed_film_is_exported_as_it_is_shown() {
    let dir = common::folder("trimmed_export");
    let mut editor = Editor::new().unwrap();
    let id = added(&mut editor, Edit::AddVideo(counting_with_tones(&dir)));
    editor.apply(trim(id, Edge::Start, ms(1200))).unwrap();
    let target = dir.join("film.mp4");

    let ffmpeg = Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    editor
        .export(&target)
        .with_ffmpeg(ffmpeg)
        .run(&AtomicBool::new(false), |_| {})
        .unwrap();

    let mut exported = Editor::new().unwrap();
    exported.apply(Edit::AddVideo(target)).unwrap();
    let film = exported.film();
    assert_eq!(film.frames(), 24);
    assert_grey(&film.pictures(SMALL).frame(0).unwrap(), 36);
    assert_pitch(&film, 100, 1000);
}
