//! The window of the video editor. The film is only reached through the `editor` crate.

// No console window behind the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
mod command_line;
mod export;
mod export_dialog;
mod icons;
mod mcp;
mod mcp_allowed;
mod mcp_change;
mod mcp_question;
#[cfg(test)]
mod mcp_rules_tests;
mod measure;
mod messages;
mod recording;
mod sound;
mod speech;
mod system;
mod theme;
mod transport;
mod view;

use gpui_kit::*;

rust_i18n::i18n!("locales", fallback = "en");

fn main() {
    // First of all, so that no fault is missed.
    if let Some(data_folder) = view::data_folder() {
        editor::start_log(&data_folder, &system::name());
    }

    if let Some(code) = command_line::export() {
        std::process::exit(code);
    }

    // German for German systems, English for all others.
    let german = sys_locale::get_locale().is_some_and(|locale| locale.starts_with("de"));
    let language = if german { "de" } else { "en" };
    rust_i18n::set_locale(language);

    // The host starts this bridge; it does not open a window or the project.
    if let Some(code) = mcp::bridge() {
        std::process::exit(code);
    }

    let app = gpui_kit::application().with_assets(icons::Icons);
    app.run(move |cx| {
        gpui_kit::init(cx);
        gpui_kit::component::set_locale(language);
        view::keys::bind(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(size(px(1100.), px(760.)), cx)),
            window_min_size: Some(size(px(640.), px(480.))),
            app_id: Some("clint".into()),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title(&rust_i18n::t!("window_title"));
            theme::follow_system(window, cx);
            cx.new(|cx| view::Screen::new(window, cx))
        });
        if let Err(error) = opened {
            editor::fault("cannot open the window", error);
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.on_app_quit(|_| {
            editor::end_run();
            async {}
        })
        .detach();
    });
}
