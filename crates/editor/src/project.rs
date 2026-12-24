//! The project model: pure data and rules, without any media access.

use std::path::PathBuf;
use std::time::Duration;

/// The editable description of a film. A copy of it is the complete state before an edit.
#[derive(Debug, Clone, Default)]
pub(crate) struct Project {
    main_track: Vec<Clip>,
    next_id: u64,
}

#[derive(Debug, Clone)]
struct Clip {
    id: ClipId,
    source: PathBuf,
    length: Duration,
}

/// Names a clip for as long as the project exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClipId(u64);

/// Where everything lies in film time.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    /// The main track, in order. The clips follow each other without gaps.
    pub clips: Vec<PlacedClip>,
    /// The length of the film.
    pub length: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedClip {
    pub id: ClipId,
    pub source: PathBuf,
    pub start: Duration,
    pub length: Duration,
}

impl Project {
    pub(crate) fn append_clip(&mut self, source: PathBuf, length: Duration) -> ClipId {
        self.next_id += 1;
        let id = ClipId(self.next_id);
        self.main_track.push(Clip { id, source, length });
        id
    }

    pub(crate) fn layout(&self) -> Layout {
        let mut layout = Layout::default();
        for clip in &self.main_track {
            layout.clips.push(PlacedClip {
                id: clip.id,
                source: clip.source.clone(),
                start: layout.length,
                length: clip.length,
            });
            layout.length += clip.length;
        }
        layout
    }
}
