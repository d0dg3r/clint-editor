//! The slow movement of a photo: which rectangle of its shown part the film shows at a
//! moment. Pure data and rules; `render` shows it.

use serde::{Deserialize, Serialize};

/// How a photo moves while it is shown. A photo without one stands still.
///
/// The directions are as the viewer sees them, and they say where the view goes: with
/// `Left` it starts at the right of the picture and ends at its left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Movement {
    ZoomIn,
    ZoomOut,
    Left,
    Right,
}

impl Movement {
    /// In the order they are offered.
    pub const ALL: [Movement; 4] = [
        Movement::ZoomIn,
        Movement::ZoomOut,
        Movement::Left,
        Movement::Right,
    ];

    /// How much closer the view is at its closest than the shown part: also how much of
    /// the part it leaves to travel across.
    const CLOSER: f64 = 1.2;

    /// What is seen of `part` once `progress` of the movement, from 0 to 1, is over: left,
    /// top, width and height like `part`. It keeps the shape of the part and stays within
    /// it. Not rounded: a picture that lay on a grid would move in jumps.
    pub(crate) fn seen(self, part: [f32; 4], progress: f64) -> [f32; 4] {
        let [left, top, width, height] = part.map(f64::from);
        // A zoom changes the size by the same factor every second, which the eye takes
        // for a steady pace.
        let closer = match self {
            Movement::ZoomIn => Self::CLOSER.powf(progress),
            Movement::ZoomOut => Self::CLOSER.powf(1.0 - progress),
            Movement::Left | Movement::Right => Self::CLOSER,
        };
        let (seen_width, seen_height) = (width / closer, height / closer);
        // Where the view is across the room it has, from 0 at the left to 1 at the right.
        let across = match self {
            Movement::ZoomIn | Movement::ZoomOut => 0.5,
            Movement::Left => 1.0 - progress,
            Movement::Right => progress,
        };
        [
            left + (width - seen_width) * across,
            top + (height - seen_height) * 0.5,
            seen_width,
            seen_height,
        ]
        .map(|share| share as f32)
    }
}

/// The stretch of a movement that a clip goes through, in billionths of it: all of it,
/// unless the clip is a part of a photo that was split, which goes on where the part
/// before it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Stretch([u32; 2]);

impl Stretch {
    const WHOLE: u32 = 1_000_000_000;

    /// The progress of the movement, from 0 to 1, when this share of the clip is over.
    pub(crate) fn progress(self, over: f64) -> f64 {
        let [from, to] = self.0.map(|at| f64::from(at) / f64::from(Self::WHOLE));
        from + over * (to - from)
    }

    /// The stretches of the two parts of a clip that is cut when `over` of it has gone by.
    pub(crate) fn cut(self, over: f64) -> [Stretch; 2] {
        let at = (self.progress(over) * f64::from(Self::WHOLE)).round() as u32;
        [Stretch([self.0[0], at]), Stretch([at, self.0[1]])]
    }
}

impl Default for Stretch {
    fn default() -> Stretch {
        Stretch([0, Self::WHOLE])
    }
}
