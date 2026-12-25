//! What an empty project shows in place of the preview: the question what the film starts
//! with. Files can be dropped here as anywhere in the window.

use super::project::{RECENT, recent_age, recent_label};
use super::{Action, MainView};
use editor::RecentProject;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;
use std::sync::{Arc, OnceLock};

const LOCKUP_DARK: &[u8] = include_bytes!("../../../../assets/logo/lockup-dark.png");
const LOCKUP_LIGHT: &[u8] = include_bytes!("../../../../assets/logo/lockup-light.png");
const SUNSET_DARK: &[u8] = include_bytes!("../../../../assets/start/sunset-dark.webp");
const SUNSET_LIGHT: &[u8] = include_bytes!("../../../../assets/start/sunset-light.webp");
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

/// The picture behind the start screen.
fn sunset(dark: bool) -> Arc<Image> {
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    let slot = if dark { &DARK } else { &LIGHT };
    let bytes = if dark { SUNSET_DARK } else { SUNSET_LIGHT };
    slot.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.to_vec())))
        .clone()
}

impl MainView {
    pub(super) fn start_screen(&self, window: &Window, cx: &mut Context<Self>) -> Div {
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
        // Without this, opening an empty project would look as if nothing had happened.
        let empty = self.project.name.as_ref().map(|name| {
            let bring_back = self.project.can_bring_back.then(|| {
                Button::new("start-bring-back")
                    .icon(IconName::Undo2)
                    .label(t!("bring_back").into_owned())
                    .disabled(!idle)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.perform(async { Ok(Some(Action::BringBack)) }, window, cx)
                    }))
            });
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .text_center()
                .child(t!("empty_project", name = name).into_owned())
                .children(bring_back)
        });
        let mut recent = Vec::new();
        for (index, project) in self.recent.iter().take(RECENT).enumerate() {
            recent.push(if self.draft_to_delete.as_ref() == Some(&project.path) {
                self.delete_question(index, project, cx)
            } else {
                self.recent_row(index, project, cx)
            });
        }
        let recent = (!self.recent.is_empty()).then(|| {
            div()
                .w_full()
                .max_w(px(440.))
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded_lg()
                // Grey text would be hard to read on the picture.
                .bg(cx.theme().background.opacity(0.85))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("recent_projects").into_owned()),
                )
                .children(recent)
        });
        let content = div()
            .id("start")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_3()
            .children(logo)
            .children(empty)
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
            .child(t!("start_drop").into_owned())
            .children(recent);
        // The picture stays in place while the content scrolls over it.
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .rounded_lg()
            .bg(cx.theme().muted)
            .child(
                img(sunset(cx.theme().is_dark()))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded_lg()
                    .object_fit(ObjectFit::Cover),
            )
            .child(content)
    }

    /// Opens the project. A draft, which no one sees outside the app, can also be deleted.
    fn recent_row(&self, index: usize, project: &RecentProject, cx: &mut Context<Self>) -> Div {
        let open = project.path.clone();
        let draft = project.name.is_none().then(|| project.path.clone());
        let open = Button::new(("recent", index))
            .ghost()
            .flex_1()
            .min_w_0()
            .disabled(self.busy)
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
            .on_click(
                cx.listener(move |this, _, window, cx| this.open_recent(open.clone(), window, cx)),
            );
        let delete = draft.map(|draft| {
            Button::new(("delete-draft", index))
                .ghost()
                .icon(IconName::Trash)
                .tooltip(t!("delete_draft").into_owned())
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.draft_to_delete = Some(draft.clone());
                    cx.notify();
                }))
        });
        // The ages stay in one column, with and without the button.
        let end = div().flex_none().w(px(32.)).children(delete);
        div()
            .w_full()
            .flex()
            .items_center()
            .gap_1()
            .child(open)
            .child(end)
    }

    /// Takes the place of the draft's row, because deleting cannot be undone.
    fn delete_question(
        &self,
        index: usize,
        project: &RecentProject,
        cx: &mut Context<Self>,
    ) -> Div {
        let draft = project.path.clone();
        let delete = Button::new(("delete-for-good", index))
            .danger()
            .label(t!("delete").into_owned())
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                let draft = draft.clone();
                this.perform(
                    async move { Ok(Some(Action::DeleteDraft(draft))) },
                    window,
                    cx,
                );
            }));
        let keep = Button::new(("keep-draft", index))
            .label(t!("keep").into_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                this.draft_to_delete = None;
                cx.notify();
            }));
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.))
                    .child(div().truncate().child(recent_label(project)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("delete_draft_question").into_owned()),
                    ),
            )
            .child(keep)
            .child(delete)
    }
}
