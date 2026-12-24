//! The shape of the film and how a clip's picture is placed in it. Pure data and rules;
//! `render` applies them, so preview, playback and export all show the same.

use crate::render::Size;
use serde::{Deserialize, Serialize};

/// The film's width in relation to its height.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectRatio {
    /// 16:9.
    #[default]
    Wide,
    /// 4:3.
    Standard,
    /// 1:1.
    Square,
    /// 9:16.
    Tall,
}

impl AspectRatio {
    /// All aspect ratios, in the order they are offered.
    pub const ALL: [AspectRatio; 4] = [
        AspectRatio::Wide,
        AspectRatio::Standard,
        AspectRatio::Square,
        AspectRatio::Tall,
    ];

    /// The two numbers of the ratio, width first.
    pub fn parts(self) -> (u32, u32) {
        match self {
            AspectRatio::Wide => (16, 9),
            AspectRatio::Standard => (4, 3),
            AspectRatio::Square => (1, 1),
            AspectRatio::Tall => (9, 16),
        }
    }

    /// The film picture whose shorter side has this many pixels, so 1080 gives 1080p. The
    /// longer side is rounded to an even number, as video encoders need it.
    pub fn size(self, short_side: u32) -> Size {
        let (width, height) = self.parts();
        let shorter = width.min(height);
        let side = |part: u32| {
            if part == shorter {
                short_side
            } else {
                (short_side * part + shorter) / (2 * shorter) * 2
            }
        };
        Size {
            width: side(width),
            height: side(height),
        }
    }

    /// The one closest to the shape of a picture. Twice as wide counts as far off as half
    /// as wide.
    pub(crate) fn nearest(picture: Size) -> AspectRatio {
        let shape = |width: u32, height: u32| (width as f32 / height as f32).ln();
        let wanted = shape(picture.width, picture.height);
        let distance = |ratio: &AspectRatio| {
            let (width, height) = ratio.parts();
            (shape(width, height) - wanted).abs()
        };
        AspectRatio::ALL
            .into_iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .unwrap_or_default()
    }
}

/// What is seen where a clip's picture does not fill the film.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Borders {
    /// A blurred copy of the picture.
    #[default]
    Blur,
    /// Nothing: the picture is enlarged until it fills the film, and its edges are cut off.
    Crop,
    Black,
}

impl Borders {
    /// All settings, in the order they are offered.
    pub const ALL: [Borders; 3] = [Borders::Blur, Borders::Crop, Borders::Black];
}

/// Whether a picture of one shape fills a film of another, both as width per height. A
/// hair's breadth off, such as 1366 by 768 in 16:9, counts as filling: it is cut off
/// rather than shown with a line beside it.
pub(crate) fn fills(picture: f32, film: f32) -> bool {
    (picture / film - 1.0).abs() < 0.01
}
