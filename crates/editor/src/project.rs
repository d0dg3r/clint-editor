//! The project model: pure data and rules, without any media access.

use crate::EditError;
use crate::anchor::{Anchor, Split};
use crate::look::Look;
use crate::sounds::{self, Levels, PlacedSound, Sound};
use crate::text::TextStyle;
use crate::texts::{self, PlacedText, StoredText};
use serde::{Deserialize, Serialize};
use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Neither trimming nor splitting leaves a clip that is shown shorter than this.
const SHORTEST: Duration = Duration::from_millis(200);

/// The shortest and longest time a photo or title card can be shown.
pub const SHOWN_LENGTH: RangeInclusive<Duration> = SHORTEST..=Duration::from_secs(60);

/// How long a photo is shown until the user says otherwise.
pub(crate) const PHOTO_LENGTH: Duration = Duration::from_secs(4);

/// The editable description of a film. A copy of it is the complete state before an edit.
///
/// It is also what the project file holds, see `project_file`. A new field needs
/// `#[serde(default)]`, so that older files still open.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Project {
    main_track: Vec<Clip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) texts: Vec<StoredText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) sounds: Vec<Sound>,
    next_id: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Clip {
    id: ClipId,
    #[serde(flatten, deserialize_with = "kind_or_video")]
    kind: ClipKind,
    /// The length of the whole source. A photo or title card has none of its own: it is how
    /// long the clip is shown, and `trim` stays empty.
    #[serde(rename = "length_us", with = "microseconds")]
    length: Duration,
    /// The part of the source that is shown. `None` for the whole of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trim: Option<Trim>,
    #[serde(default, skip_serializing_if = "Levels::is_default")]
    levels: Levels,
    #[serde(default)]
    look: Look,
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

    fn is_still(&self) -> bool {
        match self.kind {
            ClipKind::Video { .. } => false,
            ClipKind::Photo { .. } | ClipKind::TitleCard(_) => true,
        }
    }

    fn set_still_length(&mut self, length: Duration) {
        // The finest the project file holds.
        let length = Duration::from_micros(length.as_micros() as u64);
        self.length = length.clamp(*SHOWN_LENGTH.start(), *SHOWN_LENGTH.end());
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

/// Names a text for as long as the project exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextId(pub(crate) u64);

impl TextId {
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
    Text(TextId),
    Sound(SoundId),
}

/// Where everything lies in film time.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    /// The main track, in order. The clips follow each other without gaps.
    pub clips: Vec<PlacedClip>,
    /// In the order they were added: a later one is in front.
    pub texts: Vec<PlacedText>,
    /// In the order they were added.
    pub sounds: Vec<PlacedSound>,
    /// The length of the film.
    pub length: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedClip {
    pub id: ClipId,
    pub kind: ClipKind,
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
    pub look: Look,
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
            .find(|clip| time >= clip.start && time < clip.end())
    }

    pub fn clip(&self, id: ClipId) -> Option<&PlacedClip> {
        self.clips.iter().find(|clip| clip.id == id)
    }

    /// What belongs to a clip, and is deleted with it.
    pub fn anchored_to(&self, clip: ClipId) -> Vec<Item> {
        let texts = self.texts.iter().filter(|text| text.clip == clip);
        texts.map(|text| Item::Text(text.id)).collect()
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
        let id = self.new_name();
        let clip = Clip {
            id,
            kind,
            length,
            trim: None,
            levels: Levels::default(),
            look: Look::default(),
        };
        self.main_track.insert(at, clip);
        id
    }

    fn new_name(&mut self) -> ClipId {
        ClipId(self.new_number())
    }

    /// Clips and everything else that has a name take it from the same numbers.
    pub(crate) fn new_number(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// The anchors of everything that has one.
    fn anchors_mut(&mut self) -> impl Iterator<Item = &mut Anchor> {
        self.texts.iter_mut().map(|text| &mut text.anchor)
    }

    /// Removes everything that belongs to a clip.
    fn delete_anchored(&mut self, clip: ClipId) {
        self.texts.retain(|text| text.anchor.clip() != clip);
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
        if clip.is_still() {
            // A photo has nothing to bring back: its end says how long it is shown.
            clip.set_still_length(match edge {
                Edge::Start => clip.length.saturating_sub(to),
                Edge::End => to,
            });
            return Some(());
        }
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
        let split = Split {
            first: shown.id,
            second: id,
            content: shown.content.clone(),
            at: point,
            from_zero: first.is_still(),
        };
        if first.is_still() {
            first.length = point;
            second.length -= point;
        } else {
            first.show(shown.content.start..point);
            second.show(point..shown.content.end);
        }
        // Both are as loud as before; the fades stay at the outer ends.
        first.levels.fade_out = Duration::ZERO;
        second.levels.fade_in = Duration::ZERO;
        self.main_track.insert(index + 1, second);
        for anchor in self.anchors_mut() {
            anchor.follow(&split);
        }
        Some(id)
    }

    /// The originals the film is made of.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Path> {
        let clips = self.main_track.iter().filter_map(|clip| clip.kind.source());
        clips.chain(self.sound_sources())
    }

    /// Whether the original is used for a clip, and so must have a picture.
    pub(crate) fn has_clip_of(&self, source: &Path) -> bool {
        let mut clips = self.main_track.iter();
        clips.any(|clip| clip.kind.source() == Some(source))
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
        self.relocate_sounds(from, to);
    }

    /// `None` if there is no such clip.
    pub(crate) fn delete_clip(&mut self, id: ClipId) -> Option<()> {
        let index = self.index_of(id)?;
        self.main_track.remove(index);
        self.delete_anchored(id);
        Some(())
    }

    /// Sets how long a photo or title card is shown, within `SHOWN_LENGTH`. A video's length is its own.
    pub(crate) fn set_length(&mut self, id: ClipId, length: Duration) -> Result<(), EditError> {
        let index = self.index_of(id).ok_or(EditError::Gone)?;
        let clip = &mut self.main_track[index];
        if !clip.is_still() {
            return Err(EditError::FixedLength);
        }
        clip.set_still_length(length);
        Ok(())
    }

    /// What the clips that use this original are.
    pub(crate) fn kind_of(&self, source: &Path) -> Option<&ClipKind> {
        self.main_track
            .iter()
            .map(|clip| &clip.kind)
            .find(|kind| kind.source() == Some(source))
    }

    /// Moves a clip so that it has the index `to`. `None` if there is no such clip.
    pub(crate) fn move_clip(&mut self, id: ClipId, to: usize) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = self.main_track.remove(index);
        self.main_track.insert(to.min(self.main_track.len()), clip);
        Some(())
    }

    /// How a clip looks, to change it. `None` if there is no such clip.
    pub(crate) fn look_mut(&mut self, id: ClipId) -> Option<&mut Look> {
        let index = self.index_of(id)?;
        Some(&mut self.main_track[index].look)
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
                kind: clip.kind.clone(),
                start: layout.length,
                length,
                content,
                source_length: clip.length,
                levels: clip.levels.within(length),
                look: clip.look,
            });
            layout.length += length;
        }
        layout.texts = texts::place(&self.texts, &layout);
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
