//! The headless editor: the only way the interface changes or reads a film.

mod drivers;
mod media;
mod project;
mod render;

pub use media::decoder::Decoding;
pub use media::libraries::{Library, ffmpeg_libraries};
pub use media::video::OpenError;
pub use project::{ClipId, Layout, PlacedClip};
pub use render::{Picture, RenderError, Size};

use media::decoder::Devices;
use media::video::Video;
use project::Project;
use render::Renderer;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

/// One change to the film.
#[derive(Debug, Clone)]
pub enum Edit {
    /// Puts a video at the end of the main track.
    AddVideo(PathBuf),
}

/// Why an edit was not carried out. The project is unchanged then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    CannotOpen { path: PathBuf, reason: OpenError },
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::CannotOpen { path, reason } => {
                write!(f, "cannot open {}: {reason:?}", path.display())
            }
        }
    }
}

impl std::error::Error for EditError {}

/// Why there is no picture for a film time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PictureError {
    /// Not a single picture of the file can be decoded.
    CannotDecode {
        path: PathBuf,
    },
    Render(RenderError),
}

impl std::fmt::Display for PictureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PictureError::CannotDecode { path } => {
                write!(f, "cannot decode {}", path.display())
            }
            PictureError::Render(error) => write!(f, "cannot compose the picture: {error:?}"),
        }
    }
}

impl std::error::Error for PictureError {}

/// A film being edited.
pub struct Editor {
    project: Project,
    videos: HashMap<PathBuf, Video>,
    decoding: Decoding,
    devices: Devices,
    renderer: Renderer,
}

impl Editor {
    pub fn new() -> Result<Editor, RenderError> {
        Editor::with_decoding(Decoding::default())
    }

    pub fn with_decoding(decoding: Decoding) -> Result<Editor, RenderError> {
        media::quiet_logging();
        Ok(Editor {
            project: Project::default(),
            videos: HashMap::new(),
            decoding,
            devices: Devices::default(),
            renderer: Renderer::new()?,
        })
    }

    /// Every change to the film goes through here.
    pub fn apply(&mut self, edit: Edit) -> Result<(), EditError> {
        match edit {
            Edit::AddVideo(path) => {
                let video =
                    Video::open(&path, self.decoding, &mut self.devices).map_err(|reason| {
                        EditError::CannotOpen {
                            path: path.clone(),
                            reason,
                        }
                    })?;
                self.project.append_clip(path.clone(), video.length());
                self.videos.insert(path, video);
            }
        }
        Ok(())
    }

    pub fn layout(&self) -> Layout {
        self.project.layout()
    }

    /// The picture of the film at a film time. Black where there is no clip.
    pub fn picture_at(&mut self, time: Duration, size: Size) -> Result<Picture, PictureError> {
        let layout = self.project.layout();
        let clip = layout
            .clips
            .iter()
            .find(|clip| time >= clip.start && time < clip.start + clip.length);
        let mut hardware_decoder = None;
        let source = match clip {
            Some(clip) => {
                let video = self.videos.get_mut(&clip.source).expect("opened on import");
                let frame = video
                    .frame_at(time - clip.start)
                    .and_then(|frame| frame.into_renderable())
                    .ok_or_else(|| PictureError::CannotDecode {
                        path: clip.source.clone(),
                    })?;
                hardware_decoder = video.hardware();
                Some((frame, video.orientation()))
            }
            None => None,
        };
        let source = source
            .as_ref()
            .map(|(frame, orientation)| (frame, *orientation));
        let picture = self
            .renderer
            .compose(source, size)
            .map_err(PictureError::Render)?;
        Ok(Picture {
            hardware_decoder,
            ..picture
        })
    }
}
