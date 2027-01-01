//! The "About" dialog: what Clint is, whom it thanks, and the licences of what it is made of.
//! A package also carries the full licence texts.

use super::report;
use super::start::brand_lockup;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use gpui_kit::*;
use rust_i18n::t;

/// The version of the package, with what a pre-release or nightly build adds to it.
pub const VERSION: &str = env!("CLINT_PACKAGE_VERSION");

/// What the app is made of and under which licence. Names and licences are not translated.
const PARTS: [(&str, &str); 12] = [
    ("FFmpeg", "LGPL 3.0"),
    ("Noto Sans", "SIL Open Font License 1.1"),
    ("Noto Serif", "SIL Open Font License 1.1"),
    ("Caveat", "SIL Open Font License 1.1"),
    ("Anton", "SIL Open Font License 1.1"),
    ("Nunito", "SIL Open Font License 1.1"),
    ("Courier Prime", "SIL Open Font License 1.1"),
    ("Lucide Icons", "ISC, MIT"),
    ("GPUI, GPUI Component, GPUI Kit", "Apache 2.0"),
    ("wgpu", "MIT / Apache 2.0"),
    ("cosmic-text", "MIT / Apache 2.0"),
    ("CPAL", "Apache 2.0"),
];
/// The licences of the other Rust libraries the app links.
const OTHER_LICENCES: &str = "MIT, Apache 2.0, BSD, ISC, Zlib, MPL 2.0, Unicode 3.0, 0BSD, \
    CC0, bzip2";

/// The licence of the fonts, with their copyright lines.
const FONT_LICENCE: &str = include_str!("../../../editor/fonts/OFL.txt");

pub fn open(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |frame, window, cx| {
        let muted = cx.theme().muted_foreground;
        let heading = |text: String| div().font_weight(FontWeight::BOLD).child(text);
        let parts = PARTS.map(|(name, licence)| {
            div()
                .flex()
                .justify_between()
                .gap_3()
                .child(name)
                .child(div().text_color(muted).child(licence))
        });
        let content = div()
            .id("about")
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            // The window may be small.
            .max_h(window.viewport_size().height - px(220.))
            .overflow_y_scroll()
            .child(
                img(brand_lockup(cx.theme().is_dark()))
                    .w(px(165.))
                    .h(px(55.))
                    .flex_none()
                    .object_fit(ObjectFit::Contain),
            )
            .child(t!("about_version", version = VERSION).into_owned())
            .child("MIT License · Copyright (c) 2026 Joachim Mild")
            .child(heading(t!("about_thanks").into_owned()))
            .child(t!("about_gerbera").into_owned())
            .child("Gerbera Studio · MIT License · Copyright (c) 2026 SolarTrey")
            .child(heading(t!("about_licences").into_owned()))
            .children(parts)
            .child(t!("about_ffmpeg").into_owned())
            .child(t!("about_others", licences = OTHER_LICENCES).into_owned())
            .child(div().text_xs().text_color(muted).child(FONT_LICENCE));
        let report = Button::new("report-fault")
            .label(t!("report_open").into_owned())
            .on_click(|_, window, cx| {
                window.close_dialog(cx);
                report::open(window, cx);
            });
        let close = Button::new("close-about")
            .primary()
            .label(t!("close").into_owned())
            .on_click(|_, window, cx| window.close_dialog(cx));
        frame
            .title(t!("about").into_owned())
            .width(px(460.))
            // The button below closes it; so does the Escape key.
            .close_button(false)
            .child(content)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pt_3()
                    .child(report)
                    .child(close),
            )
    });
}
