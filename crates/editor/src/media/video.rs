//! One video file, opened for reading.

use super::Input;
use super::decoder::{Decoder, Decoding, Devices};
use super::frame::{Frame, Orientation};
use super::heif;
use super::photos::{Key, Photos, Still};
use super::shrink::Shrinker;
use crate::render::Size;
use ffmpeg_sys_next as ff;
use std::ffi::c_int;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::Duration;

/// Up to this far ahead the next picture is reached by decoding on instead of seeking.
const READ_ON: f64 = 1.0;

/// After this many pictures that the graphics card does not hand over, the CPU takes over.
const MAX_LOST: u32 = 3;

/// After this many failures in a row the rest of the file counts as unreadable.
const MAX_ERRORS: u32 = 100;

/// A photo with a longer side is scaled down to this once: enough for a 4K film, and much
/// quicker to draw.
pub(crate) const LARGEST_PHOTO: u32 = 3840;

/// How long the longer side of a photo is kept at most, so that a shown part of it still
/// has its own pixels. A photo of this size takes 100 MB or so.
pub(crate) const LARGEST_CROPPED_PHOTO: u32 = 8192;

/// Why a file cannot be used as a video or photo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The file cannot be opened or is not in a known format.
    Unreadable,
    /// The file is readable but has no picture.
    NoVideo,
    /// There is no decoder for the video or photo.
    UnsupportedCodec,
    /// The file was to be a sound, and there is none to be heard in it.
    NoSound,
    /// The file is a sound recording and has no picture for a clip.
    Sound,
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
    /// The picture last decoded to, and the one after it, with their timestamps.
    /// They may still be in the memory of the graphics card.
    current: Option<(Frame, i64)>,
    ahead: Option<(Frame, i64)>,
    /// A photo: a file with a single picture and no length of its own.
    photo: bool,
    /// The picture of a photo once it is decoded, ready for the renderer.
    still: Option<Frame>,
    /// Where the picture of a photo is to be kept once it is decoded.
    keep: Option<(Arc<Photos>, Key)>,
    /// The longer side a photo is scaled down to.
    photo_within: u32,
    /// Whether the photo is kept smaller than its file has it.
    reduced: bool,
    /// Preview: the longer side a copied picture may have. Export leaves this unset.
    largest: Option<u32>,
    /// Scales pictures on the graphics card while `largest` is set.
    shrinker: Option<Shrinker>,
}

// The FFmpeg objects are owned by this value alone and have no thread affinity.
unsafe impl Send for Video {}

impl Video {
    pub fn open(
        path: &Path,
        decoding: Decoding,
        devices: &mut Devices,
    ) -> Result<Video, OpenError> {
        Video::open_within(path, decoding, devices, LARGEST_PHOTO, None)
    }

    /// Like `open`, keeping a photo up to `photo_within` on its longer side. A photo that
    /// is among `photos` is not decoded again, and one that is decoded joins them.
    pub fn open_within(
        path: &Path,
        decoding: Decoding,
        devices: &mut Devices,
        photo_within: u32,
        photos: Option<&Arc<Photos>>,
    ) -> Result<Video, OpenError> {
        // Asked before the file is read, so that a change while reading is noticed.
        let keep = photos.and_then(|photos| Some((photos.clone(), Key::of(path, photo_within)?)));
        let kept = keep.as_ref().and_then(|(photos, key)| photos.get(key));
        let input = Input::open(path).ok_or(OpenError::Unreadable)?;
        unsafe {
            let format = input.0;
            if heif::is_heif(format) {
                return Video::heif(input, photo_within, keep, kept);
            }
            let index = ff::av_find_best_stream(
                format,
                ff::AVMediaType::AVMEDIA_TYPE_VIDEO,
                -1,
                -1,
                null_mut(),
                0,
            );
            let cover = |index| {
                let stream = &**(*format).streams.add(index as usize);
                stream.disposition & ff::AV_DISPOSITION_ATTACHED_PIC != 0
            };
            if index < 0 || cover(index) {
                let audio = ff::AVMediaType::AVMEDIA_TYPE_AUDIO;
                let found = ff::av_find_best_stream(format, audio, -1, -1, null_mut(), 0);
                return Err(if found >= 0 {
                    OpenError::Sound
                } else {
                    OpenError::NoVideo
                });
            }
            let stream = &**(*format).streams.add(index as usize);
            let mut photo = is_still_picture(format);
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
            if (!photo && length.is_zero()) || is_text((*stream.codecpar).codec_id) {
                return Err(OpenError::NoVideo);
            }
            input.only(index);
            // A single picture gains nothing from the graphics card.
            let decoding = if photo { Decoding::CpuOnly } else { decoding };
            let decoder = Decoder::open(stream.codecpar, decoding, devices)
                .ok_or(OpenError::UnsupportedCodec)?;
            let gif = stream.codecpar.as_ref().map(|p| p.codec_id)
                == Some(ff::AVCodecID::AV_CODEC_ID_GIF);
            let mut video = Video {
                orientation: Orientation::of(stream.codecpar),
                packet: ff::av_packet_alloc(),
                stream: index,
                input,
                decoder,
                unit,
                start,
                length,
                current: None,
                ahead: None,
                photo,
                still: None,
                keep: None,
                photo_within,
                reduced: false,
                largest: None,
                shrinker: None,
            };
            // A GIF is a moving picture only if there is a second one.
            if gif {
                photo = video.next_frame().is_some() && video.next_frame().is_none();
                video.photo = photo;
                video.seek(video.start);
            }
            if video.photo {
                match kept {
                    Some(still) => video.take(still),
                    None => video.keep = keep,
                }
            }
            Ok(video)
        }
    }

    /// A HEIC or AVIF photo. It is decoded at once, so that a damaged one is noticed.
    fn heif(
        input: Input,
        photo_within: u32,
        keep: Option<(Arc<Photos>, Key)>,
        kept: Option<Still>,
    ) -> Result<Video, OpenError> {
        let (decoder, stream, still) = match kept {
            // Nothing is left to decode; the decoder only stands by.
            Some(still) => {
                let parameters = unsafe { (**(*input.0).streams).codecpar };
                let decoder = unsafe { Decoder::for_picture(parameters) };
                (decoder.ok_or(OpenError::UnsupportedCodec)?, 0, still)
            }
            None => {
                let photo = heif::read(&input, photo_within)?;
                let still = Still {
                    frame: photo.frame,
                    orientation: photo.orientation,
                    reduced: photo.reduced,
                };
                if let Some((photos, key)) = keep
                    && !input.failed()
                    && let Some(frame) = still.frame.share()
                {
                    photos.keep(key, Still { frame, ..still });
                }
                (photo.decoder, photo.stream, still)
            }
        };
        let mut video = Video {
            input,
            decoder,
            packet: unsafe { ff::av_packet_alloc() },
            stream,
            unit: 1.0,
            start: 0,
            length: Duration::ZERO,
            orientation: Orientation::default(),
            current: None,
            ahead: None,
            photo: true,
            still: None,
            keep: None,
            photo_within,
            reduced: false,
            largest: None,
            shrinker: None,
        };
        video.take(still);
        Ok(video)
    }

    /// Has the picture of a photo without decoding it.
    fn take(&mut self, still: Still) {
        self.still = Some(still.frame);
        self.orientation = still.orientation;
        self.reduced = still.reduced;
    }

    /// Preview copies: pictures larger than `largest` on their longer side are made
    /// smaller on the graphics card first. `None` copies them as they are, for export.
    pub fn show_within(&mut self, largest: Option<u32>) {
        if self.largest != largest {
            self.largest = largest;
            self.shrinker = None;
        }
    }

    /// Whether the file could not be read, so that pictures given since may be old ones.
    pub fn failed(&self) -> bool {
        self.input.failed()
    }

    /// Whether this is a photo rather than a video.
    pub fn is_photo(&self) -> bool {
        self.photo
    }

    /// Whether this is a photo that has to be opened again to be `within` on its longer
    /// side, as far as its file has that many pixels.
    pub fn holds_less_than(&self, within: u32) -> bool {
        self.photo && self.reduced && within > self.photo_within
    }

    /// The picture of a photo, decoded on first use.
    fn still(&mut self) -> Option<Frame> {
        if self.still.is_none() {
            let (frame, _) = self.next_frame()?;
            self.orientation = frame.orientation().unwrap_or(self.orientation);
            let (width, height) = frame.size();
            self.reduced = width.max(height) > self.photo_within;
            self.still = frame.fitted(self.photo_within);
            if let Some((photos, key)) = self.keep.take()
                && !self.input.failed()
                && let Some(frame) = self.still.as_ref().and_then(Frame::share)
            {
                let still = Still {
                    frame,
                    orientation: self.orientation,
                    reduced: self.reduced,
                };
                photos.keep(key, still);
            }
        }
        self.still.as_ref()?.share()
    }

    pub fn length(&self) -> Duration {
        self.length
    }

    /// Pictures per second on average, as phones record at a varying rate.
    pub fn pictures_per_second(&self) -> f64 {
        let rate = unsafe {
            let stream = *(*self.input.0).streams.add(self.stream as usize);
            match (*stream).avg_frame_rate {
                average if average.num > 0 && average.den > 0 => average,
                _ => (*stream).r_frame_rate,
            }
        };
        if rate.num > 0 && rate.den > 0 {
            f64::from(rate.num) / f64::from(rate.den)
        } else {
            0.0
        }
    }

    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// The size the picture is meant to be seen in: with square pixels and the right way up.
    /// For a photo this is known only once it has been decoded.
    pub fn shape(&self) -> Size {
        // A decoded photo is asked itself: a tiled one is larger than its stream says.
        let (width, height, aspect) = match &self.still {
            Some(picture) => {
                let (width, height) = picture.size();
                (width, height, f64::from(picture.pixel_aspect()))
            }
            None => self.stream_shape(),
        };
        let size = Size {
            width: (f64::from(width) * aspect).round().max(1.0) as u32,
            height: height.max(1),
        };
        if self.orientation.swaps_sides() {
            size.turned()
        } else {
            size
        }
    }

    /// Width, height and width of a pixel per height, as the file says for its stream.
    fn stream_shape(&self) -> (u32, u32, f64) {
        let (width, height, aspect) = unsafe {
            let format = self.input.0;
            let stream = *(*format).streams.add(self.stream as usize);
            let aspect = ff::av_guess_sample_aspect_ratio(format, stream, null_mut());
            let parameters = &*(*stream).codecpar;
            (parameters.width, parameters.height, aspect)
        };
        let aspect = if aspect.num > 0 && aspect.den > 0 {
            f64::from(aspect.num) / f64::from(aspect.den)
        } else {
            1.0
        };
        (width.max(0) as u32, height.max(0) as u32, aspect)
    }

    /// The name of the way to the graphics card, if it decodes this video.
    pub fn hardware(&self) -> Option<&'static str> {
        self.decoder.hardware
    }

    /// The picture shown at `time` from the start of the video, in main memory: the last one
    /// that begins at or before it. `None` if nothing can be decoded.
    ///
    /// Asking for later and later times decodes each picture once.
    pub fn frame_at(&mut self, time: Duration) -> Option<Frame> {
        if self.photo {
            return self.still();
        }
        let exact = self.timestamp(time);
        let mut wanted = exact;
        if self.decoder.hardware.is_some() {
            for _ in 0..MAX_LOST {
                let Some(at) = self.position(wanted) else {
                    break;
                };
                let (frame, _) = self.current.as_ref()?;
                if !frame.on_graphics_card() {
                    // The card refused the video and FFmpeg decoded it on one CPU thread.
                    let frame = frame.share();
                    self.use_cpu();
                    return frame;
                }
                let frame = frame.share()?;
                match self.copied(&frame) {
                    Some(copy) => return Some(copy),
                    // Seen with VAAPI on Intel: one lost picture is skipped.
                    None => wanted = at - 1,
                }
            }
            self.use_cpu();
        }
        self.position(exact)?;
        self.current.as_ref()?.0.share()
    }

    /// The key frame at or before `time`, which is shown without decoding what lies between.
    /// One from before `earliest` will not do: the exact picture is made then.
    pub fn key_frame_at(&mut self, time: Duration, earliest: Duration) -> Option<Frame> {
        if self.photo {
            return self.still();
        }
        let wanted = self.timestamp(time);
        let earliest = self.start + (earliest.as_secs_f64() / self.unit) as i64;
        self.seek(wanted);
        self.current = self.next_frame();
        // Read before anything else: with it, decoding can go on from the key picture.
        self.ahead = self.next_frame();
        match &self.current {
            Some((_, at)) if (earliest..=wanted).contains(at) => {}
            // Too early, or the seek landed too late: the exact way also searches from the
            // beginning.
            _ => return self.frame_at(time),
        }
        let (frame, _) = self.current.as_ref()?;
        if frame.on_graphics_card() {
            let frame = frame.share()?;
            match self.copied(&frame) {
                Some(copy) => Some(copy),
                None => self.frame_at(time),
            }
        } else {
            frame.share()
        }
    }

    /// A copy of a picture that is still on the graphics card.
    fn copied(&mut self, frame: &Frame) -> Option<Frame> {
        if let Some(largest) = self.largest
            && let Some(copy) = Shrinker::copy(&mut self.shrinker, frame, largest)
        {
            return Some(copy);
        }
        frame.downloaded()
    }

    /// The timestamp of a time from the start of the video.
    fn timestamp(&self, time: Duration) -> i64 {
        // Half a millisecond of slack, so that rounding does not give the picture before.
        self.start + ((time.as_secs_f64() + 0.0005) / self.unit) as i64
    }

    /// Changes to CPU decoding for good.
    fn use_cpu(&mut self) {
        unsafe {
            let stream = *(*self.input.0).streams.add(self.stream as usize);
            if let Some(decoder) = Decoder::on_cpu((*stream).codecpar) {
                self.decoder = decoder;
                self.current = None;
                self.ahead = None;
                self.shrinker = None;
            }
        }
    }

    /// Makes `current` the picture shown at `wanted` and returns its timestamp.
    fn position(&mut self, wanted: i64) -> Option<i64> {
        let near = (READ_ON / self.unit) as i64;
        let onwards = self.current.as_ref().is_some_and(|&(_, at)| {
            // Also without seeking: the current picture simply stays up for long.
            let stays = self.ahead.as_ref().is_none_or(|&(_, next)| next > wanted);
            at <= wanted && (stays || wanted - at <= near)
        });
        if onwards {
            while self.ahead.as_ref().is_some_and(|&(_, next)| next <= wanted) {
                self.current = self.ahead.take();
                self.ahead = self.next_frame();
            }
        } else {
            self.decode_until(wanted, wanted);
            if !self.current.as_ref().is_some_and(|&(_, at)| at <= wanted) {
                // The seek landed too late, or the first pictures are lost: from the beginning.
                let later = (self.current.take(), self.ahead.take());
                self.decode_until(self.start, wanted);
                if self.current.is_none() {
                    (self.current, self.ahead) = later;
                }
            }
        }
        self.current.as_ref().map(|&(_, at)| at)
    }

    fn seek(&mut self, to: i64) {
        unsafe {
            ff::av_seek_frame(
                self.input.0,
                self.stream,
                to,
                ff::AVSEEK_FLAG_BACKWARD as c_int,
            );
        }
        self.decoder.flush();
        self.current = None;
        self.ahead = None;
    }

    /// Seeks to `from` and decodes up to the picture shown at `wanted`.
    fn decode_until(&mut self, from: i64, wanted: i64) {
        self.seek(from);
        self.current = self.next_frame();
        self.ahead = self.next_frame();
        while self.ahead.as_ref().is_some_and(|&(_, next)| next <= wanted) {
            self.current = self.ahead.take();
            self.ahead = self.next_frame();
        }
    }

    /// The next picture that can be decoded. Damaged data is skipped.
    fn next_frame(&mut self) -> Option<(Frame, i64)> {
        let mut errors = 0;
        let mut frame = Frame::empty();
        while errors < MAX_ERRORS {
            unsafe {
                match self.decoder.receive(&mut frame) {
                    0 => {
                        let stream = *(*self.input.0).streams.add(self.stream as usize);
                        frame.note_hdr_of((*stream).codecpar);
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
