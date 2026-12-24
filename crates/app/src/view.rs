//! The window's content: the button that adds videos, the preview and the playback controls.

use crate::measure::{Action, Measure};
use crate::transport::{self, TogglePlay, Transport};
use crate::{messages, theme};
use editor::{Edit, Editor, Film, Picture, Size};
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
    /// `None` without usable graphics.
    transport: Option<Transport>,
    focus: FocusHandle,
    measure: Option<Measure>,
    preview: Option<Arc<RenderImage>>,
    message: Option<String>,
    busy: bool,
    _appearance: Subscription,
    _quit: Subscription,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (editor, mut message) = match Editor::new() {
            Ok(editor) => (Some(editor), None),
            Err(error) => (None, Some(messages::render(&error))),
        };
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
        let mut view = Self {
            editor: editor.map(|editor| Arc::new(Mutex::new(editor))),
            transport,
            focus,
            measure: Measure::from_arguments(),
            preview: None,
            message,
            busy: false,
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                theme::follow_system(window, cx)
            }),
            // Stop the player's threads before the program ends.
            _quit: cx.on_app_quit(|this, _| {
                this.transport = None;
                async {}
            }),
        };
        if let Some(measure) = &view.measure {
            let videos = measure.videos.clone();
            view.add(window, cx, async move { Ok(Ok(Some(videos))) });
        }
        view
    }

    fn choose_videos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        self.add(window, cx, async move {
            match chosen.await {
                Ok(answer) => Ok(answer.map_err(|error| error.to_string())),
                Err(_) => Err(()),
            }
        });
    }

    /// Adds the chosen videos and shows the start of the first one.
    fn add(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        chosen: impl Future<Output = Choice> + 'static,
    ) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        self.busy = true;
        self.message = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let added = match chosen.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    this.update(cx, |this, cx| {
                        this.message = Some(t!("loading").into_owned());
                        cx.notify();
                    })
                    .ok();
                    let task = cx
                        .background_executor()
                        .spawn(async move { add_videos(&editor, paths) });
                    Some(task.await)
                }
                // Closed without a choice.
                Ok(Ok(_)) | Err(_) => None,
                Ok(Err(error)) => {
                    eprintln!("file dialog: {error}");
                    Some(Added {
                        film: None,
                        problem: Some(t!("error_dialog").into_owned()),
                    })
                }
            };
            this.update(cx, |this, cx| {
                this.busy = false;
                this.message = None;
                if let Some(added) = added {
                    this.message = added.problem;
                    if let (Some((film, start)), Some(transport)) =
                        (added.film, &mut this.transport)
                    {
                        transport.player.set_film(film);
                        transport.player.seek(start);
                        if let Some(measure) = &mut this.measure {
                            measure.start();
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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
            let (output, _) = crate::sound::Output::open(transport.player.sound_feed());
            transport.output = output;
        }
        if let Some(error) = transport.player.take_sound_error() {
            self.message = Some(messages::sound(&error));
        }
        if let Some(shown) = transport.player.take_picture() {
            match &shown.picture {
                Ok(picture) => self.show(picture.clone(), window),
                Err(error) => self.message = Some(messages::picture(error)),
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
        self.measure_step(window, cx);
        if self
            .transport
            .as_ref()
            .is_some_and(|transport| transport.player.is_busy())
            || self.measure.is_some()
        {
            window.request_animation_frame();
        }
    }

    fn measure_step(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(measure), Some(transport)) = (&mut self.measure, &mut self.transport) else {
            return;
        };
        let player = &mut transport.player;
        match measure.step(player.length(), player.position(), player.is_playing()) {
            Action::Nothing => {}
            Action::Seek(time) => player.seek(time),
            Action::Scrub(time) => player.scrub(time),
            Action::Play => {
                player.reset_statistics();
                player.play();
            }
            Action::Quit => {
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
        // GPUI keeps every picture it has shown until it is dropped explicitly.
        if let Some(old) = self.preview.replace(next)
            && let Err(error) = window.drop_image(old)
        {
            eprintln!("cannot release a preview picture: {error}");
        }
    }
}

/// What the file dialog answers: the chosen files, an error, or nothing at all.
type Choice = Result<Result<Option<Vec<PathBuf>>, String>, ()>;

/// The film after adding videos, and what went wrong on the way.
struct Added {
    /// The new film and where the first added clip begins, if one was added.
    film: Option<(Film, std::time::Duration)>,
    problem: Option<String>,
}

fn add_videos(editor: &Mutex<Editor>, paths: Vec<PathBuf>) -> Added {
    // A panic in an earlier task must not lock the user out of the film.
    let mut editor = editor.lock().unwrap_or_else(PoisonError::into_inner);
    let before = editor.layout().clips.len();
    let problems: Vec<String> = paths
        .into_iter()
        .filter_map(|path| editor.apply(Edit::AddVideo(path)).err())
        .map(|error| messages::edit(&error))
        .collect();
    let first = editor.layout().clips.get(before).map(|clip| clip.start);
    Added {
        film: first.map(|start| (editor.film(), start)),
        problem: (!problems.is_empty()).then(|| problems.join("\n")),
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
            .child(div().flex().gap_2().child(add))
            .child(preview)
            .children(
                self.transport
                    .as_ref()
                    .map(|transport| transport.controls(cx)),
            )
            .children(self.message.clone().map(|message| div().child(message)))
    }
}
