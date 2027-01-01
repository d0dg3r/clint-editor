//! Texts that rise, pop or are typed. What an animation shows is a matter of film time
//! alone.

mod common;

use common::{assert_matches_reference, colour_at, ms};
use editor::{
    Animation, AspectRatio, Background, Colours, Edit, Editor, Film, FrameRate, Item, Picture,
    Preset, Size, Text, TextFont, TextId, TextStyle, TitleCard,
};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};
const TALL: Size = Size {
    width: 360,
    height: 640,
};
const TEAL: [u8; 3] = [0x1f, 0x5c, 0x63];

/// A film of one teal card of ten seconds with `text` on it from the start.
fn film(text: Text) -> (Editor, TextId) {
    let mut editor = Editor::new().unwrap();
    let card = TitleCard {
        text: String::new(),
        background: TEAL,
        ..TitleCard::default()
    };
    let edit = Edit::InsertTitleCard {
        playhead: ms(0),
        card,
    };
    let Some(Item::Clip(clip)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    let length = ms(10_000);
    editor.apply(Edit::SetLength { clip, length }).unwrap();
    let edit = Edit::AddText { at: ms(0), text };
    let Some(Item::Text(id)) = editor.apply(edit).unwrap() else {
        panic!("no text was added");
    };
    (editor, id)
}

fn text(words: &str, animation: Animation) -> Text {
    Text {
        words: words.into(),
        animation,
        length: ms(4000),
        ..Text::default()
    }
}

fn at(editor: &mut Editor, time: u64, size: Size) -> Picture {
    editor.picture_at(ms(time), size).unwrap()
}

/// Left, top, right, bottom of everything that is not background; `None` if all is.
fn drawn(picture: &Picture) -> Option<[u32; 4]> {
    let mut bounds = [u32::MAX, u32::MAX, 0, 0];
    for y in 0..picture.size.height {
        for x in 0..picture.size.width {
            let colour = colour_at(picture, x, y);
            if colour.iter().zip(TEAL).any(|(f, b)| f.abs_diff(b) > 30) {
                bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x),
                    bounds[3].max(y),
                ];
            }
        }
    }
    (bounds[0] <= bounds[2]).then_some(bounds)
}

/// The text as it is without an animation.
fn still(words: &str, size: Size) -> Picture {
    let (mut editor, _) = film(text(words, Animation::None));
    at(&mut editor, 2000, size)
}

#[test]
fn a_text_rises_into_its_place_and_sinks_away_again() {
    let (mut editor, _) = film(text("Summer", Animation::Rise));
    let settled = still("Summer", PREVIEW);
    let place = drawn(&settled).unwrap();

    let coming = drawn(&at(&mut editor, 200, PREVIEW)).unwrap();
    let going = drawn(&at(&mut editor, 3800, PREVIEW)).unwrap();

    assert!(coming[1] > place[1] + 3, "{coming:?} {place:?}");
    assert!(coming[0].abs_diff(place[0]) <= 2);
    // As far from the end as from the start, it is at the same height.
    assert!(going[1].abs_diff(coming[1]) <= 1, "{going:?} {coming:?}");
    assert!(at(&mut editor, 2000, PREVIEW).bgra == settled.bgra);
}

#[test]
fn a_text_pops_to_its_size_and_shrinks_away_again() {
    let (mut editor, _) = film(text("Summer", Animation::Pop));
    let settled = still("Summer", PREVIEW);
    let place = drawn(&settled).unwrap();
    let width = |b: [u32; 4]| b[2] - b[0];
    let middle = |b: [u32; 4]| (b[0] + b[2]) / 2;

    let coming = drawn(&at(&mut editor, 100, PREVIEW)).unwrap();
    let going = drawn(&at(&mut editor, 3900, PREVIEW)).unwrap();

    assert!(
        width(coming) < width(place) * 9 / 10,
        "{coming:?} {place:?}"
    );
    assert!(width(going).abs_diff(width(coming)) <= 1);
    assert!(middle(coming).abs_diff(middle(place)) <= 2);
    assert!(at(&mut editor, 2000, PREVIEW).bgra == settled.bgra);
}

#[test]
fn a_typed_text_grows_without_moving_and_stays_to_its_end() {
    let words = "Summer by\nthe sea";
    let (mut editor, _) = film(text(words, Animation::Typewriter));
    let settled = still(words, PREVIEW);

    assert_eq!(drawn(&at(&mut editor, 0, PREVIEW)), None);
    let first = drawn(&at(&mut editor, 100, PREVIEW)).unwrap();
    let more = at(&mut editor, 450, PREVIEW);

    // What is written stays where it is from the first letter to the last.
    for y in 0..PREVIEW.height {
        for x in 0..PREVIEW.width {
            let now = colour_at(&more, x, y);
            let in_the_end = colour_at(&settled, x, y);
            if now.iter().all(|&v| v > 200) {
                assert!(in_the_end.iter().all(|&v| v > 200), "pixel {x},{y} moved");
            }
        }
    }
    let more = drawn(&more).unwrap();
    assert!(more[2] > first[2] + 20, "{more:?} {first:?}");
    assert!(more[0].abs_diff(first[0]) <= 2);
    // The second line comes later.
    assert!(more[3] < drawn(&settled).unwrap()[3] - 20);
    assert!(at(&mut editor, 2500, PREVIEW).bgra == settled.bgra);
    // It does not leave the way it came.
    assert!(at(&mut editor, 3950, PREVIEW).bgra == settled.bgra);
}

#[test]
fn a_typed_text_appears_one_character_as_seen_at_a_time() {
    // Four letters, each with an accent put on it by a sign of its own.
    let words = "e\u{301}e\u{301}\ne\u{301}e\u{301}";
    let (mut editor, _) = film(text(words, Animation::Typewriter));

    let pictures: HashSet<Vec<u8>> = (0..100)
        .map(|i| at(&mut editor, i * 10, PREVIEW).bgra)
        .collect();

    // Nothing, then one more letter four times.
    assert_eq!(pictures.len(), 5);
}

#[test]
fn a_box_is_whole_while_its_words_are_typed() {
    let boxed = |animation| Text {
        style: TextStyle::Box,
        ..text("Summer", animation)
    };
    let (mut typed, _) = film(boxed(Animation::Typewriter));
    let (mut whole, _) = film(boxed(Animation::None));
    let settled = at(&mut whole, 2000, PREVIEW);

    let empty = at(&mut typed, 0, PREVIEW);

    assert_eq!(drawn(&empty), drawn(&settled));
    assert!(empty.bgra != settled.bgra);
    assert!(at(&mut typed, 2000, PREVIEW).bgra == settled.bgra);
}

#[test]
fn a_text_too_short_for_its_animation_is_still_shown_whole_for_a_while() {
    let words = "A rather long line of words that takes its time to be typed";
    let settled = still(words, PREVIEW);
    for animation in [Animation::Rise, Animation::Typewriter, Animation::Pop] {
        let short = Text {
            length: ms(600),
            ..text(words, animation)
        };
        let (mut editor, _) = film(short);

        // For the whole third quarter at least.
        for time in [300, 340, 380] {
            assert!(
                at(&mut editor, time, PREVIEW).bgra == settled.bgra,
                "{animation:?} at {time}"
            );
        }
    }
}

#[test]
fn an_animation_goes_with_the_fades() {
    let faded = |animation| Text {
        fade_in: ms(2000),
        ..text("Summer", animation)
    };
    let (mut plain, _) = film(faded(Animation::None));
    let (mut rising, _) = film(faded(Animation::Rise));

    // Risen, and still fading in.
    assert!(at(&mut rising, 1000, PREVIEW).bgra == at(&mut plain, 1000, PREVIEW).bgra);
}

#[test]
fn every_style_is_typed_in_its_place_and_takes_every_animation() {
    let words = "Summer by\nthe sea";
    let chosen = Colours {
        text: Some([250, 220, 0]),
        background: Some(Background::Colour([120, 0, 120])),
    };
    let without = Colours {
        background: Some(Background::Without),
        ..Colours::default()
    };
    let looks = TextStyle::ALL
        .into_iter()
        .flat_map(|style| [Colours::default(), chosen, without].map(|colours| (style, colours)));
    for (style, colours) in looks {
        let styled = |animation| Text {
            style,
            colours,
            ..text(words, animation)
        };
        let (mut plain, _) = film(styled(Animation::None));
        let settled = at(&mut plain, 2000, PREVIEW);
        let (mut typed, _) = film(styled(Animation::Typewriter));
        let empty = at(&mut typed, 0, PREVIEW);
        let half = at(&mut typed, 600, PREVIEW);

        // Every pixel is as in the finished text, or as before the first letter. Without a
        // box the words cast a shadow, which lacks what the letters still to come add.
        let boxed = match colours.background {
            Some(Background::Without) => false,
            Some(Background::Colour(_)) => true,
            None => style.own_colours().1.is_some(),
        };
        let shade = if boxed { 0 } else { 20 };
        let near = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= shade);
        let odd = (half.bgra.chunks(4))
            .zip(empty.bgra.chunks(4))
            .zip(settled.bgra.chunks(4))
            .filter(|((half, empty), settled)| !near(half, empty) && !near(half, settled))
            .count();
        assert_eq!(odd, 0, "{style:?} {colours:?}");
        assert!(half.bgra != empty.bgra && half.bgra != settled.bgra);
        assert!(at(&mut typed, 2000, PREVIEW).bgra == settled.bgra);
        for animation in [Animation::Rise, Animation::Pop] {
            let (mut moved, _) = film(styled(animation));
            assert!(at(&mut moved, 100, PREVIEW).bgra != settled.bgra);
            assert!(at(&mut moved, 2000, PREVIEW).bgra == settled.bgra);
        }
    }
}

#[test]
fn an_export_at_30_and_at_60_shows_the_animation_as_the_preview_does() {
    let size = Size {
        width: 1280,
        height: 720,
    };
    for animation in [Animation::Rise, Animation::Typewriter, Animation::Pop] {
        let (mut editor, _) = film(Text {
            style: TextStyle::Box,
            ..text("Summer by the sea", animation)
        });
        let clip = editor.layout().clips[0].id;
        let length = ms(1000);
        editor.apply(Edit::SetLength { clip, length }).unwrap();
        // A tenth of a second in, while each is under way.
        let preview = editor.picture_at(ms(100), size).unwrap();
        let later = editor.picture_at(ms(800), size).unwrap();
        assert!(
            difference(&preview.bgra, &later.bgra) > 0.3,
            "{animation:?}"
        );

        for (rate, number) in [(FrameRate::Thirty, 3), (FrameRate::Sixty, 6)] {
            let folder = common::folder(&format!("animated_export_{animation:?}_{number}"));
            let target = folder.join("film.mp4");
            export(&editor, &target, rate);
            let exported = frame_of_file(&target, number);
            let off = difference(&preview.bgra, &exported);
            // Nearer to this moment of the preview than to a tenth of a second off.
            for other in [0, 200] {
                let other = editor.picture_at(ms(other), size).unwrap();
                assert!(
                    off < difference(&other.bgra, &exported),
                    "{animation:?} {rate:?}"
                );
            }
        }
    }
}

/// How much two pictures differ: the mean over all channels.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let total: u64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    total as f64 / a.len() as f64
}

fn export(editor: &Editor, target: &Path, rate: FrameRate) {
    let program = Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    editor
        .export(target)
        .with_ffmpeg(program)
        .with_preset(Preset::Small)
        .with_frame_rate(rate)
        .run(&AtomicBool::new(false), |_| {})
        .unwrap();
}

/// One picture of a video file, as blue, green, red, alpha.
fn frame_of_file(file: &Path, number: u32) -> Vec<u8> {
    let output = common::tool("ffmpeg")
        .arg("-i")
        .arg(file)
        .args(["-vf", &format!("select=eq(n\\,{number})"), "-frames:v", "1"])
        .args(["-f", "rawvideo", "-pix_fmt", "bgra", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "ffmpeg failed for {file:?}");
    output.stdout
}

#[test]
fn animations_look_as_they_did() {
    let words = "Summer by\nthe sea";
    for (name, animation, times) in [
        ("rise", Animation::Rise, [100, 250]),
        ("typewriter", Animation::Typewriter, [300, 800]),
        ("pop", Animation::Pop, [100, 250]),
    ] {
        let boxed = Text {
            style: TextStyle::Box,
            ..text(words, animation)
        };
        for (of, text) in [("plain", text(words, animation)), ("box", boxed)] {
            let (mut editor, _) = film(text);
            for time in times {
                let picture = at(&mut editor, time, PREVIEW);
                assert_matches_reference(&picture, &format!("{name}_{of}_{time}"));
            }
            editor
                .apply(Edit::SetAspectRatio(AspectRatio::Tall))
                .unwrap();
            let picture = at(&mut editor, times[1], TALL);
            assert_matches_reference(&picture, &format!("{name}_{of}_tall"));
        }
    }
}

#[test]
fn the_choice_of_an_animation_is_undone_saved_and_copied_with_its_text() {
    let (mut editor, id) = film(text("Summer", Animation::None));
    let chosen = |editor: &Editor| -> Vec<Animation> {
        (editor.layout().texts.iter())
            .map(|t| t.text.animation)
            .collect()
    };

    let to = text("Summer", Animation::Pop);
    editor.apply(Edit::SetText { text: id, to }).unwrap();
    assert!(editor.undo());
    assert_eq!(chosen(&editor), [Animation::None]);
    assert!(editor.redo());
    assert_eq!(chosen(&editor), [Animation::Pop]);

    let project = common::folder("animated_saved").join("film.clint");
    editor.save_as(&project).unwrap();
    let mut opened = Editor::new().unwrap();
    opened.open(&project).unwrap();
    assert_eq!(chosen(&opened), [Animation::Pop]);

    let clip = opened.layout().clips[0].id;
    opened.apply(Edit::Duplicate { clips: vec![clip] }).unwrap();
    opened.apply(Edit::Split { at: ms(1000) }).unwrap();
    let text = Item::Text(opened.layout().texts[0].id);
    assert!(opened.copy(&[text]));
    opened.apply(Edit::Paste { at: ms(12_000) }).unwrap();
    assert_eq!(chosen(&opened), [Animation::Pop; 3]);
}

#[test]
fn a_text_of_an_older_project_has_no_animation() {
    let (mut editor, _) = film(text("Summer", Animation::None));
    let project = common::folder("made_before_animation").join("film.clint");
    editor.save_as(&project).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&project).unwrap()).unwrap();
    let stored = json["texts"][0].as_object_mut().unwrap();
    assert!(stored.remove("animation").is_some());
    assert_eq!(forget_animations(&mut json["main_track"]), 1);
    json["version"] = serde_json::json!(4);
    std::fs::write(&project, json.to_string()).unwrap();

    let mut opened = Editor::new().unwrap();
    opened.open(&project).unwrap();

    assert_eq!(opened.layout().texts[0].text.animation, Animation::None);
    assert_eq!(animation_of(&opened, 0), Animation::None);
}

/// Takes every animation out of a part of a project file and says how many there were.
fn forget_animations(json: &mut serde_json::Value) -> usize {
    match json {
        serde_json::Value::Object(map) => {
            let own = usize::from(map.remove("animation").is_some());
            own + map.values_mut().map(forget_animations).sum::<usize>()
        }
        serde_json::Value::Array(list) => list.iter_mut().map(forget_animations).sum(),
        _ => 0,
    }
}

/// How many of the 60 pictures of a text of two seconds show it whole and opaque.
fn whole_pictures(animated: Text) -> usize {
    let still = Text {
        animation: Animation::None,
        fade_out: ms(0),
        ..animated.clone()
    };
    let (mut still, _) = film(still);
    let whole = at(&mut still, 1000, PREVIEW).bgra;
    let (mut editor, _) = film(animated);
    (0..60)
        .filter(|&frame| {
            let time = Film::frame_time(frame);
            editor.picture_at(time, PREVIEW).unwrap().bgra == whole
        })
        .count()
}

#[test]
fn a_text_stays_readable_for_a_while_when_it_also_fades_out() {
    for animation in [Animation::Rise, Animation::Typewriter, Animation::Pop] {
        let text = Text {
            length: ms(2000),
            fade_out: ms(1000),
            ..text("A sentence of thirty-nine characters ok", animation)
        };

        let whole = whole_pictures(text);

        assert!(whole >= 14, "{animation:?}: whole in {whole} of 60");
    }
}

#[test]
fn the_typewriter_shows_nothing_of_a_line_before_it_writes_it() {
    // Accents of the second line reach high, some stacked on one another. It is shorter
    // than the first, which therefore lies at the same place above both.
    let lines = ["aon anon", "ÄÖÜ ẪỆỔẤ"];
    let words = lines.map(|second| format!("Sommerferien\n{second}"));
    for font in TextFont::ALL {
        for style in [TextStyle::Plain, TextStyle::Big] {
            let mut pictures = words.iter().map(|words| {
                let text = Text {
                    font,
                    style,
                    ..text(words, Animation::Typewriter)
                };
                let (mut editor, _) = film(text);
                // The first line is just written.
                at(&mut editor, 12 * 70 + 10, PREVIEW)
            });
            let (plain, accented) = (pictures.next().unwrap(), pictures.next().unwrap());

            let differing = (plain.bgra.iter().zip(&accented.bgra))
                .filter(|(a, b)| a != b)
                .count();

            assert_eq!(differing, 0, "{font:?} {style:?}");
        }
    }
}

/// A film of one card of ten seconds with words of its own.
fn card_film(words: &str, animation: Animation) -> (Editor, editor::ClipId) {
    let mut editor = Editor::new().unwrap();
    let card = TitleCard {
        text: words.into(),
        style: TextStyle::Big,
        background: TEAL,
        animation,
        ..TitleCard::default()
    };
    let edit = Edit::InsertTitleCard {
        playhead: ms(0),
        card,
    };
    let Some(Item::Clip(clip)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    let length = ms(10_000);
    editor.apply(Edit::SetLength { clip, length }).unwrap();
    (editor, clip)
}

fn animation_of(editor: &Editor, clip: usize) -> Animation {
    match &editor.layout().clips[clip].kind {
        editor::ClipKind::TitleCard(card) => card.animation,
        kind => panic!("not a title card: {kind:?}"),
    }
}

#[test]
fn the_words_of_a_title_card_appear_and_leave_as_a_text_does() {
    let (mut still, _) = card_film("Summer", Animation::None);
    let settled = at(&mut still, 5000, PREVIEW);
    for animation in [Animation::Rise, Animation::Typewriter, Animation::Pop] {
        let (mut editor, _) = card_film("Summer", animation);

        let start = at(&mut editor, 20, PREVIEW);
        let end = at(&mut editor, 9980, PREVIEW);

        assert!(start.bgra != settled.bgra, "{animation:?} at the start");
        assert!(at(&mut editor, 5000, PREVIEW).bgra == settled.bgra);
        // What is typed stays.
        assert_eq!(
            end.bgra == settled.bgra,
            animation == Animation::Typewriter,
            "{animation:?} at the end"
        );
        // The card itself does not move.
        assert_eq!(colour_at(&start, 5, 5), colour_at(&settled, 5, 5));
        assert_eq!(colour_at(&end, 5, 355), colour_at(&settled, 5, 355));
    }
}

#[test]
fn the_animation_of_a_title_card_goes_with_its_copies_and_halves() {
    let (mut editor, clip) = card_film("Summer", Animation::Pop);

    editor.apply(Edit::Duplicate { clips: vec![clip] }).unwrap();
    assert!(editor.copy(&[Item::Clip(clip)]));
    editor.apply(Edit::Paste { at: ms(20_000) }).unwrap();
    editor.apply(Edit::Split { at: ms(3000) }).unwrap();

    let dir = common::folder("card_animation_saved");
    let file = dir.join("film.clint");
    editor.save_as(&file).unwrap();
    let mut opened = Editor::new().unwrap();
    opened.open(&file).unwrap();

    assert_eq!(opened.layout().clips.len(), 4);
    for clip in 0..4 {
        assert_eq!(animation_of(&opened, clip), Animation::Pop, "clip {clip}");
    }
}

#[test]
fn splitting_an_animated_title_card_does_not_change_the_film() {
    // Early and late: while the words appear and leave, and between.
    let times = [
        0, 100, 250, 300, 400, 550, 2000, 5000, 9500, 9650, 9750, 9900, 9980,
    ];
    for animation in [Animation::Rise, Animation::Typewriter, Animation::Pop] {
        let (mut editor, _) = card_film("Summer", animation);
        let shown = |editor: &mut Editor| times.map(|time| at(editor, time, PREVIEW).bgra);
        let whole = shown(&mut editor);

        // Inside the appearing, between, and inside the leaving.
        for cut in [300, 5000, 9700] {
            editor.apply(Edit::Split { at: ms(cut) }).unwrap();
        }

        assert!(shown(&mut editor) == whole, "{animation:?}");

        let project = common::folder("card_split_saved").join("film.clint");
        editor.save_as(&project).unwrap();
        let mut opened = Editor::new().unwrap();
        opened.open(&project).unwrap();
        assert!(shown(&mut opened) == whole, "{animation:?} opened again");

        // A copy of a part goes on as that part does.
        let first = opened.layout().clips[0].id;
        assert!(opened.copy(&[Item::Clip(first)]));
        opened.apply(Edit::Paste { at: ms(10_000) }).unwrap();
        opened
            .apply(Edit::Duplicate { clips: vec![first] })
            .unwrap();
        for index in [1, 5] {
            let start = opened.layout().clips[index].start;
            let time = start.as_millis() as u64 + 100;
            let copy = at(&mut opened, time, PREVIEW).bgra;
            assert!(copy == whole[1], "{animation:?} copy {index}");
        }
    }
}

#[test]
fn choosing_an_animation_for_a_part_of_a_split_card_gives_it_whole() {
    let (mut editor, _) = card_film("Summer", Animation::Pop);
    editor.apply(Edit::Split { at: ms(5000) }).unwrap();
    let clip = editor.layout().clips[1].clone();
    let editor::ClipKind::TitleCard(mut card) = clip.kind else {
        panic!("not a title card");
    };
    let (mut fresh, other) = card_film("Summer", Animation::Rise);
    let length = ms(5000);
    fresh
        .apply(Edit::SetLength {
            clip: other,
            length,
        })
        .unwrap();

    card.animation = Animation::Rise;
    editor
        .apply(Edit::SetTitleCard {
            clip: clip.id,
            card,
        })
        .unwrap();

    for time in [0, 200, 2000, 4900] {
        let part = at(&mut editor, 5000 + time, PREVIEW).bgra;
        assert!(part == at(&mut fresh, time, PREVIEW).bgra, "at {time}");
    }
}

#[test]
fn the_words_of_a_split_card_are_whole_where_the_window_looks_for_them() {
    let (mut still, _) = card_film("Summer", Animation::None);
    let settled = at(&mut still, 5000, PREVIEW).bgra;
    let (mut editor, _) = card_film("Summer", Animation::Pop);
    editor.apply(Edit::Split { at: ms(5000) }).unwrap();

    for clip in editor.layout().clips {
        let shown = clip.start + clip.words_appeared();

        assert!(shown < clip.start + clip.length);
        assert!(editor.picture_at(shown, PREVIEW).unwrap().bgra == settled);
    }
    // The second part has nothing left to appear.
    assert_eq!(editor.layout().clips[1].words_appeared(), ms(0));
}

#[test]
fn a_card_that_was_not_split_writes_nothing_about_it() {
    let (mut editor, _) = card_film("Summer", Animation::Pop);
    let project = common::folder("card_unsplit_saved").join("film.clint");

    editor.save_as(&project).unwrap();

    let written = std::fs::read_to_string(&project).unwrap();
    assert!(!written.contains("animation_beyond"), "{written}");
}
