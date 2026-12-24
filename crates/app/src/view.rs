//! The window's content: the buttons on top, the preview and the playback controls. What the
//! user asks for is carried out here, off the interface thread.

mod project;

use crate::measure::{Measure, Next};
use crate::sound::Output;
use crate::transport::{self, TogglePlay, Transport};
use crate::{messages, theme};
use editor::{Edit, Editor, Film, Picture, SaveStatus, Size};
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
    /// Plays the film. It has its own decoders, so it never waits for the editor.
    /// `None` without usable graphics.
    transport: Option<Transport>,
    focus: FocusHandle,
    measure: Option<Measure>,
    preview: Option<Arc<RenderImage>>,
    message: Option<String>,
    /// Why the preview shows no picture, until one is shown again.
    picture_problem: Option<String>,
    busy: bool,
    project: ProjectInfo,
    save: Option<SaveStatus>,
    ask_for_missing: bool,
    _appearance: Subscription,
    _quit: Subscription,
}

/// Something the user wants done with the film or the project.
enum Action {
    AddVideos(Vec<PathBuf>),
    /// Continues where the user left off, with the app's data folder.
    Resume(PathBuf),
    Open(PathBuf),
    OpenUnnamed,
    SaveAs(PathBuf),
    Relocate {
        from: PathBuf,
        to: PathBuf,
    },
}

/// What an action leaves for the window to show.
struct Outcome {
    message: Option<String>,
    /// The changed film and the film time to show. `None` leaves the preview as it is.
    film: Option<(Film, Duration)>,
    project: ProjectInfo,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (editor, mut message) = match Editor::new() {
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
        let transport = editor.as_ref().map(|editor| {
            let (transport, silent_because) = Transport::new(editor.film(), PREVIEW);
            if let Some(reason) = silent_because {
                eprintln!("sound output: {reason}");
                message = Some(t!("error_no_sound").into_owned());
            }
            transport
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            editor: editor.map(|editor| Arc::new(Mutex::new(editor))),
            transport,
            focus,
            measure: Measure::from_arguments(),
            preview: None,
            message,
            picture_problem: None,
            busy: false,
            project: ProjectInfo::default(),
            save,
            ask_for_missing: true,
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                theme::follow_system(window, cx)
            }),
            // Stop the player's threads before the program ends.
            _quit: cx.on_app_quit(|this, _| {
                this.transport = None;
                async {}
            }),
        };
        if let Some(measure) = &this.measure {
            // Measuring neither opens nor saves the user's project.
            let videos = measure.videos.clone();
            this.perform(
                async move { Ok(Some(Action::AddVideos(videos))) },
                window,
                cx,
            );
            return this;
        }
        match project::data_folder() {
            Some(folder) => {
                this.perform(async move { Ok(Some(Action::Resume(folder))) }, window, cx)
            }
            None => this.message = Some(t!("error_data_folder").into_owned()),
        }
        this
    }

    fn choose_videos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = project::choose_files(cx);
        self.perform(
            async move {
                let paths = chosen.await?;
                Ok((!paths.is_empty()).then_some(Action::AddVideos(paths)))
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
            let saving = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.message = None;
                match outcome {
                    Ok(Some(outcome)) => this.take(outcome, window),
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

    fn take(&mut self, outcome: Outcome, window: &mut Window) {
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
        let Some((film, start)) = outcome.film else {
            return;
        };
        let Some(transport) = &mut self.transport else {
            return;
        };
        let empty = film.length().is_zero();
        transport.player.set_film(film);
        self.picture_problem = None;
        if empty {
            self.replace_preview(None, window);
            return;
        }
        transport.player.seek(start);
        if let Some(measure) = &mut self.measure {
            measure.start();
        }
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if let Some(transport) = &mut self.transport {
            transport.toggle_play();
            cx.notify();
        }
    }

    pub fn start_drag(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(transport) = &mut self.transport
            && !transport.player.length().is_zero()
        {
            transport.start_drag(x);
            cx.notify();
        }
    }

    fn end_drag(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(transport) = &mut self.transport
            && transport.end_drag(event.position.x)
        {
            cx.notify();
        }
    }

    /// Takes over what the player has to show since the last redraw.
    fn follow_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(transport) = &mut self.transport else {
            return;
        };
        if transport.output.is_lost() {
            // The device was unplugged: go on with the new default one.
            let (output, _) = Output::open(transport.player.sound_feed());
            transport.output = output;
        }
        if let Some(error) = transport.player.take_sound_error() {
            self.message = Some(messages::sound(&error));
        }
        if let Some(shown) = transport.player.take_picture() {
            match &shown.picture {
                Ok(picture) => {
                    self.picture_problem = None;
                    self.show(picture.clone(), window);
                }
                Err(error) => {
                    self.picture_problem = Some(messages::picture(error));
                    self.replace_preview(None, window);
                }
            }
            if self.measure.is_some() {
                // The next redraw begins once this one is on the screen.
                cx.on_next_frame(window, move |this, _, _| {
                    if let Some(measure) = &mut this.measure {
                        measure.shown(&shown);
                    }
                });
            }
        }
        self.measure_step(cx);
        if self
            .transport
            .as_ref()
            .is_some_and(|transport| transport.player.is_busy())
            || self.measure.is_some()
        {
            window.request_animation_frame();
        }
    }

    fn measure_step(&mut self, cx: &mut Context<Self>) {
        let (Some(measure), Some(transport)) = (&mut self.measure, &mut self.transport) else {
            return;
        };
        let player = &mut transport.player;
        match measure.step(player.length(), player.position(), player.is_playing()) {
            Next::Nothing => {}
            Next::Seek(time) => player.seek(time),
            Next::Scrub(time) => player.scrub(time),
            Next::Play => {
                player.reset_statistics();
                player.play();
            }
            Next::Quit => {
                println!("{}", measure.report(player.length(), player.statistics()));
                player.pause();
                cx.quit();
            }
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
    let clips_before = editor.layout().clips.len();
    let adding = matches!(action, Action::AddVideos(_));
    let same_film = matches!(action, Action::SaveAs(_));
    let result = match action {
        Action::AddVideos(paths) => {
            // Those that can be added are, whatever happens to the others.
            let problems: Vec<String> = paths
                .into_iter()
                .filter_map(|path| editor.apply(Edit::AddVideo(path)).err())
                .map(|error| messages::edit(&error))
                .collect();
            if problems.is_empty() {
                Ok(())
            } else {
                Err(problems.join("\n"))
            }
        }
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
        Action::SaveAs(path) => editor
            .save_as(&path)
            .map_err(|error| messages::project(&error)),
    };
    // The first new clip is shown; otherwise the start of the film.
    let first_added = editor
        .layout()
        .clips
        .get(clips_before)
        .map(|clip| clip.start);
    let start = match first_added {
        Some(start) if adding => Some(start),
        _ if adding || same_film => None,
        _ => Some(Duration::ZERO),
    };
    Outcome {
        message: result.err(),
        film: start.map(|start| (editor.film(), start)),
        project: ProjectInfo {
            name: editor.project_name(),
            has_unnamed: editor.has_unnamed_project(),
            missing: editor.missing(),
        },
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_player(window, cx);
        let add = Button::new("add-video")
            .primary()
            .label(t!("add_video").into_owned())
            .loading(self.busy)
            .disabled(self.busy || self.editor.is_none())
            .on_click(cx.listener(|this, _, window, cx| this.choose_videos(window, cx)));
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
                // A film with missing or unreadable files is not an empty one.
                None if !self.project.missing.is_empty() || self.picture_problem.is_some() => area,
                None => area
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("empty_preview").into_owned()),
            });
        div()
            .size_full()
            .key_context(transport::CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &TogglePlay, _, cx| this.toggle_play(cx)))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left)
                    && let Some(transport) = &mut this.transport
                    && transport.drag_to(event.position.x)
                {
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_drag))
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
                    .child(self.project_status(cx)),
            )
            .children(self.missing_files(cx))
            .child(preview)
            .children(
                self.transport
                    .as_ref()
                    .map(|transport| transport.controls(cx)),
            )
            .children(self.message.clone().map(|message| div().child(message)))
            .children(
                self.picture_problem
                    .clone()
                    .map(|problem| div().child(problem)),
            )
    }
}
