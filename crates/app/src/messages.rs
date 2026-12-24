//! Turns the editor's errors into sentences for the user.

use editor::{EditError, ExportError, OpenError, PictureError, RenderError};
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

pub fn export(error: &ExportError, target: &Path) -> String {
    // The details are for the one who looks into it; the sentence says what to do.
    eprintln!("export: {error}");
    match error {
        ExportError::EmptyFilm => t!("error_empty_film"),
        ExportError::TargetIsSource => t!("error_target_is_source", file = file_name(target)),
        ExportError::NoProgram => t!("error_no_ffmpeg"),
        ExportError::NoEncoder => t!("error_no_encoder"),
        ExportError::CannotWrite { .. } => t!("error_cannot_write", file = file_name(target)),
        ExportError::Picture(error) => return picture(error),
        ExportError::Sound(error) => t!("error_sound", file = file_name(&error.path)),
        ExportError::Encoding { .. } | ExportError::Cancelled => t!("error_export"),
    }
    .into_owned()
}
