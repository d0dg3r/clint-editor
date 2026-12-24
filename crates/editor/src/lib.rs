//! The headless editor: the only way the interface changes or reads a film.

mod drivers;
mod export;
mod film;
mod media;
mod project;
mod render;

pub use export::{ExportError, ExportJob};
pub use film::{FRAME_RATE, Film, Pictures, SoundError, SoundMix};
pub use media::audio::{CHANNELS, SAMPLE_RATE};
pub use media::decoder::Decoding;
pub use media::libraries::{Library, ffmpeg_libraries};
pub use media::video::OpenError;
pub use project::{ClipId, Layout, PlacedClip};
pub use render::{Picture, RenderError, Size};

use film::Machine;
use media::decoder::Devices;
use media::video::Video;
use project::Project;
use render::Renderer;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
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
    machine: Arc<Machine>,
    /// Behind `picture_at`, with the decoders of the pictures shown last.
    pictures: Pictures,
}

impl Editor {
    pub fn new() -> Result<Editor, RenderError> {
        Editor::with_decoding(Decoding::default())
    }

    pub fn with_decoding(decoding: Decoding) -> Result<Editor, RenderError> {
        media::quiet_logging();
        let machine = Arc::new(Machine {
            renderer: Renderer::new()?,
            devices: Mutex::new(Devices::default()),
            decoding,
        });
        let nothing = Film {
            layout: Arc::default(),
            machine: machine.clone(),
        };
        let size = Size {
            width: 1,
            height: 1,
        };
        Ok(Editor {
            project: Project::default(),
            pictures: nothing.pictures(size),
            machine,
        })
    }

    /// Every change to the film goes through here.
    pub fn apply(&mut self, edit: Edit) -> Result<(), EditError> {
        match edit {
            Edit::AddVideo(path) => {
                let video = {
                    let mut devices = self
                        .machine
                        .devices
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    Video::open(&path, self.machine.decoding, &mut devices)
                }
                .map_err(|reason| EditError::CannotOpen {
                    path: path.clone(),
                    reason,
                })?;
                let clip = self.project.append_clip(path.clone(), video.length());
                self.pictures.set_film(self.film());
                self.pictures.keep(clip, path, video);
            }
        }
        Ok(())
    }

    pub fn layout(&self) -> Layout {
        self.project.layout()
    }

    /// The film as it is now, to play or export it.
    pub fn film(&self) -> Film {
        Film {
            layout: Arc::new(self.project.layout()),
            machine: self.machine.clone(),
        }
    }

    /// A job that writes the film as it is now into an MP4 file.
    pub fn export(&self, target: impl AsRef<Path>) -> ExportJob {
        ExportJob::new(self.film(), target.as_ref())
    }

    /// The picture of the film at a film time. Black where there is no clip.
    pub fn picture_at(&mut self, time: Duration, size: Size) -> Result<Picture, PictureError> {
        self.pictures.set_size(size);
        self.pictures.at(time)
    }
}
