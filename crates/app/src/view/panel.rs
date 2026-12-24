//! The settings panel on the right of the preview, only there while something is selected.
//! It has a heading and sections; `panel_contents` says which for each kind of selection.

use super::MainView;
use super::strip::{clip_name, seconds};
use editor::{ClipKind, Item};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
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
        let (title, sections) = self.panel_contents(self.selection?, window, cx)?;
        let close = Button::new("close-panel")
            .ghost()
            .label("✕")
            .tooltip(t!("close").into_owned())
            .on_click(cx.listener(|this, _, _, cx| this.select(None, cx)));
        let heading = div()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .pl_3()
            .child(div().flex_1().min_w_0().truncate().child(title))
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
                .child(div().text_sm().child(section.title))
                .child(section.body)
        });
        Some(
            div()
                .id("panel")
                .w(px(280.))
                .flex_none()
                .min_h_0()
                .overflow_y_scroll()
                .border_1()
                .border_color(line)
                .child(heading)
                .children(sections),
        )
    }

    /// The heading and the sections for a selection.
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
                let ClipKind::TitleCard(card) = &clip.kind else {
                    let title = clip_name(&clip);
                    let mut sections = vec![length];
                    let look = self.look_sections(&clip, window, cx);
                    sections.extend(look.map(|(title, body)| Section { title, body }));
                    return Some((title, sections));
                };
                let mut sections = self.title_card_sections(card, cx);
                sections.push(length);
                Some((t!("title_card").into_owned(), sections))
            }
            Item::Text(_) => {
                let text = self.selected_text()?.text.clone();
                Some((t!("text").into_owned(), self.text_sections(&text, cx)))
            }
        }
    }
}
