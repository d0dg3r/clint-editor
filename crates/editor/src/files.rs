//! Which project the editor works on and where it is kept.
//!
//! A draft, which is a project without a name, lives in the app's data folder, next to a note
//! of the project that was open last.

use crate::claim::{Claim, Taken};
use crate::history::History;
use crate::log;
use crate::project::Project;
use crate::project_file::{self, ReadError};
use crate::recent::{self, draft, is_draft};
use crate::{Editor, SaveState};
use std::path::{Path, PathBuf, absolute};

/// The folder in the data folder that keeps the measured loudness of sources.
const LOUDNESS: &str = "loudness";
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
    /// The draft could not be removed, or `path` is not a draft.
    CannotDelete {
        path: PathBuf,
    },
    /// The project was not saved over one of the files it uses, which are never changed.
    FileOfTheFilm {
        path: PathBuf,
    },
    /// The draft could not be understood. It now lies at `kept`, and an empty one is open.
    Damaged {
        kept: PathBuf,
    },
    /// Another app has the project open. `path` is `None` for a draft.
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
            ProjectError::CannotDelete { path } => write!(f, "cannot delete {}", path.display()),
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
                write!(f, "the draft is open elsewhere")
            }
            ProjectError::Unsaved => write!(f, "the open project is not saved"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl Editor {
    /// Continues where the user left off: the project or draft in `data_folder` that was open
    /// last. From then on every change is saved.
    ///
    /// If it cannot be opened, or another app has it open, a new draft is and the error is
    /// returned. The next start tries again.
    pub fn resume(&mut self, data_folder: &Path) -> Result<(), ProjectError> {
        let folder = absolute(data_folder).unwrap_or(data_folder.to_owned());
        self.data_folder = Some(folder.clone());
        self.machine.loudness.keep_in(folder.join(LOUDNESS));
        let last = std::fs::read_to_string(folder.join(LAST)).ok();
        let last = last.map_or_else(|| draft(&folder, 1), |last| folder.join(last));
        let opened = self.load(&last);
        match opened {
            Ok(()) => self.note_recent(),
            // An empty one is open already.
            Err(ProjectError::Damaged { .. }) => {}
            Err(_) => self.new_draft(),
        }
        opened
    }

    /// Like `resume`, but begins with a new draft and does so the next time as well. The last
    /// project stays among the recent ones.
    pub fn start_anew(&mut self, data_folder: &Path) {
        let folder = absolute(data_folder).unwrap_or(data_folder.to_owned());
        self.data_folder = Some(folder.clone());
        self.machine.loudness.keep_in(folder.join(LOUDNESS));
        if let Ok(last) = std::fs::read_to_string(folder.join(LAST)) {
            let last = folder.join(last);
            if !is_draft(&folder, &last) {
                recent::note(&folder, &last);
            }
        }
        self.new_draft();
        self.remember();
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
        self.drop_empty_draft();
        let loaded = self.load(path);
        if matches!(loaded, Ok(()) | Err(ProjectError::Damaged { .. })) {
            self.remember();
        }
        loaded
    }

    /// Starts a new, empty draft. The project left behind stays as it is, see
    /// `recent_projects`.
    pub fn new_project(&mut self) -> Result<(), ProjectError> {
        self.finish_saving()?;
        self.drop_empty_draft();
        self.new_draft();
        self.remember();
        Ok(())
    }

    /// Saves the project to `path` and keeps saving there. A draft moves; a named
    /// project stays behind as it is.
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
        let recordings = self.recordings_folder();
        project_file::encode(&self.project)
            .and_then(|contents| project_file::replace(&path, &contents))
            .map_err(|error| {
                log::fault_with("cannot save", &path, error);
                cannot_save()
            })?;
        if let Some(draft) = self.open_draft().filter(|draft| **draft != path) {
            let _ = std::fs::remove_file(draft);
        }
        if self.file.as_ref() != Some(&path) {
            self.drop_backup(&path);
        }
        self.file = Some(path);
        self.claim = claim;
        self.take_recordings_along(recordings);
        // The project now names the recordings at their new place.
        if let Ok(contents) = project_file::encode(&self.project) {
            let _ = project_file::replace(self.file.as_ref().expect("just set"), &contents);
        }
        self.keep_backup();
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

    /// The name the user gave the project. `None` for a draft.
    pub fn project_name(&self) -> Option<String> {
        let file = self.file.as_ref()?;
        if self.open_draft().is_some() {
            return None;
        }
        Some(file.file_stem()?.to_string_lossy().into_owned())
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
        self.keep_backup();
        match project_file::encode(&self.project) {
            Ok(contents) => self.saver.submit(file.clone(), contents),
            Err(error) => {
                log::fault_with("cannot save", file, error);
                self.saver.set_failed(true);
            }
        }
    }

    pub(crate) fn is_draft(&self, path: &Path) -> bool {
        (self.data_folder.as_ref()).is_some_and(|folder| is_draft(folder, path))
    }

    /// The file of the open project, if that is a draft.
    fn open_draft(&self) -> Option<&PathBuf> {
        self.file.as_ref().filter(|file| self.is_draft(file))
    }

    /// Goes to an empty draft of its own.
    fn new_draft(&mut self) {
        let free = self.data_folder.clone().and_then(|folder| {
            (1..).find_map(|number| {
                let path = draft(&folder, number);
                // Another app may have one open that is not saved yet.
                let claim = self.claim(&path).ok()?;
                (!path.exists()).then_some((path, claim))
            })
        });
        let (file, claim) = free.unzip();
        self.switch_to(Project::default(), file, claim.flatten());
    }

    /// Before the open project is left: a draft with nothing in it is not kept.
    fn drop_empty_draft(&self) {
        if self.project.is_empty()
            && let Some(draft) = self.open_draft()
        {
            let _ = std::fs::remove_file(draft);
        }
    }

    /// Moves a damaged draft out of the way, so that a new one can be made in its place.
    fn set_aside(&mut self, draft: PathBuf, claim: Option<Claim>) -> Result<(), ProjectError> {
        let stem = draft.file_stem().unwrap_or_default().to_string_lossy();
        let kept = (1..)
            .map(|number| draft.with_file_name(format!("{stem}-damaged-{number}.clint")))
            .find(|kept| !kept.exists())
            .expect("there is a free number");
        if let Err(error) = std::fs::rename(&draft, &kept) {
            log::fault_with("cannot move", &draft, error);
            self.nothing_opened();
            return Err(ProjectError::Unreadable { path: draft });
        }
        self.switch_to(Project::default(), Some(draft), claim);
        Err(ProjectError::Damaged { kept })
    }

    fn load(&mut self, path: &Path) -> Result<(), ProjectError> {
        let unreadable = || ProjectError::Unreadable {
            path: path.to_owned(),
        };
        let path = absolute(path).map_err(|_| unreadable())?;
        // Read only once no one else writes it.
        let claim = self.claim(&path)?;
        let is_draft = self.is_draft(&path);
        if is_draft && !path.exists() {
            // One that was left before there was anything in it.
            self.switch_to(Project::default(), Some(path), claim);
            return Ok(());
        }
        let project = project_file::read(&path);
        if is_draft && matches!(project, Err(ReadError::Damaged)) {
            return self.set_aside(path, claim);
        }
        let project = project.map_err(|error| match error {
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
            ProjectError::InUse {
                path: (!self.is_draft(path)).then(|| path.to_owned()),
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
        self.find_sources();
        // Drops the decoders of the project that is left.
        self.project_number += 1;
        self.splits.clear();
        self.pictures.set_film(self.film());
        self.saver.set_failed(false);
    }

    /// Notes which originals of the project can be opened.
    pub(crate) fn find_sources(&mut self) {
        let sources: Vec<PathBuf> = self.project.sources().map(Path::to_owned).collect();
        for source in sources {
            if !self.found.contains(&source) && self.can_replace(&source, &source).is_ok() {
                self.found.insert(source);
            }
        }
    }

    /// Notes which project to resume with.
    fn remember(&self) {
        self.note_recent();
        let Some(folder) = &self.data_folder else {
            return;
        };
        let note = folder.join(LAST);
        // A draft by its name alone, so that it is found when the data folder is moved.
        let file = match self.open_draft() {
            Some(draft) => draft.file_name().map(Path::new),
            None => self.file.as_deref(),
        };
        let result = match file.and_then(Path::to_str) {
            Some(file) => project_file::replace(&note, file.as_bytes()),
            None => match std::fs::remove_file(&note) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        };
        if let Err(error) = result {
            log::fault_with("cannot write", &note, error);
        }
    }

    /// Notes the open project among the recent ones. Drafts are found without a note.
    fn note_recent(&self) {
        if let (Some(folder), Some(file)) = (&self.data_folder, &self.file)
            && !self.is_draft(file)
        {
            recent::note(folder, file);
        }
    }
}
