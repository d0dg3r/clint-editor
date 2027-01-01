//! The one look of the texts taken from speech: the project keeps it for texts recognised
//! later, and one text can lend its own to all the others.

use crate::animation::Animation;
use crate::render::Size;
use crate::text::{Colours, TextFont, TextStyle, Typesetter};
use crate::{EditError, Editor, Text, TextId};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Lower edges closer than this, as shares of the picture, are the same: texts are laid
/// out in whole pixels.
const SAME_PLACE: f32 = 0.002;

/// Where a text from speech lies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SpeechPlace {
    /// Where recognition puts it: the words of a clip at the lower edge, a name tag and
    /// the words of a comment where their style does.
    #[default]
    Recognised,
    /// Where its style puts it.
    Style,
    /// Its middle across the picture and its lower edge, so that texts of one and of two
    /// lines end at the same height.
    At([f32; 2]),
}

/// Everything about a text from speech but its words, start and length. The default is a
/// fresh text where recognition puts it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SpeechLook {
    style: TextStyle,
    colours: Colours,
    font: TextFont,
    scale: f32,
    place: SpeechPlace,
    opacity: u32,
    #[serde(rename = "fade_in_us", with = "crate::project::microseconds")]
    fade_in: Duration,
    #[serde(rename = "fade_out_us", with = "crate::project::microseconds")]
    fade_out: Duration,
    animation: Animation,
}

impl Default for SpeechLook {
    fn default() -> SpeechLook {
        let fresh = Text::default();
        SpeechLook {
            style: fresh.style,
            colours: fresh.colours,
            font: fresh.font,
            scale: fresh.scale,
            place: SpeechPlace::Recognised,
            opacity: fresh.opacity,
            fade_in: fresh.fade_in,
            fade_out: fresh.fade_out,
            animation: fresh.animation,
        }
    }
}

impl SpeechLook {
    /// The look this text has in a film of the size `film`.
    pub(crate) fn of(text: &Text, typesetter: &mut Typesetter, film: Size) -> SpeechLook {
        let place = match text.position {
            None => SpeechPlace::Style,
            Some([x, y]) => {
                let area = typesetter.area(&text.setting(), film);
                let bottom = area.map_or(y, |[_, top, _, height]| top + height);
                SpeechPlace::At([x, bottom])
            }
        };
        SpeechLook {
            style: text.style,
            colours: text.colours,
            font: text.font,
            scale: text.scale,
            place,
            opacity: text.opacity,
            fade_in: text.fade_in,
            fade_out: text.fade_out,
            animation: text.animation,
        }
    }

    /// This look, and in each part of it what all of `old` agree on instead: what texts
    /// that are written anew keep.
    pub(crate) fn kept(mut self, old: &[SpeechLook]) -> SpeechLook {
        fn keep<T: Copy>(
            part: &mut T,
            old: &[SpeechLook],
            of: impl Fn(&SpeechLook) -> T,
            same: impl Fn(T, T) -> bool,
        ) {
            let Some(first) = old.first().map(&of) else {
                return;
            };
            if old.iter().all(|look| same(of(look), first)) {
                *part = first;
            }
        }
        // Every part by name, so that a new one cannot be forgotten here.
        let SpeechLook {
            style,
            colours,
            font,
            scale,
            place,
            opacity,
            fade_in,
            fade_out,
            animation,
        } = &mut self;
        keep(style, old, |l| l.style, |a, b| a == b);
        keep(colours, old, |l| l.colours, |a, b| a == b);
        keep(font, old, |l| l.font, |a, b| a == b);
        keep(scale, old, |l| l.scale, |a, b| a == b);
        keep(opacity, old, |l| l.opacity, |a, b| a == b);
        keep(fade_in, old, |l| l.fade_in, |a, b| a == b);
        keep(fade_out, old, |l| l.fade_out, |a, b| a == b);
        keep(animation, old, |l| l.animation, |a, b| a == b);
        keep(place, old, |l| l.place, SpeechPlace::same);
        self
    }

    /// Gives a text this look, all but the place, which follows from how large it is.
    pub(crate) fn set(&self, text: &mut Text) {
        // Every part by name, so that a new one cannot be forgotten here.
        let SpeechLook {
            style,
            colours,
            font,
            scale,
            place: _,
            opacity,
            fade_in,
            fade_out,
            animation,
        } = *self;
        text.style = style;
        text.colours = colours;
        text.font = font;
        text.scale = scale;
        text.opacity = opacity;
        // A fade longer than a text is cut to it where the text is placed.
        text.fade_in = fade_in;
        text.fade_out = fade_out;
        text.animation = animation;
    }

    /// Puts a text that has this look in its place. `lower` is the lower edge that
    /// recognition gives it, if it gives one.
    pub(crate) fn place(
        &self,
        text: &mut Text,
        typesetter: &mut Typesetter,
        film: Size,
        lower: Option<f32>,
    ) {
        let lower = lower.filter(|_| text.style != TextStyle::LowerThird);
        let at = match self.place {
            SpeechPlace::Recognised => lower.map(|bottom| [0.5, bottom]),
            SpeechPlace::Style => None,
            SpeechPlace::At(at) => Some(at),
        };
        text.position = None;
        let Some([x, bottom]) = at else {
            return;
        };
        let area = typesetter.area(&text.setting(), film);
        let height = area.map_or(0.0, |[.., height]| height);
        text.position = Some([x, (bottom - height / 2.0).clamp(0.0, 1.0)]);
    }
}

impl SpeechPlace {
    fn same(a: SpeechPlace, b: SpeechPlace) -> bool {
        match (a, b) {
            (SpeechPlace::At(a), SpeechPlace::At(b)) => {
                (a[0] - b[0]).abs() < SAME_PLACE && (a[1] - b[1]).abs() < SAME_PLACE
            }
            _ => a == b,
        }
    }
}

impl Editor {
    /// Gives all texts from speech the look of the text `id` and keeps it for those
    /// recognised later.
    pub(crate) fn use_look_for_speech(&mut self, id: TextId) -> Result<(), EditError> {
        let layout = self.layout();
        let chosen = layout.text(id).ok_or(EditError::Gone)?;
        if !chosen.from_speech {
            return Err(EditError::NotSpeech);
        }
        let film = layout.aspect_ratio.size(1080);
        let mut typesetter = Typesetter::new();
        let look = SpeechLook::of(&chosen.text, &mut typesetter, film);
        // The one that lends its look stays exactly as it is. Words and length are left
        // as they are stored.
        for stored in &mut self.project.texts {
            if stored.id() != id && stored.is_speech() {
                look.set(&mut stored.text);
                // Only recognition gives a lower edge, and this look names its own place.
                look.place(&mut stored.text, &mut typesetter, film, None);
            }
        }
        self.project.speech_look = look;
        Ok(())
    }
}
