//! Exporting the film: the choice of the file, and the bar that shows the progress.
//! The rest of the window stays usable, the export works on a copy of the film.

use crate::messages;
use editor::{ExportError, ExportJob};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::*;
use rust_i18n::t;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

/// Asks for the file of the film, suggesting `name` in the user's folder for videos.
pub fn choose_target(
    name: &str,
    cx: &App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + use<> {
    let folder = dirs::video_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_default();
    let chosen = cx.prompt_for_new_path(&folder, Some(&format!("{name}.mp4")));
    async move {
        match chosen.await {
            Ok(Ok(path)) => path.map(|path| Ok(with_mp4(path))),
            Ok(Err(error)) => {
                editor::fault("file dialog", error);
                Some(Err(t!("error_dialog").into_owned()))
            }
            Err(_) => None,
        }
    }
}

/// Adds `.mp4` where it is missing. The dialog did not ask about replacing that file, so
/// an existing one is not replaced.
fn with_mp4(chosen: PathBuf) -> PathBuf {
    if chosen
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
    {
        return chosen;
    }
    let name = chosen.file_name().unwrap_or_default().to_string_lossy();
    let mut target = chosen.with_file_name(format!("{name}.mp4"));
    let mut number = 2;
    while target.exists() {
        target = chosen.with_file_name(format!("{name} ({number}).mp4"));
        number += 1;
    }
    target
}

/// The user is done with the bar.
pub struct Closed;

enum State {
    Running,
    Done,
    Failed(String),
}

pub struct ExportBar {
    target: PathBuf,
    state: State,
    cancel: Arc<AtomicBool>,
    /// The finished share, as the bits of an `f32`.
    share: Arc<AtomicU32>,
    /// Set while it waits for a loudness.
    measuring: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<(), ExportError>>>,
}

impl EventEmitter<Closed> for ExportBar {}

impl ExportBar {
    /// Starts `job`, which writes the film into `target`.
    pub fn start(job: ExportJob, target: PathBuf, cx: &mut Context<Self>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let share = Arc::new(AtomicU32::new(0));
        let measuring = job.measuring();
        let worker = std::thread::spawn({
            let (cancel, share) = (cancel.clone(), share.clone());
            move || {
                job.run(&cancel, |done| {
                    share.store(done.to_bits(), Ordering::Relaxed)
                })
            }
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let running = this.update(cx, |this, cx| {
                    cx.notify();
                    this.check(cx)
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        // Closing the app cancels the export and waits, so that nothing unfinished stays.
        cx.on_app_quit(|this, _| {
            this.stop();
            async {}
        })
        .detach();
        Self {
            target,
            state: State::Running,
            cancel,
            share,
            measuring,
            worker: Some(worker),
        }
    }

    pub fn running(&self) -> bool {
        matches!(self.state, State::Running)
    }

    /// Takes the result once the export has ended. `false` then.
    fn check(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return self.worker.is_some();
        }
        let Some(result) = self.worker.take().map(JoinHandle::join) else {
            return false;
        };
        match result {
            Ok(Ok(())) => self.state = State::Done,
            Ok(Err(ExportError::Cancelled)) => cx.emit(Closed),
            Ok(Err(error)) => {
                self.state = State::Failed(messages::export(&error, &self.target));
            }
            Err(_) => self.state = State::Failed(t!("error_export").into_owned()),
        }
        false
    }

    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for ExportBar {
    fn drop(&mut self) {
        self.stop();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Render for ExportBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = Button::new("close-export")
            .small()
            .label(t!("close").into_owned())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed)));
        let bar = div()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border);
        match &self.state {
            State::Running => {
                let share = f32::from_bits(self.share.load(Ordering::Relaxed));
                let percent = (share * 100.0) as u32;
                let cancelled = self.cancel.load(Ordering::Relaxed);
                bar.child(t!("exporting", file = file_name(&self.target)).into_owned())
                    .child(
                        div().flex_1().child(
                            Progress::new("export-progress")
                                .color(cx.theme().primary)
                                .value(share * 100.0),
                        ),
                    )
                    // Nothing moves while a loudness is measured.
                    .child(match self.measuring.load(Ordering::Relaxed) {
                        true => t!("export_measuring").into_owned(),
                        false => t!("percent", number = percent).into_owned(),
                    })
                    .child(
                        Button::new("cancel-export")
                            .small()
                            .label(t!("cancel").into_owned())
                            .loading(cancelled)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel.store(true, Ordering::Relaxed);
                                cx.notify();
                            })),
                    )
            }
            State::Done => bar
                .child(
                    div()
                        .flex_1()
                        .child(t!("export_done", file = file_name(&self.target)).into_owned()),
                )
                .child(
                    Button::new("show-film")
                        .small()
                        .primary()
                        .label(t!("show_in_folder").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| cx.reveal_path(&this.target))),
                )
                .child(close),
            State::Failed(message) => bar
                .child(div().flex_1().child(message.clone()))
                .child(close),
        }
    }
}
