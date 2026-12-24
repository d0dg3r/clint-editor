//! Adding several files at once.

use crate::{Edit, EditError, Editor, Item, OpenError};
use std::path::PathBuf;
use std::time::Duration;

/// What adding several files did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Added {
    /// What is new in the film, in the order of the files.
    pub items: Vec<Item>,
    /// Why each of the other files was left out.
    pub refused: Vec<EditError>,
}

impl Editor {
    /// Adds videos and photos behind the clip at the playhead, in the order given, and
    /// lays sound recordings over the film from the playhead on. A file that cannot be
    /// added does not stop the others. All of it is one undo step.
    pub fn add_files(&mut self, paths: &[PathBuf], playhead: Duration) -> Added {
        let mut added = Added::default();
        let at = playhead;
        let mut playhead = playhead;
        self.begin_step();
        for path in paths {
            let path = path.clone();
            let insert = Edit::InsertMedia {
                path: path.clone(),
                playhead,
            };
            match self.apply(insert) {
                Ok(item) => {
                    // The next one goes behind this one.
                    let layout = self.layout();
                    let clip = layout
                        .clips
                        .iter()
                        .find(|clip| Some(Item::Clip(clip.id)) == item);
                    if let Some(clip) = clip {
                        playhead = clip.start;
                    }
                    added.items.extend(item);
                }
                Err(EditError::CannotOpen {
                    reason: OpenError::Sound,
                    ..
                }) => self.add_sound(path, at, &mut added),
                Err(error) => added.refused.push(error),
            }
        }
        self.end_step();
        added
    }

    /// Lays each video or image over the film from a film time on. Otherwise like
    /// `add_files`.
    pub fn add_overlays(&mut self, paths: &[PathBuf], at: Duration) -> Added {
        let mut added = Added::default();
        self.begin_step();
        for path in paths {
            let path = path.clone();
            match self.apply(Edit::AddOverlay { path, at }) {
                Ok(item) => added.items.extend(item),
                Err(error) => added.refused.push(error),
            }
        }
        self.end_step();
        added
    }

    /// Lays the sound of each file over the film from a film time on, also the sound of a
    /// video. Otherwise like `add_files`.
    pub fn add_sounds(&mut self, paths: &[PathBuf], at: Duration) -> Added {
        let mut added = Added::default();
        self.begin_step();
        for path in paths {
            self.add_sound(path.clone(), at, &mut added);
        }
        self.end_step();
        added
    }

    fn add_sound(&mut self, path: PathBuf, at: Duration, added: &mut Added) {
        match self.apply(Edit::AddSound { path, at }) {
            Ok(item) => added.items.extend(item),
            Err(error) => added.refused.push(error),
        }
    }
}
