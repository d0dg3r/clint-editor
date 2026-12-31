//! Keeps two running apps from writing the same project: whoever has it open holds a lock
//! of the operating system on a file for it in the data folder. The system gives the lock
//! up when the app ends, however it ends.

use crate::log;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FOLDER: &str = "locks";

/// A project that is open here. Dropping it, and its copies, lets others open it.
#[derive(Clone)]
pub(crate) struct Claim {
    lock: PathBuf,
    _held: Arc<File>,
}

/// The project is open in another app.
pub(crate) struct Taken;

impl Claim {
    /// The claim on `project`, a copy of `held` if that is for it already. `None` where
    /// files cannot be locked: the project is used unguarded then.
    pub fn take(
        data_folder: &Path,
        project: &Path,
        held: Option<&Claim>,
    ) -> Result<Option<Claim>, Taken> {
        let folder = data_folder.join(FOLDER);
        // Before the path is resolved: that works only for a folder that exists.
        let made = fs::create_dir_all(&folder);
        let lock = folder.join(format!("{:016x}.lock", number(project)));
        // This app holds the lock already, and could not take it a second time.
        if let Some(held) = held.filter(|held| held.lock == lock) {
            return Ok(Some(held.clone()));
        }
        let file = made.and_then(|()| File::create(&lock));
        let locked = file.map_err(TryLockError::Error).and_then(|file| {
            file.try_lock()?;
            Ok(file)
        });
        match locked {
            Ok(file) => Ok(Some(Claim {
                lock,
                _held: Arc::new(file),
            })),
            Err(TryLockError::WouldBlock) => Err(Taken),
            Err(TryLockError::Error(error)) => {
                log::fault_with("cannot lock", &lock, error);
                Ok(None)
            }
        }
    }
}

/// A number for the file a path leads to, the same in every version of the app (FNV-1a).
pub(crate) fn number(path: &Path) -> u64 {
    // The file may not exist yet, but links in its folder are followed all the same.
    let real = path.canonicalize().or_else(|error| {
        let name = path.file_name().ok_or(error)?;
        let folder = path.parent().unwrap_or(path).canonicalize()?;
        Ok::<_, std::io::Error>(folder.join(name))
    });
    let real = real.unwrap_or_else(|_| path.to_owned());
    let bytes = real.as_os_str().as_encoded_bytes();
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |number, &byte| {
        (number ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}
