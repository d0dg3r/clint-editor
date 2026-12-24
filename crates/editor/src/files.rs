//! Which project the editor works on and where it is kept.
//!
//! A project without a name lives in the app's data folder, next to a note of the project
//! that was open last.

use crate::claim::{Claim, Taken};
use crate::history::History;
use crate::project::Project;
use crate::project_file::{self, ReadError};
use crate::{Editor, SaveState};
use std::path::{Path, PathBuf, absolute};

const UNNAMED: &str = "unnamed.clint";
const LAST: &str = "last-project";

/// Why a project was not opened or saved. No file was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
    /// The file is missing, cannot be read or is no project.
    Unreadable {
        path: PathBuf,
    },
    /// The file was written by a newer version of the app.
    NewerVersion {
        path: PathBuf,
    },
    CannotSave {
        path: PathBuf,
    },
    /// The project was not saved over one of the files it uses, which are never changed.
    FileOfTheFilm {
        path: PathBuf,
    },
    /// The project without a name could not be understood. It now lies at `kept`, and an
    /// empty one is open.
    Damaged {
        kept: PathBuf,
    },
    /// Another app has the project open. `path` is `None` for the project without a name.
    InUse {
        path: Option<PathBuf>,
    },
    /// The open project has changes that could not be saved and would be lost.
    Unsaved,
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::Unreadable { path } => write!(f, "cannot read {}", path.display()),
            ProjectError::NewerVersion { path } => {
                write!(f, "{} is from a newer version", path.display())
            }
            ProjectError::CannotSave { path } => write!(f, "cannot save {}", path.display()),
            ProjectError::FileOfTheFilm { path } => {
                write!(f, "{} is a file of the film", path.display())
            }
            ProjectError::Damaged { kept } => {
                write!(f, "the damaged project is now {}", kept.display())
            }
            ProjectError::InUse { path: Some(path) } => {
                write!(f, "{} is open elsewhere", path.display())
            }
            ProjectError::InUse { path: None } => {
                write!(f, "the unnamed project is open elsewhere")
            }
            ProjectError::Unsaved => write!(f, "the open project is not saved"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl Editor {
    /// Continues where the user left off: the project that was open last, or else the one
    /// without a name in `data_folder`. From then on every change is saved.
    ///
    /// If the last project cannot be opened, the unnamed one is opened and the error is
    /// returned. The next start tries the last project again. If another app has the
    /// project open, this one starts with an empty film that has no file.
    pub fn resume(&mut self, data_folder: &Path) -> Result<(), ProjectError> {
        self.data_folder = Some(absolute(data_folder).unwrap_or(data_folder.to_owned()));
        let last = std::fs::read_to_string(data_folder.join(LAST)).ok();
        let Some(last) = last else {
            return self.load_unnamed();
        };
        let opened = self.load(Path::new(&last));
        if !matches!(opened, Ok(()) | Err(ProjectError::InUse { .. })) {
            self.load_unnamed()?;
        }
        opened
    }

    /// Waits for the open project to be on disk, so that it can be left, and tries once
    /// more if saving failed. `Unsaved` if there is work that would be lost.
    pub fn finish_saving(&self) -> Result<(), ProjectError> {
        let status = self.saver.status();
        if status.wait() == SaveState::Failed {
            self.save();
            if status.wait() == SaveState::Failed && !self.project.is_empty() {
                return Err(ProjectError::Unsaved);
            }
        }
        Ok(())
    }

    /// Opens another project. Missing originals do not stop this, see `missing`.
    pub fn open(&mut self, path: &Path) -> Result<(), ProjectError> {
        self.finish_saving()?;
        self.load(path)?;
        self.remember();
        Ok(())
    }

    /// Goes to the project without a name: a new one, or the one left behind earlier.
    pub fn open_unnamed(&mut self) -> Result<(), ProjectError> {
        self.finish_saving()?;
        let loaded = self.load_unnamed();
        if matches!(loaded, Ok(()) | Err(ProjectError::Damaged { .. })) {
            self.remember();
        }
        loaded
    }

    /// Saves the project to `path` and keeps saving there. A project without a name moves;
    /// a named one stays behind as it is.
    pub fn save_as(&mut self, path: &Path) -> Result<(), ProjectError> {
        let cannot_save = || ProjectError::CannotSave {
            path: path.to_owned(),
        };
        let path = absolute(path).map_err(|_| cannot_save())?;
        if self.uses(&path) {
            return Err(ProjectError::FileOfTheFilm { path });
        }
        let claim = self.claim(&path)?;
        // Nothing older may arrive after this.
        self.saver.status().wait();
        project_file::encode(&self.project)
            .and_then(|contents| project_file::replace(&path, &contents))
            .map_err(|error| {
                eprintln!("cannot save {}: {error}", path.display());
                cannot_save()
            })?;
        let unnamed = self.unnamed();
        if self.file == unnamed
            && let Some(unnamed) = unnamed.filter(|unnamed| *unnamed != path)
        {
            let _ = std::fs::remove_file(unnamed);
        }
        self.file = Some(path);
        self.claim = claim;
        self.saver.set_failed(false);
        self.remember();
        Ok(())
    }

    /// Whether `path` is an original of the film, or of a state that undo or redo brings
    /// back.
    fn uses(&self, path: &Path) -> bool {
        let file = path.canonicalize().ok();
        let kept = self.history.kept().chain([&self.project]);
        kept.flat_map(Project::sources)
            .any(|source| source == path || (file.is_some() && source.canonicalize().ok() == file))
    }

    /// The name the user gave the project. `None` for the unnamed one.
    pub fn project_name(&self) -> Option<String> {
        let file = self.file.as_ref()?;
        if Some(file) == self.unnamed().as_ref() {
            return None;
        }
        Some(file.file_stem()?.to_string_lossy().into_owned())
    }

    /// Whether `open_unnamed` leads back to work that was left there.
    pub fn has_unnamed_project(&self) -> bool {
        self.unnamed()
            .is_some_and(|unnamed| Some(&unnamed) != self.file.as_ref() && unnamed.exists())
    }

    /// The originals that are not where the project says, in the order of their first use.
    /// `Edit::Relocate` says where one is now.
    pub fn missing(&self) -> Vec<PathBuf> {
        let mut missing: Vec<PathBuf> = Vec::new();
        for source in self.project.sources() {
            if !self.found.contains(source) && !missing.iter().any(|m| m == source) {
                missing.push(source.to_owned());
            }
        }
        missing
    }

    /// Looks again whether the originals are there: a file may be moved or come back while
    /// its project is open. `true` if other files are missing now than before.
    pub fn look_for_files(&mut self) -> bool {
        let before = self.missing();
        self.found.retain(|source| source.is_file());
        for source in &before {
            if source.is_file() && self.can_replace(source, source).is_ok() {
                self.found.insert(source.clone());
            }
        }
        let changed = self.missing() != before;
        if changed {
            self.pictures.set_film(self.film());
        }
        changed
    }

    /// Saves the project as it is now, without waiting. Whatever changes the project ends
    /// here.
    pub(crate) fn changed(&mut self) {
        self.pictures.set_film(self.film());
        self.save();
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            // Without a data folder the project is not meant to be kept.
            self.saver.set_failed(self.data_folder.is_some());
            return;
        };
        match project_file::encode(&self.project) {
            Ok(contents) => self.saver.submit(file.clone(), contents),
            Err(error) => {
                eprintln!("cannot save {}: {error}", file.display());
                self.saver.set_failed(true);
            }
        }
    }

    fn unnamed(&self) -> Option<PathBuf> {
        Some(self.data_folder.as_ref()?.join(UNNAMED))
    }

    fn load_unnamed(&mut self) -> Result<(), ProjectError> {
        let unnamed = self.unnamed();
        match &unnamed {
            Some(path) if path.exists() => {
                let damaged = matches!(project_file::read(path), Err(ReadError::Damaged));
                if damaged {
                    self.set_aside(path)
                } else {
                    self.load(path)
                }
            }
            _ => {
                let claim = match &unnamed {
                    Some(path) => self.claim(path)?,
                    None => None,
                };
                self.switch_to(Project::default(), unnamed, claim);
                Ok(())
            }
        }
    }

    /// Moves the damaged unnamed project out of the way, so that a new one can be made.
    fn set_aside(&mut self, unnamed: &Path) -> Result<(), ProjectError> {
        // Not while another app may be writing it.
        let claim = self.claim(unnamed)?;
        let kept = (1..)
            .map(|number| unnamed.with_file_name(format!("unnamed-damaged-{number}.clint")))
            .find(|kept| !kept.exists())
            .expect("there is a free number");
        if let Err(error) = std::fs::rename(unnamed, &kept) {
            eprintln!("cannot move {}: {error}", unnamed.display());
            return self.load(unnamed);
        }
        self.switch_to(Project::default(), Some(unnamed.to_owned()), claim);
        Err(ProjectError::Damaged { kept })
    }

    fn load(&mut self, path: &Path) -> Result<(), ProjectError> {
        let unreadable = || ProjectError::Unreadable {
            path: path.to_owned(),
        };
        let path = absolute(path).map_err(|_| unreadable())?;
        // Read only once no one else writes it.
        let claim = self.claim(&path)?;
        let project = project_file::read(&path).map_err(|error| match error {
            ReadError::Unreadable | ReadError::Damaged => unreadable(),
            ReadError::NewerVersion => ProjectError::NewerVersion { path: path.clone() },
        });
        match project {
            Ok(project) => {
                self.switch_to(project, Some(path), claim);
                Ok(())
            }
            Err(error) => {
                self.nothing_opened();
                Err(error)
            }
        }
    }

    /// After a project could not be opened: without one open, what is done now has no file
    /// to go to.
    fn nothing_opened(&self) {
        if self.file.is_none() {
            self.saver.set_failed(true);
        }
    }

    /// The claim on a project that is about to be opened or written. `InUse` if another
    /// app has it.
    fn claim(&self, path: &Path) -> Result<Option<Claim>, ProjectError> {
        let Some(data_folder) = &self.data_folder else {
            return Ok(None);
        };
        Claim::take(data_folder, path, self.claim.as_ref()).map_err(|Taken| {
            self.nothing_opened();
            let unnamed = self.unnamed().is_some_and(|unnamed| unnamed == path);
            ProjectError::InUse {
                path: (!unnamed).then(|| path.to_owned()),
            }
        })
    }

    /// Everything that belongs to one project is replaced here.
    fn switch_to(&mut self, project: Project, file: Option<PathBuf>, claim: Option<Claim>) {
        self.project = project;
        self.history = History::default();
        self.file = file;
        self.claim = claim;
        self.found.clear();
        let sources: Vec<PathBuf> = self.project.sources().map(Path::to_owned).collect();
        for source in sources {
            if !self.found.contains(&source) && self.can_replace(&source, &source).is_ok() {
                self.found.insert(source);
            }
        }
        // Drops the decoders of the project that is left.
        self.project_number += 1;
        self.pictures.set_film(self.film());
        self.saver.set_failed(false);
    }

    /// Notes which project to resume with.
    fn remember(&self) {
        let Some(folder) = &self.data_folder else {
            return;
        };
        let note = folder.join(LAST);
        let named = self
            .file
            .as_ref()
            .filter(|f| Some(*f) != self.unnamed().as_ref());
        let result = match named.and_then(|file| file.to_str()) {
            Some(file) => project_file::replace(&note, file.as_bytes()),
            None => match std::fs::remove_file(&note) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        };
        if let Err(error) = result {
            eprintln!("cannot write {}: {error}", note.display());
        }
    }
}
