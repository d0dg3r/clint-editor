//! The window's content: the buttons on top and the preview. What the user asks for is
//! carried out here, off the interface thread.

mod project;

use crate::export::{self, ExportBar};
use crate::{messages, theme};
use editor::{Edit, Editor, ExportJob, Picture, SaveStatus, Size};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use project::ProjectInfo;
use rust_i18n::t;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The size the preview is composed in.
const PREVIEW: Size = Size {
    width: 1920,
    height: 1080,
};

pub struct MainView {
    /// Shared with the background tasks that decode. `None` without usable graphics.
    editor: Option<Arc<Mutex<Editor>>>,
    preview: Option<Arc<RenderImage>>,
    message: Option<String>,
    busy: bool,
    /// The export that runs or has just ended.
    export: Option<Entity<ExportBar>>,
    project: ProjectInfo,
    save: Option<SaveStatus>,
    ask_for_missing: bool,
    _appearance: Subscription,
}

/// Something the user wants done with the film or the project.
enum Action {
    AddVideo(PathBuf),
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

/// What an action leaves for the window to show.
struct Outcome {
    message: Option<String>,
    /// The new preview, `Some(None)` to clear it. `None` leaves it as it is.
    preview: Option<Option<Picture>>,
    /// An export that is ready to run, and its target.
    export: Option<(ExportJob, PathBuf)>,
    project: ProjectInfo,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (editor, message) = match Editor::new() {
            Ok(editor) => (Some(editor), None),
            Err(error) => (None, Some(messages::render(&error))),
        };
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
            preview: None,
            message,
            busy: false,
            export: None,
            project: ProjectInfo::default(),
            save,
            ask_for_missing: true,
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

    fn choose_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = project::choose_file(cx);
        self.perform(
            async move { Ok(chosen.await?.map(Action::AddVideo)) },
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
            let saving = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.message = None;
                match outcome {
                    Ok(Some(outcome)) => this.take(outcome, window, cx),
                    Ok(None) => {}
                    Err(message) => this.message = Some(message),
                }
                cx.notify();
                this.save.clone()
            });
            // Shows "saved" once that is true.
            if let Ok(Some(save)) = saving {
                let wait = cx.background_executor().spawn(async move { save.wait() });
                wait.await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }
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
        // Another question than before is asked again, even if the last one was put off.
        if outcome.project.missing != self.project.missing {
            self.ask_for_missing = true;
        }
        self.project = outcome.project;
        window.set_window_title(&match &self.project.name {
            Some(name) => format!("{name} – {}", t!("window_title")),
            None => t!("window_title").into_owned(),
        });
        match outcome.preview {
            Some(Some(picture)) => self.show(picture, window),
            Some(None) => self.replace_preview(None, window),
            None => {}
        }
    }

    fn show(&mut self, picture: Picture, window: &mut Window) {
        // GPUI takes the bytes in the order the editor delivers them: blue, green, red.
        let Some(buffer) =
            image::RgbaImage::from_raw(picture.size.width, picture.size.height, picture.bgra)
        else {
            return;
        };
        let next = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        self.replace_preview(Some(next), window);
    }

    fn replace_preview(&mut self, next: Option<Arc<RenderImage>>, window: &mut Window) {
        // GPUI keeps every picture it has shown until it is dropped explicitly.
        if let Some(old) = std::mem::replace(&mut self.preview, next)
            && let Err(error) = window.drop_image(old)
        {
            eprintln!("cannot release a preview picture: {error}");
        }
    }
}

fn carry_out(editor: &Mutex<Editor>, action: Action) -> Outcome {
    // A panic in an earlier task must not lock the user out of the film.
    let mut editor = editor.lock().unwrap_or_else(PoisonError::into_inner);
    let added = matches!(action, Action::AddVideo(_));
    let same_film = matches!(action, Action::SaveAs(_) | Action::Export(_));
    let mut export = None;
    let result = match action {
        Action::AddVideo(path) => editor
            .apply(Edit::AddVideo(path))
            .map_err(|error| messages::edit(&error)),
        Action::Relocate { from, to } => editor
            .apply(Edit::Relocate { from, to })
            .map_err(|error| messages::edit(&error)),
        Action::Resume(folder) => editor
            .resume(&folder)
            .map_err(|error| messages::project(&error)),
        Action::Open(path) => editor
            .open(&path)
            .map_err(|error| messages::project(&error)),
        Action::OpenUnnamed => editor
            .open_unnamed()
            .map_err(|error| messages::project(&error)),
        Action::Export(target) => {
            export = Some((editor.export(&target), target));
            Ok(())
        }
        Action::SaveAs(path) => editor
            .save_as(&path)
            .map_err(|error| messages::project(&error)),
    };
    let mut message = result.err();
    let layout = editor.layout();
    // A new clip is shown; otherwise the start of the film.
    let start = match layout.clips.last() {
        Some(last) if added => last.start,
        _ => Duration::ZERO,
    };
    let preview = if same_film || (added && message.is_some()) {
        None
    } else if layout.clips.is_empty() {
        Some(None)
    } else {
        match editor.picture_at(start, PREVIEW) {
            Ok(picture) => Some(Some(picture)),
            Err(error) => {
                message.get_or_insert_with(|| messages::picture(&error));
                Some(None)
            }
        }
    };
    Outcome {
        message,
        preview,
        export,
        project: ProjectInfo {
            name: editor.project_name(),
            has_unnamed: editor.has_unnamed_project(),
            missing: editor.missing(),
        },
    }
}

impl Render for MainView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let add = Button::new("add-video")
            .primary()
            .label(t!("add_video").into_owned())
            .loading(self.busy)
            .disabled(self.busy || self.editor.is_none())
            .on_click(cx.listener(|this, _, window, cx| this.choose_video(window, cx)));
        let exporting = self
            .export
            .as_ref()
            .is_some_and(|bar| bar.read(cx).running());
        let export = Button::new("export")
            .label(t!("export_film").into_owned())
            // Nothing to export from an empty film.
            .disabled(
                self.busy || exporting || self.preview.is_none() && self.project.missing.is_empty(),
            )
            .on_click(cx.listener(|this, _, window, cx| this.export_film(window, cx)));
        let preview = div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(cx.theme().muted)
            .map(|area| match &self.preview {
                Some(picture) => area.child(
                    img(picture.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
                // A film with missing files is not an empty one.
                None if !self.project.missing.is_empty() => area,
                None => area
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("empty_preview").into_owned()),
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(add)
                    .child(self.project_buttons(cx))
                    .child(self.project_status(cx))
                    .child(export),
            )
            .children(self.missing_files(cx))
            .child(preview)
            .children(self.message.clone().map(|message| div().child(message)))
            .children(self.export.clone())
    }
}
