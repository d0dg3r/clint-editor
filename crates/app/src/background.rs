//! A job that runs beside the window, such as an export or listening to speech, and what
//! the bars that show one share.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;
use rust_i18n::t;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// A job on a thread of its own. Dropping it cancels the job and waits for it, so that no
/// program it started and no unfinished file stays behind.
pub struct Job<T> {
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<T>>,
}

impl<T: Send + 'static> Job<T> {
    /// Starts `run`, which stops soon after what it is handed has become true.
    pub fn start(run: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Job<T> {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = thread::spawn({
            let cancel = cancel.clone();
            move || run(&cancel)
        });
        Job {
            cancel,
            worker: Some(worker),
        }
    }
}

impl<T> Job<T> {
    /// Whether it has ended and its result is not taken yet.
    pub fn ended(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }

    /// Its result, once it has ended. An error if it panicked.
    pub fn take(&mut self) -> Option<thread::Result<T>> {
        let ended = self.worker.take_if(|worker| worker.is_finished());
        ended.map(JoinHandle::join)
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn stop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Looks at the job of `view` ten times a second with `check`, until that says no, and
/// has `stop` end the job when the app is closed.
pub fn watch<V: 'static>(
    cx: &mut Context<V>,
    check: fn(&mut V, &mut Context<V>) -> bool,
    stop: fn(&mut V),
) {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let on = this.update(cx, check);
            if !matches!(on, Ok(true)) {
                break;
            }
        }
    })
    .detach();
    cx.on_app_quit(move |this, _| {
        stop(this);
        async {}
    })
    .detach();
}

/// The frame of a bar.
pub fn bar(cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(cx.theme().border)
}

/// The button that cancels, which turns while the job has not ended yet.
pub fn cancel_button(id: &'static str, cancelled: bool) -> Button {
    Button::new(id)
        .small()
        .label(t!("cancel").into_owned())
        .loading(cancelled)
}
