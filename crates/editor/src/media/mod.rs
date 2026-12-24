//! Access to media files through the FFmpeg libraries. All unsafe FFmpeg code lives here.

pub mod decoder;
pub mod frame;
pub mod libraries;
pub mod video;

/// FFmpeg reports progress and file details on standard error; keep only its errors.
pub fn quiet_logging() {
    unsafe { ffmpeg_sys_next::av_log_set_level(ffmpeg_sys_next::AV_LOG_ERROR) }
}
