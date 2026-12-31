//! The project file: one readable JSON file with a version number. It references originals
//! by path and never contains them.

use crate::project::Project;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The version of the files this app writes, and the newest it reads. Spec #57 and the
/// released 0.1.0 ask to raise it when what is written changes.
const VERSION: u32 = 4;

/// The first version whose projects have a frame rate.
const WITH_FRAME_RATE: u32 = 4;

#[derive(Serialize, Deserialize)]
struct Contents<P> {
    version: u32,
    #[serde(flatten)]
    project: P,
}

pub(crate) enum ReadError {
    Unreadable,
    /// The file could be read, and it is no project.
    Damaged,
    NewerVersion,
}

pub(crate) fn encode(project: &Project) -> io::Result<Vec<u8>> {
    let contents = Contents {
        version: VERSION,
        project,
    };
    // Fails for a path that is not valid Unicode.
    let mut bytes = serde_json::to_vec_pretty(&contents)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn read(path: &Path) -> Result<Project, ReadError> {
    let bytes = std::fs::read(path).map_err(|_| ReadError::Unreadable)?;
    // The version first: a newer file may not look like this one at all.
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    let header: Header = serde_json::from_slice(&bytes).map_err(|_| ReadError::Damaged)?;
    if header.version > VERSION {
        return Err(ReadError::NewerVersion);
    }
    let contents = serde_json::from_slice::<Contents<Project>>(&bytes);
    let mut project = contents.map_err(|_| ReadError::Damaged)?.project;
    if header.version < WITH_FRAME_RATE {
        project.keep_30_unless_empty();
    }
    Ok(project)
}

/// Replaces the file as a whole: the new contents are written next to it and then take its
/// name, so an interrupted save leaves the previous version intact.
pub(crate) fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    // A link to the file stays a link.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut temporary = OsString::from(&path);
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(folder) = folder {
        std::fs::create_dir_all(folder)?;
    }
    let written = File::create(&temporary).and_then(|mut file| {
        file.write_all(contents)?;
        file.sync_all()
    });
    if let Err(error) = written.and_then(|()| std::fs::rename(&temporary, &path)) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    // Makes the new name durable too. Windows has no way to do this.
    // The file is in place by now; some network and FUSE drives cannot do this.
    #[cfg(unix)]
    if let Some(folder) = folder
        && let Err(error) = File::open(folder).and_then(|folder| folder.sync_all())
    {
        eprintln!("cannot sync {}: {error}", folder.display());
    }
    Ok(())
}
