//! `clint --export film.mp4 a.mp4 b.mp4 …` lines up the videos and exports them without a
//! window. The tests of the packages use it to check an installed app.

use editor::Editor;
use std::error::Error;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Exports and returns the exit code, or `None` if the program was started normally.
pub fn export() -> Option<i32> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != "--export" {
        return None;
    }
    match run(arguments) {
        Ok(()) => Some(0),
        Err(error) => {
            eprintln!("cannot export: {error}");
            Some(1)
        }
    }
}

fn run(mut arguments: impl Iterator<Item = OsString>) -> Result<(), Box<dyn Error>> {
    let target = PathBuf::from(arguments.next().ok_or("no target file given")?);
    let mut editor = Editor::new().map_err(|error| format!("{error:?}"))?;
    let videos: Vec<PathBuf> = arguments.map(PathBuf::from).collect();
    if let Some(error) = editor.add_files(&videos, Duration::ZERO).refused.pop() {
        return Err(error.into());
    }
    editor.export(target).run(&AtomicBool::new(false), |_| {})?;
    Ok(())
}
