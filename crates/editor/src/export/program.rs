//! Which `ffmpeg` program encodes the film, and with which H.264 encoder.
//! The only place that decides either (ADR 0003).

use super::ExportError;
use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// H.264 encoders, the best first, each with its settings for a good 1080p picture.
/// Encoders of graphics cards are not used yet.
const ENCODERS: &[(&str, &[&str])] = &[
    // Only in GPL builds, which the system's program often is.
    ("libx264", &["-preset", "medium", "-crf", "18"]),
    // The one LGPL builds have.
    ("libopenh264", &["-profile:v", "high", "-b:v", "12M"]),
];

pub(super) struct Program {
    pub path: PathBuf,
    /// The arguments that select and set up the video encoder.
    pub video: Vec<&'static str>,
}

impl Program {
    /// Takes `chosen`, or else the program named in `CLINT_FFMPEG`, the one beside the app,
    /// or the one of the system.
    pub(super) fn find(chosen: Option<&Path>) -> Result<Program, ExportError> {
        let path = match chosen {
            Some(path) => path.to_owned(),
            None => default_path(),
        };
        let listed = command(&path)
            .args(["-hide_banner", "-encoders"])
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .ok_or(ExportError::NoProgram)?;
        let listed = String::from_utf8_lossy(&listed.stdout);
        let (name, settings) = ENCODERS
            .iter()
            .filter(|(name, _)| listed.split_whitespace().any(|word| word == *name))
            .find(|(name, _)| works(&path, name))
            .ok_or(ExportError::NoEncoder)?;
        let mut video = vec!["-c:v", name];
        video.extend_from_slice(settings);
        Ok(Program { path, video })
    }
}

fn default_path() -> PathBuf {
    if let Some(path) = env::var_os("CLINT_FFMPEG") {
        return path.into();
    }
    let name = format!("ffmpeg{}", env::consts::EXE_SUFFIX);
    env::current_exe()
        .ok()
        .and_then(|app| Some(app.parent()?.join(&name)))
        .filter(|beside| beside.is_file())
        // Looked up in PATH.
        .unwrap_or_else(|| "ffmpeg".into())
}

/// A listed encoder may still not run, so encode one small picture with it.
fn works(program: &Path, encoder: &str) -> bool {
    command(program)
        .args(["-hide_banner", "-loglevel", "error"])
        .args(["-f", "lavfi", "-i", "color=black:size=256x144:rate=30"])
        .args(["-frames:v", "1", "-pix_fmt", "yuv420p", "-c:v", encoder])
        .args(["-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// A command for the program that reads nothing and opens no console window.
pub(super) fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}
