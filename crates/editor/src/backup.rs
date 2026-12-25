//! What a named project held before it became empty. Every change is saved at once, also
//! the one that removes the last clip, so without this the work would be gone for good
//! once undo is.

use crate::claim::number;
use crate::project_file;
use crate::{Editor, ProjectError};
use std::path::{Path, PathBuf};

const FOLDER: &str = "backups";

impl Editor {
    /// Where the backup of a named project lies. A draft has none: the user never saved it.
    fn backup_of(&self, project: &Path) -> Option<PathBuf> {
        if self.is_draft(project) {
            return None;
        }
        let folder = self.data_folder.as_ref()?.join(FOLDER);
        Some(folder.join(format!("{:016x}.clint", number(project))))
    }

    /// Keeps what an empty project held before, if this session knows. Done before the empty
    /// project is written, and without the saver, so that there is always one of the two.
    pub(crate) fn keep_backup(&self) {
        if !self.project.is_empty() {
            return;
        }
        let Some(before) = self.history.before_empty() else {
            return;
        };
        let Some(backup) = self.file.as_ref().and_then(|file| self.backup_of(file)) else {
            return;
        };
        let written = project_file::encode(before)
            .and_then(|contents| project_file::replace(&backup, &contents));
        if let Err(error) = written {
            eprintln!("cannot write {}: {error}", backup.display());
        }
    }

    /// Before another project is saved as `project`: the backup there is not of this one.
    pub(crate) fn drop_backup(&self, project: &Path) {
        if let Some(backup) = self.backup_of(project) {
            let _ = std::fs::remove_file(backup);
        }
    }

    /// The backup of the open project, if that is empty and has one.
    fn backup(&self) -> Option<PathBuf> {
        let file = self.file.as_ref().filter(|_| self.project.is_empty())?;
        self.backup_of(file).filter(|backup| backup.is_file())
    }

    /// Whether the open project is empty and `bring_back` can fill it again.
    pub fn can_bring_back(&self) -> bool {
        self.backup().is_some()
    }

    /// Fills the open, empty project with what it held before it became empty. Can be undone.
    /// `Unreadable` if there is no such backup.
    pub fn bring_back(&mut self) -> Result<(), ProjectError> {
        let unreadable = || ProjectError::Unreadable {
            path: self.file.clone().unwrap_or_default(),
        };
        let backup = self.backup().ok_or_else(unreadable)?;
        let mut project = project_file::read(&backup).map_err(|_| unreadable())?;
        project.keep_names_of(&self.project);
        let empty = std::mem::replace(&mut self.project, project);
        self.history.record(empty, &self.project);
        self.find_sources();
        self.changed();
        Ok(())
    }
}
