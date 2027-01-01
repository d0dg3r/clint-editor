//! The project in the window: its name and whether it is saved, opening and naming it, and
//! the question where missing files are now.

use super::strip::kind_name;
use super::{Action, MainView, about};
use crate::command_line::EXTENSION;
use crate::messages;
use editor::{ClipKind, Edit, RecentProject};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::path::PathBuf;

/// The narrowest window that shows the project's name beside the playback controls.
const NAME_ROOM: Pixels = px(820.);
/// The narrowest window that shows beside the name whether the project is saved.
const STATE_ROOM: Pixels = px(1280.);

/// How many projects to go back to are offered.
pub(super) const RECENT: usize = 5;

/// What a project to go back to is called: its name, or for a draft what it begins with.
pub(super) fn recent_label(project: &RecentProject) -> String {
    match (&project.name, &project.begins_with) {
        (Some(name), _) => name.clone(),
        (None, Some(kind)) => t!("draft_with", clip = kind_name(kind)).into_owned(),
        (None, None) => t!("unnamed_project").into_owned(),
    }
}

/// How long ago the project was changed.
pub(super) fn recent_age(project: &RecentProject) -> String {
    let minutes = project.changed.elapsed().unwrap_or_default().as_secs() / 60;
    match minutes {
        0 => t!("ago_now"),
        1..60 => t!("ago_minutes", count = minutes),
        60..1440 => t!("ago_hours", count = minutes / 60),
        _ => t!("ago_days", count = minutes / 1440),
    }
    .into_owned()
}

/// What the window shows about the project, copied so that drawing never waits for the editor.
#[derive(Default)]
pub struct ProjectInfo {
    /// `None` for a project without a name.
    pub name: Option<String>,
    pub missing: Vec<PathBuf>,
    /// The project is empty, and what it held before can be brought back.
    pub can_bring_back: bool,
}

/// The app's data folder, where the drafts are kept.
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

    pub(super) fn open_recent(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.perform(async move { Ok(Some(Action::Open(path))) }, window, cx);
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
        let width = window.viewport_size().width;
        let state_room = width >= STATE_ROOM;
        let failed = state == Some(editor::SaveState::Failed);
        let danger = cx.theme().danger;
        let tooltip = match state {
            Some(state) => format!("{name} · {}", messages::save_state(state)),
            None => name.clone(),
        };
        // Without room for both, that saving failed matters more than the name.
        let shown = if failed && !state_room {
            messages::save_state(editor::SaveState::Failed)
        } else if width >= NAME_ROOM {
            name
        } else {
            t!("project").into_owned()
        };
        let state = state.filter(|_| state_room).map(|state| {
            div()
                .flex_none()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .when(failed, |label| label.text_color(danger))
                .child(messages::save_state(state))
        });
        let idle = !self.busy && self.editor.is_some();
        let mcp_on = self.mcp.is_some();
        let recent: Vec<(String, PathBuf)> = (self.recent.iter().take(RECENT))
            .map(|project| (recent_label(project), project.path.clone()))
            .collect();
        let new_versions = self.updates.wanted();
        let videos =
            (self.layout.clips.iter()).filter(|clip| matches!(clip.kind, ClipKind::Video { .. }));
        let has_videos = videos.clone().next().is_some();
        let all_even = has_videos && videos.clone().all(|clip| clip.levels.even);
        let view = cx.entity();
        let menu = Button::new("project")
            .ghost()
            .tooltip(tooltip)
            .child(
                div()
                    .max_w(px(if state_room { 180. } else { 150. }))
                    .truncate()
                    .when(failed && !state_room, |label| label.text_color(danger))
                    .child(shown),
            )
            .dropdown_caret(true)
            .dropdown_menu(move |menu, window, _| {
                let open = window
                    .listener_for(&view, |this, _, window, cx| this.choose_project(window, cx));
                let save_as =
                    window.listener_for(&view, |this, _, window, cx| this.choose_name(window, cx));
                let new = window.listener_for(&view, |this, _, window, cx| {
                    this.perform(async { Ok(Some(Action::NewProject)) }, window, cx)
                });
                let item = |name: std::borrow::Cow<'_, str>| PopupMenuItem::new(name.into_owned());
                let menu = menu
                    .item(item(t!("new_project")).disabled(!idle).on_click(new))
                    .item(item(t!("open_project")).disabled(!idle).on_click(open))
                    .item(item(t!("save_as")).disabled(!idle).on_click(save_as));
                let menu = if recent.is_empty() {
                    menu
                } else {
                    menu.separator().label(t!("recent_projects").into_owned())
                };
                let menu = recent.iter().fold(menu, |menu, (label, path)| {
                    let path = path.clone();
                    let open = window.listener_for(&view, move |this, _, window, cx| {
                        this.open_recent(path.clone(), window, cx)
                    });
                    menu.item(
                        PopupMenuItem::new(label.clone())
                            .disabled(!idle)
                            .on_click(open),
                    )
                });
                let even = window.listener_for(&view, move |this, _, window, cx| {
                    this.apply(Edit::EvenLoudness { on: !all_even }, window, cx)
                });
                let menu = menu.separator().item(
                    item(t!("even_all_clips"))
                        .checked(all_even)
                        .disabled(!idle || !has_videos)
                        .on_click(even),
                );
                let mcp =
                    window.listener_for(&view, |this, _, window, cx| this.toggle_mcp(window, cx));
                let mcp_label = if mcp_on { t!("mcp_off") } else { t!("mcp_on") };
                let menu = menu
                    .separator()
                    .item(item(mcp_label).on_click(mcp))
                    .separator();
                let menu = match new_versions {
                    Some(wanted) => menu.item(
                        item(t!("look_for_versions"))
                            .checked(wanted)
                            .on_click(window.listener_for(&view, |this, _, _, cx| {
                                this.toggle_new_versions(cx)
                            })),
                    ),
                    None => menu,
                };
                menu.item(item(t!("about")).on_click(|_, window, cx| about::open(window, cx)))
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
    editor::fault("file dialog", error);
    t!("error_dialog").into_owned()
}
