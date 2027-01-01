//! When the words Whisper wrote down are said. Its ordinary times of words are far off after
//! a quiet stretch. It also says where each word ends (`-dtw`), which is close, but says
//! nothing of where a word begins, and now and then no end or a wrong one. So a word begins
//! where the one before it ends, or where the sound of the recording starts again after a
//! pause.

use std::ops::Range;
use std::time::Duration;

/// The stretches the sound is looked at in.
pub(crate) const FINE: Duration = Duration::from_millis(20);

/// What is above the quiet tenth by this share of the way to the loud parts is sound, and
/// at least by `LEAST` dB.
const SHARE: f32 = 0.4;
const LEAST: f32 = 6.0;
/// Shorter gaps lie within a word.
const WITHIN: Duration = Duration::from_millis(100);
/// Anything shorter is a click.
const SHORTEST: Duration = Duration::from_millis(60);
/// An end may come this long after its word has faded out.
const AFTER: Duration = Duration::from_millis(300);

/// What Whisper says of when a word is said, from the start of the recording.
pub(crate) struct Said {
    /// Its letters, to share time between words that have none of their own.
    pub(crate) letters: usize,
    /// Where its first part ends, which is where the word can be heard.
    pub(crate) first: Option<Duration>,
    /// Where the word ends.
    pub(crate) end: Option<Duration>,
    /// Where Whisper's ordinary times end it.
    pub(crate) guess: Duration,
}

/// When each word is said, in order and without overlap. `powers` are those of the
/// recording's sound, one for each `FINE` stretch.
pub(crate) fn times(words: &[Said], powers: &[f32]) -> Vec<Range<Duration>> {
    let sounds = sounds(powers);
    let mut ends: Vec<Option<Duration>> = words.iter().map(|word| word.end).collect();
    // An end that is not before the next one is no end of its own: where several words are
    // put at one moment, it is the last that ends there.
    let mut next = Duration::MAX;
    for end in ends.iter_mut().rev() {
        match *end {
            Some(at) if at < next && !at.is_zero() => next = at,
            _ => *end = None,
        }
    }
    // Nor is one that nothing is heard before.
    let mut before = Duration::ZERO;
    for end in &mut ends {
        if let Some(at) = *end {
            let from = before.max(at.saturating_sub(AFTER));
            match sounds.iter().any(|s| s.start < at && s.end > from) {
                true => before = at,
                false => *end = None,
            }
        }
    }

    let length = FINE * powers.len() as u32;
    let mut times = Vec::with_capacity(words.len());
    let mut from = Duration::ZERO;
    let mut first = 0;
    while first < words.len() {
        // The words up to the next one whose end is known.
        let known = (first..words.len()).find(|&i| ends[i].is_some());
        let last = known.unwrap_or(words.len() - 1);
        let to = match known {
            Some(i) => ends[i].unwrap_or(from),
            None => words[last].guess.max(from + AFTER).min(length.max(from)),
        };
        let heard = words[first].first.filter(|&at| at > from && at <= to);
        let start = onset(&sounds, from, heard.unwrap_or(to), to);
        let group = &words[first..=last];
        let all = group.iter().map(|word| word.letters).sum::<usize>().max(1) as u32;
        let share = to.saturating_sub(start);
        let mut letters = 0;
        for word in group {
            let begins = start + share * letters / all;
            letters += word.letters as u32;
            times.push(begins..start + share * letters / all);
        }
        from = to;
        first = last + 1;
    }
    times
}

/// Where the word that is heard at `at` begins, no earlier than `from` and no later than
/// `to`: where the sound it is part of starts.
fn onset(sounds: &[Range<Duration>], from: Duration, at: Duration, to: Duration) -> Duration {
    let around = (sounds.iter().rev()).find(|s| s.start <= at && s.end + AFTER > at);
    // Put in the quiet: the word is the next thing heard.
    let sound = around.or_else(|| sounds.iter().find(|s| s.start > at && s.start < to));
    sound.map_or(from, |s| s.start.max(from)).min(to)
}

/// The stretches of the recording in which something is heard above its quiet parts.
fn sounds(powers: &[f32]) -> Vec<Range<Duration>> {
    let levels: Vec<f32> = (powers.iter())
        .map(|power| 10.0 * (power + 1e-12).log10())
        .collect();
    let mut sorted = levels.clone();
    sorted.sort_by(f32::total_cmp);
    let at = |share: usize| {
        let index = sorted.len().saturating_sub(1) * share / 100;
        sorted.get(index).copied().unwrap_or(0.0)
    };
    let (quiet, loud) = (at(10), at(95));
    let above = quiet + ((loud - quiet) * SHARE).max(LEAST);
    let mut sounds: Vec<Range<Duration>> = Vec::new();
    for (index, _) in (levels.iter().enumerate()).filter(|(_, level)| **level >= above) {
        let start = FINE * index as u32;
        match sounds.last_mut() {
            Some(last) if start - last.end < WITHIN => last.end = start + FINE,
            _ => sounds.push(start..start + FINE),
        }
    }
    sounds.retain(|s| s.end - s.start >= SHORTEST);
    sounds
}
