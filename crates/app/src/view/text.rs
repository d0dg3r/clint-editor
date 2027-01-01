//! Texts over the picture in the window: adding one and its settings in the panel. Its
//! lane is in `strip/text_lane.rs`, the frame on the preview in `handles.rs`.

use super::MainView;
use super::chooser;
use super::colours::Part;
use super::edit_menu::edit_menu;
use super::panel::Section;
use super::strip::seconds;
use super::transition::AROUND;
use crate::messages;
use editor::{
    Animation, Colours, Edit, Item, PlacedText, SHOWN_LENGTH, Text, TextFont, TextId, TextStyle,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderScale, SliderState, SliderValue};
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

pub(super) fn animation_name(animation: Animation) -> String {
    match animation {
        Animation::None => t!("animation_none"),
        Animation::Rise => t!("animation_rise"),
        Animation::Typewriter => t!("animation_typewriter"),
        Animation::Pop => t!("animation_pop"),
    }
    .into_owned()
}

/// The longest fade the sliders offer.
const LONGEST_FADE: f32 = 5.;

/// The settings with a slider, in the order of their sections.
#[derive(Clone, Copy)]
enum Setting {
    Length,
    Opacity,
    FadeIn,
    FadeOut,
}

impl Setting {
    const ALL: [Setting; 4] = [Self::Length, Self::Opacity, Self::FadeIn, Self::FadeOut];

    fn get(self, text: &Text) -> f32 {
        match self {
            Self::Length => text.length.as_secs_f32(),
            Self::Opacity => text.opacity as f32,
            Self::FadeIn => text.fade_in.as_secs_f32(),
            Self::FadeOut => text.fade_out.as_secs_f32(),
        }
    }

    fn set(self, text: &mut Text, value: f32) {
        let time = || Duration::from_millis((f64::from(value) * 1000.).round() as u64);
        match self {
            Self::Length => text.length = time(),
            Self::Opacity => text.opacity = value.round() as u32,
            Self::FadeIn => text.fade_in = time(),
            Self::FadeOut => text.fade_out = time(),
        }
    }

    fn title(self, text: &Text) -> String {
        let (name, value) = match self {
            Self::Length => (t!("length"), seconds(text.length)),
            Self::Opacity => {
                let percent = t!("percent", number = text.opacity).into_owned();
                (t!("opacity"), percent)
            }
            Self::FadeIn => (t!("fade_in"), seconds(text.fade_in)),
            Self::FadeOut => (t!("fade_out"), seconds(text.fade_out)),
        };
        format!("{name}: {value}")
    }
}

/// The controls of texts that keep a state of their own.
pub struct TextControls {
    words: Entity<TextareaState>,
    /// What the text field was last set to.
    shown: Option<(TextId, String)>,
    sliders: [Entity<SliderState>; 4],
    _events: Vec<Subscription>,
}

impl TextControls {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let words = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6));
        // Its cursor also moves while the film plays and the interface is kept as drawn.
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        let typed = cx.subscribe_in(
            &words,
            window,
            |this, words, event, window, cx| match event {
                InputEvent::Change => {
                    let words = words.read(cx).value().to_string();
                    this.change_text(window, cx, |text| text.words = words);
                }
                InputEvent::Blur => this.end_adjusting(window, cx),
                _ => {}
            },
        );
        let sliders = Setting::ALL.map(|setting| {
            cx.new(|_| match setting {
                Setting::Length => SliderState::new()
                    .min(SHOWN_LENGTH.start().as_secs_f32())
                    .max(SHOWN_LENGTH.end().as_secs_f32())
                    .step(0.1)
                    .scale(SliderScale::Logarithmic),
                Setting::Opacity => SliderState::new().min(0.).max(100.).step(1.),
                Setting::FadeIn | Setting::FadeOut => {
                    SliderState::new().min(0.).max(LONGEST_FADE).step(0.1)
                }
            })
        });
        let mut events: Vec<Subscription> = Setting::ALL
            .into_iter()
            .zip(&sliders)
            .map(|(setting, slider)| {
                cx.subscribe_in(
                    slider,
                    window,
                    move |this, _, event, window, cx| match event {
                        SliderEvent::Change(value) => {
                            let value = value.end();
                            this.change_text(window, cx, |text| setting.set(text, value));
                        }
                        SliderEvent::Release(_) => this.end_adjusting(window, cx),
                    },
                )
            })
            .collect();
        events.push(typed);
        Self {
            words,
            shown: None,
            sliders,
            _events: events,
        }
    }
}

impl MainView {
    /// Writes a new text at the playhead and selects it.
    pub(super) fn add_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edit = Edit::AddText {
            at: self.playhead,
            text: Text {
                words: t!("new_text").into_owned(),
                ..Text::default()
            },
        };
        match self.edit(window, cx, |editor| editor.apply(edit)) {
            Some(Ok(Some(item))) => self.show_added(item, window, cx),
            Some(Err(error)) => self.message = Some(messages::edit(&error)),
            _ => {}
        }
    }

    pub(super) fn selected_text(&self) -> Option<&PlacedText> {
        let Some(Item::Text(id)) = self.selection.single() else {
            return None;
        };
        self.layout.text(id)
    }

    /// Changes the selected text as part of the step under way, which `end_adjusting` ends.
    pub(super) fn change_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Text),
    ) {
        let Some(placed) = self.selected_text() else {
            return;
        };
        let (id, mut to) = (placed.id, placed.text.clone());
        change(&mut to);
        if to != placed.text {
            self.adjust(Edit::SetText { text: id, to }, window, cx);
        }
    }

    /// A change by one click: a step of its own.
    fn click_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Text),
    ) {
        self.end_adjusting(window, cx);
        self.change_text(window, cx, change);
        self.end_adjusting(window, cx);
    }

    /// Changes the colours or the font of the words of what is selected, a text or a title
    /// card, as part of the step under way.
    pub(super) fn change_words(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Colours, &mut TextFont),
    ) {
        if self.selected_text().is_some() {
            self.change_text(window, cx, |text| change(&mut text.colours, &mut text.font));
        } else {
            self.change_card(window, cx, |card| change(&mut card.colours, &mut card.font));
        }
    }

    /// Moves the playhead into the selected text if it is elsewhere, or where it is still
    /// appearing, so that what is being changed is seen.
    pub(super) fn show_selected_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.selected_text() else {
            return;
        };
        // Where it has appeared completely.
        let shown = text.start + text.appeared();
        if self.playhead < shown || self.playhead >= text.end() {
            self.set_playhead(shown, window, cx);
        }
    }

    fn choose_animation(
        &mut self,
        animation: Animation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.click_text(window, cx, |text| text.animation = animation);
        self.play_animation(cx);
    }

    /// Plays how the selected text appears, from shortly before it to shortly after.
    fn play_animation(&mut self, cx: &mut Context<Self>) {
        let Some((start, appeared)) = self
            .selected_text()
            .filter(|text| text.text.animation != Animation::None)
            .map(|text| (text.start, text.appeared()))
        else {
            return;
        };
        let from = start.saturating_sub(AROUND);
        self.play_once(from, start + appeared + AROUND, cx);
    }

    /// Brings the field and sliders up to date with the selected text. Call before each
    /// drawing of the panel.
    pub(super) fn sync_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, text)) = self
            .selected_text()
            .map(|placed| (placed.id, placed.text.clone()))
        else {
            self.texts.shown = None;
            return;
        };
        for (setting, slider) in Setting::ALL.into_iter().zip(&self.texts.sliders) {
            let value = SliderValue::Single(setting.get(&text));
            slider.update(cx, |slider, cx| {
                if slider.value() != value {
                    slider.set_value(value, window, cx);
                }
            });
        }
        let now = Some((id, text.words.clone()));
        if now != self.texts.shown {
            self.texts.words.update(cx, |state, cx| {
                // Setting what is there already would move the cursor.
                if state.value() != text.words.as_str() {
                    state.set_value(text.words.clone(), window, cx);
                }
            });
            self.texts.shown = now;
        }
    }

    /// The panel's sections for a text.
    pub(super) fn text_sections(&self, text: &Text, cx: &mut Context<Self>) -> Vec<Section> {
        let styles = TextStyle::ALL.into_iter().enumerate().map(|(i, style)| {
            chooser(("text-style", i), text.style == style)
                .label(messages::style_name(style))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.click_text(window, cx, |text| text.restyle(style));
                }))
        });
        let styles = div().flex().flex_wrap().gap_2().children(styles);
        let animations = Animation::ALL
            .into_iter()
            .enumerate()
            .map(|(i, animation)| {
                chooser(("text-animation", i), text.animation == animation)
                    .label(animation_name(animation))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_animation(animation, window, cx)
                    }))
            });
        let animations = div().flex().flex_wrap().gap_2().children(animations);
        let mut sections = vec![
            Section {
                title: t!("text").into_owned(),
                body: Textarea::new(&self.texts.words)
                    .context_menu(|menu, _, _| edit_menu(menu))
                    .into_any_element(),
            },
            Section {
                title: t!("style").into_owned(),
                body: styles.into_any_element(),
            },
            Section {
                title: t!("font").into_owned(),
                body: self.font_choice(text.font, cx),
            },
            Section {
                title: t!("animation").into_owned(),
                body: animations.into_any_element(),
            },
            Section {
                title: t!("text_colour").into_owned(),
                body: self.colour_choice(Part::Words, cx),
            },
            Section {
                title: t!("text_background").into_owned(),
                body: self.colour_choice(Part::Behind, cx),
            },
        ];
        for (setting, slider) in Setting::ALL.into_iter().zip(&self.texts.sliders) {
            sections.push(Section {
                title: setting.title(text),
                body: Slider::new(slider).disabled(self.busy).into_any_element(),
            });
        }
        // Right below the words, so that it is seen without scrolling.
        sections.splice(1..1, self.speech_look_section(cx));
        sections
    }

    /// For a text from speech: its look for all of them.
    fn speech_look_section(&self, cx: &mut Context<Self>) -> Option<Section> {
        let selected = self.selected_text().filter(|text| text.from_speech)?;
        let id = selected.id;
        let others = (self.layout.texts.iter())
            .filter(|text| text.from_speech && text.id != id)
            .count();
        let button = Button::new("speech-look")
            .label(t!("use_speech_look").into_owned())
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                // What is being typed or dragged is a step of its own.
                this.end_adjusting(window, cx);
                this.apply(Edit::UseLookForSpeech { text: id }, window, cx);
            }));
        let hint = div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(t!("use_speech_look_hint", count = others).into_owned());
        let body = div().flex().flex_col().gap_2().child(button).child(hint);
        Some(Section {
            title: t!("recognised_texts").into_owned(),
            body: body.into_any_element(),
        })
    }
}
