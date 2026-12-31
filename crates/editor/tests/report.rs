//! Faults are kept in a log of limited size, and the report made of it says nothing
//! private. The log belongs to the whole program, so everything is one test.

mod common;

use editor::{Edit, Editor, ExportError, Text, fault, report, start_log};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Parts of the names and words used below. None may be in the report.
const PRIVATE: [&str; 9] = [
    "Oma",
    "Geburtstag",
    "Hochzeit",
    "Familie",
    "Müller",
    "Urlaub",
    "Geheim",
    "mp4",
    "clint_",
];

fn assert_private(text: &str) {
    for word in PRIVATE {
        assert!(!text.contains(word), "{word:?} is in:\n{text}");
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if let Some(home) = home {
        let home = Path::new(&home);
        assert!(!text.contains(&*home.to_string_lossy()), "{text}");
        let user = home.file_name().unwrap().to_string_lossy();
        let mut words = text.split(|letter: char| !letter.is_alphanumeric());
        assert!(!words.any(|word| word == user), "{user:?} is in:\n{text}");
    }
}

fn log_of(folder: &Path) -> String {
    std::fs::read_to_string(folder.join("clint.log")).unwrap()
}

#[test]
fn the_report_tells_about_faults_but_nothing_private() {
    let dir = common::folder("clint_report Familie Müller");
    let data = dir.join("data");
    start_log(&data, "Test System 1");
    let before = report();
    assert!(before.contains(env!("CARGO_PKG_VERSION")), "{before}");
    assert!(before.contains("System: Test System 1"), "{before}");
    assert!(before.contains("Encoder: not used yet"), "{before}");

    // A film whose files and words are private, exported once well and once not.
    let video = dir.join("Omas Geburtstag.mp4");
    common::video(&video, (320, 180), 10, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    editor
        .apply(Edit::AddText {
            at: Duration::ZERO,
            text: Text {
                words: "Geheim".into(),
                ..Text::default()
            },
        })
        .unwrap();
    let ffmpeg = Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    editor
        .export(dir.join("Hochzeit.mp4"))
        .with_ffmpeg(&ffmpeg)
        .run(&AtomicBool::new(false), |_| {})
        .unwrap();
    // A file is where the folder should be.
    editor
        .save_as(&dir.join("Hochzeit.mp4").join("Urlaub.clint"))
        .unwrap_err();

    // What the ffmpeg program, the system and other libraries say.
    let folder = dir.display();
    let name = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
    for detail in [
        format!(
            "[in#0 @ 0x55] Error opening input file {folder}/Omas Film.mp4.\nError opening output {folder}/Hochzeit 1: No space left on device"
        ),
        "cannot open 'Omas Film': Permission denied (os error 13)".into(),
        "cannot open \"Omas Film\"".into(),
        r"C:\Users\Müller\Omas Film: failed".into(),
        r"cannot read file:///home/Müller/Omas Film".into(),
        "Omas Geburtstag.mp4 is broken".into(),
        "Omas Filme/Urlaub 1 is broken".into(),
        format!("no rights for {name}!"),
        ExportError::CannotWrite {
            detail: format!("{folder}/Geheim"),
        }
        .to_string(),
    ] {
        fault("export", detail);
    }
    fault(
        "graphics",
        "Dimension X value 20000 exceeds the limit of 8192",
    );

    let film = "Grüße an Familie Müller".to_owned();
    let panicked = std::thread::spawn(move || panic!("cannot draw {film}")).join();
    assert!(panicked.is_err());

    let after = report();
    for expected in [
        "Decoder: h264 (",
        "Encoder: ",
        "cannot save: ",
        "No space left on device",
        "Permission denied (os error 13)",
        "Dimension X value 20000 exceeds the limit of 8192",
        "panic: (message left out) at ",
        "report.rs:",
    ] {
        assert!(after.contains(expected), "no {expected:?} in:\n{after}");
    }
    assert!(!after.contains("not used yet"), "{after}");
    assert_private(&after);
    // Someone may pass on the file itself.
    assert_private(&log_of(&data));

    // The same fault over and over is written a few times only.
    for _ in 0..1000 {
        fault("thumbnail", "always the same");
    }
    assert_eq!(log_of(&data).matches("always the same").count(), 5);

    // However many runs there are, two files of limited size remain.
    for run in 0..60 {
        start_log(&data, "Test System 1");
        for number in 0..60 {
            fault("graphics", format!("{run} {number} {}", "x".repeat(400)));
        }
    }
    let mut files: Vec<_> = std::fs::read_dir(&data)
        .unwrap()
        .map(|entry| entry.unwrap())
        .map(|file| (file.file_name(), file.metadata().unwrap().len()))
        .collect();
    files.sort();
    let names: Vec<_> = files.iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["clint.log", "clint.old.log"]);
    assert!(files.iter().all(|(_, size)| *size < 150_000), "{files:?}");
    assert!(report().contains("59 59 xxx"));
    assert!(report().lines().count() < 60);

    // Where nothing can be written, the report has the faults all the same.
    std::fs::remove_dir_all(&data).unwrap();
    std::fs::write(&data, "not a folder").unwrap();
    fault("cannot save", "the drive is full");
    assert!(report().contains("cannot save: the drive is full"));
}
