//! What the window says at the first start after a crash: that the work is still there.

use super::{MainView, report};
use editor::LastRun;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

/// A crash within this time may come from the project that was opened.
const SETTLED_AFTER: Duration = Duration::from_secs(20);

/// Notes after a while that the app runs well with its project.
pub(super) fn settle_later(cx: &mut Context<MainView>) {
    let timer = cx.background_executor().timer(SETTLED_AFTER);
    cx.background_executor()
        .spawn(async move {
            timer.await;
            editor::run_settled();
        })
        .detach();
}

impl MainView {
    /// Once the project is open, and only the first time.
    pub(super) fn tell_about_crash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let work = match std::mem::replace(&mut self.last_run, LastRun::Ended) {
            LastRun::Ended => return,
            LastRun::KeptCrashing => Some(t!("crash_not_opened").into_owned()),
            // The message says why the project is not open, and an empty one holds no work.
            LastRun::Crashed if self.message.is_some() || self.layout.clips.is_empty() => None,
            LastRun::Crashed => Some(t!("crash_work_is_there").into_owned()),
        };
        window.open_dialog(cx, move |frame, _, _| {
            let report = Button::new("crash-report")
                .label(t!("report_open").into_owned())
                .on_click(|_, window, cx| {
                    window.close_dialog(cx);
                    report::open(window, cx);
                });
            let go_on = Button::new("crash-continue")
                .primary()
                .label(t!("crash_continue").into_owned())
                .on_click(|_, window, cx| window.close_dialog(cx));
            frame
                .title(t!("crash_title").into_owned())
                .width(px(460.))
                .close_button(false)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(work.clone())
                        .child(t!("crash_report").into_owned()),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .pt_3()
                        .child(report)
                        .child(go_on),
                )
        });
    }
}
