//! Texts: words over the picture that belong to a point in a clip. Pure data and rules,
//! like the rest of the project model.

use crate::anchor::{Anchor, Split, lanes, with_copies};
use crate::animation::{Animated, Animation};
use crate::film::last_picture;
use crate::project::{
    ClipId, Layout, Project, SHOWN_LENGTH, SoundId, TextId, microsecond, microseconds,
};
use crate::sounds::PlacedSound;
use crate::speed::Speed;
use crate::text::{Colours, Setting, TextFont, TextStyle, characters};
use crate::whisper::SpeechSource;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ops::{Range, RangeInclusive};
use std::time::Duration;

/// How much smaller or larger than its style a text can be made.
pub const TEXT_SCALE: RangeInclusive<f32> = 0.4..=3.0;

/// How long a new text is shown.
const LENGTH: Duration = Duration::from_secs(3);

/// Everything about a text that the user sets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Text {
    /// May have several lines.
    pub words: String,
    pub style: TextStyle,
    pub colours: Colours,
    pub font: TextFont,
    /// Where the middle of the text lies, as fractions of the picture's width and height.
    /// `None` for the place the style gives it.
    pub position: Option<[f32; 2]>,
    /// The size as a multiple of the style's, within `TEXT_SCALE`.
    pub scale: f32,
    /// In film time, within `SHOWN_LENGTH`.
    #[serde(rename = "length_us", with = "microseconds")]
    pub length: Duration,
    /// In percent.
    pub opacity: u32,
    /// How long it takes to appear, and to disappear at its end.
    #[serde(rename = "fade_in_us", with = "microseconds")]
    pub fade_in: Duration,
    #[serde(rename = "fade_out_us", with = "microseconds")]
    pub fade_out: Duration,
    /// How it appears and leaves, beside the fades.
    pub animation: Animation,
}

impl Default for Text {
    fn default() -> Text {
        Text {
            words: String::new(),
            style: TextStyle::default(),
            colours: Colours::default(),
            font: TextFont::default(),
            position: None,
            scale: 1.0,
            length: LENGTH,
            opacity: 100,
            fade_in: Duration::ZERO,
            fade_out: Duration::ZERO,
            animation: Animation::None,
        }
    }
}

impl Text {
    pub(crate) fn setting(&self) -> Setting<'_> {
        Setting {
            words: &self.words,
            style: self.style,
            position: self.position,
            scale: self.scale,
            colours: self.colours,
            font: self.font,
            typed: None,
        }
    }

    /// Starts anew from a style: with its colours.
    pub fn restyle(&mut self, style: TextStyle) {
        self.style = style;
        self.colours = Colours::default();
    }

    /// The nearest to it that can be shown.
    pub fn within(mut self) -> Text {
        let number = |value: f32, or: f32| if value.is_finite() { value } else { or };
        self.position = self
            .position
            .map(|at| at.map(|v| number(v, 0.5).clamp(0.0, 1.0)));
        self.scale = number(self.scale, 1.0).clamp(*TEXT_SCALE.start(), *TEXT_SCALE.end());
        self.length = microsecond(self.length).clamp(*SHOWN_LENGTH.start(), *SHOWN_LENGTH.end());
        self.opacity = self.opacity.min(100);
        self.fade_in = microsecond(self.fade_in).min(self.length);
        self.fade_out = microsecond(self.fade_out).min(self.length);
        self
    }
}

/// What a text hangs on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Held {
    /// A point in a clip's content (ADR 0001).
    Clip(Anchor),
    /// The recording of the comment its words were taken from, `from_sound` (ADR 0006).
    Comment {
        /// Where its words begin, from the start of the recording.
        comment_at_us: u64,
        /// How far in film time it was put from there.
        #[serde(default, skip_serializing_if = "crate::project::is_default")]
        moved_us: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredText {
    id: TextId,
    #[serde(flatten)]
    held: Held,
    #[serde(flatten)]
    pub(crate) text: Text,
    /// The comment sound these words were taken from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) from_sound: Option<SoundId>,
    /// The video clip whose speech these words were taken from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) from_clip: Option<ClipId>,
    /// The words were taken from speech. It stays with every copy, also where the two
    /// fields above do not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    speech: bool,
    /// For the words of a comment: where the middle of them lies in its recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    said_us: Option<u64>,
}

impl StoredText {
    pub(crate) fn id(&self) -> TextId {
        self.id
    }

    /// `None` for a text that hangs on its comment.
    pub(crate) fn anchor(&self) -> Option<Anchor> {
        match self.held {
            Held::Clip(anchor) => Some(anchor),
            Held::Comment { .. } => None,
        }
    }

    pub(crate) fn anchor_mut(&mut self) -> Option<&mut Anchor> {
        match &mut self.held {
            Held::Clip(anchor) => Some(anchor),
            Held::Comment { .. } => None,
        }
    }

    /// The comment it hangs on, and is moved, copied and deleted with.
    pub(crate) fn comment(&self) -> Option<SoundId> {
        match self.held {
            Held::Clip(_) => None,
            Held::Comment { .. } => self.from_sound,
        }
    }

    /// What a copy of these words is taken from, among `sounds` and `clips`, originals
    /// with their copies. `None` if that was not copied, so that recognising it again
    /// leaves them alone.
    pub(crate) fn source_among(
        &self,
        sounds: &[(SoundId, SoundId)],
        clips: &[(ClipId, ClipId)],
    ) -> Option<SpeechSource> {
        fn copy<T: Copy + PartialEq>(of: Option<T>, among: &[(T, T)]) -> Option<T> {
            let copied = among.iter().find(|(original, _)| Some(*original) == of);
            copied.map(|(_, copy)| *copy)
        }
        let sound = copy(self.from_sound, sounds).map(SpeechSource::Comment);
        sound.or_else(|| copy(self.from_clip, clips).map(SpeechSource::Clip))
    }

    /// For the words of a comment: where the middle of them lies in its recording.
    pub(crate) fn said(&self) -> Option<Duration> {
        self.said_us.map(Duration::from_micros)
    }

    /// Whether the words were taken from speech. Older files say that by `from_sound` only.
    pub(crate) fn is_speech(&self) -> bool {
        self.speech || self.from_sound.is_some() || self.from_clip.is_some()
    }

    /// A copy under another name, which hangs on `anchor`. Without one it hangs where this
    /// does: a text on a comment then needs the copy of that as `of`.
    pub(crate) fn renamed(
        &self,
        id: TextId,
        anchor: Option<Anchor>,
        of: Option<SpeechSource>,
    ) -> StoredText {
        let held = anchor.map_or(self.held, Held::Clip);
        StoredText {
            id,
            held,
            text: self.text.clone(),
            from_sound: match of {
                Some(SpeechSource::Comment(sound)) => Some(sound),
                _ => None,
            },
            from_clip: match of {
                Some(SpeechSource::Clip(clip)) => Some(clip),
                _ => None,
            },
            speech: self.is_speech(),
            said_us: self.said_us,
        }
    }

    /// What is seen of it: the clip it goes with, where it starts in film time, and as
    /// what. `None` without what it hangs on, and for words from speech that are trimmed
    /// away: they come back when the clip or the recording is trimmed out again. A typed
    /// text is always there (ADR 0001).
    fn shown(&self, layout: &Layout) -> Option<(ClipId, Duration, Text)> {
        let mut text = self.text.clone().within();
        let recording = self.from_sound.and_then(|sound| layout.sound(sound));
        if let (Some(recording), Some(said)) = (recording, self.said_us)
            && !recording.content.contains(&Duration::from_micros(said))
        {
            return None;
        }
        match self.held {
            Held::Clip(anchor) => {
                let (clip, start) = anchor.place(layout)?;
                if !self.is_speech() {
                    return Some((clip.id, start, text));
                }
                if anchor.point() >= clip.content.end {
                    return None;
                }
                let cut = clip.film_length(clip.content.start.saturating_sub(anchor.point()));
                cut_off(&mut text, cut)?;
                Some((clip.id, start, text))
            }
            Held::Comment {
                comment_at_us,
                moved_us,
            } => {
                let recording = recording?;
                let at = Duration::from_micros(comment_at_us);
                cut_off(&mut text, recording.content.start.saturating_sub(at))?;
                let heard = heard_at(recording, at);
                let moved = Duration::from_micros(moved_us.unsigned_abs());
                let mut start = if moved_us < 0 {
                    heard.saturating_sub(moved)
                } else {
                    heard + moved
                };
                // One put behind the end of a film that got shorter stays while its words
                // are heard.
                if start >= layout.length && heard < layout.length {
                    start = last_picture(layout.length);
                }
                // Past the end of the film the words are not heard.
                let shown = layout.clip_at(start)?.id;
                Some((recording.clip.unwrap_or(shown), start, text))
            }
        }
    }
}

/// When the point `at` of a recording is heard; for what is trimmed away before it, when
/// the recording starts.
fn heard_at(recording: &PlacedSound, at: Duration) -> Duration {
    recording.start + at.saturating_sub(recording.content.start)
}

/// Cuts off what of a text from speech was said before the part that is used. `None` where
/// that is most of it, and nothing is left to read.
fn cut_off(text: &mut Text, cut: Duration) -> Option<()> {
    if !cut.is_zero() && cut >= text.length / 2 {
        return None;
    }
    text.length = text.length.saturating_sub(cut);
    text.fade_in = text.fade_in.min(text.length);
    text.fade_out = text.fade_out.min(text.length);
    Some(())
}

/// A text where it lies in the film.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedText {
    pub id: TextId,
    /// The anchor clip. For a text that hangs on its comment, the clip that comment is
    /// pinned to, and without a pin the one shown when the text appears.
    pub clip: ClipId,
    /// It hangs on the comment `from_sound` rather than on a clip, and is moved, copied
    /// and deleted with that.
    pub with_comment: bool,
    /// Where it starts in film time. What lies past the film's end is not shown.
    pub start: Duration,
    /// The lane it is shown in, counted from zero. Texts that overlap have different ones.
    pub lane: usize,
    pub text: Text,
    /// The comment sound these words were taken from, if they were.
    pub from_sound: Option<SoundId>,
    /// The video clip whose speech these words were taken from, if they were.
    pub from_clip: Option<ClipId>,
    /// The words were taken from speech, of a comment or a clip, rather than typed. A copy
    /// stays marked where it belongs to neither.
    pub from_speech: bool,
}

impl PlacedText {
    pub fn end(&self) -> Duration {
        self.start + self.text.length
    }

    /// How long after its start it is seen whole: faded in, and done with its animation.
    pub fn appeared(&self) -> Duration {
        let text = &self.text;
        let animated =
            text.animation
                .appearing(characters(&text.words), text.length, text.fade_out);
        text.fade_in.min(text.length / 2).max(animated)
    }

    /// What its animation does to it at a film time.
    pub(crate) fn animated_at(&self, time: Duration) -> Animated {
        let into = time.saturating_sub(self.start);
        let characters = characters(&self.text.words);
        self.text
            .animation
            .at(characters, into, self.text.length, self.text.fade_out)
    }

    /// How opaque it is at a film time, from 0 to 1. 0 outside of it.
    pub fn opacity_at(&self, time: Duration) -> f32 {
        let fades = (self.text.fade_in, self.text.fade_out);
        self.text.opacity as f32 / 100.0 * faded(self.start..self.end(), fades, time)
    }
}

/// How far something that is shown over `shown` has faded in and not yet out at a film
/// time, from 0 to 1. 0 outside of it.
pub(crate) fn faded(
    shown: Range<Duration>,
    (fade_in, fade_out): (Duration, Duration),
    time: Duration,
) -> f32 {
    if !shown.contains(&time) {
        return 0.0;
    }
    let part = |time: Duration, of: Duration| {
        if time >= of {
            1.0
        } else {
            time.as_secs_f32() / of.as_secs_f32()
        }
    };
    part(time - shown.start, fade_in).min(part(shown.end - time, fade_out))
}

/// A text from speech as it is kept. Its fades are those of the look it shares with the
/// others, also where it is too short for them: they are cut where it is placed.
fn of_speech(text: Text) -> Text {
    let (fade_in, fade_out) = (microsecond(text.fade_in), microsecond(text.fade_out));
    Text {
        fade_in,
        fade_out,
        ..text.within()
    }
}

/// The texts in the order they were added, which is from back to front.
pub(crate) fn place(texts: &[StoredText], layout: &Layout) -> Vec<PlacedText> {
    let mut placed: Vec<PlacedText> = texts
        .iter()
        .filter_map(|stored| {
            let (clip, start, text) = stored.shown(layout)?;
            Some(PlacedText {
                id: stored.id,
                clip,
                with_comment: stored.comment().is_some(),
                start,
                lane: 0,
                text,
                from_sound: stored.from_sound,
                from_clip: stored.from_clip,
                from_speech: stored.is_speech(),
            })
        })
        .collect();
    let spans: Vec<_> = placed.iter().map(|t| (t.start, t.end())).collect();
    for (text, lane) in placed.iter_mut().zip(lanes(&spans)) {
        text.lane = lane;
    }
    placed
}

impl Project {
    /// `None` if there is no clip it could belong to.
    pub(crate) fn add_text(&mut self, at: Duration, text: Text) -> Option<TextId> {
        let anchor = Anchor::seen_at(&self.layout(), at)?;
        let id = TextId(self.new_number());
        self.texts.push(StoredText {
            id,
            held: Held::Clip(anchor),
            text: text.within(),
            from_sound: None,
            from_clip: None,
            speech: false,
            said_us: None,
        });
        Some(id)
    }

    /// A text of a comment's speech, which hangs on it. Its words begin at `from` and have
    /// their middle at `said`, both times of the recording.
    pub(crate) fn add_speech_of_comment(
        &mut self,
        sound: SoundId,
        (from, said): (Duration, Duration),
        text: Text,
    ) {
        let id = TextId(self.new_number());
        self.texts.push(StoredText {
            id,
            held: Held::Comment {
                comment_at_us: microsecond(from).as_micros() as u64,
                moved_us: 0,
            },
            text: of_speech(text),
            from_sound: Some(sound),
            from_clip: None,
            speech: true,
            said_us: Some(said.as_micros() as u64),
        });
    }

    /// A text of `clip`'s own speech, starting where its content shows the point `said`.
    pub(crate) fn add_speech_of_clip(&mut self, clip: ClipId, said: Duration, text: Text) {
        let id = TextId(self.new_number());
        self.texts.push(StoredText {
            id,
            held: Held::Clip(Anchor::in_content(clip, said)),
            text: of_speech(text),
            from_sound: None,
            from_clip: Some(clip),
            speech: true,
            said_us: None,
        });
    }

    /// Copies the texts of a clip for `to`, a copy of it. Words taken from one of `sounds`,
    /// originals with their copies, belong to its copy; those of any other sound to none, so
    /// that recognising it again leaves them alone.
    pub(crate) fn copy_texts(
        &mut self,
        from: ClipId,
        to: ClipId,
        clips: &[(ClipId, ClipId)],
        sounds: &[(SoundId, SoundId)],
    ) {
        let mut texts = std::mem::take(&mut self.texts);
        with_copies(&mut texts, |text| {
            let anchor = text.anchor().filter(|anchor| anchor.clip() == from)?;
            let id = TextId(self.new_number());
            let of = text.source_among(sounds, clips);
            Some(text.renamed(id, Some(anchor.in_copy(to)), of))
        });
        self.texts = texts;
    }

    /// Copies the texts that hang on a comment for its copy, each of `sounds` an original
    /// with its copy.
    pub(crate) fn copy_comment_texts(&mut self, sounds: &[(SoundId, SoundId)]) {
        let mut texts = std::mem::take(&mut self.texts);
        with_copies(&mut texts, |text| {
            text.comment()?;
            let of = text.source_among(sounds, &[])?;
            let id = TextId(self.new_number());
            Some(text.renamed(id, None, Some(of)))
        });
        self.texts = texts;
    }

    /// Removes the texts that hang on a comment.
    pub(crate) fn delete_comment_texts(&mut self, sound: SoundId) {
        self.texts.retain(|text| text.comment() != Some(sound));
    }

    /// A text as it is kept, whatever is seen of it.
    pub(crate) fn text(&self, id: TextId) -> Option<&Text> {
        let stored = self.texts.iter().find(|text| text.id == id);
        stored.map(|stored| &stored.text)
    }

    fn text_mut(&mut self, id: TextId) -> Option<&mut StoredText> {
        self.texts.iter_mut().find(|text| text.id == id)
    }

    /// `None` if there is no such text.
    pub(crate) fn set_text(&mut self, id: TextId, to: Text) -> Option<()> {
        // What is shown of a text can be less than what is kept: words that are cut into
        // are shorter, and a short text cuts its fades. Handed back unchanged, that must
        // not change what is kept.
        let shown = self.layout().text(id).map(|placed| placed.text.clone());
        let stored = self.text_mut(id)?;
        let mut new = to.clone().within();
        if let Some(shown) = shown {
            if to.length == shown.length {
                new.length = stored.text.length;
            }
            if to.fade_in == shown.fade_in {
                new.fade_in = stored.text.fade_in;
            }
            if to.fade_out == shown.fade_out {
                new.fade_out = stored.text.fade_out;
            }
        }
        stored.text = new;
        Some(())
    }

    /// Lets a text start at another film time: one on a clip gets another anchor, one on a
    /// comment keeps that distance from its words. `None` if there is no such text.
    pub(crate) fn move_text(&mut self, id: TextId, to: Duration) -> Option<()> {
        let layout = self.layout();
        let stored = self.text_mut(id)?;
        match stored.held {
            Held::Clip(_) => stored.held = Held::Clip(Anchor::seen_at(&layout, to)?),
            Held::Comment { comment_at_us, .. } => {
                let recording = layout.sound(stored.from_sound?)?;
                let heard = heard_at(recording, Duration::from_micros(comment_at_us));
                let to = to.min(last_picture(layout.length));
                let moved = to.abs_diff(heard).as_micros() as i64;
                stored.held = Held::Comment {
                    comment_at_us,
                    moved_us: if to < heard { -moved } else { moved },
                };
            }
        }
        Some(())
    }

    /// `None` if there is no such text.
    pub(crate) fn delete_text(&mut self, id: TextId) -> Option<()> {
        let index = self.texts.iter().position(|text| text.id == id)?;
        self.texts.remove(index);
        Some(())
    }

    /// Lets every text that came from the sound `from` belong to the sound `to`.
    pub(crate) fn hand_on_texts(&mut self, from: SoundId, to: SoundId) {
        for text in &mut self.texts {
            if text.from_sound == Some(from) {
                text.from_sound = Some(to);
            }
        }
    }

    /// After a split, the words that went to the second part are of its speech. Words that
    /// are trimmed away behind the part that is used are said in the second part too.
    pub(crate) fn split_speech(&mut self, split: &Split) {
        for text in &mut self.texts {
            let speech = text.is_speech();
            let Some(anchor) = text.anchor_mut() else {
                continue;
            };
            if speech && anchor.point() >= split.content.end {
                anchor.hand_to_second(split);
            }
            if anchor.clip() == split.second && text.from_clip == Some(split.first) {
                text.from_clip = Some(split.second);
            }
        }
    }

    /// Keeps the words of a clip's speech on screen as long as they are said at its new
    /// speed.
    pub(crate) fn stretch_speech(&mut self, clip: ClipId, old: Speed, new: Speed) {
        for stored in &mut self.texts {
            let on_it = stored.anchor().is_some_and(|anchor| anchor.clip() == clip);
            if stored.from_clip == Some(clip) && on_it {
                let said = old.content_length(stored.text.length);
                stored.text.length = microsecond(new.film_length(said));
            }
        }
    }

    pub(crate) fn delete_texts(&mut self, ids: &HashSet<TextId>) {
        self.texts.retain(|text| !ids.contains(&text.id));
    }
}
