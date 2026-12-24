//! The window's content and its view state: what is selected and where the playhead is.
//! The film itself is only read and changed through the editor, always by way of `edit`.

pub mod keys;
mod panel;
mod preview;
mod strip;

use crate::{messages, theme};
use editor::{Edit, Editor, Item, Layout};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use keys::{DeleteSelected, Deselect, Redo, Undo};
use rust_i18n::t;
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
    /// Files are being added.
    busy: bool,
    focus: FocusHandle,
    _appearance: Subscription,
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
        Self {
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
            focus,
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                theme::follow_system(window, cx)
            }),
        }
    }

    /// Runs `change` on the editor and brings the window up to date with the film. Every
    /// change goes through here; nothing happens while files are being added.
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
        {
            let editor = lock(&editor);
            self.layout = editor.layout();
            self.can_undo = editor.can_undo();
            self.can_redo = editor.can_redo();
        }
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

    fn choose_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        self.busy = true;
        self.message = None;
        cx.notify();
        let playhead = self.playhead;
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
                        let task = cx.background_executor().spawn(async move {
                            lock(&editor)
                                .apply(Edit::InsertVideo { path, playhead })
                                .map_err(|error| messages::edit(&error))
                        });
                        task.await
                    }
                    None => Ok(None),
                },
                // Closed without a choice.
                Ok(Ok(None)) | Err(_) => Ok(None),
                Ok(Err(error)) => {
                    eprintln!("file dialog: {error}");
                    Err(t!("error_dialog").into_owned())
                }
            };
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.message = None;
                match added {
                    Ok(Some(item)) => {
                        this.film_changed(window, cx);
                        this.show_added(item, window, cx);
                    }
                    Ok(None) => {}
                    Err(message) => this.message = Some(message),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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
        div()
            .flex()
            .gap_2()
            .child(add)
            .child(div().flex_1())
            .child(undo)
            .child(redo)
    }

    /// The actions between the preview and the film strip.
    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let delete = Button::new("delete")
            .label(t!("delete").into_owned())
            .tooltip(t!("delete_keys").into_owned())
            .disabled(self.busy || self.selection.is_none())
            .on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx)));
        div().flex().gap_2().child(delete)
    }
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
            .child(self.preview.element(cx))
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
            .child(middle)
            .child(self.controls(cx))
            .child(self.film_strip(window, cx))
            .children(self.message.clone().map(|message| div().child(message)))
    }
}
