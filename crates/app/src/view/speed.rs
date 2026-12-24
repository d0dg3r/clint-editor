//! How fast the selected video plays, chosen in the panel.

use super::MainView;
use super::chooser;
use super::panel::Section;
use editor::{Edit, PlacedClip, Speed};
use gpui_kit::*;
use rust_i18n::t;

impl MainView {
    pub(super) fn speed_section(&self, clip: &PlacedClip, cx: &mut Context<Self>) -> Section {
        let id = clip.id;
        let choices = Speed::ALL.map(|speed| {
            let (name, label) = match speed {
                Speed::Half => ("speed-half", "½×"),
                Speed::Normal => ("speed-normal", "1×"),
                Speed::OneAndHalf => ("speed-one-and-half", "1½×"),
                Speed::Double => ("speed-double", "2×"),
                Speed::Quadruple => ("speed-quadruple", "4×"),
            };
            chooser(name, clip.speed == speed)
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.apply(Edit::SetSpeed { clip: id, speed }, window, cx)
                }))
        });
        Section {
            title: t!("speed").into_owned(),
            body: div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(choices)
                .into_any_element(),
        }
    }
}
