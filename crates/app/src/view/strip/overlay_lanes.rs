//! The lanes of overlays above the main track, only there while the film has overlays. A
//! higher lane is in front. Dragging an overlay sideways moves it in film time, which
//! anchors it to the clip it then starts over; dragging it up or down changes which of
//! those that share its time is in front. What lies past the end of the film is dimmed.

use super::{ROW, Scale, row_height};
use crate::messages::file_name;
use crate::view::MainView;
use editor::{Edit, Item, OverlayId, PlacedOverlay};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;

/// Sideways movements below this do not move an overlay that is dragged up or down.
const SLOP: Pixels = px(6.);

/// The drag of an overlay in its lane. It shows nothing at the mouse.
pub struct DragOverlay;

impl Render for DragOverlay {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// An overlay held in its lane.
#[derive(Clone, Copy)]
pub struct HeldOverlay {
    id: OverlayId,
    /// Where the mouse was pressed, and where the overlay started then.
    pressed_at: Point<Pixels>,
    start: Duration,
    /// Whether it has been moved sideways.
    moved: bool,
    /// How many lanes up it has been dragged so far.
    lanes: i32,
}

impl super::Strip {
    /// Lets go of an overlay held in its lane, and says whether there was one.
    pub(in crate::view) fn release_overlay(&mut self) -> bool {
        self.held_overlay.take().is_some()
    }
}

impl MainView {
    pub(super) fn overlay_lanes(
        &mut self,
        scale: Scale,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let rows = self.layout.overlays.iter().map(|o| o.lane + 1).max()?;
        let bars: Vec<_> = self
            .layout
            .overlays
            .clone()
            .iter()
            // The first lane is the lowest, next to the main track.
            .map(|overlay| self.overlay_bar(overlay, rows - 1 - overlay.lane, scale, collapsed, cx))
            .collect();
        Some(
            div()
                .relative()
                .w_full()
                .h(row_height(collapsed) * rows as f32)
                .children(bars),
        )
    }

    fn overlay_bar(
        &self,
        overlay: &PlacedOverlay,
        row: usize,
        scale: Scale,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row_height = row_height(collapsed);
        let id = overlay.id;
        let start = overlay.start;
        let width = scale.x(overlay.settings.length).max(px(8.));
        let selected = self.selection.contains(Item::Overlay(id));
        let past_the_end = overlay.end().saturating_sub(self.layout.length);
        let dimmed = (!past_the_end.is_zero()).then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(scale.x(past_the_end).min(width))
                .bg(cx.theme().background.opacity(0.7))
        });
        div()
            .id(("overlay", id.number()))
            .absolute()
            .left(scale.x(start))
            .top(row_height * row as f32)
            .w(width)
            .h(row_height - px(2.))
            .overflow_hidden()
            .rounded_sm()
            // A thin line has room for neither.
            .when(!collapsed, |bar| {
                bar.border_2().border_color(if selected {
                    cx.theme().foreground
                } else {
                    transparent_black()
                })
            })
            .bg(cx.theme().info)
            // A thin line is marked by its colour.
            .when(collapsed && selected, |bar| bar.bg(cx.theme().foreground))
            .text_color(cx.theme().background)
            .text_xs()
            .cursor_grab()
            .children(
                (!collapsed).then(|| div().px_1().truncate().child(file_name(&overlay.source))),
            )
            .children(dimmed)
            .capture_any_mouse_down(cx.listener(move |this, event, window, cx| {
                this.extend_press(Item::Overlay(id), event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // The strip would take it for a click beside the clips.
                    cx.stop_propagation();
                    if this.busy {
                        return;
                    }
                    this.end_adjusting(window, cx);
                    this.strip.held_overlay = Some(HeldOverlay {
                        id,
                        pressed_at: event.position,
                        start,
                        moved: false,
                        lanes: 0,
                    });
                    this.select(Some(Item::Overlay(id)), cx);
                }),
            )
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_drag(DragOverlay, |_, _, _, cx| cx.new(|_| DragOverlay))
    }

    /// Moves the held overlay along with the mouse.
    pub(super) fn drag_overlay(
        &mut self,
        mouse: Point<Pixels>,
        scale: Scale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut held) = self.strip.held_overlay else {
            return;
        };
        let way = mouse - held.pressed_at;
        held.moved |= way.x.abs() > SLOP;
        // Each lane passed by the mouse puts it past one more overlay.
        let lanes = (-(way.y / ROW)).round() as i32;
        let steps = lanes - held.lanes;
        held.lanes = lanes;
        self.strip.held_overlay = Some(held);
        for _ in 0..steps.abs() {
            let overlay = held.id;
            let edit = if steps > 0 {
                Edit::RaiseOverlay { overlay }
            } else {
                Edit::LowerOverlay { overlay }
            };
            self.adjust(edit, window, cx);
        }
        if !held.moved {
            return;
        }
        let time = scale.time(way.x.abs());
        let to = if way.x > px(0.) {
            held.start + time
        } else {
            held.start.saturating_sub(time)
        };
        let Some(length) = self.selected_overlay().map(|o| o.settings.length) else {
            return;
        };
        let latest = self.latest_anchored();
        let item = Some(Item::Overlay(held.id));
        let to = self.snap(item, to, length, latest, scale, window);
        if self.selected_overlay().is_some_and(|o| o.start != to) {
            let overlay = held.id;
            self.adjust(Edit::MoveOverlay { overlay, to }, window, cx);
        }
        let ends = self.selected_overlay().map(|o| [o.start, o.end()]);
        self.check_snap(ends.as_ref().map_or(&[], |ends| ends), cx);
    }
}
