//! The control that runs recognition again on the selected comment sound.

use super::MainView;
use super::panel::Section;
use editor::PlacedSound;
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;

impl MainView {
    pub(super) fn recognise_section(&self, sound: &PlacedSound, cx: &mut Context<Self>) -> Section {
        let id = sound.id;
        let button = Button::new("recognise-again")
            .label(t!("recognise_again").into_owned())
            .disabled(self.busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.recognise_again(id, window, cx);
            }));
        let body = div().flex().flex_col().gap_2().child(button).child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(t!("recognise_again_hint").into_owned()),
        );
        Section {
            title: t!("text").into_owned(),
            body: body.into_any_element(),
        }
    }

    fn recognise_again(
        &mut self,
        sound: editor::SoundId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.perform(
            async move { Ok(Some(super::Action::RecogniseComment { sound })) },
            window,
            cx,
        );
    }
}
