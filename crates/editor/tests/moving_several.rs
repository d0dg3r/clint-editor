//! Several clips are moved by one edit: they end up together, in the order they had.

mod common;

use common::{added, ms, two_cards};
use editor::{ClipId, Edit, EditError, Editor, Item, Layout, Text, TitleCard, Transition};

fn order(editor: &Editor) -> Vec<ClipId> {
    editor.layout().clips.iter().map(|clip| clip.id).collect()
}

/// Every text with the clip it is on and its start in milliseconds after that clip's.
fn texts(layout: &Layout) -> Vec<(String, ClipId, u128)> {
    (layout.texts.iter())
        .map(|text| {
            let clip = layout.clip(text.clip).unwrap();
            let after = (text.start - clip.start).as_millis();
            (text.text.words.clone(), text.clip, after)
        })
        .collect()
}

fn write(editor: &mut Editor, at: u64, words: &str) {
    let text = Text {
        words: words.into(),
        ..Text::default()
    };
    editor.apply(Edit::AddText { at: ms(at), text }).unwrap();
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

/// Four cards of three seconds.
fn four_cards() -> (Editor, [ClipId; 4]) {
    let (mut editor, first, second) = two_cards();
    let [third, fourth] = [6000, 9000].map(|at| {
        let edit = Edit::InsertTitleCard {
            playhead: ms(at),
            card: TitleCard::default(),
        };
        added(&mut editor, edit)
    });
    (editor, [first, second, third, fourth])
}

fn move_several(editor: &mut Editor, clips: &[ClipId], to: usize) {
    let clips = clips.to_vec();
    editor.apply(Edit::MoveClips { clips, to }).unwrap();
}

#[test]
fn clips_that_were_apart_stand_together_in_their_order() {
    let (mut editor, [a, b, c, d]) = four_cards();

    // Named in another order than they stand in, and one of them twice.
    move_several(&mut editor, &[c, a, c], 2);

    assert_eq!(order(&editor), [b, d, a, c]);
}

#[test]
fn the_index_is_the_one_the_first_of_them_has_afterwards() {
    let (mut editor, [a, b, c, d]) = four_cards();

    move_several(&mut editor, &[b, d], 0);
    assert_eq!(order(&editor), [b, d, a, c]);

    move_several(&mut editor, &[b, d], 1);
    assert_eq!(order(&editor), [a, b, d, c]);

    // Past the end is the end.
    move_several(&mut editor, &[a, b], 9);
    assert_eq!(order(&editor), [d, c, a, b]);
}

#[test]
fn what_is_attached_moves_with_the_clips_and_one_undo_takes_it_back() {
    let (mut editor, [a, b, c, d]) = four_cards();
    write(&mut editor, 1000, "one");
    write(&mut editor, 7000, "three");
    let before = texts(&editor.layout());

    move_several(&mut editor, &[a, c], 2);

    assert_eq!(order(&editor), [b, d, a, c]);
    assert_eq!(texts(&editor.layout()), before);
    assert!(editor.undo());
    assert_eq!(order(&editor), [a, b, c, d]);
    assert!(editor.redo());
    assert_eq!(order(&editor), [b, d, a, c]);
}

#[test]
fn a_move_that_changes_nothing_is_no_step() {
    let (mut editor, [a, b, c, d]) = four_cards();
    editor.apply(Edit::Delete(vec![Item::Clip(d)])).unwrap();
    assert!(editor.undo());

    move_several(&mut editor, &[c, b], 1);

    assert_eq!(order(&editor), [a, b, c, d]);
    assert!(editor.can_redo(), "a step was recorded");
}

#[test]
fn nothing_moves_if_one_of_the_clips_is_gone() {
    let (mut editor, [a, b, c, d]) = four_cards();
    editor.apply(Edit::Delete(vec![Item::Clip(d)])).unwrap();

    let clips = vec![c, d];
    let moved = editor.apply(Edit::MoveClips { clips, to: 0 });

    assert!(matches!(moved, Err(EditError::Gone)));
    assert_eq!(order(&editor), [a, b, c]);
}

#[test]
fn transitions_go_with_their_clips_and_the_last_clip_has_none() {
    let (mut editor, [a, b, c, d]) = four_cards();
    lead(&mut editor, a);
    lead(&mut editor, c);

    // They were apart: the first one now leads into the other.
    move_several(&mut editor, &[a, c], 2);

    assert_eq!(order(&editor), [b, d, a, c]);
    assert_eq!(transitions(&editor), [false, false, true, false]);

    // Two that stay together keep the one between them.
    move_several(&mut editor, &[a, c], 0);

    assert_eq!(order(&editor), [a, c, b, d]);
    assert_eq!(transitions(&editor), [true, false, false, false]);
}

#[test]
fn the_new_order_is_kept_when_the_project_is_opened() {
    let dir = common::folder("move_several_saved");
    let (mut editor, [a, b, c, d]) = four_cards();
    move_several(&mut editor, &[a, c], 2);
    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();
    drop(editor);

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(order(&reopened), [b, d, a, c]);
}
