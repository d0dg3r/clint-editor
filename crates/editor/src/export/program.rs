//! Which `ffmpeg` program encodes the film, and with which encoder.
//! The only place that decides either (ADR 0003).

use super::{Codec, ExportError};
use crate::{FrameRate, Size};
use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// One encoder of the program and what it needs.
struct Encoder {
    name: &'static str,
    /// The format of the pictures it takes, or `None` for those in graphics memory.
    format: &'static str,
    /// Its own settings, beside the bit rate.
    settings: &'static [&'static str],
    /// Whether it can be told the highest bit rate as well as the average.
    capped: bool,
}

const fn encoder(
    name: &'static str,
    format: &'static str,
    settings: &'static [&'static str],
    capped: bool,
) -> Encoder {
    Encoder {
        name,
        format,
        settings,
        capped,
    }
}

/// Hands the pictures to the graphics chip through VA-API.
const UPLOAD: &str = "nv12,hwupload";

/// The build for Windows crashes now and then with the special instructions of the processor.
/// A trial can go well and the export still fail, so there it always does without them,
/// although that is several times slower.
const KVAZAAR: &[&str] = if cfg!(windows) {
    &["-kvazaar-params", "preset=veryfast,cpuid=0"]
} else {
    &["-kvazaar-params", "preset=veryfast"]
};

// The encoders of each codec, the best first: those of graphics cards (NVIDIA, Intel, AMD,
// then VA-API of Linux), then those of the processor. GPL encoders such as libx265 are left
// out (ADR 0003), except the libx264 that was used before the LGPL one.
const H264: &[Encoder] = &[
    encoder(
        "h264_nvenc",
        "yuv420p",
        &["-preset", "p5", "-rc", "vbr"],
        true,
    ),
    encoder("h264_qsv", "nv12", &[], true),
    encoder("h264_amf", "yuv420p", &["-rc", "vbr_peak"], true),
    encoder("h264_vaapi", UPLOAD, &["-rc_mode", "VBR"], true),
    // Only in GPL builds, which the system's program often is.
    encoder("libx264", "yuv420p", &["-preset", "medium"], true),
    // The one LGPL builds have.
    encoder("libopenh264", "yuv420p", &["-profile:v", "high"], false),
];
const HEVC: &[Encoder] = &[
    encoder(
        "hevc_nvenc",
        "yuv420p",
        &["-preset", "p5", "-rc", "vbr"],
        true,
    ),
    encoder("hevc_qsv", "nv12", &[], true),
    encoder("hevc_amf", "yuv420p", &["-rc", "vbr_peak"], true),
    encoder("hevc_vaapi", UPLOAD, &["-rc_mode", "VBR"], true),
    encoder("libkvazaar", "yuv420p", KVAZAAR, false),
];
const AV1: &[Encoder] = &[
    encoder(
        "av1_nvenc",
        "yuv420p",
        &["-preset", "p5", "-rc", "vbr"],
        true,
    ),
    encoder("av1_qsv", "nv12", &[], true),
    encoder("av1_amf", "yuv420p", &["-rc", "vbr_peak"], true),
    encoder("av1_vaapi", UPLOAD, &["-rc_mode", "VBR"], true),
    encoder("libsvtav1", "yuv420p", &["-preset", "8"], false),
    encoder(
        "libaom-av1",
        "yuv420p",
        &["-cpu-used", "6", "-row-mt", "1"],
        false,
    ),
];

pub(super) struct Program {
    pub path: PathBuf,
    /// The name of the video encoder.
    pub encoder: &'static str,
    /// The arguments before the inputs that open the graphics device, if one is needed.
    pub device: Vec<&'static str>,
    /// Converts the pictures for the encoder, in BT.709 as players expect of HD.
    pub filter: String,
    /// The arguments that select and set up the video encoder.
    pub video: Vec<String>,
    /// Whether the graphics card encodes, which can still fail after a good trial.
    pub graphics_card: bool,
}

impl Program {
    /// Takes `chosen`, or else the program named in `CLINT_FFMPEG`, the one beside the app,
    /// or the one of the system. Then picks the first encoder for `codec` that works,
    /// leaving out those of graphics cards unless `graphics_card`.
    pub(super) fn find(
        chosen: Option<&Path>,
        codec: Codec,
        size: Size,
        rate: FrameRate,
        bit_rate: u64,
        graphics_card: bool,
    ) -> Result<Program, ExportError> {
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
        let encoders = match codec {
            Codec::H264 => H264,
            Codec::Hevc => HEVC,
            Codec::Av1 => AV1,
        };
        encoders
            .iter()
            .filter(|encoder| listed.split_whitespace().any(|word| word == encoder.name))
            .map(|encoder| Program::with(&path, encoder, codec, bit_rate))
            .filter(|program| graphics_card || !program.graphics_card)
            .find(|program| program.works(size, rate))
            .ok_or(ExportError::NoEncoder)
    }

    fn with(path: &Path, encoder: &Encoder, codec: Codec, bit_rate: u64) -> Program {
        let mut filter = String::from("scale=out_color_matrix=bt709:out_range=tv,format=");
        filter.push_str(encoder.format);
        let mut video = vec!["-c:v".to_owned(), encoder.name.to_owned()];
        video.extend(encoder.settings.iter().map(|&setting| setting.to_owned()));
        video.extend(["-b:v".to_owned(), bit_rate.to_string()]);
        if encoder.capped {
            video.extend(["-maxrate".to_owned(), (bit_rate * 3 / 2).to_string()]);
            video.extend(["-bufsize".to_owned(), (bit_rate * 2).to_string()]);
        }
        // The name Apple's players ask for.
        if codec == Codec::Hevc {
            video.extend(["-tag:v".to_owned(), "hvc1".to_owned()]);
        }
        let device = if encoder.format == UPLOAD {
            vec!["-vaapi_device", "/dev/dri/renderD128"]
        } else {
            Vec::new()
        };
        Program {
            path: path.to_owned(),
            encoder: encoder.name,
            device,
            filter,
            video,
            // The encoders of the processor are libraries, and named so.
            graphics_card: !encoder.name.starts_with("lib"),
        }
    }

    /// A listed encoder may still not run, for lack of a graphics card that has it, or not
    /// at this size and rate. So encode one picture with it.
    fn works(&self, size: Size, rate: FrameRate) -> bool {
        let source = format!(
            "color=black:size={}x{}:rate={}",
            size.width,
            size.height,
            rate.per_second()
        );
        command(&self.path)
            .args(["-hide_banner", "-loglevel", "error"])
            .args(&self.device)
            .args(["-f", "lavfi", "-i", &source, "-frames:v", "1"])
            .args(["-vf", &self.filter])
            .args(&self.video)
            .args(["-f", "null", "-"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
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
