//! The sound of one file as 48 kHz stereo, readable from any position.

use super::Input;
use ffmpeg_sys_next as ff;
use std::collections::VecDeque;
use std::ffi::c_int;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;

/// Samples per second and channel of everything the editor mixes.
pub const SAMPLE_RATE: u32 = 48_000;
/// Left and right.
pub const CHANNELS: usize = 2;

/// A read this far ahead of what is decoded seeks instead of decoding up to it.
const READ_ON: i64 = SAMPLE_RATE as i64;
/// Decoding starts this many seconds early, because decoders need a run-up after a seek.
const RUN_UP: f64 = 0.3;
/// A jump in the timestamps longer than this many seconds is kept as silence or cut.
const JUMP: f64 = 0.02;
/// After this many failures in a row the rest of the file counts as unreadable.
const MAX_ERRORS: u32 = 100;

pub struct Audio {
    input: Input,
    decoder: *mut ff::AVCodecContext,
    resampler: *mut ff::SwrContext,
    /// Format, rate and channels the resampler is set up for.
    resampling: (c_int, c_int, c_int),
    packet: *mut ff::AVPacket,
    frame: *mut ff::AVFrame,
    stream: c_int,
    /// Seconds per timestamp unit of the stream.
    unit: f64,
    /// The time of the file at which its video begins: position zero.
    origin: f64,
    /// Decoded samples, interleaved; the first one is at `start`.
    buffer: VecDeque<f32>,
    start: i64,
    /// The time of the next input sample, unknown right after a seek.
    next_time: Option<f64>,
    ended: bool,
}

// The FFmpeg objects are owned by this value alone and have no thread affinity.
unsafe impl Send for Audio {}

impl Audio {
    /// `None` if the file has no sound that can be decoded.
    pub fn open(path: &Path) -> Option<Audio> {
        let input = Input::open(path)?;
        unsafe {
            let find = |kind| ff::av_find_best_stream(input.0, kind, -1, -1, null_mut(), 0);
            let index = find(ff::AVMediaType::AVMEDIA_TYPE_AUDIO);
            if index < 0 {
                return None;
            }
            let mut video = find(ff::AVMediaType::AVMEDIA_TYPE_VIDEO);
            // The cover of a piece of music is no video to keep step with.
            if video >= 0 {
                let stream = &**(*input.0).streams.add(video as usize);
                if stream.disposition & ff::AV_DISPOSITION_ATTACHED_PIC as c_int != 0 {
                    video = -1;
                }
            }
            let stream = &**(*input.0).streams.add(index as usize);
            let unit = ff::av_q2d(stream.time_base);
            // Sound and picture are placed by the same clock, the one of the file.
            let first = if video >= 0 {
                *(*input.0).streams.add(video as usize)
            } else {
                *(*input.0).streams.add(index as usize)
            };
            let origin = match (*first).start_time {
                ff::AV_NOPTS_VALUE => 0.0,
                start => start as f64 * ff::av_q2d((*first).time_base),
            };
            input.only(index);
            let codec = ff::avcodec_find_decoder((*stream.codecpar).codec_id);
            if codec.is_null() {
                return None;
            }
            let audio = Audio {
                decoder: ff::avcodec_alloc_context3(codec),
                resampler: null_mut(),
                resampling: (0, 0, 0),
                packet: ff::av_packet_alloc(),
                frame: ff::av_frame_alloc(),
                stream: index,
                unit,
                origin,
                buffer: VecDeque::new(),
                start: 0,
                next_time: None,
                ended: false,
                input,
            };
            if ff::avcodec_parameters_to_context(audio.decoder, stream.codecpar) < 0 {
                return None;
            }
            (*audio.decoder).pkt_timebase = stream.time_base;
            (ff::avcodec_open2(audio.decoder, codec, null_mut()) >= 0).then_some(audio)
        }
    }

    /// How long the sound lasts, counted from position zero. `None` if the file does not
    /// say.
    pub fn length(&self) -> Option<Duration> {
        let seconds = unsafe {
            let format = &*self.input.0;
            let stream = &**format.streams.add(self.stream as usize);
            if stream.duration > 0 {
                let late = match stream.start_time {
                    ff::AV_NOPTS_VALUE => 0.0,
                    start => start as f64 * self.unit - self.origin,
                };
                stream.duration as f64 * self.unit + late
            } else {
                format.duration.max(0) as f64 / f64::from(ff::AV_TIME_BASE)
            }
        };
        (seconds > 0.0).then(|| Duration::from_micros((seconds * 1e6).round() as u64))
    }

    /// Whether the file could not be read, so that sound is missing from what was added.
    pub fn failed(&self) -> bool {
        self.input.failed()
    }

    /// Adds the sound from `position` on, counted in samples from where the video begins,
    /// to `out`. Where the file has no sound, `out` stays as it is.
    pub fn add(&mut self, position: i64, out: &mut [f32]) {
        let wanted = (out.len() / CHANNELS) as i64;
        let end = |audio: &Audio| audio.start + (audio.buffer.len() / CHANNELS) as i64;
        if position < self.start || position > end(self) + READ_ON {
            self.seek(position);
        }
        while !self.ended && (self.next_time.is_none() || end(self) < position + wanted) {
            self.decode();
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

    fn seek(&mut self, position: i64) {
        let time = self.origin + position as f64 / f64::from(SAMPLE_RATE) - RUN_UP;
        // Before the beginning there is nothing to run up with.
        self.seek_to(time.max(self.origin));
    }

    fn seek_to(&mut self, time: f64) {
        unsafe {
            ff::av_seek_frame(
                self.input.0,
                self.stream,
                (time / self.unit) as i64,
                ff::AVSEEK_FLAG_BACKWARD as c_int,
            );
            ff::avcodec_flush_buffers(self.decoder);
            ff::swr_free(&mut self.resampler);
        }
        self.buffer.clear();
        self.start = 0;
        self.next_time = None;
        self.ended = false;
    }

    /// Decodes the next piece of sound into the buffer.
    fn decode(&mut self) {
        let mut errors = 0;
        while errors < MAX_ERRORS {
            unsafe {
                match ff::avcodec_receive_frame(self.decoder, self.frame) {
                    0 => return self.resample(),
                    ff::AVERROR_EOF => break,
                    code if code == ff::AVERROR(ff::EAGAIN) => self.send_packet(&mut errors),
                    _ => errors += 1,
                }
            }
        }
        self.ended = true;
    }

    /// Feeds the decoder the next packet of the sound, or tells it that the file has ended.
    unsafe fn send_packet(&mut self, errors: &mut u32) {
        unsafe {
            loop {
                if ff::av_read_frame(self.input.0, self.packet) < 0 {
                    ff::avcodec_send_packet(self.decoder, null());
                    return;
                }
                let ours = (*self.packet).stream_index == self.stream;
                if ours && ff::avcodec_send_packet(self.decoder, self.packet) < 0 {
                    *errors += 1;
                }
                ff::av_packet_unref(self.packet);
                if ours {
                    return;
                }
            }
        }
    }

    /// Converts the decoded frame and appends it where its timestamp says.
    unsafe fn resample(&mut self) {
        unsafe {
            let frame = self.frame;
            let (rate, channels) = ((*frame).sample_rate, (*frame).ch_layout.nb_channels);
            if rate <= 0 || channels <= 0 {
                return;
            }
            let stated = (*frame).best_effort_timestamp;
            let time = (stated != ff::AV_NOPTS_VALUE).then_some(stated as f64 * self.unit);
            let format = ((*frame).format, rate, channels);
            let jumped = match (time, self.next_time) {
                (Some(time), Some(next)) => (time - next).abs() > JUMP,
                _ => false,
            };
            if self.resampler.is_null() || self.resampling != format || jumped {
                if !self.set_up_resampler() {
                    self.ended = true;
                    return;
                }
                self.resampling = format;
            }
            let at =
                |time: f64, origin: f64| ((time - origin) * f64::from(SAMPLE_RATE)).round() as i64;
            match (self.next_time, time) {
                // The first frame after a seek says where the buffer begins.
                (None, time) => {
                    self.start = at(time.unwrap_or(self.origin), self.origin);
                }
                // A hole in the file stays silent; an overlap is cut off.
                (Some(_), Some(time)) if jumped => {
                    let length = (at(time, self.origin) - self.start).max(0) as usize;
                    self.buffer.resize(length * CHANNELS, 0.0);
                }
                _ => {}
            }
            let next = if jumped {
                time
            } else {
                self.next_time.or(time)
            };
            self.next_time = Some(
                next.unwrap_or(self.origin) + f64::from((*frame).nb_samples) / f64::from(rate),
            );

            let space = ff::swr_get_out_samples(self.resampler, (*frame).nb_samples).max(0);
            let mut converted = vec![0.0f32; space as usize * CHANNELS];
            let mut planes = [converted.as_mut_ptr().cast::<u8>()];
            let made = ff::swr_convert(
                self.resampler,
                planes.as_mut_ptr(),
                space,
                (*frame).extended_data.cast::<*const u8>(),
                (*frame).nb_samples,
            );
            converted.truncate(made.max(0) as usize * CHANNELS);
            self.buffer.extend(converted);
        }
    }

    unsafe fn set_up_resampler(&mut self) -> bool {
        unsafe {
            ff::swr_free(&mut self.resampler);
            let frame = self.frame;
            let mut stereo: ff::AVChannelLayout = std::mem::zeroed();
            ff::av_channel_layout_default(&mut stereo, CHANNELS as c_int);
            let mut input: ff::AVChannelLayout = std::mem::zeroed();
            // Some files only say how many channels they have, not which.
            if (*frame).ch_layout.order == ff::AVChannelOrder::AV_CHANNEL_ORDER_UNSPEC {
                ff::av_channel_layout_default(&mut input, (*frame).ch_layout.nb_channels);
            } else if ff::av_channel_layout_copy(&mut input, &(*frame).ch_layout) < 0 {
                return false;
            }
            let decoded: ff::AVSampleFormat = std::mem::transmute((*frame).format);
            let made = ff::swr_alloc_set_opts2(
                &mut self.resampler,
                &stereo,
                ff::AVSampleFormat::AV_SAMPLE_FMT_FLT,
                SAMPLE_RATE as c_int,
                &input,
                decoded,
                (*frame).sample_rate,
                0,
                null_mut(),
            );
            ff::av_channel_layout_uninit(&mut input);
            made >= 0 && ff::swr_init(self.resampler) >= 0
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            ff::swr_free(&mut self.resampler);
            ff::av_frame_free(&mut self.frame);
            ff::av_packet_free(&mut self.packet);
            ff::avcodec_free_context(&mut self.decoder);
        }
    }
}
