//! Reference pictures of upright and square films, with several features at once: a shown
//! part, a movement, colours, fonts and an animation.

mod common;

use common::{added, assert_matches_reference, ms};
use editor::{
    Animation, AspectRatio, Background, Colours, Edit, Editor, Movement, ShownPart, Text, TextFont,
    TextStyle, TitleCard,
};

/// Squares of different colours with a white ring in the middle, so that the part shown of
/// it can be told.
fn tiles(x: u32, y: u32) -> [u8; 3] {
    let from_middle = (x as f64 - 800.0).hypot(y as f64 - 450.0);
    if (220.0..260.0).contains(&from_middle) {
        return [255, 255, 255];
    }
    let (column, row) = (x / 200, y / 180);
    [
        40 + 25 * column as u8,
        60 + 35 * row as u8,
        if (column + row) % 2 == 0 { 180 } else { 60 },
    ]
}

fn coloured(words: &str, font: TextFont, animation: Animation) -> Text {
    Text {
        words: words.into(),
        style: TextStyle::Box,
        colours: Colours {
            text: Some([255, 210, 74]),
            background: Some(Background::Colour([138, 58, 45])),
        },
        font,
        animation,
        position: Some([0.5, 0.75]),
        ..Text::default()
    }
}

/// A film of one photo of which a part is shown.
fn part_of_a_photo(test: &str, ratio: AspectRatio) -> (Editor, editor::ClipId) {
    let file = common::folder(test).join("tiles.png");
    common::photo(&file, (1600, 900), tiles);
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(file));
    let part = ShownPart::new([0.25, 0.1, 0.6, 0.8]);
    editor.apply(Edit::SetShownPart { clip, part }).unwrap();
    editor.apply(Edit::SetAspectRatio(ratio)).unwrap();
    (editor, clip)
}

#[test]
fn a_shown_part_in_an_upright_film() {
    let (mut editor, _) = part_of_a_photo("shape_part_tall", AspectRatio::Tall);

    let size = AspectRatio::Tall.size(360);
    let shown = editor.picture_at(ms(0), size).unwrap();

    assert_matches_reference(&shown, "part_tall");
}

#[test]
fn a_square_film_with_a_moving_part_and_a_rising_text() {
    let (mut editor, clip) = part_of_a_photo("shape_square", AspectRatio::Square);
    let movement = Some(Movement::ZoomIn);
    editor.apply(Edit::SetMovement { clip, movement }).unwrap();
    let text = coloured("Am See", TextFont::Handwriting, Animation::Rise);
    editor.apply(Edit::AddText { at: ms(0), text }).unwrap();

    let size = AspectRatio::Square.size(360);
    let shown = editor.picture_at(ms(2800), size).unwrap();

    assert_matches_reference(&shown, "square_part_moving_text");
}

#[test]
fn a_square_title_card_with_colours_a_font_and_an_animation() {
    let mut editor = Editor::new().unwrap();
    let card = TitleCard {
        text: "Das Ende\nbis bald".into(),
        style: TextStyle::Box,
        background: [31, 92, 99],
        colours: Colours {
            text: Some([255, 210, 74]),
            background: Some(Background::Colour([138, 58, 45])),
        },
        font: TextFont::Typewriter,
        animation: Animation::Typewriter,
    };
    let playhead = ms(0);
    added(&mut editor, Edit::InsertTitleCard { playhead, card });
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Square))
        .unwrap();

    let size = AspectRatio::Square.size(360);
    let shown = editor.picture_at(ms(700), size).unwrap();

    assert_matches_reference(&shown, "square_title_card");
}
