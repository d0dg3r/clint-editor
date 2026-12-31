//! A crash is told at the next start, once, and nothing else is taken for one. Each run is a
//! process of its own: this test program, started again for `a_run` alone.

mod common;

use editor::{Edit, Editor, TitleCard, begin_run, end_run, run_settled, start_log};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const HOW: &str = "CLINT_TEST_RUN";
const DATA: &str = "CLINT_TEST_DATA";

/// Not a test by itself: what a run of the app does.
#[test]
fn a_run() {
    let Ok(how) = std::env::var(HOW) else { return };
    let data = PathBuf::from(std::env::var_os(DATA).unwrap());
    start_log(&data, "Test System");
    let last = begin_run(&data);
    std::fs::write(data.join("said"), format!("{last:?}")).unwrap();
    if how.contains("settled") {
        run_settled();
    }
    match how.trim_start_matches("settled ") {
        "end" => end_run(),
        // The process is gone without a word, as after a panic of the window.
        "panic" => {
            let _ = std::panic::catch_unwind(|| panic!("the window is lost"));
            std::process::exit(101)
        }
        "fault" => unsafe { std::ptr::null_mut::<u8>().add(8).write_volatile(1) },
        "wait" => std::thread::sleep(Duration::from_secs(60)),
        other => panic!("{other}"),
    }
}

fn start(data: &Path, how: &str) -> Child {
    let _ = std::fs::remove_file(data.join("said"));
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_run"])
        .env(HOW, how)
        .env(DATA, data)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Runs the app until it ends and returns what it said about the run before.
fn run(data: &Path, how: &str) -> String {
    start(data, how).wait().unwrap();
    said(data)
}

fn said(data: &Path) -> String {
    let begun = Instant::now();
    loop {
        match std::fs::read_to_string(data.join("said")) {
            Ok(said) if !said.is_empty() => return said,
            _ if begun.elapsed() > Duration::from_secs(20) => panic!("the run did not begin"),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

fn data(test: &str) -> PathBuf {
    let data = common::folder(test).join("data");
    std::fs::create_dir_all(&data).unwrap();
    data
}

/// The files of runs that did not end as they should, or go on.
fn left(data: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(data.join("runs")).unwrap();
    files.map(|file| file.unwrap().path()).collect()
}

#[test]
fn a_crash_is_told_once_with_its_reason_in_the_log() {
    let data = data("crash_once");
    let log = || std::fs::read_to_string(data.join("clint.log")).unwrap();
    assert_eq!(run(&data, "settled end"), "Ended");
    assert_eq!(run(&data, "settled panic"), "Ended");
    assert_eq!(run(&data, "settled end"), "Crashed");
    assert!(log().contains("panic: the window is lost at "), "{}", log());
    assert_eq!(run(&data, "settled fault"), "Ended");
    assert_eq!(run(&data, "settled end"), "Crashed");
    let reason = if cfg!(windows) {
        "the last run ended unexpectedly: exception 0xC0000005"
    } else {
        "the last run ended unexpectedly: SIGSEGV"
    };
    assert!(log().contains(reason), "{}", log());
    assert_eq!(run(&data, "end"), "Ended");
    assert!(left(&data).is_empty());
}

#[test]
fn only_crashes_soon_after_the_start_add_up() {
    let data = data("crash_loop");
    assert_eq!(run(&data, "panic"), "Ended");
    assert_eq!(run(&data, "panic"), "Crashed");
    assert_eq!(run(&data, "panic"), "KeptCrashing");
    assert_eq!(run(&data, "settled panic"), "KeptCrashing");
    assert_eq!(run(&data, "settled panic"), "Crashed");
    assert_eq!(run(&data, "end"), "Crashed");
    assert_eq!(run(&data, "end"), "Ended");
}

#[test]
fn a_second_app_and_the_end_of_the_session_are_no_crash() {
    let data = data("crash_session");
    let mut first = start(&data, "wait");
    assert_eq!(said(&data), "Ended");
    assert_eq!(run(&data, "end"), "Ended");
    // Killed by the system, which shuts down.
    first.kill().unwrap();
    first.wait().unwrap();
    let [file] = &left(&data)[..] else {
        panic!("{:?}", left(&data))
    };
    let noted = std::fs::read_to_string(file).unwrap();
    let mut lines: Vec<&str> = noted.lines().collect();
    // The start of the computer on Linux, the logon on Windows.
    lines[usize::from(cfg!(windows))] = "another";
    std::fs::write(file, lines.join("\n")).unwrap();
    assert_eq!(run(&data, "end"), "Ended");

    // Killed in the same session, as by the system when memory runs out.
    let mut killed = start(&data, "wait");
    said(&data);
    killed.kill().unwrap();
    killed.wait().unwrap();
    assert_eq!(run(&data, "end"), "Crashed");
}

#[cfg(unix)]
#[test]
fn an_app_that_is_asked_to_end_did_not_crash() {
    let data = data("crash_asked");
    for signal in ["-TERM", "-HUP", "-INT"] {
        let mut asked = start(&data, "wait");
        said(&data);
        let id = asked.id().to_string();
        Command::new("kill").args([signal, &id]).status().unwrap();
        assert!(!asked.wait().unwrap().success());
        assert_eq!(run(&data, "end"), "Ended", "{signal}");
    }
}

#[test]
fn a_project_that_may_crash_the_app_is_left_among_the_recent_ones() {
    let folder = common::folder("crash_anew");
    let (data, holiday) = (folder.join("data"), folder.join("holiday.clint"));
    let card = |editor: &mut Editor| {
        editor
            .apply(Edit::InsertTitleCard {
                playhead: Duration::ZERO,
                card: TitleCard::default(),
            })
            .unwrap();
        editor.finish_saving().unwrap();
    };
    let mut editor = Editor::new().unwrap();
    editor.resume(&data).unwrap();
    card(&mut editor);
    editor.save_as(&holiday).unwrap();
    drop(editor);
    let before = std::fs::read(&holiday).unwrap();

    let mut editor = Editor::new().unwrap();
    editor.start_anew(&data);
    assert!(editor.layout().clips.is_empty());
    assert_eq!(editor.project_name(), None);
    let recent = editor.recent_projects();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].path, holiday);
    // What is done now goes into a draft of its own.
    card(&mut editor);
    assert_eq!(std::fs::read(&holiday).unwrap(), before);
    drop(editor);

    // The next start stays away from it, too.
    let mut editor = Editor::new().unwrap();
    editor.resume(&data).unwrap();
    assert_eq!(editor.project_name(), None);
    assert_eq!(editor.layout().clips.len(), 1);
    editor.open(&holiday).unwrap();
    assert_eq!(editor.layout().clips.len(), 1);
}
