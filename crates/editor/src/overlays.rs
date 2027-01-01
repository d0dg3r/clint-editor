//! Overlays: videos and images over the film that belong to a point in a clip. Pure data
//! and rules, like the rest of the project model.
//!
//! Their order is the order they are kept in: a later one is in front. The lanes follow
//! from it and from which of them share time.

use crate::anchor::{Anchor, with_copies};
use crate::project::{ClipId, Layout, OverlayId, Project, SHOWN_LENGTH, microsecond, microseconds};
use crate::sounds::{LOUDEST, NoiseReduction};
use crate::texts::faded;
use crate::{AspectRatio, Levels, Size};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How large an overlay can be made: the share of the film's width and height it fits in.
pub const OVERLAY_SIZE: RangeInclusive<f32> = 0.05..=1.0;

/// The size of a new overlay.
const SIZE: f32 = 0.35;

/// The space between a corner and an overlay placed there, as a share of the film's
/// shorter side.
const MARGIN: f32 = 0.04;

/// One of the four corners of the film.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];
}

/// Where an overlay lies on the film's picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// In a corner, whatever the size of the overlay and the shape of the film.
    Corner(Corner),
    /// With its middle here, as fractions of the film's width and height.
    Middle([f32; 2]),
}

/// Everything about an overlay that the user sets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub place: Place,
    /// It is as large as fits into this share of the film's width and height, within
    /// `OVERLAY_SIZE`.
    pub size: f32,
    /// In film time. A video overlay is no longer than its video.
    #[serde(rename = "length_us", with = "microseconds")]
    pub length: Duration,
    /// In percent.
    pub opacity: u32,
    /// How long it takes to appear, and to disappear at its end. Its sound fades along.
    #[serde(rename = "fade_in_us", with = "microseconds")]
    pub fade_in: Duration,
    #[serde(rename = "fade_out_us", with = "microseconds")]
    pub fade_out: Duration,
    /// How loud a video is, in percent of how it was recorded, up to `LOUDEST`.
    pub volume: u32,
}

impl Default for Overlay {
    fn default() -> Overlay {
        Overlay {
            place: Place::Corner(Corner::TopRight),
            size: SIZE,
            length: Duration::ZERO,
            opacity: 100,
            fade_in: Duration::ZERO,
            fade_out: Duration::ZERO,
            volume: 100,
        }
    }
}

impl Overlay {
    /// The nearest to it that can be shown. `video` is the length of the video, `None`
    /// for an image.
    fn within(mut self, video: Option<Duration>) -> Overlay {
        let number = |value: f32, or: f32| if value.is_finite() { value } else { or };
        if let Place::Middle(at) = self.place {
            self.place = Place::Middle(at.map(|v| number(v, 0.5).clamp(0.0, 1.0)));
        }
        self.size = number(self.size, SIZE).clamp(*OVERLAY_SIZE.start(), *OVERLAY_SIZE.end());
        let (shortest, longest) = match video {
            Some(length) => ((*SHOWN_LENGTH.start()).min(length), length),
            None => (*SHOWN_LENGTH.start(), *SHOWN_LENGTH.end()),
        };
        self.length = microsecond(self.length).clamp(shortest, longest);
        self.opacity = self.opacity.min(100);
        self.volume = self.volume.min(LOUDEST);
        self.fade_in = microsecond(self.fade_in).min(self.length);
        self.fade_out = microsecond(self.fade_out).min(self.length);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredOverlay {
    id: OverlayId,
    #[serde(flatten)]
    pub(crate) anchor: Anchor,
    source: PathBuf,
    /// An image rather than a video.
    photo: bool,
    /// The length of the video; zero for an image.
    #[serde(rename = "source_length_us", with = "microseconds")]
    source_length: Duration,
    /// The size the source's picture is meant to be seen in.
    shape: Size,
    #[serde(flatten)]
    settings: Overlay,
}

impl StoredOverlay {
    pub(crate) fn id(&self) -> OverlayId {
        self.id
    }

    /// A copy under another name, belonging to `anchor`.
    pub(crate) fn renamed(&self, id: OverlayId, anchor: Anchor) -> StoredOverlay {
        StoredOverlay {
            id,
            anchor,
            ..self.clone()
        }
    }

    fn video_length(&self) -> Option<Duration> {
        (!self.photo).then_some(self.source_length)
    }
}

/// An overlay where it lies in the film.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedOverlay {
    pub id: OverlayId,
    /// The anchor clip.
    pub clip: ClipId,
    /// The video or image.
    pub source: PathBuf,
    /// An image rather than a video, which has no sound.
    pub photo: bool,
    /// The length of the video; zero for an image.
    pub source_length: Duration,
    /// The size the source's picture is meant to be seen in.
    pub shape: Size,
    /// Where it starts in film time. A video plays from its own start then. What lies
    /// past the film's end is neither seen nor heard.
    pub start: Duration,
    /// The lane it is shown in, counted from zero. Those that share time have different
    /// ones, and the higher one is in front.
    pub lane: usize,
    pub settings: Overlay,
}

impl PlacedOverlay {
    pub fn end(&self) -> Duration {
        self.start + self.settings.length
    }

    /// Whether both are shown at some film time.
    fn shares_time_with(&self, other: &PlacedOverlay) -> bool {
        self.start < other.end() && other.start < self.end()
    }

    /// How opaque it is at a film time, from 0 to 1. 0 outside of it.
    pub fn opacity_at(&self, time: Duration) -> f32 {
        let settings = &self.settings;
        let fades = (settings.fade_in, settings.fade_out);
        settings.opacity as f32 / 100.0 * faded(self.start..self.end(), fades, time)
    }

    /// Where it lies on the picture of a film of this shape: left, top, width and height
    /// as fractions of it.
    pub fn area(&self, film: AspectRatio) -> [f32; 4] {
        let (width, height) = film.parts();
        self.area_in(Size { width, height })
    }

    /// Like `area`, for a picture of this size, whatever shape the film has.
    pub(crate) fn area_in(&self, film: Size) -> [f32; 4] {
        let (width, height) = (film.width as f32, film.height as f32);
        let shape = self.shape.width.max(1) as f32 / self.shape.height.max(1) as f32;
        // The overlay's shape in fractions of the film's.
        let relative = shape / (width / height);
        let size = self.settings.size;
        let (w, h) = if relative > 1.0 {
            (size, size / relative)
        } else {
            (size * relative, size)
        };
        let margin = MARGIN * width.min(height);
        let (x, y) = (margin / width, margin / height);
        // As large as it is, the margin may not fit on both sides.
        let (right, bottom) = ((1.0 - x - w).max(0.0), (1.0 - y - h).max(0.0));
        let (x, y) = (x.min(1.0 - w), y.min(1.0 - h));
        let [left, top] = match self.settings.place {
            Place::Middle([at_x, at_y]) => [at_x - w / 2.0, at_y - h / 2.0],
            Place::Corner(Corner::TopLeft) => [x, y],
            Place::Corner(Corner::TopRight) => [right, y],
            Place::Corner(Corner::BottomLeft) => [x, bottom],
            Place::Corner(Corner::BottomRight) => [right, bottom],
        };
        [left, top, w, h]
    }

    /// How loud it is, as for clips and sounds. `None` for an image.
    pub(crate) fn levels(&self) -> Option<Levels> {
        (!self.photo).then_some(Levels {
            volume: self.settings.volume,
            fade_in: self.settings.fade_in,
            fade_out: self.settings.fade_out,
            // Only clips and sounds offer it.
            noise: NoiseReduction::Off,
            // Only clips and sounds are brought to one loudness.
            even: false,
            quieter_during_speech: false,
        })
    }

    /// What of it is heard, to tell whether two films sound the same.
    pub(crate) fn heard(&self) -> Option<(OverlayId, &Path, Duration, Duration, Levels)> {
        let levels = self.levels()?;
        Some((
            self.id,
            &self.source,
            self.start,
            self.settings.length,
            levels,
        ))
    }
}

/// The overlays from back to front, each in the lowest lane above those behind it that
/// share time with it.
pub(crate) fn place(overlays: &[StoredOverlay], layout: &Layout) -> Vec<PlacedOverlay> {
    let mut placed: Vec<PlacedOverlay> = Vec::new();
    for stored in overlays {
        let Some((clip, start)) = stored.anchor.place(layout) else {
            continue;
        };
        let mut overlay = PlacedOverlay {
            id: stored.id,
            clip: clip.id,
            source: stored.source.clone(),
            photo: stored.photo,
            source_length: stored.source_length,
            shape: stored.shape,
            start,
            lane: 0,
            settings: stored.settings.clone().within(stored.video_length()),
        };
        overlay.lane = placed
            .iter()
            .filter(|behind| behind.shares_time_with(&overlay))
            .map(|behind| behind.lane + 1)
            .max()
            .unwrap_or(0);
        placed.push(overlay);
    }
    placed
}

/// A video or image that is to become an overlay.
pub(crate) struct Material {
    pub source: PathBuf,
    pub photo: bool,
    /// The video's length, or how long an image is shown at first.
    pub length: Duration,
    pub shape: Size,
}

impl Project {
    /// Copies the overlays of a clip for `to`, a copy of it.
    pub(crate) fn copy_overlays(&mut self, from: ClipId, to: ClipId) {
        let mut overlays = std::mem::take(&mut self.overlays);
        with_copies(&mut overlays, |overlay| {
            (overlay.anchor.clip() == from).then(|| {
                let id = OverlayId(self.new_number());
                overlay.renamed(id, overlay.anchor.in_copy(to))
            })
        });
        self.overlays = overlays;
    }

    /// `None` if there is no clip it could belong to.
    pub(crate) fn add_overlay(&mut self, at: Duration, material: Material) -> Option<OverlayId> {
        let anchor = Anchor::seen_at(&self.layout(), at)?;
        let id = OverlayId(self.new_number());
        let length = microsecond(material.length);
        let source_length = if material.photo {
            Duration::ZERO
        } else {
            length
        };
        let mut overlay = StoredOverlay {
            id,
            anchor,
            source: material.source,
            photo: material.photo,
            source_length,
            shape: material.shape,
            settings: Overlay {
                length,
                ..Overlay::default()
            },
        };
        let video = overlay.video_length();
        overlay.settings = overlay.settings.within(video);
        self.overlays.push(overlay);
        Some(id)
    }

    fn overlay_mut(&mut self, id: OverlayId) -> Option<&mut StoredOverlay> {
        self.overlays.iter_mut().find(|overlay| overlay.id == id)
    }

    /// `None` if there is no such overlay.
    pub(crate) fn set_overlay(&mut self, id: OverlayId, to: Overlay) -> Option<()> {
        let overlay = self.overlay_mut(id)?;
        overlay.settings = to.within(overlay.video_length());
        Some(())
    }

    /// Lets an overlay start at another film time, which gives it another anchor.
    /// `None` if there is no such overlay.
    pub(crate) fn move_overlay(&mut self, id: OverlayId, to: Duration) -> Option<()> {
        let anchor = Anchor::seen_at(&self.layout(), to)?;
        self.overlay_mut(id)?.anchor = anchor;
        Some(())
    }

    /// Puts an overlay just in front of the next one that shares time with it, or with
    /// `to_front` false just behind the previous one. Nothing happens if there is none.
    /// `None` if there is no such overlay.
    pub(crate) fn restack_overlay(&mut self, id: OverlayId, to_front: bool) -> Option<()> {
        let index = self.overlays.iter().position(|o| o.id == id)?;
        let placed = self.layout().overlays;
        let Some(moved) = placed.iter().find(|o| o.id == id) else {
            return Some(());
        };
        let passes = |other: &StoredOverlay| {
            let shares = |o: &PlacedOverlay| o.id == other.id && o.shares_time_with(moved);
            placed.iter().any(shares)
        };
        let next = if to_front {
            let found = self.overlays[index + 1..].iter().position(passes);
            found.map(|i| index + 1 + i)
        } else {
            self.overlays[..index].iter().rposition(passes)
        };
        if let Some(next) = next {
            // Removing it first shifts what follows down by one, so that `next` is just
            // behind the one passed in front, or just in front of it going back.
            let overlay = self.overlays.remove(index);
            self.overlays.insert(next, overlay);
        }
        Some(())
    }

    /// `None` if there is no such overlay.
    pub(crate) fn delete_overlay(&mut self, id: OverlayId) -> Option<()> {
        let index = self.overlays.iter().position(|o| o.id == id)?;
        self.overlays.remove(index);
        Some(())
    }

    pub(crate) fn overlay_sources(&self) -> impl Iterator<Item = &Path> {
        self.overlays.iter().map(|overlay| overlay.source.as_path())
    }

    /// Whether the original is an image for one of the overlays, `None` if none uses it.
    pub(crate) fn overlay_is_photo(&self, source: &Path) -> Option<bool> {
        let mut overlays = self.overlays.iter();
        overlays.find(|o| o.source == source).map(|o| o.photo)
    }

    pub(crate) fn relocate_overlays(&mut self, from: &Path, to: &Path, shape: Option<Size>) {
        for overlay in &mut self.overlays {
            if overlay.source == from {
                overlay.source = to.to_owned();
                overlay.shape = shape.unwrap_or(overlay.shape);
            }
        }
    }
}
