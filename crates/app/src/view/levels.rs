//! Volume and fades of the selected clip or sound, set with sliders in the panel. They are
//! heard while the film plays.

use super::MainView;
use super::chooser;
use super::panel::Section;
use super::strip::seconds;
use crate::messages::noise_name;
use editor::{Edit, Editor, Item, LOUDEST, Levels, NoiseReduction};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;
use std::path::Path;
use std::time::Duration;

/// The longest fade the sliders offer, in seconds.
const LONGEST_FADE: f32 = 10.;

#[derive(Clone, Copy)]
enum Level {
    Volume,
    FadeIn,
    FadeOut,
}

impl Level {
    /// The level as its slider shows it: percent or seconds.
    fn of(self, levels: Levels) -> f32 {
        match self {
            Level::Volume => levels.volume as f32,
            Level::FadeIn => levels.fade_in.as_secs_f32(),
            Level::FadeOut => levels.fade_out.as_secs_f32(),
        }
    }

    fn set(self, levels: &mut Levels, value: f32) {
        let time = Duration::from_millis((f64::from(value) * 1000.).round() as u64);
        match self {
            Level::Volume => levels.volume = value.round() as u32,
            Level::FadeIn => levels.fade_in = time,
            Level::FadeOut => levels.fade_out = time,
        }
    }
}

const ALL: [Level; 3] = [Level::Volume, Level::FadeIn, Level::FadeOut];

/// The words under a control that say what it does.
fn hint_line(hint: std::borrow::Cow<'_, str>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(hint.into_owned())
}

fn with_hint(switch: Switch, hint: std::borrow::Cow<'_, str>, cx: &App) -> Div {
    let column = div().flex().flex_col().gap_2();
    column.child(switch).child(hint_line(hint, cx))
}

pub struct LevelSliders {
    states: [Entity<SliderState>; 3],
    /// What is being changed with a slider, so that there is a step to end.
    dragged: Option<Item>,
    _events: [Subscription; 3],
}

impl LevelSliders {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> LevelSliders {
        let states = ALL.map(|level| {
            let (max, step) = match level {
                Level::Volume => (LOUDEST as f32, 1.),
                Level::FadeIn | Level::FadeOut => (LONGEST_FADE, 0.1),
            };
            cx.new(|_| SliderState::new().min(0.).max(max).step(step))
        });
        let events = ALL.map(|level| {
            let state = &states[level as usize];
            cx.subscribe_in(
                state,
                window,
                move |this, _, event, window, cx| match event {
                    SliderEvent::Change(value) => this.drag_level(level, value.end(), window, cx),
                    SliderEvent::Release(_) => this.end_level_drag(window, cx),
                },
            )
        });
        LevelSliders {
            states,
            dragged: None,
            _events: events,
        }
    }
}

impl MainView {
    fn levels_of(&self, item: Item) -> Option<Levels> {
        match item {
            Item::Clip(id) => Some(self.layout.clip(id)?.levels),
            Item::Sound(id) => Some(self.layout.sound(id)?.levels),
            // A text has nothing to be heard; an overlay's volume is one of its settings.
            Item::Text(_) | Item::Overlay(_) | Item::Transition(_) => None,
        }
    }

    fn drag_level(
        &mut self,
        level: Level,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.selection.single() else {
            return;
        };
        let Some(mut levels) = self.levels_of(item) else {
            return;
        };
        level.set(&mut levels, value);
        self.level_sliders.dragged = Some(item);
        self.edit(window, cx, |editor| {
            editor.begin_step();
            // It may have been deleted with a key in the meantime.
            let _ = editor.apply(Edit::SetLevels { item, levels });
        });
    }

    fn end_level_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.level_sliders.dragged.take().is_some() {
            self.edit(window, cx, Editor::end_step);
        }
    }

    /// Lets the sliders show the levels of the selection, however they were changed.
    pub(super) fn sync_level_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The sliders went away while one was held.
        let held = self.level_sliders.dragged;
        if held.is_some() && held != self.selection.single() {
            self.end_level_drag(window, cx);
        }
        if self.level_sliders.dragged.is_some() {
            return;
        }
        let Some(levels) = self
            .selection
            .single()
            .and_then(|item| self.levels_of(item))
        else {
            return;
        };
        for level in ALL {
            let value = SliderValue::Single(level.of(levels));
            self.level_sliders.states[level as usize].update(cx, |slider, cx| {
                if slider.value() != value {
                    slider.set_value(value, window, cx);
                }
            });
        }
    }

    /// How much noise is taken out of the recording of `item`.
    fn noise_section(&self, item: Item, levels: Levels, cx: &mut Context<Self>) -> Section {
        let choices = NoiseReduction::ALL.map(|noise| {
            let name = match noise {
                NoiseReduction::Off => "noise-off",
                NoiseReduction::Light => "noise-light",
                NoiseReduction::Strong => "noise-strong",
            };
            chooser(name, levels.noise == noise)
                .label(noise_name(noise).into_owned())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let levels = Levels { noise, ..levels };
                    this.apply(Edit::SetLevels { item, levels }, window, cx)
                }))
        });
        Section {
            title: t!("reduce_noise").into_owned(),
            body: div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().flex().flex_wrap().gap_1().children(choices))
                .child(hint_line(t!("noise_hint"), cx))
                .into_any_element(),
        }
    }

    /// The switch that evens the loudness of a clip or sound, with what is heard while
    /// that is not known yet.
    fn even_switch(
        &self,
        item: Item,
        source: &Path,
        levels: Levels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let measuring = levels.even
            && (self.measuring.as_ref()).is_some_and(|measuring| measuring.is_measuring(source));
        let held_back = || {
            let measuring = self.measuring.as_ref();
            measuring.is_some_and(|measuring| measuring.held_back(&self.layout, item))
        };
        let too_quiet = || {
            let measuring = self.measuring.as_ref();
            measuring.is_some_and(|measuring| measuring.too_quiet(&self.layout, item))
        };
        let hint = match measuring {
            true => t!("even_measuring"),
            false if levels.even && held_back() => t!("even_held_back"),
            false if levels.even && too_quiet() => match levels.volume < LOUDEST {
                true => t!("even_too_quiet_raise"),
                false => t!("even_too_quiet"),
            },
            false => t!("even_hint"),
        };
        let switch = Switch::new("even-loudness")
            .label(t!("even_loudness").into_owned())
            .checked(levels.even)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, &even, window, cx| {
                let levels = Levels { even, ..levels };
                this.apply(Edit::SetLevels { item, levels }, window, cx);
            }));
        with_hint(switch, hint, cx)
    }

    /// The switch that lowers a sound during speech. Only a sound that is not a comment
    /// has it.
    fn quieter_switch(
        &self,
        item: Item,
        levels: Levels,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Item::Sound(id) = item else {
            return None;
        };
        if self.layout.sound(id)?.comment {
            return None;
        }
        let measuring = levels.quieter_during_speech && self.measuring_speakers();
        let hint = match measuring {
            true => t!("quieter_measuring"),
            false => t!("quieter_hint"),
        };
        let switch = Switch::new("quieter-during-speech")
            .label(t!("quieter_during_speech").into_owned())
            .checked(levels.quieter_during_speech)
            .disabled(self.busy)
            .on_click(cx.listener(move |this, &quieter, window, cx| {
                let levels = Levels {
                    quieter_during_speech: quieter,
                    ..levels
                };
                this.apply(Edit::SetLevels { item, levels }, window, cx);
            }));
        Some(with_hint(switch, hint, cx))
    }

    /// Whether a file in which someone may be heard speaking is still being measured.
    fn measuring_speakers(&self) -> bool {
        let Some(measuring) = &self.measuring else {
            return false;
        };
        let clips = self.layout.clips.iter().filter_map(|clip| clip.source());
        let overlays = self.layout.overlays.iter().filter(|overlay| !overlay.photo);
        let comments = self.layout.sounds.iter().filter(|sound| sound.comment);
        clips
            .chain(overlays.map(|overlay| overlay.source.as_path()))
            .chain(comments.map(|sound| sound.source.as_path()))
            .any(|source| measuring.is_measuring(source))
    }

    /// The sections of the panel that set how loud the selection is.
    pub(super) fn level_sections(
        &self,
        item: Item,
        source: &Path,
        levels: Levels,
        cx: &mut Context<Self>,
    ) -> Vec<Section> {
        let noise = self.noise_section(item, levels, cx);
        let mut even = Some(self.even_switch(item, source, levels, cx));
        let mut quieter = self.quieter_switch(item, levels, cx);
        ALL.into_iter()
            .map(|level| {
                let (title, value) = match level {
                    Level::Volume => (
                        t!("volume"),
                        t!("percent", number = levels.volume).into_owned(),
                    ),
                    Level::FadeIn => (t!("fade_in"), seconds(levels.fade_in)),
                    Level::FadeOut => (t!("fade_out"), seconds(levels.fade_out)),
                };
                let slider = Slider::new(&self.level_sliders.states[level as usize]);
                Section {
                    title: title.into_owned(),
                    body: div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(value)
                        .child(slider)
                        // Below the volume, which applies on top of both.
                        .children(match level {
                            Level::Volume => even.take(),
                            Level::FadeIn | Level::FadeOut => None,
                        })
                        .children(match level {
                            Level::Volume => quieter.take(),
                            Level::FadeIn | Level::FadeOut => None,
                        })
                        .into_any_element(),
                }
            })
            .chain([noise])
            .collect()
    }
}
