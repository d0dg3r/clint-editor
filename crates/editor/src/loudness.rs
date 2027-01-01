//! How loud files are over time: to bring clips and sounds to the same loudness, as ITU-R
//! BS.1770 and EBU R 128 measure it, and to tell where something loud enough for speech is.
//!
//! A source is measured once, whole, as the loudness of overlapping blocks of 400 ms and the
//! true peak of each tenth of a second, and the power of each tenth in the band of speech. That is made on a thread of its own and kept in the
//! data folder. The gain of a clip or sound follows from the blocks of the part it uses, so
//! trimming needs no new measurement, and it is a number of the [`crate::Film`] like any
//! other. The loudness of each block is measured by FFmpeg's `ebur128` filter (LGPL, part of
//! the pinned libavfilter); the two gates of the standard are applied here, because they
//! have to pick the blocks of the used part.

use crate::log;
use crate::media::audio::{Audio, CHANNELS, SAMPLE_RATE};
use crate::media::denoise::Cleaned;
use crate::project::{ClipKind, Item, Layout};
use crate::sounds::NoiseReduction;
use ffmpeg_sys_next as ff;
use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{CStr, c_int};
use std::ops::Range;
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
/// Pieces of one source that lie no further apart than this in it are measured as one, so
/// that cutting a moment out of a recording does not make the rest louder on one side.
const TOGETHER: Duration = Duration::from_secs(5);

/// Samples of one tenth of a second, the step from one block to the next.
pub(crate) const STEP: usize = SAMPLE_RATE as usize / 10;
/// A block is this many steps long: 400 ms.
const BLOCK: usize = 4;
/// True peaks are looked for between the samples, at this many times their rate.
const OVERSAMPLE: usize = 4;
/// The longest source measured: a day. A damaged file may say any length.
const LONGEST: usize = 24 * 3600 * 10;
/// Raised when what is measured or kept changes.
const KEPT_AS: u8 = 2;
/// The band in which speech is looked for, in hertz: below it are wind, hum and rumble.
const SPEECH_BAND: (f64, f64) = (200.0, 4000.0);

/// What was measured of a source, a value for each tenth of a second from its start.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Profile {
    /// The loudness of the 400 ms that end with this tenth, in LUFS.
    blocks: Vec<f32>,
    /// The true peak within this tenth.
    peaks: Vec<f32>,
    /// The mean power within this tenth, in `SPEECH_BAND`.
    speech: Vec<f32>,
}

impl Profile {
    /// The power in the band of speech in this tenth, none past the end of the sound.
    pub(crate) fn speech(&self, tenth: usize) -> f32 {
        self.speech.get(tenth).copied().unwrap_or(0.0)
    }

    /// The gain for the parts `runs` of the source, as a factor.
    fn gain(&self, runs: &[Range<Duration>]) -> f32 {
        let tenth = |time: Duration| time.as_micros() as usize / 100_000;
        let count = self.blocks.len();
        let mut energies = Vec::new();
        let mut peak = 0.0f32;
        for run in runs {
            let first = (run.start.as_micros() as usize).div_ceil(100_000);
            let end = tenth(run.end);
            // The block that ends with tenth `k` begins with tenth `k - 3`.
            let mut inside = (first + BLOCK - 1)..end.min(count);
            // Too short for a block of its own: the ones it shares in.
            if inside.is_empty() {
                inside = tenth(run.start).max(BLOCK - 1)..(end + BLOCK).min(count);
            }
            energies.extend(inside.map(|k| energy(f64::from(self.blocks[k]))));
            let heard = tenth(run.start).min(count)..(end + 1).min(count);
            peak = self.peaks[heard].iter().fold(peak, |a, &p| a.max(p));
        }
        // The two gates of BS.1770: silence is left out, then what is far below the rest.
        energies.retain(|&e| e > energy(-70.0));
        let mean = |energies: &[f64]| energies.iter().sum::<f64>() / energies.len() as f64;
        if energies.is_empty() {
            return 1.0;
        }
        let gate = energy(loudness(mean(&energies)) - 10.0);
        energies.retain(|&e| e > gate);
        let integrated = loudness(mean(&energies));
        if integrated.is_nan() || integrated < FLOOR {
            return 1.0;
        }
        let mut gain = (TARGET - integrated).min(MOST);
        if gain > 0.0 && peak > 0.0 {
            let room = PEAK - 20.0 * f64::from(peak).log10();
            gain = gain.min(room).max(0.0);
        }
        10f64.powf(gain / 20.0) as f32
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
    queue: VecDeque<Take>,
    working: bool,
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
}

/// The measurements of the sources, made one after the other on a thread of its own.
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
        state.queue.push_back(take.clone());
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
        let mut used: HashMap<&Path, Vec<(Item, Range<Duration>)>> = HashMap::new();
        for (item, source, content) in evened(layout) {
            if !missing.contains(source) {
                used.entry(source).or_default().push((item, content));
            }
        }
        let mut gains = Gains::default();
        for (source, mut pieces) in used {
            let Some(profile) = self.profile(source, NoiseReduction::Off) else {
                continue;
            };
            pieces.sort_by_key(|(_, content)| (content.start, content.end));
            // The stretches of the source that belong together, each the runs it is made of.
            let mut groups: Vec<(Vec<Range<Duration>>, Vec<Item>)> = Vec::new();
            for (item, content) in pieces {
                if let Some((runs, items)) = groups.last_mut()
                    && let Some(run) = runs.last_mut()
                    && content.start <= run.end + TOGETHER
                {
                    // Where one goes on where the other ended, it is one run.
                    if content.start <= run.end + Duration::from_millis(1) {
                        run.end = run.end.max(content.end);
                    } else {
                        runs.push(content);
                    }
                    items.push(item);
                } else {
                    groups.push((vec![content], vec![item]));
                }
            }
            for (runs, items) in groups {
                let gain = profile.gain(&runs);
                gains.extend(items.into_iter().map(|item| (item, gain)));
            }
        }
        gains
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
        takes.extend(evened(layout).map(|(_, source, _)| (source, NoiseReduction::Off)));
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
pub(crate) type Gains = HashMap<Item, f32>;

/// The clips and sounds that are to be evened, with the part of the source each uses.
fn evened(layout: &Layout) -> impl Iterator<Item = (Item, &Path, Range<Duration>)> {
    let clips = layout.clips.iter().filter_map(|clip| match &clip.kind {
        ClipKind::Video { source } if clip.levels.even => {
            Some((Item::Clip(clip.id), source.as_path(), clip.content.clone()))
        }
        _ => None,
    });
    let sounds = layout.sounds.iter().filter(|sound| sound.levels.even);
    clips.chain(sounds.map(|sound| {
        let item = Item::Sound(sound.id);
        (item, sound.source.as_path(), sound.content.clone())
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
        let measurement = self.measurements.get(source, NoiseReduction::Off);
        matches!(measurement, Some(Measurement::Running))
    }

    /// Whether anything is still being measured.
    pub fn is_busy(&self) -> bool {
        self.measurements.shared.lock().working
    }

    /// Waits until nothing is being measured. `Editor::film` then knows every loudness.
    pub fn wait(&self) {
        let mut state = self.measurements.shared.lock();
        while state.working {
            let waited = self.measurements.shared.measured.wait(state);
            state = waited.unwrap_or_else(PoisonError::into_inner);
        }
    }
}

fn work(shared: &Shared) {
    loop {
        let take = {
            let mut state = shared.lock();
            let Some(take) = state.queue.pop_front() else {
                state.working = false;
                shared.measured.notify_all();
                return;
            };
            take
        };
        let (source, noise) = &take;
        // Taken before: a file that changes while it is read is measured again.
        let before = stamp(source);
        // A fault must not leave an export waiting for ever.
        let measured = std::panic::catch_unwind(|| measure(source, *noise));
        let profile = measured.ok().flatten();
        let mut state = shared.lock();
        let folder = state.folder.clone();
        if let Some((stamp, measurement)) = state.files.get_mut(&take) {
            // Under the stamp of what was read, so that no one waits for another one.
            *measurement = match (profile, before) {
                (Some(profile), Some(read)) => {
                    *stamp = read;
                    if let Some(folder) = folder {
                        keep(&folder, &take, read, &profile);
                    }
                    Measurement::Done(Arc::new(profile))
                }
                _ => {
                    log::fault_with("cannot measure the loudness", source, "unreadable");
                    Measurement::Failed
                }
            };
        }
        shared.measured.notify_all();
    }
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

fn kept(folder: &Path, take: &Take, stamp: Stamp) -> Option<Profile> {
    let bytes = std::fs::read(kept_as(folder, take, stamp)).ok()?;
    let (values, rest) = bytes.as_chunks::<4>();
    if !rest.is_empty() || values.len() % 3 != 0 {
        return None;
    }
    let mut values = values.iter().map(|b| f32::from_le_bytes(*b));
    let mut profile = Profile::default();
    while let (Some(block), Some(peak), Some(speech)) =
        (values.next(), values.next(), values.next())
    {
        profile.blocks.push(block);
        profile.peaks.push(peak);
        profile.speech.push(speech);
    }
    Some(profile)
}

/// Failing only means measuring again the next time.
fn keep(folder: &Path, take: &Take, stamp: Stamp, profile: &Profile) {
    let values = profile.blocks.iter().zip(&profile.peaks);
    let bytes: Vec<u8> = values
        .zip(&profile.speech)
        .flat_map(|((block, peak), speech)| [*block, *peak, *speech])
        .flat_map(f32::to_le_bytes)
        .collect();
    let file = kept_as(folder, take, stamp);
    let next = file.with_extension("new");
    let done = std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&next, bytes))
        .and_then(|()| std::fs::rename(&next, &file));
    if let Err(error) = done {
        log::fault_with("cannot keep a loudness", &file, error);
    }
}

/// Reads the whole sound of a file as the mix would hear it. A file without sound has
/// nothing measured; `None` if it cannot be read or FFmpeg cannot measure it.
fn measure(source: &Path, noise: NoiseReduction) -> Option<Profile> {
    let mut profile = Profile::default();
    let Some(audio) = Audio::open(source) else {
        // A video without sound is nothing to fail over.
        return crate::media::opens(source).then_some(profile);
    };
    let mut audio = Cleaned::new(audio);
    audio.set_noise(noise);
    let mut meter = Meter::new()?;
    let mut band = SpeechBand::new();
    let mut samples = vec![0.0; STEP * CHANNELS];
    let mut position = 0;
    while profile.blocks.len() < LONGEST && !audio.is_over(position) {
        samples.fill(0.0);
        audio.add(position, &mut samples);
        position += STEP as i64;
        let (block, peak) = meter.step(&samples)?;
        profile.blocks.push(block);
        profile.peaks.push(peak);
        profile.speech.push(band.power(&samples));
    }
    (!audio.failed()).then_some(profile)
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
struct SpeechBand {
    /// Twice, so that loud rumble just below the band stays out.
    above: [Pass; 2],
    below: Pass,
}

impl SpeechBand {
    fn new() -> SpeechBand {
        SpeechBand {
            above: [(); 2].map(|()| Pass::new(SPEECH_BAND.0, true)),
            below: Pass::new(SPEECH_BAND.1, false),
        }
    }

    /// The mean power of the next stretch of samples within the band.
    fn power(&mut self, samples: &[f32]) -> f32 {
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
    /// it and the true peak within it.
    fn step(&mut self, samples: &[f32]) -> Option<(f32, f32)> {
        unsafe {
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
            let between = self.oversampled[..made].iter();
            let peak = between
                .chain(samples)
                .fold(0.0f32, |peak, s| peak.max(s.abs()));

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
            Some((block?, peak))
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
