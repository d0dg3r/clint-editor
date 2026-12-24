//! The headless editor: the only way the interface changes or reads a film.

mod drivers;
mod files;
mod media;
mod project;
mod project_file;
mod render;
mod saver;

pub use files::ProjectError;
pub use media::decoder::Decoding;
pub use media::libraries::{Library, ffmpeg_libraries};
pub use media::video::OpenError;
pub use project::{ClipId, Layout, PlacedClip};
pub use render::{Picture, RenderError, Size};
pub use saver::{SaveState, SaveStatus};

use media::decoder::Devices;
use media::video::Video;
use project::Project;
use render::Renderer;
use saver::Saver;
use std::collections::HashMap;
use std::path::{Path, PathBuf, absolute};
use std::time::Duration;

/// One change to the film.
#[derive(Debug, Clone)]
pub enum Edit {
    /// Puts a video at the end of the main track.
    AddVideo(PathBuf),
    /// Says where a missing original is now. Other missing originals from the same folder
    /// that lie next to it there are found along the way.
    Relocate { from: PathBuf, to: PathBuf },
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
    /// The original is not where the project says, see `Editor::missing`.
    Missing {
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
            PictureError::Missing { path } => write!(f, "{} is missing", path.display()),
            PictureError::Render(error) => write!(f, "cannot compose the picture: {error:?}"),
        }
    }
}

impl std::error::Error for PictureError {}

/// A film being edited.
pub struct Editor {
    project: Project,
    /// Where the project is saved, if anywhere.
    file: Option<PathBuf>,
    /// The app's data folder, once `resume` has named it.
    data_folder: Option<PathBuf>,
    saver: Saver,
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
            file: None,
            data_folder: None,
            saver: Saver::new(),
            videos: HashMap::new(),
            decoding,
            devices: Devices::default(),
            renderer: Renderer::new()?,
        })
    }

    /// Every change to the film goes through here, and is saved.
    pub fn apply(&mut self, edit: Edit) -> Result<(), EditError> {
        match edit {
            Edit::AddVideo(path) => {
                let path = absolute(&path).unwrap_or(path);
                let video = self.open_video(&path)?;
                self.project.append_clip(path.clone(), video.length());
                self.videos.insert(path, video);
            }
            Edit::Relocate { from, to } => self.relocate(&from, &to)?,
        }
        self.changed();
        Ok(())
    }

    /// How saving goes. The handle stays valid and needs no access to the editor.
    pub fn save_status(&self) -> SaveStatus {
        self.saver.status()
    }

    fn open_video(&mut self, path: &Path) -> Result<Video, EditError> {
        Video::open(path, self.decoding, &mut self.devices).map_err(|reason| {
            EditError::CannotOpen {
                path: path.to_owned(),
                reason,
            }
        })
    }

    fn relocate(&mut self, from: &Path, to: &Path) -> Result<(), EditError> {
        let to = absolute(to).unwrap_or_else(|_| to.to_owned());
        let video = self.open_video(&to)?;
        let others = self.missing();
        self.project.relocate(from, &to);
        self.videos.insert(to.clone(), video);
        // A moved folder takes all its files along.
        let (Some(old), Some(new)) = (from.parent(), to.parent()) else {
            return Ok(());
        };
        for other in others {
            if other != from
                && other.parent() == Some(old)
                && let Some(name) = other.file_name()
            {
                let found = new.join(name);
                if let Ok(video) = self.open_video(&found) {
                    self.project.relocate(&other, &found);
                    self.videos.insert(found, video);
                }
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
                let video =
                    self.videos
                        .get_mut(&clip.source)
                        .ok_or_else(|| PictureError::Missing {
                            path: clip.source.clone(),
                        })?;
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
