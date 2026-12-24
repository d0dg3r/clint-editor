//! The project model: pure data and rules, without any media access.

use std::path::PathBuf;
use std::time::Duration;

/// The editable description of a film. A copy of it is the complete state before an edit.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Project {
    main_track: Vec<Clip>,
    next_id: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct Clip {
    id: ClipId,
    source: PathBuf,
    length: Duration,
}

/// Names a clip for as long as the project exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClipId(u64);

impl ClipId {
    /// A number for the interface to tell its elements apart.
    pub fn number(self) -> u64 {
        self.0
    }
}

/// One thing in the film that can be selected, changed and deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    Clip(ClipId),
}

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

impl Layout {
    /// The clip shown at a film time. At a cut that is the clip which starts there.
    pub fn clip_at(&self, time: Duration) -> Option<&PlacedClip> {
        self.clips
            .iter()
            .find(|clip| time >= clip.start && time < clip.start + clip.length)
    }
}

impl Project {
    pub(crate) fn append_clip(&mut self, source: PathBuf, length: Duration) -> ClipId {
        self.insert_clip(self.main_track.len(), source, length)
    }

    /// Puts a clip behind the one at the playhead, at the end if the playhead is past it.
    pub(crate) fn insert_after(
        &mut self,
        playhead: Duration,
        source: PathBuf,
        length: Duration,
    ) -> ClipId {
        let layout = self.layout();
        let at = layout
            .clip_at(playhead)
            .and_then(|shown| self.index_of(shown.id))
            .map_or(self.main_track.len(), |index| index + 1);
        self.insert_clip(at, source, length)
    }

    fn insert_clip(&mut self, at: usize, source: PathBuf, length: Duration) -> ClipId {
        self.next_id += 1;
        let id = ClipId(self.next_id);
        self.main_track.insert(at, Clip { id, source, length });
        id
    }

    /// `None` if there is no such clip.
    pub(crate) fn delete_clip(&mut self, id: ClipId) -> Option<()> {
        let index = self.index_of(id)?;
        self.main_track.remove(index);
        Some(())
    }

    /// Moves a clip so that it has the index `to`. `None` if there is no such clip.
    pub(crate) fn move_clip(&mut self, id: ClipId, to: usize) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = self.main_track.remove(index);
        self.main_track.insert(to.min(self.main_track.len()), clip);
        Some(())
    }

    /// Keeps a project taken from the history from giving out a name a second time.
    pub(crate) fn keep_names_of(&mut self, other: &Project) {
        self.next_id = self.next_id.max(other.next_id);
    }

    fn index_of(&self, id: ClipId) -> Option<usize> {
        self.main_track.iter().position(|clip| clip.id == id)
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
