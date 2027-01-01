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

/// A read this far ahead of what is made starts anew instead of stretching up to it.
const READ_ON: i64 = SAMPLE_RATE as i64;
/// Stretching starts this many samples early, so that the filter has something to overlap.
const RUN_UP: i64 = SAMPLE_RATE as i64 / 5;
/// Samples of the file given to the filter at once.
const PIECE: usize = 4096;

/// A file's sound at a speed.
pub struct Stretched {
    audio: Cleaned,
    speed: Speed,
    /// `None` at normal speed, and until the first read.
    filter: Option<Filter>,
    /// Stretched samples, interleaved; the first one is at `start`.
    buffer: VecDeque<f32>,
    start: i64,
}

impl Stretched {
    pub fn new(audio: Cleaned, speed: Speed) -> Stretched {
        Stretched {
            audio,
            speed,
            filter: None,
            buffer: VecDeque::new(),
            start: 0,
        }
    }

    pub fn failed(&self) -> bool {
        self.audio.failed()
    }

    pub fn set_noise(&mut self, noise: NoiseReduction) {
        // What is stretched already was made from the sound as it was.
        if self.audio.set_noise(noise) {
            self.filter = None;
            self.buffer.clear();
        }
    }

    /// Adds the sound from `position` on to `out`, as `Audio::add` does.
    pub fn add(&mut self, position: i64, out: &mut [f32]) {
        if self.speed == Speed::Normal {
            return self.audio.add(position, out);
        }
        let wanted = (out.len() / CHANNELS) as i64;
        let end = |held: &Stretched| held.start + (held.buffer.len() / CHANNELS) as i64;
        if self.filter.is_none() || position < self.start || position > end(self) + READ_ON {
            self.restart(position);
        }
        while end(self) < position + wanted {
            let Some(filter) = &mut self.filter else {
                break;
            };
            if !filter.stretch(&mut self.audio, &mut self.buffer) {
                self.filter = None;
                break;
            }
            self.forget(position);
        }
        self.forget(position);
        let offset = ((self.start - position).max(0) as usize) * CHANNELS;
        if let Some(out) = out.get_mut(offset..) {
            for (out, sample) in out.iter_mut().zip(&self.buffer) {
                *out += sample;
            }
        }
    }

    /// Drops the samples before `position`.
    fn forget(&mut self, position: i64) {
        let past = (position - self.start).max(0) as usize;
        let past = past.min(self.buffer.len() / CHANNELS);
        self.buffer.drain(..past * CHANNELS);
        self.start += past as i64;
    }

    fn restart(&mut self, position: i64) {
        // An even number, so that it is a whole sample of the file at every speed.
        self.start = (position - RUN_UP).max(0) & !1;
        self.buffer.clear();
        let from = self.speed.content_samples(self.start as u64) as i64;
        self.filter = Filter::new(self.speed, from);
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
