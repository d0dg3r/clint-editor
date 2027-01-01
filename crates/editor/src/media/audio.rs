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
/// Vorbis frames differ in length, but all are whole multiples of this many samples.
const VORBIS_GRID: i64 = 64;
/// Decoding starts this many seconds early, because decoders need a run-up after a seek.
const RUN_UP: f64 = 0.3;
/// A jump in the timestamps longer than this many seconds is kept as silence or cut.
const JUMP: f64 = 0.02;
/// The longest jump ahead that is filled with silence at once. What lies behind a longer
/// one is put aside until it is read: timestamps can say hours, or nonsense.
const LONGEST_SILENCE: i64 = 10 * SAMPLE_RATE as i64;
/// Timestamps beyond this many samples count as this.
const LAST_SAMPLE: i64 = i64::MAX / 4;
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
    /// Decoded samples behind a long jump, and the sample they begin at.
    later: Option<(i64, Vec<f32>)>,
    /// Where timestamps are coarser than a sample, as in Matroska: an input sample that
    /// a frame begins at as counted from the start of the file, and how far apart those
    /// places are. Zero apart where timestamps are exact.
    frames: (i64, i64),
    /// The time of the next input sample, unknown right after a seek.
    next_time: Option<f64>,
    ended: bool,
    #[cfg(test)]
    seeks: u32,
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
                later: None,
                frames: (0, 0),
                next_time: None,
                ended: false,
                #[cfg(test)]
                seeks: 0,
                input,
            };
            if ff::avcodec_parameters_to_context(audio.decoder, stream.codecpar) < 0 {
                return None;
            }
            (*audio.decoder).pkt_timebase = stream.time_base;
            if ff::avcodec_open2(audio.decoder, codec, null_mut()) < 0 {
                return None;
            }
            let mut audio = audio;
            let rate = (*stream.codecpar).sample_rate;
            if unit * f64::from(rate) > 1.5 {
                // The first frame says where all the others lie.
                let frame = match (*stream.codecpar).codec_id {
                    ff::AVCodecID::AV_CODEC_ID_VORBIS => VORBIS_GRID,
                    _ => i64::from((*stream.codecpar).frame_size),
                };
                audio.frames = (0, -frame.max(1));
                audio.decode();
            }
            Some(audio)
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
        let reach = match &self.later {
            Some((at, samples)) => at + (samples.len() / CHANNELS) as i64,
            None => self.end(),
        };
        // Behind the end of the sound there is nothing to look for again.
        let over = self.ended && self.next_time.is_some() && position >= reach;
        if position < self.start || (position > reach + READ_ON && !over) {
            self.seek(position);
        }
        loop {
            if let Some((at, _)) = self.later {
                // Silent up to there.
                if at >= position + wanted {
                    break;
                }
                let (at, samples) = self.later.take().expect("just seen");
                self.start = at;
                self.buffer = samples.into();
            }
            if self.ended || (self.next_time.is_some() && self.end() >= position + wanted) {
                break;
            }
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

    /// The sample behind the last one in the buffer.
    fn end(&self) -> i64 {
        self.start + (self.buffer.len() / CHANNELS) as i64
    }

    /// Whether there is no sound at `position` or after it.
    pub fn is_over(&self, position: i64) -> bool {
        self.ended && self.later.is_none() && position >= self.end()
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
        // Also before position zero: what an encoder puts there ahead of the sound is
        // needed to decode its first samples.
        self.seek_to(time);
    }

    fn seek_to(&mut self, time: f64) {
        #[cfg(test)]
        {
            self.seeks += 1;
        }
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
        self.later = None;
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
            let at = |time: f64, origin: f64| {
                let sample = ((time - origin) * f64::from(SAMPLE_RATE)).round() as i64;
                sample.clamp(-LAST_SAMPLE, LAST_SAMPLE)
            };
            let mut after_long_jump = None;
            match (self.next_time, time) {
                // The first frame after a seek says where the buffer begins.
                (None, time) => {
                    let first = (time.unwrap_or(self.origin) - self.origin) * f64::from(rate);
                    let first = self.on_frame(first.round() as i64, (*frame).nb_samples);
                    self.next_time = Some(self.origin + first as f64 / f64::from(rate));
                    let Some(start) = self.start_on_grid(first, rate) else {
                        self.ended = true;
                        return;
                    };
                    self.start = start;
                }
                // A hole in the file stays silent; an overlap is cut off.
                (Some(_), Some(time)) if jumped => {
                    let there = at(time, self.origin);
                    if there - self.end() > LONGEST_SILENCE {
                        after_long_jump = Some(there);
                    } else {
                        let length = (there - self.start).max(0) as usize;
                        self.buffer.resize(length * CHANNELS, 0.0);
                    }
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
            match after_long_jump {
                Some(there) => self.later = Some((there, converted)),
                None => self.buffer.extend(converted),
            }
        }
    }

    /// The input sample the frame read first after a seek begins at, from what its
    /// timestamp says. A rounded timestamp is put right by the place of the other frames.
    fn on_frame(&mut self, stated: i64, length: c_int) -> i64 {
        let (known, apart) = self.frames;
        match apart {
            0 => stated,
            // The first frame of the file. It may be shorter than the others, so they are
            // counted from where it ends.
            ..0 => {
                let apart = match -apart {
                    1 => i64::from(length),
                    frame => frame,
                };
                self.frames = (stated + i64::from(length), apart);
                stated
            }
            _ => known + ((stated - known) as f64 / apart as f64).round() as i64 * apart,
        }
    }

    /// Lets the resampler, just set up, begin with input sample `first`, counted from
    /// position zero, and says where its first output sample lies. Input and output
    /// samples fall together only now and then, every 147th and 160th at 44.1 kHz. From
    /// such a place on, the output is the same wherever reading began, so silence is put
    /// in from the last one up to `first`.
    unsafe fn start_on_grid(&mut self, first: i64, rate: c_int) -> Option<i64> {
        let output = i64::from(SAMPLE_RATE);
        let mut shared = (i64::from(rate), output);
        while shared.1 != 0 {
            shared = (shared.1, shared.0 % shared.1);
        }
        let (step, made) = (i64::from(rate) / shared.0, output / shared.0);
        let lead = first.rem_euclid(step);
        if lead > 0 && unsafe { ff::swr_inject_silence(self.resampler, lead as c_int) } < 0 {
            return None;
        }
        let start = first.div_euclid(step).saturating_mul(made);
        Some(start.clamp(-LAST_SAMPLE, LAST_SAMPLE))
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
            // A single channel is heard on both sides at its own level, as players do. The
            // resampler takes it for a centre speaker and would turn it down by 3 dB.
            let mono = input.nb_channels == 1;
            ff::av_channel_layout_uninit(&mut input);
            let both_sides = [1.0_f64; CHANNELS];
            if mono && made >= 0 && ff::swr_set_matrix(self.resampler, both_sides.as_ptr(), 1) < 0 {
                return false;
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// A second of tone, then a second more whose timestamps say it comes `jump` later.
    fn tone_with_a_jump(name: &str, jump: u32) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("clint-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{name}.mka"));
        let ffmpeg = Path::new(env!("FFMPEG_DIR")).join("bin");
        let status = Command::new(ffmpeg.join("ffmpeg"))
            .env("LD_LIBRARY_PATH", Path::new(env!("FFMPEG_DIR")).join("lib"))
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi"])
            .args(["-i", "sine=frequency=440:sample_rate=48000:duration=2"])
            .args(["-af", &format!("asetpts='PTS+gte(T,1)*{jump}/TB'")])
            .args(["-c:a", "pcm_s16le", "-y"])
            .arg(&file)
            .status()
            .unwrap();
        assert!(status.success());
        file
    }

    #[test]
    fn a_long_jump_in_the_timestamps_takes_no_memory() {
        const JUMP: u32 = 200;
        let file = tone_with_a_jump("jump", JUMP);
        let mut audio = Audio::open(&file).unwrap();
        let second = SAMPLE_RATE as usize;
        let mut largest = 0;
        let mut loud = Vec::new();
        for at in 0..JUMP + 3 {
            let mut out = vec![0.0; second * CHANNELS];
            audio.add(i64::from(at) * i64::from(SAMPLE_RATE), &mut out);
            largest = largest.max(audio.buffer.capacity());
            // The jump does not fall exactly on a second: a few samples do not count.
            if out.iter().filter(|sample| sample.abs() > 0.05).count() > second / 2 {
                loud.push(at);
            }
        }
        // Windows deletes no file that is open.
        drop(audio);
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();

        // The sound behind the jump is still where its timestamps say.
        assert_eq!(loud, [0, JUMP + 1]);
        assert!(largest < 20 * second * CHANNELS, "{largest}");
    }

    #[test]
    fn reading_past_the_end_of_the_sound_does_not_seek_again() {
        let file = tone_with_a_jump("past_the_end", 0);
        let mut audio = Audio::open(&file).expect("the file has sound");
        let rate = i64::from(SAMPLE_RATE);
        let mut out = vec![0.0; 4800 * CHANNELS];
        // Longer than the sound lasts, in the pieces a film is mixed in.
        for second in 0..3 {
            audio.add(second * rate, &mut out);
        }
        audio.add(5 * rate, &mut out);
        let seeks = audio.seeks;

        for second in 6..20 {
            audio.add(second * rate, &mut out);
        }
        assert_eq!(audio.seeks, seeks);

        // Back into the sound, it is there again.
        out.fill(0.0);
        audio.add(rate / 2, &mut out);
        assert!(out.iter().any(|sample| sample.abs() > 0.05));
        drop(audio);
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
