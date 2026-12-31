//! The report of faults: shown as it is, then copied by the person. Nothing is sent.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use gpui_kit::*;
use rust_i18n::t;
use std::cell::Cell;
use std::rc::Rc;

pub fn open(window: &mut Window, cx: &mut App) {
    // Made once, so that what is copied is what was read.
    let report = SharedString::from(editor::report().trim_end().to_owned());
    let copied = Rc::new(Cell::new(false));
    window.open_dialog(cx, move |frame, window, cx| {
        let text = div()
            .id("report")
            .p_2()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .text_xs()
            // The window may be small.
            .max_h(window.viewport_size().height - px(300.))
            .overflow_y_scroll()
            .child(report.clone());
        let label = if copied.get() {
            t!("report_copied")
        } else {
            t!("report_copy")
        };
        let copy = Button::new("copy-report")
            .primary()
            .label(label.into_owned())
            .on_click({
                let (report, copied) = (report.clone(), copied.clone());
                move |_, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(report.to_string()));
                    copied.set(true);
                    window.refresh();
                }
            });
        let close = Button::new("close-report")
            .label(t!("close").into_owned())
            .on_click(|_, window, cx| window.close_dialog(cx));
        frame
            .title(t!("report_title").into_owned())
            .width(px(560.))
            // The button below closes it; so does the Escape key.
            .close_button(false)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_sm()
                    .child(t!("report_explanation").into_owned())
                    .child(text),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .child(copy)
                    .child(close),
            )
    });
}
