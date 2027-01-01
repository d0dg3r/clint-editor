//! Writing speech as texts: the bar that shows how far the listening is and cancels it.
//! The rest of the window stays usable, as during an export.

use crate::background::{self, Job};
use editor::{Heard, RecognitionError, SpeechJob, SpeechProgress, SpeechSource};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::progress::Progress;
use gpui_kit::*;
use rust_i18n::t;
use std::sync::{Arc, Mutex, PoisonError};

/// The listening has ended. It is said again and again until the result is taken, since
/// the film may be in use just then.
pub struct Ended;

pub struct SpeechBar {
    of: SpeechSource,
    progress: Arc<Mutex<SpeechProgress>>,
    /// What `progress` was when the bar was drawn last.
    shown: SpeechProgress,
    job: Job<Result<Heard, RecognitionError>>,
}

impl EventEmitter<Ended> for SpeechBar {}

impl SpeechBar {
    /// Starts `job`, which listens to `of`.
    pub fn start(of: SpeechSource, job: SpeechJob, cx: &mut Context<Self>) -> Self {
        let progress = Arc::new(Mutex::new(SpeechProgress::Listening(0.0)));
        let job = Job::start({
            let progress = progress.clone();
            move |cancel| {
                job.run(cancel, |told| {
                    *progress.lock().unwrap_or_else(PoisonError::into_inner) = told;
                })
            }
        });
        background::watch(cx, Self::check, |this| this.job.stop());
        Self {
            of,
            progress,
            shown: SpeechProgress::Listening(0.0),
            job,
        }
    }

    pub fn of(&self) -> SpeechSource {
        self.of
    }

    fn check(&mut self, cx: &mut Context<Self>) -> bool {
        if self.job.ended() {
            cx.emit(Ended);
            return true;
        }
        let progress = *self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        if progress != self.shown {
            self.shown = progress;
            cx.notify();
        }
        true
    }

    /// What came of it, once it has ended.
    pub fn take(&mut self) -> Option<Result<Heard, RecognitionError>> {
        let failed = Err(RecognitionError::Failed);
        self.job.take().map(|result| result.unwrap_or(failed))
    }
}

impl Render for SpeechBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (said, share) = match self.shown {
            SpeechProgress::Model => (t!("speech_model"), 0.0),
            SpeechProgress::Listening(share) => (t!("speech_listening"), share),
        };
        let percent = (share * 100.0) as u32;
        background::bar(cx)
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
                background::cancel_button("cancel-speech", self.job.cancelled()).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.job.cancel();
                        cx.notify();
                    }),
                ),
            )
    }
}
