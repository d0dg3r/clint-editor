//! Title cards in the window: adding one, and its settings in the panel.

use super::MainView;
use super::chooser;
use super::colours::{CARDS, Part};
use super::edit_menu::edit_menu;
use super::panel::Section;
use super::text::animation_name;
use super::transition::AROUND;
use crate::messages::{self, style_name};
use editor::{Animation, ClipId, ClipKind, Edit, PlacedClip, TextStyle, TitleCard};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::*;
use rust_i18n::t;

/// The controls of the panel that keep a state of their own.
pub struct TitleCardControls {
    text: Entity<TextareaState>,
    /// What the text field was last set to.
    shown: Option<(ClipId, String)>,
    _events: Subscription,
}

impl TitleCardControls {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let text = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6));
        // Its cursor also moves while the film plays and the interface is kept as drawn.
        cx.observe(&text, |_, _, cx| cx.notify()).detach();
        let events = cx.subscribe_in(&text, window, |this, text, event, window, cx| match event {
            InputEvent::Change => {
                let text = text.read(cx).value().to_string();
                this.change_card(window, cx, |card| card.text = text);
            }
            InputEvent::Blur => this.end_adjusting(window, cx),
            _ => {}
        });
        Self {
            text,
            shown: None,
            _events: events,
        }
    }
}

impl MainView {
    /// Puts a new title card behind the clip at the playhead and selects it.
    pub(super) fn add_title_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edit = Edit::InsertTitleCard {
            playhead: self.playhead,
            card: TitleCard {
                text: t!("new_title").into_owned(),
                style: TextStyle::Plain,
                background: CARDS[0],
                colours: Default::default(),
                font: Default::default(),
                animation: Default::default(),
            },
        };
        match self.edit(window, cx, |editor| editor.apply(edit)) {
            Some(Ok(Some(item))) => self.show_added(item, window, cx),
            Some(Err(error)) => self.message = Some(messages::edit(&error)),
            _ => {}
        }
    }

    pub(super) fn selected_card(&self) -> Option<(&PlacedClip, &TitleCard)> {
        let Some(editor::Item::Clip(id)) = self.selection.single() else {
            return None;
        };
        let clip = self.layout.clips.iter().find(|clip| clip.id == id)?;
        match &clip.kind {
            ClipKind::TitleCard(card) => Some((clip, card)),
            _ => None,
        }
    }

    pub(super) fn change_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TitleCard),
    ) {
        if let Some((clip, card)) = self.selected_card() {
            let (clip, mut changed) = (clip.id, card.clone());
            change(&mut changed);
            if Some(&changed) != self.selected_card().map(|(_, card)| card) {
                let edit = Edit::SetTitleCard {
                    clip,
                    card: changed,
                };
                self.adjust(edit, window, cx);
            }
        }
    }

    /// A change by one click: a step of its own.
    fn click_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TitleCard),
    ) {
        self.end_adjusting(window, cx);
        self.change_card(window, cx, change);
        self.end_adjusting(window, cx);
    }

    /// Plays how the words of the selected card appear, from shortly before it to shortly
    /// after.
    fn play_card_animation(&mut self, cx: &mut Context<Self>) {
        let Some((start, appeared)) = self
            .selected_card()
            .filter(|(_, card)| card.animation != Animation::None)
            .map(|(clip, card)| (clip.start, card.appeared(clip.length)))
        else {
            return;
        };
        let from = start.saturating_sub(AROUND);
        self.play_once(from, start + appeared + AROUND, cx);
    }

    /// Brings the text field up to date with the selected card. Call before each drawing of
    /// the panel.
    pub(super) fn sync_title_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self
            .selected_card()
            .map(|(clip, card)| (clip.id, card.text.clone()));
        if now == self.title_card.shown {
            return;
        }
        if let Some((_, text)) = &now {
            self.title_card.text.update(cx, |state, cx| {
                // Setting what is there already would move the cursor.
                if state.value() != text.as_str() {
                    state.set_value(text.clone(), window, cx);
                }
            });
        }
        self.title_card.shown = now;
    }

    /// The panel's sections for a title card.
    pub(super) fn title_card_sections(
        &self,
        card: &TitleCard,
        cx: &mut Context<Self>,
    ) -> Vec<Section> {
        let styles = TextStyle::ALL.into_iter().enumerate().map(|(i, style)| {
            let button = chooser(("style", i), card.style == style).label(style_name(style));
            button.on_click(cx.listener(move |this, _, window, cx| {
                this.click_card(window, cx, |card| card.restyle(style));
            }))
        });
        let styles = div().flex().flex_wrap().gap_2().children(styles);
        let animations = Animation::ALL
            .into_iter()
            .enumerate()
            .map(|(i, animation)| {
                chooser(("card-animation", i), card.animation == animation)
                    .label(animation_name(animation))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.click_card(window, cx, |card| card.animation = animation);
                        this.play_card_animation(cx);
                    }))
            });
        let animations = div().flex().flex_wrap().gap_2().children(animations);
        let section = |title: String, body: AnyElement| Section { title, body };
        vec![
            section(
                t!("text").into_owned(),
                Textarea::new(&self.title_card.text)
                    .context_menu(|menu, _, _| edit_menu(menu))
                    .into_any_element(),
            ),
            section(t!("style").into_owned(), styles.into_any_element()),
            section(t!("font").into_owned(), self.font_choice(card.font, cx)),
            section(t!("animation").into_owned(), animations.into_any_element()),
            section(
                t!("text_colour").into_owned(),
                self.colour_choice(Part::Words, cx),
            ),
            section(
                t!("text_background").into_owned(),
                self.colour_choice(Part::Behind, cx),
            ),
            section(
                t!("background").into_owned(),
                self.colour_choice(Part::Card, cx),
            ),
        ]
    }
}
