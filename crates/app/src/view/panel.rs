//! The settings panel on the right of the preview, only there while something is selected.
//! It has a heading and sections; `panel_contents` says which for each kind of selection.

use super::MainView;
use super::strip::{clip_name, seconds};
use crate::messages::file_name;
use editor::{ClipKind, Item};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName};
use gpui_kit::*;
use rust_i18n::t;

/// One titled block of settings.
pub(super) struct Section {
    pub(super) title: String,
    pub(super) body: AnyElement,
}

impl MainView {
    pub(super) fn panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.sync_colours(window, cx);
        let (title, sections) = match self.selection.single() {
            Some(item) => self.panel_contents(item, window, cx)?,
            None if self.selection.is_empty() => return None,
            None => self.several_contents(cx),
        };
        let close = Button::new("close-panel")
            .ghost()
            .icon(IconName::Close)
            .tooltip(t!("close_keys").into_owned())
            .on_click(cx.listener(|this, _, _, cx| this.select(None, cx)));
        let heading = div()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .pl_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(close);
        let line = cx.theme().border;
        let sections = sections.into_iter().map(|section| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .border_t_1()
                .border_color(line)
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(section.title),
                )
                .child(section.body)
        });
        // Each selection has its own place to scroll to, so that it starts at its heading.
        let shown = SharedString::from(format!("panel {:?}", self.selection.single()));
        Some(
            div()
                .id(shown)
                .w(px(280.))
                .flex_none()
                .min_h_0()
                .overflow_y_scroll()
                .rounded_lg()
                .border_1()
                .border_color(line)
                .child(heading)
                .children(sections),
        )
    }

    /// The same for several things: only what applies to all of them.
    fn several_contents(&self, cx: &mut Context<Self>) -> (String, Vec<Section>) {
        let title = t!("selected_count", count = self.selection.items().len()).into_owned();
        let delete = Button::new("delete-selected")
            .label(t!("delete").into_owned())
            .disabled(self.busy)
            .on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx)));
        let section = Section {
            title: t!("all_selected").into_owned(),
            body: div().child(delete).into_any_element(),
        };
        (title, vec![section])
    }

    /// The heading and the sections for one thing.
    fn panel_contents(
        &mut self,
        selection: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(String, Vec<Section>)> {
        match selection {
            Item::Clip(id) => {
                let clip = self.layout.clips.iter().find(|clip| clip.id == id)?.clone();
                let length = Section {
                    title: t!("length").into_owned(),
                    body: div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(seconds(clip.length))
                        .children(match clip.kind {
                            ClipKind::Video { .. } => None,
                            ClipKind::Photo { .. } | ClipKind::TitleCard(_) => {
                                Some(Slider::new(&self.length_slider.state).disabled(self.busy))
                            }
                        })
                        .into_any_element(),
                };
                if let ClipKind::TitleCard(card) = &clip.kind {
                    let mut sections = self.title_card_sections(card, cx);
                    sections.push(length);
                    return Some((t!("title_card").into_owned(), sections));
                }
                let title = clip_name(&clip);
                let mut sections = vec![length];
                sections.extend(self.framing_sections(&clip, cx));
                if matches!(clip.kind, ClipKind::Photo { .. }) {
                    sections.push(self.movement_section(&clip, cx));
                }
                if matches!(clip.kind, ClipKind::Video { .. }) {
                    sections.push(self.speed_section(&clip, cx));
                    if let Some(source) = clip.source() {
                        let item = Item::Clip(clip.id);
                        sections.extend(self.level_sections(item, source, clip.levels, cx));
                    }
                    sections.extend(self.clip_speech_section(&clip, cx));
                }
                let look = self.look_sections(&clip, window, cx);
                sections.extend(look.map(|(title, body)| Section { title, body }));
                Some((title, sections))
            }
            Item::Sound(id) => {
                let sound = self.layout.sound(id)?;
                let length = Section {
                    title: t!("length").into_owned(),
                    body: div().child(seconds(sound.length)).into_any_element(),
                };
                let mut sections = vec![length, self.pin_section(sound, cx)];
                if sound.comment {
                    sections.push(self.recognise_section(sound, cx));
                }
                let item = Item::Sound(sound.id);
                sections.extend(self.level_sections(item, &sound.source, sound.levels, cx));
                Some((file_name(&sound.source), sections))
            }
            Item::Transition(clip) => Some((
                t!("transition").into_owned(),
                self.transition_sections(clip, cx),
            )),
            Item::Overlay(_) => {
                let overlay = self.selected_overlay()?.clone();
                let title = file_name(&overlay.source);
                Some((title, self.overlay_sections(&overlay, cx)))
            }
            Item::Text(_) => {
                let text = self.selected_text()?.text.clone();
                Some((t!("text").into_owned(), self.text_sections(&text, cx)))
            }
        }
    }
}
