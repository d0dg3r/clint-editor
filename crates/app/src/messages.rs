//! Turns the editor's errors into sentences for the user.

use editor::{EditError, OpenError, PictureError, RenderError, SoundError};
use rust_i18n::t;
use std::path::Path;

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub fn edit(error: &EditError) -> String {
    match error {
        EditError::CannotOpen { path, reason } => {
            let file = file_name(path);
            match reason {
                OpenError::Unreadable => t!("error_unreadable", file = file),
                OpenError::NoVideo => t!("error_no_video", file = file),
                OpenError::UnsupportedCodec => t!("error_unsupported", file = file),
            }
            .into_owned()
        }
    }
}

pub fn picture(error: &PictureError) -> String {
    match error {
        PictureError::CannotDecode { path } => {
            t!("error_cannot_decode", file = file_name(path)).into_owned()
        }
        PictureError::Render(error) => render(error),
    }
}

pub fn render(error: &RenderError) -> String {
    match error {
        RenderError::NoGraphics(detail) => {
            eprintln!("graphics: {detail}");
            t!("error_graphics").into_owned()
        }
        RenderError::UnsupportedSize => t!("error_picture_size").into_owned(),
    }
}

pub fn sound(error: &SoundError) -> String {
    t!("error_sound", file = file_name(&error.path)).into_owned()
}
