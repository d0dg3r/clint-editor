//! Files that come into the window from outside, and how long a photo or title card is shown.

use super::{Action, MainView};
use editor::{ClipId, ClipKind, Edit, Editor, Item, SHOWN_LENGTH};
use gpui_kit::component::slider::{SliderEvent, SliderScale, SliderState, SliderValue};
use gpui_kit::*;
use std::path::PathBuf;
use std::time::Duration;

/// The slider for the length of a photo or title card, in seconds.
pub struct LengthSlider {
    pub state: Entity<SliderState>,
    /// The clip whose length is being dragged, so that there is a step to end.
    dragged: Option<ClipId>,
    _events: Subscription,
}

impl LengthSlider {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> LengthSlider {
        let state = cx.new(|_| {
            SliderState::new()
                .min(SHOWN_LENGTH.start().as_secs_f32())
                .max(SHOWN_LENGTH.end().as_secs_f32())
                .step(0.1)
                // Most photos are shown for a few seconds: they get most of the way.
                .scale(SliderScale::Logarithmic)
        });
        let events = cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
            SliderEvent::Change(value) => this.drag_length(value.end(), window, cx),
            SliderEvent::Release(_) => this.end_length_drag(window, cx),
        });
        LengthSlider {
            state,
            dragged: None,
            _events: events,
        }
    }
}

impl MainView {
    /// Puts files behind the clip at the playhead, or opens the project among them.
    pub(super) fn add_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || paths.is_empty() {
            return;
        }
        let playhead = self.playhead;
        let action = Action::for_files(paths, playhead);
        self.perform(async move { Ok(Some(action)) }, window, cx);
    }

    fn drag_length(&mut self, seconds: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Item::Clip(clip)) = self.selection.single() else {
            return;
        };
        let length = Duration::from_millis((f64::from(seconds) * 1000.).round() as u64);
        self.length_slider.dragged = Some(clip);
        self.edit(window, cx, |editor| {
            editor.begin_step();
            // The clip may have been deleted with a key in the meantime.
            let _ = editor.apply(Edit::SetLength { clip, length });
        });
    }

    fn end_length_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.length_slider.dragged.take().is_some() {
            self.edit(window, cx, Editor::end_step);
        }
    }

    /// Lets the slider show the length of the selected clip, however it was changed.
    pub(super) fn sync_length_slider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The slider went away while it was held.
        let held = self.length_slider.dragged;
        if held.is_some_and(|clip| self.selection.single() != Some(Item::Clip(clip))) {
            self.end_length_drag(window, cx);
        }
        let Some(Item::Clip(id)) = self.selection.single() else {
            return;
        };
        let Some(clip) = self.layout.clip(id) else {
            return;
        };
        if matches!(clip.kind, ClipKind::Video { .. }) || self.length_slider.dragged.is_some() {
            return;
        }
        let value = SliderValue::Single(clip.length.as_secs_f32());
        self.length_slider.state.update(cx, |slider, cx| {
            if slider.value() != value {
                slider.set_value(value, window, cx);
            }
        });
    }
}
