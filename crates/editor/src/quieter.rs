//! How a sound gets quieter while someone speaks: from where speech is heard in the film,
//! how loud a sound that gives way is at every sample. It is worked out ahead from film
//! time alone, not followed while playing, so that it can sink before the first word and
//! preview, seeking and export are the same to the sample. Where speech is heard is found
//! in `mix.rs`.

use crate::media::audio::SAMPLE_RATE;
use std::ops::Range;

const fn samples(milliseconds: u64) -> u64 {
    milliseconds * SAMPLE_RATE as u64 / 1000
}

/// What is heard in the band of speech above this, in dBFS of its mean power, counts as
/// speech: phone recordings of a voice lie around -30 to -15, a quiet room below -50.
pub(crate) const SPEECH_FROM: f64 = -40.0;
/// How far down, in dB: the usual distance for what lies under spoken words, clearly in the
/// background and still there.
const DEPTH: f32 = 12.0;
/// Down within this, ending at the first word: quick, but not heard as a cut.
const DOWN: u64 = samples(400);
/// Up within this after the last word: slow enough that nobody notices it move.
const UP: u64 = samples(1000);
/// Shorter pauses are kept down: sentences are this close together, and what gives way
/// must not rise only to sink again.
const BRIDGE: u64 = samples(2000);
/// Gaps this short are the ones between syllables and words of one utterance.
const JOIN: u64 = samples(300);
/// What is shorter than this is a knock or a click, not a word.
const SHORTEST: u64 = samples(300);

/// Where the film has speech: stretches of film samples, in order, each far enough from
/// the next for the sound to come back in between.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Lowering(Vec<Range<u64>>);

/// Joins what overlaps or lies no further apart than `gap`; `spans` are in order.
fn join(spans: impl IntoIterator<Item = Range<u64>>, gap: u64) -> Vec<Range<u64>> {
    let mut joined: Vec<Range<u64>> = Vec::new();
    for span in spans {
        match joined.last_mut() {
            Some(last) if span.start <= last.end + gap => last.end = last.end.max(span.end),
            _ => joined.push(span),
        }
    }
    joined
}

impl Lowering {
    /// From where something loud enough to be speech is heard, in any order.
    pub(crate) fn new(mut loud: Vec<Range<u64>>) -> Lowering {
        loud.sort_by_key(|span| span.start);
        let mut words = join(loud, JOIN);
        words.retain(|span| span.end - span.start >= SHORTEST);
        Lowering(join(words, BRIDGE))
    }

    /// The factor a sound that gives way is heard with at a film sample.
    pub(crate) fn gain(&self, sample: u64) -> f32 {
        let next = self.0.partition_point(|span| span.end <= sample);
        // How far down it is on the way to the next speech, and from the last one.
        let near = |away: u64, length: u64| 1.0 - away.min(length) as f32 / length as f32;
        let sinking = self
            .0
            .get(next)
            .map_or(0.0, |span| near(span.start.saturating_sub(sample), DOWN));
        let rising = next
            .checked_sub(1)
            .map_or(0.0, |last| near(sample - self.0[last].end, UP));
        let down = sinking.max(rising);
        if down == 0.0 {
            return 1.0;
        }
        10f32.powf(-DEPTH * down / 20.0)
    }
}
