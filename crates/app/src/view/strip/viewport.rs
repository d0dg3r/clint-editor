//! Zoom and scroll of the film strip: how much wider than the window the strip is drawn, and
//! which part of it is seen. At zoom 1 it fits the window, as if there were no viewport.

use gpui_kit::{Pixels, px};

/// As near as one can zoom: this many pixels per second of film.
const NEAREST: f32 = 240.;
/// One step of the buttons, the keys and the mouse wheel.
pub const STEP: f32 = 1.5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Viewport {
    /// The strip is this many times as wide as the window.
    pub zoom: f32,
    /// How far the strip is moved to the left.
    pub scroll: Pixels,
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport {
            zoom: 1.,
            scroll: px(0.),
        }
    }
}

impl Viewport {
    /// The largest zoom for a strip that shows `fit` pixels per second at zoom 1.
    pub fn most(fit: f32) -> f32 {
        (NEAREST / fit).max(1.)
    }

    /// Zooms by `factor`, holding still what lies `anchor` pixels from the left of the window.
    /// `fitted` is how wide the strip is at zoom 1.
    pub fn zoomed(
        self,
        factor: f32,
        anchor: Pixels,
        width: Pixels,
        most: f32,
        fitted: Pixels,
    ) -> Viewport {
        let zoom = (self.zoom * factor).clamp(1., most);
        let scroll = (self.scroll + anchor) * (zoom / self.zoom) - anchor;
        Viewport { zoom, scroll }.clamped(width, fitted * zoom)
    }

    /// Scrolls no further than the ends of a strip `content` wide.
    pub fn clamped(self, width: Pixels, content: Pixels) -> Viewport {
        let scroll = self.scroll.min(content - width).max(px(0.));
        Viewport { scroll, ..self }
    }

    /// Turns the page so that the playhead at `x` of the strip is in the window again.
    pub fn following(self, x: Pixels, width: Pixels, content: Pixels) -> Viewport {
        let margin = width * 0.05;
        if x >= self.scroll && x <= self.scroll + width - margin {
            return self;
        }
        let scroll = x - margin;
        Viewport { scroll, ..self }.clamped(width, content)
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Viewport, px};

    fn at(zoom: f32, scroll: f32) -> Viewport {
        Viewport {
            zoom,
            scroll: px(scroll),
        }
    }

    #[test]
    fn zooming_holds_the_anchor_still() {
        // The point 100 px from the left is 500 px into the strip, and then 1000 px.
        let zoomed = at(2., 400.).zoomed(2., px(100.), px(1000.), 10., px(1000.));
        assert_eq!(zoomed, at(4., 900.));
    }

    #[test]
    fn zoom_stays_between_the_whole_film_and_the_nearest() {
        assert_eq!(
            at(1.5, 100.).zoomed(0.1, px(0.), px(1000.), 10., px(1000.)),
            at(1., 0.)
        );
        assert_eq!(
            at(8., 0.).zoomed(2., px(0.), px(1000.), 10., px(1000.)),
            at(10., 0.)
        );
        assert_eq!(Viewport::most(24.), 10.);
        assert_eq!(Viewport::most(500.), 1.);
    }

    #[test]
    fn what_lies_past_the_film_stays_in_reach_when_zooming() {
        // The strip is three windows wide unzoomed, and scrolled to its end.
        let zoomed = at(1., 2000.).zoomed(2., px(1000.), px(1000.), 10., px(3000.));
        assert_eq!(zoomed, at(2., 5000.));
    }

    #[test]
    fn a_playhead_that_leaves_the_window_turns_the_page() {
        let (width, content) = (px(1000.), px(4000.));
        let view = at(4., 1000.);
        assert_eq!(view.following(px(1500.), width, content), view);
        assert_eq!(view.following(px(1960.), width, content), at(4., 1910.));
        assert_eq!(view.following(px(10.), width, content), at(4., 0.));
        assert_eq!(view.following(px(3990.), width, content), at(4., 3000.));
    }
}
