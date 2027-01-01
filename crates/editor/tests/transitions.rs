//! Transitions between clips.

mod common;

use common::sound::{peak, tone_video, video_with_sound};
use common::{BLUE, GREEN, RED, assert_colour, assert_matches_reference, colour_at};
use common::{added, ms};

use editor::{
    CHANNELS, ClipId, Edge, Edit, Editor, Item, Layout, Picture, Place, SAMPLE_RATE, Size, Text,
    TextStyle, TitleCard, Transition, TransitionKind,
};
use std::path::Path;
use std::time::Duration;

/// A title card of the given length behind the others.
fn card(editor: &mut Editor, length: Duration) -> ClipId {
    let edit = Edit::InsertTitleCard {
        playhead: Duration::MAX,
        card: TitleCard::default(),
    };
    let id = added(editor, edit);
    editor.apply(Edit::SetLength { clip: id, length }).unwrap();
    id
}

/// Title cards of 4 s, 4 s and 2 s.
fn film() -> (Editor, [ClipId; 3]) {
    let mut editor = Editor::new().unwrap();
    let clips = [ms(4000), ms(4000), ms(2000)].map(|length| card(&mut editor, length));
    (editor, clips)
}

fn set(editor: &mut Editor, clip: ClipId, kind: TransitionKind, length: Duration) {
    let transition = Some(Transition { kind, length });
    editor
        .apply(Edit::SetTransition { clip, transition })
        .unwrap();
}

fn fade(editor: &mut Editor, clip: ClipId, length: Duration) {
    set(editor, clip, TransitionKind::Fade, length);
}

/// Where each clip starts and how long its transition to the next is, in milliseconds.
fn placed(layout: &Layout) -> Vec<(u128, u128)> {
    let of = |length: Option<Transition>| length.map_or(0, |t| t.length.as_millis());
    (layout.clips.iter())
        .map(|clip| (clip.start.as_millis(), of(clip.transition)))
        .collect()
}

#[test]
fn a_transition_overlaps_two_clips_and_shortens_the_film() {
    let (mut editor, [first, second, _]) = film();

    fade(&mut editor, first, ms(1000));
    set(&mut editor, second, TransitionKind::Wipe, ms(500));

    let layout = editor.layout();
    assert_eq!(placed(&layout), [(0, 1000), (3000, 500), (6500, 0)]);
    assert_eq!(layout.length, ms(8500));
    assert_eq!(
        layout.clips[1].transition.unwrap().kind,
        TransitionKind::Wipe
    );

    let clip = first;
    let removed = Edit::Delete(vec![Item::Transition(clip)]);
    editor.apply(removed).unwrap();
    assert_eq!(editor.layout().length, ms(9500));
    assert!(editor.undo());
    assert_eq!(editor.layout().length, ms(8500));
}

#[test]
fn it_is_limited_to_half_of_the_shorter_neighbour() {
    let (mut editor, [first, second, third]) = film();

    fade(&mut editor, second, ms(3000));
    assert_eq!(
        editor.layout().clips[1].transition.unwrap().length,
        ms(1000)
    );
    assert_eq!(editor.layout().longest_transition(second), Some(ms(1000)));
    fade(&mut editor, first, ms(3000));
    assert_eq!(editor.layout().longest_transition(first), Some(ms(2000)));
    assert_eq!(editor.layout().longest_transition(third), None);

    // Trimming the neighbour limits it further; bringing the length back restores it.
    let length = |editor: &mut Editor, clip, length| {
        editor.apply(Edit::SetLength { clip, length }).unwrap();
        placed(&editor.layout())
    };
    assert_eq!(
        length(&mut editor, third, ms(400)),
        [(0, 2000), (2000, 200), (5800, 0)]
    );
    assert_eq!(
        length(&mut editor, third, ms(8000)),
        [(0, 2000), (2000, 2000), (4000, 0)]
    );
}

#[test]
fn the_last_clip_has_none_after_reordering_and_deleting() {
    let (mut editor, [first, second, third]) = film();
    fade(&mut editor, first, ms(1000));
    fade(&mut editor, second, ms(1000));

    let to = 2;
    editor
        .apply(Edit::MoveClips {
            clips: vec![second],
            to,
        })
        .unwrap();
    assert_eq!(placed(&editor.layout()), [(0, 1000), (3000, 0), (5000, 0)]);
    // Moving it back does not bring it back.
    let to = 1;
    editor
        .apply(Edit::MoveClips {
            clips: vec![second],
            to,
        })
        .unwrap();
    assert_eq!(placed(&editor.layout()), [(0, 1000), (3000, 0), (7000, 0)]);

    fade(&mut editor, second, ms(1000));
    editor.apply(Edit::Delete(vec![Item::Clip(third)])).unwrap();
    assert_eq!(placed(&editor.layout()), [(0, 1000), (3000, 0)]);
    card(&mut editor, ms(2000));
    assert_eq!(placed(&editor.layout()), [(0, 1000), (3000, 0), (7000, 0)]);

    let transition = Some(Transition::default());
    let last = editor.layout().clips[2].id;
    let edit = Edit::SetTransition {
        clip: last,
        transition,
    };
    assert_eq!(editor.apply(edit), Err(editor::EditError::NoClip));
}

#[test]
fn splitting_keeps_the_transition_at_the_end() {
    let (mut editor, [first, _, _]) = film();
    fade(&mut editor, first, ms(1000));

    let second_half = added(&mut editor, Edit::Split { at: ms(1500) });

    assert_eq!(
        placed(&editor.layout()),
        [(0, 0), (1500, 1000), (3000, 0), (7000, 0)]
    );
    assert_eq!(editor.layout().clips[1].id, second_half);
}

#[test]
fn during_a_transition_the_clip_that_started_later_counts() {
    let (mut editor, [first, second, _]) = film();
    fade(&mut editor, first, ms(2000));
    // Both of the first two clips are shown from 2 s to 4 s.
    let at = ms(2500);
    assert_eq!(editor.layout().clip_at(at).unwrap().id, second);

    let text = Text::default();
    editor.apply(Edit::AddText { at, text }).unwrap();
    assert_eq!(editor.layout().texts[0].clip, second);
    assert_eq!(editor.layout().texts[0].start, at);

    // A new clip goes behind the later one too.
    let edit = Edit::InsertTitleCard {
        playhead: at,
        card: TitleCard::default(),
    };
    let inserted = added(&mut editor, edit);
    assert_eq!(editor.layout().clips[2].id, inserted);
}

#[test]
fn files_added_at_a_transition_stay_in_order() {
    let dir = common::folder("transition_add");
    let files: Vec<_> = ["a", "b"]
        .map(|name| {
            let file = dir.join(format!("{name}.png"));
            common::photo(&file, (64, 36), |_, _| common::RED);
            file
        })
        .to_vec();
    let (mut editor, [first, second, third]) = film();
    fade(&mut editor, first, ms(2000));

    let added = editor.add_files(&files, ms(1000));

    let order: Vec<_> = editor.layout().clips.iter().map(|c| c.id).collect();
    let new: Vec<_> = (added.items.iter())
        .map(|item| match item {
            Item::Clip(id) => *id,
            _ => panic!("not a clip"),
        })
        .collect();
    assert_eq!(order, [first, new[0], new[1], second, third]);
}

#[test]
fn a_video_is_trimmed_and_sped_up_with_its_transitions_following() {
    let file = common::folder("transition_video").join("video.mp4");
    common::video(&file, (64, 36), 60, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    let video = added(&mut editor, Edit::AddMedia(file));
    let card = card(&mut editor, ms(4000));
    fade(&mut editor, video, ms(2000));
    assert_eq!(placed(&editor.layout()), [(0, 1000), (1000, 0)]);

    let speed = editor::Speed::Double;
    editor.apply(Edit::SetSpeed { clip: video, speed }).unwrap();
    assert_eq!(placed(&editor.layout()), [(0, 500), (500, 0)]);
    let (edge, to) = (Edge::End, ms(1000));
    editor
        .apply(Edit::Trim {
            clip: video,
            edge,
            to,
        })
        .unwrap();
    assert_eq!(placed(&editor.layout()), [(0, 250), (250, 0)]);
    assert_eq!(editor.layout().clips[1].id, card);

    let project = common::folder("transition_saved").join("film.clint");
    editor.save_as(&project).unwrap();
    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();
    assert_eq!(
        reopened.layout().clips[0].transition,
        editor.layout().clips[0].transition
    );
    assert_eq!(reopened.layout().length, editor.layout().length);
}

#[test]
fn the_sound_of_both_clips_blends() {
    let dir = common::folder("transition_sound");
    let (tone, silence) = (dir.join("tone.mp4"), dir.join("silence.mp4"));
    tone_video(&tone, 2, 440, SAMPLE_RATE, common::H264);
    video_with_sound(&silence, 2, "0", SAMPLE_RATE, common::H264);
    // The loudness in tenths of a second around these times, in percent of the tone.
    let loudness = |first: &Path, second: &Path| {
        let mut editor = Editor::new().unwrap();
        let clip = added(&mut editor, Edit::AddMedia(first.to_owned()));
        added(&mut editor, Edit::AddMedia(second.to_owned()));
        // From 1 s to 2 s.
        fade(&mut editor, clip, ms(1000));
        let film = editor.film();
        assert_eq!(film.samples(), 3 * u64::from(SAMPLE_RATE));
        let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
        film.sound().read(0, &mut samples).unwrap();
        // The mono tone is spread over both sides.
        let tone = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        [500, 1250, 1500, 1750, 2500].map(|middle| {
            let at = |time: usize| time * SAMPLE_RATE as usize / 1000 * CHANNELS;
            (peak(&samples[at(middle - 50)..at(middle + 50)]) / tone * 100.0) as i32
        })
    };
    let close = |found: [i32; 5], expected: [i32; 5]| {
        let near = |(f, e): (&i32, &i32)| f.abs_diff(*e) <= 8;
        assert!(found.iter().zip(&expected).all(near), "{found:?}");
    };

    close(loudness(&tone, &silence), [100, 80, 55, 30, 0]);
    close(loudness(&silence, &tone), [0, 30, 55, 80, 100]);
}

/// Small, so that the references stay small.
const REFERENCE: Size = Size {
    width: 384,
    height: 216,
};

/// The second photo: light on the left, darker on the right.
const LIGHT: [u8; 3] = [240; 3];
const DARK: [u8; 3] = [90; 3];

/// Two photos of 4 s each: quarters that meet left of and above the middle, then `LIGHT`
/// beside `DARK`. With a transition of 2 s it is halfway at 3 s.
fn two_photos(test: &str) -> (Editor, ClipId) {
    let dir = common::folder(test);
    let (first, second) = (dir.join("quarters.png"), dir.join("halves.png"));
    let quarters = common::quarters(256, 144);
    common::photo(&first, (384, 216), |x, y| quarters(0, x, y));
    common::photo(
        &second,
        (384, 216),
        |x, _| if x < 192 { LIGHT } else { DARK },
    );
    let mut editor = Editor::new().unwrap();
    let clip = added(&mut editor, Edit::AddMedia(first));
    added(&mut editor, Edit::AddMedia(second));
    (editor, clip)
}

fn picture(editor: &mut Editor, time: Duration) -> Picture {
    editor.picture_at(time, REFERENCE).unwrap()
}

#[track_caller]
fn assert_pixels(picture: &Picture, pixels: &[((u32, u32), [u8; 3])]) {
    for &((x, y), colour) in pixels {
        assert_colour(picture, x, y, colour);
    }
}

#[test]
fn each_transition_looks_its_way_halfway() {
    let (mut editor, clip) = two_photos("transition_pictures");
    // Red mixed with light, and green mixed with dark.
    let (red_light, green_dark) = ([230, 135, 135], [60, 145, 60]);
    let mut halfway = |kind: TransitionKind, name: &str| {
        set(&mut editor, clip, kind, ms(2000));
        // It starts with the first clip's picture and ends with the second's.
        assert_pixels(&picture(&mut editor, ms(2000)), &[((96, 54), RED)]);
        assert_pixels(&picture(&mut editor, ms(4000)), &[((96, 54), LIGHT)]);
        let picture = picture(&mut editor, ms(3000));
        assert_matches_reference(&picture, &format!("transition_{name}"));
        picture
    };

    let fade = halfway(TransitionKind::Fade, "fade");
    assert_pixels(&fade, &[((96, 54), red_light), ((288, 54), green_dark)]);
    let black = halfway(TransitionKind::ThroughBlack, "through_black");
    assert_pixels(&black, &[((96, 54), [0; 3]), ((288, 54), [0; 3])]);
    let wipe = halfway(TransitionKind::Wipe, "wipe");
    assert_pixels(&wipe, &[((96, 54), LIGHT), ((288, 54), GREEN)]);
    // The second comes in from the right and covers the first.
    let slide = halfway(TransitionKind::SlideIn, "slide_in");
    assert_pixels(&slide, &[((96, 54), RED), ((288, 54), LIGHT)]);
    // The second pushes the first out to the left.
    let push = halfway(TransitionKind::Push, "push");
    assert_pixels(&push, &[((96, 54), GREEN), ((288, 54), LIGHT)]);
    let circle = halfway(TransitionKind::Circle, "circle");
    assert_pixels(&circle, &[((180, 100), LIGHT), ((20, 20), RED)]);
    // The first grows while it goes, so that green reaches where red was.
    let zoom = halfway(TransitionKind::Zoom, "zoom");
    assert_pixels(&zoom, &[((120, 40), [135, 220, 135])]);
    // Sharp edges are soft.
    let blur = halfway(TransitionKind::Blur, "blur");
    let [r, g, _] = colour_at(&blur, 125, 54);
    assert!(r < 222 && g > 148, "{r} {g}");
}

#[test]
fn texts_stay_in_front_during_a_transition() {
    let (mut editor, clip) = two_photos("transition_text");
    set(&mut editor, clip, TransitionKind::Blur, ms(2000));
    let text = Text {
        words: "MMMM".into(),
        ..Text::default()
    };
    editor.apply(Edit::AddText { at: ms(2500), text }).unwrap();

    let picture = picture(&mut editor, ms(3000));

    let white = picture
        .bgra
        .chunks(4)
        .filter(|p| p[..3] == [255; 3])
        .count();
    assert!(white > 20, "{white} white pixels");
}

#[test]
fn two_title_cards_keep_their_words_while_they_blend() {
    let mut editor = Editor::new().unwrap();
    let [red, _] = [("IIII", RED), ("MMMM", BLUE)].map(|(words, background)| {
        let card = TitleCard {
            text: words.into(),
            background,
            ..TitleCard::default()
        };
        let playhead = Duration::MAX;
        added(&mut editor, Edit::InsertTitleCard { playhead, card })
    });
    let before = picture(&mut editor, ms(1000));
    let after = picture(&mut editor, ms(4000));
    fade(&mut editor, red, ms(2000));

    // Cards of 3 s: the transition is limited to 1.5 s and begins there.
    let halfway = picture(&mut editor, ms(2250));

    for (i, &found) in halfway.bgra.iter().enumerate() {
        let mean = (u16::from(before.bgra[i]) + u16::from(after.bgra[i])) / 2;
        assert!(
            u16::from(found).abs_diff(mean) <= 2,
            "byte {i}: {found} {mean}"
        );
    }
}

#[test]
fn overlays_and_the_words_of_title_cards_do_not_change_places_during_a_transition() {
    let mut editor = Editor::new().unwrap();
    let clips = [(); 2].map(|()| {
        let card = TitleCard {
            font: Default::default(),
            text: "MMMM".into(),
            style: TextStyle::Big,
            background: BLUE,
            colours: Default::default(),
            animation: Default::default(),
        };
        let playhead = Duration::MAX;
        added(&mut editor, Edit::InsertTitleCard { playhead, card })
    });
    let file = common::folder("transition_overlay").join("red.png");
    common::photo(&file, (384, 216), |_, _| RED);
    let edit = Edit::AddOverlay {
        path: file,
        at: Duration::ZERO,
    };
    editor.apply(edit).unwrap();
    let mut to = editor.layout().overlays[0].settings.clone();
    to.place = Place::Middle([0.5, 0.5]);
    to.length = ms(10_000);
    to.fade_in = Duration::ZERO;
    to.fade_out = Duration::ZERO;
    let overlay = editor.layout().overlays[0].id;
    editor.apply(Edit::SetOverlay { overlay, to }).unwrap();
    let before = picture(&mut editor, ms(1000));
    // The overlay covers the middle of the words.
    assert_pixels(&before, &[((192, 108), RED)]);

    fade(&mut editor, clips[0], ms(1000));
    let during = picture(&mut editor, ms(2500));

    assert_eq!(before.bgra.len(), during.bgra.len());
    let apart = (before.bgra.iter().zip(&during.bgra)).filter(|(a, b)| a.abs_diff(**b) > 3);
    assert_eq!(apart.count(), 0);
}

#[test]
fn choosing_another_kind_does_not_make_a_shortened_transition_permanent() {
    let (mut editor, [first, second, _]) = film();
    fade(&mut editor, first, ms(2000));
    let trim = |editor: &mut Editor, length| {
        editor
            .apply(Edit::SetLength {
                clip: second,
                length,
            })
            .unwrap();
    };
    trim(&mut editor, ms(1000));
    assert_eq!(placed(&editor.layout())[0], (0, 500));

    let kind = TransitionKind::Wipe;
    editor
        .apply(Edit::SetTransitionKind { clip: first, kind })
        .unwrap();
    trim(&mut editor, ms(4000));

    let transition = editor.layout().clips[0].transition.unwrap();
    assert_eq!((transition.kind, transition.length), (kind, ms(2000)));
}
