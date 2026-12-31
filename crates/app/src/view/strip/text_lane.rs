//! The lane of texts above the main track, only there while the film has texts. A text is
//! moved in film time by dragging it, which anchors it to the clip it then starts over.
//! What lies past the end of the film is dimmed.

use super::{Scale, row_height};
use crate::view::MainView;
use editor::{Edit, Item, PlacedText, TextId};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

/// The drag of a text in its lane. It shows nothing at the mouse.
pub struct DragText;

impl Render for DragText {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// A text held in the lane.
#[derive(Clone, Copy)]
pub struct HeldText {
    id: TextId,
    /// Where the mouse was pressed, and where the text started then.
    pressed_at: Pixels,
    start: Duration,
}

impl super::Strip {
    /// Whether a text or an overlay is held in its lane.
    pub(in crate::view) fn holds_in_lane(&self) -> bool {
        self.held_text.is_some() || self.held_overlay.is_some()
    }

    /// Lets go of a text held in the lane, and says whether there was one.
    pub(in crate::view) fn release_text(&mut self) -> bool {
        self.held_text.take().is_some()
    }
}

impl MainView {
    pub(super) fn text_lane(
        &mut self,
        scale: Scale,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let rows = self.layout.texts.iter().map(|text| text.lane + 1).max()?;
        let bars: Vec<_> = self
            .layout
            .texts
            .clone()
            .iter()
            // The first lane is the lowest, next to the main track.
            .map(|text| self.text_bar(text, rows - 1 - text.lane, scale, collapsed, cx))
            .collect();
        Some(
            div()
                .relative()
                .w_full()
                .h(row_height(collapsed) * rows as f32)
                .children(bars),
        )
    }

    fn text_bar(
        &self,
        text: &PlacedText,
        row: usize,
        scale: Scale,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row_height = row_height(collapsed);
        let id = text.id;
        let start = text.start;
        let width = scale.x(text.text.length).max(px(8.));
        let selected = self.selection.contains(Item::Text(id));
        let name = match text.text.words.trim().lines().next() {
            Some(line) => line.to_owned(),
            None => t!("text").into_owned(),
        };
        let past_the_end = text.end().saturating_sub(self.layout.length);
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
            .id(("text", id.number()))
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
            .bg(cx.theme().primary)
            // A thin line is marked by its colour.
            .when(collapsed && selected, |bar| bar.bg(cx.theme().foreground))
            .text_color(cx.theme().primary_foreground)
            .text_xs()
            .cursor_grab()
            .children((!collapsed).then(|| div().px_1().truncate().child(name)))
            .children(dimmed)
            .capture_any_mouse_down(cx.listener(move |this, event, window, cx| {
                this.extend_press(Item::Text(id), event, window, cx);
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
                    this.strip.held_text = Some(HeldText {
                        id,
                        pressed_at: event.position.x,
                        start,
                    });
                    this.select(Some(Item::Text(id)), cx);
                }),
            )
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_drag(DragText, |_, _, _, cx| cx.new(|_| DragText))
    }

    /// Moves the held text along with the mouse.
    pub(super) fn drag_text(
        &mut self,
        mouse: Pixels,
        scale: Scale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(held) = self.strip.held_text else {
            return;
        };
        let way = mouse - held.pressed_at;
        let time = scale.time(way.abs());
        let to = if way > px(0.) {
            held.start + time
        } else {
            held.start.saturating_sub(time)
        };
        let Some(length) = self.selected_text().map(|text| text.text.length) else {
            return;
        };
        let latest = self.latest_anchored();
        let item = Some(Item::Text(held.id));
        let to = self.snap(item, to, length, latest, scale, window);
        if self.selected_text().is_some_and(|text| text.start != to) {
            let edit = Edit::MoveText { text: held.id, to };
            self.adjust(edit, window, cx);
        }
        let ends = self.selected_text().map(|text| [text.start, text.end()]);
        self.check_snap(ends.as_ref().map_or(&[], |ends| ends), cx);
    }
}
