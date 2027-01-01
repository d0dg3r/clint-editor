//! A film as it is at one moment, and its pictures and sound in any order.
//! Preview and export both read the film through here.

use crate::animation::Animated;
use crate::frame_rate::{FrameRate, SLACK};
use crate::framing::Borders;
use crate::look::Look;
use crate::loudness::{Gains, Measurements};
use crate::media::audio::SAMPLE_RATE;
use crate::media::decoder::{Decoding, Devices};
use crate::media::frame::{Frame, Orientation};
use crate::media::photos::Photos;
use crate::media::video::{LARGEST_CROPPED_PHOTO, LARGEST_PHOTO, Video};
use crate::mix;
use crate::overlays::PlacedOverlay;
use crate::project::{ClipId, ClipKind, Layout, OverlayId, PlacedClip, TextId, TitleCard};
use crate::quieter::Lowering;
use crate::render::{ClipPicture, Laid, Lettering, Picture, Renderer, Size, Source, Uploaded};
use crate::text::{Colours, Setting, TextFont, TextLayer, TextStyle};
use crate::{Levels, PictureError, ShownPart, SoundMix};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Pictures per second of the preview, whatever the film is exported with (ADR 0002).
/// Playback, stepping and picture numbers without a rate count in these.
pub const PREVIEW_RATE: FrameRate = FrameRate::Thirty;

/// A clip that begins within this time is opened before it is needed.
const OPEN_AHEAD: Duration = Duration::from_secs(1);

/// What one clip contributes to the picture at a moment.
#[derive(Default)]
struct Shot {
    /// The source's picture, for a video or photo.
    frame: Option<(Frame, Orientation)>,
    /// Keeps a photo on the graphics card from picture to picture.
    uploaded: Option<Uploaded>,
    /// The part of the turned picture that is shown, see `Source::part`.
    part: [f32; 4],
    /// Whether the part moves from picture to picture.
    moving: bool,
    borders: Borders,
    look: Look,
    /// The picture of the source, which picks its grain and scratches.
    number: u64,
    /// The title card whose words are drawn, its background, and how its animation moves
    /// the words.
    card: Option<(ClipId, [u8; 3], Animated)>,
    hardware_decoder: Option<&'static str>,
}

impl Shot {
    fn clip_picture<'a>(&'a self, card_words: &'a HashMap<ClipId, Drawn>) -> ClipPicture<'a> {
        ClipPicture {
            background: self
                .card
                .map_or_else(Default::default, |(_, colour, _)| colour),
            source: self.frame.as_ref().map(|(frame, orientation)| Source {
                frame,
                orientation: *orientation,
                part: self.part,
                moving: self.moving,
                uploaded: self.uploaded.as_ref(),
                borders: self.borders,
                look: self.look,
                number: self.number,
            }),
            words: self.card.and_then(|(id, _, animated)| {
                let layer = card_words.get(&id)?.layer.as_ref()?;
                Some(Lettering {
                    layer,
                    animated,
                    opacity: 1.0,
                })
            }),
        }
    }
}

/// What all readers of a film share.
pub(crate) struct Machine {
    pub(crate) loudness: Measurements,
    /// Also used for thumbnails.
    pub renderer: Arc<Renderer>,
    pub devices: Mutex<Devices>,
    /// Photos decoded a short while ago.
    pub photos: Arc<Photos>,
    pub decoding: Decoding,
}

/// The film at one moment. Later edits do not change it, so it can be read on any thread.
#[derive(Clone)]
pub struct Film {
    pub(crate) layout: Arc<Layout>,
    /// The originals that were not there; their clips have neither picture nor sound.
    pub(crate) missing: Arc<HashSet<PathBuf>>,
    /// What each evened clip and sound is heard with, as far as it was known.
    pub(crate) gains: Arc<Gains>,
    /// Where the sounds that give way to speech are quieter, as far as it was known.
    pub(crate) lowering: Arc<Lowering>,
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
            && self.gains == other.gains
            && self.lowering == other.lowering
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
                        measured: None,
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

    /// This film for choosing the part of a clip that is shown: the clip's whole picture,
    /// turned and looking as in the film, with black beside it and nothing over it. Its
    /// times are those of the film.
    pub fn choosing_part(&self, clip: ClipId) -> Film {
        let mut layout = (*self.layout).clone();
        layout.clips.retain(|placed| placed.id == clip);
        for clip in &mut layout.clips {
            clip.shown = ShownPart::WHOLE;
            clip.movement = None;
            clip.borders = Borders::Black;
            clip.transition = None;
            // No other clip takes over in the last moment.
            clip.length += SLACK;
        }
        layout.texts.clear();
        layout.overlays.clear();
        Film {
            layout: Arc::new(layout),
            ..self.clone()
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn length(&self) -> Duration {
        self.layout.length
    }

    /// How many pictures the preview of the film has.
    pub fn frames(&self) -> u64 {
        PREVIEW_RATE.frames_in(self.length())
    }

    /// The film time of picture number `frame` of the preview, counted from zero.
    pub fn frame_time(frame: u64) -> Duration {
        PREVIEW_RATE.frame_time(frame)
    }

    /// The number of the preview's picture that is shown at `time`.
    pub fn frame_of(time: Duration) -> u64 {
        PREVIEW_RATE.frame_of(time)
    }

    /// How many samples per channel the film's sound has.
    pub fn samples(&self) -> u64 {
        sample_of(self.length())
    }

    /// This film with every loudness known that it needs, waiting for what is still being
    /// measured. The error is a file whose loudness cannot be measured. Returns early, with
    /// what is known, once `cancel` is set.
    pub(crate) fn with_every_loudness(&self, cancel: &AtomicBool) -> Result<Film, PathBuf> {
        let loudness = &self.machine.loudness;
        loudness.finish(&self.layout, mix::talkers(self), cancel)?;
        Ok(Film {
            gains: Arc::new(loudness.gains(&self.layout, &self.missing)),
            ..self.clone()
        }
        .lowered())
    }

    /// This film with the speech found that its quieter sounds give way to. It follows
    /// from the gains, so it comes after them.
    pub(crate) fn lowered(self) -> Film {
        Film {
            lowering: Arc::new(mix::lowering(&self)),
            ..self
        }
    }

    /// The pictures of the film in `size`, with their own decoders.
    pub fn pictures(&self, size: Size) -> Pictures {
        Pictures {
            film: self.clone(),
            size,
            preview: false,
            videos: HashMap::new(),
            card_words: HashMap::new(),
            overlays: HashMap::new(),
            texts: HashMap::new(),
            unopenable: HashSet::new(),
        }
    }

    /// The mixed sound of the film, independent of any output device.
    pub fn sound(&self) -> SoundMix {
        SoundMix::new(self.clone())
    }

    /// The clip shown at a film time, during a transition the one that started later.
    fn clip_at(&self, time: Duration) -> Option<usize> {
        let time = time + SLACK;
        self.layout
            .clips
            .iter()
            .rposition(|clip| time >= clip.start && time < clip.end())
    }
}

/// How long the longer side of a photo is to be kept, so that a `share` of it still has
/// the pixels of a whole photo, on a device that takes pictures up to `limit`.
fn photo_within(share: f32, limit: u32) -> u32 {
    let wanted = (LARGEST_PHOTO as f32 / share).ceil() as u32;
    wanted.min(LARGEST_CROPPED_PHOTO.min(limit).max(LARGEST_PHOTO))
}

/// The shorter side of a clip's shown part, as a share of the picture's.
fn shown_share(clip: &PlacedClip) -> f32 {
    let [_, _, width, height] = clip.shown.fractions();
    width.min(height)
}

/// The film time of the last picture of a film of this length, as the preview shows it.
/// The export shows that moment too, at either rate.
pub(crate) fn last_picture(length: Duration) -> Duration {
    Film::frame_time(PREVIEW_RATE.frames_in(length).saturating_sub(1))
}

/// The number of the sample at a film time.
pub(crate) fn sample_of(time: Duration) -> u64 {
    ((time.as_nanos() * u128::from(SAMPLE_RATE) + 500_000_000) / 1_000_000_000) as u64
}

/// Composes pictures of a film. Times that go forwards are the fast case.
pub struct Pictures {
    film: Film,
    size: Size,
    /// Preview copies a smaller picture; export keeps the source as it is.
    preview: bool,
    videos: HashMap<ClipId, OfClip>,
    /// The same for the overlays that are shown or soon will be.
    overlays: HashMap<OverlayId, (PathBuf, Video)>,
    /// The words of the title cards shown last, which their next picture shows again.
    card_words: HashMap<ClipId, Drawn>,
    /// The same for the texts over the picture that are shown.
    texts: HashMap<TextId, Drawn>,
    /// Originals that `prepare` could not open, so that it does not try them on and on.
    unopenable: HashSet<PathBuf>,
}

/// The decoder of a clip, and what goes with it.
struct OfClip {
    source: PathBuf,
    video: Video,
    /// A photo's picture on the graphics card, where it stays from picture to picture.
    uploaded: Uploaded,
}

impl OfClip {
    fn new(source: &Path, video: Video) -> OfClip {
        OfClip {
            source: source.to_owned(),
            video,
            uploaded: Uploaded::default(),
        }
    }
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
    colours: Colours,
    font: TextFont,
    typed: Option<usize>,
    size: Size,
    layer: Option<TextLayer>,
}

impl Drawn {
    fn shows(&self, setting: &Setting<'_>, size: Size) -> bool {
        self.words == setting.words
            && self.style == setting.style
            && self.position == setting.position
            && self.scale == setting.scale
            && self.colours == setting.colours
            && self.font == setting.font
            && self.typed == setting.typed
            && self.size == size
    }

    fn new(renderer: &Renderer, setting: &Setting<'_>, size: Size) -> Drawn {
        Drawn {
            words: setting.words.to_owned(),
            style: setting.style,
            position: setting.position,
            scale: setting.scale,
            colours: setting.colours,
            font: setting.font,
            typed: setting.typed,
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
        self.videos.retain(|id, OfClip { source, .. }| {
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
        self.unopenable.clear();
    }

    pub fn set_size(&mut self, size: Size) {
        self.size = size;
        self.fit_videos();
    }

    /// The preview: a source larger than the picture is made smaller on the graphics
    /// card before it is copied. Export does not call this.
    pub(crate) fn for_preview(&mut self) {
        self.preview = true;
        self.fit_videos();
    }

    fn fit_videos(&mut self) {
        let largest = self.largest(1.0);
        for OfClip { video, .. } in self.videos.values_mut() {
            video.show_within(largest);
        }
        for (_, video) in self.overlays.values_mut() {
            video.show_within(largest);
        }
    }

    /// The longest side the preview copies of a source, of whose shorter side only this
    /// share is shown: what is seen keeps as many pixels. `None` for export.
    fn largest(&self, share: f32) -> Option<u32> {
        let longer = self.size.width.max(self.size.height) as f32;
        self.preview.then(|| (longer / share).ceil() as u32)
    }

    fn fit(&self, video: &mut Video) {
        video.show_within(self.largest(1.0));
    }

    /// Picture number `frame` of the preview. Black where there is no clip.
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
            && let Some(mut video) = self.open_ahead(source, self.kept(&clip))
        {
            video.show_within(self.largest(shown_share(&clip)));
            // Reading the first picture now also warms up the decoder.
            video.frame_at(clip.content.start);
            self.videos.insert(clip.id, OfClip::new(source, video));
        }
        let layout = self.film.layout.clone();
        for overlay in &layout.overlays {
            if overlay.start > time
                && overlay.start <= time + OPEN_AHEAD
                && !self.film.missing.contains(&overlay.source)
                && !self.overlays.contains_key(&overlay.id)
                && let Some(mut video) = self.open_ahead(&overlay.source, LARGEST_PHOTO)
            {
                self.fit(&mut video);
                video.frame_at(Duration::ZERO);
                self.overlays
                    .insert(overlay.id, (overlay.source.clone(), video));
            }
        }
    }

    /// Opens a video before it is needed, once: a failure shows where it is needed.
    fn open_ahead(&mut self, source: &Path, within: u32) -> Option<Video> {
        if self.unopenable.contains(source) {
            return None;
        }
        let video = self.open_within(source, within).ok();
        if video.is_none() {
            self.unopenable.insert(source.to_owned());
        }
        video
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
                let mut video = self.open(&overlay.source)?;
                self.fit(&mut video);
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
            let orientation = video.orientation();
            if video.failed() {
                // Opened again next time.
                self.overlays.remove(&overlay.id);
                return Err(PictureError::CannotRead {
                    path: overlay.source.clone(),
                });
            }
            let frame = frame
                .and_then(|frame| frame.into_renderable())
                .ok_or_else(|| PictureError::CannotDecode {
                    path: overlay.source.clone(),
                })?;
            shown.push(Decoded {
                frame,
                orientation,
                rect: overlay.area_in(self.size),
                opacity,
            });
        }
        Ok(shown)
    }

    /// Draws the words of a title card, unless they are drawn already.
    fn draw_card(&mut self, id: ClipId, card: &TitleCard, typed: Option<usize>) {
        let setting = Setting {
            typed,
            ..card.setting()
        };
        let size = self.size;
        if !self
            .card_words
            .get(&id)
            .is_some_and(|t| t.shows(&setting, size))
        {
            let renderer = &self.film.machine.renderer;
            self.card_words
                .insert(id, Drawn::new(renderer, &setting, size));
        }
    }

    /// Draws the texts shown at a film time, and says how opaque each is and how its
    /// animation moves it, from back to front.
    fn draw_texts(&mut self, time: Duration) -> Vec<(TextId, f32, Animated)> {
        let layout = self.film.layout.clone();
        let size = self.size;
        let mut shown = Vec::new();
        for text in &layout.texts {
            let opacity = text.opacity_at(time);
            if opacity <= 0.0 {
                continue;
            }
            let animated = text.animated_at(time);
            let setting = Setting {
                typed: animated.typed,
                ..text.text.setting()
            };
            if !self
                .texts
                .get(&text.id)
                .is_some_and(|t| t.shows(&setting, size))
            {
                let renderer = &self.film.machine.renderer;
                self.texts
                    .insert(text.id, Drawn::new(renderer, &setting, size));
            }
            shown.push((text.id, opacity, animated));
        }
        self.texts
            .retain(|id, _| shown.iter().any(|(shown, ..)| shown == id));
        shown
    }

    fn open(&self, source: &Path) -> Result<Video, PictureError> {
        self.open_within(source, LARGEST_PHOTO)
    }

    /// How long a photo shown as `clip` is to be kept.
    fn kept(&self, clip: &PlacedClip) -> u32 {
        let limit = self.film.machine.renderer.largest_picture();
        photo_within(shown_share(clip), limit)
    }

    /// Opens a source, keeping a photo up to `within` on its longer side.
    fn open_within(&self, source: &Path, within: u32) -> Result<Video, PictureError> {
        let machine = &self.film.machine;
        let mut devices = machine
            .devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let photos = Some(&machine.photos);
        Video::open_within(source, machine.decoding, &mut devices, within, photos).map_err(|_| {
            PictureError::CannotDecode {
                path: source.to_owned(),
            }
        })
    }

    fn compose(&mut self, time: Duration, key_frame: bool) -> Result<Picture, PictureError> {
        let layout = self.film.layout.clone();
        let index = self.film.clip_at(time);
        // The clip before, while it is still changing into this one.
        let leaving = index
            .and_then(|index| index.checked_sub(1))
            .filter(|&before| time + SLACK < layout.clips[before].end());
        // Decoders cost memory, on the graphics card too: keep those of what is shown and
        // of the clip that follows.
        if let Some(index) = index {
            let kept = &layout.clips[leaving.unwrap_or(index)..];
            let count = if leaving.is_some() { 3 } else { 2 };
            self.videos
                .retain(|id, _| kept.iter().take(count).any(|clip| clip.id == *id));
        }
        let before = leaving
            .map(|before| self.shot(&layout.clips[before], time, key_frame))
            .transpose()?;
        let shot = match index {
            Some(index) => self.shot(&layout.clips[index], time, key_frame)?,
            None => Shot::default(),
        };
        self.card_words.retain(|id, _| {
            [before.as_ref(), Some(&shot)]
                .into_iter()
                .flatten()
                .any(|shot| shot.card.is_some_and(|(card, ..)| card == *id))
        });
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
        let texts = texts.iter().filter_map(|&(id, opacity, animated)| {
            let layer = self.texts.get(&id)?.layer.as_ref()?;
            Some(Lettering {
                layer,
                animated,
                opacity,
            })
        });
        let renderer = &self.film.machine.renderer;
        let own = shot.clip_picture(&self.card_words);
        let transition = leaving.and_then(|before| layout.clips[before].transition);
        let texts: Vec<_> = texts.collect();
        let picture = match (before.as_ref(), transition, index) {
            (Some(before), Some(transition), Some(index)) => {
                let into = time.saturating_sub(layout.clips[index].start);
                let progress = into.as_secs_f32() / transition.length.as_secs_f32();
                renderer.transition(
                    before.clip_picture(&self.card_words),
                    own,
                    transition.kind,
                    progress,
                    &laid,
                    &texts,
                    self.size,
                )
            }
            _ => renderer.compose(own, &laid, &texts, self.size),
        };
        if picture.is_err() {
            // What is on the card may be what is wrong, or what fills it.
            for clip in self.videos.values_mut() {
                clip.uploaded = Uploaded::default();
            }
        }
        let picture = picture.map_err(PictureError::Render)?;
        Ok(Picture {
            hardware_decoder: shot.hardware_decoder,
            ..picture
        })
    }

    /// Reads what a clip shows at a film time.
    fn shot(
        &mut self,
        clip: &PlacedClip,
        time: Duration,
        key_frame: bool,
    ) -> Result<Shot, PictureError> {
        match &clip.kind {
            ClipKind::Video { source } | ClipKind::Photo { source } => {
                if self.film.missing.contains(source) {
                    return Err(PictureError::Missing {
                        path: source.clone(),
                    });
                }
                let within = self.kept(clip);
                // A photo kept too small for the part that is now shown is read anew.
                let held = self.videos.get(&clip.id);
                if held.is_none_or(|held| held.video.holds_less_than(within)) {
                    let video = self.open_within(source, within)?;
                    self.videos.insert(clip.id, OfClip::new(source, video));
                }
                let largest = self.largest(shown_share(clip));
                let OfClip {
                    video, uploaded, ..
                } = self.videos.get_mut(&clip.id).expect("just inserted");
                video.show_within(largest);
                let uploaded = video.is_photo().then(|| uploaded.clone());
                let point = clip.content_at(time);
                let frame = if key_frame {
                    // A key picture from before the clip's content would show what is
                    // trimmed away.
                    video.key_frame_at(point, clip.content.start)
                } else {
                    video.frame_at(point)
                };
                let hardware_decoder = video.hardware();
                let orientation = video.orientation().turned(clip.rotation);
                if video.failed() {
                    self.videos.remove(&clip.id);
                    return Err(PictureError::CannotRead {
                        path: source.clone(),
                    });
                }
                let frame = frame
                    .and_then(|frame| frame.into_renderable())
                    .ok_or_else(|| PictureError::CannotDecode {
                        path: source.clone(),
                    })?;
                Ok(Shot {
                    hardware_decoder,
                    frame: Some((frame, orientation)),
                    uploaded,
                    part: clip.seen_at(time),
                    moving: clip.movement.is_some(),
                    borders: clip.borders,
                    look: clip.look,
                    // Grain belongs to the content, so that trimming leaves it as it was.
                    number: Film::frame_of(point),
                    card: None,
                })
            }
            ClipKind::TitleCard(card) => {
                let animated = clip.words_animated_at(card, time);
                self.draw_card(clip.id, card, animated.typed);
                Ok(Shot {
                    card: Some((clip.id, card.background, animated)),
                    ..Shot::default()
                })
            }
        }
    }
}
