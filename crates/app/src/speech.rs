//! Writing speech as texts: the bar that shows how far the listening is and cancels it.
//! The rest of the window stays usable, as during an export.

use editor::{Heard, RecognitionError, SpeechJob, SpeechProgress, SpeechSource};
use gpui_kit::component::button::Button;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::*;
use rust_i18n::t;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// The listening has ended. It is said again and again until the result is taken, since
/// the film may be in use just then.
pub struct Ended;

pub struct SpeechBar {
    of: SpeechSource,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<SpeechProgress>>,
    /// What `progress` was when the bar was drawn last.
    shown: SpeechProgress,
    worker: Option<JoinHandle<Result<Heard, RecognitionError>>>,
}

impl EventEmitter<Ended> for SpeechBar {}

impl SpeechBar {
    /// Starts `job`, which listens to `of`.
    pub fn start(of: SpeechSource, job: SpeechJob, cx: &mut Context<Self>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(SpeechProgress::Listening(0.0)));
        let worker = std::thread::spawn({
            let (cancel, progress) = (cancel.clone(), progress.clone());
            move || {
                job.run(&cancel, |told| {
                    *progress.lock().unwrap_or_else(PoisonError::into_inner) = told;
                })
            }
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if this.update(cx, |this, cx| this.check(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        // Closing the app stops the listening and waits, so that no program stays behind.
        cx.on_app_quit(|this, _| {
            this.stop();
            async {}
        })
        .detach();
        Self {
            of,
            cancel,
            progress,
            shown: SpeechProgress::Listening(0.0),
            worker: Some(worker),
        }
    }

    pub fn of(&self) -> SpeechSource {
        self.of
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            cx.emit(Ended);
            return;
        }
        let progress = *self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        if progress != self.shown {
            self.shown = progress;
            cx.notify();
        }
    }

    /// What came of it, once it has ended.
    pub fn take(&mut self) -> Option<Result<Heard, RecognitionError>> {
        self.worker
            .take_if(|worker| worker.is_finished())
            .map(|worker| {
                let failed = Err(RecognitionError::Failed);
                worker.join().unwrap_or(failed)
            })
    }

    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for SpeechBar {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Render for SpeechBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (said, share) = match self.shown {
            SpeechProgress::Model => (t!("speech_model"), 0.0),
            SpeechProgress::Listening(share) => (t!("speech_listening"), share),
        };
        let percent = (share * 100.0) as u32;
        let cancelled = self.cancel.load(Ordering::Relaxed);
        div()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .child(said.into_owned())
            .child(
                div().flex_1().child(
                    Progress::new("speech-progress")
                        .color(cx.theme().primary)
                        // Whisper says how far it is only now and then.
                        .loading(percent == 0)
                        .value(share * 100.0),
                ),
            )
            .children((percent > 0).then(|| t!("percent", number = percent).into_owned()))
            .child(
                Button::new("cancel-speech")
                    .small()
                    .label(t!("cancel").into_owned())
                    .loading(cancelled)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cancel.store(true, Ordering::Relaxed);
                        cx.notify();
                    })),
            )
    }
}
