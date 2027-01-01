//! A spoken comment is a sound pinned to the clip under the playhead (ADR 0006).

mod common;

use common::{ms, started, two_cards};
use editor::{CHANNELS, ClipId, Edge, Edit, EditError, Editor, Item, SoundId, TitleCard};
use std::path::{Path, PathBuf};

/// A tone of `seconds`.
fn tone(path: PathBuf, seconds: u32) -> PathBuf {
    // A tone that comes and goes like syllables, which stands out as speech does.
    let source =
        format!("aevalsrc='0.5*sin(2*PI*500*t)*(0.55+0.45*sin(2*PI*4*t))':s=48000:d={seconds}");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", &source, "-c:a", "pcm_s16le", "-y"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg failed for {path:?}");
    path
}

fn with_whisper(editor: &mut Editor, beside: &Path) {
    let model = beside.with_file_name("ggml-base.bin");
    std::fs::write(&model, b"stand-in model").unwrap();
    let stand_in = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/whisper-stretches.sh");
    editor.use_whisper(stand_in);
    editor.use_whisper_model(model);
}

fn comment(editor: &mut Editor, path: &Path, at: u64) -> SoundId {
    with_whisper(editor, path);
    let edit = Edit::AddComment {
        path: path.to_owned(),
        at: ms(at),
    };
    let Some(Item::Sound(id)) = editor.apply(edit).unwrap() else {
        panic!("no comment sound was added");
    };
    id
}

/// Each sound as (the clip it is pinned to, where it starts in milliseconds).
fn placed(editor: &Editor) -> Vec<(Option<ClipId>, u128)> {
    editor
        .layout()
        .sounds
        .iter()
        .map(|s| (s.clip, s.start.as_millis()))
        .collect()
}

#[test]
fn a_comment_is_a_sound_pinned_to_the_clip_under_the_playhead() {
    let dir = common::folder("comment_pin");
    let (mut editor, _, second) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);

    comment(&mut editor, &file, 4000);

    assert_eq!(placed(&editor), [(Some(second), 4000)]);
}

#[test]
fn a_comment_without_a_clip_is_refused_and_the_film_stays_empty() {
    let dir = common::folder("comment_no_clip");
    let mut editor = Editor::new().unwrap();
    let file = tone(dir.join("spoken.wav"), 1);

    let edit = Edit::AddComment {
        path: file,
        at: ms(0),
    };
    assert_eq!(editor.apply(edit), Err(EditError::NoClip));
    assert!(editor.layout().clips.is_empty());
    assert!(editor.layout().sounds.is_empty());
}

#[test]
fn a_comment_past_the_end_of_the_film_is_refused() {
    let dir = common::folder("comment_past_end");
    let (mut editor, _, _) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);

    let edit = Edit::AddComment {
        path: file,
        at: ms(6000),
    };
    assert_eq!(editor.apply(edit), Err(EditError::NoClip));
    assert!(editor.layout().sounds.is_empty());
    assert_eq!(editor.layout().clips.len(), 2);
}

#[test]
fn a_silent_comment_adds_nothing() {
    let dir = common::folder("comment_silent");
    let (mut editor, _, _) = two_cards();
    let file = dir.join("silent.wav");
    let status = common::tool("ffmpeg")
        .args([
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "1",
            "-c:a",
            "pcm_s16le",
            "-y",
        ])
        .arg(&file)
        .status()
        .unwrap();
    assert!(status.success());

    let edit = Edit::AddComment {
        path: file,
        at: ms(1000),
    };
    assert_eq!(editor.apply(edit), Err(EditError::Silent));
    assert!(editor.layout().sounds.is_empty());
}

#[test]
fn an_added_sound_file_stays_unpinned() {
    let dir = common::folder("comment_ordinary");
    let (mut editor, _, _) = two_cards();
    let file = tone(dir.join("voice-over.wav"), 1);

    editor
        .apply(Edit::AddSound {
            path: file,
            at: ms(1000),
        })
        .unwrap();

    assert_eq!(placed(&editor), [(None, 1000)]);
}

/// An agent sets a comment from a sound file. The editor never opens a microphone.
#[test]
fn a_comment_set_from_a_sound_file_is_pinned_like_a_recorded_comment() {
    let dir = common::folder("comment_from_file");
    let (mut editor, _, second) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);

    comment(&mut editor, &file, 4000);

    assert_eq!(placed(&editor), [(Some(second), 4000)]);
    assert!(editor.layout().sounds[0].comment);
}

/// An ordinary sound from a file stays at its film time, as when a person adds it.
#[test]
fn an_ordinary_sound_set_from_a_file_stays_unpinned() {
    let dir = common::folder("comment_ordinary_file");
    let (mut editor, _, _) = two_cards();
    let file = tone(dir.join("music.wav"), 1);

    editor
        .apply(Edit::AddSound {
            path: file,
            at: ms(1000),
        })
        .unwrap();

    assert_eq!(placed(&editor), [(None, 1000)]);
    assert!(!editor.layout().sounds[0].comment);
}

#[test]
fn unpinning_a_comment_keeps_its_film_time() {
    let dir = common::folder("comment_unpin");
    let (mut editor, _, second) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);
    let id = comment(&mut editor, &file, 4000);

    editor
        .apply(Edit::PinSound {
            sound: id,
            pinned: false,
        })
        .unwrap();

    assert_eq!(placed(&editor), [(None, 4000)]);
    assert_eq!(second, editor.layout().clips[1].id);
}

#[test]
fn undo_takes_the_comment_sound_away() {
    let dir = common::folder("comment_undo");
    let (mut editor, _, _) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 1000);

    assert!(editor.undo());
    assert!(editor.layout().sounds.is_empty());
    assert!(editor.redo());
    assert_eq!(editor.layout().sounds.len(), 1);
}

#[test]
fn a_comment_and_its_pin_are_kept_when_the_project_is_opened() {
    let dir = common::folder("comment_saved");
    let (mut editor, _, second) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 4000);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(placed(&reopened), [(Some(second), 4000)]);
}

#[test]
fn a_comment_is_heard_in_the_film() {
    let dir = common::folder("comment_heard");
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::InsertTitleCard {
            playhead: ms(0),
            card: TitleCard::default(),
        })
        .unwrap();
    let file = dir.join("spoken.wav");
    let source = "0.5*sin(2*PI*500*t)|0.5*sin(2*PI*500*t)";
    let status = common::tool("ffmpeg")
        .args([
            "-f",
            "lavfi",
            "-i",
            &format!("aevalsrc='{source}':s=48000:d=1"),
        ])
        .args(["-c:a", "pcm_s16le", "-y"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(status.success());
    comment(&mut editor, &file, 0);

    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    assert!(common::sound::peak(&samples) > 0.4);
}

#[test]
fn a_comment_moves_with_its_clip() {
    let dir = common::folder("comment_move");
    let (mut editor, first, second) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 4000);

    editor
        .apply(Edit::MoveClips {
            clips: vec![second],
            to: 0,
        })
        .unwrap();

    assert_eq!(placed(&editor), [(Some(second), 1000)]);
    assert_eq!(first, editor.layout().clips[1].id);
}

#[test]
fn splitting_sends_a_comment_to_the_half_with_its_point() {
    let dir = common::folder("comment_split");
    let (mut editor, _, _) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 2000);

    let second = common::added(&mut editor, Edit::Split { at: ms(1000) });
    assert_eq!(placed(&editor), [(Some(second), 2000)]);
}

#[test]
fn trimming_keeps_a_comment_on_its_picture() {
    let dir = common::folder("comment_trim");
    let mut editor = Editor::new().unwrap();
    let file = dir.join("red.mp4");
    common::video(&file, (64, 36), 90, common::H264, |_, _, _| common::RED);
    let video = common::added(&mut editor, Edit::AddMedia(file));
    let spoken = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &spoken, 1500);

    editor
        .apply(Edit::Trim {
            clip: video,
            edge: Edge::Start,
            to: ms(1000),
        })
        .unwrap();
    assert_eq!(placed(&editor), [(Some(video), 500)]);

    editor
        .apply(Edit::Trim {
            clip: video,
            edge: Edge::Start,
            to: ms(2000),
        })
        .unwrap();
    assert_eq!(placed(&editor), [(Some(video), 0)]);
}

#[test]
fn a_comment_is_deleted_with_its_clip() {
    let dir = common::folder("comment_delete");
    let (mut editor, _, second) = two_cards();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 4000);

    editor
        .apply(Edit::Delete(vec![Item::Clip(second)]))
        .unwrap();
    assert!(editor.layout().sounds.is_empty());
}

#[test]
fn a_draft_keeps_the_recording_in_the_data_folder() {
    let dir = common::folder("comment_draft");
    let data = dir.join("data");
    let mut editor = started(&data);
    editor
        .apply(Edit::InsertTitleCard {
            playhead: ms(0),
            card: TitleCard::default(),
        })
        .unwrap();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 0);

    let source = editor.layout().sounds[0].source.clone();
    assert!(
        source.starts_with(&data),
        "draft recording {source:?} is not in {data:?}"
    );
    assert!(source.is_file());
}

#[test]
fn a_named_project_keeps_the_recording_beside_the_project_file() {
    let dir = common::folder("comment_named");
    let data = dir.join("data");
    let named = dir.join("holiday").join("Holiday.clint");
    let mut editor = started(&data);
    editor
        .apply(Edit::InsertTitleCard {
            playhead: ms(0),
            card: TitleCard::default(),
        })
        .unwrap();
    editor.save_as(&named).unwrap();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 0);

    let source = editor.layout().sounds[0].source.clone();
    let beside = named.parent().unwrap();
    assert!(
        source.starts_with(beside),
        "named recording {source:?} is not beside {beside:?}"
    );
    assert!(source.is_file());
}

#[test]
fn naming_a_draft_keeps_the_recording_reachable() {
    let dir = common::folder("comment_naming");
    let data = dir.join("data");
    let named = dir.join("holiday").join("Holiday.clint");
    let mut editor = started(&data);
    editor
        .apply(Edit::InsertTitleCard {
            playhead: ms(0),
            card: TitleCard::default(),
        })
        .unwrap();
    let file = tone(dir.join("spoken.wav"), 1);
    comment(&mut editor, &file, 0);

    editor.save_as(&named).unwrap();

    let source = editor.layout().sounds[0].source.clone();
    assert!(source.is_file(), "{source:?} is missing after naming");
    assert!(source.starts_with(named.parent().unwrap()));
    drop(editor);

    let mut editor = Editor::new().unwrap();
    editor.open(&named).unwrap();
    assert!(editor.layout().sounds[0].source.is_file());
    assert!(editor.layout().sounds[0].clip.is_some());
}
