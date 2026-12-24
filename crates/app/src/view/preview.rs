//! The large picture of the film. The pictures come from the player, see `playback.rs`.

use editor::Picture;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use rust_i18n::t;
use std::sync::{Arc, OnceLock};

const LOCKUP_DARK: &[u8] = include_bytes!("../../../../assets/logo/lockup-dark.png");
const LOCKUP_LIGHT: &[u8] = include_bytes!("../../../../assets/logo/lockup-light.png");

fn brand_lockup(dark: bool) -> Arc<Image> {
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    let slot = if dark { &DARK } else { &LIGHT };
    let bytes = if dark { LOCKUP_DARK } else { LOCKUP_LIGHT };
    slot.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())))
        .clone()
}

#[derive(Default)]
pub struct Preview {
    picture: Option<Arc<RenderImage>>,
    /// Why there is no picture at the playhead.
    pub error: Option<String>,
}

impl Preview {
    pub fn element(&self, empty_film: bool, cx: &App) -> Div {
        let area = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(cx.theme().muted);
        match &self.picture {
            Some(picture) => area.child(
                img(picture.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            ),
            // A film with a missing file is not an empty one.
            None if !empty_film => area,
            None => {
                let lockup = brand_lockup(cx.theme().is_dark());
                area.flex_col()
                    .gap_4()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        img(lockup)
                            .w(px(220.))
                            .h(px(73.))
                            .object_fit(ObjectFit::Contain)
                            .opacity(0.9),
                    )
                    .child(t!("empty_preview").into_owned())
            }
        }
    }

    pub fn show(&mut self, picture: Option<Picture>, window: &mut Window) {
        let next = picture.and_then(render_image);
        // GPUI keeps every picture it has shown until it is dropped explicitly.
        if let Some(old) = std::mem::replace(&mut self.picture, next)
            && let Err(error) = window.drop_image(old)
        {
            eprintln!("cannot release a preview picture: {error}");
        }
    }
}

/// GPUI takes the bytes in the order the editor delivers them: blue, green, red.
pub fn render_image(picture: Picture) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(picture.size.width, picture.size.height, picture.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}
