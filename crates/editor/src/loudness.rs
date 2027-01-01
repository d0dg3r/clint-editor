//! How loud files are over time: to bring clips and sounds to the same loudness, as ITU-R
//! BS.1770 and EBU R 128 measure it, and to tell where something loud enough for speech is.
//!
//! A source is measured once, whole and with the noise reduced as it is then heard: the
//! loudness of overlapping blocks of 400 ms, and for each tenth of a second its true peak
//! and its power, in all and in the band of speech. That is made on a thread of its own,
//! the shortest file first, and kept in the data folder. The gain of a clip or sound follows
//! from the blocks of the stretch of the source it is measured over, its used part unless it
//! was split off a longer one, so trimming needs no new measurement, and it is a number of
//! the [`crate::Film`] like any other. The loudness of each block is measured by FFmpeg's `ebur128` filter (LGPL, part of
//! the pinned libavfilter); the two gates of the standard are applied here, because they
//! have to pick the blocks of the used part.

use crate::log;
use crate::media::audio::{Audio, CHANNELS, SAMPLE_RATE};
use crate::media::denoise::Cleaned;
use crate::project::{ClipKind, Item, Layout};
use crate::sounds::NoiseReduction;
use ffmpeg_sys_next as ff;
use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, c_int};
use std::ops::Range;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

/// The loudness everything evened is brought to, in LUFS: the reference of ReplayGain 2.0.
const TARGET: f64 = -18.0;
/// What is quieter than this, in LUFS, is silence or nearly so and is left alone.
const FLOOR: f64 = -50.0;
/// Nothing is made louder than by this, in dB.
const MOST: f64 = 20.0;
/// Making something louder never takes its true peak over this, in dBFS.
const PEAK: f64 = -1.0;
/// A stretch whose louder tenths stand less than this over its quieter ones, in dB, is
/// steady sound, such as noise: speech and music come and go by more.
const STEADY: f32 = 6.0;
/// The mean square below which a tenth is digital silence.
const SILENT_TENTH: f32 = 1e-9;
/// A recording that stays more than this below the target, in dB, is said to be held back
/// by a loud moment or to be too quiet.
const HELD_BACK: f64 = 2.0;

/// Samples of one tenth of a second, the step from one block to the next.
pub(crate) const STEP: usize = SAMPLE_RATE as usize / 10;
/// A block is this many steps long: 400 ms.
const BLOCK: usize = 4;
/// True peaks are looked for between the samples, at this many times their rate.
const OVERSAMPLE: usize = 4;
/// The longest source measured: a day. A damaged file may say any length.
const LONGEST: usize = 24 * 3600 * 10;
/// Raised when what is measured or kept changes.
const KEPT_AS: u8 = 3;
/// What a file with a measurement begins with; the number of tenths follows.
const MAGIC: &[u8; 8] = b"CLNTLOUD";
/// Values kept of each tenth.
const VALUES: usize = 4;
/// Tenths measured before it is looked again whether a shorter file is waiting.
const TURN: usize = 50;
/// The band in which speech is looked for, in hertz: below it are wind, hum and rumble.
const SPEECH_BAND: (f64, f64) = (200.0, 4000.0);

/// What was measured of a source, a value for each tenth of a second from its start.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Profile {
    /// The loudness of the 400 ms that end with this tenth, in LUFS.
    blocks: Vec<f32>,
    /// The true peak within this tenth.
    peaks: Vec<f32>,
    /// The mean power within this tenth, in all.
    power: Vec<f32>,
    /// The mean power within this tenth, in `SPEECH_BAND`.
    speech: Vec<f32>,
}

/// What a clip or sound is evened by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Gain {
    pub(crate) factor: f32,
    /// A loud moment keeps it clearly below the others.
    pub(crate) held_back: bool,
    /// Recorded so quietly that `MOST` leaves it clearly below the others.
    pub(crate) too_quiet: bool,
}

const AS_RECORDED: Gain = Gain {
    factor: 1.0,
    held_back: false,
    too_quiet: false,
};

impl Profile {
    /// The power in the band of speech in this tenth, none past the end of the sound.
    pub(crate) fn speech(&self, tenth: usize) -> f32 {
        self.speech.get(tenth).copied().unwrap_or(0.0)
    }

    /// The gain for the stretch of the source from `run.start` to `run.end`.
    fn gain(&self, run: &Range<Duration>) -> Gain {
        let tenth = |time: Duration| time.as_micros() as usize / 100_000;
        let count = self.blocks.len();
        let first = (run.start.as_micros() as usize).div_ceil(100_000);
        let end = tenth(run.end);
        // The block that ends with tenth `k` begins with tenth `k - 3`.
        let mut inside = (first + BLOCK - 1)..end.min(count);
        // Too short for a block of its own: the ones it shares in.
        if inside.is_empty() {
            inside = tenth(run.start).max(BLOCK - 1)..(end + BLOCK).min(count);
        }
        let mut energies: Vec<f64> = inside.map(|k| energy(f64::from(self.blocks[k]))).collect();
        let heard = tenth(run.start).min(count)..(end + 1).min(count);
        let peak = (self.peaks[heard.clone()].iter()).fold(0.0f32, |a, &p| a.max(p));
        // The two gates of BS.1770: silence is left out, then what is far below the rest.
        energies.retain(|&e| e > energy(-70.0));
        let mean = |energies: &[f64]| energies.iter().sum::<f64>() / energies.len() as f64;
        // Too quiet to be raised at all, which is said; of what is silent or only steady
        // noise there is nothing to say.
        let too_quiet = || Gain {
            too_quiet: !self.is_steady(heard.clone()),
            ..AS_RECORDED
        };
        if energies.is_empty() {
            return too_quiet();
        }
        let gate = energy(loudness(mean(&energies)) - 10.0);
        energies.retain(|&e| e > gate);
        let integrated = loudness(mean(&energies));
        if integrated.is_nan() || integrated < FLOOR {
            return too_quiet();
        }
        let wanted = TARGET - integrated;
        let mut gain = wanted.min(MOST);
        let mut held_back = false;
        if gain > 0.0 {
            if self.is_steady(heard) {
                return AS_RECORDED;
            }
            if peak > 0.0 {
                let room = PEAK - 20.0 * f64::from(peak).log10();
                held_back = gain - room.max(0.0) > HELD_BACK;
                gain = gain.min(room).max(0.0);
            }
        }
        Gain {
            factor: 10f64.powf(gain / 20.0) as f32,
            held_back,
            // Only one of the two is said.
            too_quiet: !held_back && wanted - gain > HELD_BACK,
        }
    }

    /// Whether nothing louder stands out of the sound of these tenths, digital silence
    /// aside: raising it would only make noise of it.
    fn is_steady(&self, tenths: Range<usize>) -> bool {
        let mut powers: Vec<f32> = (self.power[tenths].iter().copied())
            .filter(|&power| power > SILENT_TENTH)
            .collect();
        if powers.is_empty() {
            return true;
        }
        powers.sort_by(f32::total_cmp);
        let at = |share: usize| powers[(powers.len() - 1) * share / 100];
        10.0 * (at(95) / at(20)).log10() < STEADY
    }
}

fn energy(loudness: f64) -> f64 {
    10f64.powf((loudness + 0.691) / 10.0)
}

fn loudness(energy: f64) -> f64 {
    -0.691 + 10.0 * energy.log10()
}

/// The size and time of a file, by which a change of it is noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    length: u64,
    modified: Duration,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let file = std::fs::metadata(path).ok()?;
    let modified = file.modified().ok()?;
    Some(Stamp {
        length: file.len(),
        modified: modified.duration_since(UNIX_EPOCH).unwrap_or_default(),
    })
}

#[derive(Clone)]
enum Measurement {
    Running,
    Done(Arc<Profile>),
    Failed,
}

/// What is measured: a file, with its noise reduced as it is then heard. Loudness is
/// evened by the file as recorded; where speech is heard follows what is left of it.
pub(crate) type Take = (PathBuf, NoiseReduction);

#[derive(Default)]
struct State {
    files: HashMap<Take, (Stamp, Measurement)>,
    /// What was asked for and the worker has not taken on yet.
    queue: Vec<Take>,
    working: bool,
    /// How many measurements have been made or given up.
    finished: u64,
    /// Where measurements are kept from one run of the app to the next.
    folder: Option<PathBuf>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    measured: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&'a self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        let waited = self.measured.wait(state);
        waited.unwrap_or_else(PoisonError::into_inner)
    }
}

/// The measurements of the sources, made on a thread of their own.
#[derive(Default, Clone)]
pub(crate) struct Measurements {
    shared: Arc<Shared>,
}

impl Measurements {
    pub(crate) fn keep_in(&self, folder: PathBuf) {
        self.shared.lock().folder = Some(folder);
    }

    /// Has `source` measured with `noise` reduced, unless it is already as it is now.
    /// `again` also tries one that could not be measured.
    fn ask(&self, source: &Path, noise: NoiseReduction, again: bool) {
        let Some(stamp) = stamp(source) else {
            return;
        };
        let take = (source.to_owned(), noise);
        let mut state = self.shared.lock();
        match state.files.get(&take) {
            Some((known, Measurement::Failed)) if *known == stamp && again => {}
            Some((known, _)) if *known == stamp => return,
            _ => {}
        }
        if let Some(profile) = state.folder.as_deref().and_then(|f| kept(f, &take, stamp)) {
            let done = (stamp, Measurement::Done(Arc::new(profile)));
            state.files.insert(take, done);
            return;
        }
        let running = (stamp, Measurement::Running);
        state.files.insert(take.clone(), running);
        state.queue.push(take.clone());
        if !state.working {
            let shared = Arc::clone(&self.shared);
            let worker = std::thread::Builder::new().name("loudness".into());
            state.working = worker.spawn(move || work(&shared)).is_ok();
            if !state.working {
                state.queue.clear();
                state.files.remove(&take);
            }
        }
    }

    fn get(&self, source: &Path, noise: NoiseReduction) -> Option<Measurement> {
        let state = self.shared.lock();
        let take = (source.to_owned(), noise);
        state.files.get(&take).map(|(_, m)| m.clone())
    }

    /// What was measured of `source`, if it is known; has it measured otherwise.
    pub(crate) fn profile(&self, source: &Path, noise: NoiseReduction) -> Option<Arc<Profile>> {
        self.ask(source, noise, false);
        match self.get(source, noise) {
            Some(Measurement::Done(profile)) => Some(profile),
            _ => None,
        }
    }

    /// The gain of every evened clip and sound of `layout`, as far as it is known; the
    /// others are heard as recorded meanwhile. Has what is not known measured.
    pub(crate) fn gains(&self, layout: &Layout, missing: &HashSet<PathBuf>) -> Gains {
        evened(layout)
            .filter(|evened| !missing.contains(evened.source))
            .filter_map(|evened| Some((evened.item, self.gain(&evened)?)))
            .collect()
    }

    /// Whether a loud moment keeps this clip or sound clearly below the others, as far as
    /// it is known.
    pub(crate) fn held_back(&self, layout: &Layout, item: Item) -> bool {
        let found = evened(layout).find(|evened| evened.item == item);
        found
            .and_then(|evened| self.gain(&evened))
            .is_some_and(|gain| gain.held_back)
    }

    /// Whether the clip or sound is evened and too quiet to reach the others.
    pub(crate) fn too_quiet(&self, layout: &Layout, item: Item) -> bool {
        evened(layout)
            .find(|evened| evened.item == item)
            .and_then(|evened| self.gain(&evened))
            .is_some_and(|gain| gain.too_quiet)
    }

    fn gain(&self, evened: &Evened) -> Option<Gain> {
        let profile = self.profile(evened.source, evened.noise)?;
        Some(profile.gain(&evened.over))
    }

    /// Waits until every evened source of `layout` and every one of `others` is measured,
    /// also those that could not be before. The one that still cannot be is the error.
    pub(crate) fn finish(
        &self,
        layout: &Layout,
        others: HashSet<(&Path, NoiseReduction)>,
        cancel: &AtomicBool,
    ) -> Result<(), PathBuf> {
        let mut takes = others;
        takes.extend(evened(layout).map(|evened| (evened.source, evened.noise)));
        let takes: Vec<Take> = (takes.into_iter())
            .map(|(source, noise)| (source.to_owned(), noise))
            .collect();
        for (source, noise) in &takes {
            self.ask(source, *noise, true);
        }
        let mut state = self.shared.lock();
        loop {
            let running =
                |take: &Take| matches!(state.files.get(take), Some((_, Measurement::Running)));
            if cancel.load(Ordering::Relaxed) || !takes.iter().any(running) {
                break;
            }
            let wait = Duration::from_millis(100);
            let waited = self.shared.measured.wait_timeout(state, wait);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        let failed = takes.iter().find(|take| {
            !matches!(
                state.files.get(*take),
                Some((_, Measurement::Done(_) | Measurement::Running))
            )
        });
        match failed {
            Some((source, _)) => Err(source.clone()),
            None => Ok(()),
        }
    }
}

/// The factor each evened clip and sound is heard with.
pub(crate) type Gains = HashMap<Item, Gain>;

/// A clip or sound that is to be evened.
struct Evened<'a> {
    item: Item,
    source: &'a Path,
    noise: NoiseReduction,
    /// The stretch of the source it is measured over.
    over: Range<Duration>,
}

/// The clips and sounds that are to be evened.
fn evened(layout: &Layout) -> impl Iterator<Item = Evened<'_>> {
    let clips = layout.clips.iter().filter_map(|clip| match &clip.kind {
        ClipKind::Video { source } if clip.levels.even => Some(Evened {
            item: Item::Clip(clip.id),
            source,
            noise: clip.levels.noise,
            over: clip.measured_over(),
        }),
        _ => None,
    });
    let sounds = layout.sounds.iter().filter(|sound| sound.levels.even);
    clips.chain(sounds.map(|sound| Evened {
        item: Item::Sound(sound.id),
        source: &sound.source,
        noise: sound.levels.noise,
        over: sound.measured_over(),
    }))
}

/// How the measuring goes. The handle stays valid and needs no access to the editor.
#[derive(Clone)]
pub struct Measuring {
    pub(crate) measurements: Measurements,
}

impl Measuring {
    /// Whether the loudness of this file is still being measured. Until it is known, it is
    /// heard as it was recorded.
    pub fn is_measuring(&self, source: &Path) -> bool {
        let state = self.measurements.shared.lock();
        (state.files.iter()).any(|((file, _), (_, measurement))| {
            file == source && matches!(measurement, Measurement::Running)
        })
    }

    /// How many measurements have been made or given up so far.
    pub fn finished(&self) -> u64 {
        self.measurements.shared.lock().finished
    }

    /// Whether a loud moment keeps an evened clip or sound of `layout` clearly below the
    /// others, as far as that is known.
    pub fn held_back(&self, layout: &Layout, item: Item) -> bool {
        self.measurements.held_back(layout, item)
    }

    /// Whether an evened clip or sound of `layout` was recorded so quietly that raising it
    /// as far as anything is raised leaves it clearly below the others.
    pub fn too_quiet(&self, layout: &Layout, item: Item) -> bool {
        self.measurements.too_quiet(layout, item)
    }

    /// Whether anything is still being measured.
    pub fn is_busy(&self) -> bool {
        self.measurements.shared.lock().working
    }

    /// Waits until more than `seen` measurements have been made, or nothing is being
    /// measured, and says how many have been.
    pub fn wait_for_more(&self, seen: u64) -> u64 {
        let shared = &self.measurements.shared;
        let mut state = shared.lock();
        while state.working && state.finished <= seen {
            state = shared.wait(state);
        }
        state.finished
    }

    /// Waits until nothing is being measured. `Editor::film` then knows every loudness.
    pub fn wait(&self) {
        let shared = &self.measurements.shared;
        let mut state = shared.lock();
        while state.working {
            state = shared.wait(state);
        }
    }
}

/// A measurement under way.
struct Job {
    take: Take,
    /// How long the file lasts, by which the shortest is measured first.
    length: Duration,
    /// Taken before reading: a file that changes meanwhile is measured again.
    before: Option<Stamp>,
    /// `None` until the first turn.
    measure: Option<Measure>,
}

impl Job {
    fn new(take: Take) -> Job {
        let length = Audio::open(&take.0).and_then(|audio| audio.length());
        Job {
            length: length.unwrap_or_default(),
            before: None,
            measure: None,
            take,
        }
    }

    /// Measures a few seconds more. `None` while there is more to read; `Some(None)` if the
    /// file cannot be measured.
    fn turn(&mut self) -> Option<Option<Profile>> {
        if self.measure.is_none() {
            let (source, noise) = &self.take;
            self.before = stamp(source);
            match Measure::open(source, *noise) {
                Ok(measure) => self.measure = Some(measure),
                Err(profile) => return Some(profile),
            }
        }
        let measure = self.measure.as_mut()?;
        match measure.steps(TURN) {
            Some(false) => None,
            Some(true) => Some(self.measure.take().and_then(Measure::done)),
            None => Some(None),
        }
    }
}

fn work(shared: &Shared) {
    let mut jobs: Vec<Job> = Vec::new();
    loop {
        let asked = {
            let mut state = shared.lock();
            if jobs.is_empty() && state.queue.is_empty() {
                state.working = false;
                shared.measured.notify_all();
                return;
            }
            std::mem::take(&mut state.queue)
        };
        for take in asked {
            // A file that has changed is read from the start again.
            jobs.retain(|job| job.take != take);
            // A fault must not leave an export waiting for ever.
            let new = std::panic::catch_unwind(|| Job::new(take.clone()));
            jobs.push(new.unwrap_or_else(|_| Job {
                take,
                length: Duration::ZERO,
                before: None,
                measure: None,
            }));
        }
        let shortest = (0..jobs.len()).min_by_key(|&i| jobs[i].length);
        let Some(index) = shortest else {
            continue;
        };
        let job = &mut jobs[index];
        let turn = std::panic::catch_unwind(AssertUnwindSafe(|| job.turn()));
        let Some(profile) = turn.unwrap_or(Some(None)) else {
            continue;
        };
        let job = jobs.remove(index);
        store(shared, &job.take, job.before, profile);
    }
}

fn store(shared: &Shared, take: &Take, before: Option<Stamp>, profile: Option<Profile>) {
    let mut state = shared.lock();
    let folder = state.folder.clone();
    if let Some((stamp, measurement)) = state.files.get_mut(take) {
        // Under the stamp of what was read, so that no one waits for another one.
        *measurement = match (profile, before) {
            (Some(profile), Some(read)) => {
                *stamp = read;
                if let Some(folder) = folder {
                    keep(&folder, take, read, &profile);
                }
                Measurement::Done(Arc::new(profile))
            }
            _ => {
                log::fault_with("cannot measure the loudness", &take.0, "unreadable");
                Measurement::Failed
            }
        };
    }
    state.finished += 1;
    shared.measured.notify_all();
}

fn kept_as(folder: &Path, (source, noise): &Take, stamp: Stamp) -> PathBuf {
    let mut hash = Sha256::new();
    hash.update([KEPT_AS, *noise as u8]);
    hash.update(stamp.length.to_le_bytes());
    hash.update(stamp.modified.as_nanos().to_le_bytes());
    hash.update(source.as_os_str().as_encoded_bytes());
    let name: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    folder.join(name)
}

/// `None` unless the file holds a whole measurement: a damaged one is made anew.
fn kept(folder: &Path, take: &Take, stamp: Stamp) -> Option<Profile> {
    let bytes = std::fs::read(kept_as(folder, take, stamp)).ok()?;
    let (magic, rest) = bytes.split_first_chunk::<8>()?;
    let (count, rest) = rest.split_first_chunk::<8>()?;
    let count = usize::try_from(u64::from_le_bytes(*count)).ok()?;
    let (values, over) = rest.as_chunks::<4>();
    if magic != MAGIC || !over.is_empty() || Some(values.len()) != count.checked_mul(VALUES) {
        return None;
    }
    let mut profile = Profile::default();
    for tenth in values.as_chunks::<VALUES>().0 {
        let [block, peak, power, speech] = std::array::from_fn(|i| f32::from_le_bytes(tenth[i]));
        profile.blocks.push(block);
        profile.peaks.push(peak);
        profile.power.push(power);
        profile.speech.push(speech);
    }
    Some(profile)
}

/// Failing only means measuring again the next time.
fn keep(folder: &Path, take: &Take, stamp: Stamp, profile: &Profile) {
    let count = profile.blocks.len();
    let mut bytes = Vec::with_capacity(16 + count * VALUES * 4);
    bytes.extend(MAGIC);
    bytes.extend((count as u64).to_le_bytes());
    for tenth in 0..count {
        let values = [
            profile.blocks[tenth],
            profile.peaks[tenth],
            profile.power[tenth],
            profile.speech[tenth],
        ];
        bytes.extend(values.into_iter().flat_map(f32::to_le_bytes));
    }
    let file = kept_as(folder, take, stamp);
    let next = file.with_extension("new");
    let done = std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&next, bytes))
        .and_then(|()| std::fs::rename(&next, &file));
    if let Err(error) = done {
        log::fault_with("cannot keep a loudness", &file, error);
    }
}

/// The reading of the whole sound of a file as the mix would hear it.
struct Measure {
    audio: Cleaned,
    meter: Meter,
    band: SpeechBand,
    profile: Profile,
    position: i64,
}

impl Measure {
    /// The error is what there is to say of a file that is not read: nothing measured for
    /// one without sound, `None` for one that cannot be opened or if FFmpeg cannot measure.
    fn open(source: &Path, noise: NoiseReduction) -> Result<Measure, Option<Profile>> {
        let Some(audio) = Audio::open(source) else {
            // A video without sound is nothing to fail over.
            return Err(crate::media::opens(source).then(Profile::default));
        };
        let mut audio = Cleaned::new(audio);
        audio.set_noise(noise);
        Ok(Measure {
            audio,
            meter: Meter::new().ok_or(None)?,
            band: SpeechBand::new(),
            profile: Profile::default(),
            position: 0,
        })
    }

    /// Reads up to `count` tenths. Says whether that was the end, `None` if measuring fails.
    fn steps(&mut self, count: usize) -> Option<bool> {
        let mut samples = vec![0.0; STEP * CHANNELS];
        for _ in 0..count {
            if self.profile.blocks.len() >= LONGEST || self.audio.is_over(self.position) {
                return Some(true);
            }
            samples.fill(0.0);
            self.audio.add(self.position, &mut samples);
            self.position += STEP as i64;
            let (block, peak, before) = self.meter.step(&samples)?;
            if let Some(last) = self.profile.peaks.last_mut() {
                *last = last.max(before);
            }
            self.profile.blocks.push(block);
            self.profile.peaks.push(peak);
            let squares: f32 = samples.iter().map(|s| s * s).sum();
            self.profile.power.push(squares / samples.len() as f32);
            self.profile.speech.push(self.band.power(&samples));
        }
        Some(false)
    }

    /// `None` if the file could not be read to its end.
    fn done(self) -> Option<Profile> {
        (!self.audio.failed()).then_some(self.profile)
    }
}

/// A second-order Butterworth filter, which lets what is below or above a frequency
/// through, with what it remembers of each channel.
struct Pass {
    feed: [f64; 3],
    back: [f64; 2],
    held: [[f64; 2]; CHANNELS],
}

impl Pass {
    /// Lets through what is above `frequency` if `above`, else what is below it.
    fn new(frequency: f64, above: bool) -> Pass {
        let angle = std::f64::consts::TAU * frequency / f64::from(SAMPLE_RATE);
        let (sine, cosine) = angle.sin_cos();
        let width = sine * std::f64::consts::FRAC_1_SQRT_2;
        let outer = match above {
            true => (1.0 + cosine) / 2.0,
            false => (1.0 - cosine) / 2.0,
        };
        let middle = match above {
            true => -2.0 * outer,
            false => 2.0 * outer,
        };
        let scale = 1.0 + width;
        Pass {
            feed: [outer / scale, middle / scale, outer / scale],
            back: [-2.0 * cosine / scale, (1.0 - width) / scale],
            held: [[0.0; 2]; CHANNELS],
        }
    }

    fn step(&mut self, channel: usize, sample: f64) -> f64 {
        let held = &mut self.held[channel];
        let out = self.feed[0] * sample + held[0];
        held[0] = self.feed[1] * sample - self.back[0] * out + held[1];
        held[1] = self.feed[2] * sample - self.back[1] * out;
        out
    }
}

/// What of a sound lies in the band of speech.
pub(crate) struct SpeechBand {
    /// Twice, so that loud rumble just below the band stays out.
    above: [Pass; 2],
    below: Pass,
}

impl SpeechBand {
    pub(crate) fn new() -> SpeechBand {
        SpeechBand {
            above: [(); 2].map(|()| Pass::new(SPEECH_BAND.0, true)),
            below: Pass::new(SPEECH_BAND.1, false),
        }
    }

    /// The mean power of the next stretch of samples within the band.
    pub(crate) fn power(&mut self, samples: &[f32]) -> f32 {
        let mut sum = 0.0;
        for (index, &sample) in samples.iter().enumerate() {
            let channel = index % CHANNELS;
            let above = (self.above.iter_mut())
                .fold(f64::from(sample), |sample, pass| pass.step(channel, sample));
            sum += self.below.step(channel, above).powi(2);
        }
        (sum / samples.len() as f64) as f32
    }
}

/// The `ebur128` filter for the loudness, and a resampler that looks between the samples
/// for the true peak.
struct Meter {
    graph: *mut ff::AVFilterGraph,
    /// Both belong to the graph.
    source: *mut ff::AVFilterContext,
    sink: *mut ff::AVFilterContext,
    frame: *mut ff::AVFrame,
    resampler: *mut ff::SwrContext,
    oversampled: Vec<f32>,
    fed: i64,
}

impl Meter {
    fn new() -> Option<Meter> {
        unsafe {
            let mut meter = Meter {
                graph: ff::avfilter_graph_alloc(),
                source: null_mut(),
                sink: null_mut(),
                frame: ff::av_frame_alloc(),
                resampler: null_mut(),
                oversampled: vec![0.0; (STEP + 64) * OVERSAMPLE * CHANNELS],
                fed: 0,
            };
            if meter.graph.is_null() || meter.frame.is_null() {
                return None;
            }
            (*meter.graph).nb_threads = 1;
            let layout = format!(
                "time_base=1/{SAMPLE_RATE}:sample_rate={SAMPLE_RATE}:sample_fmt=flt:channel_layout=stereo\0"
            );
            let layout = CStr::from_bytes_with_nul(layout.as_bytes()).ok()?;
            meter.source = meter.add(c"abuffer", Some(layout))?;
            let scanner = meter.add(c"ebur128", Some(c"metadata=1:framelog=quiet"))?;
            meter.sink = meter.add(c"abuffersink", None)?;
            if ff::avfilter_link(meter.source, 0, scanner, 0) < 0
                || ff::avfilter_link(scanner, 0, meter.sink, 0) < 0
                || ff::avfilter_graph_config(meter.graph, null_mut()) < 0
            {
                return None;
            }
            let mut stereo: ff::AVChannelLayout = std::mem::zeroed();
            ff::av_channel_layout_default(&mut stereo, CHANNELS as c_int);
            let made = ff::swr_alloc_set_opts2(
                &mut meter.resampler,
                &stereo,
                ff::AVSampleFormat::AV_SAMPLE_FMT_FLT,
                (SAMPLE_RATE as usize * OVERSAMPLE) as c_int,
                &stereo,
                ff::AVSampleFormat::AV_SAMPLE_FMT_FLT,
                SAMPLE_RATE as c_int,
                0,
                null_mut(),
            );
            (made >= 0 && ff::swr_init(meter.resampler) >= 0).then_some(meter)
        }
    }

    unsafe fn add(
        &mut self,
        kind: &CStr,
        options: Option<&CStr>,
    ) -> Option<*mut ff::AVFilterContext> {
        unsafe {
            let mut context = null_mut();
            let made = ff::avfilter_graph_create_filter(
                &mut context,
                ff::avfilter_get_by_name(kind.as_ptr()),
                null(),
                options.map_or(null(), CStr::as_ptr),
                null_mut(),
                self.graph,
            );
            (made >= 0).then_some(context)
        }
    }

    /// Takes the next tenth of a second and says the loudness of the block that ends with
    /// it, the true peak within it, and what of the peak still belongs to the tenth before.
    fn step(&mut self, samples: &[f32]) -> Option<(f32, f32, f32)> {
        unsafe {
            // The resampler answers late: this many of its samples are of the tenth before.
            let rate = (SAMPLE_RATE as usize * OVERSAMPLE) as i64;
            let late = ff::swr_get_delay(self.resampler, rate).max(0) as usize;
            let space = self.oversampled.len() / CHANNELS;
            let mut out = [self.oversampled.as_mut_ptr().cast::<u8>()];
            let input = [samples.as_ptr().cast::<u8>()];
            let made = ff::swr_convert(
                self.resampler,
                out.as_mut_ptr(),
                space as c_int,
                input.as_ptr(),
                STEP as c_int,
            );
            let made = usize::try_from(made).ok()? * CHANNELS;
            let loudest = |peak: f32, s: &f32| peak.max(s.abs());
            let (before, between) = self.oversampled[..made].split_at(made.min(late * CHANNELS));
            let before = before.iter().fold(0.0, loudest);
            let peak = between.iter().chain(samples).fold(0.0, loudest);

            let frame = self.frame;
            (*frame).format = ff::AVSampleFormat::AV_SAMPLE_FMT_FLT as c_int;
            (*frame).sample_rate = SAMPLE_RATE as c_int;
            (*frame).nb_samples = STEP as c_int;
            (*frame).pts = self.fed;
            ff::av_channel_layout_default(&mut (*frame).ch_layout, CHANNELS as c_int);
            if ff::av_frame_get_buffer(frame, 0) < 0 {
                return None;
            }
            std::slice::from_raw_parts_mut((*frame).data[0].cast::<f32>(), STEP * CHANNELS)
                .copy_from_slice(samples);
            self.fed += STEP as i64;
            if ff::av_buffersrc_add_frame(self.source, frame) < 0 {
                return None;
            }
            // The filter passes on each tenth as one frame, with what it measured.
            let mut block = None;
            while ff::av_buffersink_get_frame(self.sink, frame) >= 0 {
                let entry = ff::av_dict_get((*frame).metadata, c"lavfi.r128.M".as_ptr(), null(), 0);
                if !entry.is_null() {
                    let said = CStr::from_ptr((*entry).value).to_str().ok();
                    block = said.and_then(|said| said.trim().parse::<f32>().ok());
                }
                ff::av_frame_unref(frame);
            }
            Some((block?, peak, before))
        }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        unsafe {
            ff::swr_free(&mut self.resampler);
            ff::av_frame_free(&mut self.frame);
            ff::avfilter_graph_free(&mut self.graph);
        }
    }
}
