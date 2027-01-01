//! Photos decoded a short while ago, so that jumping back to one does not decode it again.
//! Preview and export share them.

use super::frame::{Frame, Orientation};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

/// The most memory the kept pictures take together. A photo scaled to 4K takes 20 to
/// 35 MB, one kept for a shown part of it up to 100 MB or more.
const MOST_BYTES: usize = 256 << 20;

/// Which picture of which file. A file that changed has another key.
#[derive(Clone, PartialEq)]
pub(crate) struct Key {
    path: PathBuf,
    changed: Option<SystemTime>,
    bytes: u64,
    /// How long its longer side was to be at most.
    within: u32,
}

impl Key {
    /// `None` if the file cannot be asked when it changed.
    pub fn of(path: &Path, within: u32) -> Option<Key> {
        let file = std::fs::metadata(path).ok()?;
        Some(Key {
            path: path.to_owned(),
            changed: file.modified().ok(),
            bytes: file.len(),
            within,
        })
    }
}

/// A decoded photo, and what was learned from its file along with it.
pub(crate) struct Still {
    pub frame: Frame,
    pub orientation: Orientation,
    /// Whether it is smaller than the file has it.
    pub reduced: bool,
}

impl Still {
    fn share(&self) -> Option<Still> {
        Some(Still {
            frame: self.frame.share()?,
            orientation: self.orientation,
            reduced: self.reduced,
        })
    }
}

pub(crate) struct Photos {
    /// The one used last is at the end.
    kept: Mutex<Vec<(Key, Still)>>,
    most: usize,
}

impl Default for Photos {
    fn default() -> Photos {
        Photos::holding(MOST_BYTES)
    }
}

impl Photos {
    fn holding(most: usize) -> Photos {
        Photos {
            kept: Mutex::default(),
            most,
        }
    }

    pub fn get(&self, key: &Key) -> Option<Still> {
        let mut kept = self.lock();
        let at = kept.iter().position(|(other, _)| other == key)?;
        let used = kept.remove(at);
        let still = used.1.share();
        kept.push(used);
        still
    }

    pub fn keep(&self, key: Key, still: Still) {
        let mut kept = self.lock();
        // What the file held before is of no more use.
        kept.retain(|(other, _)| {
            let outdated = other.changed != key.changed || other.bytes != key.bytes;
            other.path != key.path || !(outdated || other.within == key.within)
        });
        kept.push((key, still));
        let mut total: usize = kept.iter().map(|(_, still)| still.frame.bytes()).sum();
        while total > self.most {
            total -= kept.remove(0).1.frame.bytes();
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<(Key, Still)>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Key {
        Key {
            path: name.into(),
            changed: None,
            bytes: 1,
            within: 100,
        }
    }

    fn still() -> Still {
        Still {
            frame: Frame::grey(64, 64),
            orientation: Orientation::default(),
            reduced: false,
        }
    }

    #[test]
    fn the_photo_used_longest_ago_goes_when_the_memory_is_full() {
        let one = still().frame.bytes();
        let photos = Photos::holding(2 * one);
        photos.keep(key("a"), still());
        photos.keep(key("b"), still());
        assert!(photos.get(&key("a")).is_some());

        photos.keep(key("c"), still());

        assert!(photos.get(&key("b")).is_none());
        assert!(photos.get(&key("a")).is_some());
        assert!(photos.get(&key("c")).is_some());
    }

    #[test]
    fn a_photo_larger_than_all_the_memory_is_not_kept() {
        let photos = Photos::holding(still().frame.bytes() - 1);

        photos.keep(key("a"), still());

        assert!(photos.get(&key("a")).is_none());
    }
}
