//! A film as it is at one moment, and its pictures and sound in any order.
//! Preview and export both read the film through here.

use crate::framing::Borders;
use crate::look::Look;
use crate::media::audio::SAMPLE_RATE;
use crate::media::decoder::{Decoding, Devices};
use crate::media::frame::{Frame, Orientation};
use crate::media::video::Video;
use crate::overlays::PlacedOverlay;
use crate::project::{ClipId, ClipKind, Layout, OverlayId, PlacedClip, TextId, TitleCard};
use crate::render::{Laid, Picture, Renderer, Size, Source};
use crate::text::{Setting, TextLayer, TextStyle};
use crate::{Levels, PictureError, SoundMix};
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

impl Film {
    /// Whether both sound the same and differ at most in the looks of clips, in texts and
    /// in what is only seen of overlays.
    pub(crate) fn same_but_looks(&self, other: &Film) -> bool {
        let same_but_look = |(a, b): (&PlacedClip, &PlacedClip)| {
            let mut a = a.clone();
            a.look = b.look;
            a == *b
        };
        let (mine, theirs) = (&self.layout.clips, &other.layout.clips);
        self.same_project(other)
            && self.layout.aspect_ratio == other.layout.aspect_ratio
            && mine.len() == theirs.len()
            && mine.iter().zip(theirs).all(same_but_look)
            && self.layout.sounds == other.layout.sounds
            && (self.layout.overlays.iter().filter_map(PlacedOverlay::heard)).eq(other
                .layout
                .overlays
                .iter()
                .filter_map(PlacedOverlay::heard))
            && self.missing == other.missing
    }

    /// Whether both look and sound the same.
    pub(crate) fn same_as(&self, other: &Film) -> bool {
        self.same_but_looks(other)
            && self.layout.clips == other.layout.clips
            && self.layout.texts == other.layout.texts
            && self.layout.overlays == other.layout.overlays
    }

    /// Whether both look the same, however they sound.
    pub(crate) fn same_pictures(&self, other: &Film) -> bool {
        // Everything of a clip but how loud it is, so that new fields count by themselves.
        let seen = |film: &Film| -> Vec<(PlacedClip, bool)> {
            let clips = film.layout.clips.iter();
            clips
                .map(|clip| {
                    let silent = PlacedClip {
                        levels: Levels::default(),
                        ..clip.clone()
                    };
                    (
                        silent,
                        clip.source().is_some_and(|s| film.missing.contains(s)),
                    )
                })
                .collect()
        };
        let overlays = |film: &Film| -> Vec<(PlacedOverlay, bool)> {
            let overlays = film.layout.overlays.iter();
            overlays
                .map(|overlay| {
                    let mut silent = overlay.clone();
                    silent.settings.volume = 100;
                    (silent, film.missing.contains(&overlay.source))
                })
                .collect()
        };
        self.same_project(other)
            && self.layout.aspect_ratio == other.layout.aspect_ratio
            && seen(self) == seen(other)
            && overlays(self) == overlays(other)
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
            overlays: HashMap::new(),
            texts: HashMap::new(),
        }
    }

    /// The mixed sound of the film, independent of any output device.
    pub fn sound(&self) -> SoundMix {
        SoundMix::new(self.clone())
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
    /// The same for the overlays that are shown or soon will be.
    overlays: HashMap<OverlayId, (PathBuf, Video)>,
    /// The words of the title card drawn last, which its next picture shows again.
    title: Option<Drawn>,
    /// The same for the texts over the picture that are shown.
    texts: HashMap<TextId, Drawn>,
}

/// The picture of an overlay, and where it goes.
struct Decoded {
    frame: Frame,
    orientation: Orientation,
    rect: [f32; 4],
    opacity: f32,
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
        self.overlays.retain(|id, (source, _)| {
            same_project
                && film
                    .layout
                    .overlays
                    .iter()
                    .any(|overlay| overlay.id == *id && overlay.source == *source)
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
        let layout = self.film.layout.clone();
        for overlay in &layout.overlays {
            if overlay.start > time
                && overlay.start <= time + OPEN_AHEAD
                && !self.film.missing.contains(&overlay.source)
                && !self.overlays.contains_key(&overlay.id)
                && let Ok(mut video) = self.open(&overlay.source)
            {
                video.frame_at(Duration::ZERO);
                self.overlays
                    .insert(overlay.id, (overlay.source.clone(), video));
            }
        }
    }

    /// Decodes the pictures of the overlays shown at a film time, from back to front, and
    /// says where each lies and how opaque it is. One whose file is missing is left out.
    fn decode_overlays(
        &mut self,
        time: Duration,
        key_frame: bool,
    ) -> Result<Vec<Decoded>, PictureError> {
        let layout = self.film.layout.clone();
        // Decoders cost memory: keep those of what is shown or about to be.
        self.overlays.retain(|id, _| {
            layout.overlays.iter().any(|overlay| {
                overlay.id == *id && overlay.end() > time && overlay.start <= time + OPEN_AHEAD
            })
        });
        let mut shown = Vec::new();
        for overlay in &layout.overlays {
            let opacity = overlay.opacity_at(time + SLACK);
            if opacity <= 0.0 || self.film.missing.contains(&overlay.source) {
                continue;
            }
            if !self.overlays.contains_key(&overlay.id) {
                let video = self.open(&overlay.source)?;
                self.overlays
                    .insert(overlay.id, (overlay.source.clone(), video));
            }
            let (_, video) = self.overlays.get_mut(&overlay.id).expect("just inserted");
            let point = time.saturating_sub(overlay.start);
            let frame = if key_frame {
                video.key_frame_at(point, Duration::ZERO)
            } else {
                video.frame_at(point)
            };
            let frame = frame
                .and_then(|frame| frame.into_renderable())
                .ok_or_else(|| PictureError::CannotDecode {
                    path: overlay.source.clone(),
                })?;
            shown.push(Decoded {
                frame,
                orientation: video.orientation(),
                rect: overlay.area(layout.aspect_ratio),
                opacity,
            });
        }
        Ok(shown)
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
        let mut borders = Borders::default();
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
                    borders = clip.borders;
                    Some((frame, video.orientation().turned(clip.rotation)))
                }
                ClipKind::TitleCard(shown) => {
                    self.draw_title(shown);
                    card = Some(shown.background);
                    None
                }
            },
            None => None,
        };
        // Past the end of the film there is nothing to lay or write on.
        let overlays = match index {
            Some(_) => self.decode_overlays(time, key_frame)?,
            None => Vec::new(),
        };
        let laid: Vec<_> = overlays
            .iter()
            .map(|overlay| Laid {
                frame: &overlay.frame,
                orientation: overlay.orientation,
                rect: overlay.rect,
                opacity: overlay.opacity,
            })
            .collect();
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
        let source = source.as_ref().map(|(frame, orientation)| Source {
            frame,
            orientation: *orientation,
            borders,
            look,
            number,
        });
        let picture = self
            .film
            .machine
            .renderer
            .compose(card.unwrap_or_default(), source, &laid, &words, self.size)
            .map_err(PictureError::Render)?;
        Ok(Picture {
            hardware_decoder,
            ..picture
        })
    }
}
