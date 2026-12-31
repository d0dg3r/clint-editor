//! Plays a film: composes pictures ahead on one thread, mixes the sound on another, and
//! takes the time from the sound that was actually pulled. So picture and sound stay
//! together whatever the device does.

use crate::film::{Film, Pictures, sample_of};
use crate::media::audio::{CHANNELS, SAMPLE_RATE};
use crate::render::{Picture, Size};
use crate::{PictureError, PreviewQuality, SoundError, SoundMix};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How many composed pictures are kept ready.
const PICTURES_AHEAD: usize = 6;
/// How much sound is mixed ahead, in samples per channel.
const SOUND_AHEAD: u64 = SAMPLE_RATE as u64 / 2;
/// How much sound is mixed at once.
const SOUND_PIECE: u64 = SAMPLE_RATE as u64 / 20;
/// How much of the sound mixed ahead is still played after the sound was changed, so that
/// there is no gap while it is mixed anew.
const SOUND_KEPT: usize = SAMPLE_RATE as usize / 20;
/// Playback begins when this much sound and the first picture are ready.
const SOUND_TO_START: u64 = SAMPLE_RATE as u64 / 10;

/// A picture that is to be shown now.
#[derive(Debug)]
pub struct Shown {
    /// The film time the picture belongs to.
    pub time: Duration,
    /// `false` for a key frame that only stands in for the picture at `time`.
    pub exact: bool,
    pub picture: Result<Picture, PictureError>,
}

/// How smoothly playback has run since the last reset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Statistics {
    /// Pictures handed out during playback.
    pub shown: u64,
    /// Pictures whose time passed without them being handed out.
    pub dropped: u64,
    /// The longest time between two pictures during playback.
    pub longest_gap: Duration,
}

/// Plays one film. Call `take_picture` often, at least as often as pictures should change,
/// and let a sound device pull from `sound_feed`.
pub struct Player {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

/// The side of the player that a sound device reads from. Cheap to clone.
#[derive(Clone)]
pub struct SoundFeed(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
    }
}

struct State {
    film: Film,
    /// The size of a picture in full quality. Stills are composed in it, and pictures of
    /// playback unless `quality` reduces it.
    size: Size,
    /// `None` while playback keeps to full quality.
    quality: Option<PreviewQuality>,
    /// Whether the last picture handed out was smaller than full quality.
    reduced: bool,
    /// Counts changes of the film. Threads drop what they made for an older one.
    version: u64,
    /// Counts changes that are only heard.
    sound_version: u64,
    /// Counts changes of looks alone, which only the pictures care about.
    looks: u64,
    /// Counts jumps and starts. Work in progress for an older one is dropped.
    run: u64,
    quit: bool,
    playing: bool,
    /// Where the playhead stands while not playing, and where playback began.
    position: Duration,

    /// The still picture that is wanted next.
    wanted: Option<Wanted>,
    /// Whether a still picture is being composed.
    composing_still: bool,
    still: Option<Shown>,

    /// The number of the last picture of playback handed out since the last jump.
    handed: Option<u64>,

    /// Composed pictures for playback, in order of their frame numbers.
    ahead: VecDeque<(u64, Result<Picture, PictureError>)>,
    next_frame: u64,

    /// Mixed sound that no device has taken yet.
    mixed: VecDeque<f32>,
    /// The sample number up to which sound is mixed.
    mixed_to: u64,
    /// The sample number the device gets next.
    pulled: u64,
    /// The last pull: when, how many samples, and how long until they are heard.
    last_pull: Option<(Instant, u64, Duration)>,
    sound_error: Option<SoundError>,

    statistics: Statistics,
    /// The first frame that is neither shown nor counted as dropped.
    uncounted: u64,
    last_shown: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Wanted {
    time: Duration,
    /// Which pictures to make: the key picture, the exact one, or first one then the other.
    key: bool,
    exact: bool,
}

impl State {
    /// The film time that is being heard.
    fn clock(&self) -> Duration {
        let Some((at, count, latency)) = self.last_pull.filter(|_| self.playing) else {
            return self.position;
        };
        let samples = |time: Duration| sample_of(time) as i64;
        let heard = self.pulled as i64 - count as i64 - samples(latency) + samples(at.elapsed());
        let heard = heard.clamp(sample_of(self.position) as i64, self.pulled as i64);
        time_of(heard as u64)
    }

    /// The film time of the picture that is shown: during playback, the one handed out
    /// last, which the clock may have run past.
    fn shown_time(&self) -> Duration {
        let handed = self.handed.filter(|_| self.playing);
        handed.map_or(self.position, Film::frame_time)
    }

    /// Goes on with a film that only sounds different: what was mixed ahead is mixed anew.
    fn change_sound(&mut self, film: Film) {
        self.film = film;
        self.sound_version += 1;
        let kept = (self.mixed.len() / CHANNELS).min(SOUND_KEPT);
        self.mixed.truncate(kept * CHANNELS);
        self.mixed_to = self.pulled + kept as u64;
    }

    /// Stops at the end of the film.
    fn stop_at_end(&mut self) {
        if self.playing && self.clock() >= time_of(self.film.samples()) {
            self.position = self.film.length();
            // No picture follows that would count the ones missed at the end.
            self.statistics.dropped += self.film.frames().saturating_sub(self.uncounted);
            self.stop_playing();
        }
    }

    /// Ends playback at `position`. A picture that was composed smaller gives way to one
    /// in full quality.
    fn stop_playing(&mut self) {
        self.playing = false;
        if std::mem::take(&mut self.reduced) {
            self.wanted = Some(self.still_at(false, true));
        }
    }

    /// The size pictures of playback are composed in.
    fn playback_size(&self) -> Size {
        match &self.quality {
            Some(quality) => quality.reduce(self.size),
            None => self.size,
        }
    }

    /// Begins or goes on playing at `position`: everything made ahead is for elsewhere.
    fn restart(&mut self) {
        self.run += 1;
        let sample = sample_of(self.position);
        self.ahead.clear();
        self.mixed.clear();
        self.mixed_to = sample;
        self.pulled = sample;
        self.last_pull = None;
        self.handed = None;
        self.next_frame = Film::frame_of(self.position);
        self.uncounted = self.next_frame;
        self.last_shown = None;
        self.reduced = false;
        if let Some(quality) = &mut self.quality {
            quality.start();
        }
    }

    /// Whether enough is made ahead for playback to begin or go on.
    fn ready(&self) -> bool {
        let sound = self.mixed_to - self.pulled;
        let to_the_end = self.mixed_to >= self.film.samples();
        // Once it runs, the picture never holds the sound back.
        let picture = !self.ahead.is_empty() || self.next_frame >= self.film.frames();
        self.last_pull.is_some() || (picture && (sound >= SOUND_TO_START || to_the_end))
    }
}

fn time_of(sample: u64) -> Duration {
    Duration::from_nanos(sample * 1_000_000_000 / u64::from(SAMPLE_RATE))
}

impl Player {
    /// A paused player at the start of `film`, composing pictures in `size`.
    pub fn new(film: Film, size: Size) -> Player {
        let mut pictures = film.pictures(size);
        pictures.for_preview();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                film,
                size,
                quality: None,
                reduced: false,
                version: 0,
                sound_version: 0,
                looks: 0,
                run: 0,
                quit: false,
                playing: false,
                position: Duration::ZERO,
                wanted: None,
                composing_still: false,
                still: None,
                handed: None,
                ahead: VecDeque::new(),
                next_frame: 0,
                mixed: VecDeque::new(),
                mixed_to: 0,
                pulled: 0,
                last_pull: None,
                sound_error: None,
                statistics: Statistics::default(),
                uncounted: 0,
                last_shown: None,
            }),
            changed: Condvar::new(),
        });
        let for_pictures = shared.clone();
        let for_sound = shared.clone();
        Player {
            threads: vec![
                std::thread::spawn(move || compose_pictures(&for_pictures, pictures)),
                std::thread::spawn(move || mix_sound(&for_sound)),
            ],
            shared,
        }
    }

    pub fn sound_feed(&self) -> SoundFeed {
        SoundFeed(self.shared.clone())
    }

    /// Changes the state and wakes the threads.
    fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let result = change(&mut self.shared.lock());
        self.shared.changed.notify_all();
        result
    }

    /// Takes over an edited film and returns whether the picture at the playhead has to
    /// be asked for again. An edit pauses playback; the playhead stays, unless the film
    /// ends before it. In another project it goes to the start.
    ///
    /// A change of looks alone does not pause: playback and its sound go on, and the
    /// pictures that follow have the new look. Nor does a change that is only heard, such
    /// as of a volume or of a sound: it is heard at once.
    pub fn set_film(&mut self, film: Film) -> bool {
        self.change(|state| {
            if film.same_as(&state.film) {
                return false;
            }
            if film.same_pictures(&state.film) {
                state.change_sound(film);
                return false;
            }
            // Counted apart from other changes: the sound stays, and a picture that is being
            // made is still shown, so that the preview follows a slider while it is dragged.
            if film.same_but_looks(&state.film) {
                state.film = film;
                state.looks += 1;
                if !state.playing {
                    return true;
                }
                // The pictures made ahead still look as before.
                state.ahead.clear();
                state.next_frame = Film::frame_of(state.clock());
                state.uncounted = state.next_frame;
                return false;
            }
            state.position = if film.same_project(&state.film) {
                state.shown_time().min(film.length())
            } else {
                Duration::ZERO
            };
            state.playing = false;
            state.film = film;
            state.version += 1;
            state.restart();
            state.wanted = None;
            state.still = None;
            true
        })
    }

    /// Lets the pictures of playback get smaller while pictures are dropped, and larger
    /// again when there is room, see `PreviewQuality`. Stills stay in full quality.
    pub fn adapt_quality(&mut self) {
        self.shared.lock().quality = Some(PreviewQuality::default());
    }

    /// The size playback composes its pictures in at the moment.
    pub fn playback_size(&self) -> Size {
        self.shared.lock().playback_size()
    }

    /// Composes pictures in another size from now on, for a film of another aspect ratio.
    /// Playback and its sound go on; while paused, `show` asks for the picture anew.
    pub fn set_size(&mut self, size: Size) {
        self.change(|state| {
            if size == state.size {
                return;
            }
            state.size = size;
            state.version += 1;
            state.still = None;
            if state.playing {
                // The pictures made ahead have the old shape.
                state.ahead.clear();
                state.next_frame = Film::frame_of(state.clock());
                state.uncounted = state.next_frame;
            }
        });
    }

    pub fn length(&self) -> Duration {
        self.shared.lock().film.length()
    }

    /// Where the playhead stands: during playback, the film time that is being heard.
    pub fn position(&self) -> Duration {
        let mut state = self.shared.lock();
        state.stop_at_end();
        state.clock()
    }

    pub fn is_playing(&self) -> bool {
        let mut state = self.shared.lock();
        state.stop_at_end();
        state.playing
    }

    /// Plays from the playhead, or from the start if it stands at the end.
    pub fn play(&mut self) {
        self.change(|state| {
            if state.playing || state.film.frames() == 0 {
                return;
            }
            if Film::frame_of(state.position) >= state.film.frames() {
                state.position = Duration::ZERO;
            }
            state.wanted = None;
            state.still = None;
            state.playing = true;
            state.restart();
        });
    }

    /// Plays on from the playhead, as after dragging it. Unlike `play` it stays paused at
    /// the end instead of starting over.
    pub fn resume(&mut self) {
        let at_end = {
            let state = self.shared.lock();
            Film::frame_of(state.position) >= state.film.frames()
        };
        if !at_end {
            self.play();
        }
    }

    /// Stops on the picture that is shown, so that a cut made here is a cut there.
    pub fn pause(&mut self) {
        self.change(|state| {
            state.stop_at_end();
            if state.playing {
                state.position = state.shown_time();
                // None since the last jump: the one on screen is from elsewhere.
                if state.handed.is_none() {
                    state.wanted = Some(state.still_at(false, true));
                }
                state.stop_playing();
            }
        });
    }

    /// Where the playhead stands for what is seen: while playing, the film time of the
    /// picture that is shown, which is where a pause stops and an edit cuts.
    pub fn shown_time(&self) -> Duration {
        let mut state = self.shared.lock();
        state.stop_at_end();
        state.shown_time()
    }

    /// Moves the playhead, for a click or the end of a drag. While playing, playback goes
    /// on from there. While paused, a key picture follows at once and the exact one after.
    pub fn seek(&mut self, time: Duration) {
        self.change(|state| {
            state.position = time.min(state.film.length());
            state.still = None;
            if state.playing {
                state.restart();
            } else {
                state.wanted = Some(state.still_at(true, true));
            }
        });
    }

    /// Moves the playhead while it is being dragged: pauses and shows key pictures only.
    pub fn scrub(&mut self, time: Duration) {
        self.change(|state| {
            state.playing = false;
            state.position = time.min(state.film.length());
            state.wanted = Some(state.still_at(true, false));
        });
    }

    /// Moves the playhead and shows the exact picture there right away, for after an
    /// edit. Pauses.
    pub fn show(&mut self, time: Duration) {
        self.change(|state| {
            state.playing = false;
            state.position = time.min(state.film.length());
            state.still = None;
            state.wanted = Some(state.still_at(false, true));
        });
    }

    /// The picture to show now, once. `None` while the last one stays up.
    pub fn take_picture(&mut self) -> Option<Shown> {
        self.change(|state| {
            state.stop_at_end();
            if !state.playing {
                return state.still.take();
            }
            state.last_pull?;
            let due = Film::frame_of(state.clock());
            let mut newest = None;
            while state.ahead.front().is_some_and(|&(frame, _)| frame <= due) {
                newest = state.ahead.pop_front();
            }
            let (frame, picture) = newest?;
            let now = Instant::now();
            let dropped = frame.saturating_sub(state.uncounted);
            let full = state.size;
            state.reduced = picture.as_ref().is_ok_and(|picture| picture.size != full);
            if let Some(quality) = &mut state.quality {
                quality.picture(dropped);
            }
            let statistics = &mut state.statistics;
            statistics.shown += 1;
            statistics.dropped += dropped;
            if let Some(last) = state.last_shown {
                statistics.longest_gap = statistics.longest_gap.max(now - last);
            }
            state.uncounted = frame + 1;
            state.handed = Some(frame);
            state.last_shown = Some(now);
            Some(Shown {
                time: Film::frame_time(frame),
                exact: true,
                picture,
            })
        })
    }

    /// Whether another picture is on its way without any further request.
    pub fn is_busy(&self) -> bool {
        let state = self.shared.lock();
        state.playing || state.wanted.is_some() || state.composing_still || state.still.is_some()
    }

    /// A file whose sound could not be read during playback, once.
    pub fn take_sound_error(&mut self) -> Option<SoundError> {
        self.shared.lock().sound_error.take()
    }

    pub fn statistics(&self) -> Statistics {
        self.shared.lock().statistics
    }

    pub fn reset_statistics(&mut self) {
        self.shared.lock().statistics = Statistics::default();
    }
}

impl State {
    fn still_at(&self, key: bool, exact: bool) -> Wanted {
        // At the very end of the film stands its last picture.
        let last = Film::frame_time(self.film.frames().saturating_sub(1));
        let time = if Film::frame_of(self.position) >= self.film.frames() {
            last
        } else {
            self.position
        };
        Wanted { time, key, exact }
    }
}

impl Drop for Player {
    /// Waits for the threads: a program that ends while they use FFmpeg or the graphics
    /// driver can crash.
    fn drop(&mut self) {
        self.change(|state| {
            state.quit = true;
            state.playing = false;
        });
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl SoundFeed {
    /// Fills `out` with the sound to play next, 48 kHz stereo, silence while paused.
    /// `latency` is how long it takes until the first of these samples is heard.
    /// Returns how many samples per channel came from the film. Never waits for decoding.
    pub fn fill(&self, out: &mut [f32], latency: Duration) -> usize {
        out.fill(0.0);
        let mut state = self.0.lock();
        if !state.playing || !state.ready() {
            return 0;
        }
        let wanted = (out.len() / CHANNELS) as u64;
        let count = wanted.min(state.mixed_to - state.pulled);
        for (out, sample) in out
            .iter_mut()
            .zip(state.mixed.drain(..count as usize * CHANNELS))
        {
            *out = sample;
        }
        state.pulled += count;
        // Once all is pulled, the clock runs on from the last samples; asking for more
        // must not set it back.
        let all = state.pulled >= state.film.samples();
        if count > 0 || (all && state.last_pull.is_none()) {
            state.last_pull = Some((Instant::now(), count, latency));
        }
        drop(state);
        self.0.changed.notify_all();
        count as usize
    }
}

/// The picture thread: still pictures for the playhead, and pictures ahead of playback.
fn compose_pictures(shared: &Shared, mut pictures: Pictures) {
    let mut version = (0, 0);
    let mut state = shared.lock();
    while !state.quit {
        if (state.version, state.looks) != version {
            version = (state.version, state.looks);
            pictures.set_film(state.film.clone());
        }
        if let Some(wanted) = state.wanted.take() {
            pictures.set_size(state.size);
            state.composing_still = true;
            drop(state);
            state = compose_still(shared, &mut pictures, wanted, version.0);
            state.composing_still = false;
        } else if state.playing
            && state.ahead.len() < PICTURES_AHEAD
            && state.next_frame < state.film.frames()
        {
            // Too late already: skip ahead rather than fall behind.
            let frame = if state.last_pull.is_some() {
                state.next_frame.max(Film::frame_of(state.clock()))
            } else {
                state.next_frame
            };
            let frame = frame.min(state.film.frames() - 1);
            let run = state.run;
            // A change of the resolution alone leaves what was made ahead and the sound
            // as they are, so that nothing is seen or heard to jump.
            pictures.set_size(state.playback_size());
            drop(state);
            let picture = pictures.frame(frame);
            state = shared.lock();
            if state.run == run && (state.version, state.looks) == version {
                state.next_frame = frame + 1;
                state.ahead.push_back((frame, picture));
            }
        } else if state.playing {
            let time = Film::frame_time(state.next_frame);
            drop(state);
            // There is time now to open the next clip's video.
            pictures.prepare(time);
            state = shared.lock();
            let full = state.ahead.len() >= PICTURES_AHEAD;
            if state.playing && (full || state.next_frame >= state.film.frames()) {
                state = shared.wait(state);
            }
        } else {
            state = shared.wait(state);
        }
    }
}

/// Composes the key picture and, if wanted, the exact one. A newer request cuts it short.
fn compose_still<'a>(
    shared: &'a Shared,
    pictures: &mut Pictures,
    wanted: Wanted,
    version: u64,
) -> MutexGuard<'a, State> {
    for exact in [false, true] {
        if (exact && !wanted.exact) || (!exact && !wanted.key) {
            continue;
        }
        let picture = if exact {
            pictures.at(wanted.time)
        } else {
            pictures.key_frame_at(wanted.time)
        };
        let mut state = shared.lock();
        // A picture of an older film must not appear in the new one.
        if state.quit || state.playing || state.version != version {
            return state;
        }
        // While dragging, a picture for the place just left is still worth showing.
        state.still = Some(Shown {
            time: wanted.time,
            exact,
            picture,
        });
        if state.wanted.is_some() {
            return state;
        }
    }
    shared.lock()
}

/// The sound thread: mixes a little ahead of the device.
fn mix_sound(shared: &Shared) {
    let mut mix: Option<SoundMix> = None;
    let mut heard = (0, 0);
    let mut state = shared.lock();
    while !state.quit {
        // The mix follows every change, also while paused, and closes what is not used.
        let newest = (state.version, state.sound_version);
        if heard != newest {
            heard = newest;
            if let Some(mix) = &mut mix {
                mix.set_film(state.film.clone());
            }
        }
        let total = state.film.samples();
        if !state.playing || state.mixed_to >= total || state.mixed_to - state.pulled >= SOUND_AHEAD
        {
            state = shared.wait(state);
            continue;
        }
        let (run, start) = (state.run, state.mixed_to);
        let film = state.film.clone();
        drop(state);
        let mix = mix.get_or_insert_with(|| film.sound());
        let count = SOUND_PIECE.min(total - start);
        let mut piece = vec![0.0; count as usize * CHANNELS];
        let read = mix.read(start, &mut piece);
        state = shared.lock();
        if let Err(error) = read {
            state.sound_error = Some(error);
        }
        // A piece for a place left, or of a sound since changed, is dropped.
        if state.run == run && heard.1 == state.sound_version && state.mixed_to == start {
            state.mixed.extend(piece);
            state.mixed_to += count;
        }
    }
}
