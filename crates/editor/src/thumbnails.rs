//! Small pictures of sources, for the film strip. They are made apart from the editor, with
//! decoders of their own, so that the interface can have them made while it goes on working.

use crate::look::Look;
use crate::media::decoder::{Decoding, Devices};
use crate::media::video::Video;
use crate::render::{ClipPicture, Renderer, Source};
use crate::text::Setting;
use crate::{Borders, Film, Picture, PictureError, ShownPart, Size, TitleCard};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How many videos stay open.
const KEPT: usize = 2;

pub struct Thumbnails {
    renderer: Arc<Renderer>,
    /// The videos asked for last, the latest at the end.
    videos: Vec<(PathBuf, Video)>,
}

impl Thumbnails {
    pub(crate) fn new(renderer: Arc<Renderer>) -> Thumbnails {
        Thumbnails {
            renderer,
            videos: Vec::new(),
        }
    }

    /// A title card as it looks in the film.
    pub fn title_card(&self, card: &TitleCard, size: Size) -> Result<Picture, PictureError> {
        let setting = Setting {
            words: &card.text,
            style: card.style,
            position: None,
            scale: 1.0,
            colours: card.colours,
            font: card.font,
        };
        let words = self.renderer.text(&setting, size);
        let picture = ClipPicture {
            background: card.background,
            source: None,
            words: words.as_ref(),
        };
        self.renderer
            .compose(picture, &[], &[], size)
            .map_err(PictureError::Render)
    }

    /// The part `shown` of the picture at a time from the start of the source, turned by so
    /// many quarters clockwise, fitted into `size` with black beside it and looking like `look`.
    pub fn picture(
        &mut self,
        source: &Path,
        time: Duration,
        rotation: u8,
        shown: ShownPart,
        look: Look,
        size: Size,
    ) -> Result<Picture, PictureError> {
        let mut pictures = self.pictures(source, time, rotation, shown, &[look], size)?;
        Ok(pictures.pop().expect("one for each look"))
    }

    /// The same picture with each of several looks, decoded only once: to choose from.
    pub fn pictures(
        &mut self,
        source: &Path,
        time: Duration,
        rotation: u8,
        shown: ShownPart,
        looks: &[Look],
        size: Size,
    ) -> Result<Vec<Picture>, PictureError> {
        let cannot = || PictureError::CannotDecode {
            path: source.to_owned(),
        };
        let mut video = match self.videos.iter().position(|(path, _)| path == source) {
            Some(index) => self.videos.remove(index).1,
            None => {
                // The CPU does: the graphics card is left to the preview.
                Video::open(source, Decoding::CpuOnly, &mut Devices::default())
                    .map_err(|_| cannot())?
            }
        };
        let frame = video
            .frame_at(time)
            .and_then(|frame| frame.into_renderable())
            .ok_or_else(cannot)?;
        let orientation = video.orientation().turned(rotation);
        // A decoder costs much memory and keeps its file open, so only a few stay. A photo
        // needs none, and one that could not be read is opened anew.
        if !video.is_photo() && !video.failed() {
            if self.videos.len() >= KEPT {
                self.videos.remove(0);
            }
            self.videos.push((source.to_owned(), video));
        }
        let number = Film::frame_of(time);
        looks
            .iter()
            .map(|&look| {
                let source = Source {
                    frame: &frame,
                    orientation,
                    part: shown.turned(rotation),
                    moving: false,
                    uploaded: None,
                    borders: Borders::Black,
                    look,
                    number,
                };
                let picture = ClipPicture {
                    background: [0, 0, 0],
                    source: Some(source),
                    words: None,
                };
                self.renderer
                    .compose(picture, &[], &[], size)
                    .map_err(PictureError::Render)
            })
            .collect()
    }
}
