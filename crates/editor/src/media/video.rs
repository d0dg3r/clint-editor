//! One video file, opened for reading.

use super::decoder::{Decoder, Decoding, Devices};
use super::frame::{Frame, Orientation};
use ffmpeg_sys_next as ff;
use std::ffi::{CString, c_int};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;

/// After this many pictures that the graphics card does not hand over, the CPU takes over.
const MAX_LOST: u32 = 3;

/// After this many failures in a row the rest of the file counts as unreadable.
const MAX_ERRORS: u32 = 100;

/// Why a file cannot be used as a video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The file cannot be opened or is not in a known format.
    Unreadable,
    /// The file is readable but has no moving picture.
    NoVideo,
    /// There is no decoder for the video.
    UnsupportedCodec,
}

/// An opened file.
struct Input(*mut ff::AVFormatContext);

impl Drop for Input {
    fn drop(&mut self) {
        unsafe { ff::avformat_close_input(&mut self.0) }
    }
}

pub struct Video {
    input: Input,
    decoder: Decoder,
    packet: *mut ff::AVPacket,
    stream: c_int,
    /// Seconds per timestamp unit of the stream.
    unit: f64,
    /// Timestamp of the first picture.
    start: i64,
    length: Duration,
    orientation: Orientation,
}

// The FFmpeg objects are owned by this value alone and have no thread affinity.
unsafe impl Send for Video {}

impl Video {
    pub fn open(
        path: &Path,
        decoding: Decoding,
        devices: &mut Devices,
    ) -> Result<Video, OpenError> {
        let name = path
            .to_str()
            .and_then(|path| CString::new(path).ok())
            .ok_or(OpenError::Unreadable)?;
        unsafe {
            let mut format = null_mut();
            if ff::avformat_open_input(&mut format, name.as_ptr(), null(), null_mut()) < 0 {
                return Err(OpenError::Unreadable);
            }
            // Closes the file on every early return.
            let input = Input(format);
            if ff::avformat_find_stream_info(format, null_mut()) < 0 {
                return Err(OpenError::Unreadable);
            }
            let index = ff::av_find_best_stream(
                format,
                ff::AVMediaType::AVMEDIA_TYPE_VIDEO,
                -1,
                -1,
                null_mut(),
                0,
            );
            if index < 0 || is_still_picture(format) {
                return Err(OpenError::NoVideo);
            }
            let stream = &**(*format).streams.add(index as usize);
            let unit = ff::av_q2d(stream.time_base);
            let start = match stream.start_time {
                ff::AV_NOPTS_VALUE => 0,
                start => start,
            };
            let seconds = if stream.duration > 0 {
                stream.duration as f64 * unit
            } else {
                (*format).duration.max(0) as f64 / f64::from(ff::AV_TIME_BASE)
            };
            let length = Duration::from_micros((seconds * 1e6).round() as u64);
            if length.is_zero() || is_text((*stream.codecpar).codec_id) {
                return Err(OpenError::NoVideo);
            }
            let decoder = Decoder::open(stream.codecpar, decoding, devices)
                .ok_or(OpenError::UnsupportedCodec)?;
            Ok(Video {
                orientation: Orientation::of(stream.codecpar),
                packet: ff::av_packet_alloc(),
                stream: index,
                input,
                decoder,
                unit,
                start,
                length,
            })
        }
    }

    pub fn length(&self) -> Duration {
        self.length
    }

    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// The name of the way to the graphics card, if it decodes this video.
    pub fn hardware(&self) -> Option<&'static str> {
        self.decoder.hardware
    }

    /// The picture shown at `time` from the start of the video, in main memory: the last one
    /// that begins at or before it. `None` if nothing can be decoded.
    pub fn frame_at(&mut self, time: Duration) -> Option<Frame> {
        // Half a millisecond of slack, so that rounding does not give the picture before.
        let exact = self.start + ((time.as_secs_f64() + 0.0005) / self.unit) as i64;
        let mut wanted = exact;
        if self.decoder.hardware.is_some() {
            for _ in 0..MAX_LOST {
                let Some((frame, at)) = self.decoded_at(wanted) else {
                    break;
                };
                if !frame.on_graphics_card() {
                    // The card refused the video and FFmpeg decoded it on one CPU thread.
                    self.use_cpu();
                    return Some(frame);
                }
                match frame.downloaded() {
                    Some(copy) => return Some(copy),
                    // Seen with VAAPI on Intel: one lost picture is skipped.
                    None => wanted = at - 1,
                }
            }
            self.use_cpu();
        }
        self.decoded_at(exact).map(|(frame, _)| frame)
    }

    /// Changes to CPU decoding for good.
    fn use_cpu(&mut self) {
        unsafe {
            let stream = *(*self.input.0).streams.add(self.stream as usize);
            if let Some(decoder) = Decoder::on_cpu((*stream).codecpar) {
                self.decoder = decoder;
            }
        }
    }

    fn decoded_at(&mut self, wanted: i64) -> Option<(Frame, i64)> {
        match self.decode_until(wanted, wanted) {
            Some((frame, at)) if at <= wanted => Some((frame, at)),
            // The seek landed too late, or the first pictures are lost: from the beginning.
            later => self.decode_until(self.start, wanted).or(later),
        }
    }

    /// Seeks to `from` and decodes up to the picture shown at `wanted`, with its timestamp.
    fn decode_until(&mut self, from: i64, wanted: i64) -> Option<(Frame, i64)> {
        unsafe {
            ff::av_seek_frame(
                self.input.0,
                self.stream,
                from,
                ff::AVSEEK_FLAG_BACKWARD as c_int,
            );
        }
        self.decoder.flush();
        let mut shown = None;
        while let Some((frame, at)) = self.next_frame() {
            if at > wanted && shown.is_some() {
                break;
            }
            shown = Some((frame, at));
            if at >= wanted {
                break;
            }
        }
        shown
    }

    /// The next picture that can be decoded. Damaged data is skipped.
    fn next_frame(&mut self) -> Option<(Frame, i64)> {
        let mut errors = 0;
        let mut frame = Frame::empty();
        while errors < MAX_ERRORS {
            unsafe {
                match self.decoder.receive(&mut frame) {
                    0 => {
                        let at = frame.timestamp();
                        return Some((frame, at));
                    }
                    ff::AVERROR_EOF => return None,
                    code if code == ff::AVERROR(ff::EAGAIN) => self.send_packet(&mut errors),
                    _ => errors += 1,
                }
            }
        }
        None
    }

    /// Feeds the decoder the next packet of the video, or tells it that the file has ended.
    unsafe fn send_packet(&mut self, errors: &mut u32) {
        unsafe {
            loop {
                if ff::av_read_frame(self.input.0, self.packet) < 0 {
                    self.decoder.send(null());
                    return;
                }
                let ours = (*self.packet).stream_index == self.stream;
                if ours && self.decoder.send(self.packet) < 0 {
                    *errors += 1;
                }
                ff::av_packet_unref(self.packet);
                if ours {
                    return;
                }
            }
        }
    }
}

/// FFmpeg also renders text files as a video, as old terminals showed them.
fn is_text(codec: ff::AVCodecID) -> bool {
    use ff::AVCodecID::*;
    matches!(
        codec,
        AV_CODEC_ID_ANSI | AV_CODEC_ID_BINTEXT | AV_CODEC_ID_XBIN | AV_CODEC_ID_IDF
    )
}

/// Photos open as videos of one picture, in the formats `image2` and `..._pipe`.
unsafe fn is_still_picture(format: *const ff::AVFormatContext) -> bool {
    let name = unsafe { std::ffi::CStr::from_ptr((*(*format).iformat).name) }.to_bytes();
    name == b"image2" || name.ends_with(b"_pipe")
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe { ff::av_packet_free(&mut self.packet) }
    }
}
