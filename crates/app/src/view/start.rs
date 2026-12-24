//! What an empty project shows in place of the preview: the question what the film starts
//! with. Files can be dropped here as anywhere in the window.

use super::MainView;
use super::project::{RECENT, recent_age, recent_label};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;
use std::sync::{Arc, OnceLock};

const LOCKUP_DARK: &[u8] = include_bytes!("../../../../assets/logo/lockup-dark.png");
const LOCKUP_LIGHT: &[u8] = include_bytes!("../../../../assets/logo/lockup-light.png");
/// A lower window has no room for the logo above the question.
const ROOM_FOR_LOGO: Pixels = px(600.);

pub(super) fn brand_lockup(dark: bool) -> Arc<Image> {
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    let slot = if dark { &DARK } else { &LIGHT };
    let bytes = if dark { LOCKUP_DARK } else { LOCKUP_LIGHT };
    slot.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())))
        .clone()
}

impl MainView {
    pub(super) fn start_screen(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let logo = (window.viewport_size().height >= ROOM_FOR_LOGO).then(|| {
            img(brand_lockup(cx.theme().is_dark()))
                .w(px(220.))
                .h(px(73.))
                .flex_none()
                .object_fit(ObjectFit::Contain)
        });
        let idle = !self.busy;
        let files = Button::new("start-files")
            .icon(IconName::ImagePlus)
            .primary()
            .label(t!("start_files").into_owned())
            .loading(self.busy)
            .disabled(!idle)
            .on_click(cx.listener(|this, _, window, cx| this.choose_media(window, cx)));
        let card = Button::new("start-title-card")
            .icon(IconName::Captions)
            .label(t!("start_title_card").into_owned())
            .disabled(!idle)
            .on_click(cx.listener(|this, _, window, cx| this.add_title_card(window, cx)));
        let open = Button::new("start-open")
            .icon(IconName::Film)
            .label(t!("start_open").into_owned())
            .disabled(!idle)
            .on_click(cx.listener(|this, _, window, cx| this.choose_project(window, cx)));
        let recent = self
            .recent
            .iter()
            .take(RECENT)
            .enumerate()
            .map(|(index, project)| {
                let path = project.path.clone();
                Button::new(("recent", index))
                    .ghost()
                    .w_full()
                    .disabled(!idle)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(recent_label(project)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(recent_age(project)),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_recent(path.clone(), window, cx)
                    }))
            });
        let recent = (!self.recent.is_empty()).then(|| {
            div()
                .w_full()
                .max_w(px(440.))
                .flex()
                .flex_col()
                .gap_1()
                .pt_3()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("recent_projects").into_owned()),
                )
                .children(recent)
        });
        div()
            .id("start")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_3()
            .rounded_lg()
            .bg(cx.theme().muted)
            .children(logo)
            .child(div().text_xl().child(t!("start_question").into_owned()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .child(files)
                    .child(card)
                    .child(open),
            )
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("start_drop").into_owned()),
            )
            .children(recent)
    }
}
