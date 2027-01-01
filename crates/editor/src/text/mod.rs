//! Words drawn as a transparent picture that the renderer lays over another one. Title
//! cards and texts over the picture use it.
//!
//! Only the fonts in `fonts/` are used, never one of the system, and they are rasterised in
//! Rust, so a film looks the same everywhere. All sizes are relative to the film's picture.

use crate::render::Size;

use cosmic_text::{
    Attrs, Buffer, Family, Font, FontSystem, LayoutRun, Metrics, Shaping, SwashCache, SwashContent,
    Weight, Wrap, fontdb,
};
pub use font::TextFont;
pub use sample::{FontSample, FontSamples};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

mod font;
mod sample;

/// How a text looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    /// White words in the middle.
    #[default]
    Plain,
    /// White words on a dark box in the middle.
    Box,
    /// A white box with dark words at the lower left, as news programmes name a speaker.
    LowerThird,
    /// Large white words in the middle.
    Big,
}

impl TextStyle {
    pub const ALL: [TextStyle; 4] = [
        TextStyle::Plain,
        TextStyle::Box,
        TextStyle::LowerThird,
        TextStyle::Big,
    ];
}

/// Colours chosen instead of the style's, each red, green, blue. A text or title card
/// without them looks as its style does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Colours {
    /// Of the words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<[u8; 3]>,
    /// Of the box behind the words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
}

/// What was chosen to lie behind the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    /// Nothing: the words cast a shadow.
    Without,
    /// An opaque box of this colour.
    Colour([u8; 3]),
}

impl TextStyle {
    /// The colour of the words and of the box behind them, if the style has one. The box
    /// of `Box` also lets the picture through.
    pub fn own_colours(self) -> ([u8; 3], Option<[u8; 3]>) {
        let look = look(self);
        (look.colour, look.box_behind.map(|[r, g, b, _]| [r, g, b]))
    }
}

/// What is to be drawn.
pub(crate) struct Setting<'a> {
    pub words: &'a str,
    pub style: TextStyle,
    /// Where the middle lies, as fractions of the picture; `None` for the style's place.
    pub position: Option<[f32; 2]>,
    /// The size as a multiple of the style's.
    pub scale: f32,
    pub colours: Colours,
    pub font: TextFont,
    /// How many characters, as people see them, are written so far; `None` for all. The
    /// words lie where they will, and a box behind them is there whole.
    pub typed: Option<usize>,
}

struct Arranged {
    look: Look,
    font_size: f32,
    buffer: Buffer,
    padding: [f32; 2],
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

/// A transparent picture to be laid over the film's picture.
pub(crate) struct TextLayer {
    /// Where its top left corner lies, in pixels of the film's picture.
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) size: Size,
    /// Rows from top to bottom; red, green, blue, alpha, the colours multiplied by alpha.
    pub(crate) rgba: Vec<u8>,
}

/// How many characters, as people see them, a text has to be written with.
pub(crate) fn characters(words: &str) -> usize {
    words
        .trim_end()
        .split(['\r', '\n'])
        .map(|line| plain(line).graphemes(true).count())
        .sum()
}

/// The words as they are laid out.
fn plain(words: &str) -> String {
    words.replace("\r\n", "\n").replace('\t', "    ")
}

/// What a style means. Lengths marked "em" are multiples of the font size.
struct Look {
    /// The font size as a fraction of the picture's shorter side.
    size: f32,
    /// em
    line_height: f32,
    /// The widest a line may be, as a fraction of the picture's width.
    width: f32,
    colour: [u8; 3],
    /// Colour and opacity of the box behind the words; without one they cast a shadow.
    box_behind: Option<[u8; 4]>,
    /// The box around the words, sideways and up and down. em
    padding: [f32; 2],
    place: Place,
}

/// The box around words that are given one although their style has none. em
const PADDING: [f32; 2] = [0.6, 0.3];

impl Look {
    fn coloured(mut self, colours: Colours) -> Look {
        self.colour = colours.text.unwrap_or(self.colour);
        match colours.background {
            Some(Background::Without) => self.box_behind = None,
            Some(Background::Colour([r, g, b])) => {
                self.box_behind = Some([r, g, b, 255]);
                if self.padding == [0.0, 0.0] {
                    self.padding = PADDING;
                }
            }
            None => {}
        }
        self
    }
}

enum Place {
    /// In the middle of the picture, lines centred.
    Middle,
    /// Fractions of the picture to the left and below, lines aligned left.
    LowerLeft { left: f32, below: f32 },
}

const WHITE: [u8; 3] = [255, 255, 255];
/// The tallest a text may be, as a fraction of the picture's height. A longer one is drawn
/// smaller, so that it is always shown completely.
const HEIGHT: f32 = 0.86;

fn look(style: TextStyle) -> Look {
    let middle = Look {
        size: 0.07,
        line_height: 1.3,
        width: 0.84,
        colour: WHITE,
        box_behind: None,
        padding: [0.0, 0.0],
        place: Place::Middle,
    };
    match style {
        TextStyle::Plain => middle,
        TextStyle::Big => Look {
            size: 0.13,
            line_height: 1.2,
            ..middle
        },
        TextStyle::Box => Look {
            size: 0.06,
            width: 0.8,
            box_behind: Some([0, 0, 0, 170]),
            padding: PADDING,
            ..middle
        },
        TextStyle::LowerThird => Look {
            size: 0.055,
            width: 0.7,
            colour: [0x18, 0x22, 0x26],
            box_behind: Some([255, 255, 255, 255]),
            padding: PADDING,
            place: Place::LowerLeft {
                left: 0.06,
                below: 0.08,
            },
            ..middle
        },
    }
}

/// The fonts of `TextFont::Neutral`, see `fonts/OFL.txt`. Armenian and Georgian letters are
/// in files of their own and are found there. Every other font has these behind it, for
/// the letters it does not have.
const NEUTRAL: [&[u8]; 3] = [
    include_bytes!("../../fonts/NotoSans-SemiBold.ttf"),
    include_bytes!("../../fonts/NotoSansArmenian-SemiBold.ttf"),
    include_bytes!("../../fonts/NotoSansGeorgian-SemiBold.ttf"),
];

/// What one font is set with. Each has its own, so that no letter is looked for in another
/// chosen font.
struct Faces {
    fonts: FontSystem,
    /// The chosen font; `None` for the neutral one, which the others make up for.
    chosen: Option<Arc<Font>>,
    glyphs: SwashCache,
}

impl Faces {
    fn new(font: TextFont) -> Faces {
        let mut database = fontdb::Database::new();
        let face = font.face();
        for file in NEUTRAL.into_iter().chain(face.file) {
            database.load_font_source(fontdb::Source::Binary(Arc::new(file)));
        }
        // A fixed language: the system's would choose other shapes for some letters.
        let mut fonts = FontSystem::new_with_locale_and_db("en-US".into(), database);
        let chosen = face.file.and_then(|_| {
            let id = fonts
                .db()
                .faces()
                .find(|info| info.families.iter().any(|(name, _)| name == face.family))?
                .id;
            fonts.get_font(id, Weight(face.weight))
        });
        Faces {
            fonts,
            chosen,
            glyphs: SwashCache::new(),
        }
    }

    /// Whether the chosen font has a shape for a letter as a whole. One it would put
    /// together from the letter and separate accents comes out with them out of place.
    fn has_whole(&self, letter: &str) -> bool {
        let Some(chosen) = &self.chosen else {
            return true;
        };
        let mut characters = letter.chars();
        match (characters.next(), characters.next()) {
            (Some(only), None) => {
                only.is_whitespace() || chosen.as_swash().charmap().map(only) != 0
            }
            // Line breaks and the like are not letters.
            _ => letter.chars().all(char::is_whitespace),
        }
    }

    /// Adds how much the letters of a line cover, its left end on the baseline at `origin`.
    /// Of a line that is being written only its first `written` characters, as people see
    /// them, are added.
    fn ink(
        &mut self,
        run: &LayoutRun<'_>,
        origin: (f32, f32),
        cover: &mut Cover,
        written: Option<usize>,
    ) {
        let starts: Vec<usize> = run.text.grapheme_indices(true).map(|(at, _)| at).collect();
        // The character a byte of the paragraph belongs to.
        let character = |byte| starts.partition_point(|&start| start <= byte).max(1) - 1;
        for glyph in run.glyphs {
            let mut columns = i32::MIN..i32::MAX;
            if let Some(written) = written {
                // A ligature is several characters in one shape, each with its share.
                let first = character(glyph.start);
                let count = character(glyph.end - 1) + 1 - first;
                let shown = written.saturating_sub(first);
                if shown == 0 {
                    continue;
                }
                if shown < count {
                    let share = glyph.w * shown as f32 / count as f32;
                    if glyph.level.is_rtl() {
                        columns.start = (origin.0 + glyph.x + glyph.w - share).round() as i32;
                    } else {
                        columns.end = (origin.0 + glyph.x + share).round() as i32;
                    }
                }
            }
            let placed = glyph.physical(origin, 1.0);
            let Some(image) = self.glyphs.get_image(&mut self.fonts, placed.cache_key) else {
                continue;
            };
            // The fonts shipped have no coloured glyphs.
            if image.content != SwashContent::Mask {
                continue;
            }
            cover.add(
                &image.data,
                image.placement.width,
                placed.x + image.placement.left,
                placed.y - image.placement.top,
                columns,
            );
        }
    }
}

#[derive(Default)]
pub(crate) struct Typesetter {
    /// Made when a font is first used.
    faces: HashMap<TextFont, Faces>,
}

impl Typesetter {
    pub(crate) fn new() -> Typesetter {
        Typesetter::default()
    }

    fn faces(&mut self, font: TextFont) -> &mut Faces {
        self.faces.entry(font).or_insert_with(|| Faces::new(font))
    }

    /// Where on a picture of the size `film` the words or their box lie.
    fn arrange(&mut self, setting: &Setting<'_>, film: Size) -> Option<Arranged> {
        if setting.words.trim().is_empty() {
            return None;
        }
        let words = plain(setting.words);
        let look = look(setting.style).coloured(setting.colours);
        let (film_width, film_height) = (film.width as f32, film.height as f32);
        let size = look.size * setting.font.face().size;
        let mut font_size = size * setting.scale * film_width.min(film_height);
        let (buffer, block, padding) = loop {
            let padding = look.padding.map(|em| (em * font_size).round());
            let widest = (look.width * film_width - 2.0 * padding[0]).max(1.0);
            let buffer = self.lay_out(setting.font, &words, font_size, look.line_height, widest);
            let mut block = [0.0_f32, 0.0];
            for run in buffer.layout_runs() {
                block[0] = block[0].max(run.line_w);
                block[1] = block[1].max(run.line_top + run.line_height);
            }
            let height = block[1] + 2.0 * padding[1];
            if height <= HEIGHT * film_height || font_size <= 1.0 {
                break (buffer, block, padding);
            }
            font_size = (font_size * 0.92).max(1.0);
        };

        // The box, or the words alone, in pixels of the film.
        let width = (block[0] + 2.0 * padding[0]).ceil();
        let height = (block[1] + 2.0 * padding[1]).ceil();
        let (left, top) = match look.place {
            _ if setting.position.is_some() => {
                let [x, y] = setting.position.unwrap_or_default();
                (
                    (x * film_width - width / 2.0).round(),
                    (y * film_height - height / 2.0).round(),
                )
            }
            Place::Middle => (
                ((film_width - width) / 2.0).round(),
                ((film_height - height) / 2.0).round(),
            ),
            Place::LowerLeft { left, below } => (
                (left * film_width).round(),
                ((1.0 - below) * film_height - height).round(),
            ),
        };
        // Wherever it was put, and whatever shape the film has, it stays in the picture.
        let left = left.clamp(0.0, (film_width - width).max(0.0));
        let top = top.clamp(0.0, (film_height - height).max(0.0));
        Some(Arranged {
            look,
            font_size,
            buffer,
            padding,
            left,
            top,
            width,
            height,
        })
    }

    /// The rectangle the words or their box take up: left, top, width and height as
    /// fractions of the picture. `None` if there is nothing to see.
    pub(crate) fn area(&mut self, setting: &Setting<'_>, film: Size) -> Option<[f32; 4]> {
        let arranged = self.arrange(setting, film)?;
        let (w, h) = (film.width as f32, film.height as f32);
        Some([
            arranged.left / w,
            arranged.top / h,
            arranged.width / w,
            arranged.height / h,
        ])
    }

    /// How many lines the words take on a picture of the size `film`.
    pub(crate) fn lines(&mut self, setting: &Setting<'_>, film: Size) -> usize {
        let arranged = self.arrange(setting, film);
        arranged.map_or(0, |arranged| arranged.buffer.layout_runs().count())
    }

    /// The layer showing words on a picture of the size `film`. `None` if there is nothing
    /// to see.
    pub(crate) fn draw(&mut self, setting: &Setting<'_>, film: Size) -> Option<TextLayer> {
        let Arranged {
            look,
            font_size,
            buffer,
            padding,
            left,
            top,
            width,
            height,
        } = self.arrange(setting, film)?;
        let faces = self.faces(setting.font);
        // Room around it for the shadow and for letters that reach out of their line.
        let margin = (0.3 * font_size).ceil();
        let size = Size {
            width: (width + 2.0 * margin) as u32,
            height: (height + 2.0 * margin) as u32,
        };

        let mut words_cover = Cover::new(size);
        // How many characters the paragraphs before each one have.
        let mut before = vec![0];
        for line in &buffer.lines {
            let characters = line.text().graphemes(true).count();
            before.push(before[before.len() - 1] + characters);
        }
        for run in buffer.layout_runs() {
            let aligned = match look.place {
                Place::Middle => (width - run.line_w) / 2.0,
                Place::LowerLeft { .. } => padding[0],
            };
            let origin = (margin + aligned, margin + padding[1] + run.line_y);
            let written = setting
                .typed
                .map(|typed| typed.saturating_sub(before[run.line_i]));
            faces.ink(&run, origin, &mut words_cover, written);
        }

        let behind = match look.box_behind {
            Some([r, g, b, a]) => {
                let mut cover = Cover::new(size);
                cover.fill(margin as u32, margin as u32, width as u32, height as u32);
                (cover, [r, g, b], f32::from(a) / 255.0)
            }
            None => {
                let reach = (0.06 * font_size).round() as i32;
                let mut shadow = Cover::new(size);
                let all = i32::MIN..i32::MAX;
                shadow.add(&words_cover.alpha, size.width, 0, reach / 2, all);
                shadow.blur(reach as usize);
                (shadow, [0, 0, 0], 0.75)
            }
        };
        let rgba = blend((&words_cover, look.colour), behind);
        Some(TextLayer {
            left: (left - margin) as i32,
            top: (top - margin) as i32,
            size,
            rgba,
        })
    }

    fn lay_out(
        &mut self,
        font: TextFont,
        words: &str,
        size: f32,
        line_height: f32,
        width: f32,
    ) -> Buffer {
        let mut buffer = Buffer::new_empty(Metrics::new(size, (line_height * size).round()));
        // A word longer than a line is broken.
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_size(Some(width), None);
        // Letters spelled in pieces, as macOS writes them, are put together first, so that
        // a text looks the same however it was typed.
        let words: String = words.nfc().collect();
        let face = font.face();
        let attributes = Attrs::new()
            .family(Family::Name(face.family))
            .weight(Weight(face.weight));
        // The neutral font is also set at its usual size where another one is larger.
        let neutral = TextFont::Neutral.face();
        let usual = Attrs::new()
            .family(Family::Name(neutral.family))
            .weight(Weight(neutral.weight))
            .metrics(Metrics::new(size / face.size, (line_height * size).round()));
        let faces = self.faces(font);
        let mut lacked = false;
        let spans: Vec<(&str, Attrs<'_>)> = words
            .graphemes(true)
            .map(|letter| {
                if faces.has_whole(letter) {
                    (letter, attributes.clone())
                } else {
                    lacked = true;
                    (letter, usual.clone())
                }
            })
            .collect();
        if lacked {
            buffer.set_rich_text(spans, &attributes, Shaping::Advanced, None);
        } else {
            buffer.set_text(&words, &attributes, Shaping::Advanced, None);
        }
        buffer.shape_until_scroll(&mut faces.fonts, false);
        buffer
    }
}

/// How much of each pixel something covers.
struct Cover {
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

impl Cover {
    fn new(size: Size) -> Cover {
        let (width, height) = (size.width as usize, size.height as usize);
        Cover {
            width,
            height,
            alpha: vec![0; width * height],
        }
    }

    /// Lays another cover of `width` over this one, its corner at `left`, `top`, as far as
    /// it lies in `columns` of this one.
    fn add(&mut self, other: &[u8], width: u32, left: i32, top: i32, columns: Range<i32>) {
        for (row, line) in other.chunks(width.max(1) as usize).enumerate() {
            let y = top + row as i32;
            if y < 0 || y as usize >= self.height {
                continue;
            }
            for (column, &value) in line.iter().enumerate() {
                let x = left + column as i32;
                if x >= 0 && (x as usize) < self.width && columns.contains(&x) {
                    let under = &mut self.alpha[y as usize * self.width + x as usize];
                    let gap = u32::from(255 - value) * u32::from(255 - *under);
                    *under = 255 - ((gap + 127) / 255) as u8;
                }
            }
        }
    }

    fn fill(&mut self, left: u32, top: u32, width: u32, height: u32) {
        let right = (left + width) as usize;
        for y in top..top + height {
            let start = y as usize * self.width;
            self.alpha[start + left as usize..start + right].fill(255);
        }
    }

    /// Softens the edges: twice a mean over `reach` pixels to each side.
    fn blur(&mut self, reach: usize) {
        if reach == 0 {
            return;
        }
        for _ in 0..2 {
            self.alpha = smear(&self.alpha, self.width, self.height, reach);
            self.alpha = smear(&self.alpha, self.height, self.width, reach);
        }
    }
}

/// The mean along each row of `width`, written as columns, so that a second call smooths the
/// other direction and turns the picture back.
fn smear(alpha: &[u8], width: usize, height: usize, reach: usize) -> Vec<u8> {
    let mut turned = vec![0; alpha.len()];
    let count = (2 * reach + 1) as u32;
    for (y, line) in alpha.chunks_exact(width).enumerate() {
        let at = |x: usize| line.get(x).map_or(0, |&value| u32::from(value));
        let mut sum: u32 = (0..=reach).map(at).sum();
        for x in 0..width {
            turned[x * height + y] = (sum / count) as u8;
            sum += at(x + reach + 1);
            sum -= x.checked_sub(reach).map_or(0, at);
        }
    }
    turned
}

/// The words over what is behind them, as one layer.
fn blend(
    (words, colour): (&Cover, [u8; 3]),
    (behind, behind_colour, behind_opacity): (Cover, [u8; 3], f32),
) -> Vec<u8> {
    words
        .alpha
        .iter()
        .zip(&behind.alpha)
        .flat_map(|(&word, &back)| {
            let front = f32::from(word) / 255.0;
            let back = f32::from(back) / 255.0 * behind_opacity * (1.0 - front);
            let mix = |channel: usize| {
                (f32::from(colour[channel]) * front + f32::from(behind_colour[channel]) * back)
                    .round() as u8
            };
            [
                mix(0),
                mix(1),
                mix(2),
                ((front + back) * 255.0).round() as u8,
            ]
        })
        .collect()
}
