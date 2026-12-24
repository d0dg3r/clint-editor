//! Title cards in the window: adding one, and its settings in the panel.

use super::edit_menu::edit_menu;
use super::panel::Section;
use super::{MainView, lock};
use crate::messages;
use editor::{ClipId, ClipKind, Edit, PlacedClip, TextStyle, TitleCard};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use rust_i18n::t;

/// The colours offered for the background; a new card has the first.
const BACKGROUNDS: [[u8; 3]; 6] = [
    [0x1f, 0x5c, 0x63],
    [0x8a, 0x3b, 0x2e],
    [0x2f, 0x3e, 0x5c],
    [0x5b, 0x6b, 0x3a],
    [0xc7, 0x9a, 0x3b],
    [0x16, 0x1a, 0x1d],
];
/// What the background colour at this place is called.
fn colour_name(index: usize) -> String {
    let names = [
        t!("colour_teal"),
        t!("colour_red"),
        t!("colour_blue"),
        t!("colour_green"),
        t!("colour_yellow"),
        t!("colour_black"),
    ];
    names[index].clone().into_owned()
}

pub(super) fn style_name(style: TextStyle) -> String {
    match style {
        TextStyle::Plain => t!("style_plain"),
        TextStyle::Box => t!("style_box"),
        TextStyle::LowerThird => t!("style_lower_third"),
        TextStyle::Big => t!("style_big"),
    }
    .into_owned()
}

/// The controls of the panel that keep a state of their own.
pub struct TitleCardControls {
    text: Entity<TextareaState>,
    /// What the text field was last set to.
    shown: Option<(ClipId, String)>,
    /// Typing is under way, which is one undo step.
    adjusting: bool,
    _events: Subscription,
}

impl TitleCardControls {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let text = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6));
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
            adjusting: false,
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
                background: BACKGROUNDS[0],
            },
        };
        match self.edit(window, cx, |editor| editor.apply(edit)) {
            Some(Ok(Some(item))) => self.show_added(item, window, cx),
            Some(Err(error)) => self.message = Some(messages::edit(&error)),
            _ => {}
        }
    }

    fn selected_card(&self) -> Option<(&PlacedClip, &TitleCard)> {
        let Some(editor::Item::Clip(id)) = self.selection else {
            return None;
        };
        let clip = self.layout.clips.iter().find(|clip| clip.id == id)?;
        match &clip.kind {
            ClipKind::TitleCard(card) => Some((clip, card)),
            _ => None,
        }
    }

    /// Applies an edit that belongs to the typing under way.
    pub(super) fn adjust(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let result = {
            let mut editor = lock(&editor);
            editor.begin_step();
            editor.apply(edit)
        };
        self.title_card.adjusting = true;
        self.message = result.err().map(|error| messages::edit(&error));
        self.film_changed(window, cx);
        // What is being changed should be seen.
        self.show_selected_text(window, cx);
        self.show_selected_overlay(window, cx);
        if let Some((clip, _)) = self.selected_card() {
            let (start, end) = (clip.start, clip.start + clip.length);
            if self.playhead < start || self.playhead >= end {
                self.set_playhead(start, window, cx);
            }
        }
    }

    /// Ends the undo step of typing, if one is open.
    pub(super) fn end_adjusting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.title_card.adjusting)
            && let Some(editor) = self.editor.clone()
        {
            lock(&editor).end_step();
            self.film_changed(window, cx);
        }
    }

    fn change_card(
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
            let button = Button::new(("style", i)).label(style_name(style));
            let button = if card.style == style {
                button.primary()
            } else {
                button
            };
            button.on_click(cx.listener(move |this, _, window, cx| {
                this.click_card(window, cx, |card| card.style = style);
            }))
        });
        let styles = div().flex().flex_wrap().gap_2().children(styles);
        let line = cx.theme().border;
        let ring = cx.theme().primary;
        let swatches = BACKGROUNDS.into_iter().enumerate().map(|(i, colour)| {
            let [r, g, b] = colour;
            let fill = rgb(u32::from_be_bytes([0, r, g, b]));
            div()
                .id(("background", i))
                .size(px(32.))
                .rounded_md()
                .bg(fill)
                .border_3()
                .border_color(if card.background == colour {
                    ring
                } else {
                    line
                })
                .cursor_pointer()
                .tooltip(move |window, cx| Tooltip::new(colour_name(i)).build(window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.click_card(window, cx, |card| card.background = colour);
                }))
        });
        let swatches = div().flex().flex_wrap().gap_2().children(swatches);
        let section = |title: String, body: AnyElement| Section { title, body };
        vec![
            section(
                t!("text").into_owned(),
                Textarea::new(&self.title_card.text)
                    .context_menu(|menu, _, _| edit_menu(menu))
                    .into_any_element(),
            ),
            section(t!("style").into_owned(), styles.into_any_element()),
            section(t!("background").into_owned(), swatches.into_any_element()),
        ]
    }
}
