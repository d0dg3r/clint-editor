//! Undo and redo together with the project on disk.

mod common;

use editor::{Edit, Editor, Item, SaveState};
use std::path::{Path, PathBuf};

fn video(path: &Path) {
    common::video(path, (64, 36), 30, common::H264, |_, _, _| common::RED);
}

fn sources(editor: &Editor) -> Vec<PathBuf> {
    let layout = editor.layout();
    layout
        .clips
        .iter()
        .filter_map(|clip| clip.source().map(Into::into))
        .collect()
}

/// An editor as the app starts it, with all it saved on disk.
fn started(data: &Path) -> Editor {
    let mut editor = Editor::new().unwrap();
    editor.resume(data).unwrap();
    editor
}

/// What a restart would find now. Read from a copy: the first app still has the project.
fn saved_clips(data: &Path) -> usize {
    let copy = data.with_file_name("copy");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::copy(data.join("unnamed.clint"), copy.join("unnamed.clint")).unwrap();
    started(&copy).layout().clips.len()
}

#[test]
fn undo_and_redo_are_saved() {
    let dir = common::folder("undo_saved");
    let (file, data) = (dir.join("one.mp4"), dir.join("data"));
    video(&file);
    let mut editor = started(&data);
    editor.apply(Edit::AddVideo(file.clone())).unwrap();
    editor.apply(Edit::AddVideo(file)).unwrap();

    editor.undo();
    assert_eq!(editor.save_status().wait(), SaveState::Saved);
    assert_eq!(saved_clips(&data), 1);

    editor.redo();
    assert_eq!(editor.save_status().wait(), SaveState::Saved);
    assert_eq!(saved_clips(&data), 2);
}

#[test]
fn another_project_starts_without_anything_to_undo() {
    let dir = common::folder("undo_other_project");
    let (file, data) = (dir.join("one.mp4"), dir.join("data"));
    video(&file);
    let mut editor = started(&data);
    editor.apply(Edit::AddVideo(file.clone())).unwrap();
    editor.save_as(&dir.join("named.clint")).unwrap();
    // Naming the project keeps what can be undone.
    assert!(editor.can_undo());
    editor.apply(Edit::AddVideo(file)).unwrap();
    editor.undo();

    editor.open_unnamed().unwrap();

    assert!(!editor.can_undo() && !editor.can_redo() && !editor.undo());
    assert!(editor.layout().clips.is_empty());
}

#[test]
fn undo_and_redo_keep_the_new_place_of_a_relocated_file() {
    let dir = common::folder("undo_relocated");
    let (old, new) = (dir.join("old.mp4"), dir.join("new.mp4"));
    video(&old);
    let project = dir.join("moved.clint");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddVideo(old.clone())).unwrap();
    editor.save_as(&project).unwrap();
    std::fs::rename(&old, &new).unwrap();
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    // A step before the question is answered, so that the history holds the old place.
    let id = editor.layout().clips[0].id;
    editor.apply(Edit::Delete(Item::Clip(id))).unwrap();
    editor.undo();
    editor.apply(Edit::Delete(Item::Clip(id))).unwrap();
    editor.undo();
    let relocate = Edit::Relocate {
        from: old,
        to: new.clone(),
    };
    editor.apply(relocate).unwrap();

    // Finding a file is no step of its own, and redo stays.
    assert!(editor.can_redo());
    editor.redo();
    assert!(sources(&editor).is_empty());
    editor.undo();
    assert_eq!(sources(&editor), [new]);
    assert!(editor.missing().is_empty());
}
