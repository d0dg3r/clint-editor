//! How many pictures a second of film has, and which of them belongs to a film time.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Times this close to a cut count as after it, so that rounding does not move cuts.
pub(crate) const SLACK: Duration = Duration::from_micros(500);

/// The pictures per second of a film.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameRate {
    #[default]
    Thirty,
    Sixty,
}

impl FrameRate {
    pub fn per_second(self) -> u32 {
        match self {
            FrameRate::Thirty => 30,
            FrameRate::Sixty => 60,
        }
    }

    /// The film time of picture number `frame`, counted from zero.
    pub fn frame_time(self, frame: u64) -> Duration {
        Duration::from_nanos(frame * 1_000_000_000 / u64::from(self.per_second()))
    }

    /// The number of the picture that is shown at `time`.
    pub fn frame_of(self, time: Duration) -> u64 {
        ((time + SLACK).as_nanos() * u128::from(self.per_second()) / 1_000_000_000) as u64
    }

    /// How many pictures a film of this length has.
    pub fn frames_in(self, length: Duration) -> u64 {
        let nanos = length.saturating_sub(SLACK).as_nanos();
        (nanos * u128::from(self.per_second())).div_ceil(1_000_000_000) as u64
    }

    /// The rate a film gets whose first video has `pictures` per second.
    pub(crate) fn for_video(pictures: f64) -> FrameRate {
        if pictures > 45.0 {
            FrameRate::Sixty
        } else {
            FrameRate::Thirty
        }
    }
}
