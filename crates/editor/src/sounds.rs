//! Sounds: recordings at their own film time next to the main track, and how loud they and
//! the clips are. Pure data and rules, like the rest of the project model.

use crate::EditError;
use crate::anchor::{Anchor, lanes, with_copies};
use crate::project::{
    ClipId, Edge, Item, Layout, Project, SHORTEST, SoundId, Trim, microsecond, microsecond_from,
    microseconds,
};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The loudest volume that can be set, in percent.
pub const LOUDEST: u32 = 200;

/// How much of the steady noise of a recording is taken away, such as wind, hum and fans.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoiseReduction {
    #[default]
    Off,
    Light,
    Strong,
}

impl NoiseReduction {
    pub const ALL: [NoiseReduction; 3] = [Self::Off, Self::Light, Self::Strong];
}

/// How loud something is, and how clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Levels {
    /// In percent of how it was recorded, up to `LOUDEST`.
    pub volume: u32,
    /// How long it takes from silence to the volume, at its start.
    #[serde(rename = "fade_in_us", with = "microseconds")]
    pub fade_in: Duration,
    /// How long it takes to silence again, up to where it is last heard.
    #[serde(rename = "fade_out_us", with = "microseconds")]
    pub fade_out: Duration,
    /// Taken out of the recording itself, before anything else is done to its sound.
    #[serde(skip_serializing_if = "is_off")]
    pub noise: NoiseReduction,
    /// Brought to the same loudness as everything else that is, before `volume` applies.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub even: bool,
    /// Lowered while a clip, an overlay or a comment is heard speaking over it. Only a
    /// sound that is not a comment has this.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quieter_during_speech: bool,
}

fn is_off(noise: &NoiseReduction) -> bool {
    *noise == NoiseReduction::Off
}

impl Default for Levels {
    fn default() -> Levels {
        Levels {
            volume: 100,
            fade_in: Duration::ZERO,
            fade_out: Duration::ZERO,
            noise: NoiseReduction::Off,
            even: false,
            quieter_during_speech: false,
        }
    }
}

impl Levels {
    pub(crate) fn is_default(&self) -> bool {
        *self == Levels::default()
    }

    /// What can be set for something of this length.
    pub(crate) fn within(self, length: Duration) -> Levels {
        let whole = |time: Duration| microsecond(time.min(length));
        Levels {
            volume: self.volume.min(LOUDEST),
            fade_in: whole(self.fade_in),
            fade_out: whole(self.fade_out),
            noise: self.noise,
            even: self.even,
            quieter_during_speech: self.quieter_during_speech,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sound {
    id: SoundId,
    source: PathBuf,
    /// The length of the whole source.
    #[serde(rename = "source_length_us", with = "microseconds")]
    source_length: Duration,
    /// Where it starts in film time, whatever happens to the clips. Not used while `pin`
    /// is there.
    #[serde(rename = "start_us", with = "microseconds")]
    start: Duration,
    /// The part of the source that is heard.
    #[serde(rename = "from_us", with = "microseconds")]
    from: Duration,
    #[serde(rename = "to_us", with = "microseconds")]
    to: Duration,
    #[serde(default, skip_serializing_if = "Levels::is_default")]
    levels: Levels,
    /// The stretch of the source over which an evened sound is measured, where that is not
    /// the part that is heard. As for a clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    measured: Option<Trim>,
    /// A pinned sound starts where this point of its anchor clip is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pin: Option<Anchor>,
    /// A spoken comment: recognition may run on it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) comment: bool,
}

impl Sound {
    pub(crate) fn id(&self) -> SoundId {
        self.id
    }

    /// A copy under another name. `start` counts while `pin` is `None`.
    pub(crate) fn renamed(&self, id: SoundId, pin: Option<Anchor>, start: Duration) -> Sound {
        Sound {
            id,
            pin,
            start,
            ..self.clone()
        }
    }

    fn content(&self) -> Range<Duration> {
        // Whatever the file says, the part lies within the source.
        let from = self.from.min(self.source_length);
        from..self.to.min(self.source_length).max(from)
    }
}

/// A sound where it lies in the film.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedSound {
    pub id: SoundId,
    pub source: PathBuf,
    /// The anchor clip of a pinned sound.
    pub clip: Option<ClipId>,
    /// Where it starts in film time.
    pub start: Duration,
    /// How long it lasts. What lies past the film's end is not heard.
    pub length: Duration,
    /// The part of the source that is heard, as times from its start.
    pub content: Range<Duration>,
    /// The length of the whole source.
    pub source_length: Duration,
    pub levels: Levels,
    pub(crate) measured: Option<Range<Duration>>,
    /// The lane it is shown in, counted from zero. Sounds that overlap have different ones.
    pub lane: usize,
    /// A spoken comment, whose words can be written as texts again.
    pub comment: bool,
}

impl PlacedSound {
    /// The stretch of the source over which its loudness is evened.
    pub(crate) fn measured_over(&self) -> Range<Duration> {
        self.measured
            .clone()
            .unwrap_or_else(|| self.content.clone())
    }

    pub fn end(&self) -> Duration {
        self.start + self.length
    }
}

/// The sounds with the lanes they are shown in: each takes the first one that is free.
pub(crate) fn place(sounds: &[Sound], layout: &Layout) -> Vec<PlacedSound> {
    let mut placed: Vec<PlacedSound> = sounds
        .iter()
        .map(|sound| {
            let content = sound.content();
            let length = content.end - content.start;
            // A damaged project file may name a clip that is not there.
            let pinned = sound.pin.and_then(|pin| pin.place(layout));
            PlacedSound {
                id: sound.id,
                source: sound.source.clone(),
                clip: pinned.map(|(clip, _)| clip.id),
                start: pinned.map_or(sound.start, |(_, start)| start),
                length,
                content,
                source_length: sound.source_length,
                levels: sound.levels.within(length),
                measured: sound.measured.map(|over| over.within(sound.source_length)),
                lane: 0,
                comment: sound.comment,
            }
        })
        .collect();
    let spans: Vec<_> = placed.iter().map(|s| (s.start, s.end())).collect();
    for (sound, lane) in placed.iter_mut().zip(lanes(&spans)) {
        sound.lane = lane;
    }
    placed
}

impl Project {
    pub(crate) fn add_sound(&mut self, source: PathBuf, length: Duration, at: Duration) -> SoundId {
        let id = SoundId(self.new_number());
        let length = microsecond(length);
        self.sounds.push(Sound {
            id,
            source,
            source_length: length,
            start: microsecond_from(at),
            from: Duration::ZERO,
            to: length,
            levels: Levels::default(),
            measured: None,
            pin: None,
            comment: false,
        });
        id
    }

    /// Marks a sound as a spoken comment, so recognition can run on it again.
    pub(crate) fn mark_comment(&mut self, id: SoundId) {
        if let Some(sound) = self.sound_mut(id) {
            sound.comment = true;
        }
    }

    /// A spoken comment, including one from an older file whose texts still name it.
    pub(crate) fn is_comment(&self, id: SoundId) -> bool {
        self.sounds
            .iter()
            .any(|sound| sound.id == id && sound.comment)
            || self.texts.iter().any(|text| text.from_sound == Some(id))
    }

    /// Copies the sounds pinned to a clip for `to`, a copy of it. Each original with its copy.
    pub(crate) fn copy_sounds(&mut self, from: ClipId, to: ClipId) -> Vec<(SoundId, SoundId)> {
        let mut copies = Vec::new();
        let mut sounds = std::mem::take(&mut self.sounds);
        with_copies(&mut sounds, |sound| {
            let pin = sound.pin.filter(|pin| pin.clip() == from)?;
            let id = SoundId(self.new_number());
            copies.push((sound.id, id));
            Some(sound.renamed(id, Some(pin.in_copy(to)), sound.start))
        });
        self.sounds = sounds;
        copies
    }

    fn sound_mut(&mut self, id: SoundId) -> Option<&mut Sound> {
        self.sounds.iter_mut().find(|sound| sound.id == id)
    }

    /// Pins a sound to the clip it starts over, or lets go of it. It stays where it is.
    pub(crate) fn pin_sound(&mut self, id: SoundId, pinned: bool) -> Result<(), EditError> {
        let layout = self.layout();
        let placed = layout.sound(id);
        let placed = placed.ok_or(EditError::Gone)?;
        // Pinning again would forget a point that is trimmed away.
        if pinned == placed.clip.is_some() {
            return Ok(());
        }
        let pin = if pinned {
            // Past the end of the film there is no clip below it: it would have to move.
            if placed.start >= layout.length {
                return Err(EditError::NoClip);
            }
            Anchor::at(&layout, placed.start)
        } else {
            None
        };
        let start = placed.start;
        let sound = self.sound_mut(id).ok_or(EditError::Gone)?;
        sound.start = start;
        sound.pin = pin;
        Ok(())
    }

    /// A pinned sound belongs to the clip it then starts over. `None` if there is no such
    /// sound.
    pub(crate) fn move_sound(&mut self, id: SoundId, to: Duration) -> Option<()> {
        let layout = self.layout();
        let placed = layout.sound(id)?;
        // Anchoring it where it is would forget a point that is trimmed away.
        if to == placed.start {
            return Some(());
        }
        let to = microsecond_from(to);
        let sound = self.sound_mut(id)?;
        if placed.clip.is_some() {
            sound.pin = Anchor::at(&layout, to);
        } else {
            sound.start = to;
        }
        Some(())
    }

    /// Moves one end of the part that is heard to the time `to` of the source. What stays
    /// keeps its film time. `None` if there is no such sound.
    pub(crate) fn trim_sound(&mut self, id: SoundId, edge: Edge, to: Duration) -> Option<()> {
        let layout = self.layout();
        let placed = layout.sound(id)?;
        let sound = self.sound_mut(id)?;
        // The start of the sound moves along: not before the time asked for.
        let to = match edge {
            Edge::Start => microsecond_from(to),
            Edge::End => microsecond(to),
        };
        let content = sound.content();
        let used = content.clone();
        match edge {
            Edge::Start => {
                let mut latest = content.end.saturating_sub(SHORTEST).max(content.start);
                // A pinned sound cannot start later than the film's last moment.
                if placed.clip.is_some()
                    && let Some(clip) = layout.clips.last()
                {
                    let room = clip.last_moment().saturating_sub(placed.start);
                    latest = latest.min(content.start + room);
                }
                // No sound starts before the film does.
                let earliest = content.start.saturating_sub(placed.start);
                sound.from = to.clamp(earliest, latest);
                sound.to = content.end;
                if sound.from != content.start {
                    let start = (placed.start + sound.from).saturating_sub(content.start);
                    if placed.clip.is_some() {
                        sound.pin = Anchor::at(&layout, start);
                    } else {
                        sound.start = start;
                    }
                }
            }
            Edge::End => {
                let earliest = (content.start + SHORTEST).min(content.end);
                sound.from = content.start;
                sound.to = to.max(earliest).min(sound.source_length);
            }
        }
        // A trimmed piece is measured over what it uses now.
        if sound.content() != used {
            sound.measured = None;
        }
        Some(())
    }

    /// `None` if there is nothing of that name.
    pub(crate) fn set_levels(&mut self, item: Item, levels: Levels) -> Option<()> {
        match item {
            Item::Clip(id) => {
                let layout = self.layout();
                let length = layout.clips.iter().find(|clip| clip.id == id)?.length;
                // Only music gives way to speech.
                let levels = Levels {
                    quieter_during_speech: false,
                    ..levels
                };
                self.set_clip_levels(id, levels.within(length))?;
            }
            Item::Sound(id) => {
                // A comment is speech itself.
                let comment = self.is_comment(id);
                let sound = self.sound_mut(id)?;
                let content = sound.content();
                if levels.even != sound.levels.even {
                    sound.measured = None;
                }
                sound.levels = levels.within(content.end - content.start);
                sound.levels.quieter_during_speech &= !comment;
            }
            // A text has nothing to be heard; an overlay's volume is one of its settings.
            Item::Text(_) | Item::Overlay(_) | Item::Transition(_) => return None,
        }
        Some(())
    }

    /// `None` if there is no such sound.
    pub(crate) fn delete_sound(&mut self, id: SoundId) -> Option<()> {
        let index = self.sounds.iter().position(|sound| sound.id == id)?;
        self.sounds.remove(index);
        Some(())
    }

    /// Where the recordings of the spoken comments are.
    pub(crate) fn comment_sources(&self) -> Vec<PathBuf> {
        let comments = self.sounds.iter().filter(|sound| sound.comment);
        comments.map(|sound| sound.source.clone()).collect()
    }

    pub(crate) fn sound_sources(&self) -> impl Iterator<Item = &Path> {
        self.sounds.iter().map(|sound| sound.source.as_path())
    }

    pub(crate) fn relocate_sounds(&mut self, from: &Path, to: &Path) {
        for sound in &mut self.sounds {
            if sound.source == from {
                sound.source = to.to_owned();
            }
        }
    }
}
