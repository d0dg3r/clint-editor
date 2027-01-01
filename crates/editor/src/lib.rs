//! The headless editor: the only way the interface changes or reads a film.

mod anchor;
mod animation;
mod backup;
mod claim;
mod drivers;
mod export;
mod files;
mod film;
mod frame_rate;
mod framing;
mod history;
mod import;
mod log;
mod look;
mod loudness;
mod media;
mod mix;
mod movement;
mod overlays;
mod playback;
mod project;
mod project_file;
mod quality;
mod quieter;
mod recent;
mod recordings;
mod render;
mod run;
mod saver;
mod shown_part;
mod snap;
mod sounds;
mod speech_lines;
mod speech_look;
mod speech_times;
mod speed;
mod text;
mod texts;
mod thumbnails;
mod transition;
mod update;
mod waveforms;
mod whisper;

pub use animation::Animation;
pub use export::{Codec, ExportError, ExportJob, Preset, writable_codecs};
pub use files::ProjectError;
pub use film::{Film, PREVIEW_RATE, Pictures};
pub use frame_rate::FrameRate;
pub use framing::{AspectRatio, Borders};
pub use import::Added;
pub use log::{fault, report, start_log};
pub use look::{Adjustments, Effect, Look};
pub use loudness::Measuring;
pub use media::audio::{CHANNELS, SAMPLE_RATE};
pub use media::decoder::Decoding;
pub use media::libraries::{Library, ffmpeg_libraries};
pub use media::video::OpenError;
pub use mix::{SoundError, SoundMix};
pub use movement::Movement;
pub use overlays::{Corner, OVERLAY_SIZE, Overlay, Place, PlacedOverlay};
pub use playback::{Player, Shown, SoundFeed, Statistics};
pub use project::{
    ClipId, ClipKind, Edge, Item, Layout, OverlayId, PlacedClip, SHOWN_LENGTH, SoundId, TextId,
    TitleCard,
};
pub use quality::PreviewQuality;
pub use recent::RecentProject;
pub use render::{GraphicsFault, Picture, RenderError, Size};
pub use run::{LastRun, begin_run, end_run, run_settled};
pub use saver::{SaveState, SaveStatus};
pub use shown_part::ShownPart;
pub use sounds::{LOUDEST, Levels, NoiseReduction, PlacedSound};
pub use speed::Speed;
pub use text::{Background, Colours, FontSample, FontSamples, TextFont, TextStyle};
pub use texts::{PlacedText, TEXT_SCALE, Text};
pub use thumbnails::Thumbnails;
pub use transition::{TRANSITION_LENGTH, Transition, TransitionKind};
pub use update::{Release, Updates};
pub use waveforms::{PEAKS_PER_SECOND, Waveform, Waveforms};
pub use whisper::{Heard, RecognitionError, SpeechJob, SpeechProgress, SpeechSource};

use claim::Claim;
use film::Machine;
use history::History;
use media::audio::Audio;
use media::decoder::Devices;
use media::video::Video;
use overlays::Material;
use project::{PHOTO_LENGTH, Project};
use render::Renderer;
use saver::Saver;
use std::collections::HashSet;
use std::path::{Path, PathBuf, absolute};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// How long a new title card is shown.
const TITLE_CARD: Duration = Duration::from_secs(3);

/// One change to the film.
#[derive(Debug, Clone)]
pub enum Edit {
    /// Puts a video or photo at the end of the main track.
    AddMedia(PathBuf),
    /// Puts a video or photo behind the clip shown at the playhead.
    InsertMedia { path: PathBuf, playhead: Duration },
    /// Lays the sound of a file over the film, from a film time on.
    AddSound { path: PathBuf, at: Duration },
    /// Lays a spoken comment over the film from a film time on and pins it to the clip
    /// there. Without a clip the film stays as it is. Texts wait for `RecogniseComment`.
    AddComment { path: PathBuf, at: Duration },
    /// Runs recognition on a comment sound. The texts of that recognition are replaced.
    /// An ordinary sound is left as it is. Failure leaves the previous texts.
    RecogniseComment { sound: SoundId },
    /// Writes what is said in the used part of a video clip as texts at the lower edge.
    /// The texts written from this clip's speech before are replaced.
    RecogniseClip { clip: ClipId },
    /// Writes what a `SpeechJob` heard, which is the second half of both edits above for
    /// whoever lets the listening run on another thread.
    WriteSpeech(Box<Heard>),
    /// Pins a sound to the clip it starts over, so that it moves and is deleted with it, or
    /// lets it keep its film time again. Neither moves the sound.
    PinSound { sound: SoundId, pinned: bool },
    /// Gives a sound another film time to start at. A pinned one belongs to the clip there
    /// afterwards.
    MoveSound { sound: SoundId, to: Duration },
    /// Shortens or lengthens a sound at one end: `to` is the time from the start of its
    /// source where that end lies afterwards. What stays keeps its film time.
    TrimSound {
        sound: SoundId,
        edge: Edge,
        to: Duration,
    },
    /// Sets how loud a clip or a sound is.
    SetLevels { item: Item, levels: Levels },
    /// Brings all videos on the main track to the same loudness, or leaves each as it was
    /// recorded again. One clip or sound is switched by `SetLevels`.
    EvenLoudness { on: bool },
    /// Puts a title card behind the clip shown at the playhead, at the end if there is
    /// none. It is shown for three seconds.
    InsertTitleCard { playhead: Duration, card: TitleCard },
    /// Gives a title card other words, another style, background or colours.
    SetTitleCard { clip: ClipId, card: TitleCard },
    /// Writes a text over the picture from a film time on. It belongs to the clip there.
    AddText { at: Duration, text: Text },
    /// Gives a text other words, another look or colours, place or length.
    SetText { text: TextId, to: Text },
    /// Gives every text from speech, of clips and comments, the look of this one, which has
    /// to be one of them: style, colours, font, size, place, opacity, fades and animation.
    /// Words, start and length stay. Texts recognised later take the look as well.
    UseLookForSpeech { text: TextId },
    /// Lets a text start at another film time. It belongs to the clip there afterwards.
    MoveText { text: TextId, to: Duration },
    /// Lays a video or image over the film from a film time on. It belongs to the clip
    /// there.
    AddOverlay { path: PathBuf, at: Duration },
    /// Gives an overlay another place, size, length, opacity, fades or volume.
    SetOverlay { overlay: OverlayId, to: Overlay },
    /// Lets an overlay start at another film time. It belongs to the clip there
    /// afterwards.
    MoveOverlay { overlay: OverlayId, to: Duration },
    /// Puts an overlay in front of the next one that shares time with it.
    RaiseOverlay { overlay: OverlayId },
    /// Puts an overlay behind the previous one that shares time with it.
    LowerOverlay { overlay: OverlayId },
    /// Removes things from the film, as one step. Clips behind a deleted clip close up.
    /// What goes with a deleted clip, or is named twice, may be named as well. If one of
    /// them is not in the film, none is removed.
    Delete(Vec<Item>),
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
    /// Puts copies of clips behind the last of them, in their order, with copies of
    /// everything attached to them. A clip may be named twice. If one of them is not in the
    /// film, nothing changes. The first copy is what the edit adds. A transition behind the
    /// last clip is behind the last copy afterwards.
    Duplicate { clips: Vec<ClipId> },
    /// Puts what `Editor::copy` took last into the film at a film time, as something new: a
    /// clip behind the one shown then, with what was attached to it, anything else from
    /// that time on. Without anything copied the film stays as it is.
    Paste { at: Duration },
    /// Copies something and pastes it at a film time in one step, as `Paste` would, and
    /// leaves what was copied before alone. `items` are what `Editor::copy` takes.
    CopyTo { items: Vec<Item>, at: Duration },
    /// Moves clips so that they stand together, in the order they had. `to` is the index
    /// the first of them has afterwards, which is the number of other clips before them. A
    /// clip may be named twice. If one of them is not in the film, none moves.
    MoveClips { clips: Vec<ClipId>, to: usize },
    /// Gives a clip a picture effect, or takes it away.
    SetEffect {
        clip: ClipId,
        effect: Option<Effect>,
    },
    /// Sets brightness, contrast and saturation of a clip. Values beyond the limits of
    /// [`Adjustments`] count as the limit.
    SetAdjustments {
        clip: ClipId,
        adjustments: Adjustments,
    },
    /// Says how long a photo or title card is shown. The length is kept within
    /// `SHOWN_LENGTH`.
    SetLength { clip: ClipId, length: Duration },
    /// Gives the film another width in relation to its height. Until this is used, the first
    /// video or photo selects it.
    SetAspectRatio(AspectRatio),
    /// Says what fills the space a clip's picture leaves empty.
    SetBorders { clip: ClipId, borders: Borders },
    /// Turns a video or photo by a quarter clockwise.
    Rotate { clip: ClipId },
    /// Lets a video or photo show only a part of its picture, or all of it again with
    /// [`ShownPart::WHOLE`].
    SetShownPart { clip: ClipId, part: ShownPart },
    /// Lets a photo zoom or pan slowly, or stand still with `None`.
    SetMovement {
        clip: ClipId,
        movement: Option<Movement>,
    },
    /// Lets a video play slower or faster. What is trimmed stays as it is.
    SetSpeed { clip: ClipId, speed: Speed },
    /// Chooses how a clip changes into the next one, or takes that away with `None`. The
    /// two overlap meanwhile, which shortens the film. The last clip has none.
    SetTransition {
        clip: ClipId,
        transition: Option<Transition>,
    },
    /// Changes what the transition behind a clip looks like and leaves its length, also
    /// where the clips are too short for it at the moment. Without one, adds one of the
    /// usual length.
    SetTransitionKind { clip: ClipId, kind: TransitionKind },
    /// Says where a missing original is now. Other missing originals from the same folder
    /// that lie next to it there are found along the way.
    Relocate { from: PathBuf, to: PathBuf },
}

/// What `Editor::try_out` found an edit would do.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// It would leave the film as it is.
    Nothing,
    /// The film would be laid out like this.
    Changes(Box<Layout>),
    /// It reads files, which was not done.
    Unknown,
}

impl Outcome {
    /// How the film would be laid out, where that is known and differs.
    pub fn layout(&self) -> Option<&Layout> {
        match self {
            Outcome::Changes(layout) => Some(layout),
            Outcome::Nothing | Outcome::Unknown => None,
        }
    }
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
    /// The length of a video follows from the video.
    FixedLength,
    /// A photo cannot take the place of a video, nor the other way round.
    OtherKind {
        path: PathBuf,
    },
    /// There is no clip to split at this film time, or one of the two parts would be too
    /// short.
    NoRoomToSplit,
    /// There is no clip that a text, an overlay or a pinned sound could belong to, or none
    /// behind a transition.
    NoClip,
    /// The file has no audible sound, so it cannot be a spoken comment.
    Silent,
    /// The text was typed, so its look is not one for the texts from speech.
    NotSpeech,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::CannotOpen { path, reason } => {
                write!(f, "cannot open {}: {reason:?}", path.display())
            }
            EditError::Gone => write!(f, "no longer part of the film"),
            EditError::FixedLength => write!(f, "the length of a video cannot be set"),
            EditError::OtherKind { path } => {
                write!(f, "{} is another kind of file", path.display())
            }
            EditError::NoRoomToSplit => write!(f, "no room to split here"),
            EditError::NoClip => write!(f, "there is no clip"),
            EditError::Silent => write!(f, "the recording is silent"),
            EditError::NotSpeech => write!(f, "the text is not from speech"),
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
    /// Reading the file failed, for example because its drive was taken away.
    CannotRead {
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
            PictureError::CannotRead { path } => write!(f, "cannot read {}", path.display()),
            PictureError::Missing { path } => write!(f, "{} is missing", path.display()),
            PictureError::Render(error) => write!(f, "cannot compose the picture: {error:?}"),
        }
    }
}

impl std::error::Error for PictureError {}

/// Whether the file has a sound at all, so that speech can be looked for in it.
pub fn has_sound(path: &Path) -> bool {
    Audio::open(path).is_some()
}

/// Below this the recording is treated as silence.
const SILENT: f32 = 1e-4;

/// Whether the sound of `path` stays below [`SILENT`] for its whole length.
fn silent(path: &Path, length: Duration) -> bool {
    let Some(mut audio) = Audio::open(path) else {
        return true;
    };
    let samples = (length.as_secs_f64() * f64::from(SAMPLE_RATE)).ceil() as i64;
    if samples <= 0 {
        return true;
    }
    let chunk = i64::from(SAMPLE_RATE);
    let mut at = 0;
    while at < samples {
        let n = (samples - at).min(chunk) as usize;
        let mut buf = vec![0.0; n * CHANNELS];
        audio.add(at, &mut buf);
        if buf.iter().any(|sample| sample.abs() > SILENT) {
            return false;
        }
        at += n as i64;
    }
    true
}

/// A film being edited.
pub struct Editor {
    project: Project,
    /// What `copy` took last, on its own: it outlives the originals and their project.
    copied: Option<Project>,
    /// The `project_number` it was taken from.
    copied_from: u64,
    /// The clips cut in two since the project was opened, as first and second part:
    /// words that were listened to before a split belong to both.
    splits: Vec<(ClipId, ClipId)>,
    history: History,
    /// Where the project is saved, if anywhere.
    file: Option<PathBuf>,
    /// The app's data folder, once `resume` has named it.
    data_folder: Option<PathBuf>,
    saver: Saver,
    /// Keeps other apps from the open project. Dropped after `saver` has written it.
    claim: Option<Claim>,
    /// The originals that could be opened; the others are missing.
    found: HashSet<PathBuf>,
    /// Counts the projects that were opened, so that readers of a film drop their files.
    project_number: u64,
    machine: Arc<Machine>,
    /// Behind `picture_at`, with the decoders of the pictures shown last.
    pictures: Pictures,
    /// The Whisper program tests chose, if any.
    whisper: Option<PathBuf>,
    /// The model file tests chose, if any. Then nothing is downloaded.
    whisper_model: Option<PathBuf>,
    /// Where the model is downloaded from, if tests named another place.
    whisper_model_url: Option<String>,
    /// Why the last recognition added no texts.
    recognition_problem: Option<whisper::RecognitionError>,
}

/// A file opened to be added.
struct Imported {
    /// What clip it becomes.
    kind: ClipKind,
    /// How long that is at first.
    length: Duration,
    /// The shape of its picture.
    shape: Size,
    /// The pictures per second of a video; a photo has none.
    video_rate: Option<f64>,
}

impl Editor {
    pub fn new() -> Result<Editor, RenderError> {
        Editor::with_decoding(Decoding::default())
    }

    pub fn with_decoding(decoding: Decoding) -> Result<Editor, RenderError> {
        media::quiet_logging();
        let machine = Arc::new(Machine {
            renderer: Arc::new(Renderer::new()?),
            devices: Mutex::new(Devices::default()),
            photos: Arc::default(),
            loudness: Default::default(),
            decoding,
        });
        let nothing = Film {
            layout: Arc::default(),
            missing: Arc::default(),
            gains: Arc::default(),
            lowering: Arc::default(),
            project_number: 0,
            machine: machine.clone(),
        };
        let size = Size {
            width: 1,
            height: 1,
        };
        Ok(Editor {
            project: Project::default(),
            copied: None,
            copied_from: 0,
            splits: Vec::new(),
            history: History::default(),
            file: None,
            data_folder: None,
            saver: Saver::new(),
            claim: None,
            found: HashSet::new(),
            project_number: 0,
            pictures: {
                let mut pictures = nothing.pictures(size);
                pictures.for_preview();
                pictures
            },
            machine,
            whisper: None,
            whisper_model: None,
            whisper_model_url: None,
            recognition_problem: None,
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

    /// Keeps things of the film for `Edit::Paste`, as they are now: nothing that happens
    /// to the film afterwards changes them. They are several clips, which keep the order of
    /// the film and may be named twice, or one text, sound or overlay. `false`, and what
    /// was kept before stays, for anything else and if one of them is not in the film.
    pub fn copy(&mut self, items: &[Item]) -> bool {
        let copied = self.project.copy_of(items);
        let done = copied.is_some();
        if done {
            self.copied = copied;
            self.copied_from = self.project_number;
        }
        done
    }

    /// All edits until `end_step` are undone as one: use it for one movement of the mouse,
    /// such as dragging a slider. Calling it again within the step changes nothing.
    pub fn begin_step(&mut self) {
        self.history.begin(&self.project);
    }

    pub fn end_step(&mut self) {
        self.history.end(&self.project);
    }

    /// Takes back the edits since `begin_step`, for a drag that is given up: nothing of
    /// them is left to undo or redo. Nothing happens outside a step.
    pub fn cancel_step(&mut self) {
        if self.history.cancel(&mut self.project) {
            self.changed();
        }
    }

    /// Whether `edit` could be carried out now, and what would come of it, tried on a
    /// copy of the project: the film, undo and what was copied stay as they are. Of an
    /// edit that reads files only what is known without reading them is looked at, so
    /// that one may still fail.
    pub fn try_out(&mut self, edit: &Edit) -> Result<Outcome, EditError> {
        let mut trial = self.project.clone();
        let has_clip = |at| trial.layout().clip_at(at).is_some();
        let changed = |after: &Project| Outcome::Changes(Box::new(after.layout()));
        match edit {
            Edit::AddOverlay { .. } if trial.layout().clips.is_empty() => Err(EditError::NoClip),
            Edit::AddComment { at, .. } if !has_clip(*at) => Err(EditError::NoClip),
            Edit::AddMedia(_)
            | Edit::InsertMedia { .. }
            | Edit::AddSound { .. }
            | Edit::AddComment { .. }
            | Edit::AddOverlay { .. }
            | Edit::RecogniseComment { .. }
            | Edit::RecogniseClip { .. }
            | Edit::WriteSpeech(_)
            | Edit::Relocate { .. } => Ok(Outcome::Unknown),
            // Both would keep a recording of what they paste.
            Edit::Paste { at } => match &self.copied {
                Some(copied) => {
                    let at_home = self.copied_from == self.project_number;
                    trial.paste(copied, *at, None, at_home)?;
                    Ok(changed(&trial))
                }
                None => Ok(Outcome::Nothing),
            },
            Edit::CopyTo { items, at } => {
                let copied = trial.copy_of(items).ok_or(EditError::Gone)?;
                trial.paste(&copied, *at, None, true)?;
                Ok(changed(&trial))
            }
            // The others change the project alone: carried out on the copy.
            _ => {
                std::mem::swap(&mut self.project, &mut trial);
                let result = self.carry_out(edit.clone());
                // Now the other way round: `trial` is what came of it.
                std::mem::swap(&mut self.project, &mut trial);
                result?;
                Ok(match trial == self.project {
                    true => Outcome::Nothing,
                    false => changed(&trial),
                })
            }
        }
    }

    /// Where the whole picture of a video or photo lies in the film's picture while its
    /// shown part is chosen, see `Film::choosing_part`: left, top, width and height as
    /// fractions. `None` for a title card and for a file that cannot be read.
    pub fn whole_picture_area(&mut self, clip: ClipId) -> Option<[f32; 4]> {
        let layout = self.project.layout();
        let clip = layout.clip(clip)?;
        let source = clip.source()?;
        // Older projects did not note it.
        let shape = match clip.shape {
            Some(shape) => shape,
            None => self.import(source).ok()?.shape,
        };
        let shape = match clip.rotation % 2 {
            0 => shape,
            _ => shape.turned(),
        };
        Some(render::whole(shape, layout.aspect_ratio.size(1080)))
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
            Edit::AddMedia(path) => self.add_clip(&path, Project::append_clip),
            Edit::InsertMedia { path, playhead } => self
                .add_clip(&path, |project, kind, length| {
                    project.insert_after(playhead, kind, length)
                }),
            Edit::InsertTitleCard { playhead, card } => {
                let kind = ClipKind::TitleCard(card);
                let id = self.project.insert_after(playhead, kind, TITLE_CARD);
                Ok(Some(Item::Clip(id)))
            }
            Edit::SetTitleCard { clip, card } => {
                self.project
                    .set_title_card(clip, card)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::SetLength { clip, length } => {
                self.project.set_length(clip, length)?;
                Ok(None)
            }
            Edit::SetAspectRatio(ratio) => {
                self.project.set_aspect_ratio(ratio);
                Ok(None)
            }
            Edit::SetBorders { clip, borders } => {
                self.project
                    .set_borders(clip, borders)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::Rotate { clip } => {
                self.project.rotate(clip).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::SetShownPart { clip, part } => {
                self.project
                    .set_shown_part(clip, part)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::SetMovement { clip, movement } => {
                self.project
                    .set_movement(clip, movement)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::SetSpeed { clip, speed } => {
                self.project.set_speed(clip, speed).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::Delete(items) => {
                self.delete(items)?;
                Ok(None)
            }
            Edit::AddText { at, text } => {
                let id = self.project.add_text(at, text).ok_or(EditError::NoClip)?;
                Ok(Some(Item::Text(id)))
            }
            Edit::SetText { text, to } => {
                self.project.set_text(text, to).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::UseLookForSpeech { text } => {
                self.use_look_for_speech(text)?;
                Ok(None)
            }
            Edit::MoveText { text, to } => {
                self.project.move_text(text, to).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::AddOverlay { path, at } => {
                // Without a clip there is no use opening the file.
                if self.project.layout().clips.is_empty() {
                    return Err(EditError::NoClip);
                }
                let Imported {
                    kind,
                    length,
                    shape,
                    ..
                } = self.import(&path)?;
                let material = Material {
                    photo: matches!(kind, ClipKind::Photo { .. }),
                    source: kind.source().expect("imported from a file").to_owned(),
                    length,
                    shape,
                };
                let id = self.project.add_overlay(at, material);
                Ok(Some(Item::Overlay(id.ok_or(EditError::NoClip)?)))
            }
            Edit::SetOverlay { overlay, to } => {
                self.project
                    .set_overlay(overlay, to)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::MoveOverlay { overlay, to } => {
                self.project
                    .move_overlay(overlay, to)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::RaiseOverlay { overlay } => {
                self.project
                    .restack_overlay(overlay, true)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::LowerOverlay { overlay } => {
                self.project
                    .restack_overlay(overlay, false)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::AddSound { path, at } => {
                let (path, length) = self.import_sound(&path)?;
                let id = self.project.add_sound(path, length, at);
                Ok(Some(Item::Sound(id)))
            }
            Edit::AddComment { path, at } => {
                self.recognition_problem = None;
                if self.project.layout().clip_at(at).is_none() {
                    return Err(EditError::NoClip);
                }
                let (path, length) = self.import_sound(&path)?;
                if silent(&path, length) {
                    return Err(EditError::Silent);
                }
                let path = self.keep_recording(path)?;
                let id = self.project.add_sound(path, length, at);
                self.project.pin_sound(id, true)?;
                self.project.mark_comment(id);
                Ok(Some(Item::Sound(id)))
            }
            Edit::RecogniseComment { sound } => {
                self.recognition_problem = None;
                self.layout().sound(sound).ok_or(EditError::Gone)?;
                if self.project.is_comment(sound) {
                    self.recognise(SpeechSource::Comment(sound))?;
                }
                Ok(None)
            }
            Edit::RecogniseClip { clip } => {
                self.recognition_problem = None;
                let layout = self.layout();
                let found = layout.clip(clip).ok_or(EditError::Gone)?;
                if matches!(found.kind, ClipKind::Video { .. }) {
                    self.recognise(SpeechSource::Clip(clip))?;
                }
                Ok(None)
            }
            Edit::WriteSpeech(heard) => {
                self.recognition_problem = None;
                self.write_speech(&heard)?;
                Ok(None)
            }
            Edit::SetTransition { clip, transition } => {
                self.project.set_transition(clip, transition)?;
                Ok(None)
            }
            Edit::SetTransitionKind { clip, kind } => {
                self.project.set_transition_kind(clip, kind)?;
                Ok(None)
            }
            Edit::PinSound { sound, pinned } => {
                self.project.pin_sound(sound, pinned)?;
                Ok(None)
            }
            Edit::MoveSound { sound, to } => {
                self.project.move_sound(sound, to).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::TrimSound { sound, edge, to } => {
                self.project
                    .trim_sound(sound, edge, to)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::SetLevels { item, levels } => {
                self.project
                    .set_levels(item, levels)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::EvenLoudness { on } => {
                self.project.even_loudness(on);
                Ok(None)
            }
            Edit::Trim { clip, edge, to } => {
                self.project
                    .trim_clip(clip, edge, to)
                    .ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::Split { at } => {
                let first = self.project.layout().clip_at(at).map(|clip| clip.id);
                let id = self.project.split_at(at).ok_or(EditError::NoRoomToSplit)?;
                self.splits.extend(first.map(|first| (first, id)));
                Ok(Some(Item::Clip(id)))
            }
            Edit::Duplicate { clips } => {
                let id = self.project.duplicate_clips(&clips);
                Ok(Some(Item::Clip(id.ok_or(EditError::Gone)?)))
            }
            Edit::Paste { at } => match self.copied.clone() {
                // Names of sounds mean nothing in another project.
                Some(copied) => {
                    let at_home = self.copied_from == self.project_number;
                    self.paste(copied, at, at_home)
                }
                None => Ok(None),
            },
            Edit::CopyTo { items, at } => {
                let copied = self.project.copy_of(&items);
                self.paste(copied.ok_or(EditError::Gone)?, at, true)
            }
            Edit::MoveClips { clips, to } => {
                self.project.move_clips(&clips, to).ok_or(EditError::Gone)?;
                Ok(None)
            }
            Edit::SetEffect { clip, effect } => {
                self.project.look_mut(clip).ok_or(EditError::Gone)?.effect = effect;
                Ok(None)
            }
            Edit::SetAdjustments { clip, adjustments } => {
                let look = self.project.look_mut(clip).ok_or(EditError::Gone)?;
                look.adjustments = adjustments.clamped();
                Ok(None)
            }
            Edit::Relocate { from, to } => {
                self.relocate(&from, &to)?;
                Ok(None)
            }
        }
    }

    /// `at_home` says that `copied` was taken from the open project.
    fn paste(
        &mut self,
        mut copied: Project,
        at: Duration,
        at_home: bool,
    ) -> Result<Option<Item>, EditError> {
        // Tried out first: a paste that is refused must not leave a recording behind.
        self.project.clone().paste(&copied, at, None, at_home)?;
        // A recording may come from another project, whose folder this one is not to
        // depend on. One that cannot be copied stays where it is.
        for recording in copied.comment_sources() {
            if let Ok(kept) = self.keep_recording(recording.clone()) {
                copied.relocate_sounds(&recording, &kept);
            }
        }
        // For the frame rate, if it comes with the film's first video.
        let video = copied
            .videos()
            .find_map(|source| self.open_video(source).ok());
        let video_rate = video.map(|video| video.pictures_per_second());
        let added = self.project.paste(&copied, at, video_rate, at_home)?;
        // The originals may be new to this project.
        self.find_sources();
        Ok(Some(added))
    }

    fn delete(&mut self, mut items: Vec<Item>) -> Result<(), EditError> {
        // What goes with a sound or a clip has to go before it, or it would be gone
        // already.
        items.sort_by_key(|item| match item {
            Item::Clip(_) => 2,
            Item::Sound(_) => 1,
            _ => 0,
        });
        let mut seen = HashSet::new();
        items.retain(|item| seen.insert(*item));
        let before = self.project.clone();
        for item in items {
            if let Err(error) = self.delete_one(item) {
                self.project = before;
                return Err(error);
            }
        }
        Ok(())
    }

    fn delete_one(&mut self, item: Item) -> Result<(), EditError> {
        match item {
            Item::Clip(clip) => self.project.delete_clip(clip),
            Item::Text(text) => self.project.delete_text(text),
            Item::Overlay(overlay) => self.project.delete_overlay(overlay),
            Item::Sound(sound) => self.project.delete_sound(sound),
            Item::Transition(clip) => self.project.delete_transition(clip),
        }
        .ok_or(EditError::Gone)
    }

    /// Makes a clip of a file, which `place` puts on the main track.
    fn add_clip(
        &mut self,
        path: &Path,
        place: impl FnOnce(&mut Project, ClipKind, Duration) -> ClipId,
    ) -> Result<Option<Item>, EditError> {
        let Imported {
            kind,
            length,
            shape,
            video_rate,
        } = self.import(path)?;
        let id = place(&mut self.project, kind, length);
        self.project.set_shape(id, shape);
        if let Some(pictures) = video_rate {
            self.project.select_frame_rate_if_first_video(id, pictures);
        }
        Ok(Some(Item::Clip(id)))
    }

    /// Opens a file to be added.
    fn import(&mut self, path: &Path) -> Result<Imported, EditError> {
        let source = absolute(path).unwrap_or_else(|_| path.to_owned());
        let mut video = self.open_video(&source)?;
        let added = if video.is_photo() {
            // A video is found out to be broken when it is shown; a photo has one chance.
            if video.frame_at(Duration::ZERO).is_none() {
                return Err(EditError::CannotOpen {
                    path: source,
                    reason: OpenError::Unreadable,
                });
            }
            (
                ClipKind::Photo {
                    source: source.clone(),
                },
                PHOTO_LENGTH,
            )
        } else {
            let kind = ClipKind::Video {
                source: source.clone(),
            };
            (kind, video.length())
        };
        self.found.insert(source);
        // Asked last: a photo notes with its picture how it was held.
        let (kind, length) = added;
        Ok(Imported {
            video_rate: (!video.is_photo()).then(|| video.pictures_per_second()),
            shape: video.shape(),
            kind,
            length,
        })
    }

    /// Opens a file for its sound: its path as it is kept, and how long it sounds.
    fn import_sound(&mut self, path: &Path) -> Result<(PathBuf, Duration), EditError> {
        let path = absolute(path).unwrap_or_else(|_| path.to_owned());
        let length = self.open_sound(&path)?;
        self.found.insert(path.clone());
        Ok((path, length))
    }

    fn open_sound(&self, path: &Path) -> Result<Duration, EditError> {
        let length = Audio::open(path).and_then(|audio| audio.length());
        length.ok_or_else(|| EditError::CannotOpen {
            path: path.to_owned(),
            reason: if media::opens(path) {
                OpenError::NoSound
            } else {
                OpenError::Unreadable
            },
        })
    }

    /// Whether `by` can be used for the original `original`: opened as what that is used
    /// as in the film. The opened video or photo, or `None` for a sound.
    fn can_replace(&self, original: &Path, by: &Path) -> Result<Option<Video>, EditError> {
        if !self.project.needs_picture(original) {
            self.open_sound(by)?;
            return Ok(None);
        }
        let video = self.open_video(by)?;
        if self.same_kind(original, &video) {
            Ok(Some(video))
        } else {
            Err(EditError::OtherKind {
                path: by.to_owned(),
            })
        }
    }

    /// Lets the next picture, of whatever reader, fail as the graphics card would. For
    /// tests: nothing on a machine has to be filled or broken for them.
    #[doc(hidden)]
    pub fn inject_graphics_fault(&self, fault: GraphicsFault) {
        self.machine.renderer.inject(fault);
    }

    /// How saving goes. The handle stays valid and needs no access to the editor.
    pub fn save_status(&self) -> SaveStatus {
        self.saver.status()
    }

    fn open_video(&self, path: &Path) -> Result<Video, EditError> {
        let mut devices = self
            .machine
            .devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Video::open(path, self.machine.decoding, &mut devices).map_err(|reason| {
            EditError::CannotOpen {
                path: path.to_owned(),
                reason,
            }
        })
    }

    /// A file is somewhere else now: in the film and in everything undo can bring back.
    fn moved(&mut self, from: &Path, to: &Path, video: Option<Video>) {
        let shape = video.map(|mut video| {
            // A photo notes with its picture how it was held.
            if video.is_photo() {
                video.frame_at(Duration::ZERO);
            }
            video.shape()
        });
        self.project.relocate(from, to, shape);
        self.history.relocate(from, to, shape);
        if let Some(copied) = &mut self.copied {
            copied.relocate(from, to, shape);
        }
    }

    fn relocate(&mut self, from: &Path, to: &Path) -> Result<(), EditError> {
        let to = absolute(to).unwrap_or_else(|_| to.to_owned());
        let video = self.can_replace(from, &to)?;
        let others = self.missing();
        self.moved(from, &to, video);
        self.found.insert(to.clone());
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
                if let Ok(video) = self.can_replace(&other, &found) {
                    self.moved(&other, &found, video);
                    self.found.insert(found);
                }
            }
        }
        Ok(())
    }

    /// Whether `video` can stand in for the original `source`.
    fn same_kind(&self, source: &Path, video: &Video) -> bool {
        let photo = self.project.is_photo(source);
        photo.is_none_or(|photo| photo == video.is_photo())
    }

    /// A maker of small pictures of sources, to be used on another thread.
    pub fn thumbnails(&self) -> Thumbnails {
        Thumbnails::new(Arc::clone(&self.machine.renderer))
    }

    /// Where a text lies on a film picture of `size`: left, top, width and height as
    /// fractions of it. `None` if there is nothing to see.
    pub fn text_area(&self, text: &Text, size: Size) -> Option<[f32; 4]> {
        self.machine.renderer.text_area(&text.setting(), size)
    }

    /// How the measuring of loudness goes, which `film` starts where it is needed.
    pub fn loudness(&self) -> Measuring {
        Measuring {
            measurements: self.machine.loudness.clone(),
        }
    }

    /// A maker of the loudness curves of sounds, to be used on another thread.
    pub fn waveforms(&self) -> Waveforms {
        Waveforms::default()
    }

    pub fn layout(&self) -> Layout {
        self.project.layout()
    }

    /// The film as it is now, to play or export it. A loudness that is not known yet is
    /// measured meanwhile, see `loudness`; a film taken afterwards sounds evened.
    pub fn film(&self) -> Film {
        let layout = self.project.layout();
        let missing = self.missing().into_iter().collect();
        let gains = self.machine.loudness.gains(&layout, &missing);
        Film {
            layout: Arc::new(layout),
            missing: Arc::new(missing),
            gains: Arc::new(gains),
            lowering: Default::default(),
            project_number: self.project_number,
            machine: self.machine.clone(),
        }
        .lowered()
    }

    /// The film as it is now with a cut wherever it has a transition: what the preview
    /// shows while a clip is trimmed, so that its edge picture is not mixed with another.
    pub fn film_without_transitions(&self) -> Film {
        Film {
            layout: Arc::new(self.project.without_transitions().layout()),
            ..self.film()
        }
    }

    /// A job that writes the film as it is now into an MP4 file.
    pub fn export(&self, target: impl AsRef<Path>) -> ExportJob {
        let sources = self.project.sources().map(Path::to_owned).collect();
        ExportJob::new(self.film(), sources, self.missing(), target.as_ref())
    }

    /// The picture of the film at a film time. Black where there is no clip.
    pub fn picture_at(&mut self, time: Duration, size: Size) -> Result<Picture, PictureError> {
        self.pictures.set_size(size);
        self.pictures.at(time)
    }
}
