//! Several things are deleted by one edit, which is one step and works as a whole or not at
//! all.

mod common;

use common::{added, ms, started, two_cards};
use editor::{ClipId, Edit, EditError, Editor, Item, Text, TitleCard, Transition};

fn clips(editor: &Editor) -> Vec<ClipId> {
    editor.layout().clips.iter().map(|clip| clip.id).collect()
}

fn words(editor: &Editor) -> Vec<String> {
    let layout = editor.layout();
    layout.texts.iter().map(|t| t.text.words.clone()).collect()
}

fn write(editor: &mut Editor, at: u64, words: &str) -> Item {
    let text = Text {
        words: words.into(),
        ..Text::default()
    };
    let edit = Edit::AddText { at: ms(at), text };
    editor.apply(edit).unwrap().unwrap()
}

fn card(editor: &mut Editor, at: u64) -> ClipId {
    let edit = Edit::InsertTitleCard {
        playhead: ms(at),
        card: TitleCard::default(),
    };
    added(editor, edit)
}

/// Three cards, each with a text one second into it.
fn three_cards() -> (Editor, [ClipId; 3], [Item; 3]) {
    let (mut editor, first, second) = two_cards();
    let third = card(&mut editor, 6000);
    let texts =
        [(1000, "one"), (4000, "two"), (7000, "three")].map(|(at, w)| write(&mut editor, at, w));
    (editor, [first, second, third], texts)
}

#[test]
fn several_clips_are_deleted_with_what_is_attached_and_one_undo_brings_all_back() {
    let (mut editor, [first, second, third], _) = three_cards();

    let edit = Edit::Delete(vec![Item::Clip(first), Item::Clip(third)]);
    editor.apply(edit).unwrap();

    assert_eq!(clips(&editor), [second]);
    assert_eq!(words(&editor), ["two"]);
    assert!(editor.undo());
    assert_eq!(clips(&editor), [first, second, third]);
    assert_eq!(words(&editor), ["one", "two", "three"]);
    assert!(editor.redo());
    assert_eq!(clips(&editor), [second]);
    assert_eq!(words(&editor), ["two"]);
}

#[test]
fn what_is_named_with_its_clip_or_twice_is_deleted_once() {
    let (mut editor, [first, second, third], [one, two, _]) = three_cards();
    let transition = Some(Transition::default());
    let edit = Edit::SetTransition {
        clip: first,
        transition,
    };
    editor.apply(edit).unwrap();

    // The clip comes before the things that go with it.
    let edit = Edit::Delete(vec![
        Item::Clip(first),
        one,
        Item::Transition(first),
        two,
        two,
        Item::Clip(first),
    ]);
    editor.apply(edit).unwrap();

    assert_eq!(clips(&editor), [second, third]);
    assert_eq!(words(&editor), ["three"]);
}

#[test]
fn a_transition_is_deleted_along_with_other_things_and_the_clips_stay() {
    let (mut editor, [first, second, third], [_, two, _]) = three_cards();
    let transition = Some(Transition::default());
    let edit = Edit::SetTransition {
        clip: first,
        transition,
    };
    editor.apply(edit).unwrap();

    let edit = Edit::Delete(vec![Item::Transition(first), two]);
    editor.apply(edit).unwrap();

    assert_eq!(clips(&editor), [first, second, third]);
    assert!(editor.layout().clips[0].transition.is_none());
    assert_eq!(words(&editor), ["one", "three"]);
}

#[test]
fn nothing_is_deleted_if_one_of_the_things_is_gone() {
    let (mut editor, [first, second, third], [_, two, _]) = three_cards();
    editor.apply(Edit::Delete(vec![two])).unwrap();

    let edit = Edit::Delete(vec![Item::Clip(first), two]);
    assert_eq!(editor.apply(edit), Err(EditError::Gone));

    assert_eq!(clips(&editor), [first, second, third]);
    assert_eq!(words(&editor), ["one", "three"]);
    // And no step was recorded: undo takes back the deletion before.
    editor.undo();
    assert_eq!(words(&editor), ["one", "two", "three"]);
}

#[test]
fn nothing_is_deleted_if_a_named_transition_is_not_there() {
    let (mut editor, [first, second, third], [_, two, _]) = three_cards();

    let edit = Edit::Delete(vec![Item::Transition(first), two]);
    assert_eq!(editor.apply(edit), Err(EditError::Gone));

    assert_eq!(clips(&editor), [first, second, third]);
    assert_eq!(words(&editor), ["one", "two", "three"]);
}

#[test]
fn what_was_deleted_stays_deleted_in_the_saved_project() {
    let data = common::folder("deleting_several");
    let kept = {
        let mut editor = started(&data);
        let first = card(&mut editor, 0);
        let second = card(&mut editor, 3000);
        let third = card(&mut editor, 6000);
        let edit = Edit::Delete(vec![Item::Clip(first), Item::Clip(third)]);
        editor.apply(edit).unwrap();
        editor.finish_saving().unwrap();
        second
    };

    let editor = started(&data);

    assert_eq!(clips(&editor), [kept]);
}
