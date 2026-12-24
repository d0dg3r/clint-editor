//! The switch in the panel that pins the selected sound to the clip it starts over.

use super::MainView;
use super::panel::Section;
use editor::{Edit, PlacedSound};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;

impl MainView {
    pub(super) fn pin_section(&self, sound: &PlacedSound, cx: &mut Context<Self>) -> Section {
        let id = sound.id;
        let pinned = sound.clip.is_some();
        // Past the end of the film there is no clip it could be pinned to.
        let no_clip = !pinned && sound.start >= self.layout.length;
        let hint = if no_clip {
            t!("pin_past_end")
        } else {
            t!("pin_hint")
        };
        let switch = Switch::new("pin-sound")
            .label(t!("pin_to_clip").into_owned())
            .checked(pinned)
            .disabled(self.busy || no_clip)
            .on_click(cx.listener(move |this, &pinned, window, cx| {
                this.apply(Edit::PinSound { sound: id, pinned }, window, cx);
            }));
        let body = div().flex().flex_col().gap_2().child(switch).child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(hint.into_owned()),
        );
        Section {
            title: t!("clip_binding").into_owned(),
            body: body.into_any_element(),
        }
    }
}

/// The mark of a pinned sound in its lane: a small drawn pin.
pub(super) fn pin_mark(color: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .flex_none()
        .child(div().size(px(7.)).rounded_full().bg(color))
        .child(div().w(px(2.)).h(px(5.)).bg(color))
}
