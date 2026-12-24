//! Turns the editor's errors into sentences for the user.

use editor::{
    EditError, OpenError, PictureError, ProjectError, RenderError, SaveState, SoundError,
};
use rust_i18n::t;
use std::path::Path;

pub fn file_name(path: &Path) -> String {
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
        EditError::Gone => t!("error_gone").into_owned(),
    }
}

pub fn picture(error: &PictureError) -> String {
    match error {
        PictureError::CannotDecode { path } => {
            t!("error_cannot_decode", file = file_name(path)).into_owned()
        }
        PictureError::Missing { path } => t!("error_missing", file = file_name(path)).into_owned(),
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

pub fn project(error: &ProjectError) -> String {
    match error {
        ProjectError::Unreadable { path } => {
            t!("error_project_unreadable", file = file_name(path))
        }
        ProjectError::NewerVersion { path } => {
            t!("error_project_newer", file = file_name(path))
        }
        ProjectError::CannotSave { path } => t!("error_cannot_save", file = file_name(path)),
        ProjectError::Unsaved => t!("error_unsaved"),
    }
    .into_owned()
}

pub fn save_state(state: SaveState) -> String {
    match state {
        SaveState::Saved => t!("saved"),
        SaveState::Saving => t!("saving"),
        SaveState::Failed => t!("not_saved"),
    }
    .into_owned()
}
