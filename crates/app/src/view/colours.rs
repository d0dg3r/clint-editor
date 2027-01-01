//! The colours of texts and title cards in the panel: a row of good ones, and any other
//! behind the last swatch.
//!
//! Trying colours is one step of undo until the choice is closed, by pressing the mouse
//! anywhere else, selecting something else or Escape.

use super::MainView;
use editor::{Background, Colours, Item, TextStyle};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::borrow::Cow;

/// The colours offered behind a title card; a new card has the first.
pub(super) const CARDS: [[u8; 3]; 7] = [
    [0x1f, 0x5c, 0x63],
    [0x8a, 0x3b, 0x2e],
    [0x2f, 0x3e, 0x5c],
    [0x5b, 0x6b, 0x3a],
    [0xc7, 0x9a, 0x3b],
    BLACK,
    WHITE,
];
const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
const BLACK: [u8; 3] = [0x16, 0x1a, 0x1d];
/// The colours offered for words. The dark one is the lower third's.
const WORDS: [[u8; 3]; 6] = [
    WHITE,
    [0x18, 0x22, 0x26],
    [0xff, 0xd2, 0x4a],
    [0xe5, 0x48, 0x4d],
    [0x5a, 0xb0, 0xf0],
    [0x7e, 0xd0, 0x7e],
];

/// What a colour is chosen of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Part {
    /// The words of a text or title card.
    Words,
    /// The box behind them.
    Behind,
    /// The title card itself.
    Card,
}

/// A colour being tried out.
#[derive(Clone, Copy, PartialEq)]
struct Choice {
    item: Item,
    part: Part,
    /// The sliders for any other colour are shown.
    mixing: bool,
}

pub struct ColourControls {
    choice: Option<Choice>,
    /// Hue, saturation and lightness.
    sliders: [Entity<SliderState>; 3],
    /// The colour the sliders were last set to or gave. They are not set again for it, so
    /// that the hue of a grey is not lost.
    shown: Option<[u8; 3]>,
    _events: Vec<Subscription>,
}

impl ColourControls {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let sliders = [360., 100., 100.]
            .map(|most| cx.new(|_| SliderState::new().min(0.).max(most).step(1.)));
        let events = sliders
            .iter()
            .enumerate()
            .map(|(i, slider)| {
                cx.subscribe_in(slider, window, move |this, _, event, window, cx| {
                    // Letting go ends nothing: the choice stays open.
                    if let SliderEvent::Change(value) = event {
                        this.mix_colour(i, value.end(), window, cx);
                    }
                })
            })
            .collect();
        Self {
            choice: None,
            sliders,
            shown: None,
            _events: events,
        }
    }
}

fn parts([r, g, b]: [u8; 3]) -> Hsla {
    rgb(u32::from_be_bytes([0, r, g, b])).into()
}

/// Red, green, blue of a hue, saturation and lightness, each from 0 to 1.
fn mixed(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let colour = Rgba::from(hsla(hue, saturation, lightness, 1.0));
    [colour.r, colour.g, colour.b].map(|part| (part * 255.0).round() as u8)
}

/// What the offered colour is called.
fn name(part: Part, colour: [u8; 3]) -> String {
    offered(part)
        .into_iter()
        .find(|(known, _)| *known == colour)
        .map_or_else(|| t!("other_colour").into_owned(), |(_, name)| name.into())
}

/// The colours offered for `part`, each with its name.
fn offered(part: Part) -> Vec<([u8; 3], Cow<'static, str>)> {
    if part == Part::Words {
        let names = [
            t!("colour_white"),
            t!("colour_black"),
            t!("colour_sun"),
            t!("colour_coral"),
            t!("colour_sky"),
            t!("colour_lime"),
        ];
        WORDS.into_iter().zip(names).collect()
    } else {
        let names = [
            t!("colour_teal"),
            t!("colour_red"),
            t!("colour_blue"),
            t!("colour_green"),
            t!("colour_yellow"),
            t!("colour_black"),
            t!("colour_white"),
        ];
        CARDS.into_iter().zip(names).collect()
    }
}

/// A colour of words, or of a card or the box behind words, as a person is told it.
pub(crate) fn colour_said(words: bool, colour: [u8; 3]) -> String {
    let part = if words { Part::Words } else { Part::Card };
    crate::messages::colour_name(&offered(part), colour)
}

impl MainView {
    /// The words' style and colours, and the colour of the card, of what is selected.
    fn coloured(&self) -> Option<(TextStyle, Colours, [u8; 3])> {
        if let Some(text) = self.selected_text() {
            return Some((text.text.style, text.text.colours, [0; 3]));
        }
        let (_, card) = self.selected_card()?;
        Some((card.style, card.colours, card.background))
    }

    /// The colour now seen of a part of what is selected, `None` for no box.
    fn seen(&self, part: Part) -> Option<[u8; 3]> {
        let (style, colours, card) = self.coloured()?;
        let (words, behind) = style.own_colours();
        match part {
            Part::Words => Some(colours.text.unwrap_or(words)),
            Part::Behind => match colours.background {
                Some(Background::Colour(colour)) => Some(colour),
                Some(Background::Without) => None,
                None => behind,
            },
            Part::Card => Some(card),
        }
    }

    /// Gives a part of what is selected a colour, as part of the choice under way.
    fn set_colour(
        &mut self,
        part: Part,
        colour: Option<[u8; 3]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let (Part::Card, Some(colour)) = (part, colour) {
            self.change_card(window, cx, |card| card.background = colour);
            return;
        }
        self.change_words(window, cx, |colours, _| match part {
            Part::Words => colours.text = colour,
            Part::Behind => {
                colours.background = Some(colour.map_or(Background::Without, Background::Colour));
            }
            Part::Card => {}
        });
    }

    /// Opens the choice of a colour; the one of another colour is closed.
    fn choose(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.selection.single() else {
            return;
        };
        let open = self.colours.choice;
        if open.is_none_or(|choice| (choice.item, choice.part) != (item, part)) {
            self.end_adjusting(window, cx);
            self.colours.shown = None;
            self.colours.choice = Some(Choice {
                item,
                part,
                mixing: false,
            });
        }
    }

    /// Closes the choice: what was tried is one step.
    pub(super) fn close_colours(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.colours.choice.take().is_some() {
            self.end_adjusting(window, cx);
            cx.notify();
        }
    }

    /// Escape: gives up what was tried with the sliders. `false` if they are not shown.
    pub(super) fn cancel_colours(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.colours.choice.is_some_and(|choice| choice.mixing) {
            self.close_colours(window, cx);
            return false;
        }
        self.colours.choice = None;
        if std::mem::take(&mut self.adjusting)
            && let Some(editor) = &self.editor
        {
            super::lock(editor).cancel_step();
            self.film_changed(window, cx);
        }
        cx.notify();
        true
    }

    /// Shows or hides the sliders.
    fn toggle_mixing(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(part, window, cx);
        match &mut self.colours.choice {
            Some(choice) if !choice.mixing => choice.mixing = true,
            _ => self.close_colours(window, cx),
        }
        cx.notify();
    }

    /// One slider was moved.
    fn mix_colour(
        &mut self,
        moved: usize,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(choice) = self.colours.choice else {
            return;
        };
        let mut at = [0, 1, 2].map(|i| self.colours.sliders[i].read(cx).value().end());
        at[moved] = value;
        // A hue is not seen in white, black or grey, so these are left for a full colour.
        if moved == 0 && (at[1] < 10. || !(10. ..=90.).contains(&at[2])) {
            (at[1], at[2]) = (80., 55.);
            for i in [1, 2] {
                self.colours.sliders[i]
                    .update(cx, |slider, cx| slider.set_value(at[i], window, cx));
            }
        }
        let colour = mixed(at[0] / 360., at[1] / 100., at[2] / 100.);
        self.colours.shown = Some(colour);
        self.set_colour(choice.part, Some(colour), window, cx);
    }

    /// Closes a choice about something else than what is selected, and brings the sliders
    /// up to date. Call before each drawing of the panel.
    pub(super) fn sync_colours(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.colours.choice else {
            return;
        };
        if self.selection.single() != Some(choice.item) {
            self.close_colours(window, cx);
            return;
        }
        if !choice.mixing {
            return;
        }
        // Where there is no box yet, the sliders start in the middle.
        let colour = self.seen(choice.part).unwrap_or(mixed(0.6, 0.6, 0.5));
        if self.colours.shown == Some(colour) {
            return;
        }
        self.colours.shown = Some(colour);
        let at = parts(colour);
        let values = [at.h * 360., at.s * 100., at.l * 100.];
        for (slider, value) in self.colours.sliders.iter().zip(values) {
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }

    /// The offered colours of a part, and the sliders if they are open.
    pub(super) fn colour_choice(&self, part: Part, cx: &mut Context<Self>) -> AnyElement {
        let seen = self.seen(part);
        let (line, ring) = (cx.theme().border, cx.theme().primary);
        let id = match part {
            Part::Words => "words-colour",
            Part::Behind => "behind-colour",
            Part::Card => "card-colour",
        };
        let swatch = move |i: usize, chosen: bool| {
            div()
                .id((id, i))
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_3()
                .border_color(if chosen { ring } else { line })
                .cursor_pointer()
        };
        let offered: &[[u8; 3]] = if part == Part::Words { &WORDS } else { &CARDS };
        // Behind words there may be nothing.
        let none = (part == Part::Behind).then_some(None);
        let choices = none.into_iter().chain(offered.iter().copied().map(Some));
        let swatches = choices.enumerate().map(|(i, colour)| {
            let called = match colour {
                Some(colour) => name(part, colour),
                None => t!("colour_none").into_owned(),
            };
            swatch(i, seen == colour)
                .map(|swatch| match colour {
                    Some(colour) => swatch.bg(parts(colour)),
                    None => swatch.child(Icon::new(IconName::CircleX)),
                })
                .tooltip(move |window, cx| Tooltip::new(called.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose(part, window, cx);
                    this.set_colour(part, colour, window, cx);
                }))
        });
        let mixing = self
            .colours
            .choice
            .is_some_and(|choice| choice.part == part && choice.mixing);
        // Also marked for a colour that is none of the offered ones.
        let own = seen.is_some_and(|colour| !offered.contains(&colour));
        let other = swatch(offered.len() + 1, own || mixing)
            .map(|swatch| match seen {
                Some(colour) if own => {
                    swatch
                        .bg(parts(colour))
                        .text_color(if parts(colour).l > 0.5 {
                            black()
                        } else {
                            white()
                        })
                }
                _ => swatch,
            })
            .child(Icon::new(IconName::Plus))
            .tooltip(|window, cx| Tooltip::new(t!("other_colour").into_owned()).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.toggle_mixing(part, window, cx);
            }));
        let row = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(swatches)
            .child(other);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(row)
            .children(mixing.then(|| self.mixer(seen, cx)))
            .on_mouse_down_out(cx.listener(move |this, _, window, cx| {
                if this
                    .colours
                    .choice
                    .is_some_and(|choice| choice.part == part)
                {
                    this.close_colours(window, cx);
                }
            }))
            .into_any_element()
    }

    /// The sliders, each over a track that shows what it does.
    fn mixer(&self, seen: Option<[u8; 3]>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = parts(seen.unwrap_or(mixed(0.6, 0.6, 0.5)));
        let hue = self.colours.sliders[0].read(cx).value().end() / 360.;
        let gradient = |from: Hsla, to: Hsla| {
            div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
        };
        let full = |hue: f32| hsla(hue, 1.0, 0.5, 1.0);
        // A gradient has only two ends, so the colour circle and the lightness, which
        // passes through the colour, are made of several.
        let hues = (0..6).map(|i| gradient(full(i as f32 / 6.), full((i + 1) as f32 / 6.)));
        let saturations = [gradient(
            hsla(hue, 0.0, at.l, 1.0),
            hsla(hue, 1.0, at.l, 1.0),
        )];
        let middle = hsla(hue, at.s, 0.5, 1.0);
        let lightnesses = [
            gradient(hsla(hue, at.s, 0.0, 1.0), middle),
            gradient(middle, hsla(hue, at.s, 1.0, 1.0)),
        ];
        let tracks: [Vec<Div>; 3] = [hues.collect(), saturations.into(), lightnesses.into()];
        let titles = [t!("hue"), t!("saturation"), t!("brightness")];
        let sliders = titles
            .into_iter()
            .zip(tracks)
            .zip(&self.colours.sliders)
            .map(|((title, track), slider)| {
                let track = div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .h_2()
                    .flex()
                    .children(track);
                let control = div()
                    .relative()
                    .flex()
                    .items_center()
                    .h_6()
                    .child(track)
                    .child(
                        Slider::new(slider)
                            .flex_1()
                            .bg(cx.theme().transparent)
                            // The thumb takes this; the track behind shows.
                            .text_color(white())
                            .disabled(self.busy),
                    );
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_xs().child(title.into_owned()))
                    .child(div().px_2().child(control))
            });
        div().flex().flex_col().gap_1().children(sliders)
    }
}
