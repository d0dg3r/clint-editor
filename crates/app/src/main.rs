//! The window of the video editor. The film is only reached through the `editor` crate.

// No console window behind the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod command_line;
mod export;
mod export_dialog;
mod measure;
mod messages;
mod sound;
mod theme;
mod transport;
mod view;

use gpui_kit::*;

rust_i18n::i18n!("locales", fallback = "en");

fn main() {
    if let Some(code) = command_line::export() {
        std::process::exit(code);
    }

    // German for German systems, English for all others.
    let german = sys_locale::get_locale().is_some_and(|locale| locale.starts_with("de"));
    let language = if german { "de" } else { "en" };
    rust_i18n::set_locale(language);

    // The icons of the components: carets, check marks and the like.
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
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
            cx.new(|cx| view::MainView::new(window, cx))
        });
        if let Err(error) = opened {
            eprintln!("cannot open the window: {error}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    });
}
