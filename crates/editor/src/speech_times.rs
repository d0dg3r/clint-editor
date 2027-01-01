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
/// A word does not go on over a quiet this long.
const PAUSE: Duration = Duration::from_millis(1000);
/// Right ends hardly ever lie further outside their segment than this; where Whisper puts
/// one in a pause, it often does.
const PAST: Duration = Duration::from_millis(500);
/// The mean square below which a stretch is digital silence.
const SILENT: f32 = 1e-9;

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
    /// The segment it is written in, as Whisper's ordinary times have it.
    pub(crate) segment: Range<Duration>,
}

/// When each word is said, in order and without overlap. `powers` are those of the
/// recording's sound, one for each `FINE` stretch.
pub(crate) fn times(words: &[Said], powers: &[f32]) -> Vec<Range<Duration>> {
    let sounds = sounds(powers);
    let mut ends: Vec<Option<Duration>> = (words.iter())
        .map(|word| {
            let within = word.segment.start.saturating_sub(PAST)..=word.segment.end + PAST;
            word.end.filter(|end| within.contains(end))
        })
        .collect();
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
        // The words up to the next one whose end is known, of the same segment: time is
        // never shared with the words of another.
        let segment = &words[first].segment;
        let of_it = (words[first..].iter())
            .take_while(|word| word.segment == *segment)
            .count();
        let known = (first..first + of_it).find(|&i| ends[i].is_some());
        let last = known.unwrap_or(first + of_it - 1);
        let limit = segment.end.max(from + AFTER).min(length.max(from));
        let to = known.and_then(|i| ends[i]);
        let heard = (words[first].first).filter(|&at| at > from && at <= to.unwrap_or(limit));
        let (start, to) = match to {
            Some(to) => (onset(&sounds, from, heard.unwrap_or(to), to), to),
            // No end: the words go on as long as what is heard does.
            None => {
                let mut start = onset(&sounds, from, heard.unwrap_or(from), limit);
                // At the start of a segment, what is only just fading out there still
                // belongs to the segment before.
                let opens = first == 0 || words[first - 1].segment != *segment;
                let fading = stops(&sounds, start).is_some_and(|stops| stops <= from + AFTER);
                if heard.is_none() && opens && fading {
                    let next = sounds.iter().find(|s| s.end > from + AFTER);
                    start = next.map_or(start, |s| s.start.max(from).min(limit));
                }
                let stops = stops(&sounds, start).unwrap_or(words[last].guess);
                (
                    start,
                    stops.min(limit).max(start + AFTER).min(length.max(start)),
                )
            }
        };
        share(&words[first..=last], &runs(&sounds, start..to), &mut times);
        from = to;
        first = last + 1;
    }
    times
}

/// Where what is heard from `start` on stops for a pause.
fn stops(sounds: &[Range<Duration>], start: Duration) -> Option<Duration> {
    let mut sounds = sounds.iter().skip_while(|s| s.end <= start);
    let mut end = sounds.next()?.end;
    for sound in sounds {
        if sound.start - end >= PAUSE {
            break;
        }
        end = sound.end;
    }
    Some(end)
}

/// `stretch` without the pauses in it.
fn runs(sounds: &[Range<Duration>], stretch: Range<Duration>) -> Vec<Range<Duration>> {
    let mut runs = vec![stretch.clone()];
    let mut heard = stretch.start;
    for sound in sounds.iter().filter(|s| s.end > stretch.start) {
        if sound.start >= stretch.end {
            break;
        }
        if sound.start.saturating_sub(heard) >= PAUSE && heard > stretch.start {
            let last = runs.len() - 1;
            runs[last].end = heard;
            runs.push(sound.start..stretch.end);
        }
        heard = sound.end;
    }
    runs
}

/// Shares the time of `runs` between `words` by their letters, each word within one run.
fn share(words: &[Said], runs: &[Range<Duration>], times: &mut Vec<Range<Duration>>) {
    let all = words.iter().map(|word| word.letters).sum::<usize>().max(1) as u32;
    let total: Duration = runs
        .iter()
        .map(|run| run.end.saturating_sub(run.start))
        .sum();
    let mut letters = 0;
    for word in words {
        let from = total * letters / all;
        letters += word.letters as u32;
        let to = total * letters / all;
        // The run in which the middle of the word falls.
        let mut before = Duration::ZERO;
        let run = (runs.iter())
            .find(|run| {
                let after = before + run.end.saturating_sub(run.start);
                let within = (from + to) / 2 <= after;
                if !within {
                    before = after;
                }
                within
            })
            .unwrap_or(&runs[runs.len() - 1]);
        let start = run.start + from.saturating_sub(before);
        let end = run.start + to.saturating_sub(before);
        times.push(start.min(run.end)..end.min(run.end));
    }
}

/// Where the word that is heard at `at` begins, no earlier than `from` and no later than
/// `to`: where the sound it is part of starts.
fn onset(sounds: &[Range<Duration>], from: Duration, at: Duration, to: Duration) -> Duration {
    let around = (sounds.iter().rev()).find(|s| s.start <= at && s.end + AFTER > at);
    // Put in the quiet: the word is the next thing heard.
    let sound = around.or_else(|| sounds.iter().find(|s| s.start > at && s.start < to));
    sound.map_or(from, |s| s.start.max(from)).min(to)
}

/// The `powers` from quiet to loud, digital silence aside, as it would pass for the quiet
/// of a recording.
pub(crate) fn audible(powers: &[f32]) -> Vec<f32> {
    let mut audible: Vec<f32> = (powers.iter().copied())
        .filter(|&power| power > SILENT)
        .collect();
    audible.sort_by(f32::total_cmp);
    audible
}

/// The stretches of the recording in which something is heard above its quiet parts.
fn sounds(powers: &[f32]) -> Vec<Range<Duration>> {
    let levels: Vec<f32> = (powers.iter())
        .map(|power| 10.0 * (power + 1e-12).log10())
        .collect();
    let sorted: Vec<f32> = (audible(powers).iter())
        .map(|power| 10.0 * (power + 1e-12).log10())
        .collect();
    let at = |share: usize| {
        let index = sorted.len().saturating_sub(1) * share / 100;
        sorted.get(index).copied().unwrap_or(0.0)
    };
    let (quiet, loud) = (at(10), at(95));
    let above = quiet + ((loud - quiet) * SHARE).max(LEAST);
    let mut sounds: Vec<Range<Duration>> = Vec::new();
    let heard = (levels.iter().zip(powers).enumerate())
        .filter(|(_, (level, power))| **power > SILENT && **level >= above);
    for (index, _) in heard {
        let start = FINE * index as u32;
        match sounds.last_mut() {
            Some(last) if start - last.end < WITHIN => last.end = start + FINE,
            _ => sounds.push(start..start + FINE),
        }
    }
    sounds.retain(|s| s.end - s.start >= SHORTEST);
    sounds
}
