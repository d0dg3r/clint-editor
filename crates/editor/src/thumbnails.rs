//! Small pictures of sources, for the film strip. They are made apart from the editor, with
//! decoders of their own, so that the interface can have them made while it goes on working.

use crate::media::decoder::{Decoding, Devices};
use crate::media::video::Video;
use crate::render::Renderer;
use crate::{Borders, Picture, PictureError, Size, TitleCard};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub struct Thumbnails {
    renderer: Arc<Renderer>,
    videos: HashMap<PathBuf, Video>,
}

impl Thumbnails {
    pub(crate) fn new(renderer: Arc<Renderer>) -> Thumbnails {
        Thumbnails {
            renderer,
            videos: HashMap::new(),
        }
    }

    /// A title card as it looks in the film.
    pub fn title_card(&self, card: &TitleCard, size: Size) -> Result<Picture, PictureError> {
        let words = self.renderer.text(&card.text, card.style, size);
        let words = words.as_ref().map(|layer| (layer, 1.0));
        self.renderer
            .compose(
                card.background,
                None,
                Borders::Black,
                words.as_slice(),
                size,
            )
            .map_err(PictureError::Render)
    }

    /// The picture at a time from the start of the source, turned by so many quarters
    /// clockwise and fitted into `size` with black beside it.
    pub fn picture(
        &mut self,
        source: &Path,
        time: Duration,
        rotation: u8,
        size: Size,
    ) -> Result<Picture, PictureError> {
        let cannot = || PictureError::CannotDecode {
            path: source.to_owned(),
        };
        if !self.videos.contains_key(source) {
            // The CPU does: the graphics card is left to the preview.
            let video = Video::open(source, Decoding::CpuOnly, &mut Devices::default())
                .map_err(|_| cannot())?;
            self.videos.insert(source.to_owned(), video);
        }
        let video = self.videos.get_mut(source).expect("just opened");
        let frame = video
            .frame_at(time)
            .and_then(|frame| frame.into_renderable())
            .ok_or_else(cannot)?;
        let orientation = video.orientation().turned(rotation);
        // A photo needs no decoder to be kept, and its picture is large.
        if video.is_photo() {
            self.videos.remove(source);
        }
        self.renderer
            .compose(
                [0, 0, 0],
                Some((&frame, orientation)),
                Borders::Black,
                &[],
                size,
            )
            .map_err(PictureError::Render)
    }
}
