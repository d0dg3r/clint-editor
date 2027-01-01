//! How a photo moves while it is shown, chosen in the panel. What is chosen is played at
//! once.

use super::MainView;
use super::chooser;
use super::panel::Section;
use editor::{ClipId, Edit, Film, Movement, PlacedClip};
use gpui_kit::component::Disableable as _;
use gpui_kit::*;
use rust_i18n::t;

impl MainView {
    /// The choice of a photo's movement.
    pub(super) fn movement_section(&self, clip: &PlacedClip, cx: &mut Context<Self>) -> Section {
        let id = clip.id;
        let all = std::iter::once(None).chain(Movement::ALL.into_iter().map(Some));
        let choices = all.enumerate().map(|(i, movement)| {
            let name = match movement {
                None => t!("movement_none"),
                Some(Movement::ZoomIn) => t!("movement_zoom_in"),
                Some(Movement::ZoomOut) => t!("movement_zoom_out"),
                Some(Movement::Left) => t!("movement_left"),
                Some(Movement::Right) => t!("movement_right"),
            };
            let button = chooser(("movement", i), clip.movement == movement);
            // "Left" alone does not say whether the view or the photo goes there.
            let button = match movement {
                Some(Movement::Left) => button.tooltip(t!("movement_left_hint").into_owned()),
                Some(Movement::Right) => button.tooltip(t!("movement_right_hint").into_owned()),
                _ => button,
            };
            button
                .label(name.into_owned())
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_movement(id, movement, window, cx)
                }))
        });
        Section {
            title: t!("movement").into_owned(),
            body: div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(choices)
                .into_any_element(),
        }
    }

    fn choose_movement(
        &mut self,
        clip: ClipId,
        movement: Option<Movement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // While a part is chosen the photo stands still.
        self.end_cropping(window, cx);
        self.apply(Edit::SetMovement { clip, movement }, window, cx);
        let Some((start, end)) = self.layout.clip(clip).map(|c| (c.start, c.end())) else {
            return;
        };
        if movement.is_some() {
            // Up to the clip's last picture, so that the playhead stays on it.
            self.play_once(start, end - Film::frame_time(1), cx);
        }
    }
}
