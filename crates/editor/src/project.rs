//! The project model: pure data and rules, without any media access.

use crate::text::TextStyle;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The limits of a length the user sets.
const SHORTEST: Duration = Duration::from_millis(200);
const LONGEST: Duration = Duration::from_secs(3600);

/// The editable description of a film. A copy of it is the complete state before an edit.
///
/// It is also what the project file holds, see `project_file`. A new field needs
/// `#[serde(default)]`, so that older files still open.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Project {
    main_track: Vec<Clip>,
    next_id: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Clip {
    id: ClipId,
    #[serde(flatten, deserialize_with = "kind_or_video")]
    kind: ClipKind,
    #[serde(rename = "length_us", with = "microseconds")]
    length: Duration,
}

/// What a clip is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClipKind {
    Video {
        source: PathBuf,
    },
    Photo {
        source: PathBuf,
    },
    /// Made of nothing but what it says, so there is no file that can go missing.
    TitleCard(TitleCard),
}

/// A clip that shows only text on a background.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TitleCard {
    /// May have several lines.
    pub text: String,
    #[serde(default)]
    pub style: TextStyle,
    /// Red, green, blue.
    #[serde(default)]
    pub background: [u8; 3],
}

impl ClipKind {
    /// The original file, if the clip is made of one.
    pub fn source(&self) -> Option<&Path> {
        match self {
            ClipKind::Video { source } | ClipKind::Photo { source } => Some(source),
            ClipKind::TitleCard(_) => None,
        }
    }

    fn source_mut(&mut self) -> Option<&mut PathBuf> {
        match self {
            ClipKind::Video { source } | ClipKind::Photo { source } => Some(source),
            ClipKind::TitleCard(_) => None,
        }
    }
}

/// Files written before there were kinds of clips only have videos and do not say so.
fn kind_or_video<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<ClipKind, D::Error> {
    let mut fields = serde_json::Map::deserialize(deserializer)?;
    fields.entry("kind").or_insert("video".into());
    serde_json::from_value(fields.into()).map_err(serde::de::Error::custom)
}

/// Names a clip for as long as the project exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    pub kind: ClipKind,
    pub start: Duration,
    pub length: Duration,
}

impl PlacedClip {
    /// The original file, if the clip is made of one.
    pub fn source(&self) -> Option<&Path> {
        self.kind.source()
    }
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
    pub(crate) fn append_clip(&mut self, kind: ClipKind, length: Duration) -> ClipId {
        self.insert_clip(self.main_track.len(), kind, length)
    }

    /// Puts a clip behind the one at the playhead, at the end if the playhead is past it.
    pub(crate) fn insert_after(
        &mut self,
        playhead: Duration,
        kind: ClipKind,
        length: Duration,
    ) -> ClipId {
        let layout = self.layout();
        let at = layout
            .clip_at(playhead)
            .and_then(|shown| self.index_of(shown.id))
            .map_or(self.main_track.len(), |index| index + 1);
        self.insert_clip(at, kind, length)
    }

    fn insert_clip(&mut self, at: usize, kind: ClipKind, length: Duration) -> ClipId {
        self.next_id += 1;
        let id = ClipId(self.next_id);
        self.main_track.insert(at, Clip { id, kind, length });
        id
    }

    /// The originals the film is made of.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Path> {
        self.main_track.iter().filter_map(|clip| clip.kind.source())
    }

    /// Every use of the original `from` now uses `to`. The lengths stay as they are.
    pub(crate) fn relocate(&mut self, from: &Path, to: &Path) {
        for clip in &mut self.main_track {
            if let Some(source) = clip.kind.source_mut()
                && source == from
            {
                *source = to.to_owned();
            }
        }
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

    /// `None` if there is no title card with this name.
    pub(crate) fn set_title_card(&mut self, id: ClipId, card: TitleCard) -> Option<()> {
        let index = self.index_of(id)?;
        match &mut self.main_track[index].kind {
            ClipKind::TitleCard(old) => *old = card,
            _ => return None,
        }
        Some(())
    }

    /// Says how long a clip is shown that has no length of its own, within limits. `None`
    /// if there is no such clip.
    pub(crate) fn set_length(&mut self, id: ClipId, length: Duration) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        if matches!(clip.kind, ClipKind::Video { .. }) {
            return None;
        }
        // The finest the project file holds.
        let micros = length.clamp(SHORTEST, LONGEST).as_micros();
        clip.length = Duration::from_micros(micros as u64);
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
                kind: clip.kind.clone(),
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
