//! The headless editor: the only way the interface changes or reads a film.

mod drivers;
mod history;
mod media;
mod project;
mod render;
mod thumbnails;

pub use media::decoder::Decoding;
pub use media::libraries::{Library, ffmpeg_libraries};
pub use media::video::OpenError;
pub use project::{ClipId, Item, Layout, PlacedClip};
pub use render::{Picture, RenderError, Size};
pub use thumbnails::Thumbnails;

use history::History;
use media::decoder::Devices;
use media::video::Video;
use project::Project;
use render::Renderer;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// One change to the film.
#[derive(Debug, Clone)]
pub enum Edit {
    /// Puts a video at the end of the main track.
    AddVideo(PathBuf),
    /// Puts a video behind the clip shown at the playhead.
    InsertVideo { path: PathBuf, playhead: Duration },
    /// Removes something from the film. Clips behind a deleted clip close up.
    Delete(Item),
    /// Gives a clip another place on the main track: the index it has afterwards.
    MoveClip { clip: ClipId, to: usize },
}

/// Why an edit was not carried out. The project is unchanged then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    CannotOpen {
        path: PathBuf,
        reason: OpenError,
    },
    /// What the edit was to change is not in the film any more.
    Gone,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::CannotOpen { path, reason } => {
                write!(f, "cannot open {}: {reason:?}", path.display())
            }
            EditError::Gone => write!(f, "no longer part of the film"),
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
    history: History,
    videos: HashMap<PathBuf, Video>,
    decoding: Decoding,
    devices: Devices,
    renderer: Arc<Renderer>,
}

impl Editor {
    pub fn new() -> Result<Editor, RenderError> {
        Editor::with_decoding(Decoding::default())
    }

    pub fn with_decoding(decoding: Decoding) -> Result<Editor, RenderError> {
        media::quiet_logging();
        Ok(Editor {
            project: Project::default(),
            history: History::default(),
            videos: HashMap::new(),
            decoding,
            devices: Devices::default(),
            renderer: Arc::new(Renderer::new()?),
        })
    }

    /// Every change to the film goes through here. Returns what the edit added.
    pub fn apply(&mut self, edit: Edit) -> Result<Option<Item>, EditError> {
        let before = self.project.clone();
        // An edit that fails leaves the project as it was.
        let added = self.carry_out(edit)?;
        self.history.record(before, &self.project);
        Ok(added)
    }

    /// All edits until `end_step` are undone as one: use it for one movement of the mouse,
    /// such as dragging a slider. Calling it again within the step changes nothing.
    pub fn begin_step(&mut self) {
        self.history.begin(&self.project);
    }

    pub fn end_step(&mut self) {
        self.history.end(&self.project);
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo(&self.project)
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Takes back the last step. `false` if there is none.
    pub fn undo(&mut self) -> bool {
        self.history.undo(&mut self.project)
    }

    /// Makes the step taken back last again. `false` if there is none.
    pub fn redo(&mut self) -> bool {
        self.history.redo(&mut self.project)
    }

    fn carry_out(&mut self, edit: Edit) -> Result<Option<Item>, EditError> {
        match edit {
            Edit::AddVideo(path) => {
                let length = self.open(&path)?;
                let id = self.project.append_clip(path, length);
                Ok(Some(Item::Clip(id)))
            }
            Edit::InsertVideo { path, playhead } => {
                let length = self.open(&path)?;
                let id = self.project.insert_after(playhead, path, length);
                Ok(Some(Item::Clip(id)))
            }
            Edit::Delete(Item::Clip(clip)) => {
                self.project.delete_clip(clip).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::MoveClip { clip, to } => {
                self.project.move_clip(clip, to).ok_or(EditError::Gone)?;
                Ok(None)
            }
        }
    }

    /// Opens a video for reading and returns its length.
    fn open(&mut self, path: &Path) -> Result<Duration, EditError> {
        let video = Video::open(path, self.decoding, &mut self.devices).map_err(|reason| {
            EditError::CannotOpen {
                path: path.to_owned(),
                reason,
            }
        })?;
        let length = video.length();
        self.videos.insert(path.to_owned(), video);
        Ok(length)
    }

    /// A maker of small pictures of sources, to be used on another thread.
    pub fn thumbnails(&self) -> Thumbnails {
        Thumbnails::new(Arc::clone(&self.renderer))
    }

    pub fn layout(&self) -> Layout {
        self.project.layout()
    }

    /// The picture of the film at a film time. Black where there is no clip.
    pub fn picture_at(&mut self, time: Duration, size: Size) -> Result<Picture, PictureError> {
        let layout = self.project.layout();
        let clip = layout.clip_at(time);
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
