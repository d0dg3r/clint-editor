//! The project in the window: its name and whether it is saved, opening and naming it, and
//! the question where missing files are now.

use super::{Action, MainView, about};
use crate::messages;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::path::PathBuf;

const EXTENSION: &str = "clint";
/// The narrowest window that shows the project's name beside the playback controls.
const NAME_ROOM: Pixels = px(820.);

/// What the window shows about the project, copied so that drawing never waits for the editor.
#[derive(Default)]
pub struct ProjectInfo {
    /// `None` for a project without a name.
    pub name: Option<String>,
    pub has_unnamed: bool,
    pub missing: Vec<PathBuf>,
}

/// The app's data folder, where the project without a name is kept.
pub fn data_folder() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("clint"))
}

impl MainView {
    pub(super) fn choose_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = choose_file(cx);
        self.perform(
            async move { Ok(chosen.await?.map(Action::Open)) },
            window,
            cx,
        );
    }

    fn choose_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let suggested = self
            .project
            .name
            .clone()
            .unwrap_or_else(|| t!("suggested_name").into_owned());
        let chosen = cx.prompt_for_new_path(&folder, Some(&format!("{suggested}.{EXTENSION}")));
        self.perform(
            async move {
                let chosen = chosen.await.ok().map(|path| path.map_err(dialog_failed));
                let Some(mut path) = chosen.transpose()?.flatten() else {
                    return Ok(None);
                };
                if path.extension().is_none() {
                    path.set_extension(EXTENSION);
                    // The dialog only asked about replacing the name as it was typed.
                    if path.exists() {
                        return Err(t!("error_exists", file = messages::file_name(&path)).into());
                    }
                }
                Ok(Some(Action::SaveAs(path)))
            },
            window,
            cx,
        );
    }

    fn locate(&mut self, missing: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = choose_file(cx);
        self.perform(
            async move {
                Ok(chosen
                    .await?
                    .map(|to| Action::Relocate { from: missing, to }))
            },
            window,
            cx,
        );
    }

    /// The project's name and whether it is saved. It opens the menu that opens and names
    /// projects, and tells about the app.
    pub(super) fn project_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = self
            .project
            .name
            .clone()
            .unwrap_or_else(|| t!("unnamed_project").into_owned());
        let state = self.save.as_ref().map(|save| save.state());
        // A narrow window has no room for the name.
        let roomy = window.viewport_size().width >= NAME_ROOM;
        let shown = if roomy {
            name
        } else {
            t!("project").into_owned()
        };
        // Where there is no room, only that saving failed is said.
        let state = state.filter(|state| roomy || *state == editor::SaveState::Failed);
        let state = state.map(|state| {
            div()
                .flex_none()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .when(state == editor::SaveState::Failed, |label| {
                    label.text_color(cx.theme().danger)
                })
                .child(messages::save_state(state))
        });
        let idle = !self.busy && self.editor.is_some();
        let unnamed = self.project.name.is_none();
        let has_unnamed = self.project.has_unnamed;
        let view = cx.entity();
        let menu = Button::new("project")
            .ghost()
            .child(div().max_w(px(180.)).truncate().child(shown))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, window, _| {
                let open = window
                    .listener_for(&view, |this, _, window, cx| this.choose_project(window, cx));
                let save_as =
                    window.listener_for(&view, |this, _, window, cx| this.choose_name(window, cx));
                let other = window.listener_for(&view, |this, _, window, cx| {
                    this.perform(async { Ok(Some(Action::OpenUnnamed)) }, window, cx)
                });
                let other_name = if has_unnamed {
                    t!("unnamed_project_back")
                } else {
                    t!("new_project")
                };
                let item = |name: std::borrow::Cow<'_, str>| PopupMenuItem::new(name.into_owned());
                menu.item(item(t!("open_project")).disabled(!idle).on_click(open))
                    .item(item(t!("save_as")).disabled(!idle).on_click(save_as))
                    // There is one project without a name, and it is the open one.
                    .item(
                        item(other_name)
                            .disabled(!idle || (unnamed && !has_unnamed))
                            .on_click(other),
                    )
                    .separator()
                    .item(item(t!("about")).on_click(|_, window, cx| about::open(window, cx)))
            });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .children(state)
            .child(menu)
    }

    /// Asks where missing files are now. The question can wait.
    pub(super) fn missing_files(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let missing = &self.project.missing;
        if missing.is_empty() {
            return None;
        }
        if !self.ask_for_missing {
            let label = t!("show_missing", count = missing.len()).into_owned();
            return Some(
                div()
                    .flex()
                    .child(
                        Button::new("show-missing")
                            .label(label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ask_for_missing = true;
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        let rows = missing.iter().enumerate().map(|(index, path)| {
            let path = path.clone();
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(path.display().to_string()),
                )
                .child(
                    Button::new(("locate", index))
                        .primary()
                        .label(t!("locate").into_owned())
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.locate(path.clone(), window, cx)
                        })),
                )
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_md()
                .child(t!("missing_question").into_owned())
                .child(
                    div()
                        .id("missing-files")
                        .flex()
                        .flex_col()
                        .gap_2()
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .children(rows),
                )
                .child(
                    div().flex().child(
                        Button::new("skip-missing")
                            .label(t!("later").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ask_for_missing = false;
                                cx.notify();
                            })),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// Asks for one file. `None` if the dialog is closed without a choice.
pub(super) fn choose_file(
    cx: &mut Context<MainView>,
) -> impl Future<Output = Result<Option<PathBuf>, String>> + use<> {
    let chosen = prompt_for_files(cx, false);
    async move { Ok(chosen.await?.into_iter().next()) }
}

/// Asks for any number of files. Empty if the dialog is closed without a choice.
pub(super) fn choose_files(
    cx: &mut Context<MainView>,
) -> impl Future<Output = Result<Vec<PathBuf>, String>> + use<> {
    prompt_for_files(cx, true)
}

fn prompt_for_files(
    cx: &mut Context<MainView>,
    multiple: bool,
) -> impl Future<Output = Result<Vec<PathBuf>, String>> + use<> {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple,
        prompt: None,
    });
    async move {
        match chosen.await {
            Ok(Ok(paths)) => Ok(paths.unwrap_or_default()),
            Ok(Err(error)) => Err(dialog_failed(error)),
            Err(_) => Ok(Vec::new()),
        }
    }
}

fn dialog_failed(error: impl std::fmt::Display) -> String {
    eprintln!("file dialog: {error}");
    t!("error_dialog").into_owned()
}
