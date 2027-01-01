//! The film's aspect ratio, chosen below the preview, and how the selected clip is placed in
//! the picture: rotation and what fills its empty borders.

use super::MainView;
use super::chooser;
use super::panel::Section;
use editor::{AspectRatio, Borders, Edit, PlacedClip};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;

/// An aspect ratio as it is written, such as "16:9".
fn ratio_name(ratio: AspectRatio) -> String {
    let (width, height) = ratio.parts();
    format!("{width}:{height}")
}

impl MainView {
    /// The button that shows the film's aspect ratio and offers the others.
    pub(super) fn aspect_picker(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = self.layout.aspect_ratio;
        let view = cx.entity();
        Button::new("aspect-ratio")
            .ghost()
            .label(ratio_name(chosen))
            .dropdown_caret(true)
            .tooltip(t!("aspect_ratio").into_owned())
            .disabled(self.busy || self.editor.is_none())
            .dropdown_menu(move |menu, window, _| {
                AspectRatio::ALL.into_iter().fold(menu, |menu, ratio| {
                    let choose = window.listener_for(&view, move |this, _, window, cx| {
                        this.apply(Edit::SetAspectRatio(ratio), window, cx)
                    });
                    let item = PopupMenuItem::new(ratio_name(ratio))
                        .checked(ratio == chosen)
                        .on_click(choose);
                    menu.item(item)
                })
            })
    }

    /// The settings of how a video or photo sits in the picture.
    pub(super) fn framing_sections(
        &self,
        clip: &PlacedClip,
        cx: &mut Context<Self>,
    ) -> Vec<Section> {
        if clip.source().is_none() {
            return Vec::new();
        }
        let id = clip.id;
        let rotate = Button::new("rotate")
            .icon(IconName::RotateCw)
            .label(t!("rotate").into_owned())
            .tooltip(t!("rotate_hint").into_owned())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.apply(Edit::Rotate { clip: id }, window, cx)
            }));
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(rotate)
            .children(self.crop_buttons(clip, cx));
        let mut sections = vec![Section {
            title: t!("picture").into_owned(),
            body: buttons.into_any_element(),
        }];
        let in_film = self.layout.has_borders(id);
        // The vertical export has borders of its own, and applies the same setting.
        if in_film || self.layout.has_borders_in(id, AspectRatio::Tall) {
            let choices = Borders::ALL.map(|borders| {
                let (name, label) = match borders {
                    Borders::Blur => ("borders-blur", t!("borders_blur")),
                    Borders::Crop => ("borders-crop", t!("borders_crop")),
                    Borders::Black => ("borders-black", t!("borders_black")),
                };
                chooser(name, clip.borders == borders)
                    .label(label.into_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply(Edit::SetBorders { clip: id, borders }, window, cx)
                    }))
            });
            sections.push(Section {
                title: t!("empty_borders").into_owned(),
                body: div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().flex().flex_wrap().gap_2().children(choices))
                    .children((!in_film).then(|| {
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("borders_vertical_only").into_owned())
                    }))
                    .into_any_element(),
            });
        }
        sections
    }
}
