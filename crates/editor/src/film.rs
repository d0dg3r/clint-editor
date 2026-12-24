//! A film as it is at one moment, and its pictures and sound in any order.
//! Preview and export both read the film through here.

use crate::PictureError;
use crate::look::Look;
use crate::media::audio::{Audio, CHANNELS, SAMPLE_RATE};
use crate::media::decoder::{Decoding, Devices};
use crate::media::video::Video;
use crate::project::{ClipId, ClipKind, Layout, PlacedClip, TextId, TitleCard};
use crate::render::{Picture, Renderer, Size};
use crate::text::{Setting, TextLayer, TextStyle};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Pictures per second of every film.
pub const FRAME_RATE: u32 = 30;

/// Times this close to a cut count as after it, so that rounding does not move cuts.
const SLACK: Duration = Duration::from_micros(500);

/// A clip that begins within this time is opened before it is needed.
const OPEN_AHEAD: Duration = Duration::from_secs(1);

/// What all readers of a film share.
pub(crate) struct Machine {
    /// Also used for thumbnails.
    pub renderer: Arc<Renderer>,
    pub devices: Mutex<Devices>,
    pub decoding: Decoding,
}

/// The film at one moment. Later edits do not change it, so it can be read on any thread.
#[derive(Clone)]
pub struct Film {
    pub(crate) layout: Arc<Layout>,
    /// The originals that were not there; their clips have neither picture nor sound.
    pub(crate) missing: Arc<HashSet<PathBuf>>,
    pub(crate) project_number: u64,
    pub(crate) machine: Arc<Machine>,
}

/// Why there is no sound for a part of the film.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundError {
    /// The file that can no longer be opened.
    pub path: PathBuf,
}

impl std::fmt::Display for SoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot read the sound of {}", self.path.display())
    }
}

impl std::error::Error for SoundError {}

impl Film {
    /// Whether both sound the same and differ at most in the looks of clips and in texts.
    pub(crate) fn same_but_looks(&self, other: &Film) -> bool {
        let same_but_look = |(a, b): (&PlacedClip, &PlacedClip)| {
            let mut a = a.clone();
            a.look = b.look;
            a == *b
        };
        let (mine, theirs) = (&self.layout.clips, &other.layout.clips);
        self.same_project(other)
            && mine.len() == theirs.len()
            && mine.iter().zip(theirs).all(same_but_look)
            && self.missing == other.missing
    }

    /// Whether both look and sound the same.
    pub(crate) fn same_as(&self, other: &Film) -> bool {
        self.same_but_looks(other)
            && self.layout.clips == other.layout.clips
            && self.layout.texts == other.layout.texts
    }

    /// Whether this is a film of the same opened project as `other`, edited or not.
    pub(crate) fn same_project(&self, other: &Film) -> bool {
        self.project_number == other.project_number
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn length(&self) -> Duration {
        self.layout.length
    }

    /// How many pictures the film has.
    pub fn frames(&self) -> u64 {
        let nanos = self.length().saturating_sub(SLACK).as_nanos();
        (nanos * u128::from(FRAME_RATE)).div_ceil(1_000_000_000) as u64
    }

    /// The film time of picture number `frame`, counted from zero.
    pub fn frame_time(frame: u64) -> Duration {
        Duration::from_nanos(frame * 1_000_000_000 / u64::from(FRAME_RATE))
    }

    /// The number of the picture that is shown at `time`.
    pub fn frame_of(time: Duration) -> u64 {
        ((time + SLACK).as_nanos() * u128::from(FRAME_RATE) / 1_000_000_000) as u64
    }

    /// How many samples per channel the film's sound has.
    pub fn samples(&self) -> u64 {
        sample_of(self.length())
    }

    /// The pictures of the film in `size`, with their own decoders.
    pub fn pictures(&self, size: Size) -> Pictures {
        Pictures {
            film: self.clone(),
            size,
            videos: HashMap::new(),
            title: None,
            texts: HashMap::new(),
        }
    }

    /// The mixed sound of the film, independent of any output device.
    pub fn sound(&self) -> SoundMix {
        SoundMix {
            film: self.clone(),
            audios: HashMap::new(),
        }
    }

    fn clip_at(&self, time: Duration) -> Option<usize> {
        let time = time + SLACK;
        self.layout
            .clips
            .iter()
            .position(|clip| time >= clip.start && time < clip.end())
    }
}

/// The number of the sample at a film time.
pub(crate) fn sample_of(time: Duration) -> u64 {
    ((time.as_nanos() * u128::from(SAMPLE_RATE) + 500_000_000) / 1_000_000_000) as u64
}

/// Composes pictures of a film. Times that go forwards are the fast case.
pub struct Pictures {
    film: Film,
    size: Size,
    videos: HashMap<ClipId, (PathBuf, Video)>,
    /// The words of the title card drawn last, which its next picture shows again.
    title: Option<Drawn>,
    /// The same for the texts over the picture that are shown.
    texts: HashMap<TextId, Drawn>,
}

/// Words that have been drawn, and what they were drawn from.
struct Drawn {
    words: String,
    style: TextStyle,
    position: Option<[f32; 2]>,
    scale: f32,
    size: Size,
    layer: Option<TextLayer>,
}

impl Drawn {
    fn shows(&self, setting: &Setting<'_>, size: Size) -> bool {
        self.words == setting.words
            && self.style == setting.style
            && self.position == setting.position
            && self.scale == setting.scale
            && self.size == size
    }

    fn new(renderer: &Renderer, setting: &Setting<'_>, size: Size) -> Drawn {
        Drawn {
            words: setting.words.to_owned(),
            style: setting.style,
            position: setting.position,
            scale: setting.scale,
            size,
            layer: renderer.text(setting, size),
        }
    }
}

impl Pictures {
    pub fn film(&self) -> &Film {
        &self.film
    }

    /// Replaces the film, keeping the decoders of clips that are still in it.
    pub fn set_film(&mut self, film: Film) {
        let same_project = film.same_project(&self.film);
        self.videos.retain(|id, (source, _)| {
            same_project
                && film
                    .layout
                    .clips
                    .iter()
                    .any(|clip| clip.id == *id && clip.source() == Some(source))
        });
        self.film = film;
    }

    pub fn set_size(&mut self, size: Size) {
        self.size = size;
    }

    /// Picture number `frame` of the film. Black where there is no clip.
    pub fn frame(&mut self, frame: u64) -> Result<Picture, PictureError> {
        self.at(Film::frame_time(frame))
    }

    /// The picture shown at a film time.
    pub fn at(&mut self, time: Duration) -> Result<Picture, PictureError> {
        self.compose(time, false)
    }

    /// The key frame at or before a film time: quick to reach, for dragging the playhead.
    pub fn key_frame_at(&mut self, time: Duration) -> Result<Picture, PictureError> {
        self.compose(time, true)
    }

    /// Opens the video that follows soon after `time`, so that the cut does not stall.
    pub fn prepare(&mut self, time: Duration) {
        let next = self
            .film
            .layout
            .clips
            .iter()
            .find(|clip| clip.start > time && clip.start <= time + OPEN_AHEAD);
        if let Some(clip) = next.cloned()
            && let Some(source) = clip.source()
            && !self.film.missing.contains(source)
            && !self.videos.contains_key(&clip.id)
            && let Ok(video) = self.open(source)
        {
            // Reading the first picture now also warms up the decoder.
            let mut video = video;
            video.frame_at(clip.content.start);
            self.videos.insert(clip.id, (source.to_owned(), video));
        }
    }

    /// Draws the words of a title card, unless they are drawn already.
    fn draw_title(&mut self, card: &TitleCard) {
        let setting = Setting {
            words: &card.text,
            style: card.style,
            position: None,
            scale: 1.0,
        };
        let size = self.size;
        if !self.title.as_ref().is_some_and(|t| t.shows(&setting, size)) {
            let renderer = &self.film.machine.renderer;
            self.title = Some(Drawn::new(renderer, &setting, size));
        }
    }

    /// Draws the texts shown at a film time, and says how opaque each is, from back to front.
    fn draw_texts(&mut self, time: Duration) -> Vec<(TextId, f32)> {
        let layout = self.film.layout.clone();
        let size = self.size;
        let mut shown = Vec::new();
        for text in &layout.texts {
            let opacity = text.opacity_at(time);
            if opacity <= 0.0 {
                continue;
            }
            let setting = text.text.setting();
            if !self
                .texts
                .get(&text.id)
                .is_some_and(|t| t.shows(&setting, size))
            {
                let renderer = &self.film.machine.renderer;
                self.texts
                    .insert(text.id, Drawn::new(renderer, &setting, size));
            }
            shown.push((text.id, opacity));
        }
        self.texts
            .retain(|id, _| shown.iter().any(|(shown, _)| shown == id));
        shown
    }

    fn open(&self, source: &Path) -> Result<Video, PictureError> {
        let machine = &self.film.machine;
        let mut devices = machine
            .devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Video::open(source, machine.decoding, &mut devices).map_err(|_| {
            PictureError::CannotDecode {
                path: source.to_owned(),
            }
        })
    }

    fn compose(&mut self, time: Duration, key_frame: bool) -> Result<Picture, PictureError> {
        let layout = self.film.layout.clone();
        let index = self.film.clip_at(time);
        // Decoders cost memory, on the graphics card too: keep this clip's and the next.
        if let Some(index) = index {
            self.videos.retain(|id, _| {
                layout.clips[index..]
                    .iter()
                    .take(2)
                    .any(|clip| clip.id == *id)
            });
        }
        let mut hardware_decoder = None;
        let mut look = Look::default();
        // The picture of the source, which picks its grain and scratches.
        let mut number = 0;
        let mut card = None;
        let source = match index.map(|index| &layout.clips[index]) {
            Some(clip) => match &clip.kind {
                ClipKind::Video { source } | ClipKind::Photo { source } => {
                    if self.film.missing.contains(source) {
                        return Err(PictureError::Missing {
                            path: source.clone(),
                        });
                    }
                    if !self.videos.contains_key(&clip.id) {
                        let video = self.open(source)?;
                        self.videos.insert(clip.id, (source.clone(), video));
                    }
                    let (_, video) = self.videos.get_mut(&clip.id).expect("just inserted");
                    let point = clip.content_at(time);
                    look = clip.look;
                    // Grain belongs to the content, so that trimming leaves it as it was.
                    number = Film::frame_of(point);
                    let frame = if key_frame {
                        // A key picture from before the clip's content would show what is
                        // trimmed away.
                        video.key_frame_at(point, clip.content.start)
                    } else {
                        video.frame_at(point)
                    };
                    let frame =
                        frame
                            .and_then(|frame| frame.into_renderable())
                            .ok_or_else(|| PictureError::CannotDecode {
                                path: source.clone(),
                            })?;
                    hardware_decoder = video.hardware();
                    Some((frame, video.orientation()))
                }
                ClipKind::TitleCard(shown) => {
                    self.draw_title(shown);
                    card = Some(shown.background);
                    None
                }
            },
            None => None,
        };
        // Past the end of the film there is nothing to write on.
        let texts = match index {
            Some(_) => self.draw_texts(time + SLACK),
            None => Vec::new(),
        };
        let title = card
            .and(self.title.as_ref())
            .and_then(|title| title.layer.as_ref())
            .map(|layer| (layer, 1.0));
        let texts = texts.iter().filter_map(|(id, opacity)| {
            let layer = self.texts.get(id)?.layer.as_ref()?;
            Some((layer, *opacity))
        });
        let words: Vec<_> = title.into_iter().chain(texts).collect();
        let source = source
            .as_ref()
            .map(|(frame, orientation)| (frame, *orientation));
        let picture = self
            .film
            .machine
            .renderer
            .compose(
                card.unwrap_or_default(),
                source,
                look,
                number,
                &words,
                self.size,
            )
            .map_err(PictureError::Render)?;
        Ok(Picture {
            hardware_decoder,
            ..picture
        })
    }
}

/// Mixes the sound of a film. Stretches that follow each other are the fast case.
pub struct SoundMix {
    film: Film,
    /// `None` for a file without sound.
    audios: HashMap<ClipId, Option<Audio>>,
}

impl SoundMix {
    /// Fills `out` with the sound from sample number `start` on: 48 kHz, left and right
    /// taking turns. Silent where there is no sound, also past the end of the film.
    pub fn read(&mut self, start: u64, out: &mut [f32]) -> Result<(), SoundError> {
        out.fill(0.0);
        let end = start + (out.len() / CHANNELS) as u64;
        let layout = self.film.layout.clone();
        let mut heard = Vec::new();
        let mut missing = None;
        for clip in &layout.clips {
            // Only videos bring sound along.
            let ClipKind::Video { source } = &clip.kind else {
                continue;
            };
            let from = sample_of(clip.start);
            let to = sample_of(clip.end());
            if to <= start || from >= end || self.film.missing.contains(source) {
                continue;
            }
            heard.push(clip.id);
            if let Entry::Vacant(entry) = self.audios.entry(clip.id) {
                let audio = Audio::open(source);
                // A missing file is an error, a file without sound is not.
                if audio.is_none() && !source.is_file() {
                    missing.get_or_insert_with(|| source.clone());
                    continue;
                }
                entry.insert(audio);
            }
            if let Some(Some(audio)) = self.audios.get_mut(&clip.id) {
                let begin = from.max(start);
                let part =
                    (begin - start) as usize * CHANNELS..(to.min(end) - start) as usize * CHANNELS;
                // Where in the source the first of these samples lies.
                let trimmed = sample_of(clip.content_at(clip.start));
                audio.add((trimmed + begin - from) as i64, &mut out[part]);
            }
        }
        self.audios.retain(|id, _| heard.contains(id));
        match missing {
            Some(path) => Err(SoundError { path }),
            None => Ok(()),
        }
    }
}
