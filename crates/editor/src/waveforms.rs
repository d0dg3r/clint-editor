//! How loud a sound is over its length, to be drawn in its lane. Made apart from the editor,
//! like the thumbnails, because a whole file has to be read for it.

use crate::media::audio::{Audio, CHANNELS, SAMPLE_RATE};
use std::path::Path;

/// Values of a waveform for each second of the source.
pub const PEAKS_PER_SECOND: u32 = 100;
/// The longest sound drawn: a day. A damaged file may say any length.
const LONGEST: usize = 24 * 3600 * PEAKS_PER_SECOND as usize;

/// The loudest sample of each stretch of a source, from its start, between 0 and 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Waveform {
    pub peaks: Vec<f32>,
}

#[derive(Debug, Default)]
pub struct Waveforms {}

impl Waveforms {
    /// `None` if the file has no sound that can be read.
    pub fn of(&mut self, source: &Path) -> Option<Waveform> {
        let mut audio = Audio::open(source)?;
        let length = audio.length()?;
        let stretch = (SAMPLE_RATE / PEAKS_PER_SECOND) as usize;
        let count = (length.as_secs_f64() * f64::from(PEAKS_PER_SECOND)).ceil() as usize;
        let count = count.min(LONGEST);
        // Grows with what is really there, not with what the file says.
        let mut peaks = Vec::new();
        // A second at a time.
        let mut samples = vec![0.0; SAMPLE_RATE as usize * CHANNELS];
        let mut position = 0;
        while peaks.len() < count && !audio.is_over(position) {
            samples.fill(0.0);
            audio.add(position, &mut samples);
            position += i64::from(SAMPLE_RATE);
            let loudest = |part: &[f32]| part.iter().fold(0.0, |a, s| s.abs().max(a)).min(1.0);
            peaks.extend(samples.chunks(stretch * CHANNELS).map(loudest));
        }
        if audio.failed() {
            return None;
        }
        peaks.truncate(count);
        Some(Waveform { peaks })
    }
}
