//! The film times worth snapping to while something is dragged along the film. Whether and
//! how near one snaps is for the interface to decide.

use crate::project::{Item, Layout};
use std::time::Duration;

impl Layout {
    /// The start and end of everything in the film, in order, and the playhead if it is
    /// given: leave it out while the playhead itself is dragged. What is dragged offers no
    /// times of its own.
    ///
    /// During a transition two clips overlap, so both the start of the later one, where it
    /// is first seen and heard, and the end of the earlier one are offered.
    pub fn snap_times(&self, dragged: Option<Item>, playhead: Option<Duration>) -> Vec<Duration> {
        let clips = self.clips.iter();
        let clips = clips.map(|c| (Item::Clip(c.id), c.start, c.end()));
        // A comment takes its words along.
        let texts = self
            .texts
            .iter()
            .filter(|text| !(text.with_comment && text.from_sound.map(Item::Sound) == dragged));
        let texts = texts.map(|t| (Item::Text(t.id), t.start, t.end()));
        let overlays = self.overlays.iter();
        let overlays = overlays.map(|o| (Item::Overlay(o.id), o.start, o.end()));
        let sounds = self.sounds.iter();
        let sounds = sounds.map(|s| (Item::Sound(s.id), s.start, s.end()));
        let mut times: Vec<Duration> = clips
            .chain(texts)
            .chain(overlays)
            .chain(sounds)
            .filter(|&(item, ..)| Some(item) != dragged)
            .flat_map(|(_, start, end)| [start, end])
            .chain(playhead)
            .collect();
        times.sort_unstable();
        times.dedup();
        times
    }
}
