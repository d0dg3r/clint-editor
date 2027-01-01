//! Access to media files through the FFmpeg libraries. All unsafe FFmpeg code lives here.

pub mod audio;
pub mod decoder;
pub mod denoise;
pub mod frame;
mod heif;
pub mod libraries;
pub mod photos;
mod shrink;
pub mod tempo;
pub mod video;

use crate::log;
use std::path::Path;

/// An opened file.
struct Input(*mut ffmpeg_sys_next::AVFormatContext);

impl Input {
    /// `None` if the file cannot be opened or is not in a known format.
    fn open(path: &Path) -> Option<Input> {
        let name = std::ffi::CString::new(path.to_str()?).ok()?;
        unsafe {
            let mut format = std::ptr::null_mut();
            // A "%" in the name of a photo is not the pattern of a picture sequence.
            let mut options = std::ptr::null_mut();
            ffmpeg_sys_next::av_dict_set(
                &mut options,
                c"pattern_type".as_ptr(),
                c"none".as_ptr(),
                0,
            );
            let opened = ffmpeg_sys_next::avformat_open_input(
                &mut format,
                name.as_ptr(),
                std::ptr::null(),
                &mut options,
            );
            ffmpeg_sys_next::av_dict_free(&mut options);
            if opened < 0 {
                return None;
            }
            // Closes the file on every early return.
            let input = Input(format);
            let found = ffmpeg_sys_next::avformat_find_stream_info(format, std::ptr::null_mut());
            (found >= 0).then_some(input)
        }
    }

    /// Whether reading the file failed, as when its drive is gone. A file that is merely cut
    /// off just ends, which is no failure.
    fn failed(&self) -> bool {
        unsafe {
            let io = (*self.0).pb;
            !io.is_null() && (*io).error < 0 && (*io).error != ffmpeg_sys_next::AVERROR_EOF
        }
    }

    /// Lets the demuxer leave out every stream but `keep`.
    unsafe fn only(&self, keep: std::ffi::c_int) {
        unsafe {
            for index in 0..(*self.0).nb_streams {
                if index as std::ffi::c_int != keep {
                    let stream = *(*self.0).streams.add(index as usize);
                    (*stream).discard = ffmpeg_sys_next::AVDiscard::AVDISCARD_ALL;
                }
            }
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        unsafe { ffmpeg_sys_next::avformat_close_input(&mut self.0) }
    }
}

/// Whether the file is in a known format at all.
pub fn opens(path: &Path) -> bool {
    Input::open(path).is_some()
}

/// FFmpeg reports progress and file details; keep only its errors, on the console and in the log.
pub fn quiet_logging() {
    unsafe { ffmpeg_sys_next::av_log_set_level(ffmpeg_sys_next::AV_LOG_ERROR) }
    log::log_ffmpeg();
}
