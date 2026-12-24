//! The large picture of the film at the playhead. It is composed in the background; while
//! one is being made, only the latest wish for another is kept.

use super::{MainView, lock};
use crate::messages;
use editor::{Picture, Size};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use rust_i18n::t;
use std::sync::Arc;
use std::time::Duration;

/// The size the preview is composed in.
const PREVIEW: Size = Size {
    width: 1920,
    height: 1080,
};

#[derive(Default)]
pub struct Preview {
    picture: Option<Arc<RenderImage>>,
    wanted: bool,
    working: bool,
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
            None => area
                .text_color(cx.theme().muted_foreground)
                .child(t!("empty_preview").into_owned()),
        }
    }

    fn show(&mut self, picture: Option<Picture>, window: &mut Window) {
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

impl MainView {
    /// Shows the picture at the playhead as soon as it is composed.
    pub(super) fn request_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout.clips.is_empty() {
            self.preview.wanted = false;
            self.preview.error = None;
            self.preview.show(None, window);
            return;
        }
        self.preview.wanted = true;
        self.compose_preview(window, cx);
    }

    fn compose_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        if self.preview.working || !self.preview.wanted {
            return;
        }
        self.preview.wanted = false;
        self.preview.working = true;
        // At the very end the last picture stays.
        let last = self.layout.length.saturating_sub(Duration::from_millis(33));
        let time = self.playhead.min(last);
        let task = cx.background_executor().spawn(async move {
            lock(&editor)
                .picture_at(time, PREVIEW)
                .map_err(|error| messages::picture(&error))
        });
        cx.spawn_in(window, async move |this, cx| {
            let picture = task.await;
            this.update_in(cx, |this, window, cx| {
                this.preview.working = false;
                // The film may have become empty in the meantime.
                if !this.layout.clips.is_empty() {
                    match picture {
                        Ok(picture) => {
                            this.preview.error = None;
                            this.preview.show(Some(picture), window);
                        }
                        Err(message) => {
                            this.preview.show(None, window);
                            this.preview.error = Some(message);
                        }
                    }
                }
                this.compose_preview(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
