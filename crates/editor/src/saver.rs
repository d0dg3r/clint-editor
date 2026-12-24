//! Writes project files on a thread of its own, so that saving never blocks an edit.

use crate::project_file;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

/// Whether the latest changes are on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Saving,
    /// The last attempt did not work. The next change tries again.
    Failed,
}

#[derive(Default)]
struct Queue {
    /// What is still to be written, only the latest contents of each file.
    pending: BTreeMap<PathBuf, Vec<u8>>,
    writing: bool,
    failed: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Tells how saving goes. It can be asked while the editor is busy with something else.
#[derive(Clone)]
pub struct SaveStatus(Arc<Shared>);

impl SaveStatus {
    pub fn state(&self) -> SaveState {
        state(&self.0.queue())
    }

    /// Blocks until nothing is left to write.
    pub fn wait(&self) -> SaveState {
        let mut queue = self.0.queue();
        while state(&queue) == SaveState::Saving {
            queue = self
                .0
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state(&queue)
    }
}

fn state(queue: &Queue) -> SaveState {
    if queue.writing || !queue.pending.is_empty() {
        SaveState::Saving
    } else if queue.failed {
        SaveState::Failed
    } else {
        SaveState::Saved
    }
}

/// Owns the writing thread. Dropping it writes what is left.
pub(crate) struct Saver {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    pub(crate) fn new() -> Saver {
        let shared = Arc::new(Shared::default());
        let thread = std::thread::spawn({
            let shared = shared.clone();
            move || write_all(&shared)
        });
        Saver {
            shared,
            thread: Some(thread),
        }
    }

    pub(crate) fn status(&self) -> SaveStatus {
        SaveStatus(self.shared.clone())
    }

    pub(crate) fn submit(&self, path: PathBuf, contents: Vec<u8>) {
        self.shared.queue().pending.insert(path, contents);
        self.shared.changed.notify_all();
    }

    /// Records a save that could not even be started, or forgets one that no longer matters.
    pub(crate) fn set_failed(&self, failed: bool) {
        self.shared.queue().failed = failed;
        self.shared.changed.notify_all();
    }
}

fn write_all(shared: &Shared) {
    let mut queue = shared.queue();
    loop {
        if let Some((path, contents)) = queue.pending.pop_first() {
            queue.writing = true;
            drop(queue);
            let result = project_file::replace(&path, &contents);
            if let Err(error) = &result {
                eprintln!("cannot save {}: {error}", path.display());
            }
            queue = shared.queue();
            queue.writing = false;
            queue.failed = result.is_err();
            shared.changed.notify_all();
        } else if queue.closed {
            return;
        } else {
            queue = shared
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.shared.queue().closed = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
