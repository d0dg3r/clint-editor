//! Where a spoken comment's recording is kept: in the data folder while the project is a
//! draft, and in a folder beside the project file once it has a name.

use crate::{EditError, Editor, OpenError, log};
use std::path::{Path, PathBuf};

impl Editor {
    /// The folder that belongs to the open project, if it is kept anywhere.
    pub(crate) fn recordings_folder(&self) -> Option<PathBuf> {
        let file = self.file.as_ref()?;
        let stem = file.file_stem()?.to_str()?;
        if self.is_draft(file) {
            Some(
                self.data_folder
                    .as_ref()?
                    .join(format!("{stem}-recordings")),
            )
        } else {
            Some(file.parent()?.join(format!("{stem}-recordings")))
        }
    }

    /// Copies a recording into the project's folder when there is one. Without a folder the
    /// file stays where it is.
    pub(crate) fn keep_recording(&mut self, path: PathBuf) -> Result<PathBuf, EditError> {
        let Some(folder) = self.recordings_folder() else {
            return Ok(path);
        };
        if path.parent() == Some(folder.as_path()) {
            return Ok(path);
        }
        let cannot = || EditError::CannotOpen {
            path: path.clone(),
            reason: OpenError::Unreadable,
        };
        std::fs::create_dir_all(&folder).map_err(|_| cannot())?;
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("wav");
        let dest = (1..)
            .map(|number| folder.join(format!("comment-{number}.{extension}")))
            .find(|dest| !dest.exists())
            .expect("there is a free number");
        std::fs::copy(&path, &dest).map_err(|_| cannot())?;
        self.found.insert(dest.clone());
        Ok(dest)
    }

    /// Takes the recordings with the project when it is named or saved somewhere else.
    pub(crate) fn take_recordings_along(&mut self, from: Option<PathBuf>) {
        let (Some(from), Some(to)) = (from, self.recordings_folder()) else {
            return;
        };
        if from == to || !from.is_dir() {
            return;
        }
        if let Err(error) = std::fs::create_dir_all(&to) {
            log::fault_with("cannot keep recordings in", &to, error);
            return;
        }
        let Ok(entries) = std::fs::read_dir(&from) else {
            return;
        };
        for entry in entries.flatten() {
            let source = entry.path();
            if !source.is_file() {
                continue;
            }
            let dest = to.join(entry.file_name());
            if let Err(error) = move_file(&source, &dest) {
                log::fault_with("cannot move", &source, error);
                continue;
            }
            self.moved(&source, &dest, None);
            self.found.remove(&source);
            self.found.insert(dest);
        }
        let _ = std::fs::remove_dir(&from);
    }
}

fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
    }
}
