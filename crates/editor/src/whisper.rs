//! Whisper as a separate program (ADR 0005): the multilingual base model, language
//! detection, and the stretches it writes down.

use crate::{ClipId, Editor, SoundId, Text};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Official whisper.cpp source of the multilingual base model.
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
const MODEL_FILE: &str = "ggml-base.bin";
const MODEL_SHA256: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";

/// Why recognition added no texts. The comment sound stays on the film.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecognitionError {
    /// There is no Whisper program to run.
    NoProgram,
    /// The program ran and did not write stretches.
    Failed,
    /// The first download of the model did not work.
    Download,
    /// The model file is not the checked multilingual base model.
    ModelCheck,
}

impl std::fmt::Display for RecognitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecognitionError::NoProgram => write!(f, "there is no Whisper program"),
            RecognitionError::Failed => write!(f, "recognition failed"),
            RecognitionError::Download => write!(f, "the model could not be downloaded"),
            RecognitionError::ModelCheck => write!(f, "the model failed its check"),
        }
    }
}

impl std::error::Error for RecognitionError {}

/// One stretch Whisper wrote down, as times from the start of the recording.
struct Stretch {
    from: Duration,
    to: Duration,
    words: String,
}

#[derive(Deserialize)]
struct WhisperFile {
    transcription: Vec<WhisperSegment>,
}

#[derive(Deserialize)]
struct WhisperSegment {
    offsets: WhisperOffsets,
    text: String,
}

#[derive(Deserialize)]
struct WhisperOffsets {
    from: u64,
    to: u64,
}

impl Editor {
    /// Takes this Whisper program instead of the one found by itself. For tests, and for
    /// `CLINT_WHISPER`.
    pub fn use_whisper(&mut self, program: impl Into<PathBuf>) {
        self.whisper = Some(program.into());
    }

    /// Takes this model file and does not download one. For tests.
    pub fn use_whisper_model(&mut self, model: impl Into<PathBuf>) {
        self.whisper_model = Some(model.into());
    }

    /// Downloads the model from this place instead of the official source. For tests.
    pub fn use_whisper_model_url(&mut self, url: impl Into<String>) {
        self.whisper_model_url = Some(url.into());
    }

    /// Why the last recognition added no texts, if it failed.
    pub fn recognition_problem(&self) -> Option<RecognitionError> {
        self.recognition_problem
    }

    /// Runs Whisper on the comment sound and writes its stretches as texts. Texts already
    /// taken from that sound are replaced. Failure leaves the sound and the previous texts.
    pub(crate) fn recognise_comment(&mut self, sound: SoundId) {
        self.recognition_problem = None;
        match self.stretches_of(sound) {
            Ok(stretches) => {
                let clip = self.clip_of_comment(sound);
                let look = self.look_of_comment(sound);
                self.project.delete_texts_from(sound);
                if let Some(clip) = clip {
                    self.add_stretches(sound, clip, stretches, look);
                }
            }
            Err(problem) => self.recognition_problem = Some(problem),
        }
    }

    fn stretches_of(&self, sound: SoundId) -> Result<Vec<Stretch>, RecognitionError> {
        let source = self
            .layout()
            .sound(sound)
            .map(|placed| placed.source.clone())
            .ok_or(RecognitionError::Failed)?;
        let program = self.whisper_program()?;
        let model = self.whisper_model_file()?;
        run_whisper(&program, &model, &source)
    }

    fn clip_of_comment(&self, sound: SoundId) -> Option<ClipId> {
        let layout = self.layout();
        let placed = layout.sound(sound)?;
        // Unpinning keeps the texts (ADR 0006); recognition again still writes onto their clip.
        placed
            .clip
            .or_else(|| {
                layout
                    .texts
                    .iter()
                    .find(|text| text.from_sound == Some(sound))
                    .map(|text| text.clip)
            })
            .or_else(|| layout.clip_at(placed.start).map(|clip| clip.id))
    }

    /// The style, colours and font the texts of a comment have, each where all of them have
    /// the same one, so that writing them anew keeps what was chosen for them all.
    fn look_of_comment(&self, sound: SoundId) -> Text {
        let mut texts = (self.layout().texts.into_iter())
            .filter(|placed| placed.from_sound == Some(sound))
            .map(|placed| placed.text);
        let fresh = Text::default();
        let Some(first) = texts.next() else {
            return fresh;
        };
        let (mut style, mut colours, mut font) = (true, true, true);
        for text in texts {
            style &= text.style == first.style;
            colours &= text.colours == first.colours;
            font &= text.font == first.font;
        }
        Text {
            style: if style { first.style } else { fresh.style },
            colours: if colours {
                first.colours
            } else {
                fresh.colours
            },
            font: if font { first.font } else { fresh.font },
            ..fresh
        }
    }

    fn add_stretches(&mut self, sound: SoundId, clip: ClipId, stretches: Vec<Stretch>, look: Text) {
        let layout = self.layout();
        let Some(placed) = layout.sound(sound) else {
            return;
        };
        let start = placed.start;
        for stretch in stretches {
            let words = stretch.words.trim().to_owned();
            if words.is_empty() || stretch.to <= stretch.from {
                continue;
            }
            let text = Text {
                words,
                length: stretch.to - stretch.from,
                ..look.clone()
            };
            self.project
                .add_text_on_clip(clip, start + stretch.from, text, Some(sound));
        }
    }

    fn whisper_program(&self) -> Result<PathBuf, RecognitionError> {
        let path = self
            .whisper
            .clone()
            .or_else(|| env::var_os("CLINT_WHISPER").map(PathBuf::from))
            .unwrap_or_else(default_program);
        if program_works(&path) {
            Ok(path)
        } else {
            Err(RecognitionError::NoProgram)
        }
    }

    fn whisper_model_file(&self) -> Result<PathBuf, RecognitionError> {
        if let Some(model) = &self.whisper_model {
            return model
                .is_file()
                .then(|| model.clone())
                .ok_or(RecognitionError::ModelCheck);
        }
        let folder = self
            .data_folder
            .as_ref()
            .ok_or(RecognitionError::Download)?
            .join("whisper");
        let path = folder.join(MODEL_FILE);
        if path.is_file() {
            return checked(&path)
                .then_some(path)
                .ok_or(RecognitionError::ModelCheck);
        }
        fs::create_dir_all(&folder).map_err(|_| RecognitionError::Download)?;
        let url = self
            .whisper_model_url
            .clone()
            .unwrap_or_else(|| MODEL_URL.to_owned());
        download(&url, &path)?;
        if checked(&path) {
            Ok(path)
        } else {
            let _ = fs::remove_file(&path);
            Err(RecognitionError::ModelCheck)
        }
    }
}

fn default_program() -> PathBuf {
    let name = format!("whisper-cli{}", env::consts::EXE_SUFFIX);
    env::current_exe()
        .ok()
        .and_then(|app| Some(app.parent()?.join(&name)))
        .filter(|beside| beside.is_file())
        .unwrap_or_else(|| "whisper-cli".into())
}

fn program_works(path: &Path) -> bool {
    command(path)
        .arg("-h")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn run_whisper(
    program: &Path,
    model: &Path,
    sound: &Path,
) -> Result<Vec<Stretch>, RecognitionError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or(0);
    let prefix = env::temp_dir().join(format!("clint-whisper-{stamp}"));
    let status = command(program)
        .args(["-m"])
        .arg(model)
        .args(["-f"])
        .arg(sound)
        .args(["-l", "auto", "-oj", "-of"])
        .arg(&prefix)
        .arg("-np")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| RecognitionError::NoProgram)?;
    let json = prefix.with_extension("json");
    let parsed = (|| {
        if !status.success() {
            return Err(RecognitionError::Failed);
        }
        let bytes = fs::read(&json).map_err(|_| RecognitionError::Failed)?;
        let file: WhisperFile =
            serde_json::from_slice(&bytes).map_err(|_| RecognitionError::Failed)?;
        Ok(file
            .transcription
            .into_iter()
            .map(|segment| Stretch {
                from: Duration::from_millis(segment.offsets.from),
                to: Duration::from_millis(segment.offsets.to),
                words: segment.text,
            })
            .collect())
    })();
    let _ = fs::remove_file(&json);
    parsed
}

fn download(url: &str, target: &Path) -> Result<(), RecognitionError> {
    let temporary = target.with_extension("part");
    let status = command(curl())
        .args(["--fail", "--location", "--retry", "3", "--output"])
        .arg(&temporary)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| RecognitionError::Download)?;
    if !status.success() {
        let _ = fs::remove_file(&temporary);
        return Err(RecognitionError::Download);
    }
    fs::rename(&temporary, target).map_err(|_| {
        let _ = fs::remove_file(&temporary);
        RecognitionError::Download
    })
}

/// The program that downloads. Windows brings it along.
pub(crate) fn curl() -> PathBuf {
    match env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => Path::new(&root).join("System32").join("curl.exe"),
        _ => "curl".into(),
    }
}

fn checked(path: &Path) -> bool {
    checksum(path).is_ok_and(|found| found == MODEL_SHA256)
}

fn checksum(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Runs without input and, on Windows, without a console window.
pub(crate) fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}
