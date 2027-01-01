//! The mixed sound of a film: clips and sounds with their volume and fades. Preview and
//! export both read it here, so that they sound the same.

use crate::film::{Film, sample_of};
use crate::loudness::STEP;
use crate::media::audio::{Audio, CHANNELS};
use crate::media::denoise::Cleaned;
use crate::media::tempo::Stretched;
use crate::quieter::{Lowering, SPEECH_FROM};
use crate::{ClipKind, Item, Levels, NoiseReduction, Speed};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The mix never gets louder than this, a little below full scale.
const CEILING: f32 = 0.98;
/// Where the mix would be louder, it is turned down this many samples around the place,
/// and as gently: 20 ms, more than half a wave of the lowest tones.
const AROUND: i64 = 960;

/// Why there is no sound for a part of the film.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundError {
    /// The file that can no longer be opened or read.
    pub path: PathBuf,
}

impl std::fmt::Display for SoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot read the sound of {}", self.path.display())
    }
}

impl std::error::Error for SoundError {}

/// One thing that is heard: which part of which file, when and how loud. Whatever makes
/// sound in a film is one of these.
struct Voice<'a> {
    item: Item,
    source: &'a Path,
    /// The film samples from and up to which it is heard.
    from: u64,
    to: u64,
    /// How fast the file plays.
    speed: Speed,
    /// The sample of the file as played at that speed that is heard at `from`.
    offset: u64,
    levels: Levels,
    /// What brings it to the loudness of the other evened ones, before the volume.
    even: f32,
    /// Over how many samples a clip blends with the one before and the one behind it,
    /// during the transitions.
    blend_in: u64,
    blend_out: u64,
    /// Whether it can be someone speaking: a clip, an overlay or a comment.
    speaks: bool,
    /// Whether it gives way while one of those is heard speaking.
    quieter: bool,
}

impl Voice<'_> {
    /// Whether it goes on where `before` ends, in the same file at the same speed, as the
    /// parts of a split clip do.
    fn goes_on_from(&self, before: &Voice) -> bool {
        self.source == before.source
            && self.speed == before.speed
            && self.from == before.to
            && self
                .offset
                .abs_diff(before.offset + (before.to - before.from))
                <= 1
    }

    /// How loud it is at a film sample between `from` and `to`, quieter during speech
    /// aside, which comes last, in `add_up`.
    fn gain(&self, sample: u64) -> f32 {
        // In this order: the evened loudness, then the person's volume and fades.
        self.even * self.set_gain(sample)
    }

    /// What the person's volume and fades and the transitions make of it. Speech is judged
    /// by this alone: evening would make speech of faint noise.
    fn set_gain(&self, sample: u64) -> f32 {
        let ramp = |done: u64, length: u64| {
            if done < length {
                done as f32 / length as f32
            } else {
                1.0
            }
        };
        (self.levels.volume as f32 / 100.0)
            * ramp(sample - self.from, sample_of(self.levels.fade_in))
            * ramp(self.to - sample, sample_of(self.levels.fade_out))
            * ramp(sample - self.from, self.blend_in)
            * ramp(self.to - sample, self.blend_out)
    }
}

fn voices(film: &Film) -> Vec<Voice<'_>> {
    let end = film.samples();
    let even = |item| film.gains.get(&item).map_or(1.0, |gain| gain.factor);
    // How long a clip blends with the one behind it, in samples.
    let blend = |index: usize| {
        let clips = &film.layout.clips;
        match clips.get(index + 1) {
            Some(next) => sample_of(clips[index].end()).saturating_sub(sample_of(next.start)),
            None => 0,
        }
    };
    // Of the clips only videos bring sound along.
    let clips = film
        .layout
        .clips
        .iter()
        .enumerate()
        .filter_map(|(index, clip)| match &clip.kind {
            ClipKind::Video { source } => Some(Voice {
                item: Item::Clip(clip.id),
                source,
                from: sample_of(clip.start),
                to: sample_of(clip.end()),
                speed: clip.speed,
                offset: sample_of(clip.film_length(clip.content.start)),
                levels: clip.levels,
                even: even(Item::Clip(clip.id)),
                blend_in: index.checked_sub(1).map_or(0, blend),
                blend_out: blend(index),
                speaks: true,
                quieter: false,
            }),
            ClipKind::Photo { .. } | ClipKind::TitleCard(_) => None,
        });
    let sounds = film.layout.sounds.iter().map(|sound| Voice {
        item: Item::Sound(sound.id),
        source: &sound.source,
        from: sample_of(sound.start),
        to: sample_of(sound.end()),
        speed: Speed::Normal,
        offset: sample_of(sound.content.start),
        levels: sound.levels,
        even: even(Item::Sound(sound.id)),
        blend_in: 0,
        blend_out: 0,
        speaks: sound.comment,
        // Whatever the file says, a comment does not give way to itself.
        quieter: sound.levels.quieter_during_speech && !sound.comment,
    });
    // Videos laid over the film are heard too.
    let overlays = film.layout.overlays.iter().filter_map(|overlay| {
        let levels = overlay.levels()?;
        let end = overlay.end().min(overlay.start + overlay.source_length);
        Some(Voice {
            item: Item::Overlay(overlay.id),
            source: &overlay.source,
            from: sample_of(overlay.start),
            to: sample_of(end),
            speed: Speed::Normal,
            offset: 0,
            levels,
            even: 1.0,
            blend_in: 0,
            blend_out: 0,
            speaks: true,
            quieter: false,
        })
    });
    clips
        .chain(sounds)
        .chain(overlays)
        // What lies past the film's end is not heard, and fades end where it does.
        .map(|voice| Voice {
            to: voice.to.min(end),
            ..voice
        })
        .filter(|voice| voice.from < voice.to && !film.missing.contains(voice.source))
        .collect()
}

/// The voices that may speak over a sound that gives way: none if no sound does.
fn speakers(film: &Film) -> Vec<Voice<'_>> {
    let mut voices = voices(film);
    if !voices.iter().any(|voice| voice.quieter) {
        return Vec::new();
    }
    // Who is silenced is not heard speaking.
    voices.retain(|voice| voice.speaks && voice.levels.volume > 0);
    voices
}

/// The files, each with its noise reduced as it is heard, whose loudness has to be known
/// to tell where speech is.
pub(crate) fn talkers(film: &Film) -> HashSet<(&Path, NoiseReduction)> {
    let speakers = speakers(film);
    speakers
        .iter()
        .map(|voice| (voice.source, voice.levels.noise))
        .collect()
}

/// Where the quieter sounds of `film` give way: where a speaker is loud enough with its
/// volume and fades, tenth by tenth of its file. A file that is still being measured is not
/// taken for speech meanwhile.
pub(crate) fn lowering(film: &Film) -> Lowering {
    let least = 10f64.powf(SPEECH_FROM / 10.0);
    let mut loud = Vec::new();
    for voice in speakers(film) {
        let measured = (film.machine.loudness).profile(voice.source, voice.levels.noise);
        let Some(profile) = measured else {
            continue;
        };
        let step = STEP as u64;
        let first = voice.speed.content_samples(voice.offset) / step;
        let end = voice
            .speed
            .content_samples(voice.offset + voice.to - voice.from)
            .div_ceil(step);
        // The film sample at which a sample of the file is heard.
        let heard = |content: u64| {
            let played = voice.speed.played_samples(content);
            (voice.from + played.saturating_sub(voice.offset)).min(voice.to)
        };
        for tenth in first..end {
            let (from, to) = (heard(tenth * step), heard((tenth + 1) * step));
            let power = profile.speech(tenth as usize);
            let gain = f64::from(voice.set_gain(from + (to - from) / 2));
            if from < to && f64::from(power) * gain * gain >= least {
                loud.push(from..to);
            }
        }
    }
    Lowering::new(loud)
}

/// Mixes the sound of a film. Stretches that follow each other are the fast case.
pub struct SoundMix {
    film: Film,
    /// The decoder of each thing that was heard last; `None` for a file without sound.
    audios: HashMap<Item, (PathBuf, Speed, Option<Stretched>)>,
    /// The voices added up, before anything is turned down, from sample `start` on.
    sum: Vec<f32>,
    start: u64,
}

impl SoundMix {
    pub(crate) fn new(film: Film) -> SoundMix {
        SoundMix {
            film,
            audios: HashMap::new(),
            sum: Vec::new(),
            start: 0,
        }
    }

    /// Replaces the film, keeping the decoders of what is still in it.
    pub(crate) fn set_film(&mut self, film: Film) {
        let same_project = film.same_project(&self.film);
        let voices = voices(&film);
        self.audios.retain(|item, (source, speed, _)| {
            same_project
                && voices.iter().any(|voice| {
                    voice.item == *item && voice.source == *source && voice.speed == *speed
                })
        });
        // A kept decoder goes on with the noise reduction that is chosen now.
        for (item, (_, _, audio)) in &mut self.audios {
            let voice = voices.iter().find(|voice| voice.item == *item);
            if let (Some(voice), Some(audio)) = (voice, audio) {
                audio.set_noise(voice.levels.noise);
            }
        }
        self.film = film;
        self.sum.clear();
        self.start = 0;
    }

    /// Fills `out` with the sound from sample number `start` on: 48 kHz, left and right
    /// taking turns. Silent where there is no sound, also past the end of the film.
    pub fn read(&mut self, start: u64, out: &mut [f32]) -> Result<(), SoundError> {
        let end = start + (out.len() / CHANNELS) as u64;
        // How loud it gets nearby decides how far a place is turned down.
        let around = 2 * AROUND as u64;
        let result = self.add_up(start.saturating_sub(around), end + around);
        let first = (start - self.start) as usize * CHANNELS;
        out.copy_from_slice(&self.sum[first..first + out.len()]);
        self.limit(start, out);
        result
    }

    /// Has `sum` hold the samples from `from` up to `to`, reusing what it holds already.
    fn add_up(&mut self, from: u64, to: u64) -> Result<(), SoundError> {
        let held = self.start + (self.sum.len() / CHANNELS) as u64;
        if from < self.start || from > held {
            self.sum.clear();
        } else {
            self.sum.drain(..(from - self.start) as usize * CHANNELS);
        }
        self.start = from;
        let new = self.start + (self.sum.len() / CHANNELS) as u64;
        if new >= to {
            return Ok(());
        }
        self.sum.resize((to - from) as usize * CHANNELS, 0.0);

        let mut heard = Vec::new();
        let mut unreadable = None;
        let mut broken = Vec::new();
        let mut piece = Vec::new();
        let voices = voices(&self.film);
        for voice in &voices {
            if voice.to <= new || voice.from >= to {
                continue;
            }
            heard.push(voice.item);
            // The decoder of what this goes on from is taken over. Starting anew gives
            // the same samples, but at a changed speed takes long enough to be heard as
            // a gap during playback.
            if !self.audios.contains_key(&voice.item) {
                let before = voices.iter().find(|before| {
                    voice.goes_on_from(before) && self.audios.contains_key(&before.item)
                });
                if let Some(held) = before.and_then(|b| self.audios.remove(&b.item)) {
                    self.audios.insert(voice.item, held);
                    if let Some((_, _, Some(audio))) = self.audios.get_mut(&voice.item) {
                        audio.set_noise(voice.levels.noise);
                    }
                }
            }
            if let Entry::Vacant(entry) = self.audios.entry(voice.item) {
                let audio = Audio::open(voice.source);
                // A missing file is an error, a file without sound is not.
                if audio.is_none() && !voice.source.is_file() {
                    unreadable.get_or_insert_with(|| voice.source.to_owned());
                    continue;
                }
                // The order of the steps: first the noise is taken out of the source's own
                // sound, then it is stretched to its speed, then the volume and the
                // fades are applied.
                let audio = audio.map(|audio| {
                    let mut audio = Stretched::new(Cleaned::new(audio), voice.speed);
                    audio.set_noise(voice.levels.noise);
                    audio
                });
                entry.insert((voice.source.to_owned(), voice.speed, audio));
            }
            if let Some((_, _, Some(audio))) = self.audios.get_mut(&voice.item) {
                let begin = voice.from.max(new);
                let finish = voice.to.min(to);
                piece.clear();
                piece.resize((finish - begin) as usize * CHANNELS, 0.0);
                audio.add((voice.offset + begin - voice.from) as i64, &mut piece);
                if audio.failed() {
                    unreadable.get_or_insert_with(|| voice.source.to_owned());
                    broken.push(voice.item);
                }
                let sum = &mut self.sum[(begin - from) as usize * CHANNELS..];
                let pairs = sum.as_chunks_mut::<CHANNELS>().0.iter_mut();
                for (sample, (sum, piece)) in
                    (begin..).zip(pairs.zip(piece.as_chunks::<CHANNELS>().0))
                {
                    // The last step, after the person's volume and fades.
                    let quieter = match voice.quieter {
                        true => self.film.lowering.gain(sample),
                        false => 1.0,
                    };
                    let gain = voice.gain(sample) * quieter;
                    for (sum, piece) in sum.iter_mut().zip(piece) {
                        *sum += piece * gain;
                    }
                }
            }
        }
        // A file that could not be read is opened again next time.
        self.audios
            .retain(|item, _| heard.contains(item) && !broken.contains(item));
        match unreadable {
            Some(path) => Err(SoundError { path }),
            None => Ok(()),
        }
    }

    /// Turns `out`, the samples from `start` on, down where the sum is too loud. The gain
    /// at a sample is the mean of the lowest gains needed around it, so it changes gently,
    /// is never too high, and stays steady over a steady loud tone, which therefore is not
    /// distorted. It depends only on the sum, so reading in pieces gives the same.
    fn limit(&self, start: u64, out: &mut [f32]) {
        let start = start as i64;
        let end = start + (out.len() / CHANNELS) as i64;
        let held = self.start as i64;
        let needed = |sample: i64| {
            let index = usize::try_from(sample - held).ok();
            let pair = index.and_then(|i| self.sum.get(i * CHANNELS..(i + 1) * CHANNELS));
            let loudest = pair.map_or(0.0, |pair| pair.iter().fold(0.0, |a, s| s.abs().max(a)));
            if loudest > CEILING {
                CEILING / loudest
            } else {
                1.0
            }
        };
        if (start - 2 * AROUND..end + 2 * AROUND).all(|sample| needed(sample) == 1.0) {
            return;
        }
        // The lowest gain needed around each sample that the means below take in.
        let mut lowest = Vec::with_capacity((end - start + 2 * AROUND) as usize);
        let mut window: std::collections::VecDeque<(i64, f32)> = Default::default();
        let mut next = start - 2 * AROUND;
        for centre in start - AROUND..end + AROUND {
            while next <= centre + AROUND {
                let gain = needed(next);
                while window.back().is_some_and(|&(_, other)| other >= gain) {
                    window.pop_back();
                }
                window.push_back((next, gain));
                next += 1;
            }
            while window.front().is_some_and(|&(at, _)| at < centre - AROUND) {
                window.pop_front();
            }
            lowest.push(window.front().map_or(1.0, |&(_, gain)| gain));
        }
        let width = (2 * AROUND + 1) as usize;
        let mut total: f64 = lowest[..width - 1].iter().map(|&g| f64::from(g)).sum();
        for (i, pair) in out.as_chunks_mut::<CHANNELS>().0.iter_mut().enumerate() {
            total += f64::from(lowest[i + width - 1]);
            let gain = (total / width as f64) as f32;
            total -= f64::from(lowest[i]);
            for sample in pair {
                // Rounding must not let it over the top.
                *sample = (*sample * gain).clamp(-CEILING, CEILING);
            }
        }
    }
}
