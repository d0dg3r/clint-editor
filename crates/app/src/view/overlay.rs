//! Overlays in the window: the settings of the selected one in the panel. Their lanes are
//! in `strip/overlay_lanes.rs`, the frame on the preview in `handles.rs`.

use super::MainView;
use super::panel::Section;
use super::strip::seconds;
use editor::{Corner, Edit, Item, Overlay, OverlayId, Place, PlacedOverlay, SHOWN_LENGTH};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderScale, SliderState, SliderValue};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

/// The longest fade the sliders offer, in seconds, as for texts.
const LONGEST_FADE: f32 = 5.;

/// The settings with a slider, in the order of their sections.
#[derive(Clone, Copy, PartialEq)]
enum Setting {
    Length,
    Opacity,
    FadeIn,
    FadeOut,
    /// Only a video has one.
    Volume,
}

impl Setting {
    /// Those whose slider has the same range for every overlay.
    const FIXED: [Setting; 4] = [Self::Opacity, Self::FadeIn, Self::FadeOut, Self::Volume];

    fn get(self, overlay: &Overlay) -> f32 {
        match self {
            Self::Length => overlay.length.as_secs_f32(),
            Self::Opacity => overlay.opacity as f32,
            Self::FadeIn => overlay.fade_in.as_secs_f32(),
            Self::FadeOut => overlay.fade_out.as_secs_f32(),
            Self::Volume => overlay.volume as f32,
        }
    }

    fn set(self, overlay: &mut Overlay, value: f32) {
        let time = || Duration::from_millis((f64::from(value) * 1000.).round() as u64);
        match self {
            Self::Length => overlay.length = time(),
            Self::Opacity => overlay.opacity = value.round() as u32,
            Self::FadeIn => overlay.fade_in = time(),
            Self::FadeOut => overlay.fade_out = time(),
            Self::Volume => overlay.volume = value.round() as u32,
        }
    }

    fn title(self, overlay: &Overlay) -> String {
        let percent = |number: u32| t!("percent", number = number).into_owned();
        let (name, value) = match self {
            Self::Length => (t!("length"), seconds(overlay.length)),
            Self::Opacity => (t!("opacity"), percent(overlay.opacity)),
            Self::FadeIn => (t!("fade_in"), seconds(overlay.fade_in)),
            Self::FadeOut => (t!("fade_out"), seconds(overlay.fade_out)),
            Self::Volume => (t!("volume"), percent(overlay.volume)),
        };
        format!("{name}: {value}")
    }
}

/// The sliders of overlays.
pub struct OverlayControls {
    fixed: [Entity<SliderState>; 4],
    /// The one for the length, whose range is that of the overlay it was made for.
    length: Option<(OverlayId, Entity<SliderState>, Subscription)>,
    _events: Vec<Subscription>,
}

/// Lets a slider change the setting of the selected overlay.
fn watch(
    setting: Setting,
    slider: &Entity<SliderState>,
    window: &mut Window,
    cx: &mut Context<MainView>,
) -> Subscription {
    cx.subscribe_in(
        slider,
        window,
        move |this, _, event, window, cx| match event {
            SliderEvent::Change(value) => {
                let value = value.end();
                this.change_overlay(window, cx, |overlay| setting.set(overlay, value));
            }
            SliderEvent::Release(_) => this.end_adjusting(window, cx),
        },
    )
}

impl OverlayControls {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let fixed = Setting::FIXED.map(|setting| {
            cx.new(|_| match setting {
                Setting::Opacity => SliderState::new().min(0.).max(100.).step(1.),
                Setting::Volume => SliderState::new()
                    .min(0.)
                    .max(editor::LOUDEST as f32)
                    .step(1.),
                _ => SliderState::new().min(0.).max(LONGEST_FADE).step(0.1),
            })
        });
        let events = Setting::FIXED
            .into_iter()
            .zip(&fixed)
            .map(|(setting, slider)| watch(setting, slider, window, cx))
            .collect();
        Self {
            fixed,
            length: None,
            _events: events,
        }
    }
}

impl MainView {
    pub(super) fn selected_overlay(&self) -> Option<&PlacedOverlay> {
        let Some(Item::Overlay(id)) = self.selection else {
            return None;
        };
        self.layout.overlay(id)
    }

    /// Changes the selected overlay as part of the step under way, which `end_adjusting`
    /// ends.
    pub(super) fn change_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Overlay),
    ) {
        let Some(placed) = self.selected_overlay() else {
            return;
        };
        let (id, mut to) = (placed.id, placed.settings.clone());
        change(&mut to);
        if to != placed.settings {
            self.adjust(Edit::SetOverlay { overlay: id, to }, window, cx);
        }
    }

    /// Moves the playhead into the selected overlay if it is elsewhere, so that what is
    /// being changed is seen.
    pub(super) fn show_selected_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(overlay) = self.selected_overlay() else {
            return;
        };
        if self.playhead < overlay.start || self.playhead >= overlay.end() {
            // Where it has appeared completely.
            let fade = overlay.settings.fade_in;
            let shown = overlay.start + fade.min(overlay.settings.length / 2);
            self.set_playhead(shown, window, cx);
        }
    }

    /// Brings the sliders up to date with the selected overlay. Call before each drawing
    /// of the panel.
    pub(super) fn sync_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(overlay) = self.selected_overlay().cloned() else {
            self.overlays.length = None;
            return;
        };
        if self
            .overlays
            .length
            .as_ref()
            .is_none_or(|(of, ..)| *of != overlay.id)
        {
            let longest = if overlay.photo {
                *SHOWN_LENGTH.end()
            } else {
                overlay.source_length
            };
            let shortest = SHOWN_LENGTH.start().min(&longest).as_secs_f32();
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(shortest)
                    .max(longest.as_secs_f32().max(shortest + 0.1))
                    .step(0.1)
                    .scale(SliderScale::Logarithmic)
            });
            let events = watch(Setting::Length, &slider, window, cx);
            self.overlays.length = Some((overlay.id, slider, events));
        }
        let length = self.overlays.length.iter().map(|(_, slider, _)| slider);
        let sliders = length
            .map(|slider| (Setting::Length, slider))
            .chain(Setting::FIXED.into_iter().zip(&self.overlays.fixed));
        for (setting, slider) in sliders {
            let value = SliderValue::Single(setting.get(&overlay.settings));
            slider.update(cx, |slider, cx| {
                if slider.value() != value {
                    slider.set_value(value, window, cx);
                }
            });
        }
    }

    /// The panel's sections for an overlay.
    pub(super) fn overlay_sections(
        &self,
        overlay: &PlacedOverlay,
        cx: &mut Context<Self>,
    ) -> Vec<Section> {
        let corners = Corner::ALL.into_iter().enumerate().map(|(i, corner)| {
            let (arrow, name) = match corner {
                Corner::TopLeft => ("↖", t!("corner_top_left")),
                Corner::TopRight => ("↗", t!("corner_top_right")),
                Corner::BottomLeft => ("↙", t!("corner_bottom_left")),
                Corner::BottomRight => ("↘", t!("corner_bottom_right")),
            };
            Button::new(("corner", i))
                .label(arrow)
                .tooltip(name.into_owned())
                .when(overlay.settings.place == Place::Corner(corner), |button| {
                    button.primary()
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.end_adjusting(window, cx);
                    this.change_overlay(window, cx, |o| o.place = Place::Corner(corner));
                    this.end_adjusting(window, cx);
                }))
        });
        let mut sections = vec![Section {
            title: t!("corner").into_owned(),
            body: div().flex().gap_2().children(corners).into_any_element(),
        }];
        let length = self.overlays.length.iter().map(|(_, slider, _)| slider);
        let sliders = length
            .map(|slider| (Setting::Length, slider))
            .chain(Setting::FIXED.into_iter().zip(&self.overlays.fixed))
            .filter(|(setting, _)| !(overlay.photo && *setting == Setting::Volume));
        for (setting, slider) in sliders {
            sections.push(Section {
                title: setting.title(&overlay.settings),
                body: Slider::new(slider).disabled(self.busy).into_any_element(),
            });
        }
        sections
    }
}
