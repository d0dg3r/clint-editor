//! A thin row above the main track with a button where two clips meet, which opens the
//! choice of the transition there. Above the clips, so that it covers no trim handle.

use super::Scale;
use crate::view::MainView;
use crate::view::transition::kind_name;
use editor::Item;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Selectable as _, Sizable as _};
use gpui_kit::*;
use rust_i18n::t;

const WIDTH: Pixels = px(22.);
const HEIGHT: Pixels = px(20.);

impl MainView {
    pub(super) fn seams(&self, scale: Scale, cx: &mut Context<Self>) -> Option<Div> {
        if self.layout.clips.len() < 2 {
            return None;
        }
        let buttons = self.layout.clips.windows(2).map(|pair| {
            let id = pair[0].id;
            let transition = pair[0].transition;
            let half = transition.map_or_else(Default::default, |t| t.length / 2);
            // The middle of the overlap, or the cut.
            let at = pair[1].start + half;
            let item = Item::Transition(id);
            let tooltip = match transition {
                Some(t) => format!("{}: {}", t!("transition"), kind_name(t.kind)),
                None => t!("transition").into_owned(),
            };
            let button = Button::new(("seam", id.number()))
                .xsmall()
                .w(WIDTH)
                .label(if transition.is_some() { "◆" } else { "+" })
                .tooltip(tooltip)
                .selected(self.selection == Some(item))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.select(Some(item), cx);
                }));
            let button = if transition.is_some() {
                button.primary()
            } else {
                button
            };
            div()
                .absolute()
                .top_0()
                .left(scale.x(at) - WIDTH / 2.)
                .child(button)
        });
        Some(div().relative().w_full().h(HEIGHT).children(buttons))
    }
}
