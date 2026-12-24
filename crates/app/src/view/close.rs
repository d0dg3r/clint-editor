//! The question before the window closes while work could not be saved.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

pub fn ask(window: &mut Window, cx: &mut App) {
    // Asked once only, however often the window is told to close.
    window.close_all_dialogs(cx);
    window.open_dialog(cx, |frame, _, _| {
        let stay = Button::new("close-stay")
            .primary()
            .label(t!("close_stay").into_owned())
            .on_click(|_, window, cx| window.close_dialog(cx));
        let close = Button::new("close-without-saving")
            .label(t!("close_without_saving").into_owned())
            .on_click(|_, window, _| window.remove_window());
        frame
            .title(t!("close_unsaved_title").into_owned())
            .width(px(460.))
            .close_button(false)
            .child(t!("close_unsaved_text").into_owned())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .child(close)
                    .child(stay),
            )
    });
}
