//! Snapping while a text, overlay, sound or the playhead is dragged along the film: within a
//! few pixels of one of the times the editor offers, it jumps there and a line shows which.
//! Alt switches that off.

use super::{Scale, strip_width};
use crate::view::MainView;
use editor::Item;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use std::time::Duration;

/// How near an end has to come, on the screen.
const REACH: Pixels = px(8.);
/// The line is wider than the playhead's, so that it is seen around it.
const LINE: Pixels = px(6.);
/// What was dragged is at a time if it is no further from it than this.
const THERE: Duration = Duration::from_micros(10);

#[derive(Debug, PartialEq)]
struct Snap {
    /// Where what is dragged starts then.
    start: Duration,
    /// The time one of its ends lies on.
    hit: Duration,
}

/// What is `length` long and dragged to `start`, moved so that its start or its end lies on
/// the nearest of `targets` within `reach`. It starts no later than `latest`. Something
/// without length is a single end.
fn nearest(
    start: Duration,
    length: Duration,
    targets: &[Duration],
    reach: Duration,
    latest: Duration,
) -> Option<Snap> {
    let end = start + length;
    let starts = targets.iter().map(|&hit| {
        let snap = Snap { start: hit, hit };
        (hit.abs_diff(start), snap)
    });
    let ends = targets.iter().filter_map(|&hit| {
        // Whole microseconds, so that it does not reach into what starts there.
        let whole = Duration::from_micros(hit.as_micros() as u64);
        let start = whole.checked_sub(length)?;
        Some((hit.abs_diff(end), Snap { start, hit }))
    });
    starts
        .chain(ends)
        .filter(|(way, snap)| *way <= reach && snap.start <= latest)
        // The first of equals, so a start goes before an end.
        .min_by_key(|(way, _)| *way)
        .map(|(_, snap)| snap)
}

impl super::Strip {
    /// The mouse was released: no line any more. Says which time it was on.
    pub(in crate::view) fn end_snapping(&mut self) -> Option<Duration> {
        self.on_ruler = false;
        self.snapped.take()
    }
}

impl MainView {
    /// Where something that is dragged to `start` goes: onto a time nearby, unless Alt is
    /// held. `dragged` is `None` for the playhead. Notes where the line is to be shown.
    pub(super) fn snap(
        &mut self,
        dragged: Option<Item>,
        start: Duration,
        length: Duration,
        latest: Duration,
        scale: Scale,
        window: &Window,
    ) -> Duration {
        self.strip.snapped = None;
        self.strip.alt = window.modifiers().alt;
        if self.strip.alt {
            return start;
        }
        // While the film plays the playhead is no place to aim for.
        let playhead = (dragged.is_some() && !self.is_playing()).then_some(self.playhead);
        let targets = self.layout.snap_times(dragged, playhead);
        let reach = scale.time(REACH);
        let Some(snap) = nearest(start, length, &targets, reach, latest) else {
            return start;
        };
        self.strip.snapped = Some(snap.hit);
        snap.start
    }

    /// The latest start of what belongs to a clip.
    pub(super) fn latest_anchored(&self) -> Duration {
        self.layout.length.saturating_sub(Duration::from_millis(1))
    }

    /// After the change: the line stays only if one of `ends` of what was dragged got there.
    /// The end of the film or of a source may have held it back.
    pub(super) fn check_snap(&mut self, ends: &[Duration], cx: &mut Context<Self>) {
        let there = |hit: Duration| ends.iter().any(|end| end.abs_diff(hit) <= THERE);
        self.strip.snapped = self.strip.snapped.filter(|&hit| there(hit));
        cx.notify();
    }

    /// Moves the playhead to where it is dragged on the ruler.
    pub(super) fn scrub_ruler(
        &mut self,
        time: Duration,
        scale: Scale,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.layout.clips.is_empty() || self.recording_holds() {
            return;
        }
        let length = self.layout.length;
        let time = self.snap(
            None,
            time.min(length),
            Duration::ZERO,
            length,
            scale,
            window,
        );
        self.scrub_to(time, cx);
    }

    /// Alt was pressed or let go: what is held goes where the mouse now asks for.
    pub(in crate::view) fn snap_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Other keys, such as those that zoom, leave it where it is.
        if window.modifiers().alt == self.strip.alt {
            return;
        }
        let mouse = window.mouse_position();
        let scale = self.scale(strip_width(window));
        if self.strip.on_ruler {
            let x = mouse.x - crate::view::MARGIN + self.strip.viewport.scroll;
            self.scrub_ruler(scale.time(x), scale, window, cx);
        } else if cx.has_active_drag() {
            self.trim_to(mouse.x, window, cx);
            self.drag_text(mouse.x, scale, window, cx);
            self.drag_overlay(mouse, scale, window, cx);
        }
    }

    /// The line across all lanes at the time that was hit.
    pub(super) fn snap_line(&self, scale: Scale, cx: &App) -> Option<Div> {
        let at = scale.x(self.strip.snapped?);
        let line = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left((at - LINE / 2.).max(px(0.)))
            .w(LINE)
            .bg(cx.theme().warning);
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Duration, Snap, nearest};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Something from `start`, `length` long, near clips that meet at 3 s and 6 s.
    fn dragged(start: u64, length: u64) -> Option<(u128, u128)> {
        let targets = [ms(0), ms(3000), ms(6000)];
        nearest(ms(start), ms(length), &targets, ms(100), Duration::MAX)
            .map(|snap| (snap.start.as_millis(), snap.hit.as_millis()))
    }

    #[test]
    fn the_start_and_the_end_both_snap() {
        assert_eq!(dragged(3080, 1000), Some((3000, 3000)));
        assert_eq!(dragged(1950, 1000), Some((2000, 3000)));
    }

    #[test]
    fn the_nearer_end_wins() {
        // The start is 60 ms from 3 s, the end 20 ms from 6 s.
        assert_eq!(dragged(3060, 2920), Some((3080, 6000)));
    }

    #[test]
    fn nothing_beyond_reach() {
        assert_eq!(dragged(1500, 1000), None);
    }

    #[test]
    fn an_end_cannot_put_the_start_before_the_film() {
        let targets = [ms(1000)];
        assert_eq!(
            nearest(ms(0), ms(1050), &targets, ms(100), Duration::MAX),
            None
        );
    }

    #[test]
    fn nothing_starts_later_than_it_may() {
        let targets = [ms(6000)];
        assert_eq!(
            nearest(ms(5950), ms(1000), &targets, ms(100), ms(5999)),
            None
        );
        // Its end may still go there.
        let snap = nearest(ms(4950), ms(1000), &targets, ms(100), ms(5999));
        assert_eq!(
            snap,
            Some(Snap {
                start: ms(5000),
                hit: ms(6000)
            })
        );
    }

    #[test]
    fn an_end_stays_before_a_time_between_two_microseconds() {
        let hit = Duration::from_nanos(1_333_333_333);
        let snap = nearest(ms(330), ms(1000), &[hit], ms(100), Duration::MAX).unwrap();
        assert!(snap.start + ms(1000) <= hit);
        assert_eq!(snap.start.subsec_nanos() % 1000, 0);
    }
}
