//! The sound of one file played slower or faster at the same pitch, with FFmpeg's `atempo`
//! filter. Positions count in samples as played: from where the video begins, at the speed.

use super::audio::{CHANNELS, SAMPLE_RATE};
use super::denoise::Cleaned;
use crate::NoiseReduction;
use crate::Speed;
use ffmpeg_sys_next as ff;
use std::collections::VecDeque;
use std::ffi::{CStr, c_int};
use std::ptr::{null, null_mut};

//
// What the filter puts out depends on where it began. So that the stretched sound is the
// same wherever reading begins, as after a split, a trim or a jump, it is cut into segments
// on a fixed grid from the start of the file as played, and each segment has its own run of
// the filter. The first sample of a run is not heard; see `Join` for how one run goes over
// into the next.

/// Samples as played from the start of one segment to the next. The grid, and everything
/// else counted in samples as played, is even, so that it is a whole sample of the file at
/// every speed.
const SEGMENT: i64 = 5 * SAMPLE_RATE as i64;
/// A run starts this many samples before its segment, so that the filter has something to
/// overlap, and for the shift of its `Join`.
const RUN_UP: i64 = SAMPLE_RATE as i64 / 5;
/// Samples over which a segment fades in over the run of the one before.
const FADE: i64 = 2048;
/// A run is shifted by at most this far to match the one before: half a wave of 40 Hz.
const SHIFT: i64 = 600;
/// After fading in, the shift goes back to nothing up to this sample of the segment, so
/// evenly that it is not heard.
const GLIDE: i64 = SAMPLE_RATE as i64;
/// Samples on either side of a place between two samples that its value is read from.
const TAPS: i64 = 8;
/// Samples of the file given to the filter at once.
const PIECE: usize = 4096;

/// A file's sound at a speed.
pub struct Stretched {
    audio: Cleaned,
    speed: Speed,
    /// The run of the filter that was read last. `None` at normal speed, and until the
    /// first read.
    run: Option<Run>,
    /// How the segment that was joined last begins.
    join: Option<Join>,
}

/// How the run of a segment goes over into the one of the segment before it: it fades in
/// over it, shifted so that their waves match, and then glides back into its own place.
/// This is made from those two runs alone, so it is the same wherever reading began.
struct Join {
    segment: i64,
    /// What the run before makes of the first `FADE` samples of the segment.
    before: Vec<[f32; 2]>,
    /// How far ahead the run of the segment is read while it fades in.
    shift: i64,
    /// How alike the two are there, from 0 to 1.
    alike: f32,
}

impl Stretched {
    pub fn new(audio: Cleaned, speed: Speed) -> Stretched {
        Stretched {
            audio,
            speed,
            run: None,
            join: None,
        }
    }

    pub fn failed(&self) -> bool {
        self.audio.failed()
    }

    pub fn set_noise(&mut self, noise: NoiseReduction) {
        // What is stretched already was made from the sound as it was.
        if self.audio.set_noise(noise) {
            self.run = None;
            self.join = None;
        }
    }

    /// Adds the sound from `position` on to `out`, as `Audio::add` does.
    pub fn add(&mut self, position: i64, out: &mut [f32]) {
        if self.speed == Speed::Normal {
            return self.audio.add(position, out);
        }
        let mut at = position;
        let mut rest = out.as_chunks_mut::<CHANNELS>().0;
        while !rest.is_empty() {
            let segment = at / SEGMENT;
            let begin = segment * SEGMENT;
            let length = rest.len().min((begin + SEGMENT - at) as usize);
            let (now, later) = rest.split_at_mut(length);
            self.add_segment(segment, at, now);
            at += length as i64;
            rest = later;
        }
    }

    /// Adds the sound from `position` on, which lies in `segment` as all of `out` does.
    fn add_segment(&mut self, segment: i64, position: i64, out: &mut [[f32; 2]]) {
        let begin = segment * SEGMENT;
        let joined = segment > 0 && position < begin + GLIDE;
        if joined && self.join.as_ref().is_none_or(|j| j.segment != segment) {
            self.join = Some(self.join(segment));
        }
        let end = position + out.len() as i64;
        let margin = SHIFT + TAPS;
        self.run(segment, position - margin, end + margin);
        let run = self.run.as_ref().expect("just made");
        for (t, out) in (position..).zip(out) {
            let done = t - begin;
            let heard = match &self.join {
                Some(join) if joined && done < GLIDE => {
                    let glided = (done - FADE).max(0) as f64 / (GLIDE - FADE) as f64;
                    let shift = join.shift as f64 * (1.0 - glided);
                    let mut heard = run.between(t as f64 + shift);
                    if let Some(before) = join.before.get(done as usize) {
                        let weight = (done as f32 + 0.5) / FADE as f32;
                        let rest = 1.0 - weight;
                        // Where the two differ, their sum is quieter than either; that
                        // is made up for, so that noise does not dip.
                        let power = weight * weight + rest * rest;
                        let level = (power + 2.0 * weight * rest * join.alike).sqrt();
                        for (heard, before) in heard.iter_mut().zip(before) {
                            *heard = (before * rest + *heard * weight) / level;
                        }
                    }
                    heard
                }
                _ => run.sample(t),
            };
            for (out, sample) in out.iter_mut().zip(heard) {
                *out += sample;
            }
        }
    }

    /// The run of `segment`, holding the samples from `from` up to `to`. It goes on with
    /// the one read last if that still has them, and starts anew otherwise.
    fn run(&mut self, segment: i64, from: i64, to: i64) -> &Run {
        let begin = (segment * SEGMENT - RUN_UP).max(0);
        let from = from.max(begin);
        let goes_on = self
            .run
            .as_ref()
            .is_some_and(|run| run.segment == segment && run.filter.is_some() && from >= run.start);
        if !goes_on {
            let content = self.speed.content_samples(begin as u64) as i64;
            self.run = Some(Run {
                segment,
                filter: Filter::new(self.speed, content),
                buffer: VecDeque::new(),
                start: begin,
            });
        }
        let run = self.run.as_mut().expect("just made");
        run.hold(&mut self.audio, from, to);
        run
    }

    fn join(&mut self, segment: i64) -> Join {
        let begin = segment * SEGMENT;
        let run = self.run(segment - 1, begin, begin + FADE);
        let before: Vec<_> = (begin..begin + FADE).map(|t| run.sample(t)).collect();
        let run = self.run(segment, begin - SHIFT, begin + FADE + SHIFT);
        let after: Vec<_> = (begin - SHIFT..begin + FADE + SHIFT)
            .map(|t| run.sample(t))
            .collect();
        let (shift, alike) = best_shift(&before, &after);
        Join {
            segment,
            shift,
            alike,
            before,
        }
    }
}

/// How far `after`, which begins `SHIFT` samples early, is best read ahead to match
/// `before`, where their waves agree most and of equally good places the nearest, and how
/// alike they are there.
fn best_shift(before: &[[f32; 2]], after: &[[f32; 2]]) -> (i64, f32) {
    let mono = |pair: &[f32; 2]| f64::from(pair[0] + pair[1]);
    let before: Vec<f64> = before.iter().map(mono).collect();
    let after: Vec<f64> = after.iter().map(mono).collect();
    let energy = |samples: &[f64]| samples.iter().map(|s| s * s).sum::<f64>();
    let loudness = energy(&before);
    let mut best = (0, 0.0);
    let mut alike = 0.0;
    for shift in -SHIFT..=SHIFT {
        let there = &after[(shift + SHIFT) as usize..][..before.len()];
        let product: f64 = before.iter().zip(there).map(|(a, b)| a * b).sum();
        let scale = (loudness * energy(there)).sqrt();
        if scale < 1e-9 {
            continue;
        }
        let score = product / scale - 0.02 * shift.abs() as f64 / SHIFT as f64;
        if score > best.1 {
            best = (shift, score);
            alike = (product / scale) as f32;
        }
    }
    (best.0, alike)
}

/// What one run of the filter has made.
struct Run {
    segment: i64,
    /// `None` if FFmpeg failed; then the run is silent where it holds nothing.
    filter: Option<Filter>,
    /// Stretched samples, interleaved; the first one is at `start`.
    buffer: VecDeque<f32>,
    start: i64,
}

impl Run {
    /// Stretches up to `to` and drops what lies before `from`.
    fn hold(&mut self, audio: &mut Cleaned, from: i64, to: i64) {
        loop {
            let past = (from - self.start).max(0) as usize;
            let past = past.min(self.buffer.len() / CHANNELS);
            self.buffer.drain(..past * CHANNELS);
            self.start += past as i64;
            if self.start + (self.buffer.len() / CHANNELS) as i64 >= to {
                return;
            }
            let Some(filter) = &mut self.filter else {
                return;
            };
            if !filter.stretch(audio, &mut self.buffer) {
                self.filter = None;
            }
        }
    }

    /// The sample at `t`; silent where none is held.
    fn sample(&self, t: i64) -> [f32; 2] {
        let mut pair = [0.0; CHANNELS];
        if let Ok(index) = usize::try_from(t - self.start) {
            for (channel, sample) in pair.iter_mut().enumerate() {
                let held = self.buffer.get(index * CHANNELS + channel);
                *sample = held.copied().unwrap_or(0.0);
            }
        }
        pair
    }

    /// The sound at a place that may lie between two samples, read with a windowed sinc.
    fn between(&self, place: f64) -> [f32; 2] {
        let below = place.floor() as i64;
        let part = place - below as f64;
        if part == 0.0 {
            return self.sample(below);
        }
        let mut heard = [0.0; CHANNELS];
        for offset in 1 - TAPS..=TAPS {
            let x = std::f64::consts::PI * (offset as f64 - part);
            let window = 0.5 + 0.5 * (x / TAPS as f64).cos();
            let weight = (x.sin() / x * window) as f32;
            let sample = self.sample(below + offset);
            for (heard, sample) in heard.iter_mut().zip(sample) {
                *heard += sample * weight;
            }
        }
        heard
    }
}

/// One run of the filter over the file, from one place on.
struct Filter {
    graph: *mut ff::AVFilterGraph,
    /// Both belong to the graph.
    source: *mut ff::AVFilterContext,
    sink: *mut ff::AVFilterContext,
    frame: *mut ff::AVFrame,
    /// The sample of the file that goes in next, and how many have gone in.
    next: i64,
    fed: i64,
}

// The FFmpeg objects are owned by this value alone and have no thread affinity.
unsafe impl Send for Filter {}

impl Filter {
    /// `None` if FFmpeg cannot set it up.
    fn new(speed: Speed, from: i64) -> Option<Filter> {
        unsafe {
            let mut filter = Filter {
                graph: ff::avfilter_graph_alloc(),
                source: null_mut(),
                sink: null_mut(),
                frame: ff::av_frame_alloc(),
                next: from,
                fed: 0,
            };
            if filter.graph.is_null() || filter.frame.is_null() {
                return None;
            }
            (*filter.graph).nb_threads = 1;
            let layout = format!(
                "time_base=1/{SAMPLE_RATE}:sample_rate={SAMPLE_RATE}:sample_fmt=flt:channel_layout=stereo\0"
            );
            filter.source = filter.add(
                c"abuffer",
                CStr::from_bytes_with_nul(layout.as_bytes()).ok(),
            )?;
            let mut last = filter.source;
            // One `atempo` leaves samples out above twice the speed, so two share that.
            let factor = speed.factor();
            let steps: &[f64] = if factor > 2.0 {
                &[2.0, factor / 2.0]
            } else {
                &[factor]
            };
            for step in steps {
                let tempo = std::ffi::CString::new(format!("tempo={step}")).ok()?;
                let next = filter.add(c"atempo", Some(&tempo))?;
                if ff::avfilter_link(last, 0, next, 0) < 0 {
                    return None;
                }
                last = next;
            }
            filter.sink = filter.add(c"abuffersink", None)?;
            if ff::avfilter_link(last, 0, filter.sink, 0) < 0 {
                return None;
            }
            (ff::avfilter_graph_config(filter.graph, null_mut()) >= 0).then_some(filter)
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

    /// Feeds the next piece of the file in and appends what comes out, which may be nothing
    /// yet. `false` if the filter fails.
    fn stretch(&mut self, audio: &mut Cleaned, out: &mut VecDeque<f32>) -> bool {
        unsafe {
            let frame = self.frame;
            (*frame).format = ff::AVSampleFormat::AV_SAMPLE_FMT_FLT as c_int;
            (*frame).sample_rate = SAMPLE_RATE as c_int;
            (*frame).nb_samples = PIECE as c_int;
            (*frame).pts = self.fed;
            ff::av_channel_layout_default(&mut (*frame).ch_layout, CHANNELS as c_int);
            if ff::av_frame_get_buffer(frame, 0) < 0 {
                return false;
            }
            let samples =
                std::slice::from_raw_parts_mut((*frame).data[0].cast::<f32>(), PIECE * CHANNELS);
            // Past the file's end it stays silent.
            samples.fill(0.0);
            audio.add(self.next, samples);
            self.next += PIECE as i64;
            self.fed += PIECE as i64;
            // Takes the frame's samples and leaves it empty.
            if ff::av_buffersrc_add_frame(self.source, frame) < 0 {
                return false;
            }
            loop {
                match ff::av_buffersink_get_frame(self.sink, frame) {
                    0.. => {
                        let length = (*frame).nb_samples as usize * CHANNELS;
                        let made =
                            std::slice::from_raw_parts((*frame).data[0].cast::<f32>(), length);
                        out.extend(made);
                        ff::av_frame_unref(frame);
                    }
                    code => return code == ff::AVERROR(ff::EAGAIN),
                }
            }
        }
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        unsafe {
            ff::av_frame_free(&mut self.frame);
            ff::avfilter_graph_free(&mut self.graph);
        }
    }
}
