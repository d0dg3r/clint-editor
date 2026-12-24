//! Adding several files at once.

use crate::{Edit, EditError, Editor, Item};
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
    /// Adds videos and photos behind the clip at the playhead, in the order given. A file
    /// that cannot be added does not stop the others. All of it is one undo step.
    pub fn add_files(&mut self, paths: &[PathBuf], playhead: Duration) -> Added {
        let mut added = Added::default();
        let mut playhead = playhead;
        self.begin_step();
        for path in paths {
            let path = path.clone();
            match self.apply(Edit::InsertVideo { path, playhead }) {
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
                Err(error) => added.refused.push(error),
            }
        }
        self.end_step();
        added
    }
}
