//! Writing speech as texts from the panel of a comment sound or a video clip, and what
//! becomes of it in the window.

use super::panel::Section;
use super::{MainView, lock};
use crate::mcp::Verdict;
use crate::messages;
use crate::speech::{Ended, SpeechBar};
use editor::{Edit, PlacedClip, PlacedSound, RecognitionError, SpeechSource};
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;
use tokio::sync::oneshot::Sender;

impl MainView {
    pub(super) fn recognise_section(&self, sound: &PlacedSound, cx: &mut Context<Self>) -> Section {
        let of = SpeechSource::Comment(sound.id);
        let hint = t!("recognise_again_hint").into_owned();
        self.speech_button(of, t!("recognise_again").into_owned(), Some(hint), cx)
    }

    /// Offered for a video that has a sound.
    pub(super) fn clip_speech_section(
        &mut self,
        clip: &PlacedClip,
        cx: &mut Context<Self>,
    ) -> Option<Section> {
        let source = clip.source()?;
        let heard = match self.with_sound.get(source) {
            Some(&heard) => heard,
            // A file that is gone may come back, and is not opened for every frame drawn.
            None if !source.is_file() => false,
            None => {
                let heard = editor::has_sound(source);
                self.with_sound.insert(source.to_owned(), heard);
                heard
            }
        };
        if !heard {
            return None;
        }
        let written = (self.layout.texts.iter())
            .filter(|text| text.from_clip == Some(clip.id))
            .count();
        let (label, hint) = match written {
            0 => (t!("write_speech"), None),
            count => (
                t!("recognise_again"),
                Some(t!("recognise_again_clip_hint", count = count).into_owned()),
            ),
        };
        let of = SpeechSource::Clip(clip.id);
        Some(self.speech_button(of, label.into_owned(), hint, cx))
    }

    fn speech_button(
        &self,
        of: SpeechSource,
        label: String,
        hint: Option<String>,
        cx: &mut Context<Self>,
    ) -> Section {
        let listening = self.speech.as_ref().map(|bar| bar.read(cx).of());
        let button = Button::new("recognise")
            .label(label)
            .loading(listening == Some(of))
            .disabled(self.busy || listening.is_some())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.start_speech(of, None, window, cx);
            }));
        let hint = hint.map(|hint| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(hint)
        });
        let body = div().flex().flex_col().gap_2().child(button).children(hint);
        Section {
            title: t!("text").into_owned(),
            body: body.into_any_element(),
        }
    }

    /// Lets Whisper listen in the background. `reply` is the agent that waits to hear how
    /// it went.
    pub(super) fn start_speech(
        &mut self,
        of: SpeechSource,
        reply: Option<Sender<Verdict>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let refuse = |reply: Option<Sender<Verdict>>, said: String| {
            if let Some(reply) = reply {
                let _ = reply.send(Verdict::Failed(said));
            }
        };
        if self.speech.is_some() {
            refuse(reply, t!("error_speech_under_way").into_owned());
            return;
        }
        let Some(editor) = self.editor.clone().filter(|_| !self.busy) else {
            refuse(reply, t!("error_graphics").into_owned());
            return;
        };
        let job = lock(&editor).speech_job(of);
        match job {
            Ok(job) => {
                self.message = None;
                let bar = cx.new(|cx| SpeechBar::start(of, job, cx));
                cx.subscribe_in(&bar, window, |this, bar, _: &Ended, window, cx| {
                    this.speech_ended(bar.clone(), window, cx);
                })
                .detach();
                self.speech = Some(bar);
                self.speech_reply = reply;
            }
            Err(error) => {
                let said = messages::edit(&error);
                self.message = Some(said.clone());
                refuse(reply, said);
            }
        }
        cx.notify();
    }

    /// Writes what was heard, as soon as nothing else holds the film.
    fn speech_ended(
        &mut self,
        bar: Entity<SpeechBar>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.speech.as_ref() != Some(&bar) || self.busy || cx.has_active_drag() {
            return;
        }
        let of = bar.read(cx).of();
        let Some(result) = bar.update(cx, |bar, _| bar.take()) else {
            return;
        };
        self.speech = None;
        let verdict = match result {
            Ok(heard) => {
                let write = Edit::WriteSpeech(Box::new(heard));
                match self.edit(window, cx, |editor| editor.apply(write)) {
                    Some(Err(error)) => Err(messages::edit(&error)),
                    _ => Ok(Verdict::Accepted),
                }
            }
            Err(RecognitionError::Cancelled) => Ok(Verdict::Refused),
            Err(problem) => Err(messages::recognition(&problem, of)),
        };
        let verdict = verdict.unwrap_or_else(|said| {
            self.message = Some(said.clone());
            Verdict::Failed(said)
        });
        if let Some(reply) = self.speech_reply.take() {
            let _ = reply.send(verdict);
        }
        cx.notify();
    }

    /// Stops listening, for what was meant for a project that is no longer open.
    pub(super) fn drop_speech(&mut self) {
        self.speech = None;
        if let Some(reply) = self.speech_reply.take() {
            let _ = reply.send(Verdict::Refused);
        }
    }
}
