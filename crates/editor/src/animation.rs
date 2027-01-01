//! How texts appear and leave.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// How long a text takes to rise or to pop, and to leave the same way.
const RISE: Duration = Duration::from_millis(600);
const POP: Duration = Duration::from_millis(450);
/// How long the typewriter takes for a character.
const KEY: Duration = Duration::from_millis(70);
/// From how far below a text rises, as a fraction of the picture's shorter side.
const HEIGHT: f32 = 0.08;

/// The animation of a text or of the words on a title card. Each has a fixed character; there is nothing to set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Animation {
    #[default]
    None,
    /// Comes up from below and sinks away again.
    Rise,
    /// Is written one character after another, and stays.
    Typewriter,
    /// Jumps to its size, and shrinks away again.
    Pop,
}

impl Animation {
    pub const ALL: [Animation; 4] = [
        Animation::None,
        Animation::Rise,
        Animation::Typewriter,
        Animation::Pop,
    ];
}

/// What an animation does to a text at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Animated {
    pub opacity: f32,
    /// How far below its place it is, as a fraction of the picture's shorter side.
    pub below: f32,
    /// Its size as a multiple of its own, about its middle.
    pub scale: f32,
    /// How many of its characters are written; `None` for all.
    pub typed: Option<usize>,
}

impl Animated {
    /// A text that has appeared and is not leaving.
    pub(crate) const STILL: Animated = Animated {
        opacity: 1.0,
        below: 0.0,
        scale: 1.0,
        typed: None,
    };
}

impl Animation {
    /// How long a text of `characters` that is shown for `length` and fades out over
    /// `fade_out` takes to appear. A short text appears faster, and so does one that fades
    /// out long, so that it stays whole and opaque for a fair part of its time.
    pub(crate) fn appearing(
        self,
        characters: usize,
        length: Duration,
        fade_out: Duration,
    ) -> Duration {
        let appearing = match self {
            Animation::None => Duration::ZERO,
            Animation::Rise => RISE.min(length / 3),
            Animation::Pop => POP.min(length / 3),
            Animation::Typewriter => {
                let characters = u32::try_from(characters).unwrap_or(u32::MAX);
                KEY.saturating_mul(characters).min(length / 2)
            }
        };
        // Of the time before it starts to fade out, a third of all, or half of that time
        // if it is short, is kept for the whole text.
        let opaque = length.saturating_sub(fade_out);
        match opaque.is_zero() {
            // It is never opaque, however fast it appears.
            true => appearing,
            false => appearing.min(opaque - (length / 3).min(opaque / 2)),
        }
    }

    /// The state `into` a text, see `appearing`.
    pub(crate) fn at(
        self,
        characters: usize,
        into: Duration,
        length: Duration,
        fade_out: Duration,
    ) -> Animated {
        let appearing = self.appearing(characters, length, fade_out);
        // Rise and pop leave the way they came, in reverse.
        let from_an_end = match self {
            Animation::Typewriter => into,
            _ => into.min(length.saturating_sub(into)),
        };
        if from_an_end >= appearing {
            return Animated::STILL;
        }
        let done = from_an_end.as_secs_f32() / appearing.as_secs_f32();
        match self {
            Animation::None => Animated::STILL,
            Animation::Rise => Animated {
                opacity: done,
                below: HEIGHT * (1.0 - done).powi(3),
                ..Animated::STILL
            },
            Animation::Pop => {
                // Past its size by a tenth, and back.
                let left = done - 1.0;
                let jump = 1.0 + 2.70158 * left.powi(3) + 1.70158 * left.powi(2);
                Animated {
                    opacity: (3.0 * done).min(1.0),
                    scale: 0.3 + 0.7 * jump,
                    ..Animated::STILL
                }
            }
            Animation::Typewriter => {
                let written = from_an_end.as_nanos() * characters as u128 / appearing.as_nanos();
                Animated {
                    typed: Some(written as usize),
                    ..Animated::STILL
                }
            }
        }
    }
}
