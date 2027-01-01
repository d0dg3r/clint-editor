//! Speech as texts, of spoken comments and of video clips. Whisper runs as a separate
//! program (ADR 0005): the multilingual base model and language detection. A `SpeechJob`
//! listens without the editor, so that the window stays usable; what it `Heard` is written
//! into the film by an edit, which divides long stretches into texts of at most two lines.

use crate::film::sample_of;
use crate::loudness::{STEP, SpeechBand};
use crate::media::audio::{Audio, CHANNELS, SAMPLE_RATE};
use crate::speech_lines::{Word, divide, join_close};
use crate::speech_look::SpeechLook;
use crate::speech_times;
use crate::speech_times::{FINE, Said};
use crate::text::Typesetter;
use crate::{ClipId, ClipKind, EditError, Editor, SHOWN_LENGTH, SILENT, SoundId, Text, TextId};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

/// Official whisper.cpp source of the multilingual base model.
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
const MODEL_FILE: &str = "ggml-base.bin";
const MODEL_SHA256: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";

/// How far above the lower edge the texts of a clip's speech lie, as a share of the
/// picture's height.
const BELOW: f32 = 0.06;

/// A stretch that is not this much louder than the quiet parts of the clip, in the band
/// of speech and in dB, is steady noise, on which Whisper invents sentences.
const STANDS_OUT: f32 = 4.0;
/// What is looked at around a stretch as well, in tenths of a second: a short one may
/// fall between two syllables.
const AROUND: usize = 2;

/// How often a running program is looked at.
const LOOK: Duration = Duration::from_millis(20);

/// Why recognition added no texts. The film stays as it was.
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
    /// Nothing that is said was found in the clip.
    NoSpeech,
    /// It was cancelled.
    Cancelled,
}

impl std::fmt::Display for RecognitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecognitionError::NoProgram => write!(f, "there is no Whisper program"),
            RecognitionError::Failed => write!(f, "recognition failed"),
            RecognitionError::Download => write!(f, "the model could not be downloaded"),
            RecognitionError::ModelCheck => write!(f, "the model failed its check"),
            RecognitionError::NoSpeech => write!(f, "there is no speech"),
            RecognitionError::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for RecognitionError {}

/// Whose speech is written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechSource {
    /// A spoken comment.
    Comment(SoundId),
    /// A video clip's own sound.
    Clip(ClipId),
}

/// How far a `SpeechJob` is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpeechProgress {
    /// The speech model is downloaded, which happens once.
    Model,
    /// Whisper listens; the share it has done, from 0 to 1.
    Listening(f32),
}

/// What a `SpeechJob` heard, for `Edit::WriteSpeech`.
#[derive(Debug, Clone)]
pub struct Heard {
    of: SpeechSource,
    project: u64,
    source: PathBuf,
    /// The words of each stretch.
    stretches: Vec<Vec<Word>>,
}

impl Heard {
    pub fn of(&self) -> SpeechSource {
        self.of
    }
}

/// Listens to the used part of a comment or clip. It works apart from the editor, so that
/// it can run on another thread.
pub struct SpeechJob {
    of: SpeechSource,
    project: u64,
    source: PathBuf,
    /// The used part, as times from the start of the source.
    content: Range<Duration>,
    program: Option<PathBuf>,
    model: Option<PathBuf>,
    model_url: Option<String>,
    data_folder: Option<PathBuf>,
}

#[derive(Deserialize)]
struct WhisperFile {
    transcription: Vec<WhisperSegment>,
}

#[derive(Deserialize)]
struct WhisperSegment {
    offsets: WhisperOffsets,
    text: String,
    #[serde(default)]
    tokens: Vec<WhisperToken>,
}

#[derive(Deserialize)]
struct WhisperToken {
    offsets: WhisperOffsets,
    text: String,
    /// Where it ends, in hundredths of a second, or -1. Only with `-dtw`.
    t_dtw: Option<i64>,
}

impl WhisperToken {
    fn ends(&self) -> Option<Duration> {
        let hundredths = u64::try_from(self.t_dtw?).ok()?;
        Some(Duration::from_millis(hundredths * 10))
    }
}

#[derive(Deserialize, Clone, Copy)]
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

    /// What listens to a comment or to a video clip. `Gone` if it is not in the film, or is
    /// not a spoken comment or a video.
    pub fn speech_job(&self, of: SpeechSource) -> Result<SpeechJob, EditError> {
        let (source, content) = self.used_part(of).ok_or(EditError::Gone)?;
        Ok(SpeechJob {
            of,
            project: self.project_number,
            source,
            content,
            program: self.whisper.clone(),
            model: self.whisper_model.clone(),
            model_url: self.whisper_model_url.clone(),
            data_folder: self.data_folder.clone(),
        })
    }

    /// The file whose speech it is, and the part of it that the film uses.
    fn used_part(&self, of: SpeechSource) -> Option<(PathBuf, Range<Duration>)> {
        let layout = self.layout();
        match of {
            SpeechSource::Comment(id) => {
                let sound = layout.sound(id).filter(|sound| sound.comment)?;
                Some((sound.source.clone(), sound.content.clone()))
            }
            SpeechSource::Clip(id) => {
                let clip = layout.clip(id)?;
                match &clip.kind {
                    ClipKind::Video { source } => Some((source.clone(), clip.content.clone())),
                    _ => None,
                }
            }
        }
    }

    /// Listens and writes at once. Failure leaves the film as it was.
    pub(crate) fn recognise(&mut self, of: SpeechSource) -> Result<(), EditError> {
        let job = self.speech_job(of)?;
        match job.run(&AtomicBool::new(false), |_| {}) {
            Ok(heard) => self.write_speech(&heard),
            Err(problem) => {
                self.recognition_problem = Some(problem);
                Ok(())
            }
        }
    }

    /// Writes what was heard as texts, into the film as it is now: what has been trimmed
    /// away meanwhile gets none, and a clip that has been split gets them on every part.
    /// They replace the texts written from this speech before. They take the project's look
    /// for speech, and in each part of it what all the texts they replace agree on instead.
    pub(crate) fn write_speech(&mut self, heard: &Heard) -> Result<(), EditError> {
        if heard.project != self.project_number {
            return Err(EditError::Gone);
        }
        // What is there of it now, each with the part of the source it uses.
        let there: Vec<(SpeechSource, Range<Duration>)> = match heard.of {
            SpeechSource::Comment(_) => vec![heard.of],
            SpeechSource::Clip(id) => (self.parts_of(id).into_iter())
                .map(SpeechSource::Clip)
                .collect(),
        }
        .into_iter()
        .filter_map(|of| {
            let (source, content) = self.used_part(of)?;
            (source == heard.source).then_some((of, content))
        })
        .collect();
        let used =
            |content: &Range<Duration>, word: &Word| content.contains(&((word.from + word.to) / 2));
        // Trimmed away as a whole meanwhile: the texts there are stay.
        let any_used = (heard.stretches.iter().flatten())
            .any(|word| there.iter().any(|(_, content)| used(content, word)));
        if there.is_empty() || (!heard.stretches.is_empty() && !any_used) {
            return Err(EditError::Gone);
        }
        let layout = self.layout();
        // Only those that are shown are replaced; words that are trimmed away stay.
        let replaced = layout.texts.iter().filter(|text| {
            there.iter().any(|(of, _)| match *of {
                SpeechSource::Comment(id) => text.from_sound == Some(id),
                SpeechSource::Clip(id) => text.from_clip == Some(id),
            })
        });
        let film = layout.aspect_ratio.size(1080);
        let mut typesetter = Typesetter::new();
        let old: Vec<SpeechLook> = (replaced.clone())
            .map(|placed| {
                // The fades as they were set, not as a short text cuts them.
                let stored = self.project.text(placed.id).unwrap_or(&placed.text);
                SpeechLook::of(stored, &mut typesetter, film)
            })
            .collect();
        let look = self.project.speech_look.kept(&old);
        let replaced: HashSet<TextId> = replaced.map(|placed| placed.id).collect();

        // Where a comment's words go: the clip its texts lie on, and where it starts.
        let comment = match heard.of {
            SpeechSource::Comment(id) => {
                let clip = self.clip_of_comment(id);
                clip.zip(layout.sound(id).map(|sound| (id, sound.start)))
            }
            SpeechSource::Clip(_) => None,
        };
        self.project.delete_texts(&replaced);

        let text_of = |words: String, length: Duration| {
            let mut text = Text {
                words,
                length,
                ..Text::default()
            };
            look.set(&mut text);
            text
        };
        for (of, content) in there {
            let clip = match of {
                SpeechSource::Comment(_) => comment.map(|(clip, _)| clip),
                SpeechSource::Clip(id) => Some(id),
            };
            let Some(placed) = clip.and_then(|id| layout.clip(id)) else {
                continue;
            };
            let mut fits = |words: &str| {
                let text = text_of(words.to_owned(), Duration::ZERO);
                typesetter.lines(&text.setting(), film) <= 2
            };
            let pieces: Vec<_> = (heard.stretches.iter())
                .flat_map(|stretch| {
                    let said = stretch.iter().filter(|word| used(&content, word));
                    divide(said.cloned().collect(), &mut fits)
                })
                .collect();
            let shortest = *SHOWN_LENGTH.start();
            let shortest = match of {
                SpeechSource::Comment(_) => shortest,
                SpeechSource::Clip(_) => placed.content_length(shortest),
            };
            let pieces = join_close(pieces, shortest, &mut fits);
            for (words, said) in pieces {
                let from = said.start.clamp(content.start, content.end);
                let length = said.end.min(content.end).saturating_sub(from);
                match (of, comment) {
                    (SpeechSource::Comment(_), Some((clip, (sound, start)))) => {
                        let mut text = text_of(words, length);
                        look.place(&mut text, &mut typesetter, film, None);
                        let at = start + (from - content.start);
                        let of = (sound, (said.start + said.end) / 2);
                        self.project.add_speech_of_comment(clip, at, text, of);
                    }
                    (SpeechSource::Clip(id), _) => {
                        let mut text = text_of(words, placed.film_length(length));
                        let lower = Some(1.0 - BELOW);
                        look.place(&mut text, &mut typesetter, film, lower);
                        self.project.add_speech_of_clip(id, from, text);
                    }
                    (SpeechSource::Comment(_), None) => {}
                }
            }
        }
        Ok(())
    }

    /// The clip and every part that has been cut off it since this app opened the project,
    /// as far as they are still there.
    fn parts_of(&self, clip: ClipId) -> Vec<ClipId> {
        let mut parts = vec![clip];
        // In the order of the splits, so that parts of parts are found.
        for &(first, second) in &self.splits {
            if parts.contains(&first) {
                parts.push(second);
            }
        }
        parts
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
}

/// What Whisper writes for a noise or for music, not for something said: "[BLANK_AUDIO]",
/// "(wind)", "*laughs*" and notes.
fn annotation(text: &str) -> bool {
    let bracketed = |open, close| text.starts_with(open) && text.ends_with(close);
    bracketed('[', ']')
        || bracketed('(', ')')
        || bracketed('*', '*')
        || !text.chars().any(char::is_alphanumeric)
}

/// The words of a segment, from its tokens where they tell them apart, and otherwise by how
/// long each word is: each with its times as Whisper guesses them, and with what it says of
/// where the word ends.
fn words_of(segment: &WhisperSegment) -> Vec<(Word, Said)> {
    let text = segment.text.trim();
    let (from, to) = (segment.offsets.from, segment.offsets.to);
    if text.is_empty() || annotation(text) || to <= from {
        return Vec::new();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    // A token that starts with a space starts a word.
    let mut spoken: Vec<Vec<&WhisperToken>> = Vec::new();
    for token in segment.tokens.iter().filter(|t| !t.text.starts_with("[_")) {
        match spoken.last_mut() {
            Some(word) if !token.text.starts_with(' ') => word.push(token),
            _ => spoken.push(vec![token]),
        }
    }
    // The token of a word that is heard last: punctuation is often timed at the end of the
    // pause behind a word.
    let said = |tokens: &[&WhisperToken]| {
        (tokens.iter())
            .rposition(|token| token.text.chars().any(char::is_alphanumeric))
            .unwrap_or(tokens.len() - 1)
    };
    let told = spoken.len() == words.len();
    let times: Vec<(u64, u64)> = if told {
        spoken
            .iter()
            .map(|tokens| (tokens[0].offsets.from, tokens[said(tokens)].offsets.to))
            .collect()
    } else {
        let all: u64 = words.iter().map(|word| word.chars().count() as u64).sum();
        let mut before = 0;
        words
            .iter()
            .map(|word| {
                let start = from + (to - from) * before / all;
                before += word.chars().count() as u64;
                (start, from + (to - from) * before / all)
            })
            .collect()
    };
    (words.iter().zip(times).enumerate())
        .map(|(index, (word, (start, end)))| {
            let start = start.clamp(from, to);
            let end = Duration::from_millis(end.clamp(start, to));
            let tokens = told.then(|| &spoken[index]);
            let heard = Said {
                letters: word.chars().count(),
                first: tokens.and_then(|tokens| tokens[0].ends()),
                end: tokens.and_then(|tokens| tokens[said(tokens)].ends()),
                guess: end,
            };
            let word = Word {
                words: (*word).to_owned(),
                from: Duration::from_millis(start),
                to: end,
                glued: false,
            };
            (word, heard)
        })
        .collect()
}

/// The stretches with their words, each said when `speech_times` finds it. A program that
/// says of no word where it ends keeps its own guesses.
fn timed(stretches: Vec<Vec<(Word, Said)>>, powers: &[f32]) -> Vec<Vec<Word>> {
    let lengths: Vec<usize> = stretches.iter().map(Vec::len).collect();
    let (mut words, said): (Vec<Word>, Vec<Said>) = stretches.into_iter().flatten().unzip();
    if said.iter().any(|said| said.end.is_some()) {
        for (word, times) in words.iter_mut().zip(speech_times::times(&said, powers)) {
            (word.from, word.to) = (times.start, times.end);
        }
    }
    let mut words = words.into_iter();
    (lengths.into_iter())
        .map(|length| words.by_ref().take(length).collect())
        .collect()
}

impl SpeechJob {
    /// Listens to the used part. Setting `cancel` stops it, also while the model is
    /// downloaded; `progress` is told how far it is.
    pub fn run(
        &self,
        cancel: &AtomicBool,
        mut progress: impl FnMut(SpeechProgress),
    ) -> Result<Heard, RecognitionError> {
        let recording = Temporary::new("wav");
        let heard = |stretches| Heard {
            of: self.of,
            project: self.project,
            source: self.source.clone(),
            stretches,
        };
        let nothing = match self.of {
            SpeechSource::Comment(_) => Ok(heard(Vec::new())),
            SpeechSource::Clip(_) => Err(RecognitionError::NoSpeech),
        };
        let Some(powers) = self.write_recording(&recording.0, cancel)? else {
            return nothing;
        };
        let program = self.whisper_program()?;
        let model = self.whisper_model_file(cancel, &mut progress)?;
        let segments = run_whisper(&program, &model, &recording.0, cancel, &mut progress)?;
        let stretches = segments
            .iter()
            .filter(|segment| stands_out(&powers.tenths, segment.offsets))
            .map(words_of)
            .filter(|words| !words.is_empty())
            .collect();
        let mut stretches = timed(stretches, &powers.fine);
        for word in stretches.iter_mut().flatten() {
            word.from += self.content.start;
            word.to += self.content.start;
        }
        match stretches.is_empty() {
            true => nothing,
            false => Ok(heard(stretches)),
        }
    }

    /// Writes the used part of the source's own sound, neither louder nor stretched, as a
    /// WAV file. Its power in the band of speech, `None` if there is nothing to hear in it.
    fn write_recording(
        &self,
        to: &Path,
        cancel: &AtomicBool,
    ) -> Result<Option<Powers>, RecognitionError> {
        if !self.source.is_file() {
            return Err(RecognitionError::Failed);
        }
        let Some(mut audio) = Audio::open(&self.source) else {
            return Ok(None);
        };
        let sample = |time: Duration| sample_of(time) as i64;
        let (mut at, end) = (sample(self.content.start), sample(self.content.end));
        let bytes = u32::try_from((end - at).max(0) * 2).map_err(|_| RecognitionError::Failed)?;
        let failed = |_| RecognitionError::Failed;
        let mut file = io::BufWriter::new(File::create(to).map_err(failed)?);
        file.write_all(&wav_header(bytes)).map_err(failed)?;
        let mut heard = false;
        let mut band = SpeechBand::new();
        let mut powers = Powers {
            tenths: Vec::new(),
            fine: Vec::new(),
        };
        let fine = sample_of(FINE) as usize * CHANNELS;
        while at < end {
            if cancel.load(Ordering::Relaxed) {
                return Err(RecognitionError::Cancelled);
            }
            let count = (end - at).min(i64::from(SAMPLE_RATE)) as usize;
            let mut samples = vec![0.0_f32; count * CHANNELS];
            audio.add(at, &mut samples);
            // Read a second at a time, so the tenths fall on the same places.
            for tenth in samples.chunks(STEP * CHANNELS) {
                let mut sum = 0.0;
                for stretch in tenth.chunks(fine) {
                    let power = band.power(stretch);
                    powers.fine.push(power);
                    sum += power * stretch.len() as f32;
                }
                powers.tenths.push(sum / tenth.len() as f32);
            }
            let mono: Vec<u8> = samples
                .as_chunks::<CHANNELS>()
                .0
                .iter()
                .flat_map(|frame| {
                    let value = frame.iter().sum::<f32>() / CHANNELS as f32;
                    heard |= value.abs() > SILENT;
                    ((value.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes()
                })
                .collect();
            file.write_all(&mono).map_err(failed)?;
            at += count as i64;
        }
        if audio.failed() {
            return Err(RecognitionError::Failed);
        }
        file.flush().map_err(failed)?;
        Ok(heard.then_some(powers))
    }

    fn whisper_program(&self) -> Result<PathBuf, RecognitionError> {
        let path = self
            .program
            .clone()
            .or_else(|| env::var_os("CLINT_WHISPER").map(PathBuf::from))
            .unwrap_or_else(default_program);
        if program_works(&path) {
            Ok(path)
        } else {
            Err(RecognitionError::NoProgram)
        }
    }

    fn whisper_model_file(
        &self,
        cancel: &AtomicBool,
        progress: &mut impl FnMut(SpeechProgress),
    ) -> Result<PathBuf, RecognitionError> {
        if let Some(model) = &self.model {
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
            .model_url
            .clone()
            .unwrap_or_else(|| MODEL_URL.to_owned());
        progress(SpeechProgress::Model);
        download(&url, &path, cancel)?;
        if checked(&path) {
            Ok(path)
        } else {
            let _ = fs::remove_file(&path);
            Err(RecognitionError::ModelCheck)
        }
    }
}

/// The power of a recording in the band of speech.
struct Powers {
    /// Of each tenth of a second of it.
    tenths: Vec<f32>,
    /// Of each `FINE` stretch of it.
    fine: Vec<f32>,
}

/// Whether something in the stretch at `offsets` is louder than the quiet tenth of the
/// recording. `powers` are those of its tenths.
fn stands_out(powers: &[f32], offsets: WhisperOffsets) -> bool {
    let share = |tenths: &[f32], share: usize| {
        let mut sorted = tenths.to_vec();
        sorted.sort_by(f32::total_cmp);
        let at = sorted.len().saturating_sub(1) * share / 100;
        sorted.get(at).copied().unwrap_or(0.0)
    };
    let end = (offsets.to.div_ceil(100) as usize + AROUND).min(powers.len());
    let from = ((offsets.from / 100) as usize)
        .saturating_sub(AROUND)
        .min(end);
    let loud = share(&powers[from..end], 90);
    loud > 0.0 && 10.0 * (loud / share(powers, 10)).log10() >= STANDS_OUT
}

/// A file in the temporary folder, removed when it is done with.
struct Temporary(PathBuf);

impl Temporary {
    fn new(extension: &str) -> Temporary {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let name = format!("clint-whisper-{}-{number}.{extension}", std::process::id());
        Temporary(env::temp_dir().join(name))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The start of a WAV file of `bytes` of mono 16-bit sound.
fn wav_header(bytes: u32) -> [u8; 44] {
    let mut header = [0; 44];
    let fields: [&[u8]; 13] = [
        b"RIFF",
        &bytes.saturating_add(36).to_le_bytes(),
        b"WAVE",
        b"fmt ",
        &16_u32.to_le_bytes(),
        &1_u16.to_le_bytes(),
        &1_u16.to_le_bytes(),
        &SAMPLE_RATE.to_le_bytes(),
        &(SAMPLE_RATE * 2).to_le_bytes(),
        &2_u16.to_le_bytes(),
        &16_u16.to_le_bytes(),
        b"data",
        &bytes.to_le_bytes(),
    ];
    for (to, from) in header.iter_mut().zip(fields.concat()) {
        *to = from;
    }
    header
}

/// Waits for a program and stops it when `cancel` is set; `meanwhile` is called now and
/// then.
fn wait(
    mut child: Child,
    cancel: &AtomicBool,
    mut meanwhile: impl FnMut(),
) -> Result<ExitStatus, Option<io::Error>> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(None);
        }
        if let Some(status) = child.try_wait().map_err(Some)? {
            return Ok(status);
        }
        meanwhile();
        thread::sleep(LOOK);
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
    cancel: &AtomicBool,
    progress: &mut impl FnMut(SpeechProgress),
) -> Result<Vec<WhisperSegment>, RecognitionError> {
    let json = Temporary::new("json");
    let prefix = json.0.with_extension("");
    progress(SpeechProgress::Listening(0.0));
    let mut child = command(program)
        .args(["-m"])
        .arg(model)
        .args(["-f"])
        .arg(sound)
        .args(["-l", "auto", "-ojf", "-of"])
        .arg(&prefix)
        // Where each word ends, which the attention it takes by default cannot tell.
        .args(["-dtw", "base", "-nfa", "-np", "-pp"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| RecognitionError::NoProgram)?;
    let percent = Arc::new(AtomicU32::new(0));
    if let Some(said) = child.stderr.take() {
        let percent = percent.clone();
        // Not waited for: it ends with the pipe.
        thread::spawn(move || {
            for line in BufReader::new(said).split(b'\n').map_while(Result::ok) {
                if let Some(done) = percent_of(&String::from_utf8_lossy(&line)) {
                    percent.store(done, Ordering::Relaxed);
                }
            }
        });
    }
    let mut told = 0;
    let status = wait(child, cancel, || {
        let done = percent.load(Ordering::Relaxed).min(100);
        if done != told {
            told = done;
            progress(SpeechProgress::Listening(done as f32 / 100.0));
        }
    });
    match status {
        Ok(status) if status.success() => {}
        Err(None) => return Err(RecognitionError::Cancelled),
        _ => return Err(RecognitionError::Failed),
    }
    let bytes = fs::read(&json.0).map_err(|_| RecognitionError::Failed)?;
    // A token may hold half a letter, which is not text by itself.
    let file: WhisperFile = serde_json::from_str(&String::from_utf8_lossy(&bytes))
        .map_err(|_| RecognitionError::Failed)?;
    Ok(file.transcription)
}

/// The share in "whisper_print_progress_callback: progress =  40%".
fn percent_of(line: &str) -> Option<u32> {
    let done = line.split_once("progress =")?.1;
    done.trim().strip_suffix('%')?.trim().parse().ok()
}

fn download(url: &str, target: &Path, cancel: &AtomicBool) -> Result<(), RecognitionError> {
    // A name of its own: another download of the model may be under way.
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let temporary = target.with_extension(format!("{}-{number}.part", std::process::id()));
    let child = command(curl())
        .args(["--fail", "--location", "--retry", "3", "--output"])
        .arg(&temporary)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| RecognitionError::Download)?;
    let problem = match wait(child, cancel, || {}) {
        Ok(status) if status.success() => None,
        Err(None) => Some(RecognitionError::Cancelled),
        _ => Some(RecognitionError::Download),
    };
    if let Some(problem) = problem {
        let _ = fs::remove_file(&temporary);
        return Err(problem);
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
