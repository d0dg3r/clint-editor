//! Turns the editor's errors into sentences for the user.

use editor::{
    EditError, Effect, ExportError, Movement, OpenError, PictureError, ProjectError,
    RecognitionError, RenderError, SaveState, SoundError, SpeechSource, TextFont, TextStyle,
    TransitionKind,
};
use rust_i18n::t;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A number with a decimal point, written the way the language does.
pub fn decimal(number: &str) -> String {
    number.replace('.', &t!("decimal_separator"))
}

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
                OpenError::NoSound => t!("error_no_audio", file = file),
                OpenError::UnsupportedCodec => t!("error_unsupported", file = file),
                // Only where a picture is needed; adding files makes sounds of these.
                OpenError::Sound => t!("error_no_video", file = file),
            }
            .into_owned()
        }
        EditError::Gone => t!("error_gone").into_owned(),
        EditError::FixedLength => t!("error_fixed_length").into_owned(),
        EditError::OtherKind { path } => {
            t!("error_other_kind", file = file_name(path)).into_owned()
        }
        EditError::NoRoomToSplit => t!("error_no_room_to_split").into_owned(),
        EditError::NoClip => t!("error_no_clip").into_owned(),
        EditError::Silent => t!("error_silent").into_owned(),
        EditError::NotSpeech => t!("error_not_speech").into_owned(),
    }
}

/// Why the speech of a comment or a clip was not written.
pub fn recognition(error: &RecognitionError, of: SpeechSource) -> String {
    use SpeechSource::{Clip, Comment};
    match (error, of) {
        (RecognitionError::NoProgram, Comment(_)) => t!("error_no_whisper"),
        (RecognitionError::Failed, Comment(_)) => t!("error_recognition"),
        (RecognitionError::Download, Comment(_)) => t!("error_whisper_download"),
        (RecognitionError::ModelCheck, Comment(_)) => t!("error_whisper_model"),
        (RecognitionError::NoProgram, Clip(_)) => t!("error_no_whisper_clip"),
        (RecognitionError::Failed, Clip(_)) => t!("error_recognition_clip"),
        (RecognitionError::Download, Clip(_)) => t!("error_whisper_download_clip"),
        (RecognitionError::ModelCheck, Clip(_)) => t!("error_whisper_model_clip"),
        (RecognitionError::NoSpeech, _) => t!("error_no_speech"),
        (RecognitionError::Cancelled, _) => t!("error_speech_cancelled"),
    }
    .into_owned()
}

pub fn picture(error: &PictureError) -> String {
    match error {
        PictureError::CannotDecode { path } => {
            t!("error_cannot_decode", file = file_name(path)).into_owned()
        }
        PictureError::CannotRead { path } => {
            t!("error_cannot_read", file = file_name(path)).into_owned()
        }
        PictureError::Missing { path } => t!("error_missing", file = file_name(path)).into_owned(),
        PictureError::Render(error) => render(error),
    }
}

pub fn render(error: &RenderError) -> String {
    match error {
        RenderError::NoGraphics(detail) => {
            editor::fault("graphics", detail);
            t!("error_graphics").into_owned()
        }
        RenderError::OutOfMemory => t!("error_graphics_memory").into_owned(),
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
        ProjectError::CannotDelete { path } => t!("error_cannot_delete", file = file_name(path)),
        ProjectError::FileOfTheFilm { path } => {
            t!("error_file_of_the_film", file = file_name(path))
        }
        ProjectError::Damaged { kept } => {
            t!("error_project_damaged", file = kept.display())
        }
        ProjectError::InUse { path: Some(path) } => {
            t!("error_in_use", file = file_name(path))
        }
        ProjectError::InUse { path: None } => t!("error_unnamed_in_use"),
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

pub fn export(error: &ExportError, target: &Path) -> String {
    // The details are for the one who looks into it; the sentence says what to do.
    editor::fault("export", error);
    match error {
        ExportError::EmptyFilm => t!("error_empty_film"),
        ExportError::Missing { paths } => return missing_for_export(paths),
        ExportError::TargetIsSource => t!("error_target_is_source", file = file_name(target)),
        ExportError::NoProgram => t!("error_no_ffmpeg"),
        ExportError::NoEncoder => t!("error_no_encoder"),
        ExportError::CannotWrite { .. } => t!("error_cannot_write", file = file_name(target)),
        ExportError::Picture(error) => return picture(error),
        ExportError::Sound(error) => t!("error_sound", file = file_name(&error.path)),
        ExportError::Loudness { path } => t!("error_loudness", file = file_name(path)),
        ExportError::Encoding { .. } | ExportError::Cancelled => t!("error_export"),
    }
    .into_owned()
}

/// Why nothing is exported while originals are missing, with their names.
pub fn missing_for_export(missing: &[PathBuf]) -> String {
    let files: Vec<String> = missing.iter().map(|path| file_name(path)).collect();
    t!("error_export_missing", files = files.join(", ")).into_owned()
}

/// A length of time as the window shows it, such as "0.5 s".
pub fn seconds(length: Duration) -> String {
    let number = decimal(&format!("{:.1}", length.as_secs_f64()));
    t!("seconds", number = number).into_owned()
}

/// What is shown of a colour: its name if the panel offers it for this, and what it is
/// otherwise. `offered` are the panel's colours and their names.
pub fn colour_name(offered: &[([u8; 3], Cow<'_, str>)], colour: [u8; 3]) -> String {
    match offered.iter().find(|(known, _)| *known == colour) {
        Some((_, name)) => name.to_string(),
        None => {
            let [r, g, b] = colour;
            format!("#{r:02X}{g:02X}{b:02X}")
        }
    }
}

/// What it is called.
pub fn transition_name(kind: TransitionKind) -> String {
    match kind {
        TransitionKind::Fade => t!("transition_fade"),
        TransitionKind::ThroughBlack => t!("transition_through_black"),
        TransitionKind::Wipe => t!("transition_wipe"),
        TransitionKind::SlideIn => t!("transition_slide_in"),
        TransitionKind::Push => t!("transition_push"),
        TransitionKind::Circle => t!("transition_circle"),
        TransitionKind::Zoom => t!("transition_zoom"),
        TransitionKind::Blur => t!("transition_blur"),
    }
    .into_owned()
}

/// What it is called.
pub fn noise_name(noise: editor::NoiseReduction) -> std::borrow::Cow<'static, str> {
    match noise {
        editor::NoiseReduction::Off => t!("noise_off"),
        editor::NoiseReduction::Light => t!("noise_light"),
        editor::NoiseReduction::Strong => t!("noise_strong"),
    }
}

/// What it is called.
pub fn effect_name(effect: Option<Effect>) -> String {
    match effect {
        None => t!("effect_none"),
        Some(Effect::BlackAndWhite) => t!("effect_black_and_white"),
        Some(Effect::Sepia) => t!("effect_sepia"),
        Some(Effect::Warm) => t!("effect_warm"),
        Some(Effect::Cool) => t!("effect_cool"),
        Some(Effect::Vivid) => t!("effect_vivid"),
        Some(Effect::Faded) => t!("effect_faded"),
        Some(Effect::FilmNoir) => t!("effect_film_noir"),
        Some(Effect::OldFilm) => t!("effect_old_film"),
        Some(Effect::Soft) => t!("effect_soft"),
        Some(Effect::Dream) => t!("effect_dream"),
    }
    .into_owned()
}

/// What it is called.
pub fn font_name(font: TextFont) -> String {
    match font {
        TextFont::Neutral => t!("font_neutral"),
        TextFont::Serif => t!("font_serif"),
        TextFont::Handwriting => t!("font_handwriting"),
        TextFont::Poster => t!("font_poster"),
        TextFont::Rounded => t!("font_rounded"),
        TextFont::Typewriter => t!("font_typewriter"),
    }
    .into_owned()
}

/// What a movement of a photo is called.
pub fn movement_name(movement: Option<Movement>) -> String {
    match movement {
        None => t!("movement_none"),
        Some(Movement::ZoomIn) => t!("movement_zoom_in"),
        Some(Movement::ZoomOut) => t!("movement_zoom_out"),
        Some(Movement::Left) => t!("movement_left"),
        Some(Movement::Right) => t!("movement_right"),
    }
    .into_owned()
}

/// What a style is called.
pub fn style_name(style: TextStyle) -> String {
    match style {
        TextStyle::Plain => t!("style_plain"),
        TextStyle::Box => t!("style_box"),
        TextStyle::LowerThird => t!("style_lower_third"),
        TextStyle::Big => t!("style_big"),
    }
    .into_owned()
}
