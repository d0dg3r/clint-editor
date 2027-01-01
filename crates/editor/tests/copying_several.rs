//! Several clips are duplicated, copied and pasted together, with what is attached to them,
//! and nothing ties a new one to what it was made from.

mod common;

use common::{added, ms, two_cards};
use editor::{ClipId, Edit, EditError, Editor, Item, Layout, Text, TitleCard, Transition};

fn order(editor: &Editor) -> Vec<ClipId> {
    editor.layout().clips.iter().map(|clip| clip.id).collect()
}

fn write(editor: &mut Editor, at: u64, words: &str) -> Item {
    let text = Text {
        words: words.into(),
        ..Text::default()
    };
    let added = editor.apply(Edit::AddText { at: ms(at), text }).unwrap();
    added.expect("a text")
}

/// The words on each clip of the film, in order.
fn words(layout: &Layout) -> Vec<Vec<String>> {
    (layout.clips.iter())
        .map(|clip| {
            (layout.texts.iter())
                .filter(|text| text.clip == clip.id)
                .map(|text| text.text.words.clone())
                .collect()
        })
        .collect()
}

fn transitions(editor: &Editor) -> Vec<bool> {
    let layout = editor.layout();
    layout
        .clips
        .iter()
        .map(|c| c.transition.is_some())
        .collect()
}

fn lead(editor: &mut Editor, clip: ClipId) {
    let transition = Some(Transition::default());
    let edit = Edit::SetTransition { clip, transition };
    editor.apply(edit).unwrap();
}

/// Three cards of three seconds, with a text one second into each.
fn three_cards() -> (Editor, [ClipId; 3]) {
    let (mut editor, first, second) = two_cards();
    let edit = Edit::InsertTitleCard {
        playhead: ms(6000),
        card: TitleCard::default(),
    };
    let third = added(&mut editor, edit);
    for (at, word) in [(1000, "one"), (4000, "two"), (7000, "three")] {
        write(&mut editor, at, word);
    }
    (editor, [first, second, third])
}

fn duplicate(editor: &mut Editor, clips: &[ClipId]) {
    let edit = Edit::Duplicate {
        clips: clips.to_vec(),
    };
    editor.apply(edit).unwrap();
}

#[test]
fn duplicates_stand_together_behind_the_last_of_the_clips() {
    let (mut editor, [a, b, c]) = three_cards();

    duplicate(&mut editor, &[c, a, a]);

    let after = order(&editor);
    assert_eq!(after[..3], [a, b, c]);
    assert_eq!(after.len(), 5);
    assert_eq!(
        words(&editor.layout()),
        [["one"], ["two"], ["three"], ["one"], ["three"]]
    );
    assert!(editor.undo());
    assert_eq!(order(&editor), [a, b, c]);
    assert_eq!(words(&editor.layout()), [["one"], ["two"], ["three"]]);
    assert!(editor.redo());
    assert_eq!(order(&editor), after);
}

#[test]
fn duplicates_lead_on_as_their_originals_and_the_last_takes_over_the_transition_behind() {
    let (mut editor, [a, b, c]) = three_cards();
    lead(&mut editor, a);
    lead(&mut editor, b);

    duplicate(&mut editor, &[a, b]);

    // a and b are still joined, and so are their copies; only the copy of b leads into c.
    assert_eq!(order(&editor)[4], c);
    assert_eq!(transitions(&editor), [true, false, true, true, false]);
}

#[test]
fn nothing_is_duplicated_if_one_of_the_clips_is_gone() {
    let (mut editor, [a, b, c]) = three_cards();
    editor.apply(Edit::Delete(vec![Item::Clip(c)])).unwrap();

    let duplicated = editor.apply(Edit::Duplicate { clips: vec![a, c] });

    assert!(matches!(duplicated, Err(EditError::Gone)));
    assert_eq!(order(&editor), [a, b]);
}

#[test]
fn several_clips_are_pasted_together_behind_the_clip_at_the_playhead() {
    let (mut editor, [a, b, c]) = three_cards();
    assert!(editor.copy(&[Item::Clip(c), Item::Clip(a)]));
    editor.apply(Edit::Delete(vec![Item::Clip(c)])).unwrap();

    let pasted = editor.apply(Edit::Paste { at: ms(500) }).unwrap();

    let after = order(&editor);
    assert_eq!(after.len(), 4);
    assert_eq!((after[0], after[3]), (a, b));
    assert_eq!(pasted, Some(Item::Clip(after[1])));
    assert_eq!(
        words(&editor.layout()),
        [["one"], ["one"], ["three"], ["two"]]
    );
    assert!(editor.undo());
    assert_eq!(order(&editor), [a, b]);
}

#[test]
fn clips_pasted_at_the_end_have_no_transition_behind_the_last() {
    let (mut editor, [a, b, _]) = three_cards();
    lead(&mut editor, a);
    lead(&mut editor, b);
    assert!(editor.copy(&[Item::Clip(a), Item::Clip(b)]));

    editor.apply(Edit::Paste { at: ms(60_000) }).unwrap();

    assert_eq!(transitions(&editor), [true, true, false, true, false]);
}

#[test]
fn what_is_not_in_the_film_is_not_copied_and_leaves_what_was_copied() {
    let (mut editor, [a, b, c]) = three_cards();
    assert!(editor.copy(&[Item::Clip(a)]));
    editor.apply(Edit::Delete(vec![Item::Clip(c)])).unwrap();

    assert!(!editor.copy(&[Item::Clip(b), Item::Clip(c)]));
    assert!(!editor.copy(&[]));
    editor.apply(Edit::Paste { at: ms(60_000) }).unwrap();

    assert_eq!(words(&editor.layout()), [["one"], ["two"], ["one"]]);
}

#[test]
fn copying_several_to_a_film_time_leaves_what_was_copied() {
    let (mut editor, [a, b, c]) = three_cards();
    assert!(editor.copy(&[Item::Clip(b)]));

    let edit = Edit::CopyTo {
        items: vec![Item::Clip(a), Item::Clip(c)],
        at: ms(60_000),
    };
    editor.apply(edit).unwrap();
    editor.apply(Edit::Paste { at: ms(60_000) }).unwrap();

    assert_eq!(
        words(&editor.layout()),
        [["one"], ["two"], ["three"], ["one"], ["three"], ["two"]]
    );
}

#[test]
fn several_videos_pasted_into_an_empty_film_give_it_its_shape_and_frame_rate() {
    let dir = common::folder("copy_several_shape");
    let videos = [("a.mp4", 60), ("b.mp4", 30)].map(|(name, rate)| {
        let path = dir.join(name);
        let colours = common::quarters(90, 160);
        common::video_at(&path, rate, (90, 160), rate, common::H264, colours);
        path
    });
    let mut editor = common::started(&dir.join("data"));
    let clips = videos.map(|path| added(&mut editor, Edit::AddMedia(path)));
    let layout = editor.layout();
    let film = (layout.aspect_ratio, layout.frame_rate);
    assert!(editor.copy(&clips.map(Item::Clip)));
    editor.new_project().unwrap();

    editor.apply(Edit::Paste { at: ms(0) }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.clips.len(), 2);
    assert_eq!((layout.aspect_ratio, layout.frame_rate), film);
}

#[test]
fn the_first_video_that_opens_gives_an_empty_film_its_frame_rate() {
    let dir = common::folder("copy_first_video_missing");
    let mut editor = common::started(&dir.join("data"));
    let videos = [(30, (64, 48)), (60, (64, 36))].map(|(rate, size)| {
        let path = dir.join(format!("video-{rate}.mp4"));
        common::video_at(&path, rate, size, rate / 2, common::H264, |_, _, _| {
            common::RED
        });
        path
    });
    let clips = videos
        .clone()
        .map(|path| added(&mut editor, Edit::AddMedia(path)));
    let shape = editor.layout().aspect_ratio;
    assert!(editor.copy(&clips.map(Item::Clip)));
    editor.new_project().unwrap();
    std::fs::remove_file(&videos[0]).unwrap();

    editor.apply(Edit::Paste { at: ms(0) }).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.frame_rate.per_second(), 60);
    // The shape of the first is known without its file.
    assert_eq!(layout.aspect_ratio, shape);
}

#[cfg(unix)]
mod comments {
    use super::*;
    use common::started;
    use editor::SoundId;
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

    fn recognise(editor: &mut Editor, sound: SoundId) {
        editor.apply(Edit::RecogniseComment { sound }).unwrap();
        assert_eq!(editor.recognition_problem(), None);
    }

    /// Two cards, a comment on the first and one of its two texts moved over the second.
    fn commented(dir: &Path) -> (Editor, [ClipId; 2]) {
        let mut editor = started(&dir.join("data"));
        let clips = [0, 3000].map(|at| {
            let edit = Edit::InsertTitleCard {
                playhead: ms(at),
                card: TitleCard::default(),
            };
            added(&mut editor, edit)
        });
        let model = dir.join("ggml-base.bin");
        std::fs::write(&model, b"stand-in model").unwrap();
        let program =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/whisper-stretches.sh");
        editor.use_whisper(program);
        editor.use_whisper_model(model);
        let path = tone(dir.join("spoken.wav"), 2);
        let edit = Edit::AddComment { path, at: ms(500) };
        let Some(Item::Sound(sound)) = editor.apply(edit).unwrap() else {
            panic!("no sound was added");
        };
        recognise(&mut editor, sound);
        let text = editor.layout().texts[1].id;
        editor.apply(Edit::MoveText { text, to: ms(4000) }).unwrap();
        // Both stay with the comment.
        assert_eq!(words(&editor.layout()), [vec!["Hello", "there"], vec![]]);
        (editor, clips)
    }

    /// Recognising a copied comment replaces its own texts.
    fn the_copy_is_linked(editor: &mut Editor) {
        let layout = editor.layout();
        let sounds: Vec<SoundId> = layout.sounds.iter().map(|sound| sound.id).collect();
        assert_eq!(sounds.len(), 2);
        assert_eq!(editor.layout().texts.len(), 4);
        recognise(editor, sounds[1]);
        // Texts that belonged to no sound would stay beside the new ones.
        assert_eq!(editor.layout().texts.len(), 4);
    }

    #[test]
    fn duplicated_comments_keep_their_texts_over_other_duplicated_clips() {
        let dir = common::folder("duplicate_several_comment");
        let (mut editor, clips) = commented(&dir);

        duplicate(&mut editor, &clips);

        the_copy_is_linked(&mut editor);
    }

    #[test]
    fn pasted_comments_keep_their_texts_over_other_pasted_clips() {
        let dir = common::folder("paste_several_comment");
        let (mut editor, clips) = commented(&dir);
        assert!(editor.copy(&clips.map(Item::Clip)));

        editor.apply(Edit::Paste { at: ms(60_000) }).unwrap();

        the_copy_is_linked(&mut editor);
    }
}

#[test]
fn a_selection_stands_for_its_clips_only_if_everything_else_in_it_goes_with_them() {
    let (mut editor, [a, b, c]) = three_cards();
    lead(&mut editor, a);
    let text_on_a = editor.layout().anchored_to(a)[0];
    let text_on_b = editor.layout().anchored_to(b)[0];
    let layout = editor.layout();
    let carrying = |items: &[Item]| layout.clips_carrying(items);

    let everything = [Item::Clip(c), text_on_a, Item::Transition(a), Item::Clip(a)];
    assert_eq!(carrying(&everything), Some(vec![a, c]));
    assert_eq!(carrying(&[Item::Clip(a), text_on_b]), None);
    assert_eq!(carrying(&[Item::Clip(c), Item::Transition(a)]), None);
    assert_eq!(carrying(&[text_on_a, text_on_b]), None);
    assert_eq!(carrying(&[]), None);
}
