//! The time ruler. Clicking or dragging in it moves the playhead.

use super::Scale;
use crate::view::MainView;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// Steps between the marks, in seconds; the first that leaves room for the labels is used.
const STEPS: [u64; 11] = [1, 2, 5, 10, 30, 60, 120, 300, 600, 1800, 3600];
const LABEL_ROOM: f32 = 55.;

/// The playhead being dragged.
pub struct Scrub;

impl Render for Scrub {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl MainView {
    pub(super) fn ruler(
        &self,
        scale: Scale,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let step = STEPS
            .into_iter()
            .find(|&step| step as f32 * scale.pixels_per_second >= LABEL_ROOM)
            .unwrap_or(STEPS[STEPS.len() - 1]);
        let length = self.layout.length.as_secs();
        let color = cx.theme().muted_foreground;
        // Only the marks in sight: a long film zoomed in has thousands.
        let scroll = self.strip.viewport.scroll;
        let first = scale.time(scroll - px(LABEL_ROOM)).as_secs() / step;
        let last = (scale.time(scroll + width).as_secs() / step + 1).min(length / step);
        let marks = (first..=last).map(|mark| {
            let time = mark * step;
            div()
                .absolute()
                .bottom_0()
                .left(scale.x(std::time::Duration::from_secs(time)))
                .h(px(16.))
                .pl_1()
                .border_l_1()
                .border_color(color)
                .text_xs()
                .text_color(color)
                .child(format!("{}:{:02}", time / 60, time % 60))
        });
        div()
            .id("ruler")
            .relative()
            .h(px(22.))
            .border_b_1()
            .border_color(cx.theme().border)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // The strip starts where the window's content does.
                    let x = event.position.x - crate::view::MARGIN;
                    let time = scale.time(x + this.strip.viewport.scroll);
                    this.strip.on_ruler = true;
                    this.scrub_ruler(time, scale, window, cx);
                }),
            )
            // Keep the selection: a click here must not count as a click beside the clips.
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_drag(Scrub, |_, _, _, cx| cx.new(|_| Scrub))
            .children(marks)
    }
}
