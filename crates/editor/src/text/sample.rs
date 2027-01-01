//! Words set in a font, apart from any film, so that the window can show what a font looks
//! like with the same files the film is drawn with.

use super::{Cover, TextFont, Typesetter};
use crate::render::Size;

/// One line of words as coverage: which part of each pixel the letters fill, rows from top
/// to bottom. Whoever shows it chooses the colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontSample {
    pub width: u32,
    pub height: u32,
    pub cover: Vec<u8>,
}

#[derive(Default)]
pub struct FontSamples(Typesetter);

impl FontSamples {
    pub fn new() -> FontSamples {
        FontSamples::default()
    }

    /// `words` in `font`, on a line `height` pixels tall. `None` if there is nothing to set.
    pub fn sample(&mut self, font: TextFont, words: &str, height: u32) -> Option<FontSample> {
        const LINE: f32 = 1.3;
        if words.trim().is_empty() || height == 0 {
            return None;
        }
        let size = height as f32 / LINE * font.face().size;
        let line = height as f32 / size;
        let buffer = self.0.lay_out(font, words, size, line, f32::MAX);
        let run = buffer.layout_runs().next()?;
        // Handwriting reaches past where its line starts and ends.
        let margin = (height / 8) as f32;
        let size = Size {
            width: (run.line_w + 2.0 * margin).ceil() as u32,
            height,
        };
        let mut cover = Cover::new(size);
        self.0
            .faces(font)
            .ink(&run, (margin, run.line_y), &mut cover, None);
        Some(FontSample {
            width: size.width,
            height,
            cover: cover.alpha,
        })
    }
}
