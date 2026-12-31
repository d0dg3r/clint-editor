//! The bar between the playback controls and the film strip while a clip is selected: the
//! whole source of the clip, with what is trimmed away faded, so that it can be brought
//! back. It has handles of its own and a playhead, and a click in it seeks.

use super::trim::Place;
use super::{Scale, clip_name, is_low, seconds};
use crate::view::{MARGIN, MainView};
use editor::{ClipKind, Edge, Item, PlacedClip};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use std::time::Duration;

const HEIGHT: Pixels = px(46.);
const LOW_HEIGHT: Pixels = px(32.);
/// The column with the clip's name and length, and the space behind it.
const LABEL: Pixels = px(96.);
const SPACE: Pixels = px(12.);
/// The kept part is drawn at least this wide, so that both its handles can be taken.
const NARROWEST: Pixels = px(24.);

/// The playhead being dragged in the trim bar.
pub struct ScrubSource;

impl Render for ScrubSource {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// How the source of a clip lies across the bar.
fn scale_of(clip: &PlacedClip, window: &Window) -> (Scale, Pixels) {
    let width = window.viewport_size().width - MARGIN * 2. - LABEL - SPACE;
    let length = clip.source_length.as_secs_f32().max(0.001);
    let scale = Scale {
        pixels_per_second: f32::from(width).max(1.) / length,
    };
    (scale, width)
}

impl MainView {
    fn selected_clip(&self) -> Option<PlacedClip> {
        let Some(Item::Clip(id)) = self.selection.single() else {
            return None;
        };
        self.layout.clip(id).cloned()
    }

    /// Moves the playhead to the point of the source under the mouse, as near as the kept
    /// part comes.
    pub(super) fn seek_source(
        &mut self,
        mouse: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Like the ruler: key pictures while the mouse is held, the exact one on release.
        let Some(clip) = self.selected_clip() else {
            return;
        };
        let (scale, _) = scale_of(&clip, window);
        let point = scale.time(mouse - MARGIN - LABEL - SPACE);
        let last = clip.content.end.saturating_sub(Duration::from_millis(1));
        let point = point.min(last).max(clip.content.start);
        self.scrub_to(clip.film_time(point), cx);
    }

    pub(super) fn trim_bar(
        &mut self,
        strip: Scale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // A photo or title card has nothing trimmed away that could be brought back.
        let clip = self
            .selected_clip()
            .filter(|clip| matches!(clip.kind, ClipKind::Video { .. }))?;
        let (scale, width) = scale_of(&clip, window);
        let height = if is_low(window) { LOW_HEIGHT } else { HEIGHT };
        let tiles = self.strip.thumbnails.tiles(
            &clip,
            Duration::ZERO..clip.source_length,
            (width, height),
            px(0.)..width,
            scale,
            window,
        );
        let from = scale.x(clip.content.start);
        let to = scale.x(clip.content.end);
        let shade = cx.theme().background.opacity(0.75);
        let faded = |left: Pixels, width: Pixels| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(left)
                .w(width.max(px(0.)))
                .bg(shade)
        };

        let kept_width = (to - from).max(NARROWEST);
        let place = Place {
            // The bar is laid out in the source's time, and a drag is read as film time.
            reach: scale.of_film(&clip),
            strip,
            width: kept_width,
        };
        let kept = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(from.min(width - kept_width).max(px(0.)))
            .w(kept_width)
            .rounded_md()
            .border_2()
            .border_color(cx.theme().primary)
            .child(self.trim_handle(&clip, Edge::Start, place, cx))
            .child(self.trim_handle(&clip, Edge::End, place, cx));

        // While an end is moved the playhead stands on it.
        let held = self
            .strip
            .trimming
            .filter(|held| held.item == Item::Clip(clip.id))
            .map(|held| match held.edge {
                Some(Edge::End) => clip.content.end,
                _ => clip.content.start,
            });
        let playhead = {
            let clip = clip.clone();
            self.places.playhead(move |time| {
                // Also while another clip changes into this one or out of it.
                let within = (clip.start..clip.end()).contains(&time);
                let point = held.or_else(|| within.then(|| clip.content_at(time)))?;
                Some(scale.x(point))
            })
        };
        let playhead = div()
            .absolute()
            .top(px(-3.))
            .bottom(px(-3.))
            .left_0()
            .right_0()
            .child(playhead);

        let source = div()
            .id("trim-source")
            .relative()
            .w(width)
            .h(height)
            .bg(black())
            .cursor_pointer()
            .child(
                div()
                    .size_full()
                    .relative()
                    .overflow_hidden()
                    .children(tiles),
            )
            .child(faded(px(0.), from))
            .child(faded(to, width - to))
            .child(kept)
            .child(playhead)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.seek_source(event.position.x, window, cx);
                }),
            )
            .on_drag(ScrubSource, |_, _, _, cx| cx.new(|_| ScrubSource));
        // A low bar has room for the name only.
        let length = (!is_low(window)).then(|| {
            div()
                .text_color(cx.theme().muted_foreground)
                .child(seconds(clip.length))
        });
        let label = div()
            .w(LABEL)
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .text_sm()
            .child(div().truncate().child(clip_name(&clip)))
            .children(length);
        Some(div().flex().gap(SPACE).child(label).child(source))
    }
}
