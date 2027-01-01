//! Steady noise taken out of one file's sound, such as wind, hum and fans: a spectral
//! gate. It works on the source's own samples, before a change of speed.
//!
//! What comes out at a sample depends only on the file around it, never on where reading
//! began: the frames lie on a fixed grid from the start of the file, and nothing is carried
//! from one to the next. So seeking, playing through, export and the two halves of a split
//! clip give the same samples, and nothing is delayed.
//!
//! The sound is cut into overlapping frames and each frame into frequencies. How much
//! noise a frequency holds is read from the quietest fifth of the frames within two
//! seconds on either side: speech and other sound comes and goes, steady noise stays.
//! Frequencies that stand above the noise pass; the others are turned down. A steady tone
//! would count as noise too, so above the range of mains hum only what is broad in
//! frequency counts: a note, a whistle or a bell stays.

use super::audio::{Audio, CHANNELS, SAMPLE_RATE};
use crate::NoiseReduction;
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Samples of one frame: 43 ms, fine enough to tell the harmonics of mains hum apart.
const SIZE: usize = 2048;
/// Samples from one frame to the next. Each sample lies in four frames.
const HOP: i64 = SIZE as i64 / 4;
const HALF: i64 = SIZE as i64 / 2;
/// Frequencies up to half the sample rate.
const BINS: usize = SIZE / 2 + 1;

/// The noise is estimated every this many frames, about half a second, and changes evenly
/// from one estimate to the next.
const BLOCK: i64 = 48;
/// An estimate looks at this many frames before and behind its place: two seconds.
const SPAN: i64 = 192;
/// The share of frames that are quieter than the level taken for the noise.
const QUIET: f64 = 0.2;
/// A frame with a lower mean square than this is digital silence, which says nothing
/// about the noise of a recording.
const SILENCE: f32 = 1e-9;

/// Mains hum and its first overtones lie below this frequency, in hertz. Up to there a
/// narrow line that stays is noise.
const HUM: f32 = 400.0;
/// Above `HUM`, noise is what also holds for the frequencies this many bins to each side,
/// about 300 Hz.
const AROUND: usize = 12;

/// A frequency is judged together with its neighbours in time and frequency, so that
/// noise does not flicker through.
const FRAMES_AROUND: i64 = 2;
const BINS_AROUND: usize = 1;

/// Samples of the file read at once.
const PIECE: usize = 4096;

/// How much more than the estimated noise is taken out, and how far a frequency is turned
/// down at most. What is left of the noise hides the faults of a gate.
fn setting(strength: NoiseReduction) -> (f32, f32) {
    match strength {
        NoiseReduction::Off => (0.0, 1.0),
        // -9 dB.
        NoiseReduction::Light => (1.5, 0.355),
        // -24 dB.
        NoiseReduction::Strong => (2.5, 0.063),
    }
}

/// A file's sound with its noise reduced, or as it is.
pub struct Cleaned {
    audio: Audio,
    noise: NoiseReduction,
    /// `None` until the noise is first reduced.
    gate: Option<Gate>,
}

impl Cleaned {
    pub fn new(audio: Audio) -> Cleaned {
        Cleaned {
            audio,
            noise: NoiseReduction::Off,
            gate: None,
        }
    }

    /// Whether that is another choice than before.
    pub fn set_noise(&mut self, noise: NoiseReduction) -> bool {
        std::mem::replace(&mut self.noise, noise) != noise
    }

    pub fn failed(&self) -> bool {
        self.audio.failed()
    }

    /// As `Audio::is_over`: the noise reduction neither delays nor lengthens.
    pub fn is_over(&self, position: i64) -> bool {
        self.audio.is_over(position)
    }

    /// Adds the sound from `position` on to `out`, as `Audio::add` does.
    pub fn add(&mut self, position: i64, out: &mut [f32]) {
        if self.noise == NoiseReduction::Off {
            return self.audio.add(position, out);
        }
        let gate = self.gate.get_or_insert_with(Gate::new);
        // A long read in parts, so that little is held at once.
        for (part, out) in out.chunks_mut(SIZE * 16 * CHANNELS).enumerate() {
            let position = position + (part * SIZE * 16) as i64;
            gate.add(&mut self.audio, setting(self.noise), position, out);
        }
    }
}

struct Gate {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// The file's samples, interleaved, from sample `start` on.
    samples: VecDeque<f32>,
    start: i64,
    /// The power of each frequency of the frames from `first` on; `None` for a silent frame.
    powers: VecDeque<Option<Box<[f32]>>>,
    first: i64,
    /// The noise in each frequency, by the number of the estimate.
    noise: HashMap<i64, Vec<f32>>,
}

impl Gate {
    fn new() -> Gate {
        let mut planner = FftPlanner::new();
        let step = std::f32::consts::TAU / SIZE as f32;
        Gate {
            forward: planner.plan_fft_forward(SIZE),
            inverse: planner.plan_fft_inverse(SIZE),
            window: (0..SIZE)
                .map(|n| 0.5 - 0.5 * (step * n as f32).cos())
                .collect(),
            samples: VecDeque::new(),
            start: 0,
            powers: VecDeque::new(),
            first: 0,
            noise: HashMap::new(),
        }
    }

    fn add(
        &mut self,
        audio: &mut Audio,
        (more, floor): (f32, f32),
        position: i64,
        out: &mut [f32],
    ) {
        let end = position + (out.len() / CHANNELS) as i64;
        // The frames that reach into what is wanted.
        let from = (position - HALF).div_euclid(HOP) + 1;
        let to = (end + HALF - 1).div_euclid(HOP) + 1;
        self.hold(audio, from, to);
        // Hann windows before and after, four deep, add up to this.
        const OVERLAP: f32 = 1.5;
        let scale = 1.0 / (SIZE as f32 * OVERLAP);
        for frame in from..to {
            let gains = self.gains(frame, more, floor);
            let mut spectrum = self.spectrum(frame);
            for (n, value) in spectrum.iter_mut().enumerate() {
                // The upper half mirrors the lower one.
                *value *= gains[n.min(SIZE - n)];
            }
            self.inverse.process(&mut spectrum);
            let begin = frame * HOP - HALF;
            for (n, (value, window)) in spectrum.iter().zip(&self.window).enumerate() {
                let at = begin + n as i64;
                // The file has no sound before its start.
                if at >= position.max(0) && at < end {
                    let i = (at - position) as usize * CHANNELS;
                    out[i] += value.re * window * scale;
                    out[i + 1] += value.im * window * scale;
                }
            }
        }
    }

    /// Reads what judging the frames from `from` up to `to` takes.
    fn hold(&mut self, audio: &mut Audio, from: i64, to: i64) {
        let lowest = from.div_euclid(BLOCK) * BLOCK - SPAN;
        let highest = ((to - 1).div_euclid(BLOCK) + 1) * BLOCK + SPAN;
        let next = self.first + self.powers.len() as i64;
        // The first time, back, or far ahead: read anew.
        let none = self.powers.is_empty();
        if none || lowest < self.first || lowest > next || from * HOP - HALF < self.start {
            self.powers.clear();
            self.first = lowest;
            self.samples.clear();
            self.start = (lowest * HOP - HALF).min(from * HOP - HALF);
        }
        while self.first < lowest {
            self.powers.pop_front();
            self.first += 1;
        }
        self.noise
            .retain(|&number, _| number >= from.div_euclid(BLOCK));
        while self.first + (self.powers.len() as i64) < highest {
            let frame = self.first + self.powers.len() as i64;
            let begin = frame * HOP - HALF;
            while self.start + ((self.samples.len() / CHANNELS) as i64) < begin + SIZE as i64 {
                let at = self.start + (self.samples.len() / CHANNELS) as i64;
                let mut piece = vec![0.0; PIECE * CHANNELS];
                // Before the file's start it stays silent.
                let before = (-at).clamp(0, PIECE as i64) as usize;
                audio.add(at.max(0), &mut piece[before * CHANNELS..]);
                self.samples.extend(piece);
            }
            let power = self.power(frame);
            self.powers.push_back(power);
            // Keep the samples of the frames that are still to be made.
            let needed = (from * HOP - HALF).min((frame + 1) * HOP - HALF);
            let past = (needed - self.start).max(0) as usize;
            self.samples.drain(..past * CHANNELS);
            self.start += past as i64;
        }
    }

    /// The windowed frequencies of a frame, whose samples are held. The left channel is
    /// the real part and the right one the imaginary part: the same gain for a frequency
    /// and its mirror keeps them apart.
    fn spectrum(&self, frame: i64) -> Vec<Complex<f32>> {
        let first = (frame * HOP - HALF - self.start) as usize * CHANNELS;
        let mut spectrum: Vec<_> = (0..SIZE)
            .map(|n| {
                let i = first + n * CHANNELS;
                Complex::new(self.samples[i], self.samples[i + 1]) * self.window[n]
            })
            .collect();
        self.forward.process(&mut spectrum);
        spectrum
    }

    /// The power of both channels together in each frequency.
    fn power(&self, frame: i64) -> Option<Box<[f32]>> {
        let spectrum = self.spectrum(frame);
        let total: f32 = spectrum.iter().map(Complex::norm_sqr).sum();
        // What a Hann window leaves of a signal's mean square, over both channels.
        let full = SIZE as f32 * SIZE as f32 * 0.375 * CHANNELS as f32;
        (total > SILENCE * full).then(|| {
            (0..BINS)
                .map(|bin| {
                    let mirror = (SIZE - bin) % SIZE;
                    (spectrum[bin].norm_sqr() + spectrum[mirror].norm_sqr()) / 2.0
                })
                .collect()
        })
    }

    /// The noise in each frequency at an estimate's place.
    fn estimate(&self, number: i64) -> Vec<f32> {
        let from = (number * BLOCK - SPAN - self.first).max(0) as usize;
        let to = (number * BLOCK + SPAN - self.first).max(0) as usize;
        let frames: Vec<&[f32]> = (self.powers.range(from..to.min(self.powers.len())))
            .filter_map(|power| power.as_deref())
            .collect();
        if frames.is_empty() {
            return vec![0.0; BINS];
        }
        let quiet = (frames.len() as f64 * QUIET) as usize;
        // The power of noise varies as an exponential distribution does: this turns the
        // level below which the quiet share lies into the mean.
        let mean = (-1.0 / (1.0 - QUIET).ln()) as f32;
        let mut values = vec![0.0; frames.len()];
        let steady: Vec<f32> = (0..BINS)
            .map(|bin| {
                for (value, frame) in values.iter_mut().zip(&frames) {
                    *value = frame[bin];
                }
                *values.select_nth_unstable_by(quiet, f32::total_cmp).1 * mean
            })
            .collect();
        let hum = (HUM * SIZE as f32 / SAMPLE_RATE as f32) as usize;
        (0..BINS)
            .map(|bin| {
                if bin <= hum {
                    return steady[bin];
                }
                let around = bin.saturating_sub(AROUND)..(bin + AROUND + 1).min(BINS);
                let mut around = steady[around].to_vec();
                let middle = around.len() / 2;
                let broad = *around.select_nth_unstable_by(middle, f32::total_cmp).1;
                // A little above the median, which lies below the mean of real noise.
                steady[bin].min(1.5 * broad)
            })
            .collect()
    }

    /// How much of each frequency of a frame passes.
    fn gains(&mut self, frame: i64, more: f32, floor: f32) -> Vec<f32> {
        let number = frame.div_euclid(BLOCK);
        for number in [number, number + 1] {
            if !self.noise.contains_key(&number) {
                let estimate = self.estimate(number);
                self.noise.insert(number, estimate);
            }
        }
        let (before, after) = (&self.noise[&number], &self.noise[&(number + 1)]);
        let share = frame.rem_euclid(BLOCK) as f32 / BLOCK as f32;

        let mut sum = vec![0.0f32; BINS];
        let mut counted = 0;
        for near in frame - FRAMES_AROUND..=frame + FRAMES_AROUND {
            if let Some(Some(power)) = self.powers.get((near - self.first) as usize) {
                counted += 1;
                for (sum, power) in sum.iter_mut().zip(power) {
                    *sum += power;
                }
            }
        }
        (0..BINS)
            .map(|bin| {
                let around = bin.saturating_sub(BINS_AROUND)..(bin + BINS_AROUND + 1).min(BINS);
                let cells = (around.len() * counted) as f32;
                let heard = sum[around].iter().sum::<f32>() / cells.max(1.0);
                let noise = before[bin] + (after[bin] - before[bin]) * share;
                if heard > 0.0 {
                    (1.0 - more * noise / heard).max(floor)
                } else {
                    floor
                }
            })
            .collect()
    }
}
