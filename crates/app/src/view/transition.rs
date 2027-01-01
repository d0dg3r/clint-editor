//! The transition between two clips: the button on the seam above the main track, and in
//! the panel the choice of kind and length. What is chosen is played at once.

use super::MainView;
use super::chooser;
use super::panel::Section;
use super::strip::seconds;
use editor::{ClipId, Edit, Editor, Item, Layout, TRANSITION_LENGTH, Transition, TransitionKind};
use gpui_kit::component::button::Button;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

/// How much of the film is played before and after what has just been chosen, to show it.
pub(super) const AROUND: Duration = Duration::from_millis(500);

/// How long the clip at this place takes to change from the one before it.
pub(super) fn incoming(layout: &Layout, index: usize) -> Duration {
    let before = index.checked_sub(1).and_then(|i| layout.clips.get(i));
    before
        .and_then(|clip| clip.transition)
        .map_or(Duration::ZERO, |t| t.length)
}

pub(super) fn kind_name(kind: TransitionKind) -> String {
    match kind {
        TransitionKind::Fade => t!("transition_fade"),
        TransitionKind::ThroughBlack => t!("transition_through_black"),
        TransitionKind::Wipe => t!("transition_wipe"),
        TransitionKind::SlideIn => t!("transition_slide_in"),
        TransitionKind::Push => t!("transition_push"),
        TransitionKind::Circle => t!("transition_circle"),
        TransitionKind::Zoom => t!("transition_zoom"),
        TransitionKind::Blur => t!("transition_blur"),
    }
    .into_owned()
}

pub struct TransitionSlider {
    state: Entity<SliderState>,
    /// The transition whose length is being dragged, so that there is a step to end.
    dragged: Option<ClipId>,
    _events: Subscription,
}

impl TransitionSlider {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> TransitionSlider {
        let state = cx.new(|_| {
            SliderState::new()
                .min(TRANSITION_LENGTH.start().as_secs_f32())
                .max(TRANSITION_LENGTH.end().as_secs_f32())
                .step(0.1)
        });
        let events = cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
            SliderEvent::Change(value) => this.drag_transition(value.end(), window, cx),
            SliderEvent::Release(_) => this.end_transition_drag(window, cx),
        });
        TransitionSlider {
            state,
            dragged: None,
            _events: events,
        }
    }
}

impl MainView {
    fn transition_of(&self, clip: ClipId) -> Option<Transition> {
        self.layout.clip(clip)?.transition
    }

    /// The sections of the panel for the transition behind a clip.
    pub(super) fn transition_sections(&self, clip: ClipId, cx: &mut Context<Self>) -> Vec<Section> {
        let current = self.transition_of(clip);
        let choices = TransitionKind::ALL
            .into_iter()
            .enumerate()
            .map(|(i, kind)| {
                let chosen = current.is_some_and(|t| t.kind == kind);
                chooser(("transition-kind", i), chosen)
                    .label(kind_name(kind))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_transition(clip, kind, window, cx)
                    }))
            });
        let mut sections = vec![Section {
            title: t!("transition_kind").into_owned(),
            body: div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(choices)
                .into_any_element(),
        }];
        if let Some(current) = current {
            let remove = Button::new("remove-transition")
                .label(t!("transition_remove").into_owned())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let item = Item::Transition(clip);
                    this.apply(Edit::Delete(vec![item]), window, cx);
                }));
            sections.push(Section {
                title: t!("length").into_owned(),
                body: div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(seconds(current.length))
                    .child(Slider::new(&self.transition_slider.state).disabled(self.busy))
                    .child(remove)
                    .into_any_element(),
            });
        }
        sections
    }

    fn choose_transition(
        &mut self,
        clip: ClipId,
        kind: TransitionKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply(Edit::SetTransitionKind { clip, kind }, window, cx);
        self.play_transition(clip, cx);
    }

    /// Plays the transition behind a clip, from shortly before it to shortly after it.
    fn play_transition(&mut self, clip: ClipId, cx: &mut Context<Self>) {
        let Some((shown, transition)) = self
            .layout
            .clip(clip)
            .and_then(|clip| Some((clip.clone(), clip.transition?)))
        else {
            return;
        };
        let from = (shown.end() - transition.length).saturating_sub(AROUND);
        self.play_once(from, shown.end() + AROUND, cx);
    }

    /// Plays the film from one time to another, to show what has just been chosen.
    pub(super) fn play_once(&mut self, from: Duration, to: Duration, cx: &mut Context<Self>) {
        if self.recording_holds() {
            return;
        }
        let Some(transport) = &mut self.transport else {
            return;
        };
        self.playhead = from;
        transport.player.seek(self.playhead);
        transport.player.play();
        transport.stop_at = Some(to);
        self.remember_playhead();
        cx.notify();
    }

    fn drag_transition(&mut self, seconds: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Item::Transition(clip)) = self.selection.single() else {
            return;
        };
        let Some(current) = self.transition_of(clip) else {
            return;
        };
        let length = Duration::from_millis((f64::from(seconds) * 1000.).round() as u64);
        let transition = Some(Transition { length, ..current });
        self.transition_slider.dragged = Some(clip);
        self.edit(window, cx, |editor| {
            editor.begin_step();
            // The clip may have been deleted with a key in the meantime.
            let _ = editor.apply(Edit::SetTransition { clip, transition });
        });
    }

    fn end_transition_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(clip) = self.transition_slider.dragged.take() {
            self.edit(window, cx, Editor::end_step);
            self.play_transition(clip, cx);
        }
    }

    /// Lets the slider show the length of the selected transition, however it was changed.
    pub(super) fn sync_transition_slider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The slider went away while it was held.
        let held = self.transition_slider.dragged;
        if held.is_some_and(|clip| self.selection.single() != Some(Item::Transition(clip))) {
            self.end_transition_drag(window, cx);
        }
        let Some(Item::Transition(clip)) = self.selection.single() else {
            return;
        };
        if self.transition_slider.dragged.is_some() {
            return;
        }
        let Some(current) = self.transition_of(clip) else {
            return;
        };
        let value = SliderValue::Single(current.length.as_secs_f32());
        self.transition_slider.state.update(cx, |slider, cx| {
            if slider.value() != value {
                slider.set_value(value, window, cx);
            }
        });
    }
}
