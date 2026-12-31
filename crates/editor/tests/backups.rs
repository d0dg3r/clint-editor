//! What a named project held before it became empty can be brought back.

mod common;

use common::{sources, started};
use editor::{Edit, Editor, Item, ProjectError};
use std::path::{Path, PathBuf};

fn video(path: &Path) {
    common::video(path, (64, 36), 30, common::H264, |_, _, _| common::RED);
}

/// A project named `film.clint` with three videos, and the videos.
fn named(test: &str) -> (PathBuf, PathBuf, Vec<PathBuf>, Editor) {
    let dir = common::folder(test);
    let (data, project) = (dir.join("data"), dir.join("film.clint"));
    let videos: Vec<PathBuf> = ["a", "b", "c"]
        .map(|name| dir.join(name).with_extension("mp4"))
        .into();
    let mut editor = started(&data);
    for path in &videos {
        video(path);
        editor.apply(Edit::AddMedia(path.clone())).unwrap();
    }
    editor.save_as(&project).unwrap();
    (data, project, videos, editor)
}

fn delete_all(editor: &mut Editor) {
    while let Some(clip) = editor.layout().clips.first() {
        editor
            .apply(Edit::Delete(vec![Item::Clip(clip.id)]))
            .unwrap();
    }
}

#[test]
fn a_project_emptied_clip_by_clip_is_brought_back_after_a_restart() {
    let (data, project, videos, mut editor) = named("backup_deleted");
    assert!(!editor.can_bring_back());
    delete_all(&mut editor);
    drop(editor);

    let mut editor = started(&data);
    editor.new_project().unwrap();
    assert!(!editor.can_bring_back());
    editor.open(&project).unwrap();
    assert!(editor.layout().clips.is_empty());
    assert!(editor.can_bring_back());
    editor.bring_back().unwrap();

    assert_eq!(sources(&editor), videos);
    assert!(editor.missing().is_empty());
    assert!(!editor.can_bring_back());
    drop(editor);
    // It is saved, and can be undone like any step.
    let mut editor = started(&data);
    assert_eq!(sources(&editor), videos);
    delete_all(&mut editor);
    editor.bring_back().unwrap();
    editor.undo();
    assert!(editor.layout().clips.is_empty());
}

#[test]
fn a_project_emptied_by_undo_is_brought_back() {
    let (data, _, videos, mut editor) = named("backup_undone");
    while editor.undo() {}
    assert!(editor.layout().clips.is_empty());
    drop(editor);

    let mut editor = started(&data);
    editor.bring_back().unwrap();
    assert_eq!(sources(&editor), videos);
}

#[test]
fn another_project_saved_in_its_place_does_not_get_the_backup() {
    let (_, project, _, mut editor) = named("backup_replaced");
    delete_all(&mut editor);
    editor.new_project().unwrap();

    editor.save_as(&project).unwrap();

    assert!(!editor.can_bring_back());
    let nothing = ProjectError::Unreadable { path: project };
    assert_eq!(editor.bring_back(), Err(nothing));
}
