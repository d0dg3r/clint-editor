//! The project model: pure data and rules, without any media access.

use crate::anchor::{Anchor, Split};
use crate::animation::{Animated, Animation};
use crate::framing::fills;
use crate::look::Look;
use crate::movement::{Movement, Stretch};
use crate::overlays::{self, PlacedOverlay, StoredOverlay};
use crate::shown_part::ShownPart;
use crate::sounds::{self, Levels, PlacedSound, Sound};
use crate::speech_look::SpeechLook;
use crate::speed::Speed;
use crate::text::{self, Colours, Setting, TextFont, TextStyle};
use crate::texts::{self, PlacedText, StoredText};
use crate::transition::{TRANSITION_LENGTH, Transition, TransitionKind};
use crate::whisper::SpeechSource;
use crate::{AspectRatio, Borders, EditError, FrameRate, Size};
use serde::{Deserialize, Serialize};
use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Neither trimming nor splitting leaves a clip or a sound shorter than this.
pub(crate) const SHORTEST: Duration = Duration::from_millis(200);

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
    /// How texts from speech look when they are written.
    #[serde(default, skip_serializing_if = "is_default")]
    pub(crate) speech_look: SpeechLook,
    /// In their order: a later one is in front.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) overlays: Vec<StoredOverlay>,
    next_id: u64,
    /// The aspect ratio the user chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chosen_ratio: Option<AspectRatio>,
    /// The one the first video or photo selected, which counts until the user chooses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_ratio: Option<AspectRatio>,
    /// The one the first video selected.
    #[serde(default, skip_serializing_if = "is_default")]
    frame_rate: FrameRate,
    /// From before films had a frame rate: it stays at 30 whatever is added.
    #[serde(default, skip_serializing_if = "is_default")]
    made_before_frame_rates: bool,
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
    /// The size the source's picture is meant to be seen in. `None` in older files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<Size>,
    #[serde(default, skip_serializing_if = "is_default")]
    borders: Borders,
    /// Quarter turns clockwise, 0 to 3.
    #[serde(default, skip_serializing_if = "is_default")]
    rotation: u8,
    #[serde(default, skip_serializing_if = "is_default")]
    shown: ShownPart,
    /// Only a photo moves.
    #[serde(default, skip_serializing_if = "is_default")]
    movement: Option<Movement>,
    /// How much of the movement this clip goes through.
    #[serde(default, skip_serializing_if = "is_default")]
    movement_stretch: Stretch,
    /// How much of the animation of a title card's words goes by before and after this
    /// clip, in microseconds: nothing, unless the card was split.
    #[serde(default, skip_serializing_if = "is_default")]
    animation_beyond_us: [u64; 2],
    #[serde(default, skip_serializing_if = "Levels::is_default")]
    levels: Levels,
    /// The stretch of the source over which an evened clip is measured, where that is not
    /// the part it uses: the halves of a split clip keep the one they had together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    measured: Option<Trim>,
    #[serde(default)]
    look: Look,
    /// `Speed::Normal` for a photo or title card, which have none.
    #[serde(default, skip_serializing_if = "is_default")]
    speed: Speed,
    /// The change to the clip behind. The last clip has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transition: Option<Transition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Trim {
    #[serde(rename = "from_us", with = "microseconds")]
    from: Duration,
    #[serde(rename = "to_us", with = "microseconds")]
    to: Duration,
}

impl Trim {
    pub(crate) fn of(part: &Range<Duration>) -> Trim {
        Trim {
            from: part.start,
            to: part.end,
        }
    }

    /// Whatever the file says, the part lies within a source of this length.
    pub(crate) fn within(self, length: Duration) -> Range<Duration> {
        let from = self.from.min(length);
        from..self.to.min(length).max(from)
    }
}

impl Clip {
    fn content(&self) -> Range<Duration> {
        match self.trim {
            None => Duration::ZERO..self.length,
            Some(trim) => trim.within(self.length),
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
        let length = microsecond(length);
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
    /// Of the words, and of a box behind them.
    #[serde(default)]
    pub colours: Colours,
    #[serde(default)]
    pub font: TextFont,
    /// How its words appear and leave; the card itself stays.
    #[serde(default)]
    pub animation: Animation,
}

impl TitleCard {
    /// How long after its start a card shown for `length` has its words whole.
    fn appeared(&self, length: Duration) -> Duration {
        let characters = text::characters(&self.text);
        self.animation.appearing(characters, length, Duration::ZERO)
    }

    /// What its animation does to the words `into` a card shown for `length`.
    pub(crate) fn animated_at(&self, into: Duration, length: Duration) -> Animated {
        let characters = text::characters(&self.text);
        self.animation.at(characters, into, length, Duration::ZERO)
    }

    /// How its words are to be drawn: at the place and size of the style.
    pub(crate) fn setting(&self) -> Setting<'_> {
        Setting {
            words: &self.text,
            style: self.style,
            position: None,
            scale: 1.0,
            colours: self.colours,
            font: self.font,
            typed: None,
        }
    }

    /// Starts the words anew from a style: with its colours. The card keeps its own.
    pub fn restyle(&mut self, style: TextStyle) {
        self.style = style;
        self.colours = Colours::default();
    }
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

/// Names an overlay for as long as the project exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OverlayId(pub(crate) u64);

impl OverlayId {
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
    Overlay(OverlayId),
    /// The transition from this clip to the next.
    Transition(ClipId),
}

/// Where everything lies in film time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    /// The main track, in order. The clips follow each other without gaps; during a
    /// transition two of them overlap.
    pub clips: Vec<PlacedClip>,
    /// In the order they were added: a later one is in front.
    pub texts: Vec<PlacedText>,
    /// In the order they were added.
    pub sounds: Vec<PlacedSound>,
    /// In their order: a later one is in front. All of them lie behind the texts.
    pub overlays: Vec<PlacedOverlay>,
    /// The length of the film.
    pub length: Duration,
    /// The width of the film's picture in relation to its height.
    pub aspect_ratio: AspectRatio,
    /// The pictures per second of the film, as it is exported.
    pub frame_rate: FrameRate,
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
    pub(crate) measured: Option<Range<Duration>>,
    /// The part of the source that is shown, as points in the clip's content: times from the
    /// start of the source. Trimming changes this.
    pub content: Range<Duration>,
    /// The length of the whole source.
    pub source_length: Duration,
    /// The size the source's picture is meant to be seen in, before the clip's rotation.
    /// `None` if that was not noted.
    pub shape: Option<Size>,
    /// What is seen where the picture does not fill the film.
    pub borders: Borders,
    /// Quarter turns clockwise, 0 to 3.
    pub rotation: u8,
    /// The part of the picture that the film shows. A title card is always shown whole.
    pub shown: ShownPart,
    /// How a photo moves while it is shown.
    pub movement: Option<Movement>,
    pub(crate) movement_stretch: Stretch,
    pub(crate) animation_beyond_us: [u64; 2],
    pub look: Look,
    /// How fast a video plays.
    pub speed: Speed,
    /// The change to the next clip, no longer than the two allow.
    pub transition: Option<Transition>,
}

/// Film time and a clip's content are converted here and nowhere else.
impl PlacedClip {
    /// How long after its start the words of a title card are whole: at its start for the
    /// later part of a split card, which has nothing left to appear.
    pub fn words_appeared(&self) -> Duration {
        let ClipKind::TitleCard(card) = &self.kind else {
            return Duration::ZERO;
        };
        let (before, whole) = self.animation_time();
        let last = self
            .length
            .saturating_sub(FrameRate::default().frame_time(1));
        card.appeared(whole).saturating_sub(before).min(last)
    }

    /// What the animation of a title card's words does at a film time.
    pub(crate) fn words_animated_at(&self, card: &TitleCard, time: Duration) -> Animated {
        let (before, whole) = self.animation_time();
        card.animated_at(before + time.saturating_sub(self.start), whole)
    }

    /// How much of the animation went by before this clip, and how long all of it is.
    fn animation_time(&self) -> (Duration, Duration) {
        let [before, after] = self.animation_beyond_us.map(Duration::from_micros);
        (before, before + self.length + after)
    }

    /// The point in the content that is shown at a film time within the clip.
    pub fn content_at(&self, time: Duration) -> Duration {
        self.content.start + self.content_length(time.saturating_sub(self.start))
    }

    /// The film time at which a point in the content is shown. A point that is trimmed away
    /// counts as the clip's start (ADR 0001).
    pub fn film_time(&self, point: Duration) -> Duration {
        match point.checked_sub(self.content.start) {
            Some(into) if point < self.content.end => self.start + self.film_length(into),
            _ => self.start,
        }
    }

    /// What the film shows of the picture at a film time: left, top, width and height as
    /// fractions of the picture as it is seen, which is the shown part unless it moves.
    pub(crate) fn seen_at(&self, time: Duration) -> [f32; 4] {
        let part = self.shown.turned(self.rotation);
        let Some(movement) = self.movement else {
            return part;
        };
        let into = time.saturating_sub(self.start).min(self.length);
        let over = into.as_secs_f64() / self.length.as_secs_f64();
        movement.seen(part, self.movement_stretch.progress(over))
    }

    /// How much content goes by in a length of film time.
    pub fn content_length(&self, length: Duration) -> Duration {
        self.speed.content_length(length)
    }

    /// How long it takes to show a length of content.
    pub fn film_length(&self, content: Duration) -> Duration {
        self.speed.film_length(content)
    }

    /// The stretch of the source over which its loudness is evened.
    pub(crate) fn measured_over(&self) -> Range<Duration> {
        self.measured
            .clone()
            .unwrap_or_else(|| self.content.clone())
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
    /// The clip shown at a film time. At a cut that is the clip which starts there, and
    /// during a transition the one that started later.
    pub fn clip_at(&self, time: Duration) -> Option<&PlacedClip> {
        self.clips
            .iter()
            .rfind(|clip| time >= clip.start && time < clip.end())
    }

    /// The longest transition that fits behind a clip: half of the shorter of it and the
    /// next one. `None` for the last clip.
    pub fn longest_transition(&self, clip: ClipId) -> Option<Duration> {
        let index = self.clips.iter().position(|c| c.id == clip)?;
        let next = self.clips.get(index + 1)?;
        Some(longest(self.clips[index].length, next.length))
    }

    pub fn clip(&self, id: ClipId) -> Option<&PlacedClip> {
        self.clips.iter().find(|clip| clip.id == id)
    }

    pub fn text(&self, id: TextId) -> Option<&PlacedText> {
        self.texts.iter().find(|text| text.id == id)
    }

    pub fn sound(&self, id: SoundId) -> Option<&PlacedSound> {
        self.sounds.iter().find(|sound| sound.id == id)
    }

    pub fn overlay(&self, id: OverlayId) -> Option<&PlacedOverlay> {
        self.overlays.iter().find(|overlay| overlay.id == id)
    }

    /// The clips that `items` stand for, in the order of the film, if they stand for
    /// clips: every one of them is a clip, or goes with one that is among them, as what is
    /// attached to it and the transition behind it do. `None` if anything else is among
    /// them, so that nothing acts on a part of them alone.
    pub fn clips_carrying(&self, items: &[Item]) -> Option<Vec<ClipId>> {
        let clips: Vec<ClipId> = (self.clips.iter().map(|clip| clip.id))
            .filter(|&id| items.contains(&Item::Clip(id)))
            .collect();
        let attached: Vec<Item> = clips.iter().flat_map(|&id| self.anchored_to(id)).collect();
        let carried = |item: &Item| match *item {
            Item::Clip(id) | Item::Transition(id) => clips.contains(&id),
            other => attached.contains(&other),
        };
        (!clips.is_empty() && items.iter().all(carried)).then_some(clips)
    }

    /// The texts that hang on a comment, and are deleted with it.
    pub fn texts_of_comment(&self, sound: SoundId) -> Vec<Item> {
        let texts =
            (self.texts.iter()).filter(|text| text.with_comment && text.from_sound == Some(sound));
        texts.map(|text| Item::Text(text.id)).collect()
    }

    /// What belongs to a clip, and is deleted with it.
    pub fn anchored_to(&self, clip: ClipId) -> Vec<Item> {
        let texts = self.texts.iter().filter(|text| {
            // A comment's words go where the comment goes, also while they are seen over
            // another clip.
            let pin = text.from_sound.and_then(|sound| self.sound(sound)?.clip);
            text.clip == clip && (!text.with_comment || pin == Some(clip))
        });
        let overlays = self.overlays.iter().filter(|overlay| overlay.clip == clip);
        let pinned = self.sounds.iter().filter(|sound| sound.clip == Some(clip));
        texts
            .map(|text| Item::Text(text.id))
            .chain(overlays.map(|overlay| Item::Overlay(overlay.id)))
            .chain(pinned.map(|sound| Item::Sound(sound.id)))
            .collect()
    }

    /// Whether a clip's picture leaves part of the film's empty, so that its border setting
    /// makes a difference. Also true where the shape of the picture is not known.
    pub fn has_borders(&self, id: ClipId) -> bool {
        self.has_borders_in(id, self.aspect_ratio)
    }

    /// Like `has_borders`, in a film of another shape, as an export may have.
    pub fn has_borders_in(&self, id: ClipId, ratio: AspectRatio) -> bool {
        let Some(clip) = self.clip(id) else {
            return false;
        };
        if clip.source().is_none() {
            return false;
        }
        let Some(mut shape) = clip.shape else {
            return true;
        };
        if clip.rotation % 2 == 1 {
            shape = shape.turned();
        }
        let (width, height) = ratio.parts();
        let [_, _, part_width, part_height] = clip.shown.turned(clip.rotation);
        !fills(
            shape.width as f32 * part_width / (shape.height as f32 * part_height),
            width as f32 / height as f32,
        )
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
        let at = self.index_behind(playhead);
        self.insert_clip(at, kind, length)
    }

    /// The index behind the clip at the playhead, the end if the playhead is past it.
    fn index_behind(&self, playhead: Duration) -> usize {
        let layout = self.layout();
        layout
            .clip_at(playhead)
            .and_then(|shown| self.index_of(shown.id))
            .map_or(self.main_track.len(), |index| index + 1)
    }

    fn insert_clip(&mut self, at: usize, kind: ClipKind, length: Duration) -> ClipId {
        let id = self.new_name();
        let clip = Clip {
            id,
            kind,
            length,
            trim: None,
            shape: None,
            borders: Borders::default(),
            rotation: 0,
            shown: ShownPart::default(),
            movement: None,
            movement_stretch: Stretch::default(),
            animation_beyond_us: [0; 2],
            levels: Levels::default(),
            measured: None,
            look: Look::default(),
            speed: Speed::default(),
            transition: None,
        };
        self.main_track.insert(at, clip);
        id
    }

    /// Notes the shape of a new clip's picture. In a film without another video or photo
    /// it selects the aspect ratio.
    pub(crate) fn set_shape(&mut self, id: ClipId, shape: Size) {
        let others =
            (self.main_track.iter()).any(|clip| clip.id != id && clip.kind.source().is_some());
        if let Some(index) = self.index_of(id) {
            self.main_track[index].shape = Some(shape);
            if !others {
                self.first_ratio = Some(AspectRatio::nearest(shape));
            }
        }
    }

    /// Notes how many pictures a second a new clip's video has. In a film without another
    /// video it selects the frame rate.
    pub(crate) fn select_frame_rate_if_first_video(&mut self, id: ClipId, pictures: f64) {
        let video = |clip: &Clip| matches!(clip.kind, ClipKind::Video { .. });
        let first = !(self.main_track.iter()).any(|clip| clip.id != id && video(clip));
        if first && !self.made_before_frame_rates {
            self.frame_rate = FrameRate::for_video(pictures);
        }
    }

    /// For a project read from a file from before films had a frame rate. An empty one
    /// is no film yet and may still choose.
    pub(crate) fn keep_30_unless_empty(&mut self) {
        self.made_before_frame_rates = !self.is_empty();
    }

    fn aspect_ratio(&self) -> AspectRatio {
        self.chosen_ratio.or(self.first_ratio).unwrap_or_default()
    }

    pub(crate) fn set_aspect_ratio(&mut self, ratio: AspectRatio) {
        // Choosing what an existing film has already would be a step that changes nothing.
        if ratio != self.aspect_ratio() || self.main_track.is_empty() {
            self.chosen_ratio = Some(ratio);
        }
    }

    /// `None` if there is no such clip.
    pub(crate) fn set_borders(&mut self, id: ClipId, borders: Borders) -> Option<()> {
        let index = self.index_of(id)?;
        self.main_track[index].borders = borders;
        Some(())
    }

    /// Turns a video or photo by a quarter clockwise. `None` if there is no such clip.
    pub(crate) fn rotate(&mut self, id: ClipId) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        clip.kind.source()?;
        clip.rotation = (clip.rotation + 1) % 4;
        Some(())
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
        let pins = self
            .sounds
            .iter_mut()
            .filter_map(|sound| sound.pin.as_mut());
        let texts = self.texts.iter_mut().filter_map(StoredText::anchor_mut);
        texts
            .chain(self.overlays.iter_mut().map(|overlay| &mut overlay.anchor))
            .chain(pins)
    }

    /// Copies everything that belongs to clips for their copies, given as pairs of
    /// original and copy.
    fn copy_anchored(&mut self, copies: &[(ClipId, ClipId)]) {
        // All sounds first: words on one clip may be taken from a comment on another.
        let mut sounds = Vec::new();
        for &(clip, copy) in copies {
            sounds.extend(self.copy_sounds(clip, copy));
        }
        for &(clip, copy) in copies {
            self.copy_texts(clip, copy, copies, &sounds);
            self.copy_overlays(clip, copy);
        }
        self.copy_comment_texts(&sounds);
    }

    /// Removes everything that belongs to a clip.
    fn delete_anchored(&mut self, clip: ClipId) {
        self.texts
            .retain(|text| text.anchor().is_none_or(|anchor| anchor.clip() != clip));
        self.overlays
            .retain(|overlay| overlay.anchor.clip() != clip);
        let pinned: Vec<SoundId> = (self.sounds.iter())
            .filter(|sound| sound.pin.is_some_and(|pin| pin.clip() == clip))
            .map(Sound::id)
            .collect();
        for sound in pinned {
            self.delete_sound(sound);
        }
    }

    /// Switches "even out loudness" for every video; only videos bring sound along.
    pub(crate) fn even_loudness(&mut self, on: bool) {
        for clip in &mut self.main_track {
            if matches!(clip.kind, ClipKind::Video { .. }) {
                clip.levels.even = on;
                // Each piece is measured by itself again.
                clip.measured = None;
            }
        }
    }

    pub(crate) fn set_clip_levels(&mut self, id: ClipId, levels: Levels) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        // Switched off or on, it is measured over what it uses.
        if levels.even != clip.levels.even {
            clip.measured = None;
        }
        clip.levels = levels;
        Some(())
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
        let to = microsecond(to);
        let mut content = clip.content();
        let used = content.clone();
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
        // A trimmed piece is measured over what it uses now.
        if content != used {
            clip.measured = None;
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
        let point = microsecond(shown.content_at(time));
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
        if first.movement.is_some() {
            // The two move on as the one did.
            let over = point.as_secs_f64() / first.length.as_secs_f64();
            [first.movement_stretch, second.movement_stretch] = first.movement_stretch.cut(over);
        }
        if matches!(&first.kind, ClipKind::TitleCard(card) if card.animation != Animation::None) {
            // The words appear and leave at the outer ends and stand still at the cut.
            let microseconds = |time: Duration| u64::try_from(time.as_micros()).unwrap_or(u64::MAX);
            first.animation_beyond_us[1] += microseconds(first.length - point);
            second.animation_beyond_us[0] += microseconds(point);
        }
        if first.is_still() {
            first.length = point;
            second.length -= point;
        } else {
            first.show(shown.content.start..point);
            second.show(point..shown.content.end);
        }
        // Both are measured over what they were measured over together, so that the split
        // changes no sample, and cutting out a moment leaves no step.
        if first.levels.even {
            let together = first.measured.unwrap_or(Trim::of(&shown.content));
            (first.measured, second.measured) = (Some(together), Some(together));
        }
        first.transition = None;
        // Both are as loud as before; the fades stay at the outer ends.
        first.levels.fade_out = Duration::ZERO;
        second.levels.fade_in = Duration::ZERO;
        self.main_track.insert(index + 1, second);
        for anchor in self.anchors_mut() {
            anchor.follow(&split);
        }
        self.split_speech(&split);
        Some(id)
    }

    /// Puts copies of clips behind the last of them, in their order, with copies of what
    /// is anchored to them, and returns the first copy. `None`, and nothing changes, if
    /// one of them is not there.
    pub(crate) fn duplicate_clips(&mut self, ids: &[ClipId]) -> Option<ClipId> {
        let ids = self.in_film_order(ids)?;
        let last = self.index_of(*ids.last()?)?;
        let mut copies = Vec::new();
        for (at, &id) in (last + 1..).zip(&ids) {
            let copy = self.new_name();
            let mut clip = self.main_track[self.index_of(id)?].clone();
            clip.id = copy;
            self.main_track.insert(at, clip);
            copies.push((id, copy));
        }
        // It leads to the clip behind, which the copies are in front of now.
        self.main_track[last].transition = None;
        self.end_without_transition();
        self.copy_anchored(&copies);
        copies.first().map(|&(_, copy)| copy)
    }

    /// A project of nothing but `items` and what is attached to them, for `paste`: clips,
    /// or one text, overlay or sound. `None` for anything else and for what is not there.
    pub(crate) fn copy_of(&self, items: &[Item]) -> Option<Project> {
        let mut copied = Project::default();
        match *items {
            [Item::Text(id)] => {
                let text = self.texts.iter().find(|text| text.id() == id)?;
                copied.texts.push(text.clone());
            }
            [Item::Overlay(id)] => {
                let overlay = self.overlays.iter().find(|overlay| overlay.id() == id)?;
                copied.overlays.push(overlay.clone());
            }
            [Item::Sound(id)] => {
                let sound = self.sounds.iter().find(|sound| sound.id() == id)?;
                copied.sounds.push(sound.clone());
                let texts = self.texts.iter().filter(|text| text.comment() == Some(id));
                copied.texts.extend(texts.cloned());
            }
            _ => {
                let clip = |item: &Item| match *item {
                    Item::Clip(id) => Some(id),
                    _ => None,
                };
                let clips: Option<Vec<ClipId>> = items.iter().map(clip).collect();
                return self.copy_of_clips(&clips?);
            }
        }
        self.note_comments(&mut copied);
        Some(copied)
    }

    /// `copy_of` for clips, which keep the order of the film. `None` without clips and if
    /// one of them is not there.
    fn copy_of_clips(&self, ids: &[ClipId]) -> Option<Project> {
        let ids = self.in_film_order(ids)?;
        if ids.is_empty() {
            return None;
        }
        let mut copied = Project::default();
        let clips = self.main_track.iter().filter(|clip| ids.contains(&clip.id));
        copied.main_track.extend(clips.cloned());
        let goes = |anchor: Anchor| ids.contains(&anchor.clip());
        let overlays = self.overlays.iter().filter(|o| goes(o.anchor));
        copied.overlays.extend(overlays.cloned());
        let sounds = self.sounds.iter().filter(|s| s.pin.is_some_and(goes));
        copied.sounds.extend(sounds.cloned());
        let comments: Vec<SoundId> = copied.sounds.iter().map(Sound::id).collect();
        let texts = self.texts.iter().filter(|text| match text.anchor() {
            Some(anchor) => goes(anchor),
            None => text
                .comment()
                .is_some_and(|sound| comments.contains(&sound)),
        });
        copied.texts.extend(texts.cloned());
        self.note_comments(&mut copied);
        Some(copied)
    }

    /// Older files say that of a comment only in its texts, which may stay behind.
    fn note_comments(&self, copied: &mut Project) {
        for sound in &mut copied.sounds {
            sound.comment |= self.is_comment(sound.id());
        }
    }

    /// Puts what `copy_of` took into the film as something new: clips behind the one at
    /// the film time `at` with what was attached to them, anything else from `at` on.
    /// Returns the first clip, or what else it was. Nothing changes if it needs a clip and
    /// there is none. `video_rate` is that of the first video among the clips that can be
    /// opened. With `at_home`, `copied` was taken from this project.
    pub(crate) fn paste(
        &mut self,
        copied: &Project,
        at: Duration,
        mut video_rate: Option<f64>,
        at_home: bool,
    ) -> Result<Item, EditError> {
        if !copied.main_track.is_empty() {
            let behind = self.index_behind(at);
            let mut copies = Vec::new();
            for (index, original) in (behind..).zip(&copied.main_track) {
                let id = self.new_name();
                let clip = Clip {
                    id,
                    ..original.clone()
                };
                self.main_track.insert(index, clip);
                if let Some(shape) = original.shape.filter(|_| original.kind.source().is_some()) {
                    self.set_shape(id, shape);
                }
                // Asked while the videos behind it are not there yet.
                if matches!(original.kind, ClipKind::Video { .. })
                    && let Some(pictures) = video_rate.take()
                {
                    self.select_frame_rate_if_first_video(id, pictures);
                }
                copies.push((original.id, id));
            }
            self.end_without_transition();
            let in_copy = |anchor: Anchor| {
                let copy = copies
                    .iter()
                    .find(|(original, _)| *original == anchor.clip());
                copy.map_or(anchor, |&(_, copy)| anchor.in_copy(copy))
            };
            self.add_copies(copied, in_copy, &copies, None, at, at_home);
            return Ok(Item::Clip(copies[0].1));
        }
        // What is not a clip is alone, and gets an anchor of its own if it had one.
        let layout = self.layout();
        let pinned = copied.sounds.iter().any(|sound| sound.pin.is_some());
        // A comment's texts come along with it and need no anchor.
        let texts = copied.texts.iter().any(|text| {
            let comment = text.comment();
            comment.is_none_or(|of| !copied.sounds.iter().any(|sound| sound.id() == of))
        });
        let anchor = if texts || !copied.overlays.is_empty() {
            Some(Anchor::seen_at(&layout, at).ok_or(EditError::NoClip)?)
        } else if pinned {
            // As when pinning: past the end there is no clip it could start over.
            if at >= layout.length {
                return Err(EditError::NoClip);
            }
            Anchor::at(&layout, at)
        } else {
            None
        };
        let anchored = |old| anchor.unwrap_or(old);
        let added = self.add_copies(copied, anchored, &[], anchor, at, at_home);
        added.ok_or(EditError::Gone)
    }

    /// Adds the texts, overlays and sounds of `copied` under new names, each anchored where
    /// `anchored` puts its old anchor. A sound that is not pinned starts at `at`. With
    /// `at_home`, words of this film whose sound is gone, as after cutting it, belong to
    /// its copy. Returns one of them.
    fn add_copies(
        &mut self,
        copied: &Project,
        anchored: impl Fn(Anchor) -> Anchor,
        clips: &[(ClipId, ClipId)],
        alone: Option<Anchor>,
        at: Duration,
        at_home: bool,
    ) -> Option<Item> {
        let mut added = None;
        let mut sounds = Vec::new();
        for sound in &copied.sounds {
            let gone = !self.sounds.iter().any(|own| own.id() == sound.id());
            let id = SoundId(self.new_number());
            if at_home && gone {
                self.hand_on_texts(sound.id(), id);
            }
            let pin = sound.pin.map(&anchored);
            let copy = sound.renamed(id, pin, microsecond_from(at));
            self.sounds.push(copy);
            sounds.push((sound.id(), id));
            added = Some(Item::Sound(id));
        }
        for text in &copied.texts {
            let id = TextId(self.new_number());
            // Words taken from a sound that came along belong to its copy.
            let of = text.source_among(&sounds, clips);
            let anchor = match text.anchor() {
                Some(old) => Some(anchored(old)),
                // On the copy of its comment; a text copied by itself gets an anchor.
                None if matches!(of, Some(SpeechSource::Comment(_))) => None,
                None => alone,
            };
            let copy = text.renamed(id, anchor, of);
            // What was added is the comment, not the words that came with it.
            if copy.comment().is_none() {
                added = Some(Item::Text(id));
            }
            self.texts.push(copy);
        }
        for overlay in &copied.overlays {
            let id = OverlayId(self.new_number());
            let copy = overlay.renamed(id, anchored(overlay.anchor));
            self.overlays.push(copy);
            added = Some(Item::Overlay(id));
        }
        added
    }

    /// Whether there is nothing in the film that could be lost.
    pub(crate) fn is_empty(&self) -> bool {
        self.main_track.is_empty()
            && self.texts.is_empty()
            && self.sounds.is_empty()
            && self.overlays.is_empty()
    }

    /// How many things the film is made of.
    pub(crate) fn item_count(&self) -> usize {
        self.main_track.len() + self.texts.len() + self.sounds.len() + self.overlays.len()
    }

    /// What the film begins with.
    pub(crate) fn first_clip(&self) -> Option<&ClipKind> {
        self.main_track.first().map(|clip| &clip.kind)
    }

    /// The originals of the videos on the main track, in its order.
    pub(crate) fn videos(&self) -> impl Iterator<Item = &Path> {
        self.main_track.iter().filter_map(|clip| match &clip.kind {
            ClipKind::Video { source } => Some(source.as_path()),
            ClipKind::Photo { .. } | ClipKind::TitleCard(_) => None,
        })
    }

    /// The originals the film is made of.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Path> {
        let clips = self.main_track.iter().filter_map(|clip| clip.kind.source());
        clips
            .chain(self.sound_sources())
            .chain(self.overlay_sources())
    }

    /// Whether the original is used for a clip or an overlay, and so must have a picture.
    pub(crate) fn needs_picture(&self, source: &Path) -> bool {
        self.is_photo(source).is_some()
    }

    /// Every use of the original `from` now uses `to`; clips take its picture's shape, which
    /// a sound has none of. The lengths stay as they are.
    pub(crate) fn relocate(&mut self, from: &Path, to: &Path, shape: Option<Size>) {
        for clip in &mut self.main_track {
            if let Some(source) = clip.kind.source_mut()
                && source == from
            {
                *source = to.to_owned();
                clip.shape = shape;
            }
        }
        self.relocate_sounds(from, to);
        self.relocate_overlays(from, to, shape);
    }

    /// `None` if there is no such clip.
    pub(crate) fn delete_clip(&mut self, id: ClipId) -> Option<()> {
        let index = self.index_of(id)?;
        self.main_track.remove(index);
        self.delete_anchored(id);
        self.end_without_transition();
        Some(())
    }

    /// `None` if there is no such clip or it has no transition.
    pub(crate) fn delete_transition(&mut self, id: ClipId) -> Option<()> {
        let index = self.index_of(id)?;
        self.main_track[index].transition.take().map(drop)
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

    /// Whether this original is used as a photo rather than a video. `None` if neither
    /// a clip nor an overlay uses it.
    pub(crate) fn is_photo(&self, source: &Path) -> Option<bool> {
        let kinds = self.main_track.iter().map(|clip| &clip.kind);
        let clip = kinds
            .filter(|kind| kind.source() == Some(source))
            .map(|kind| matches!(kind, ClipKind::Photo { .. }))
            .next();
        clip.or_else(|| self.overlay_is_photo(source))
    }

    /// Moves clips so that they stand together, in their order, with `to` others before
    /// them. `None`, and nothing moves, if one of them is not there.
    pub(crate) fn move_clips(&mut self, ids: &[ClipId], to: usize) -> Option<()> {
        self.in_film_order(ids)?;
        let (moved, mut others): (Vec<Clip>, Vec<Clip>) = std::mem::take(&mut self.main_track)
            .into_iter()
            .partition(|clip| ids.contains(&clip.id));
        let at = to.min(others.len());
        others.splice(at..at, moved);
        self.main_track = others;
        self.end_without_transition();
        Some(())
    }

    /// These clips, each once, in the order of the film. `None` if one of them is not there.
    fn in_film_order(&self, ids: &[ClipId]) -> Option<Vec<ClipId>> {
        ids.iter().try_for_each(|&id| self.index_of(id).map(drop))?;
        let all = self.main_track.iter().map(|clip| clip.id);
        Some(all.filter(|id| ids.contains(id)).collect())
    }

    /// A clip that has become the last one loses its transition, so that it does not turn
    /// up again when a clip is added behind.
    fn end_without_transition(&mut self) {
        if let Some(last) = self.main_track.last_mut() {
            last.transition = None;
        }
    }

    /// Chooses how a clip changes into the next, or takes that away. The length is kept
    /// within `TRANSITION_LENGTH`; what the two clips allow is decided by `layout`.
    pub(crate) fn set_transition(
        &mut self,
        id: ClipId,
        transition: Option<Transition>,
    ) -> Result<(), EditError> {
        let index = self.index_of(id).ok_or(EditError::Gone)?;
        if transition.is_some() && index + 1 == self.main_track.len() {
            return Err(EditError::NoClip);
        }
        self.main_track[index].transition = transition.map(|mut transition| {
            let (min, max) = (*TRANSITION_LENGTH.start(), *TRANSITION_LENGTH.end());
            let length = transition.length.clamp(min, max);
            // The finest the project file holds.
            transition.length = microsecond(length);
            transition
        });
        Ok(())
    }

    pub(crate) fn set_transition_kind(
        &mut self,
        id: ClipId,
        kind: TransitionKind,
    ) -> Result<(), EditError> {
        let index = self.index_of(id).ok_or(EditError::Gone)?;
        let mut transition = self.main_track[index].transition.unwrap_or_default();
        transition.kind = kind;
        self.set_transition(id, Some(transition))
    }

    /// The same film with a cut wherever it has a transition.
    pub(crate) fn without_transitions(&self) -> Project {
        let mut project = self.clone();
        for clip in &mut project.main_track {
            clip.transition = None;
        }
        project
    }

    /// Lets a video play slower or faster. `None` if there is no video with this name.
    pub(crate) fn set_speed(&mut self, id: ClipId, speed: Speed) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        if clip.is_still() {
            return None;
        }
        let old = std::mem::replace(&mut clip.speed, speed);
        self.stretch_speech(id, old, speed);
        Some(())
    }

    /// `None` if there is no video or photo with this name: a title card is shown whole.
    pub(crate) fn set_shown_part(&mut self, id: ClipId, part: ShownPart) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        clip.kind.source()?;
        clip.shown = part.checked();
        Some(())
    }

    /// `None` if there is no photo with this name: nothing else moves.
    pub(crate) fn set_movement(&mut self, id: ClipId, movement: Option<Movement>) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        matches!(clip.kind, ClipKind::Photo { .. }).then(|| {
            clip.movement = movement;
            clip.movement_stretch = Stretch::default();
        })
    }

    /// How a clip looks, to change it. `None` if there is no such clip.
    pub(crate) fn look_mut(&mut self, id: ClipId) -> Option<&mut Look> {
        let index = self.index_of(id)?;
        Some(&mut self.main_track[index].look)
    }

    /// `None` if there is no title card with this name.
    pub(crate) fn set_title_card(&mut self, id: ClipId, card: TitleCard) -> Option<()> {
        let index = self.index_of(id)?;
        let clip = &mut self.main_track[index];
        match &mut clip.kind {
            ClipKind::TitleCard(old) => {
                // Another animation is a whole one, also for a part of a split card.
                if old.animation != card.animation {
                    clip.animation_beyond_us = [0; 2];
                }
                *old = card;
            }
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
        let mut layout = Layout {
            aspect_ratio: self.aspect_ratio(),
            frame_rate: self.frame_rate,
            ..Layout::default()
        };
        let length_of = |clip: &Clip| {
            let content = clip.content();
            clip.speed.film_length(content.end - content.start)
        };
        let mut start = Duration::ZERO;
        for (index, clip) in self.main_track.iter().enumerate() {
            let length = length_of(clip);
            let transition = self.main_track.get(index + 1).and_then(|next| {
                let mut transition = clip.transition?;
                transition.length = transition.length.min(longest(length, length_of(next)));
                Some(transition)
            });
            layout.clips.push(PlacedClip {
                id: clip.id,
                kind: clip.kind.clone(),
                start,
                length,
                content: clip.content(),
                source_length: clip.length,
                shape: clip.shape,
                borders: clip.borders,
                rotation: clip.rotation % 4,
                shown: clip.shown.checked(),
                movement: clip.movement,
                movement_stretch: clip.movement_stretch,
                animation_beyond_us: clip.animation_beyond_us,
                levels: clip.levels.within(length),
                measured: clip.measured.map(|over| over.within(clip.length)),
                look: clip.look,
                speed: clip.speed,
                transition,
            });
            layout.length = start + length;
            start = layout.length - transition.map_or(Duration::ZERO, |t| t.length);
        }
        layout.sounds = sounds::place(&self.sounds, &layout);
        // Older files say that of a comment only in its texts, shown or not.
        for sound in &mut layout.sounds {
            sound.comment |= self.is_comment(sound.id);
        }
        layout.texts = texts::place(&self.texts, &layout);
        layout.overlays = overlays::place(&self.overlays, &layout);
        layout
    }
}

/// The longest transition between two clips of these lengths.
fn longest(before: Duration, after: Duration) -> Duration {
    before.min(after) / 2
}

/// Left out of the project file.
pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// The finest the project file holds.
pub(crate) fn microsecond(time: Duration) -> Duration {
    Duration::from_micros(time.as_micros() as u64)
}

/// The first whole microsecond that is not before a film time. A clip may start between
/// two: what is placed at its start must not land in the clip before.
pub(crate) fn microsecond_from(time: Duration) -> Duration {
    microsecond(time + Duration::from_nanos(999))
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
