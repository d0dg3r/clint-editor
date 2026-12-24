//! The project model: pure data and rules, without any media access.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The editable description of a film. A copy of it is the complete state before an edit.
///
/// It is also what the project file holds, see `project_file`. A new field needs
/// `#[serde(default)]`, so that older files still open.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Project {
    main_track: Vec<Clip>,
    next_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Clip {
    id: ClipId,
    source: PathBuf,
    #[serde(rename = "length_us", with = "microseconds")]
    length: Duration,
}

/// Names a clip for as long as the project exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

    /// The originals the film is made of.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Path> {
        self.main_track.iter().map(|clip| clip.source.as_path())
    }

    /// Every use of the original `from` now uses `to`. The lengths stay as they are.
    pub(crate) fn relocate(&mut self, from: &Path, to: &Path) {
        for clip in &mut self.main_track {
            if clip.source == from {
                clip.source = to.to_owned();
            }
        }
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

/// A length of time as a whole number of microseconds, the finest FFmpeg tells.
mod microseconds {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use std::time::Duration;

    pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(u64::try_from(value.as_micros()).unwrap_or(u64::MAX))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        u64::deserialize(deserializer).map(Duration::from_micros)
    }
}
