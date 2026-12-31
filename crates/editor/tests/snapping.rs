//! The film times that something being dragged snaps to.

mod common;

use common::{added, ms, two_cards};
use editor::{
    ClipId, Edge, Edit, Editor, Item, SoundId, Speed, Text, TextId, Transition, TransitionKind,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A tone of one second.
fn tone(dir: &Path) -> PathBuf {
    let path = dir.join("tone.wav");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "sine=frequency=500:duration=1"])
        .args(["-c:a", "pcm_s16le", "-y"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg failed");
    path
}

fn sound(editor: &mut Editor, path: PathBuf, at: Duration) -> SoundId {
    let Some(Item::Sound(id)) = editor.apply(Edit::AddSound { path, at }).unwrap() else {
        panic!("no sound was added");
    };
    id
}

fn text(editor: &mut Editor, at: Duration) -> TextId {
    let edit = Edit::AddText {
        at,
        text: Text {
            words: "Hello".into(),
            length: ms(500),
            ..Text::default()
        },
    };
    let Some(Item::Text(id)) = editor.apply(edit).unwrap() else {
        panic!("no text was added");
    };
    id
}

fn offered(editor: &Editor, dragged: Option<Item>, playhead: Option<Duration>) -> Vec<u128> {
    let times = editor.layout().snap_times(dragged, playhead);
    times.iter().map(Duration::as_millis).collect()
}

#[test]
fn the_starts_and_ends_of_clips_are_offered() {
    let (mut editor, first, _) = two_cards();
    assert_eq!(offered(&editor, None, None), [0, 3000, 6000]);

    let transition = Some(Transition {
        kind: TransitionKind::Fade,
        length: ms(1000),
    });
    let edit = Edit::SetTransition {
        clip: first,
        transition,
    };
    editor.apply(edit).unwrap();

    // Where the second is first seen, and where the first is gone.
    assert_eq!(offered(&editor, None, None), [0, 2000, 3000, 5000]);
}

#[test]
fn the_playhead_and_the_ends_of_what_lies_over_the_film_are_offered() {
    let dir = common::folder("snap_neighbours");
    let (mut editor, _, _) = two_cards();
    text(&mut editor, ms(500));
    let photo = dir.join("logo.jpg");
    common::photo(&photo, (32, 32), |_, _| common::RED);
    let edit = Edit::AddOverlay {
        path: photo,
        at: ms(1200),
    };
    editor.apply(edit).unwrap();
    sound(&mut editor, tone(&dir), ms(4100));

    assert_eq!(
        offered(&editor, None, Some(ms(2500))),
        [0, 500, 1000, 1200, 2500, 3000, 4100, 5100, 5200, 6000]
    );
}

#[test]
fn what_is_dragged_offers_no_times_of_its_own() {
    let dir = common::folder("snap_own");
    let (mut editor, _, _) = two_cards();
    let text_id = text(&mut editor, ms(500));
    let sound_id = sound(&mut editor, tone(&dir), ms(4100));

    let without_text = offered(&editor, Some(Item::Text(text_id)), None);
    assert_eq!(without_text, [0, 3000, 4100, 5100, 6000]);
    let without_sound = offered(&editor, Some(Item::Sound(sound_id)), None);
    assert_eq!(without_sound, [0, 500, 1000, 3000, 6000]);
}

/// Two seconds of video played one and a half times as fast, so that the card behind it
/// starts between two microseconds.
fn sped_video_and_card(dir: &Path) -> (Editor, ClipId, ClipId) {
    let file = dir.join("red.mp4");
    common::video(&file, (64, 36), 60, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    let video = added(&mut editor, Edit::AddMedia(file));
    let edit = Edit::InsertTitleCard {
        playhead: ms(1000),
        card: Default::default(),
    };
    let card = added(&mut editor, edit);
    let edit = Edit::SetSpeed {
        clip: video,
        speed: Speed::OneAndHalf,
    };
    editor.apply(edit).unwrap();
    (editor, video, card)
}

/// Where the card starts, as it is offered.
fn card_start(editor: &Editor) -> Duration {
    let start = editor.layout().clips[1].start;
    let times = editor.layout().snap_times(None, None);
    assert!(times.contains(&start), "{start:?} is not in {times:?}");
    start
}

#[test]
fn a_pinned_sound_moved_to_the_start_of_a_clip_belongs_to_it() {
    let dir = common::folder("snap_pinned_sound");
    let (mut editor, _, card) = sped_video_and_card(&dir);
    let id = sound(&mut editor, tone(&dir), ms(200));
    let pin = Edit::PinSound {
        sound: id,
        pinned: true,
    };
    editor.apply(pin).unwrap();

    let to = card_start(&editor);
    editor.apply(Edit::MoveSound { sound: id, to }).unwrap();

    assert_eq!(editor.layout().sounds[0].clip, Some(card));
}

#[test]
fn a_free_sound_moved_to_the_start_of_a_clip_is_pinned_to_it() {
    let dir = common::folder("snap_free_sound");
    let (mut editor, _, card) = sped_video_and_card(&dir);
    let id = sound(&mut editor, tone(&dir), ms(200));

    let to = card_start(&editor);
    editor.apply(Edit::MoveSound { sound: id, to }).unwrap();
    let pin = Edit::PinSound {
        sound: id,
        pinned: true,
    };
    editor.apply(pin).unwrap();

    assert_eq!(editor.layout().sounds[0].clip, Some(card));
}

#[test]
fn a_sound_trimmed_to_the_start_of_a_clip_belongs_to_it() {
    let dir = common::folder("snap_trimmed_sound");
    let (mut editor, _, card) = sped_video_and_card(&dir);
    let id = sound(&mut editor, tone(&dir), ms(1000));
    let pin = Edit::PinSound {
        sound: id,
        pinned: true,
    };
    editor.apply(pin).unwrap();

    // The start of the sound follows the point of its source that is trimmed to.
    let start = editor.layout().sounds[0].start;
    let to = card_start(&editor) - start;
    let edit = Edit::TrimSound {
        sound: id,
        edge: Edge::Start,
        to,
    };
    editor.apply(edit).unwrap();

    assert_eq!(editor.layout().sounds[0].clip, Some(card));
}

#[test]
fn a_text_or_overlay_moved_to_the_start_of_a_clip_belongs_to_it() {
    let dir = common::folder("snap_text");
    let (mut editor, _, card) = sped_video_and_card(&dir);
    let id = text(&mut editor, ms(200));
    let photo = dir.join("logo.jpg");
    common::photo(&photo, (32, 32), |_, _| common::RED);
    let edit = Edit::AddOverlay {
        path: photo,
        at: ms(200),
    };
    let Some(Item::Overlay(overlay)) = editor.apply(edit).unwrap() else {
        panic!("no overlay was added");
    };

    let to = card_start(&editor);
    editor.apply(Edit::MoveText { text: id, to }).unwrap();
    editor.apply(Edit::MoveOverlay { overlay, to }).unwrap();

    let layout = editor.layout();
    assert_eq!((layout.texts[0].clip, layout.texts[0].start), (card, to));
    assert_eq!(layout.overlays[0].clip, card);
}

#[test]
fn a_sound_added_or_pasted_at_the_start_of_a_clip_belongs_to_it() {
    let dir = common::folder("snap_added_sound");
    let (mut editor, _, card) = sped_video_and_card(&dir);
    // Where a playhead that snapped there stands.
    let at = card_start(&editor);
    let added = sound(&mut editor, tone(&dir), at);
    assert!(editor.copy(&[Item::Sound(added)]));
    let Some(Item::Sound(pasted)) = editor.apply(Edit::Paste { at }).unwrap() else {
        panic!("no sound was pasted");
    };

    for id in [added, pasted] {
        let pin = Edit::PinSound {
            sound: id,
            pinned: true,
        };
        editor.apply(pin).unwrap();
        assert_eq!(editor.layout().sound(id).unwrap().clip, Some(card));
    }
}
