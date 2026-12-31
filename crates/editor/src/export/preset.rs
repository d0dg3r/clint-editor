//! The choices an export offers: the preset, which sets the size of the picture, and the
//! video codec. Both together set how many bits a second of film gets.

use crate::{AspectRatio, FrameRate, Size};
use std::time::Duration;

/// A ready-made size of the exported film.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Preset {
    /// 1080p in the film's aspect ratio.
    #[default]
    FullHd,
    /// 4K in the film's aspect ratio.
    UltraHd,
    /// 1080 x 1920 for phones, whatever the film's aspect ratio is.
    Vertical,
    /// 720p in the film's aspect ratio, a small file.
    Small,
}

/// The format of the exported picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Codec {
    /// Plays everywhere.
    #[default]
    H264,
    /// Smaller files, not playable everywhere.
    Hevc,
    /// The smallest files, needs a recent device.
    Av1,
}

impl Codec {
    pub const ALL: [Codec; 3] = [Codec::H264, Codec::Hevc, Codec::Av1];

    /// The bits that look about as good as H.264 does, in percent of its bits.
    fn percent(self) -> u64 {
        match self {
            Codec::H264 => 100,
            Codec::Hevc => 65,
            Codec::Av1 => 55,
        }
    }
}

impl Preset {
    /// All presets, in the order they are offered.
    pub const ALL: [Preset; 4] = [
        Preset::FullHd,
        Preset::UltraHd,
        Preset::Vertical,
        Preset::Small,
    ];

    /// The size of the exported picture of a film in the aspect ratio `film`.
    pub fn size(self, film: AspectRatio) -> Size {
        match self {
            Preset::FullHd => film.size(1080),
            Preset::UltraHd => film.size(2160),
            Preset::Vertical => AspectRatio::Tall.size(1080),
            Preset::Small => film.size(720),
        }
    }

    /// About how large the file of a film of this length gets, in bytes. Still pictures
    /// often make it smaller.
    pub fn estimated_bytes(
        self,
        codec: Codec,
        film: AspectRatio,
        rate: FrameRate,
        length: Duration,
    ) -> u64 {
        let video = self.video_bit_rate(codec, self.size(film), rate);
        let bits = video + self.sound_bit_rate();
        (bits as f64 * length.as_secs_f64() / 8.0) as u64
    }

    /// The bits a second of pictures of `size` get.
    pub(super) fn video_bit_rate(self, codec: Codec, size: Size, rate: FrameRate) -> u64 {
        // For H.264 in 16:9 at 30 pictures a second. Other shapes get bits in proportion to
        // their pixels. Twice the pictures need only half as much again, as each differs
        // less from the one before.
        let (wide, shorter_side) = match self {
            Preset::FullHd | Preset::Vertical => (12_000_000, 1080),
            Preset::UltraHd => (40_000_000, 2160),
            Preset::Small => (3_000_000, 720),
        };
        let reference = AspectRatio::Wide.size(shorter_side);
        let pixels = |size: Size| u64::from(size.width) * u64::from(size.height);
        let pictures = match rate {
            FrameRate::Thirty => 100,
            FrameRate::Sixty => 150,
        };
        wide * pixels(size) / pixels(reference) * codec.percent() / 100 * pictures / 100
    }

    pub(super) fn sound_bit_rate(self) -> u64 {
        match self {
            Preset::Small => 128_000,
            _ => 192_000,
        }
    }
}
