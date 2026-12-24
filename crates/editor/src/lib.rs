//! The headless editor: the only way the interface changes or reads a film.

mod drivers;
mod files;
mod history;
mod media;
mod project;
mod project_file;
mod render;
mod saver;
mod thumbnails;

pub use files::ProjectError;
pub use media::decoder::Decoding;
pub use media::libraries::{Library, ffmpeg_libraries};
pub use media::video::OpenError;
pub use project::{ClipId, Edge, Item, Layout, PlacedClip};
pub use render::{Picture, RenderError, Size};
pub use saver::{SaveState, SaveStatus};
pub use thumbnails::Thumbnails;

use history::History;
use media::decoder::Devices;
use media::video::Video;
use project::Project;
use render::Renderer;
use saver::Saver;
use std::collections::HashMap;
use std::path::{Path, PathBuf, absolute};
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
    /// Shortens or lengthens a clip at one end: `to` is the point in its content, a time from
    /// the start of its source, where that end lies afterwards. It stays within the source
    /// and leaves a clip that can still be seen.
    Trim {
        clip: ClipId,
        edge: Edge,
        to: Duration,
    },
    /// Cuts the clip shown at a film time in two. The second part is what the edit adds.
    Split { at: Duration },
    /// Gives a clip another place on the main track: the index it has afterwards.
    MoveClip { clip: ClipId, to: usize },
    /// Says where a missing original is now. Other missing originals from the same folder
    /// that lie next to it there are found along the way.
    Relocate { from: PathBuf, to: PathBuf },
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
    /// There is no clip to split at this film time, or one of the two parts would be too
    /// short.
    NoRoomToSplit,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::CannotOpen { path, reason } => {
                write!(f, "cannot open {}: {reason:?}", path.display())
            }
            EditError::Gone => write!(f, "no longer part of the film"),
            EditError::NoRoomToSplit => write!(f, "no room to split here"),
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
    history: History,
    /// Where the project is saved, if anywhere.
    file: Option<PathBuf>,
    /// The app's data folder, once `resume` has named it.
    data_folder: Option<PathBuf>,
    saver: Saver,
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
            file: None,
            data_folder: None,
            saver: Saver::new(),
            videos: HashMap::new(),
            decoding,
            devices: Devices::default(),
            renderer: Arc::new(Renderer::new()?),
        })
    }

    /// Every change to the film goes through here, and is saved. Returns what the edit added.
    pub fn apply(&mut self, edit: Edit) -> Result<Option<Item>, EditError> {
        // Finding a missing file is a repair and no step, see `moved`.
        let step = !matches!(edit, Edit::Relocate { .. });
        let before = step.then(|| self.project.clone());
        // An edit that fails leaves the project as it was.
        let added = self.carry_out(edit)?;
        if let Some(before) = before {
            self.history.record(before, &self.project);
        }
        self.changed();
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
        let done = self.history.undo(&mut self.project);
        if done {
            self.changed();
        }
        done
    }

    /// Makes the step taken back last again. `false` if there is none.
    pub fn redo(&mut self) -> bool {
        let done = self.history.redo(&mut self.project);
        if done {
            self.changed();
        }
        done
    }

    fn carry_out(&mut self, edit: Edit) -> Result<Option<Item>, EditError> {
        match edit {
            Edit::AddVideo(path) => {
                let (path, length) = self.import(&path)?;
                let id = self.project.append_clip(path, length);
                Ok(Some(Item::Clip(id)))
            }
            Edit::InsertVideo { path, playhead } => {
                let (path, length) = self.import(&path)?;
                let id = self.project.insert_after(playhead, path, length);
                Ok(Some(Item::Clip(id)))
            }
            Edit::Delete(Item::Clip(clip)) => {
                self.project.delete_clip(clip).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::Trim { clip, edge, to } => {
                self.project
                    .trim_clip(clip, edge, to)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::Split { at } => {
                let id = self.project.split_at(at).ok_or(EditError::NoRoomToSplit)?;
                Ok(Some(Item::Clip(id)))
            }
            Edit::MoveClip { clip, to } => {
                self.project.move_clip(clip, to).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::Relocate { from, to } => {
                self.relocate(&from, &to)?;
                Ok(None)
            }
        }
    }

    /// Opens a video to be added: its path as it is kept, and its length.
    fn import(&mut self, path: &Path) -> Result<(PathBuf, Duration), EditError> {
        let path = absolute(path).unwrap_or_else(|_| path.to_owned());
        let video = self.open_video(&path)?;
        let length = video.length();
        self.videos.insert(path.clone(), video);
        Ok((path, length))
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

    /// A file is somewhere else now: in the film and in everything undo can bring back.
    fn moved(&mut self, from: &Path, to: &Path) {
        self.project.relocate(from, to);
        self.history.relocate(from, to);
    }

    fn relocate(&mut self, from: &Path, to: &Path) -> Result<(), EditError> {
        let to = absolute(to).unwrap_or_else(|_| to.to_owned());
        let video = self.open_video(&to)?;
        let others = self.missing();
        self.moved(from, &to);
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
                    self.moved(&other, &found);
                    self.videos.insert(found, video);
                }
            }
        }
        Ok(())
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
                let video =
                    self.videos
                        .get_mut(&clip.source)
                        .ok_or_else(|| PictureError::Missing {
                            path: clip.source.clone(),
                        })?;
                let frame = video
                    .frame_at(clip.content_at(time))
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
