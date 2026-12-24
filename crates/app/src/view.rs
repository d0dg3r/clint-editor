//! The window's content and its view state: what is selected and where the playhead is.
//! The film itself is only read and changed through the editor: quick changes by way of
//! `edit`, everything that reads files as an `Action`, off the interface thread.

pub mod keys;
mod panel;
mod preview;
mod project;
mod strip;

use crate::export::{self, ExportBar};
use crate::{messages, theme};
use editor::{Edit, Editor, ExportJob, Item, Layout, SaveState, SaveStatus};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use keys::{DeleteSelected, Deselect, Redo, Undo};
use project::ProjectInfo;
use rust_i18n::t;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The space around the window's content.
const MARGIN: Pixels = px(12.);

pub struct MainView {
    /// Shared with the background tasks that decode. `None` without usable graphics.
    editor: Option<Arc<Mutex<Editor>>>,
    /// What the editor says about the film, as of the last change.
    layout: Layout,
    can_undo: bool,
    can_redo: bool,
    selection: Option<Item>,
    playhead: Duration,
    preview: preview::Preview,
    strip: strip::Strip,
    message: Option<String>,
    /// An action is being carried out.
    busy: bool,
    /// The export that runs or has just ended.
    export: Option<Entity<ExportBar>>,
    project: ProjectInfo,
    save: Option<SaveStatus>,
    ask_for_missing: bool,
    focus: FocusHandle,
    _appearance: Subscription,
}

/// Something the user wants done that reads files, and so takes a while.
enum Action {
    /// Puts a video behind the clip at the playhead.
    InsertVideo {
        path: PathBuf,
        playhead: Duration,
    },
    /// Continues where the user left off, with the app's data folder.
    Resume(PathBuf),
    Open(PathBuf),
    OpenUnnamed,
    SaveAs(PathBuf),
    Export(PathBuf),
    Relocate {
        from: PathBuf,
        to: PathBuf,
    },
}

/// What an action leaves for the window to do.
#[derive(Default)]
struct Outcome {
    message: Option<String>,
    /// An export that is ready to run, and its target.
    export: Option<(ExportJob, PathBuf)>,
    added: Option<Item>,
    /// Another project is open now.
    switched: bool,
    /// Files may be readable that were not before.
    found: bool,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (editor, message) = match Editor::new() {
            Ok(editor) => (Some(editor), None),
            Err(error) => (None, Some(messages::render(&error))),
        };
        let strip = strip::Strip::new(editor.as_ref().map(Editor::thumbnails));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let save = editor.as_ref().map(Editor::save_status);
        // The last change must be on disk before the app ends.
        if let Some(save) = save.clone() {
            window.on_window_should_close(cx, move |_, _| {
                save.wait();
                true
            });
        }
        let mut this = Self {
            editor: editor.map(|editor| Arc::new(Mutex::new(editor))),
            layout: Layout::default(),
            can_undo: false,
            can_redo: false,
            selection: None,
            playhead: Duration::ZERO,
            preview: preview::Preview::default(),
            strip,
            message,
            busy: false,
            export: None,
            project: ProjectInfo::default(),
            save,
            ask_for_missing: true,
            focus,
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                theme::follow_system(window, cx)
            }),
        };
        match project::data_folder() {
            Some(folder) => {
                this.perform(async move { Ok(Some(Action::Resume(folder))) }, window, cx)
            }
            None => this.message = Some(t!("error_data_folder").into_owned()),
        }
        this
    }

    /// Runs a quick `change` on the editor and brings the window up to date with the film.
    /// Nothing happens while an action is being carried out.
    fn edit<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Editor) -> T,
    ) -> Option<T> {
        if self.busy {
            return None;
        }
        let editor = self.editor.clone()?;
        let result = change(&mut lock(&editor));
        self.message = None;
        self.film_changed(window, cx);
        Some(result)
    }

    /// Reads the film anew after it may have changed.
    fn film_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let project = {
            let editor = lock(&editor);
            self.layout = editor.layout();
            self.can_undo = editor.can_undo();
            self.can_redo = editor.can_redo();
            ProjectInfo {
                name: editor.project_name(),
                has_unnamed: editor.has_unnamed_project(),
                missing: editor.missing(),
            }
        };
        self.show_project(project, window);
        self.watch_saving(cx);
        if let Some(Item::Clip(id)) = self.selection
            && !self.layout.clips.iter().any(|clip| clip.id == id)
        {
            self.selection = None;
        }
        self.set_playhead(self.playhead, window, cx);
    }

    /// Moves the playhead and shows the picture there.
    fn set_playhead(&mut self, time: Duration, window: &mut Window, cx: &mut Context<Self>) {
        self.playhead = time.min(self.layout.length);
        self.request_preview(window, cx);
        cx.notify();
    }

    fn select(&mut self, selection: Option<Item>, cx: &mut Context<Self>) {
        self.selection = selection;
        cx.notify();
    }

    fn apply(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Err(error)) = self.edit(window, cx, |editor| editor.apply(edit)) {
            self.message = Some(messages::edit(&error));
        }
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = self.selection {
            self.apply(Edit::Delete(item), window, cx);
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, Editor::undo);
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, Editor::redo);
    }

    fn show_project(&mut self, project: ProjectInfo, window: &mut Window) {
        // Another question than before is asked again, even if the last one was put off.
        if project.missing != self.project.missing {
            self.ask_for_missing = true;
        }
        self.project = project;
        window.set_window_title(&match &self.project.name {
            Some(name) => format!("{name} – {}", t!("window_title")),
            None => t!("window_title").into_owned(),
        });
    }

    /// Shows "saved" once that is true.
    fn watch_saving(&self, cx: &mut Context<Self>) {
        let Some(save) = self.save.clone() else {
            return;
        };
        if save.state() != SaveState::Saving {
            return;
        }
        let wait = cx.background_executor().spawn(async move { save.wait() });
        cx.spawn(async move |this, cx| {
            wait.await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    fn choose_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let playhead = self.playhead;
        let chosen = project::choose_file(cx);
        self.perform(
            async move {
                Ok(chosen
                    .await?
                    .map(|path| Action::InsertVideo { path, playhead }))
            },
            window,
            cx,
        );
    }

    /// Waits for the user's choice, carries it out in the background and shows the result.
    fn perform(
        &mut self,
        choice: impl Future<Output = Result<Option<Action>, String>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        self.busy = true;
        self.message = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = match choice.await {
                Ok(Some(action)) => {
                    this.update(cx, |this, cx| {
                        this.message = Some(t!("loading").into_owned());
                        cx.notify();
                    })
                    .ok();
                    let task = cx
                        .background_executor()
                        .spawn(async move { carry_out(&editor, action) });
                    Ok(Some(task.await))
                }
                Ok(None) => Ok(None),
                Err(message) => Err(message),
            };
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.message = None;
                match outcome {
                    Ok(Some(outcome)) => this.take(outcome, window, cx),
                    Ok(None) => {}
                    Err(message) => this.message = Some(message),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn export_film(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The editor refuses too, but the user need not choose a file name first.
        if !self.project.missing.is_empty() {
            self.message = Some(messages::missing_for_export(&self.project.missing));
            self.ask_for_missing = true;
            cx.notify();
            return;
        }
        let name = self.project.name.clone();
        let chosen = export::choose_target(
            &name.unwrap_or_else(|| t!("suggested_name").into_owned()),
            cx,
        );
        self.perform(
            async move { Ok(chosen.await.transpose()?.map(Action::Export)) },
            window,
            cx,
        );
    }

    fn take(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((job, target)) = outcome.export {
            let bar = cx.new(|cx| ExportBar::start(job, target, cx));
            cx.subscribe(&bar, |this, _, _: &export::Closed, cx| {
                this.export = None;
                cx.notify();
            })
            .detach();
            self.export = Some(bar);
        }
        self.message = outcome.message;
        // Names of clips mean nothing in another project.
        if outcome.switched {
            self.selection = None;
            self.playhead = Duration::ZERO;
        }
        if outcome.switched || outcome.found {
            self.strip.retry_thumbnails();
        }
        self.film_changed(window, cx);
        if let Some(item) = outcome.added {
            self.show_added(item, window, cx);
        }
    }

    /// Selects what was just added and puts the playhead at its start.
    fn show_added(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = Some(item);
        let Item::Clip(id) = item;
        if let Some(clip) = self.layout.clips.iter().find(|clip| clip.id == id) {
            self.set_playhead(clip.start, window, cx);
        }
    }

    /// The actions on top.
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let idle = !self.busy && self.editor.is_some();
        let add = Button::new("add-video")
            .primary()
            .label(t!("add_video").into_owned())
            .loading(self.busy)
            .disabled(!idle)
            .on_click(cx.listener(|this, _, window, cx| this.choose_video(window, cx)));
        let undo = Button::new("undo")
            .label(t!("undo").into_owned())
            .tooltip(t!("undo_keys").into_owned())
            .disabled(!idle || !self.can_undo)
            .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)));
        let redo = Button::new("redo")
            .label(t!("redo").into_owned())
            .tooltip(t!("redo_keys").into_owned())
            .disabled(!idle || !self.can_redo)
            .on_click(cx.listener(|this, _, window, cx| this.redo(window, cx)));
        let exporting = self
            .export
            .as_ref()
            .is_some_and(|bar| bar.read(cx).running());
        let export = Button::new("export")
            .label(t!("export_film").into_owned())
            .disabled(!idle || exporting || self.layout.clips.is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.export_film(window, cx)));
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(add)
            .child(self.project_buttons(cx))
            .child(div().flex_1())
            .child(undo)
            .child(redo)
            .child(export)
    }

    /// The actions between the preview and the film strip.
    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let delete = Button::new("delete")
            .label(t!("delete").into_owned())
            .tooltip(t!("delete_keys").into_owned())
            .disabled(self.busy || self.selection.is_none())
            .on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx)));
        div()
            .flex()
            .gap_2()
            .child(delete)
            .child(div().flex_1())
            .child(self.project_status(cx))
    }
}

fn carry_out(editor: &Mutex<Editor>, action: Action) -> Outcome {
    let mut editor = lock(editor);
    let mut outcome = Outcome::default();
    let result = match action {
        Action::InsertVideo { path, playhead } => editor
            .apply(Edit::InsertVideo { path, playhead })
            .map(|added| outcome.added = added)
            .map_err(|error| messages::edit(&error)),
        Action::Relocate { from, to } => editor
            .apply(Edit::Relocate { from, to })
            .map(|_| outcome.found = true)
            .map_err(|error| messages::edit(&error)),
        Action::Resume(folder) => {
            // Even if the last project cannot be opened, the unnamed one is.
            outcome.switched = true;
            editor
                .resume(&folder)
                .map_err(|error| messages::project(&error))
        }
        Action::Open(path) => editor
            .open(&path)
            .map(|()| outcome.switched = true)
            .map_err(|error| messages::project(&error)),
        Action::OpenUnnamed => editor
            .open_unnamed()
            .map(|()| outcome.switched = true)
            .map_err(|error| messages::project(&error)),
        // Only copies the film: it is written without holding the editor.
        Action::Export(target) => {
            outcome.export = Some((editor.export(&target), target));
            Ok(())
        }
        Action::SaveAs(path) => editor
            .save_as(&path)
            .map_err(|error| messages::project(&error)),
    };
    outcome.message = result.err();
    outcome
}

/// A panic in an earlier task must not lock the user out of the film.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keys are lost when the focused element disappears.
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        let middle = div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_3()
            .child(self.preview.element(self.layout.clips.is_empty(), cx))
            .children(self.panel(cx));
        div()
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, _: &DeleteSelected, window, cx| {
                    this.delete_selected(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo(window, cx)))
            .on_action(cx.listener(|this, _: &Deselect, _, cx| this.select(None, cx)))
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p(MARGIN)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.header(cx))
            .children(self.missing_files(cx))
            .child(middle)
            .child(self.controls(cx))
            .child(self.film_strip(window, cx))
            .children(
                self.message
                    .clone()
                    .or_else(|| self.preview.error.clone())
                    .map(|message| div().child(message)),
            )
            .children(self.export.clone())
    }
}
