//! The window's content: the buttons that add a video and export the film, and the preview.

use crate::export::{self, ExportBar};
use crate::{messages, theme};
use editor::{Edit, Editor, Picture, Size};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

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
    _appearance: Subscription,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (editor, message) = match Editor::new() {
            Ok(editor) => (Some(Arc::new(Mutex::new(editor))), None),
            Err(error) => (None, Some(messages::render(&error))),
        };
        Self {
            editor,
            preview: None,
            message,
            busy: false,
            export: None,
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                theme::follow_system(window, cx)
            }),
        }
    }

    fn choose_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        self.busy = true;
        self.message = None;
        cx.notify();
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let added = match chosen.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => {
                        this.update(cx, |this, cx| {
                            this.message = Some(t!("loading").into_owned());
                            cx.notify();
                        })
                        .ok();
                        let task = cx
                            .background_executor()
                            .spawn(async move { add_video(&editor, path) });
                        Some(task.await)
                    }
                    None => None,
                },
                // Closed without a choice.
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    eprintln!("file dialog: {error}");
                    Some(Err(t!("error_dialog").into_owned()))
                }
            };
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match added {
                    Some(Ok(picture)) => {
                        this.message = None;
                        this.show(picture, window);
                    }
                    Some(Err(message)) => this.message = Some(message),
                    None => this.message = None,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn export_film(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        self.message = None;
        cx.notify();
        let chosen = export::choose_target(cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = chosen.await else {
                return;
            };
            this.update(cx, |this, cx| {
                match chosen {
                    Ok(target) => {
                        let bar = cx.new(|cx| ExportBar::start(editor, target, cx));
                        cx.subscribe(&bar, |this, _, _: &export::Closed, cx| {
                            this.export = None;
                            cx.notify();
                        })
                        .detach();
                        this.export = Some(bar);
                    }
                    Err(message) => this.message = Some(message),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn show(&mut self, picture: Picture, window: &mut Window) {
        // GPUI takes the bytes in the order the editor delivers them: blue, green, red.
        let Some(buffer) =
            image::RgbaImage::from_raw(picture.size.width, picture.size.height, picture.bgra)
        else {
            return;
        };
        let next = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        // GPUI keeps every picture it has shown until it is dropped explicitly.
        if let Some(old) = self.preview.replace(next)
            && let Err(error) = window.drop_image(old)
        {
            eprintln!("cannot release a preview picture: {error}");
        }
    }
}

/// Adds the video and returns the picture at its start.
fn add_video(editor: &Mutex<Editor>, path: PathBuf) -> Result<Picture, String> {
    // A panic in an earlier task must not lock the user out of the film.
    let mut editor = editor.lock().unwrap_or_else(PoisonError::into_inner);
    editor
        .apply(Edit::AddVideo(path))
        .map_err(|error| messages::edit(&error))?;
    let start = editor
        .layout()
        .clips
        .last()
        .map(|clip| clip.start)
        .unwrap_or_default();
    editor
        .picture_at(start, PREVIEW)
        .map_err(|error| messages::picture(&error))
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
            .disabled(self.preview.is_none() || exporting)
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
                    .justify_between()
                    .gap_2()
                    .child(add)
                    .child(export),
            )
            .child(preview)
            .children(self.message.clone().map(|message| div().child(message)))
            .children(self.export.clone())
    }
}
