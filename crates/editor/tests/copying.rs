//! Clips, texts, overlays and sounds are copied and pasted, and nothing ties a pasted one to
//! what was copied.

mod common;

use common::{ms, two_cards};
use editor::{
    AspectRatio, ClipId, Edit, EditError, Editor, FrameRate, Item, Layout, Overlay, SoundId, Text,
    TextId, Transition,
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

fn copy(editor: &mut Editor, item: Item) {
    assert!(editor.copy(&[item]), "{item:?} was not copied");
}

fn paste(editor: &mut Editor, at: u64) -> Item {
    let pasted = editor.apply(Edit::Paste { at: ms(at) }).unwrap();
    pasted.expect("something was pasted")
}

fn order(editor: &Editor) -> Vec<ClipId> {
    editor.layout().clips.iter().map(|clip| clip.id).collect()
}

fn write(editor: &mut Editor, at: u64, words: &str) -> TextId {
    let text = Text {
        words: words.into(),
        ..Text::default()
    };
    let added = editor.apply(Edit::AddText { at: ms(at), text }).unwrap();
    let Some(Item::Text(id)) = added else {
        panic!("no text was added");
    };
    id
}

/// Every text with its start in milliseconds of film time.
fn texts(layout: &Layout) -> Vec<(String, u128)> {
    (layout.texts.iter())
        .map(|text| (text.text.words.clone(), text.start.as_millis()))
        .collect()
}

fn owned(words: &str, at: u128) -> (String, u128) {
    (words.to_owned(), at)
}

fn add_sound(editor: &mut Editor, dir: &Path, at: u64) -> SoundId {
    let path = tone(dir.join("tone.wav"), 1);
    let added = editor.apply(Edit::AddSound { path, at: ms(at) }).unwrap();
    let Some(Item::Sound(id)) = added else {
        panic!("no sound was added");
    };
    id
}

fn pin(editor: &mut Editor, sound: SoundId) {
    let pinned = true;
    editor.apply(Edit::PinSound { sound, pinned }).unwrap();
}

fn add_overlay(editor: &mut Editor, dir: &Path, at: u64) -> Item {
    let path = dir.join("logo.jpg");
    common::photo(&path, (32, 32), |_, _| common::RED);
    let added = editor.apply(Edit::AddOverlay { path, at: ms(at) });
    added.unwrap().expect("an overlay")
}

/// The first of two cards with a text, an overlay and a pinned sound one second into it.
fn furnished(dir: &Path) -> (Editor, ClipId, ClipId) {
    let (mut editor, first, second) = two_cards();
    write(&mut editor, 1000, "Hello");
    add_overlay(&mut editor, dir, 1000);
    let id = add_sound(&mut editor, dir, 1000);
    pin(&mut editor, id);
    (editor, first, second)
}

#[test]
fn a_text_is_pasted_at_the_playhead_with_an_anchor_of_its_own() {
    let (mut editor, first, second) = two_cards();
    let text = write(&mut editor, 1000, "Hello");

    copy(&mut editor, Item::Text(text));
    let pasted = paste(&mut editor, 4000);

    let layout = editor.layout();
    assert_eq!(texts(&layout), [owned("Hello", 1000), owned("Hello", 4000)]);
    assert_eq!(layout.anchored_to(first), [Item::Text(text)]);
    assert_eq!(layout.anchored_to(second), [pasted]);
}

#[test]
fn every_paste_gives_something_of_its_own() {
    let (mut editor, _, _) = two_cards();
    let text = write(&mut editor, 1000, "Hello");
    copy(&mut editor, Item::Text(text));

    let pasted = paste(&mut editor, 2000);
    paste(&mut editor, 4000);
    let Item::Text(pasted) = pasted else {
        panic!("not a text");
    };
    let mut to = editor.layout().text(pasted).unwrap().text.clone();
    to.words = "Changed".into();
    editor.apply(Edit::SetText { text: pasted, to }).unwrap();

    assert_eq!(
        texts(&editor.layout()),
        [
            owned("Hello", 1000),
            owned("Changed", 2000),
            owned("Hello", 4000)
        ]
    );
}

#[test]
fn what_was_copied_stays_as_it_was_when_the_original_is_changed_or_deleted() {
    let (mut editor, first, _) = two_cards();
    let text = write(&mut editor, 1000, "Hello");
    copy(&mut editor, Item::Text(text));
    let mut to = editor.layout().text(text).unwrap().text.clone();
    to.words = "Changed".into();
    editor.apply(Edit::SetText { text, to }).unwrap();
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();

    paste(&mut editor, 1000);

    assert_eq!(texts(&editor.layout()), [owned("Hello", 1000)]);
}

#[test]
fn an_overlay_is_pasted_with_its_settings() {
    let dir = common::folder("copy_overlay");
    let (mut editor, _, second) = two_cards();
    let Item::Overlay(original) = add_overlay(&mut editor, &dir, 1000) else {
        panic!("not an overlay");
    };
    let to = Overlay {
        opacity: 40,
        ..editor.layout().overlay(original).unwrap().settings.clone()
    };
    editor
        .apply(Edit::SetOverlay {
            overlay: original,
            to: to.clone(),
        })
        .unwrap();

    copy(&mut editor, Item::Overlay(original));
    let Item::Overlay(pasted) = paste(&mut editor, 4000) else {
        panic!("not an overlay");
    };

    let layout = editor.layout();
    let pasted = layout.overlay(pasted).unwrap();
    assert_eq!((pasted.start, pasted.clip), (ms(4000), second));
    assert_eq!(pasted.settings, to);
    assert_eq!(layout.overlay(original).unwrap().start, ms(1000));
}

#[test]
fn a_sound_is_pasted_at_the_playhead_and_needs_no_clip() {
    let dir = common::folder("copy_sound");
    let mut editor = Editor::new().unwrap();
    let original = add_sound(&mut editor, &dir, 1000);

    copy(&mut editor, Item::Sound(original));
    let Item::Sound(pasted) = paste(&mut editor, 5000) else {
        panic!("not a sound");
    };

    let layout = editor.layout();
    let pasted = layout.sound(pasted).unwrap();
    assert_eq!((pasted.start, pasted.clip), (ms(5000), None));
}

#[test]
fn a_pinned_sound_is_pasted_pinned_to_the_clip_there() {
    let dir = common::folder("copy_pinned");
    let (mut editor, _, second) = two_cards();
    let original = add_sound(&mut editor, &dir, 1000);
    pin(&mut editor, original);

    copy(&mut editor, Item::Sound(original));
    let Item::Sound(pasted) = paste(&mut editor, 4000) else {
        panic!("not a sound");
    };

    let layout = editor.layout();
    let pasted = layout.sound(pasted).unwrap();
    assert_eq!((pasted.start, pasted.clip), (ms(4000), Some(second)));
}

#[test]
fn a_clip_is_pasted_behind_the_clip_at_the_playhead_with_what_is_attached() {
    let dir = common::folder("copy_clip");
    let (mut editor, first, second) = furnished(&dir);

    copy(&mut editor, Item::Clip(first));
    // In the middle of the second card.
    let Item::Clip(pasted) = paste(&mut editor, 4500) else {
        panic!("not a clip");
    };

    assert_eq!(order(&editor), [first, second, pasted]);
    let layout = editor.layout();
    assert_eq!(layout.anchored_to(first).len(), 3);
    assert_eq!(layout.anchored_to(pasted).len(), 3);
    assert_eq!(texts(&layout), [owned("Hello", 1000), owned("Hello", 7000)]);
    assert!(layout.sounds.iter().any(|sound| sound.start == ms(7000)));
}

#[test]
fn a_copied_clip_can_be_pasted_again_after_the_original_is_deleted() {
    let dir = common::folder("copy_clip_deleted");
    let (mut editor, first, second) = furnished(&dir);
    copy(&mut editor, Item::Clip(first));
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();

    paste(&mut editor, 0);
    let Item::Clip(again) = paste(&mut editor, 10_000) else {
        panic!("not a clip");
    };

    let layout = editor.layout();
    assert_eq!(layout.clips.len(), 3);
    assert_eq!(layout.clips[0].id, second);
    assert_eq!(layout.clips[2].id, again);
    assert_eq!(layout.anchored_to(again).len(), 3);
    assert_eq!(layout.texts.len(), 2);
}

#[test]
fn a_pasted_clip_keeps_its_transition_only_if_a_clip_follows() {
    let (mut editor, first, _) = two_cards();
    let transition = Some(Transition::default());
    editor
        .apply(Edit::SetTransition {
            clip: first,
            transition,
        })
        .unwrap();
    copy(&mut editor, Item::Clip(first));

    let Item::Clip(last) = paste(&mut editor, 10_000) else {
        panic!("not a clip");
    };
    let Item::Clip(between) = paste(&mut editor, 0) else {
        panic!("not a clip");
    };

    let layout = editor.layout();
    assert_eq!(layout.clip(last).unwrap().transition, None);
    assert_eq!(layout.clip(between).unwrap().transition, transition);
}

#[test]
fn a_text_an_overlay_and_a_pinned_sound_need_a_clip() {
    let dir = common::folder("copy_no_clip");
    let (mut editor, first, second) = furnished(&dir);
    let items = editor.layout().anchored_to(first);
    assert_eq!(items.len(), 3);
    for item in items {
        copy(&mut editor, item);
        editor.apply(Edit::Delete(vec![Item::Clip(second)])).ok();
        editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
        let before = editor.layout();

        let refused = editor.apply(Edit::Paste { at: ms(0) });

        assert_eq!(refused, Err(EditError::NoClip), "{item:?}");
        let layout = editor.layout();
        assert_eq!(layout.clips, before.clips);
        assert_eq!(layout.texts, before.texts);
        assert_eq!(layout.sounds, before.sounds);
        assert_eq!(layout.overlays, before.overlays);
        while editor.layout().clips.len() < 2 {
            assert!(editor.undo());
        }
    }
}

/// Past the end there is no clip it could start over.
#[test]
fn a_pinned_sound_is_not_pasted_past_the_end_of_the_film() {
    let dir = common::folder("copy_pinned_past_end");
    let (mut editor, _, _) = two_cards();
    let sound = add_sound(&mut editor, &dir, 1000);
    pin(&mut editor, sound);
    copy(&mut editor, Item::Sound(sound));

    let refused = editor.apply(Edit::Paste { at: ms(6000) });

    assert_eq!(refused, Err(EditError::NoClip));
    assert_eq!(editor.layout().sounds.len(), 1);
}

#[test]
fn a_transition_cannot_be_copied_and_leaves_what_was_copied() {
    let (mut editor, first, _) = two_cards();
    let text = write(&mut editor, 1000, "Hello");
    editor
        .apply(Edit::SetTransition {
            clip: first,
            transition: Some(Transition::default()),
        })
        .unwrap();
    copy(&mut editor, Item::Text(text));

    assert!(!editor.copy(&[Item::Transition(first)]));

    assert!(matches!(paste(&mut editor, 4000), Item::Text(_)));
}

#[test]
fn pasting_with_nothing_copied_changes_nothing() {
    let (mut editor, _, _) = two_cards();
    let steps_before = order(&editor);

    let pasted = editor.apply(Edit::Paste { at: ms(0) });

    assert_eq!(pasted, Ok(None));
    assert_eq!(order(&editor), steps_before);
}

#[test]
fn copying_is_no_step_and_cutting_and_pasting_are_one_each() {
    let dir = common::folder("copy_undo");
    let (mut editor, first, second) = furnished(&dir);
    // Cutting is copying and deleting.
    copy(&mut editor, Item::Clip(first));
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
    paste(&mut editor, 2000);
    assert_eq!(order(&editor).len(), 2);

    assert!(editor.undo());
    assert_eq!(order(&editor), [second]);
    assert!(editor.layout().texts.is_empty());
    assert!(editor.undo());
    assert_eq!(order(&editor), [first, second]);
    assert_eq!(editor.layout().anchored_to(first).len(), 3);
    assert!(editor.redo());
    assert!(editor.redo());
    assert_eq!(order(&editor).len(), 2);
    assert_eq!(editor.layout().texts.len(), 1);
}

#[test]
fn what_was_pasted_is_kept_when_the_project_is_opened() {
    let dir = common::folder("copy_saved");
    let (mut editor, first, _) = furnished(&dir);
    copy(&mut editor, Item::Clip(first));
    paste(&mut editor, 4000);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(order(&reopened), order(&editor));
    assert_eq!(reopened.layout().texts, editor.layout().texts);
}

#[test]
fn something_is_copied_to_a_time_without_touching_what_was_copied() {
    let (mut editor, _, _) = two_cards();
    let kept = write(&mut editor, 0, "kept");
    let other = write(&mut editor, 1000, "other");
    copy(&mut editor, Item::Text(kept));

    let edit = Edit::CopyTo {
        items: vec![Item::Text(other)],
        at: ms(4000),
    };
    editor.apply(edit).unwrap().expect("a text");
    paste(&mut editor, 5000);

    let words: Vec<_> = texts(&editor.layout());
    assert_eq!(words[2..], [owned("other", 4000), owned("kept", 5000)]);
}

#[test]
fn something_that_is_gone_cannot_be_copied() {
    let (mut editor, first, _) = two_cards();
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();

    assert!(!editor.copy(&[Item::Clip(first)]));
    let edit = Edit::CopyTo {
        items: vec![Item::Clip(first)],
        at: ms(0),
    };
    assert_eq!(editor.apply(edit), Err(EditError::Gone));
}

/// A video of half a second in the shape 4:3 with `rate` pictures a second.
fn video(dir: &Path, rate: u32) -> PathBuf {
    let file = dir.join(format!("video-{rate}.mp4"));
    common::video_at(&file, rate, (64, 48), rate / 2, common::H264, |_, _, _| {
        common::RED
    });
    file
}

fn first_clip(editor: &Editor) -> Item {
    Item::Clip(editor.layout().clips[0].id)
}

#[test]
fn a_clip_pasted_into_another_project_is_found_there() {
    let dir = common::folder("copy_other_project");
    let mut editor = common::started(&dir.join("data"));
    editor.apply(Edit::AddMedia(video(&dir, 30))).unwrap();
    let item = first_clip(&editor);
    copy(&mut editor, item);
    editor.new_project().unwrap();

    paste(&mut editor, 0);

    assert_eq!(editor.layout().clips.len(), 1);
    assert_eq!(editor.missing(), Vec::<PathBuf>::new());
}

#[test]
fn a_video_that_is_the_first_one_by_pasting_selects_shape_and_frame_rate() {
    let dir = common::folder("copy_first_video");
    let mut editor = common::started(&dir.join("data"));
    editor.apply(Edit::AddMedia(video(&dir, 60))).unwrap();
    let item = first_clip(&editor);
    copy(&mut editor, item);
    editor.new_project().unwrap();

    paste(&mut editor, 0);

    let layout = editor.layout();
    assert_eq!(layout.aspect_ratio, AspectRatio::Standard);
    assert_eq!(layout.frame_rate, FrameRate::Sixty);
}

#[test]
fn a_pasted_video_leaves_the_frame_rate_of_a_film_that_has_one() {
    let dir = common::folder("copy_later_video");
    let mut editor = common::started(&dir.join("data"));
    editor.apply(Edit::AddMedia(video(&dir, 60))).unwrap();
    let item = first_clip(&editor);
    copy(&mut editor, item);
    editor.new_project().unwrap();
    editor.apply(Edit::AddMedia(video(&dir, 30))).unwrap();

    paste(&mut editor, 0);

    assert_eq!(editor.layout().frame_rate, FrameRate::Thirty);
}

#[test]
fn a_clip_whose_original_is_gone_is_pasted_and_reported_missing() {
    let dir = common::folder("copy_missing");
    let mut editor = common::started(&dir.join("data"));
    let file = video(&dir, 30);
    editor.apply(Edit::AddMedia(file.clone())).unwrap();
    let item = first_clip(&editor);
    copy(&mut editor, item);
    editor.new_project().unwrap();
    std::fs::remove_file(&file).unwrap();

    paste(&mut editor, 0);

    assert_eq!(editor.missing(), [file]);
}

/// Where an original is now counts for what was copied too.
#[test]
fn what_was_copied_follows_an_original_that_is_found_elsewhere() {
    let dir = common::folder("copy_relocated");
    let mut editor = Editor::new().unwrap();
    let from = video(&dir, 30);
    editor.apply(Edit::AddMedia(from.clone())).unwrap();
    let item = first_clip(&editor);
    copy(&mut editor, item);
    let to = dir.join("moved.mp4");
    std::fs::rename(&from, &to).unwrap();
    editor
        .apply(Edit::Relocate {
            from,
            to: to.clone(),
        })
        .unwrap();

    paste(&mut editor, 0);

    assert_eq!(common::sources(&editor), [to.clone(), to]);
}

/// The stand-in for Whisper is a shell script.
#[cfg(unix)]
mod comments {
    use super::*;

    fn use_stand_in(editor: &mut Editor, dir: &Path) {
        let model = dir.join("ggml-base.bin");
        std::fs::write(&model, b"stand-in model").unwrap();
        let program =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/whisper-stretches.sh");
        editor.use_whisper(program);
        editor.use_whisper_model(model);
    }

    /// A comment on the first clip, recognised.
    fn comment(editor: &mut Editor, dir: &Path) -> SoundId {
        use_stand_in(editor, dir);
        let path = tone(dir.join("spoken.wav"), 2);
        let added = editor.apply(Edit::AddComment { path, at: ms(500) });
        let Some(Item::Sound(id)) = added.unwrap() else {
            panic!("no sound was added");
        };
        editor.apply(Edit::RecogniseComment { sound: id }).unwrap();
        id
    }

    #[test]
    fn a_comment_copied_alone_takes_its_texts_and_is_recognised_apart() {
        let dir = common::folder("copy_comment");
        let (mut editor, first, second) = two_cards();
        let original = comment(&mut editor, &dir);
        copy(&mut editor, Item::Sound(original));

        let Item::Sound(pasted) = paste(&mut editor, 3500) else {
            panic!("not a sound");
        };
        assert_eq!(editor.layout().texts.len(), 4);
        editor
            .apply(Edit::RecogniseComment { sound: pasted })
            .unwrap();

        let layout = editor.layout();
        assert!(layout.sound(pasted).unwrap().comment);
        assert_eq!(layout.anchored_to(first).len(), 3);
        assert_eq!(layout.anchored_to(second).len(), 3);
    }

    #[test]
    fn a_text_copied_from_a_comment_stays_when_it_is_recognised_again() {
        let dir = common::folder("copy_comment_text");
        let (mut editor, _, _) = two_cards();
        let sound = comment(&mut editor, &dir);
        let text = editor.layout().texts[0].id;
        copy(&mut editor, Item::Text(text));
        let Item::Text(pasted) = paste(&mut editor, 4000) else {
            panic!("not a text");
        };

        editor.apply(Edit::RecogniseComment { sound }).unwrap();

        assert!(editor.layout().text(pasted).is_some());
    }

    #[test]
    fn a_copied_clip_brings_its_comment_with_texts_of_its_own() {
        let dir = common::folder("copy_comment_clip");
        let (mut editor, first, _) = two_cards();
        comment(&mut editor, &dir);
        copy(&mut editor, Item::Clip(first));
        editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();

        paste(&mut editor, 0);

        let layout = editor.layout();
        assert_eq!(layout.sounds.len(), 1);
        let sound = layout.sounds[0].id;
        assert!(
            layout
                .texts
                .iter()
                .all(|text| text.from_sound == Some(sound))
        );
        assert_eq!(layout.texts.len(), 2);
    }

    /// The recording belongs to the project: another one gets its own, so that it does not
    /// depend on the folder of the first.
    #[test]
    fn a_comment_pasted_into_another_project_is_kept_with_it() {
        let dir = common::folder("copy_comment_other_project");
        let data = dir.join("data");
        let mut editor = common::started(&data);
        editor
            .apply(Edit::InsertTitleCard {
                playhead: ms(0),
                card: Default::default(),
            })
            .unwrap();
        let sound = comment(&mut editor, &dir);
        copy(&mut editor, Item::Sound(sound));
        let first = editor.layout().sounds[0].source.clone();
        editor.new_project().unwrap();
        editor
            .apply(Edit::InsertTitleCard {
                playhead: ms(0),
                card: Default::default(),
            })
            .unwrap();

        paste(&mut editor, 0);

        let second = editor.layout().sounds[0].source.clone();
        assert_ne!(second.parent(), first.parent());
        assert!(second.starts_with(&data) && second.is_file());
    }

    /// Naming a draft takes its recordings along, also the one that was only copied.
    #[test]
    fn a_copied_comment_is_pasted_after_the_draft_is_named() {
        let dir = common::folder("copy_comment_named");
        let mut editor = common::started(&dir.join("data"));
        editor
            .apply(Edit::InsertTitleCard {
                playhead: ms(0),
                card: Default::default(),
            })
            .unwrap();
        let sound = comment(&mut editor, &dir);
        copy(&mut editor, Item::Sound(sound));
        editor
            .apply(Edit::Delete(vec![Item::Sound(sound)]))
            .unwrap();
        editor.save_as(&dir.join("film.clint")).unwrap();

        paste(&mut editor, 0);

        assert_eq!(editor.missing(), Vec::<PathBuf>::new());
        let source = editor.layout().sounds[0].source.clone();
        assert!(source.starts_with(dir.join("film-recordings")) && source.is_file());
    }

    fn linked_to(editor: &Editor) -> Vec<Option<SoundId>> {
        let texts = editor.layout().texts;
        texts.iter().map(|text| text.from_sound).collect()
    }

    /// Cutting is copying and deleting. The texts go with the comment.
    #[test]
    fn a_cut_comment_takes_its_texts_with_it() {
        let dir = common::folder("cut_comment");
        let (mut editor, _, _) = two_cards();
        let original = comment(&mut editor, &dir);
        copy(&mut editor, Item::Sound(original));
        editor
            .apply(Edit::Delete(vec![Item::Sound(original)]))
            .unwrap();

        let Item::Sound(pasted) = paste(&mut editor, 500) else {
            panic!("not a sound");
        };

        assert_eq!(linked_to(&editor), [Some(pasted), Some(pasted)]);
        assert!(editor.undo());
        assert_eq!(linked_to(&editor), []);
        assert!(editor.redo());

        // A further paste is a sound of its own.
        let Item::Sound(further) = paste(&mut editor, 3500) else {
            panic!("not a sound");
        };
        assert_ne!(further, pasted);
        let of = [pasted, pasted, further, further].map(Some);
        assert_eq!(linked_to(&editor), of);

        editor
            .apply(Edit::RecogniseComment { sound: pasted })
            .unwrap();
        assert_eq!(editor.layout().texts.len(), 4);
    }

    /// Ids repeat across projects.
    #[test]
    fn a_comment_pasted_into_another_project_takes_over_no_texts_there() {
        let dir = common::folder("cut_comment_other_project");
        let mut editor = common::started(&dir.join("data"));
        let card = || Edit::InsertTitleCard {
            playhead: ms(0),
            card: Default::default(),
        };
        editor.apply(card()).unwrap();
        let sound = comment(&mut editor, &dir);
        copy(&mut editor, Item::Sound(sound));
        editor.new_project().unwrap();
        editor.apply(card()).unwrap();
        let other = comment(&mut editor, &dir);
        assert_eq!(other, sound, "the test needs the same name in both");
        editor
            .apply(Edit::Delete(vec![Item::Sound(other)]))
            .unwrap();

        let Item::Sound(pasted) = paste(&mut editor, 0) else {
            panic!("not a sound");
        };

        // Its own words, and none of those the deleted one took along.
        assert_eq!(linked_to(&editor), [Some(pasted), Some(pasted)]);
    }

    #[test]
    fn a_refused_paste_keeps_no_recording() {
        let dir = common::folder("refused_paste_recording");
        let data = dir.join("data");
        let mut editor = common::started(&data);
        editor
            .apply(Edit::InsertTitleCard {
                playhead: ms(0),
                card: Default::default(),
            })
            .unwrap();
        let sound = comment(&mut editor, &dir);
        copy(&mut editor, Item::Sound(sound));
        editor.new_project().unwrap();
        let before = files(&data);

        // A comment is pinned, and there is no clip here.
        let refused = editor.apply(Edit::Paste { at: ms(0) });

        assert_eq!(refused, Err(EditError::NoClip));
        assert_eq!(files(&data), before);
    }

    /// Every recording below a folder.
    fn files(folder: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.extend(files(&path));
            } else if path.extension().is_some_and(|end| end == "wav") {
                found.push(path);
            }
        }
        found.sort();
        found
    }
}

#[test]
fn a_change_that_cannot_be_carried_out_is_found_out_without_changing_anything() {
    let dir = common::folder("tried-out");
    let (mut editor, first, _) = two_cards();
    let sound = add_sound(&mut editor, &dir, 1000);
    pin(&mut editor, sound);
    copy(&mut editor, Item::Clip(first));
    let length = editor.layout().length;
    let steps = |editor: &mut Editor| {
        let mut steps = 0;
        while editor.undo() {
            steps += 1;
        }
        (0..steps).for_each(|_| assert!(editor.redo()));
        steps
    };
    let before = steps(&mut editor);
    // A pinned sound has no clip it could start over behind the end.
    let behind = Edit::CopyTo {
        items: vec![Item::Sound(sound)],
        at: length + ms(1000),
    };

    assert_eq!(editor.try_out(&behind), Err(EditError::NoClip));

    assert!(
        editor
            .try_out(&Edit::Delete(vec![Item::Clip(first)]))
            .is_ok()
    );
    assert_eq!(order(&editor).len(), 2, "trying changed the film");
    assert_eq!(steps(&mut editor), before, "trying left a step");
    paste(&mut editor, 0);
    assert_eq!(order(&editor).len(), 3, "trying took what was copied");
}
