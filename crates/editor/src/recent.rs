//! The projects the user can go back to: the named ones that were open before, noted in the
//! data folder, and the drafts lying there.

use crate::claim::{Claim, Taken};
use crate::project::ClipKind;
use crate::project_file;
use crate::{Editor, ProjectError};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const NOTE: &str = "recent-projects.json";
/// How many named projects are noted.
const MOST: usize = 20;
const DRAFT: &str = "unnamed";
const EXTENSION: &str = "clint";

/// A project that was worked on before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentProject {
    pub path: PathBuf,
    /// `None` for a draft.
    pub name: Option<String>,
    /// What a draft begins with, to tell it from others.
    pub begins_with: Option<ClipKind>,
    pub changed: SystemTime,
}

/// Where the draft with this number lies, counted from 1.
pub(crate) fn draft(data_folder: &Path, number: u32) -> PathBuf {
    let name = match number {
        1 => format!("{DRAFT}.{EXTENSION}"),
        number => format!("{DRAFT}-{number}.{EXTENSION}"),
    };
    data_folder.join(name)
}

pub(crate) fn is_draft(data_folder: &Path, path: &Path) -> bool {
    let number = path.file_stem().and_then(|stem| {
        let rest = stem.to_str()?.strip_prefix(DRAFT)?;
        if rest.is_empty() {
            return Some(1);
        }
        rest.strip_prefix('-')?.parse().ok()
    });
    number.is_some_and(|number| draft(data_folder, number) == path)
}

fn noted(data_folder: &Path) -> Vec<PathBuf> {
    std::fs::read(data_folder.join(NOTE))
        .ok()
        .and_then(|note| serde_json::from_slice(&note).ok())
        .unwrap_or_default()
}

/// Notes a named project that is open now.
pub(crate) fn note(data_folder: &Path, project: &Path) {
    let mut projects = noted(data_folder);
    projects.retain(|noted| noted != project);
    projects.insert(0, project.to_owned());
    projects.truncate(MOST);
    let note = data_folder.join(NOTE);
    let written = serde_json::to_vec_pretty(&projects)
        .map_err(Into::into)
        .and_then(|contents| project_file::replace(&note, &contents));
    if let Err(error) = written {
        eprintln!("cannot write {}: {error}", note.display());
    }
}

impl Editor {
    /// The projects worked on before, the one changed last first. Without the open one,
    /// those that are gone and drafts without anything in them.
    pub fn recent_projects(&self) -> Vec<RecentProject> {
        let Some(folder) = &self.data_folder else {
            return Vec::new();
        };
        let changed = |path: &Path| {
            std::fs::metadata(path)
                .and_then(|data| data.modified())
                .ok()
        };
        let named = noted(folder).into_iter().filter_map(|path| {
            Some(RecentProject {
                name: Some(path.file_stem()?.to_string_lossy().into_owned()),
                begins_with: None,
                changed: changed(&path)?,
                path,
            })
        });
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let drafts = files.filter_map(|entry| {
            let path = entry.path();
            if !is_draft(folder, &path) {
                return None;
            }
            let project = project_file::read(&path).ok()?;
            (!project.is_empty()).then_some(())?;
            Some(RecentProject {
                name: None,
                begins_with: project.first_clip().cloned(),
                changed: changed(&path)?,
                path,
            })
        });
        let mut projects: Vec<RecentProject> = named
            .chain(drafts)
            .filter(|project| Some(&project.path) != self.file.as_ref())
            .collect();
        projects.sort_by_key(|project| std::cmp::Reverse(project.changed));
        projects
    }

    /// Deletes a draft for good; the videos, photos and sounds in it stay. Named projects are
    /// files of the user and refused, and so is a draft that is open, here or in another app.
    pub fn delete_draft(&self, path: &Path) -> Result<(), ProjectError> {
        let cannot_delete = || ProjectError::CannotDelete {
            path: path.to_owned(),
        };
        let folder = self.data_folder.as_ref().ok_or_else(cannot_delete)?;
        if !is_draft(folder, path) {
            return Err(cannot_delete());
        }
        let in_use = ProjectError::InUse { path: None };
        if self.file.as_deref() == Some(path) {
            return Err(in_use);
        }
        // Held until the file is gone, so that no one opens it meanwhile.
        let _claim = Claim::take(folder, path, None).map_err(|Taken| in_use)?;
        std::fs::remove_file(path).map_err(|error| {
            eprintln!("cannot delete {}: {error}", path.display());
            cannot_delete()
        })
    }
}
