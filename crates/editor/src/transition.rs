//! Transitions: how one clip changes into the next. The two overlap for that long, so a
//! transition shortens the film.

use crate::project::microseconds;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::time::Duration;

/// The shortest and longest transition that can be chosen. Between short clips it is
/// shorter still: no longer than half of the shorter of the two.
pub const TRANSITION_LENGTH: RangeInclusive<Duration> =
    Duration::from_millis(200)..=Duration::from_secs(3);

/// The change from a clip to the one after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: TransitionKind,
    /// How long both clips are seen and heard.
    #[serde(rename = "length_us", with = "microseconds")]
    pub length: Duration,
}

impl Default for Transition {
    fn default() -> Transition {
        Transition {
            kind: TransitionKind::Fade,
            length: Duration::from_secs(1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    Fade,
    ThroughBlack,
    Wipe,
    SlideIn,
    Push,
    Circle,
    Zoom,
    Blur,
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 8] = [
        TransitionKind::Fade,
        TransitionKind::ThroughBlack,
        TransitionKind::Wipe,
        TransitionKind::SlideIn,
        TransitionKind::Push,
        TransitionKind::Circle,
        TransitionKind::Zoom,
        TransitionKind::Blur,
    ];
}
