//! The project model: pure data and rules, without any media access.

use crate::sounds::{self, Levels, PlacedSound, Sound};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Neither trimming nor splitting leaves a clip that is shown shorter than this.
const SHORTEST: Duration = Duration::from_millis(200);

/// The editable description of a film. A copy of it is the complete state before an edit.
///
/// It is also what the project file holds, see `project_file`. A new field needs
/// `#[serde(default)]`, so that older files still open.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Project {
    main_track: Vec<Clip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) sounds: Vec<Sound>,
    next_id: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Clip {
    id: ClipId,
    source: PathBuf,
    /// The length of the whole source.
    #[serde(rename = "length_us", with = "microseconds")]
    length: Duration,
    /// The part of the source that is shown. `None` for the whole of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trim: Option<Trim>,
    #[serde(default, skip_serializing_if = "Levels::is_default")]
    levels: Levels,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Trim {
    #[serde(rename = "from_us", with = "microseconds")]
    from: Duration,
    #[serde(rename = "to_us", with = "microseconds")]
    to: Duration,
}

impl Clip {
    fn content(&self) -> Range<Duration> {
        match self.trim {
            None => Duration::ZERO..self.length,
            // Whatever the file says, the part lies within the source.
            Some(Trim { from, to }) => {
                let from = from.min(self.length);
                from..to.min(self.length).max(from)
            }
        }
    }

    fn show(&mut self, content: Range<Duration>) {
        let whole = content == (Duration::ZERO..self.length);
        self.trim = (!whole).then_some(Trim {
            from: content.start,
            to: content.end,
        });
    }
}

/// One of the two ends of a clip or a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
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

/// Names a sound for as long as the project exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SoundId(pub(crate) u64);

impl SoundId {
    /// A number for the interface to tell its elements apart.
    pub fn number(self) -> u64 {
        self.0
    }
}

/// One thing in the film that can be selected, changed and deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    Clip(ClipId),
    Sound(SoundId),
}

/// Where everything lies in film time.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    /// The main track, in order. The clips follow each other without gaps.
    pub clips: Vec<PlacedClip>,
    /// In the order they were added.
    pub sounds: Vec<PlacedSound>,
    /// The length of the film.
    pub length: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedClip {
    pub id: ClipId,
    pub source: PathBuf,
    /// Where the clip starts in film time.
    pub start: Duration,
    /// How long it is shown.
    pub length: Duration,
    /// How loud its sound is.
    pub levels: Levels,
    /// The part of the source that is shown, as points in the clip's content: times from the
    /// start of the source. Trimming changes this.
    pub content: Range<Duration>,
    /// The length of the whole source.
    pub source_length: Duration,
}

/// Film time and a clip's content are converted here and nowhere else.
impl PlacedClip {
    /// The point in the content that is shown at a film time within the clip.
    pub fn content_at(&self, time: Duration) -> Duration {
        self.content.start + self.content_length(time.saturating_sub(self.start))
    }

    /// The film time at which a point in the content is shown. A point that is trimmed away
    /// counts as the clip's start (ADR 0001).
    pub fn film_time(&self, point: Duration) -> Duration {
        match point.checked_sub(self.content.start) {
            Some(into) if point < self.content.end => self.start + into,
            _ => self.start,
        }
    }

    /// How much content goes by in a length of film time.
    pub fn content_length(&self, length: Duration) -> Duration {
        length
    }

    /// The film time just after the clip, where the next one starts.
    pub fn end(&self) -> Duration {
        self.start + self.length
    }

    /// The last film time at which the clip is shown, to the millisecond.
    pub fn last_moment(&self) -> Duration {
        self.end().saturating_sub(Duration::from_millis(1))
    }
}

impl Layout {
    /// The clip shown at a film time. At a cut that is the clip which starts there.
    pub fn clip_at(&self, time: Duration) -> Option<&PlacedClip> {
        self.clips
            .iter()
            .find(|clip| time >= clip.start && time < clip.end())
    }

    pub fn clip(&self, id: ClipId) -> Option<&PlacedClip> {
        self.clips.iter().find(|clip| clip.id == id)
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
        let id = self.new_name();
        let clip = Clip {
            id,
            source,
            length,
            trim: None,
            levels: Levels::default(),
        };
        self.main_track.insert(at, clip);
        id
    }

    fn new_name(&mut self) -> ClipId {
        ClipId(self.new_number())
    }

    /// Clips and sounds are named from the same numbers.
    pub(crate) fn new_number(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub(crate) fn clip_levels_mut(&mut self, id: ClipId) -> Option<&mut Levels> {
        let index = self.index_of(id)?;
        Some(&mut self.main_track[index].levels)
    }

    /// Moves one end of the part that is shown to the point `to` of the content, as far as
    /// the source and the shortest length allow. `None` if there is no such clip.
    pub(crate) fn trim_clip(&mut self, id: ClipId, edge: Edge, to: Duration) -> Option<()> {
        let layout = self.layout();
        let shortest = layout.clip(id)?.content_length(SHORTEST);
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        // The finest the project file holds.
        let to = Duration::from_micros(to.as_micros() as u64);
        let mut content = clip.content();
        match edge {
            Edge::Start => {
                let latest = content.end.saturating_sub(shortest).max(content.start);
                content.start = to.min(latest);
            }
            Edge::End => {
                let earliest = (content.start + shortest).min(content.end);
                content.end = to.max(earliest).min(clip.length);
            }
        }
        clip.show(content);
        Some(())
    }

    /// Cuts the clip shown at a film time in two, and returns the second one. `None` where
    /// that would leave one of them shorter than the shortest length.
    pub(crate) fn split_at(&mut self, time: Duration) -> Option<ClipId> {
        let layout = self.layout();
        let shown = layout.clip_at(time)?;
        if time - shown.start < SHORTEST || shown.end() - time < SHORTEST {
            return None;
        }
        let point = Duration::from_micros(shown.content_at(time).as_micros() as u64);
        let index = self.index_of(shown.id)?;
        let id = self.new_name();
        let first = &mut self.main_track[index];
        let mut second = first.clone();
        second.id = id;
        first.show(shown.content.start..point);
        second.show(point..shown.content.end);
        // Both are as loud as before; the fades stay at the outer ends.
        first.levels.fade_out = Duration::ZERO;
        second.levels.fade_in = Duration::ZERO;
        self.main_track.insert(index + 1, second);
        Some(id)
    }

    /// The originals the film is made of.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Path> {
        let clips = self.main_track.iter().map(|clip| clip.source.as_path());
        clips.chain(self.sound_sources())
    }

    /// Whether the original is used for a clip, and so must have a picture.
    pub(crate) fn has_clip_of(&self, source: &Path) -> bool {
        self.main_track.iter().any(|clip| clip.source == source)
    }

    /// Every use of the original `from` now uses `to`. The lengths stay as they are.
    pub(crate) fn relocate(&mut self, from: &Path, to: &Path) {
        for clip in &mut self.main_track {
            if clip.source == from {
                clip.source = to.to_owned();
            }
        }
        self.relocate_sounds(from, to);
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
            let content = clip.content();
            let length = content.end - content.start;
            layout.clips.push(PlacedClip {
                id: clip.id,
                source: clip.source.clone(),
                start: layout.length,
                length,
                content,
                source_length: clip.length,
                levels: clip.levels.within(length),
            });
            layout.length += length;
        }
        layout.sounds = sounds::place(&self.sounds);
        layout
    }
}

/// A length of time as a whole number of microseconds, the finest FFmpeg tells.
pub(crate) mod microseconds {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use std::time::Duration;

    pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(u64::try_from(value.as_micros()).unwrap_or(u64::MAX))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        u64::deserialize(deserializer).map(Duration::from_micros)
    }
}
