//! The words Whisper heard, as the pieces that are each one text: at most two lines, of
//! about equal length, and no two closer than a text can be short.

use std::ops::Range;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

/// A gap this long between two words starts a new text.
const PAUSE: Duration = Duration::from_secs(1);

/// A text and when it is said.
pub(crate) type Piece = (String, Range<Duration>);

/// One word Whisper wrote down, with its times from the start of the source.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Word {
    pub(crate) words: String,
    pub(crate) from: Duration,
    pub(crate) to: Duration,
    /// Written to the word before without a space, as a part of a word that was cut.
    pub(crate) glued: bool,
}

/// The words of a stretch as the pieces that are each one text: `fits` says whether a piece
/// takes at most two lines. A pause starts a new one, and where a stretch needs several
/// they are about equally long.
pub(crate) fn divide(
    words: Vec<Word>,
    mut fits: impl FnMut(&str) -> bool,
) -> Vec<(String, Range<Duration>)> {
    let mut units = Vec::new();
    for word in words {
        if fits(&word.words) {
            units.push(word);
        } else {
            units.extend(letters(&word));
        }
    }
    let mut pieces = Vec::new();
    for run in units.chunk_by(|before, after| after.from.saturating_sub(before.to) < PAUSE) {
        let total: usize = run.iter().map(|word| word.words.chars().count() + 1).sum();
        let mut packed = pack(run, usize::MAX, &mut fits);
        if packed.len() > 1 {
            let count = packed.len();
            let mut limit = total.div_ceil(count);
            loop {
                packed = pack(run, limit, &mut fits);
                if packed.len() <= count {
                    break;
                }
                limit += 1;
            }
        }
        pieces.extend(packed);
    }
    pieces
}

/// Takes words into each piece while it fits and stays within `limit` characters.
fn pack(
    words: &[Word],
    limit: usize,
    fits: &mut impl FnMut(&str) -> bool,
) -> Vec<(String, Range<Duration>)> {
    let mut pieces: Vec<(String, Range<Duration>)> = Vec::new();
    for word in words {
        if let Some((text, said)) = pieces.last_mut() {
            let space = if word.glued { "" } else { " " };
            let longer = format!("{text}{space}{}", word.words);
            if longer.chars().count() <= limit && fits(&longer) {
                *text = longer;
                said.end = said.end.max(word.to);
                continue;
            }
        }
        pieces.push((word.words.clone(), word.from..word.to));
    }
    pieces
}

/// A word too long for one text, as its letters, each with its share of the word's time.
/// So are the sentences of languages that write no spaces.
fn letters(word: &Word) -> Vec<Word> {
    let letters: Vec<&str> = word.words.graphemes(true).collect();
    let share = word.to.saturating_sub(word.from) / letters.len().max(1) as u32;
    (letters.iter().zip(0..))
        .map(|(letter, index)| Word {
            words: (*letter).to_owned(),
            from: word.from + share * index,
            to: word.from + share * (index + 1),
            glued: index > 0 || word.glued,
        })
        .collect()
}

/// Puts a piece that starts too soon after the one before into that one, where both still
/// fit one text: the first would be on screen at the same time, as no text is shorter than
/// `shortest`, here as a time of the source.
pub(crate) fn join_close(
    pieces: impl IntoIterator<Item = Piece>,
    shortest: Duration,
    mut fits: impl FnMut(&str) -> bool,
) -> Vec<Piece> {
    let mut joined: Vec<Piece> = Vec::new();
    for (words, said) in pieces {
        if let Some((before, until)) = joined.last_mut()
            && said.start.saturating_sub(until.start) < shortest
        {
            let both = format!("{before} {words}");
            if fits(&both) {
                *before = both;
                until.end = until.end.max(said.end);
                continue;
            }
        }
        joined.push((words, said));
    }
    joined
}
