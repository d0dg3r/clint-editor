//! What the running program has actually loaded of FFmpeg.

use ffmpeg_sys_next as ff;
use std::ffi::{CStr, c_char};

/// One FFmpeg library as loaded at run time.
#[derive(Debug, Clone)]
pub struct Library {
    pub name: &'static str,
    pub license: String,
    pub configuration: String,
}

pub fn ffmpeg_libraries() -> Vec<Library> {
    fn text(pointer: *const c_char) -> String {
        // FFmpeg returns static, NUL-terminated strings.
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }
    fn library(
        name: &'static str,
        license: *const c_char,
        configuration: *const c_char,
    ) -> Library {
        Library {
            name,
            license: text(license),
            configuration: text(configuration),
        }
    }
    unsafe {
        vec![
            library("avutil", ff::avutil_license(), ff::avutil_configuration()),
            library(
                "avcodec",
                ff::avcodec_license(),
                ff::avcodec_configuration(),
            ),
            library(
                "avformat",
                ff::avformat_license(),
                ff::avformat_configuration(),
            ),
            library(
                "avfilter",
                ff::avfilter_license(),
                ff::avfilter_configuration(),
            ),
            library(
                "swscale",
                ff::swscale_license(),
                ff::swscale_configuration(),
            ),
            library(
                "swresample",
                ff::swresample_license(),
                ff::swresample_configuration(),
            ),
        ]
    }
}
