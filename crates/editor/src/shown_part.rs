//! The part of a clip's picture that the film shows. Pure data and rules; `render` shows
//! it, placed by the same rules as a whole picture.

use serde::{Deserialize, Serialize};

/// The fractions of a picture are kept in this many steps, so that they compare exactly.
const STEPS: f32 = 10_000.0;

/// A rectangle of a clip's picture as it is meant to be seen, before the clip's rotation.
/// Turning the clip keeps what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ShownPart {
    left: u16,
    top: u16,
    width: u16,
    height: u16,
}

impl Default for ShownPart {
    fn default() -> ShownPart {
        ShownPart::WHOLE
    }
}

impl ShownPart {
    pub const WHOLE: ShownPart = ShownPart {
        left: 0,
        top: 0,
        width: STEPS as u16,
        height: STEPS as u16,
    };

    /// No side of a part is a smaller share of the picture's than this, so that the picture
    /// stays usable: it is enlarged five times at most.
    pub const SMALLEST: f32 = 0.2;

    /// Left, top, width and height as fractions of the picture. A part that is too small or
    /// reaches beyond the picture is made large enough and moved inside.
    pub fn new([left, top, width, height]: [f32; 4]) -> ShownPart {
        let side = |length: f32| match length.is_nan() {
            true => Self::SMALLEST,
            false => length.clamp(Self::SMALLEST, 1.0),
        };
        let (width, height) = (side(width), side(height));
        let start = |at: f32, length: f32| at.max(0.0).min(1.0 - length);
        let steps = |share: f32| (share * STEPS).round() as u16;
        ShownPart {
            left: steps(start(left, width)),
            top: steps(start(top, height)),
            width: steps(width),
            height: steps(height),
        }
    }

    /// Left, top, width and height as fractions of the picture.
    pub fn fractions(self) -> [f32; 4] {
        [self.left, self.top, self.width, self.height].map(|steps| f32::from(steps) / STEPS)
    }

    /// The part that lies at `fractions` of the picture turned by so many quarters.
    pub fn from_turned(fractions: [f32; 4], quarters: u8) -> ShownPart {
        // The rest of a full turn leads back.
        let part = ShownPart::new(fractions).turned(4 - quarters % 4);
        ShownPart::new(part)
    }

    /// The same rule for what a project file holds, which someone may have edited.
    pub(crate) fn checked(self) -> ShownPart {
        ShownPart::new(self.fractions())
    }

    /// Where the part lies in the picture turned by so many quarters clockwise.
    pub fn turned(self, quarters: u8) -> [f32; 4] {
        (0..quarters % 4).fold(self.fractions(), |[left, top, width, height], _| {
            [1.0 - top - height, left, height, width]
        })
    }
}
