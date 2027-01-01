//! How fast a video plays, and what that does to lengths of time.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// How fast a video plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    Half,
    #[default]
    Normal,
    OneAndHalf,
    Double,
    Quadruple,
}

impl Speed {
    /// From the slowest to the fastest.
    pub const ALL: [Speed; 5] = [
        Speed::Half,
        Speed::Normal,
        Speed::OneAndHalf,
        Speed::Double,
        Speed::Quadruple,
    ];

    /// How much content goes by in one unit of film time.
    pub fn factor(self) -> f64 {
        f64::from(self.halves()) / 2.0
    }

    /// The factor in halves, so that times are converted without rounding errors adding up.
    fn halves(self) -> u32 {
        match self {
            Speed::Half => 1,
            Speed::Normal => 2,
            Speed::OneAndHalf => 3,
            Speed::Double => 4,
            Speed::Quadruple => 8,
        }
    }

    /// The sample of the content that is heard at a sample as played.
    pub(crate) fn content_samples(self, played: u64) -> u64 {
        played * u64::from(self.halves()) / 2
    }

    /// The sample as played at which a sample of the content is heard.
    pub(crate) fn played_samples(self, content: u64) -> u64 {
        content * 2 / u64::from(self.halves())
    }

    /// The content that goes by in a length of film time.
    pub(crate) fn content_length(self, film: Duration) -> Duration {
        film * self.halves() / 2
    }

    /// The film time it takes to play a length of content.
    pub(crate) fn film_length(self, content: Duration) -> Duration {
        content * 2 / self.halves()
    }
}
