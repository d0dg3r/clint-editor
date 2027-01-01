//! The fonts a text or title card can be set in. All are built into the program.

use serde::{Deserialize, Serialize};

/// The font of a text or title card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFont {
    #[default]
    Neutral,
    Serif,
    Handwriting,
    /// Heavy and narrow, for headlines.
    Display,
    Rounded,
    Typewriter,
}

impl TextFont {
    pub const ALL: [TextFont; 6] = [
        TextFont::Neutral,
        TextFont::Serif,
        TextFont::Handwriting,
        TextFont::Display,
        TextFont::Rounded,
        TextFont::Typewriter,
    ];
}

/// The face words in a font are set with.
pub(super) struct Face {
    pub(super) family: &'static str,
    pub(super) weight: u16,
    /// Applied to a style's font size, so that a font with small letters is read as easily.
    pub(super) size: f32,
    /// `None` for the neutral one, which is always there. See `fonts/OFL.txt`.
    pub(super) file: Option<&'static [u8]>,
}

impl TextFont {
    pub(super) fn face(self) -> Face {
        let face = |family, weight, file| Face {
            family,
            weight,
            size: 1.0,
            file,
        };
        match self {
            TextFont::Neutral => face("Noto Sans", 600, None),
            TextFont::Serif => face(
                "Noto Serif",
                600,
                Some(include_bytes!("../../fonts/NotoSerif-SemiBold.ttf")),
            ),
            TextFont::Handwriting => Face {
                size: 1.25,
                ..face(
                    "Caveat",
                    700,
                    Some(include_bytes!("../../fonts/Caveat-Variable.ttf")),
                )
            },
            TextFont::Display => face(
                "Anton",
                400,
                Some(include_bytes!("../../fonts/Anton-Regular.ttf")),
            ),
            TextFont::Rounded => face(
                "Nunito",
                700,
                Some(include_bytes!("../../fonts/Nunito-Variable.ttf")),
            ),
            TextFont::Typewriter => face(
                "Courier Prime",
                700,
                Some(include_bytes!("../../fonts/CourierPrime-Bold.ttf")),
            ),
        }
    }
}
