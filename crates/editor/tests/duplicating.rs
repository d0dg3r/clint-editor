//! A clip is duplicated with everything attached to it, and nothing ties the two together
//! afterwards.

mod common;

use common::{added, ms, two_cards};
use editor::{
    Adjustments, ClipId, Edge, Edit, EditError, Editor, Effect, Item, Layout, Levels, PlacedSound,
    SoundId, Speed, Text, Transition,
};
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

fn duplicate(editor: &mut Editor, clip: ClipId) -> ClipId {
    added(editor, Edit::Duplicate { clips: vec![clip] })
}

fn order(editor: &Editor) -> Vec<ClipId> {
    editor.layout().clips.iter().map(|clip| clip.id).collect()
}

fn write(editor: &mut Editor, at: u64, words: &str) {
    let text = Text {
        words: words.into(),
        ..Text::default()
    };
    editor.apply(Edit::AddText { at: ms(at), text }).unwrap();
}

fn sound(editor: &mut Editor, edit: Edit) -> SoundId {
    let Some(Item::Sound(id)) = editor.apply(edit).unwrap() else {
        panic!("no sound was added");
    };
    id
}

/// What is written on a clip, with the start of each text in milliseconds of film time.
fn written(layout: &Layout, clip: ClipId) -> Vec<(String, u128)> {
    (layout.texts.iter())
        .filter(|text| text.clip == clip)
        .map(|text| (text.text.words.clone(), text.start.as_millis()))
        .collect()
}

fn pinned(layout: &Layout, clip: ClipId) -> Vec<PlacedSound> {
    (layout.sounds.iter())
        .filter(|sound| sound.clip == Some(clip))
        .cloned()
        .collect()
}

/// The first of two cards with a text, an overlay and a pinned sound one second into it.
fn furnished(dir: &Path) -> (Editor, ClipId, ClipId) {
    let (mut editor, first, second) = two_cards();
    write(&mut editor, 1000, "Hello");
    let photo = dir.join("logo.jpg");
    common::photo(&photo, (32, 32), |_, _| common::RED);
    let overlay = Edit::AddOverlay {
        path: photo,
        at: ms(1000),
    };
    editor.apply(overlay).unwrap();
    let path = tone(dir.join("tone.wav"), 1);
    let id = sound(&mut editor, Edit::AddSound { path, at: ms(1000) });
    editor
        .apply(Edit::PinSound {
            sound: id,
            pinned: true,
        })
        .unwrap();
    (editor, first, second)
}

#[test]
fn a_copy_stands_directly_behind_its_clip() {
    let (mut editor, first, second) = two_cards();

    let copy = duplicate(&mut editor, first);

    assert_eq!(order(&editor), [first, copy, second]);
    assert_eq!(editor.layout().length, ms(9000));
}

#[test]
fn a_copy_has_the_settings_of_its_clip() {
    let dir = common::folder("duplicate_settings");
    let file = dir.join("red.mp4");
    common::video(&file, (64, 36), 90, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(file));
    let levels = Levels {
        volume: 40,
        fade_in: ms(100),
        fade_out: ms(200),
        even: true,
        ..Levels::default()
    };
    for edit in [
        Edit::Trim {
            clip,
            edge: Edge::Start,
            to: ms(1000),
        },
        Edit::SetSpeed {
            clip,
            speed: Speed::Half,
        },
        Edit::SetLevels {
            item: Item::Clip(clip),
            levels,
        },
        Edit::SetEffect {
            clip,
            effect: Some(Effect::Sepia),
        },
        Edit::SetAdjustments {
            clip,
            adjustments: Adjustments {
                brightness: 20,
                ..Adjustments::default()
            },
        },
        Edit::Rotate { clip },
    ] {
        editor.apply(edit).unwrap();
    }
    let original = editor.layout().clips[0].clone();

    let copy = duplicate(&mut editor, clip);

    let mut expected = original.clone();
    (expected.id, expected.start) = (copy, original.end());
    assert_eq!(editor.layout().clips, [original, expected]);
}

#[test]
fn what_is_attached_to_a_clip_is_copied_with_it() {
    let dir = common::folder("duplicate_attached");
    let (mut editor, first, second) = furnished(&dir);
    write(&mut editor, 4000, "Next");

    let copy = duplicate(&mut editor, first);

    let layout = editor.layout();
    assert_eq!(written(&layout, first), [("Hello".into(), 1000)]);
    assert_eq!(written(&layout, copy), [("Hello".into(), 4000)]);
    assert_eq!(written(&layout, second), [("Next".into(), 7000)]);
    assert_eq!(layout.anchored_to(first).len(), 3);
    assert_eq!(layout.anchored_to(copy).len(), 3);
    assert_eq!(layout.anchored_to(second).len(), 1);
    assert_eq!(pinned(&layout, copy)[0].start, ms(4000));
    let overlay = layout.overlays.iter().find(|o| o.clip == copy).unwrap();
    assert_eq!(overlay.start, ms(4000));
}

#[test]
fn a_sound_that_is_not_pinned_is_not_copied() {
    let dir = common::folder("duplicate_free_sound");
    let (mut editor, first, _) = two_cards();
    let path = tone(dir.join("music.wav"), 1);
    sound(&mut editor, Edit::AddSound { path, at: ms(1000) });

    duplicate(&mut editor, first);

    let layout = editor.layout();
    assert_eq!(layout.sounds.len(), 1);
    assert_eq!(layout.sounds[0].start, ms(1000));
}

#[test]
fn a_clip_and_its_copy_are_changed_and_deleted_apart() {
    let dir = common::folder("duplicate_apart");
    let (mut editor, first, second) = furnished(&dir);
    let copy = duplicate(&mut editor, first);
    let before = editor.layout();
    let text = before.texts.iter().find(|text| text.clip == copy).unwrap();

    let mut to = text.text.clone();
    to.words = "Changed".into();
    let id = text.id;
    editor.apply(Edit::SetText { text: id, to }).unwrap();
    let length = ms(5000);
    editor
        .apply(Edit::SetLength { clip: copy, length })
        .unwrap();
    let layout = editor.layout();
    assert_eq!(written(&layout, first), [("Hello".into(), 1000)]);
    assert_eq!(layout.clip(first).unwrap().length, ms(3000));

    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
    let layout = editor.layout();
    assert_eq!(order(&editor), [copy, second]);
    assert_eq!(written(&layout, copy), [("Changed".into(), 1000)]);
    assert_eq!(layout.anchored_to(copy).len(), 3);
}

#[test]
fn a_transition_stays_in_front_of_the_next_clip() {
    let (mut editor, first, second) = two_cards();
    let transition = Some(Transition::default());
    editor
        .apply(Edit::SetTransition {
            clip: first,
            transition,
        })
        .unwrap();

    let copy = duplicate(&mut editor, first);

    let layout = editor.layout();
    assert_eq!(layout.clip(first).unwrap().transition, None);
    assert_eq!(layout.clip(copy).unwrap().transition, transition);
    assert_eq!(layout.clip(second).unwrap().transition, None);
}

/// Overlays and texts keep their order: a copy lies behind whatever its original lies behind.
#[test]
fn copies_keep_the_order_of_what_lies_over_the_picture() {
    let (mut editor, first, _) = two_cards();
    write(&mut editor, 1000, "behind");
    write(&mut editor, 4000, "in front");

    duplicate(&mut editor, first);

    let layout = editor.layout();
    let words: Vec<_> = layout.texts.iter().map(|t| t.text.words.as_str()).collect();
    assert_eq!(words, ["behind", "behind", "in front"]);
}

#[test]
fn one_undo_removes_the_copy_with_everything_attached() {
    let dir = common::folder("duplicate_undo");
    let (mut editor, first, second) = furnished(&dir);
    duplicate(&mut editor, first);

    assert!(editor.undo());

    let layout = editor.layout();
    assert_eq!(order(&editor), [first, second]);
    assert_eq!(layout.texts.len(), 1);
    assert_eq!(layout.overlays.len(), 1);
    assert_eq!(layout.sounds.len(), 1);
}

#[test]
fn a_copy_is_kept_when_the_project_is_opened() {
    let dir = common::folder("duplicate_saved");
    let (mut editor, first, _) = furnished(&dir);
    let copy = duplicate(&mut editor, first);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(order(&reopened), order(&editor));
    assert_eq!(reopened.layout().anchored_to(copy).len(), 3);
}

#[test]
fn a_clip_that_is_gone_cannot_be_duplicated() {
    let (mut editor, first, second) = two_cards();
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();

    let refused = editor.apply(Edit::Duplicate { clips: vec![first] });

    assert_eq!(refused, Err(EditError::Gone));
    assert_eq!(order(&editor), [second]);
}

/// The stand-in for Whisper is a shell script.
#[cfg(unix)]
mod comments {
    use super::*;

    /// Two cards with a recognised comment on the first.
    fn commented(dir: &Path) -> (Editor, ClipId, SoundId) {
        let (mut editor, first, _) = two_cards();
        let model = dir.join("ggml-base.bin");
        std::fs::write(&model, b"stand-in model").unwrap();
        let program =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/whisper-stretches.sh");
        editor.use_whisper(program);
        editor.use_whisper_model(model);
        let path = tone(dir.join("spoken.wav"), 2);
        let id = sound(&mut editor, Edit::AddComment { path, at: ms(500) });
        editor.apply(Edit::RecogniseComment { sound: id }).unwrap();
        (editor, first, id)
    }

    #[test]
    fn recognising_a_copied_comment_changes_only_its_own_texts() {
        let dir = common::folder("duplicate_comment");
        let (mut editor, first, original) = commented(&dir);
        let copy = duplicate(&mut editor, first);
        let layout = editor.layout();
        let copied = pinned(&layout, copy)[0].clone();
        assert!(copied.comment);
        assert_ne!(copied.id, original);
        // Changed by hand on both, so that a new recognition shows.
        for text in &layout.texts {
            let mut to = text.text.clone();
            to.words = "by hand".into();
            editor.apply(Edit::SetText { text: text.id, to }).unwrap();
        }

        editor
            .apply(Edit::RecogniseComment { sound: copied.id })
            .unwrap();

        let layout = editor.layout();
        let hand = |at| ("by hand".to_owned(), at);
        assert_eq!(written(&layout, first), [hand(500), hand(1300)]);
        assert_eq!(
            written(&layout, copy),
            [("Hello".into(), 3500), ("there".into(), 4300)]
        );
    }

    /// The comment was let go of and stays the only one, so its new texts must not take the
    /// place of the copied ones.
    #[test]
    fn a_clip_copied_without_its_comment_gets_none_of_its_texts() {
        let dir = common::folder("duplicate_comment_unpinned");
        let (mut editor, first, original) = commented(&dir);
        editor
            .apply(Edit::PinSound {
                sound: original,
                pinned: false,
            })
            .unwrap();

        let copy = duplicate(&mut editor, first);

        let layout = editor.layout();
        assert_eq!(layout.sounds.len(), 1);
        let copies = layout.texts.iter().filter(|text| text.clip == copy);
        // They hang on the comment, which was not copied, and not on the clip.
        assert_eq!(copies.count(), 0);
        assert_eq!(layout.texts.len(), 2);
    }
}
