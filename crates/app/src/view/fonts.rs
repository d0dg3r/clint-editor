//! The fonts of texts and title cards in the panel, each name written in its own font by
//! the editor, from the same files the film is drawn with.

use super::{MainView, chooser};
use editor::{FontSamples, TextFont};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use rust_i18n::t;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// How tall a name is shown.
const HEIGHT: f32 = 22.;
/// Names are drawn larger than shown, so that they stay sharp on dense screens.
const SHARPNESS: u32 = 2;

/// A name as a picture; `None` if there is nothing to set.
type Name = Option<Arc<RenderImage>>;

/// The names as pictures, made when first shown: one for each font and colour of letters.
#[derive(Default)]
pub struct FontControls {
    samples: RefCell<FontSamples>,
    names: RefCell<HashMap<(TextFont, [u8; 3]), Name>>,
}

fn name(font: TextFont) -> String {
    match font {
        TextFont::Neutral => t!("font_neutral"),
        TextFont::Serif => t!("font_serif"),
        TextFont::Handwriting => t!("font_handwriting"),
        TextFont::Display => t!("font_display"),
        TextFont::Rounded => t!("font_rounded"),
        TextFont::Typewriter => t!("font_typewriter"),
    }
    .into_owned()
}

/// The size on the screen of so many pixels of a name.
fn shown(pixels: DevicePixels) -> Pixels {
    px(i32::from(pixels) as f32 / SHARPNESS as f32)
}

impl FontControls {
    fn name_picture(&self, font: TextFont, colour: [u8; 3]) -> Name {
        let mut names = self.names.borrow_mut();
        let picture = names.entry((font, colour)).or_insert_with(|| {
            let height = HEIGHT as u32 * SHARPNESS;
            let sample = self
                .samples
                .borrow_mut()
                .sample(font, &name(font), height)?;
            let [r, g, b] = colour;
            // GPUI takes blue, green, red.
            let bytes = sample.cover.iter().flat_map(|&a| [b, g, r, a]).collect();
            let buffer = image::RgbaImage::from_raw(sample.width, sample.height, bytes)?;
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
        });
        picture.clone()
    }
}

impl MainView {
    /// A button for each font; `chosen` is the one of what is selected.
    pub(super) fn font_choice(&self, chosen: TextFont, cx: &mut Context<Self>) -> AnyElement {
        let buttons = TextFont::ALL.into_iter().enumerate().map(|(i, font)| {
            let colour = if font == chosen {
                cx.theme().primary_foreground
            } else {
                cx.theme().foreground
            };
            let colour = Rgba::from(colour);
            let colour = [colour.r, colour.g, colour.b].map(|part| (part * 255.0).round() as u8);
            let picture = self.fonts.name_picture(font, colour);
            let width = picture.as_ref().map_or(px(0.), |p| shown(p.size(0).width));
            let written = picture.map(|picture| {
                let height = shown(picture.size(0).height);
                img(picture).w(width).h(height)
            });
            let button = chooser(("font", i), font == chosen)
                .w_full()
                .children(written)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.end_adjusting(window, cx);
                    if this.selected_text().is_some() {
                        this.change_text(window, cx, |text| text.font = font);
                    } else {
                        this.change_card(window, cx, |card| card.font = font);
                    }
                    this.end_adjusting(window, cx);
                }));
            // Its width is given, as the chosen button would be narrower and the rows would
            // move with the choice.
            div()
                .id(("font-name", i))
                .w(width + px(26.))
                .child(button)
                .tooltip(move |window, cx| Tooltip::new(name(font)).build(window, cx))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(buttons)
            .into_any_element()
    }
}
