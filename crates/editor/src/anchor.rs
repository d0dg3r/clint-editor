//! Anchors (ADR 0001): what lies above the main track belongs to a point in one clip's
//! content, so it moves with that picture. Texts, overlays and pinned sounds use this.
//! `Project::anchors_mut`, `Project::copy_anchored` and `Project::delete_anchored` are where
//! a new kind is added, and `Layout::anchored_to`, `Project::copy_of_clips` and `add_copies`.

use crate::film::last_picture;
use crate::project::{ClipId, Layout, PlacedClip, microsecond, microseconds};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::time::Duration;

/// A point in the content of the anchor clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Anchor {
    clip: ClipId,
    /// In the clip's content, see `PlacedClip::content`. It is kept when trimming cuts it
    /// away, so that the item returns to its picture when that comes back.
    #[serde(rename = "point_us", with = "microseconds")]
    point: Duration,
}

impl Anchor {
    /// Anchors what is to start at a film time: in the clip shown then. Past the end of the
    /// film that is the last clip, at its last moment. `None` without clips.
    pub(crate) fn at(layout: &Layout, time: Duration) -> Option<Anchor> {
        // Where two clips overlap in a transition, the one that started later.
        let clip = layout.clips.iter().rfind(|clip| clip.start <= time)?;
        let point = clip.content_at(time.min(clip.last_moment()));
        Some(Anchor {
            clip: clip.id,
            point: microsecond(point),
        })
    }

    /// Like `at`, for what is seen: no later than the film's last picture, so that it is
    /// in the export as in the preview.
    pub(crate) fn seen_at(layout: &Layout, time: Duration) -> Option<Anchor> {
        Anchor::at(layout, time.min(last_picture(layout.length)))
    }

    /// Anchors what belongs to `clip` at a film time. Past that clip's pictures the point
    /// is its last moment, so the item stays on the same clip.
    pub(crate) fn on_clip(layout: &Layout, clip: ClipId, time: Duration) -> Option<Anchor> {
        let clip = layout.clip(clip)?;
        let time = time.clamp(clip.start, clip.last_moment());
        Some(Anchor {
            clip: clip.id,
            point: microsecond(clip.content_at(time)),
        })
    }

    /// Anchors to a point of a clip's content.
    pub(crate) fn in_content(clip: ClipId, point: Duration) -> Anchor {
        Anchor {
            clip,
            point: microsecond(point),
        }
    }

    pub(crate) fn clip(&self) -> ClipId {
        self.clip
    }

    /// The point in the clip's content.
    pub(crate) fn point(&self) -> Duration {
        self.point
    }

    /// The same point in a copy of the clip.
    pub(crate) fn in_copy(self, copy: ClipId) -> Anchor {
        Anchor { clip: copy, ..self }
    }

    /// The anchor clip and the film time of the anchored point. `None` if a damaged project
    /// file names a clip that is not there.
    pub(crate) fn place<'a>(&self, layout: &'a Layout) -> Option<(&'a PlacedClip, Duration)> {
        let clip = layout.clip(self.clip)?;
        Some((clip, clip.film_time(self.point)))
    }

    /// Follows its point when the clip `split.first` is cut in two.
    pub(crate) fn follow(&mut self, split: &Split) {
        if self.clip != split.first {
            return;
        }
        // Where it starts now: a point that is trimmed away counts as the clip's start.
        let starts_at = if split.content.contains(&self.point) {
            self.point
        } else {
            split.content.start
        };
        if starts_at >= split.at {
            self.hand_to_second(split);
        }
    }

    /// Lets an anchor in the first part of a split clip belong to the second one.
    pub(crate) fn hand_to_second(&mut self, split: &Split) {
        if self.clip != split.first {
            return;
        }
        self.clip = split.second;
        if split.from_zero {
            self.point = self.point.saturating_sub(split.at);
        }
    }
}

/// Puts behind each item what `copy` makes of it, so that a copy is in front of whatever its
/// original is in front of.
pub(crate) fn with_copies<T>(items: &mut Vec<T>, mut copy: impl FnMut(&T) -> Option<T>) {
    *items = std::mem::take(items)
        .into_iter()
        .flat_map(|item| {
            let copied = copy(&item);
            std::iter::once(item).chain(copied)
        })
        .collect();
}

/// One clip cut into two.
pub(crate) struct Split {
    /// The clip that was cut; it keeps its name and is the first part.
    pub first: ClipId,
    pub second: ClipId,
    /// What the whole clip showed, and the point in it where it was cut.
    pub content: Range<Duration>,
    pub at: Duration,
    /// The content of the second part is counted from zero again, as a photo's is.
    pub from_zero: bool,
}

/// For each span from start to end the lane it is shown in, counted from zero: each takes
/// the first one that is free, so those that overlap have different ones.
pub(crate) fn lanes(spans: &[(Duration, Duration)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|&i| spans[i].0);
    // Where each lane becomes free.
    let mut free: Vec<Duration> = Vec::new();
    let mut lanes = vec![0; spans.len()];
    for i in order {
        let (start, end) = spans[i];
        let lane = free
            .iter()
            .position(|&end| end <= start)
            .unwrap_or_else(|| {
                free.push(Duration::ZERO);
                free.len() - 1
            });
        free[lane] = end;
        lanes[i] = lane;
    }
    lanes
}
