//! How a clip looks: a picture effect and colour adjustments. Pure data; `render` applies
//! it, so preview, playback, thumbnails and export all show the same.

use serde::{Deserialize, Serialize};

/// A ready-made look for a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    BlackAndWhite,
    Sepia,
    Warm,
    Cool,
    Vivid,
    Faded,
    FilmNoir,
    OldFilm,
    Soft,
    Dream,
}

impl Effect {
    /// All effects, in the order they are offered.
    pub const ALL: [Effect; 10] = [
        Effect::BlackAndWhite,
        Effect::Sepia,
        Effect::Warm,
        Effect::Cool,
        Effect::Vivid,
        Effect::Faded,
        Effect::FilmNoir,
        Effect::OldFilm,
        Effect::Soft,
        Effect::Dream,
    ];
}

/// Colour corrections, each from -100 to 100 with 0 leaving the picture as it is. They are
/// applied before the effect.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjustments {
    pub brightness: i8,
    pub contrast: i8,
    pub saturation: i8,
}

impl Adjustments {
    /// The furthest a value goes to either side.
    pub const LIMIT: i8 = 100;

    pub(crate) fn clamped(self) -> Adjustments {
        let clamp = |value: i8| value.clamp(-Self::LIMIT, Self::LIMIT);
        Adjustments {
            brightness: clamp(self.brightness),
            contrast: clamp(self.contrast),
            saturation: clamp(self.saturation),
        }
    }
}

/// Everything that changes how a clip's picture looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub effect: Option<Effect>,
    pub adjustments: Adjustments,
}
