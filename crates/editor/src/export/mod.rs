//! Writes the film into an MP4 file through the `ffmpeg` program.

mod preset;
mod program;

use crate::log::{self, Fact};
use crate::{CHANNELS, Film, FrameRate, PictureError, SAMPLE_RATE, Size, SoundError};
pub use preset::{Codec, Preset};
use program::Program;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

/// The codecs the `ffmpeg` program can write on this machine, tried with one picture each.
/// This starts the program several times: call it off the interface thread. `ffmpeg` is
/// the program to try, `None` for the one an export would take.
pub fn writable_codecs(ffmpeg: Option<&Path>) -> Vec<Codec> {
    let preset = Preset::default();
    let size = preset.size(crate::AspectRatio::Wide);
    let rate = FrameRate::default();
    Codec::ALL
        .into_iter()
        .filter(|&codec| {
            let bit_rate = preset.video_bit_rate(codec, size, rate);
            Program::find(ffmpeg, codec, size, rate, bit_rate, true).is_ok()
        })
        .collect()
}

/// Why a film was not exported. The target is then as it was before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// There is nothing to export.
    EmptyFilm,
    /// Originals of the film are not where the project says.
    Missing {
        paths: Vec<PathBuf>,
    },
    /// The target is one of the files of the film, which are never changed.
    TargetIsSource,
    /// The `ffmpeg` program is not there or does not start.
    NoProgram,
    /// The program has no encoder for the chosen codec that works.
    NoEncoder,
    /// The file or its folder cannot be written.
    CannotWrite {
        detail: String,
    },
    /// A picture of the film could not be made.
    Picture(PictureError),
    /// The sound of the film could not be read.
    Sound(SoundError),
    /// The loudness of this file, which evening or lowering during speech needs, cannot
    /// be measured.
    Loudness {
        path: PathBuf,
    },
    /// The program gave up, for example because the drive is full.
    Encoding {
        detail: String,
    },
    Cancelled,
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::EmptyFilm => write!(f, "the film is empty"),
            ExportError::Missing { paths } => write!(f, "{} files are missing", paths.len()),
            ExportError::TargetIsSource => write!(f, "the target is a file of the film"),
            ExportError::NoProgram => write!(f, "the ffmpeg program cannot be started"),
            ExportError::NoEncoder => write!(f, "ffmpeg has no working encoder for the codec"),
            ExportError::CannotWrite { detail } => write!(f, "cannot write the file: {detail}"),
            ExportError::Picture(error) => error.fmt(f),
            ExportError::Sound(error) => error.fmt(f),
            ExportError::Loudness { path } => {
                write!(f, "cannot measure the loudness of {}", path.display())
            }
            ExportError::Encoding { detail } => write!(f, "encoding failed: {detail}"),
            ExportError::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for ExportError {}

/// One export: the film as it was when the job was made. It does not borrow the editor, so
/// it can run on another thread while the film is being edited.
pub struct ExportJob {
    film: Film,
    sources: Vec<PathBuf>,
    /// The originals that were missing when the job was made.
    missing: Vec<PathBuf>,
    target: PathBuf,
    ffmpeg: Option<PathBuf>,
    preset: Preset,
    codec: Codec,
    /// The pictures per second to write.
    frame_rate: FrameRate,
    measuring: Arc<AtomicBool>,
}

impl ExportJob {
    /// Set while the export waits for a loudness to be measured, so that the window can
    /// say why nothing moves yet. To be taken before `run`.
    pub fn measuring(&self) -> Arc<AtomicBool> {
        self.measuring.clone()
    }

    /// `sources` are the originals the film is made of.
    pub(crate) fn new(
        film: Film,
        sources: Vec<PathBuf>,
        missing: Vec<PathBuf>,
        target: &Path,
    ) -> ExportJob {
        ExportJob {
            frame_rate: film.layout().frame_rate,
            film,
            sources,
            missing,
            target: target.to_owned(),
            ffmpeg: None,
            preset: Preset::default(),
            codec: Codec::default(),
            measuring: Arc::default(),
        }
    }

    /// Uses this `ffmpeg` program instead of looking for one.
    pub fn with_ffmpeg(mut self, program: impl Into<PathBuf>) -> ExportJob {
        self.ffmpeg = Some(program.into());
        self
    }

    /// Exports in the size of this preset instead of 1080p.
    pub fn with_preset(mut self, preset: Preset) -> ExportJob {
        self.preset = preset;
        self
    }

    /// Encodes the picture in this codec instead of H.264.
    pub fn with_codec(mut self, codec: Codec) -> ExportJob {
        self.codec = codec;
        self
    }

    /// Writes this many pictures a second instead of the film's own frame rate. Only
    /// this export; the film keeps its rate.
    pub fn with_frame_rate(mut self, rate: FrameRate) -> ExportJob {
        self.frame_rate = rate;
        self
    }

    /// Writes the film as the preset and codec say, at the film's frame rate unless
    /// another was chosen, with AAC sound, in full quality. The graphics card encodes where
    /// it can, else the processor. It goes into a file next to the target first, which
    /// replaces the target only when it is complete.
    ///
    /// `progress` is told the finished share, from 0 to 1. Setting `cancel` stops the export.
    pub fn run(
        self,
        cancel: &AtomicBool,
        mut progress: impl FnMut(f32),
    ) -> Result<(), ExportError> {
        let layout = self.film.layout();
        if layout.clips.is_empty() {
            return Err(ExportError::EmptyFilm);
        }
        let mut missing = self.missing;
        // Some may have disappeared since.
        for source in &self.sources {
            if !source.is_file() && !missing.iter().any(|m| m == source) {
                missing.push(source.clone());
            }
        }
        if !missing.is_empty() {
            return Err(ExportError::Missing { paths: missing });
        }
        let target = std::path::absolute(&self.target).map_err(cannot_write)?;
        if let Ok(existing) = target.canonicalize()
            && self
                .sources
                .iter()
                .any(|source| source.canonicalize().is_ok_and(|s| s == existing))
        {
            return Err(ExportError::TargetIsSource);
        }
        let size = self.preset.size(layout.aspect_ratio);
        let rate = self.frame_rate;
        let bit_rate = self.preset.video_bit_rate(self.codec, size, rate);
        let find = |graphics_card| {
            let ffmpeg = self.ffmpeg.as_deref();
            Program::find(ffmpeg, self.codec, size, rate, bit_rate, graphics_card)
        };
        let program = find(true)?;
        let frames = rate.frames_in(self.film.length()).max(1);

        let work = WorkFolder::beside(&target).map_err(cannot_write)?;
        let sound = work.path.join("sound.raw");
        // Nothing is left out because it is still being measured.
        self.measuring.store(true, Ordering::Relaxed);
        let measured = self.film.with_every_loudness(cancel);
        self.measuring.store(false, Ordering::Relaxed);
        let measured = measured.map_err(|path| ExportError::Loudness { path })?;
        if cancel.load(Ordering::Relaxed) {
            return Err(ExportError::Cancelled);
        }
        write_sound(&measured, &sound, cancel)?;
        let film = work.path.join("film.mp4");
        let sound_rate = self.preset.sound_bit_rate();
        let mut pictures = self.film.pictures(size);
        // Never goes back, not even when the export starts over.
        let mut reported = 0.0;
        let mut encode = |program: &Program| {
            log::uses(Fact::Encoder, program.encoder);
            let mut encoder = Encoder::start(program, size, rate, &sound, sound_rate, &film)?;
            for frame in 0..frames {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ExportError::Cancelled);
                }
                let picture = pictures
                    .at(rate.frame_time(frame))
                    .map_err(ExportError::Picture)?;
                encoder.picture(&picture.bgra)?;
                // The last hundredth is the program finishing the file.
                let share = 0.99 * (frame + 1) as f32 / frames as f32;
                if share > reported {
                    reported = share;
                    progress(share);
                }
            }
            encoder.finish(cancel)
        };
        match encode(&program) {
            // The graphics card can be out of memory or busy by now. The processor is
            // slower, but does without it.
            Err(ExportError::Encoding { detail }) if program.graphics_card => {
                log::fault("the graphics card cannot encode", detail);
                encode(&find(false)?)?;
            }
            result => result?,
        }
        fs::rename(&film, &target).map_err(cannot_write)?;
        progress(1.0);
        Ok(())
    }
}

fn cannot_write(error: io::Error) -> ExportError {
    ExportError::CannotWrite {
        detail: error.to_string(),
    }
}

/// What the name of a work folder begins with.
const WORK_FOLDER: &str = ".clint-export-";
/// The file in a work folder that is locked as long as its export runs.
const IN_USE: &str = "lock";

/// A new folder next to the target for everything unfinished, removed with its content.
struct WorkFolder {
    path: PathBuf,
    _in_use: fs::File,
}

impl WorkFolder {
    fn beside(target: &Path) -> io::Result<WorkFolder> {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
        remove_abandoned(parent);
        loop {
            let number = NUMBER.fetch_add(1, Ordering::Relaxed);
            let name = format!("{WORK_FOLDER}{}-{number}", std::process::id());
            let path = parent.join(name);
            match fs::create_dir(&path) {
                Ok(()) => {
                    let in_use = fs::File::create(path.join(IN_USE))?;
                    // Where files cannot be locked, the folder is never taken for abandoned.
                    let _ = in_use.try_lock();
                    return Ok(WorkFolder {
                        path,
                        _in_use: in_use,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        remove(&self.path);
    }
}

/// Removes what exports left behind that ended with a crash or a power cut: their lock is
/// free again. A folder that cannot be locked or has no lock file stays.
fn remove_abandoned(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(WORK_FOLDER) {
            continue;
        }
        let lock = fs::File::options()
            .write(true)
            .open(entry.path().join(IN_USE));
        if lock.is_ok_and(|lock| lock.try_lock().is_ok()) {
            remove(&entry.path());
        }
    }
}

fn remove(folder: &Path) {
    if let Err(error) = fs::remove_dir_all(folder) {
        log::fault_with("cannot remove", folder, error);
    }
}

/// Writes the film's sound as raw samples for the program.
fn write_sound(film: &Film, file: &Path, cancel: &AtomicBool) -> Result<(), ExportError> {
    let mut mix = film.sound();
    let mut file = io::BufWriter::new(fs::File::create(file).map_err(cannot_write)?);
    // A second at a time.
    let mut samples = vec![0.0; SAMPLE_RATE as usize * CHANNELS];
    let mut start = 0;
    while start < film.samples() {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExportError::Cancelled);
        }
        let length = u64::from(SAMPLE_RATE).min(film.samples() - start);
        let part = &mut samples[..length as usize * CHANNELS];
        mix.read(start, part).map_err(ExportError::Sound)?;
        for sample in part {
            file.write_all(&sample.to_le_bytes())
                .map_err(cannot_write)?;
        }
        start += length;
    }
    file.flush().map_err(cannot_write)
}

/// The running program, fed one picture after the other. Stopped when dropped.
struct Encoder {
    child: Child,
    /// Collects what the program complains about, so that it never waits for a reader.
    complaints: Option<thread::JoinHandle<String>>,
}

impl Encoder {
    fn start(
        program: &Program,
        size: Size,
        rate: FrameRate,
        sound: &Path,
        sound_rate: u64,
        film: &Path,
    ) -> Result<Encoder, ExportError> {
        let mut child = program::command(&program.path)
            .args(["-hide_banner", "-loglevel", "error", "-nostats"])
            .args(&program.device)
            .args(["-f", "rawvideo", "-pix_fmt", "bgra"])
            .args(["-s", &format!("{}x{}", size.width, size.height)])
            .args(["-r", &rate.per_second().to_string(), "-i", "pipe:0"])
            .args(["-f", "f32le", "-ar", &SAMPLE_RATE.to_string()])
            .args(["-ac", &CHANNELS.to_string(), "-i"])
            .arg(sound)
            .args(["-map", "0:v", "-map", "1:a"])
            // Convert and label the colours as BT.709, what players expect of HD.
            .args(["-vf", &program.filter])
            .args(["-color_range", "tv"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
            .args(["-color_trc", "bt709"])
            .args(&program.video)
            .args(["-c:a", "aac", "-b:a", &sound_rate.to_string()])
            // The index at the start, so that the film plays while it is still loading.
            .args(["-movflags", "+faststart", "-f", "mp4", "-y"])
            .arg(film)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| ExportError::NoProgram)?;
        let complaints = child.stderr.take().map(collect);
        Ok(Encoder { child, complaints })
    }

    fn picture(&mut self, bgra: &[u8]) -> Result<(), ExportError> {
        let written = match &mut self.child.stdin {
            Some(stdin) => stdin.write_all(bgra),
            None => Ok(()),
        };
        written.map_err(|error| self.failure(error.to_string()))
    }

    /// Tells the program that the film is complete and waits until it is written.
    fn finish(&mut self, cancel: &AtomicBool) -> Result<(), ExportError> {
        drop(self.child.stdin.take());
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => return Err(self.failure(status.to_string())),
                Ok(None) if cancel.load(Ordering::Relaxed) => return Err(ExportError::Cancelled),
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(error) => return Err(self.failure(error.to_string())),
            }
        }
    }

    /// Why the program failed, in its own words if it said something.
    fn failure(&mut self, otherwise: String) -> ExportError {
        self.stop();
        let said = self
            .complaints
            .take()
            .and_then(|thread| thread.join().ok())
            .filter(|said| !said.is_empty());
        ExportError::Encoding {
            detail: said.unwrap_or(otherwise),
        }
    }

    fn stop(&mut self) {
        drop(self.child.stdin.take());
        // Fails if it has ended already, which is fine.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Reads until the program closes the pipe and keeps the end.
fn collect(mut pipe: ChildStderr) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        const KEPT: usize = 4096;
        let mut end = Vec::new();
        let mut buffer = [0; 1024];
        while let Ok(read @ 1..) = pipe.read(&mut buffer) {
            end.extend_from_slice(&buffer[..read]);
            end.drain(..end.len().saturating_sub(KEPT));
        }
        String::from_utf8_lossy(&end).trim().to_owned()
    })
}
