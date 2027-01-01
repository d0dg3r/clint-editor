//! Projects on disk: saving, reopening, missing originals and newer versions.

mod common;

use common::{sources, started};
use editor::{Edit, EditError, Editor, OpenError, PictureError, ProjectError, SaveState, Size};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn clip_video(path: &Path, colour: [u8; 3]) {
    common::video(path, (320, 180), 30, common::H264, move |_, _, _| colour);
}

#[test]
fn a_named_project_is_reopened_as_it_was_left() {
    let dir = common::folder("reopened");
    let (red, blue) = (dir.join("red.mp4"), dir.join("blue.mp4"));
    clip_video(&red, common::RED);
    clip_video(&blue, common::BLUE);
    let project = dir.join("holiday.clint");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(red)).unwrap();
    editor.save_as(&project).unwrap();
    // A change after naming is saved by itself.
    editor.apply(Edit::AddMedia(blue)).unwrap();
    let left = editor.layout();
    drop(editor);

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();

    assert_eq!(editor.layout().clips, left.clips);
    assert_eq!(editor.layout().length, left.length);
    assert_eq!(editor.project_name().as_deref(), Some("holiday"));
}

const PREVIEW: Size = Size {
    width: 320,
    height: 180,
};

/// The files in a folder.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
        .unwrap_or_default();
    files.retain(|path: &PathBuf| path.is_file());
    files.sort();
    files
}

fn colour_at_time(editor: &mut Editor, seconds: f64) -> [u8; 3] {
    let time = Duration::from_secs_f64(seconds);
    common::colour_at(&editor.picture_at(time, PREVIEW).unwrap(), 160, 90)
}

#[test]
fn a_project_without_a_name_is_found_again_after_a_restart() {
    let dir = common::folder("unnamed");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let data = dir.join("data");

    let mut editor = started(&data);
    assert!(editor.layout().clips.is_empty());
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    assert_eq!(editor.save_status().wait(), SaveState::Saved);
    drop(editor);

    let editor = started(&data);
    assert_eq!(sources(&editor), [red]);
    assert_eq!(editor.project_name(), None);
}

#[test]
fn naming_a_project_moves_it_and_the_next_start_continues_there() {
    let dir = common::folder("naming");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let data = dir.join("data");
    let named = dir.join("elsewhere").join("Summer.clint");
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(red.clone())).unwrap();

    editor.save_as(&named).unwrap();

    assert!(named.exists());
    assert_eq!(
        files_in(&data)
            .iter()
            .filter(|f| f.ends_with("unnamed.clint"))
            .count(),
        0
    );
    drop(editor);
    let mut editor = started(&data);
    assert_eq!(editor.project_name().as_deref(), Some("Summer"));
    assert_eq!(sources(&editor), std::slice::from_ref(&red));
    editor.new_project().unwrap();
    assert!(editor.layout().clips.is_empty());
    assert_eq!(editor.project_name(), None);
    drop(editor);
    assert_eq!(started(&data).project_name(), None);
}

#[test]
fn opening_another_project_keeps_the_draft_reachable() {
    let dir = common::folder("left_behind");
    let (red, blue) = (dir.join("red.mp4"), dir.join("blue.mp4"));
    clip_video(&red, common::RED);
    clip_video(&blue, common::BLUE);
    let named = dir.join("other.clint");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(blue.clone())).unwrap();
    editor.save_as(&named).unwrap();
    drop(editor);
    let mut editor = started(&dir.join("data"));
    editor.apply(Edit::AddMedia(red.clone())).unwrap();

    editor.open(&named).unwrap();

    assert_eq!(sources(&editor), [blue]);
    let recent = editor.recent_projects();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].name, None);
    let begin = editor::ClipKind::Video {
        source: red.clone(),
    };
    assert_eq!(recent[0].begins_with, Some(begin));
    editor.open(&recent[0].path).unwrap();
    assert_eq!(sources(&editor), [red]);
    assert_eq!(editor.project_name(), None);
    // Now the other one is there to go back to.
    let names: Vec<_> = editor
        .recent_projects()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, [Some("other".to_owned())]);
}

#[test]
fn a_new_project_leaves_the_drafts_before_it_alone() {
    let dir = common::folder("drafts");
    let data = dir.join("data");
    let mut editor = started(&data);
    for number in 1..=3 {
        for _ in 0..number {
            editor.apply(title_card()).unwrap();
        }
        editor.new_project().unwrap();
        assert!(editor.layout().clips.is_empty());
        assert_eq!(editor.recent_projects().len(), number);
    }
    // One without anything in it is not kept.
    editor.new_project().unwrap();
    assert_eq!(editor.recent_projects().len(), 3);

    let mut clips: Vec<usize> = Vec::new();
    for draft in editor.recent_projects() {
        editor.open(&draft.path).unwrap();
        clips.push(editor.layout().clips.len());
    }
    clips.sort();
    assert_eq!(clips, [1, 2, 3]);

    // The next start continues with the one that was open last.
    let last = editor.layout().clips;
    drop(editor);
    assert_eq!(started(&data).layout().clips, last);

    // Also from a data folder that was moved.
    let moved = dir.join("moved");
    std::fs::rename(&data, &moved).unwrap();
    assert_eq!(started(&moved).layout().clips, last);
}

#[test]
fn a_draft_is_deleted_without_the_files_in_it() {
    let dir = common::folder("delete_draft");
    let data = dir.join("data");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    editor.new_project().unwrap();
    editor.apply(title_card()).unwrap();
    editor.new_project().unwrap();
    let recent = editor.recent_projects();
    let with_red = editor::ClipKind::Video {
        source: red.clone(),
    };
    let (gone, kept): (Vec<_>, Vec<_>) =
        (recent.into_iter()).partition(|draft| draft.begins_with == Some(with_red.clone()));

    editor.delete_draft(&gone[0].path).unwrap();

    assert_eq!(editor.recent_projects(), kept);
    assert!(red.exists());
    drop(editor);
    assert_eq!(started(&data).recent_projects(), kept);
}

#[test]
fn only_drafts_that_no_one_has_open_are_deleted() {
    let dir = common::folder("delete_refused");
    let data = dir.join("data");
    let named = dir.join("named.clint");
    let mut editor = started(&data);
    editor.save_as(&named).unwrap();
    editor.new_project().unwrap();
    editor.apply(title_card()).unwrap();
    editor.finish_saving().unwrap();
    let open = data.join("unnamed.clint");
    assert!(open.exists());
    let mut second = Editor::new().unwrap();
    assert!(second.resume(&data).is_err());

    let in_use = Err(ProjectError::InUse { path: None });
    assert_eq!(editor.delete_draft(&open), in_use);
    assert_eq!(second.delete_draft(&open), in_use);
    let note = data.join("last-project");
    for path in [named, note] {
        let refused = ProjectError::CannotDelete { path: path.clone() };
        assert_eq!(editor.delete_draft(&path), Err(refused));
        assert!(path.exists());
    }
    assert!(open.exists());
}

#[test]
fn a_new_project_is_still_open_after_a_restart() {
    let dir = common::folder("new_restart");
    let data = dir.join("data");
    let mut editor = started(&data);
    editor.apply(title_card()).unwrap();
    editor.new_project().unwrap();
    drop(editor);

    let editor = started(&data);

    assert!(editor.layout().clips.is_empty());
    assert_eq!(editor.recent_projects().len(), 1);
}

#[test]
fn projects_that_are_gone_are_not_offered() {
    let dir = common::folder("recent_gone");
    let (one, two) = (dir.join("one.clint"), dir.join("two.clint"));
    let mut editor = started(&dir.join("data"));
    editor.save_as(&one).unwrap();
    editor.save_as(&two).unwrap();
    editor.new_project().unwrap();
    assert_eq!(editor.recent_projects().len(), 2);

    std::fs::remove_file(&one).unwrap();

    let paths: Vec<_> = editor
        .recent_projects()
        .into_iter()
        .map(|p| p.path)
        .collect();
    assert_eq!(paths, [two]);
}

#[test]
fn the_project_is_readable_json_that_only_refers_to_the_originals() {
    let dir = common::folder("readable");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let original = std::fs::read(&red).unwrap();
    let project = dir.join("film.clint");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    editor.save_as(&project).unwrap();

    let text = std::fs::read_to_string(&project).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();

    assert!(text.lines().count() > 5, "{text}");
    assert_eq!(json["version"], 6);
    assert_eq!(json["main_track"][0]["source"], red.to_str().unwrap());
    assert!(text.len() < 1000);
    assert_eq!(std::fs::read(&red).unwrap(), original);
}

#[test]
fn a_save_replaces_the_file_as_a_whole() {
    let dir = common::folder("replaced");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let project = dir.join("film.clint");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    editor.save_as(&project).unwrap();
    let before = std::fs::read(&project).unwrap();
    // A second name for the same data on disk shows whether it was written into.
    let witness = dir.join("witness");
    std::fs::hard_link(&project, &witness).unwrap();

    editor.apply(Edit::AddMedia(red)).unwrap();
    assert_eq!(editor.save_status().wait(), SaveState::Saved);

    assert_eq!(std::fs::read(&witness).unwrap(), before);
    assert_ne!(std::fs::read(&project).unwrap(), before);
}

#[test]
fn a_save_that_does_not_work_leaves_the_previous_version() {
    let dir = common::folder("interrupted");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let project = dir.join("film.clint");
    let other = dir.join("other.clint");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    editor.save_as(&project).unwrap();
    editor.save_as(&other).unwrap();
    editor.open(&project).unwrap();
    let before = std::fs::read(&project).unwrap();
    // The new version is first written here, which a folder of that name prevents.
    let in_the_way = dir.join("film.clint.tmp");
    std::fs::create_dir(&in_the_way).unwrap();

    editor.apply(Edit::AddMedia(red)).unwrap();

    assert_eq!(editor.save_status().wait(), SaveState::Failed);
    assert_eq!(std::fs::read(&project).unwrap(), before);
    // Leaving would lose the change.
    assert_eq!(editor.open(&other), Err(ProjectError::Unsaved));
    assert_eq!(editor.layout().clips.len(), 2);
    // Storing it elsewhere gets out of this.
    editor.save_as(&dir.join("rescued.clint")).unwrap();
    assert_eq!(editor.save_status().state(), SaveState::Saved);
    editor.open(&other).unwrap();
}

#[test]
fn a_project_from_a_newer_version_is_refused_and_stays_unchanged() {
    let dir = common::folder("newer");
    let newer = dir.join("newer.clint");
    let contents = r#"{ "version": 7, "tracks": { "something": "new" } }"#;
    std::fs::write(&newer, contents).unwrap();
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let mut editor = started(&dir.join("data"));
    editor.apply(Edit::AddMedia(red.clone())).unwrap();

    let refused = editor.open(&newer);

    assert_eq!(
        refused,
        Err(ProjectError::NewerVersion {
            path: newer.clone()
        })
    );
    // The project that was open still is, and changes go there.
    assert_eq!(sources(&editor), std::slice::from_ref(&red));
    editor.apply(Edit::AddMedia(red)).unwrap();
    drop(editor);
    assert_eq!(std::fs::read_to_string(&newer).unwrap(), contents);
    assert_eq!(started(&dir.join("data")).layout().clips.len(), 2);
}

#[test]
fn an_unnamed_project_from_a_newer_version_is_not_written_over() {
    let dir = common::folder("newer_unnamed");
    let data = dir.join("data");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    drop(editor);
    let [unnamed] = files_in(&data).try_into().unwrap();
    let contents = std::fs::read_to_string(&unnamed)
        .unwrap()
        .replace("\"version\": 6", "\"version\": 7");
    std::fs::write(&unnamed, &contents).unwrap();

    let mut editor = Editor::new().unwrap();
    let refused = editor.resume(&data);

    assert_eq!(
        refused,
        Err(ProjectError::NewerVersion {
            path: unnamed.clone()
        })
    );
    editor.apply(Edit::AddMedia(red)).unwrap();
    // It goes to a draft of its own.
    assert_eq!(editor.save_status().wait(), SaveState::Saved);
    drop(editor);
    assert_eq!(std::fs::read_to_string(&unnamed).unwrap(), contents);
}

#[test]
fn a_last_project_that_is_gone_is_reported_and_tried_again_next_time() {
    let dir = common::folder("gone");
    let data = dir.join("data");
    let named = dir.join("film.clint");
    let away = dir.join("unplugged");
    let mut editor = started(&data);
    editor.save_as(&named).unwrap();
    drop(editor);
    std::fs::rename(&named, &away).unwrap();

    let mut editor = Editor::new().unwrap();
    let refused = editor.resume(&data);

    assert_eq!(
        refused,
        Err(ProjectError::Unreadable {
            path: named.clone()
        })
    );
    assert_eq!(editor.project_name(), None);
    drop(editor);
    std::fs::rename(&away, &named).unwrap();
    assert_eq!(started(&data).project_name().as_deref(), Some("film"));
}

#[test]
fn a_file_that_is_no_project_is_refused_and_stays_unchanged() {
    let dir = common::folder("no_project");
    let file = dir.join("notes.clint");
    let mut editor = Editor::new().unwrap();

    for contents in [
        "shopping list",
        "{}",
        r#"{ "version": 1, "main_track": 3 }"#,
    ] {
        std::fs::write(&file, contents).unwrap();

        let refused = editor.open(&file);

        assert_eq!(
            refused,
            Err(ProjectError::Unreadable { path: file.clone() }),
            "{contents}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), contents);
    }
}

/// A saved project of a red and a blue clip of one second each, in `dir/originals`.
fn red_and_blue(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let originals = dir.join("originals");
    std::fs::create_dir(&originals).unwrap();
    let (red, blue) = (originals.join("red.mp4"), originals.join("blue.mp4"));
    clip_video(&red, common::RED);
    clip_video(&blue, common::BLUE);
    let project = dir.join("film.clint");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    editor.apply(Edit::AddMedia(blue.clone())).unwrap();
    editor.save_as(&project).unwrap();
    (project, red, blue)
}

#[test]
fn a_project_with_a_missing_original_opens_and_can_be_edited() {
    let dir = common::folder("missing_original");
    let (project, red, blue) = red_and_blue(&dir);
    let kept = dir.join("kept.mp4");
    std::fs::rename(&red, &kept).unwrap();
    let green = dir.join("green.mp4");
    clip_video(&green, common::GREEN);
    let mut editor = Editor::new().unwrap();

    editor.open(&project).unwrap();

    assert_eq!(editor.missing(), std::slice::from_ref(&red));
    assert_eq!(editor.layout().length, Duration::from_secs(2));
    assert_eq!(
        editor.picture_at(Duration::ZERO, PREVIEW).unwrap_err(),
        PictureError::Missing { path: red.clone() }
    );
    editor.apply(Edit::AddMedia(green.clone())).unwrap();
    common::assert_colour(
        &editor
            .picture_at(Duration::from_millis(2500), PREVIEW)
            .unwrap(),
        160,
        90,
        common::GREEN,
    );
    drop(editor);
    // Nobody answered the question; nothing is lost.
    std::fs::rename(&kept, &red).unwrap();
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert!(editor.missing().is_empty());
    assert_eq!(sources(&editor), [red, blue, green]);
}

#[test]
fn a_missing_original_is_found_at_its_new_location() {
    let dir = common::folder("relocated");
    let (project, red, _) = red_and_blue(&dir);
    let moved = dir.join("renamed.mp4");
    std::fs::rename(&red, &moved).unwrap();
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();

    let wrong = dir.join("film.clint");
    assert_eq!(
        editor.apply(Edit::Relocate {
            from: red.clone(),
            to: wrong.clone()
        }),
        Err(EditError::CannotOpen {
            path: wrong,
            reason: OpenError::Unreadable
        })
    );
    assert_eq!(editor.missing(), std::slice::from_ref(&red));
    editor
        .apply(Edit::Relocate {
            from: red,
            to: moved.clone(),
        })
        .unwrap();

    assert!(editor.missing().is_empty());
    let colour = colour_at_time(&mut editor, 0.5);
    assert!(colour[0] > 200 && colour[2] < 50, "{colour:?}");
    drop(editor);
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert!(editor.missing().is_empty());
    assert_eq!(sources(&editor)[0], moved);
}

#[test]
fn finding_one_file_of_a_moved_folder_finds_the_others() {
    let dir = common::folder("moved_folder");
    let (project, red, blue) = red_and_blue(&dir);
    let new = dir.join("new place");
    std::fs::rename(dir.join("originals"), &new).unwrap();
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert_eq!(editor.missing(), [red.clone(), blue]);

    editor
        .apply(Edit::Relocate {
            from: red,
            to: new.join("red.mp4"),
        })
        .unwrap();

    assert!(editor.missing().is_empty());
    assert_eq!(
        sources(&editor),
        [new.join("red.mp4"), new.join("blue.mp4")]
    );
}

/// Projects saved before there were photos name no kind: their clips are videos.
#[test]
fn a_clip_without_a_kind_in_the_file_is_a_video() {
    let dir = common::folder("without_kind");
    let red = dir.join("red.mp4");
    clip_video(&red, common::RED);
    let project = dir.join("old.clint");
    let old = serde_json::json!({
        "version": 1,
        "main_track": [{ "id": 1, "source": red, "length_us": 1_000_000 }],
        "next_id": 1,
    });
    std::fs::write(&project, old.to_string()).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();

    let kind = editor.layout().clips[0].kind.clone();
    assert_eq!(kind, editor::ClipKind::Video { source: red });
    assert!(colour_at_time(&mut editor, 0.0)[0] > 200);
}

#[test]
fn a_project_is_never_saved_over_a_file_it_uses() {
    let dir = common::folder("save_over_source");
    let (red, blue) = (dir.join("red.mp4"), dir.join("blue.mp4"));
    clip_video(&red, common::RED);
    clip_video(&blue, common::BLUE);
    let mut editor = started(&dir.join("data"));
    editor.apply(Edit::AddMedia(red.clone())).unwrap();
    let second = editor.apply(Edit::AddMedia(blue.clone())).unwrap().unwrap();
    // Undo would bring a deleted clip back, so its file counts too.
    editor.apply(Edit::Delete(vec![second])).unwrap();

    for original in [&red, &blue] {
        let before = std::fs::read(original).unwrap();

        let refused = editor.save_as(original);

        assert_eq!(
            refused,
            Err(ProjectError::FileOfTheFilm {
                path: original.clone()
            })
        );
        assert_eq!(std::fs::read(original).unwrap(), before);
    }
    assert_eq!(editor.project_name(), None);
}

/// Saving fails while a folder stands where the file is written first.
fn block_saving(data: &Path) -> PathBuf {
    let blocker = data.join("unnamed.clint.tmp");
    std::fs::create_dir_all(&blocker).unwrap();
    blocker
}

fn title_card() -> Edit {
    Edit::InsertTitleCard {
        playhead: Duration::ZERO,
        card: editor::TitleCard::default(),
    }
}

#[test]
fn work_without_files_is_not_left_behind_after_a_failed_save() {
    let dir = common::folder("unsaved_titles");
    let data = dir.join("data");
    let other = dir.join("other.clint");
    Editor::new().unwrap().save_as(&other).unwrap();
    let mut editor = started(&data);
    let blocker = block_saving(&data);
    editor.apply(title_card()).unwrap();

    assert_eq!(editor.open(&other), Err(ProjectError::Unsaved));
    assert_eq!(editor.new_project(), Err(ProjectError::Unsaved));
    assert_eq!(editor.finish_saving(), Err(ProjectError::Unsaved));
    assert_eq!(editor.layout().clips.len(), 1);

    // Once it works again, leaving saves what is there.
    std::fs::remove_dir(blocker).unwrap();
    assert_eq!(editor.finish_saving(), Ok(()));
    assert_eq!(editor.save_status().state(), SaveState::Saved);
    drop(editor);
    assert_eq!(started(&data).layout().clips.len(), 1);
}

#[test]
fn an_empty_film_can_be_left_although_it_was_not_saved() {
    let dir = common::folder("unsaved_empty");
    let data = dir.join("data");
    let mut editor = started(&data);
    block_saving(&data);
    let card = editor.apply(title_card()).unwrap().unwrap();
    editor.apply(Edit::Delete(vec![card])).unwrap();

    assert_eq!(editor.finish_saving(), Ok(()));
}

/// The first start of all makes the data folder, here behind a link: both apps have to
/// take its two paths for the same project.
#[cfg(unix)]
#[test]
fn a_second_app_is_kept_out_at_the_first_start_too() {
    let dir = common::folder("two_apps_link");
    std::fs::create_dir(dir.join("real")).unwrap();
    std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
    let data = dir.join("link/data");
    let _first = started(&data);

    let mut second = Editor::new().unwrap();
    assert_eq!(
        second.resume(&data),
        Err(ProjectError::InUse { path: None })
    );
}

#[test]
fn a_second_app_does_not_take_over_the_open_project() {
    let dir = common::folder("two_apps");
    let data = dir.join("data");
    let mut first = started(&data);
    first.apply(title_card()).unwrap();

    let mut second = Editor::new().unwrap();
    assert_eq!(
        second.resume(&data),
        Err(ProjectError::InUse { path: None })
    );

    // It has a draft of its own.
    assert!(second.layout().clips.is_empty());
    second.apply(title_card()).unwrap();
    second.apply(title_card()).unwrap();
    assert_eq!(second.finish_saving(), Ok(()));
    assert_eq!(first.save_status().wait(), SaveState::Saved);
    let saved = std::fs::read_to_string(data.join("unnamed.clint")).unwrap();
    assert_eq!(saved.matches("title_card").count(), 1, "{saved}");

    let own = dir.join("own.clint");
    second.save_as(&own).unwrap();
    assert_eq!(
        first.open(&own),
        Err(ProjectError::InUse {
            path: Some(own.clone())
        })
    );
    assert_eq!(
        first.save_as(&own),
        Err(ProjectError::InUse {
            path: Some(own.clone())
        })
    );
    // Gone with its app.
    drop(second);
    first.open(&own).unwrap();
    assert_eq!(first.layout().clips.len(), 2);
    // Opening what is open already is no conflict.
    first.open(&own).unwrap();
}

#[test]
fn a_second_app_leaves_the_named_project_of_the_first_alone() {
    let dir = common::folder("two_apps_named");
    let data = dir.join("data");
    let named = dir.join("Summer.clint");
    let mut first = started(&data);
    first.save_as(&named).unwrap();

    let mut second = Editor::new().unwrap();

    assert_eq!(
        second.resume(&data),
        Err(ProjectError::InUse {
            path: Some(named.clone())
        })
    );
    assert_eq!(second.project_name(), None);
    assert!(matches!(
        second.open(&named),
        Err(ProjectError::InUse { .. })
    ));
    // The first one is closed: the next start continues there.
    drop(first);
    drop(second);
    assert_eq!(started(&data).project_name().as_deref(), Some("Summer"));
}

#[test]
fn a_damaged_unnamed_project_is_set_aside_and_a_new_one_works() {
    let dir = common::folder("damaged_unnamed");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("unnamed.clint"), "{ half a fi").unwrap();
    let kept = data.join("unnamed-damaged-1.clint");

    let mut editor = Editor::new().unwrap();
    let resumed = editor.resume(&data);

    assert_eq!(resumed, Err(ProjectError::Damaged { kept: kept.clone() }));
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{ half a fi");
    editor.apply(title_card()).unwrap();
    assert_eq!(editor.save_status().wait(), SaveState::Saved);
    drop(editor);
    assert_eq!(started(&data).layout().clips.len(), 1);

    // A second one does not replace the first.
    std::fs::write(data.join("unnamed.clint"), "again").unwrap();
    let second = data.join("unnamed-damaged-2.clint");
    assert_eq!(
        Editor::new().unwrap().resume(&data),
        Err(ProjectError::Damaged { kept: second })
    );
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{ half a fi");
}

/// Some network drives cannot make a folder durable, although the file is saved.
#[cfg(unix)]
#[test]
fn a_save_stands_although_its_folder_cannot_be_synced() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = common::folder("unsyncable");
    let folder = dir.join("drive");
    std::fs::create_dir(&folder).unwrap();
    // Files can be written there, but the folder cannot be opened to sync it.
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o300)).unwrap();
    let mut editor = Editor::new().unwrap();

    let saved = editor.save_as(&folder.join("film.clint"));

    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(saved, Ok(()));
}

#[test]
fn a_file_that_goes_missing_while_the_project_is_open_can_be_looked_for() {
    let dir = common::folder("missing_while_open");
    let (project, red, _) = red_and_blue(&dir);
    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert!(!editor.look_for_files());
    let moved = dir.join("moved.mp4");
    std::fs::rename(&red, &moved).unwrap();

    assert!(editor.look_for_files());

    assert_eq!(editor.missing(), std::slice::from_ref(&red));
    assert_eq!(
        editor.picture_at(Duration::ZERO, PREVIEW).unwrap_err(),
        PictureError::Missing { path: red.clone() }
    );
    // And one that comes back is used again.
    std::fs::rename(&moved, &red).unwrap();
    assert!(editor.look_for_files());
    assert!(editor.missing().is_empty());
    editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
}
