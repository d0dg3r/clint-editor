//! Overlays: videos and images over the film. Their anchors (ADR 0001), order, lanes,
//! pictures and sound.

mod common;

use common::sound::{peak, tone_video};
use common::{BLUE, GREEN, RED, YELLOW};
use editor::{
    AspectRatio, CHANNELS, ClipId, Corner, Edit, EditError, Editor, Item, OpenError, Overlay,
    OverlayId, Picture, Place, SAMPLE_RATE, Size, Text, TitleCard,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Two title cards of three seconds with black behind them.
fn two_cards() -> (Editor, ClipId, ClipId) {
    let mut editor = Editor::new().unwrap();
    let ids = [0, 3000].map(|at| {
        let edit = Edit::InsertTitleCard {
            playhead: ms(at),
            card: TitleCard::default(),
        };
        let Some(Item::Clip(id)) = editor.apply(edit).unwrap() else {
            panic!("no clip was added");
        };
        id
    });
    (editor, ids[0], ids[1])
}

/// An image of one colour, 160 by 90.
fn image(dir: &Path, name: &str, colour: [u8; 3]) -> PathBuf {
    let file = dir.join(format!("{name}.png"));
    common::photo(&file, (160, 90), |_, _| colour);
    file
}

fn overlay(editor: &mut Editor, file: &Path, at: u64) -> OverlayId {
    let edit = Edit::AddOverlay {
        path: file.to_owned(),
        at: ms(at),
    };
    let Some(Item::Overlay(id)) = editor.apply(edit).unwrap() else {
        panic!("no overlay was added");
    };
    id
}

fn set(editor: &mut Editor, id: OverlayId, change: impl FnOnce(&mut Overlay)) {
    let layout = editor.layout();
    let mut to = layout.overlay(id).unwrap().settings.clone();
    change(&mut to);
    editor.apply(Edit::SetOverlay { overlay: id, to }).unwrap();
}

/// Each overlay as (its anchor clip, where it starts in milliseconds).
fn placed(editor: &Editor) -> Vec<(ClipId, u128)> {
    let layout = editor.layout();
    let overlays = layout.overlays.iter();
    overlays.map(|o| (o.clip, o.start.as_millis())).collect()
}

/// The overlays from back to front, each with its lane.
fn stacked(editor: &Editor) -> Vec<(OverlayId, usize)> {
    let layout = editor.layout();
    layout.overlays.iter().map(|o| (o.id, o.lane)).collect()
}

#[test]
fn an_overlay_is_added_at_the_playhead_and_belongs_to_the_clip_there() {
    let dir = common::folder("overlay_add");
    let logo = image(&dir, "logo", RED);
    let (mut editor, _, second) = two_cards();

    let id = overlay(&mut editor, &logo, 4000);

    let layout = editor.layout();
    let added = &layout.overlays[0];
    assert_eq!((added.id, added.clip, added.start), (id, second, ms(4000)));
    assert_eq!(added.source, logo);
    assert!(added.photo);
    assert_eq!(added.settings.length, ms(4000));
    assert_eq!(added.settings.opacity, 100);
    assert_eq!(
        layout.length,
        ms(6000),
        "an overlay does not lengthen the film"
    );
}

#[test]
fn a_video_overlay_is_as_long_as_its_video_at_first_and_no_longer() {
    let dir = common::folder("overlay_video_length");
    let video = dir.join("second.mp4");
    common::video(&video, (64, 36), 45, common::H264, |_, _, _| RED);
    let (mut editor, _, _) = two_cards();

    let id = overlay(&mut editor, &video, 0);
    let added = editor.layout().overlays[0].clone();
    assert!(!added.photo);
    assert_eq!(added.settings.length, ms(1500));
    assert_eq!(added.settings.volume, 100, "its sound is on");

    set(&mut editor, id, |o| o.length = ms(9000));
    assert_eq!(editor.layout().overlays[0].settings.length, ms(1500));
    set(&mut editor, id, |o| o.length = ms(700));
    assert_eq!(editor.layout().overlays[0].settings.length, ms(700));
}

#[test]
fn what_cannot_be_an_overlay_is_refused() {
    let dir = common::folder("overlay_refused");
    let logo = image(&dir, "logo", RED);
    let tone = dir.join("tone.wav");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "sine=duration=1", "-y"])
        .arg(&tone)
        .status()
        .unwrap();
    assert!(status.success());

    let mut editor = Editor::new().unwrap();
    let add = |path: &Path| Edit::AddOverlay {
        path: path.to_owned(),
        at: Duration::ZERO,
    };
    assert_eq!(editor.apply(add(&logo)), Err(EditError::NoClip));
    assert!(!editor.can_undo());

    let (mut editor, _, _) = two_cards();
    let refused = editor.apply(add(&tone));
    assert!(
        matches!(
            refused,
            Err(EditError::CannotOpen {
                reason: OpenError::Sound,
                ..
            })
        ),
        "{refused:?}"
    );

    // Several at once are one step; a bad one does not stop the others.
    let added = editor.add_overlays(&[logo.clone(), tone, logo], ms(1000));
    assert_eq!((added.items.len(), added.refused.len()), (2, 1));
    assert!(editor.undo());
    assert!(editor.layout().overlays.is_empty());
}

#[test]
fn overlays_follow_the_anchor_rules() {
    let dir = common::folder("overlay_anchors");
    let logo = image(&dir, "logo", RED);
    let (mut editor, first, second) = two_cards();
    let id = overlay(&mut editor, &logo, 4000);

    editor
        .apply(Edit::MoveClip {
            clip: second,
            to: 0,
        })
        .unwrap();
    assert_eq!(placed(&editor), [(second, 1000)]);

    // The half with its point takes it along.
    let split = editor.apply(Edit::Split { at: ms(500) }).unwrap();
    let Some(Item::Clip(half)) = split else {
        panic!("not split");
    };
    assert_eq!(placed(&editor), [(half, 1000)]);

    // Moving it re-anchors it.
    let to = ms(4000);
    editor.apply(Edit::MoveOverlay { overlay: id, to }).unwrap();
    assert_eq!(placed(&editor), [(first, 4000)]);

    let before = editor.layout();
    assert_eq!(before.anchored_to(first), [Item::Overlay(id)]);
    editor.apply(Edit::Delete(Item::Clip(first))).unwrap();
    assert!(editor.layout().overlays.is_empty());
    assert!(editor.undo());
    assert_eq!(editor.layout().overlays, before.overlays);

    editor.apply(Edit::Delete(Item::Overlay(id))).unwrap();
    assert!(editor.layout().overlays.is_empty());
    assert_eq!(
        editor.apply(Edit::Delete(Item::Overlay(id))),
        Err(EditError::Gone)
    );
}

#[test]
fn overlapping_overlays_get_further_lanes_and_the_upper_one_is_in_front() {
    let dir = common::folder("overlay_lanes");
    let logo = image(&dir, "logo", RED);
    let (mut editor, _, _) = two_cards();
    let [a, b, c, d, e] = [0, 100, 200, 300, 400].map(|at| overlay(&mut editor, &logo, at));

    // Without a limit, each new one above the ones it overlaps.
    assert_eq!(stacked(&editor), [(a, 0), (b, 1), (c, 2), (d, 3), (e, 4)]);

    // One that overlaps nothing goes back down.
    let to = ms(5000);
    editor.apply(Edit::MoveOverlay { overlay: e, to }).unwrap();
    assert_eq!(stacked(&editor)[4], (e, 0));

    // The order says which is in front, not the start.
    let to = ms(350);
    editor.apply(Edit::MoveOverlay { overlay: a, to }).unwrap();
    assert_eq!(stacked(&editor), [(a, 0), (b, 1), (c, 2), (d, 3), (e, 0)]);
}

#[test]
fn raising_and_lowering_changes_which_overlay_is_in_front() {
    let dir = common::folder("overlay_order");
    let logo = image(&dir, "logo", RED);
    let (mut editor, _, _) = two_cards();
    let a = overlay(&mut editor, &logo, 0);
    let apart = overlay(&mut editor, &logo, 5000);
    let b = overlay(&mut editor, &logo, 100);
    let lanes = |editor: &Editor| {
        let layout = editor.layout();
        [a, b, apart].map(|id| layout.overlay(id).unwrap().lane)
    };
    assert_eq!(lanes(&editor), [0, 1, 0]);

    // Past the next one that shares time with it, not just one place in the list.
    editor.apply(Edit::RaiseOverlay { overlay: a }).unwrap();
    assert_eq!(lanes(&editor), [1, 0, 0]);
    editor.apply(Edit::LowerOverlay { overlay: a }).unwrap();
    assert_eq!(lanes(&editor), [0, 1, 0]);

    // Nothing to pass: it is no step, so undo takes back the lowering.
    editor.apply(Edit::RaiseOverlay { overlay: b }).unwrap();
    assert_eq!(lanes(&editor), [0, 1, 0]);
    assert!(editor.undo());
    assert_eq!(lanes(&editor), [1, 0, 0]);
}

#[test]
fn settings_stay_within_what_can_be_shown() {
    let dir = common::folder("overlay_within");
    let logo = image(&dir, "logo", RED);
    let (mut editor, _, _) = two_cards();
    let id = overlay(&mut editor, &logo, 0);

    set(&mut editor, id, |o| {
        o.length = Duration::ZERO;
        o.opacity = 500;
        o.volume = 900;
        o.size = 100.0;
        o.place = Place::Middle([-1.0, f32::NAN]);
        o.fade_in = ms(9000);
    });

    let settings = editor.layout().overlays[0].settings.clone();
    assert_eq!(settings.length, ms(200));
    assert_eq!(settings.opacity, 100);
    assert_eq!(settings.volume, editor::LOUDEST);
    assert_eq!(settings.size, *editor::OVERLAY_SIZE.end());
    assert_eq!(settings.place, Place::Middle([0.0, 0.5]));
    assert_eq!(settings.fade_in, ms(200));
}

#[test]
fn a_corner_keeps_the_same_margin_in_every_shape_of_film() {
    let dir = common::folder("overlay_corners");
    let logo = image(&dir, "logo", RED);
    let (mut editor, _, _) = two_cards();
    let id = overlay(&mut editor, &logo, 0);
    for ratio in AspectRatio::ALL {
        let film = ratio.size(1000);
        let (width, height) = (film.width as f32, film.height as f32);
        for corner in Corner::ALL {
            set(&mut editor, id, |o| o.place = Place::Corner(corner));
            let [x, y, w, h] = editor.layout().overlays[0].area(ratio);
            let (left, top) = (x * width, y * height);
            let (right, bottom) = ((1.0 - x - w) * width, (1.0 - y - h) * height);
            let near = |margin: f32| (margin - 40.0).abs() < 0.5;
            let (side, edge) = match corner {
                Corner::TopLeft => (left, top),
                Corner::TopRight => (right, top),
                Corner::BottomLeft => (left, bottom),
                Corner::BottomRight => (right, bottom),
            };
            assert!(
                near(side) && near(edge),
                "{ratio:?} {corner:?}: {side} {edge}"
            );
            // 16:9 like the image, within its share of width and height.
            assert!((w * width / (h * height) - 16.0 / 9.0).abs() < 0.01);
            assert!(w <= 0.3501 && h <= 0.3501, "{w} {h}");
        }
    }
}

#[test]
fn overlays_and_their_anchors_survive_saving_and_can_be_found_again() {
    let dir = common::folder("overlay_saved");
    let file = dir.join("film.clint");
    let logo = image(&dir, "logo", RED);
    let mut editor = Editor::new().unwrap();
    editor.resume(&dir).unwrap();
    let edit = Edit::InsertTitleCard {
        playhead: Duration::ZERO,
        card: TitleCard::default(),
    };
    editor.apply(edit).unwrap();
    let id = overlay(&mut editor, &logo, 1000);
    set(&mut editor, id, |o| {
        o.place = Place::Corner(Corner::BottomLeft);
        o.size = 0.2;
        o.opacity = 60;
        o.fade_out = ms(300);
    });
    editor.save_as(&file).unwrap();
    let before = editor.layout();

    let mut editor = Editor::new().unwrap();
    editor.open(&file).unwrap();
    assert_eq!(editor.layout().overlays, before.overlays);
    assert!(editor.missing().is_empty());

    let moved = dir.join("elsewhere.png");
    std::fs::rename(&logo, &moved).unwrap();
    editor.open(&file).unwrap();
    assert_eq!(editor.missing(), std::slice::from_ref(&logo));
    // The rest of the film is still seen.
    editor.picture_at(ms(1000), SIZE).unwrap();
    let edit = Edit::Relocate {
        from: logo,
        to: moved.clone(),
    };
    editor.apply(edit).unwrap();
    assert!(editor.missing().is_empty());
    assert_eq!(editor.layout().overlays[0].source, moved);
}

const SIZE: Size = Size {
    width: 320,
    height: 180,
};

fn picture(editor: &Editor, at: u64) -> Picture {
    editor.film().pictures(SIZE).at(ms(at)).unwrap()
}

/// The colour in the middle of an overlay.
#[track_caller]
fn assert_overlay(picture: &Picture, editor: &Editor, id: OverlayId, colour: [u8; 3]) {
    let layout = editor.layout();
    let [x, y, w, h] = layout.overlay(id).unwrap().area(layout.aspect_ratio);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    let (x, y) = (x * SIZE.width as f32, y * SIZE.height as f32);
    common::assert_colour(picture, x as u32, y as u32, colour);
}

#[test]
fn an_overlay_is_drawn_where_it_is_placed_while_it_lasts_and_fades() {
    let dir = common::folder("overlay_picture");
    let logo = image(&dir, "logo", [200, 100, 50]);
    let (mut editor, _, _) = two_cards();
    let id = overlay(&mut editor, &logo, 1000);
    set(&mut editor, id, |o| {
        o.length = ms(2000);
        o.fade_in = ms(1000);
    });

    let black = [0; 3];
    assert_overlay(&picture(&editor, 900), &editor, id, black);
    assert_overlay(&picture(&editor, 1500), &editor, id, [100, 50, 25]);
    let full = picture(&editor, 2500);
    assert_overlay(&full, &editor, id, [200, 100, 50]);
    common::assert_colour(&full, 10, 170, black);
    assert_overlay(&picture(&editor, 3000), &editor, id, black);
}

#[test]
fn a_transparent_image_lets_the_film_through() {
    let dir = common::folder("overlay_transparent");
    let logo = dir.join("logo.png");
    // Red on the left, nothing on the right.
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "color=red:s=160x90,format=rgba"])
        .args([
            "-vf",
            "geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lt(X,80),255,0)'",
        ])
        .args(["-frames:v", "1", "-update", "1", "-y"])
        .arg(&logo)
        .status()
        .unwrap();
    assert!(status.success());
    let (mut editor, _, _) = two_cards();
    let clip = editor.layout().clips[0].id;
    let card = TitleCard {
        background: BLUE,
        ..TitleCard::default()
    };
    editor.apply(Edit::SetTitleCard { clip, card }).unwrap();
    let id = overlay(&mut editor, &logo, 0);
    set(&mut editor, id, |o| {
        o.place = Place::Middle([0.5, 0.5]);
        o.size = 1.0;
    });

    let picture = picture(&editor, 1000);

    common::assert_colour(&picture, 80, 90, [255, 0, 0]);
    common::assert_colour(&picture, 240, 90, BLUE);
}

#[test]
fn an_overlay_keeps_its_shape_in_a_picture_of_another_shape_than_the_film() {
    let dir = common::folder("overlay_other_shape");
    let logo = image(&dir, "logo", RED);
    let (mut editor, _, _) = two_cards();
    overlay(&mut editor, &logo, 0);
    let tall = Size {
        width: 180,
        height: 320,
    };

    // As an export does that has a shape of its own.
    let picture = editor.film().pictures(tall).at(ms(1000)).unwrap();

    // 35 % of the width and as high as 16:9 asks, in the top right corner.
    let (right, top) = (180 - 8, 8);
    common::assert_colour(&picture, right - 3, top + 3, RED);
    common::assert_colour(&picture, right - 60, top + 31, RED);
    common::assert_colour(&picture, right - 30, top + 45, [0; 3]);
}

#[test]
fn a_video_overlay_plays_from_its_own_start() {
    let dir = common::folder("overlay_video");
    let video = dir.join("red_then_green.mp4");
    common::video(&video, (160, 90), 60, common::H264, |frame, _, _| {
        if frame < 30 { RED } else { GREEN }
    });
    let (mut editor, _, _) = two_cards();
    let id = overlay(&mut editor, &video, 2000);

    let mut pictures = editor.film().pictures(SIZE);
    for (at, colour) in [(2500, RED), (3500, GREEN), (2100, RED)] {
        assert_overlay(&pictures.at(ms(at)).unwrap(), &editor, id, colour);
    }
}

#[test]
fn two_overlays_and_a_text_look_as_in_their_reference_picture() {
    let dir = common::folder("overlay_reference");
    let (red, yellow) = (image(&dir, "red", RED), image(&dir, "yellow", YELLOW));
    let (mut editor, _, _) = two_cards();
    let clip = editor.layout().clips[0].id;
    let card = TitleCard {
        background: BLUE,
        ..TitleCard::default()
    };
    editor.apply(Edit::SetTitleCard { clip, card }).unwrap();
    let back = overlay(&mut editor, &red, 0);
    let front = overlay(&mut editor, &yellow, 0);
    for (id, middle, opacity) in [(back, [0.4, 0.45], 100), (front, [0.6, 0.6], 70)] {
        set(&mut editor, id, |o| {
            o.place = Place::Middle(middle);
            o.size = 0.5;
            o.opacity = opacity;
        });
    }
    let text = Text {
        words: "In front".into(),
        position: Some([0.5, 0.55]),
        scale: 1.5,
        ..Text::default()
    };
    editor
        .apply(Edit::AddText {
            at: Duration::ZERO,
            text,
        })
        .unwrap();

    common::assert_matches_reference(&picture(&editor, 1000), "overlays_and_text");
}

#[test]
fn the_player_takes_over_changed_overlays() {
    let dir = common::folder("overlay_player");
    let video = dir.join("tone.mp4");
    tone_video(&video, 2, 440, SAMPLE_RATE, common::H264);
    let (mut editor, _, _) = two_cards();
    let mut player = editor::Player::new(editor.film(), SIZE);
    let id = overlay(&mut editor, &video, 500);
    assert!(player.set_film(editor.film()), "an overlay was added");

    set(&mut editor, id, |o| o.place = Place::Middle([0.5, 0.5]));
    assert!(player.set_film(editor.film()), "it lies elsewhere");
    set(&mut editor, id, |o| o.volume = 50);
    assert!(!player.set_film(editor.film()), "it only sounds different");
    assert!(!player.set_film(editor.film()), "nothing changed");
}

#[test]
fn a_video_overlay_is_heard_with_its_volume_while_it_is_shown() {
    let dir = common::folder("overlay_sound");
    let video = dir.join("tone.mp4");
    tone_video(&video, 2, 440, SAMPLE_RATE, common::H264);
    let (mut editor, _, _) = two_cards();
    let id = overlay(&mut editor, &video, 1000);
    set(&mut editor, id, |o| o.length = ms(1000));
    let loudness = |editor: &Editor| {
        let film = editor.film();
        let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
        film.sound().read(0, &mut samples).unwrap();
        let second = SAMPLE_RATE as usize * CHANNELS;
        [0, 1, 2].map(|at| peak(&samples[at * second + second / 4..][..second / 2]))
    };

    let [before, during, after] = loudness(&editor);
    assert_eq!((before, after), (0.0, 0.0));
    // A tone of one channel at half of full scale, spread over two.
    assert!((during - 0.354).abs() < 0.03, "{during}");

    set(&mut editor, id, |o| o.volume = 50);
    let [_, half, _] = loudness(&editor);
    assert!((half - 0.177).abs() < 0.02, "{half}");
}
