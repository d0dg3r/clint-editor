//! `clint --export film.mp4 a.mp4 b.mp4 …` lines up the videos and exports them without a
//! window. The tests of the packages use it to check an installed app.
//!
//! `clint --mcp` is the stdio bridge of an MCP host. It talks to the open window and does
//! not open the project.
//!
//! `clint holiday.clint` opens a project; file managers start the app like this.

use editor::Editor;
use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// What the names of project files end with.
pub const EXTENSION: &str = "clint";

/// Exports and returns the exit code, or `None` if the program was started normally.
pub fn export() -> Option<i32> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != "--export" {
        return None;
    }
    match run(arguments) {
        Ok(()) => Some(0),
        Err(error) => {
            editor::fault("cannot export", error);
            Some(1)
        }
    }
}

/// The project the program was started with, if any.
pub fn project() -> Option<PathBuf> {
    let mut files = std::env::args_os().skip(1).map(PathBuf::from);
    files.find(|file| is_project(file))
}

/// Whether the file is a project, by its name.
pub fn is_project(file: &Path) -> bool {
    file.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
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
