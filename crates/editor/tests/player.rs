//! Playing a film. The test takes the part of the sound device: it pulls samples in real
//! time, and the player's clock follows what was pulled.

mod common;

use editor::{
    Adjustments, AspectRatio, CHANNELS, Edit, Editor, Effect, Film, Item, PictureError, Player,
    SAMPLE_RATE, Shown, Size, TextStyle, TitleCard,
};
use std::time::{Duration, Instant};

const SMALL: Size = Size {
    width: 320,
    height: 180,
};

/// Two clips of one second. Every picture has its own grey, and the sound is a sweep, so
/// pictures and samples tell where in the film they belong.
fn two_clips(name: &str) -> (Editor, Film) {
    let dir = common::folder(name);
    let mut editor = Editor::new().unwrap();
    for (clip, sweep) in [
        ("a", "0.4*sin(2*PI*(200+300*t)*t)"),
        ("b", "0.4*sin(2*PI*(900-300*t)*t)"),
    ] {
        let file = dir.join(format!("{clip}.mp4"));
        let silent = file.with_extension("silent.mp4");
        common::video(&silent, (320, 180), 30, common::H264, |frame, _, _| {
            [grey(u64::from(frame)); 3]
        });
        common::sound::add_sound(&silent, &file, 1, sweep, 48_000, &["-c:a", "aac"]);
        editor.apply(Edit::AddMedia(file)).unwrap();
    }
    let film = editor.film();
    (editor, film)
}

fn grey(source_frame: u64) -> u8 {
    u8::try_from(16 + source_frame * 6).unwrap()
}

/// The number of the source picture a shown picture was taken from.
fn source_frame(shown: &Shown) -> u64 {
    let picture = shown.picture.as_ref().unwrap();
    u64::from(common::colour_at(picture, 160, 90)[0].saturating_sub(13) / 6)
}

struct Heard {
    /// What the device got, without the silence before playback began.
    samples: Vec<f32>,
    /// The pictures, with the clock at the moment each was taken.
    pictures: Vec<(Duration, Shown)>,
}

/// Pulls sound in real time until `enough` says to stop.
fn listen(player: &mut Player, mut enough: impl FnMut(&Player) -> bool) -> Heard {
    let feed = player.sound_feed();
    let mut heard = Heard {
        samples: Vec::new(),
        pictures: Vec::new(),
    };
    let started = Instant::now();
    let mut pulled = 0u64;
    while !enough(player) {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "playback hangs"
        );
        std::thread::sleep(Duration::from_millis(5));
        // As much as a real device would have played by now.
        let due = (started.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE)) as u64;
        let mut chunk = vec![0.0; (due - pulled) as usize * CHANNELS];
        pulled = due;
        let count = feed.fill(&mut chunk, Duration::ZERO);
        heard.samples.extend_from_slice(&chunk[..count * CHANNELS]);
        if let Some(shown) = player.take_picture() {
            heard.pictures.push((player.position(), shown));
        }
    }
    heard
}

/// The next picture, waiting for it.
fn next_picture(player: &mut Player) -> Shown {
    let started = Instant::now();
    loop {
        if let Some(shown) = player.take_picture() {
            return shown;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no picture");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn film_sound(film: &Film, from: u64, samples: usize) -> Vec<f32> {
    let mut sound = vec![0.0; samples];
    film.sound().read(from, &mut sound).unwrap();
    sound
}

#[test]
fn a_film_plays_to_its_end_with_each_picture_at_its_time() {
    let (_editor, film) = two_clips("play");
    let mut player = Player::new(film.clone(), SMALL);
    assert!(!player.is_playing());

    player.play();
    let heard = listen(&mut player, |player| !player.is_playing());

    assert_eq!(player.position(), Duration::from_secs(2));
    assert_eq!(heard.samples.len(), film.samples() as usize * CHANNELS);
    assert!(heard.samples == film_sound(&film, 0, heard.samples.len()));
    // Pictures keep coming; a slow test machine without a graphics card loses some of them.
    // Whether every picture is shown is measured with `--measure`.
    assert!(
        heard.pictures.len() > 30,
        "{} pictures",
        heard.pictures.len()
    );
    for (clock, shown) in &heard.pictures {
        let frame = Film::frame_of(shown.time);
        assert_eq!(source_frame(shown), frame % 30, "at film picture {frame}");
        assert!(
            shown.time <= *clock + Duration::from_millis(1),
            "shown before its time"
        );
    }
    // Pictures keep up with the sound; a busy test machine may delay a few.
    let late = heard
        .pictures
        .iter()
        .filter(|(clock, shown)| clock.saturating_sub(shown.time) > Duration::from_millis(150))
        .count();
    assert!(late <= heard.pictures.len() / 10, "{late} pictures late");
    let statistics = player.statistics();
    assert_eq!(statistics.shown + statistics.dropped, 60);
}

/// A picture also counts as dropped if no other follows it, as at the end of the film.
#[test]
fn pictures_that_nobody_took_count_as_dropped() {
    let (_editor, film) = two_clips("dropped");
    let mut player = Player::new(film.clone(), SMALL);
    let feed = player.sound_feed();
    let mut chunk = vec![0.0; SAMPLE_RATE as usize / 100 * CHANNELS];
    let started = Instant::now();

    player.play();
    while player.is_playing() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "playback hangs"
        );
        feed.fill(&mut chunk, Duration::ZERO);
        std::thread::sleep(Duration::from_millis(5));
    }

    let statistics = player.statistics();
    assert_eq!((statistics.shown, statistics.dropped), (0, film.frames()));
}

#[test]
fn pausing_holds_the_clock_and_playing_goes_on_from_there() {
    let (_editor, film) = two_clips("pause");
    let mut player = Player::new(film.clone(), SMALL);
    player.play();
    let first = listen(&mut player, |player| {
        player.position() >= Duration::from_millis(700)
    });

    player.pause();
    let paused = player.position();
    let silence = listen(&mut player, {
        let started = Instant::now();
        move |_| started.elapsed() > Duration::from_millis(100)
    });

    assert!(silence.samples.is_empty());
    assert_eq!(player.position(), paused);
    assert_eq!(paused, first.pictures.last().unwrap().1.time);
    assert!(paused >= Duration::from_millis(600) && paused < Duration::from_millis(900));
    player.play();
    let rest = listen(&mut player, |player| !player.is_playing());
    // Nothing is left out: the second part begins where the clock stopped, which may be
    // a little before the last sample that the device already took.
    let from = (paused.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as u64;
    assert!(from as usize * CHANNELS <= first.samples.len());
    assert!(rest.samples == film_sound(&film, from, rest.samples.len()));
    assert_eq!(
        rest.samples.len(),
        (film.samples() - from) as usize * CHANNELS
    );
}

/// Plays for a while and then lets the sound run two pictures and more ahead of the last
/// one taken, as a window does between two redraws. Returns the time of that picture.
fn play_and_fall_behind(player: &mut Player) -> Duration {
    player.play();
    let before = player.position();
    // On a slow machine the sound can get this far while only the first picture is there.
    let heard = listen(player, |player| {
        player.position() >= before + Duration::from_millis(350)
            && player.shown_time() >= before + Duration::from_millis(200)
    });
    let feed = player.sound_feed();
    let mut chunk = vec![0.0; SAMPLE_RATE as usize / 5 * CHANNELS];
    feed.fill(&mut chunk, Duration::ZERO);
    std::thread::sleep(Duration::from_millis(100));
    heard.pictures.last().expect("no picture").1.time
}

/// So that a cut made there is a cut at the picture that is shown.
#[test]
fn a_pause_leaves_the_playhead_on_the_picture_that_is_shown() {
    let (_editor, film) = two_clips("pause_on_the_picture");
    let mut player = Player::new(film, SMALL);

    let shown = play_and_fall_behind(&mut player);
    assert_eq!(player.shown_time(), shown);
    player.pause();

    assert_eq!(player.position(), shown);
}

/// An edit pauses too.
#[test]
fn an_edit_during_playback_leaves_the_playhead_on_the_picture_that_is_shown() {
    let (mut editor, film) = two_clips("edit_on_the_picture");
    let mut player = Player::new(film, SMALL);

    let shown = play_and_fall_behind(&mut player);
    let split = editor.apply(Edit::Split { at: shown });
    assert!(split.is_ok(), "{split:?} at {shown:?}");
    player.set_film(editor.film());

    assert_eq!(player.position(), shown);
}

/// Without a picture since the last jump the screen still shows one from elsewhere.
#[test]
fn a_pause_before_the_first_picture_asks_for_the_one_at_the_playhead() {
    let (_editor, film) = two_clips("pause_at_once");
    let mut player = Player::new(film, SMALL);
    player.play();
    listen(&mut player, |player| {
        player.position() >= Duration::from_millis(100)
    });

    player.seek(Film::frame_time(40));
    player.pause();

    assert_eq!(player.position(), Film::frame_time(40));
    assert_eq!(next_picture(&mut player).time, Film::frame_time(40));
}

#[test]
fn a_click_shows_the_key_picture_at_once_and_then_the_exact_one() {
    let (_editor, film) = two_clips("click");
    let mut player = Player::new(film, SMALL);
    let time = Film::frame_time(30 + 17);

    player.seek(time);
    let first = next_picture(&mut player);
    let second = next_picture(&mut player);

    assert!(!first.exact && second.exact);
    assert_eq!(source_frame(&first), 0);
    assert_eq!(source_frame(&second), 17);
    assert_eq!(player.position(), time);
    assert!(!player.is_busy());
}

#[test]
fn dragging_shows_key_pictures_only() {
    let (_editor, film) = two_clips("drag");
    let mut player = Player::new(film, SMALL);

    player.scrub(Film::frame_time(17));
    let shown = next_picture(&mut player);

    assert!(!shown.exact);
    assert_eq!(source_frame(&shown), 0);
    std::thread::sleep(Duration::from_millis(100));
    assert!(player.take_picture().is_none());
    assert!(!player.is_busy());
}

#[test]
fn seeking_during_playback_goes_on_from_the_new_place() {
    let (_editor, film) = two_clips("seek_playing");
    let mut player = Player::new(film.clone(), SMALL);
    player.play();
    listen(&mut player, |player| {
        player.position() >= Duration::from_millis(200)
    });

    player.seek(Duration::from_millis(1500));
    assert!(player.is_playing());
    let heard = listen(&mut player, |player| !player.is_playing());

    let from = u64::from(SAMPLE_RATE) * 3 / 2;
    assert_eq!(
        heard.samples.len(),
        (film.samples() - from) as usize * CHANNELS
    );
    assert!(heard.samples == film_sound(&film, from, heard.samples.len()));
    for (_, shown) in &heard.pictures {
        assert!(shown.time >= Duration::from_millis(1500), "an old picture");
        assert_eq!(source_frame(shown), Film::frame_of(shown.time) % 30);
    }
}

#[test]
fn play_at_the_end_starts_again_from_the_beginning() {
    let (_editor, film) = two_clips("again");
    let mut player = Player::new(film.clone(), SMALL);
    player.seek(film.length());
    assert_eq!(player.position(), film.length());

    player.play();

    assert!(player.is_playing());
    assert_eq!(player.position(), Duration::ZERO);
}

#[test]
fn a_new_film_pauses_and_keeps_the_place() {
    let (mut editor, film) = two_clips("new_film");
    let mut player = Player::new(film, SMALL);
    player.seek(Duration::from_millis(500));
    player.play();
    let first = editor.layout().clips[0].source().unwrap().to_owned();
    editor.apply(Edit::AddMedia(first)).unwrap();

    player.set_film(editor.film());

    assert!(!player.is_playing());
    assert_eq!(player.length(), Duration::from_secs(3));
    assert!(player.position() >= Duration::from_millis(500));
}

#[test]
fn an_empty_film_does_not_play() {
    let editor = Editor::new().unwrap();
    let mut player = Player::new(editor.film(), SMALL);

    player.play();

    assert!(!player.is_playing());
}

#[test]
fn a_missing_original_is_shown_as_missing_and_stays_silent() {
    let (mut editor, _) = two_clips("missing_original");
    let data = common::folder("missing_original_data");
    let project = data.join("film.clint");
    editor.save_as(&project).unwrap();
    let second = editor.layout().clips[1].source().unwrap().to_owned();
    std::fs::remove_file(&second).unwrap();
    editor.open(&project).unwrap();
    let film = editor.film();
    let mut player = Player::new(film.clone(), SMALL);

    player.play();
    let heard = listen(&mut player, |player| !player.is_playing());

    assert_eq!(player.position(), Duration::from_secs(2));
    assert!(player.take_sound_error().is_none());
    let second_half = &heard.samples[heard.samples.len() / 2..];
    assert_eq!(common::sound::peak(second_half), 0.0);
    for (_, shown) in &heard.pictures {
        match &shown.picture {
            Ok(_) => assert!(shown.time < Duration::from_secs(1)),
            Err(error) => {
                assert_eq!(
                    *error,
                    PictureError::Missing {
                        path: second.clone()
                    }
                );
                assert!(shown.time >= Duration::from_secs(1));
            }
        }
    }
}

#[test]
fn another_project_starts_at_its_beginning() {
    let (mut editor, film) = two_clips("other_project");
    let data = common::folder("other_project_data");
    let project = data.join("film.clint");
    editor.save_as(&project).unwrap();
    let mut player = Player::new(film, SMALL);
    player.seek(Duration::from_millis(1500));
    player.play();

    editor.open(&project).unwrap();
    player.set_film(editor.film());

    assert!(!player.is_playing());
    assert_eq!(player.position(), Duration::ZERO);
    player.seek(Duration::from_millis(1500));
    next_picture(&mut player);
    let exact = next_picture(&mut player);
    assert_eq!(source_frame(&exact), 15);
}

#[test]
fn no_picture_of_the_old_film_appears_after_a_change() {
    let (mut editor, old) = two_clips("late_picture");
    let first = editor.layout().clips[0].id;
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
    let new = editor.film();
    let mut player = Player::new(old.clone(), SMALL);

    // The change arrives at different moments while the old picture is being made.
    for step in 0..40 {
        player.set_film(old.clone());
        player.show(Film::frame_time(1 + step % 25));
        std::thread::sleep(Duration::from_micros(250 * step));
        player.set_film(new.clone());

        while player.is_busy() {
            let late = player.take_picture();
            assert!(late.is_none(), "a picture of the old film at step {step}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn after_an_edit_the_exact_picture_follows_at_once() {
    let (_editor, film) = two_clips("show");
    let mut player = Player::new(film, SMALL);
    let time = Film::frame_time(30 + 17);

    player.show(time);
    let shown = next_picture(&mut player);

    assert!(shown.exact);
    assert_eq!(source_frame(&shown), 17);
    assert_eq!(player.position(), time);
    assert!(!player.is_busy());
}

#[test]
fn a_film_that_did_not_change_keeps_playing() {
    let (mut editor, film) = two_clips("unchanged");
    let mut player = Player::new(film, SMALL);
    player.play();

    assert!(!player.set_film(editor.film()));
    assert!(player.is_playing());

    let first = editor.layout().clips[0].id;
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
    assert!(player.set_film(editor.film()));
    assert!(!player.is_playing());
}

#[test]
fn a_new_aspect_ratio_changes_the_film_and_the_size_of_its_pictures() {
    let (mut editor, film) = two_clips("new_ratio");
    let mut player = Player::new(film, SMALL);
    player.show(Duration::ZERO);
    assert_eq!(next_picture(&mut player).picture.unwrap().size, SMALL);

    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Square))
        .unwrap();
    let size = editor.layout().aspect_ratio.size(180);
    player.set_size(size);
    assert!(player.set_film(editor.film()));
    player.show(Duration::ZERO);

    let picture = next_picture(&mut player).picture.unwrap();
    assert_eq!(picture.size, size);
}

#[test]
fn playback_goes_on_in_a_new_size() {
    let (_editor, film) = two_clips("resize_playing");
    let mut player = Player::new(film, SMALL);
    player.play();
    listen(&mut player, |player| {
        player.position() >= Duration::from_millis(300)
    });
    let half = Size {
        width: 160,
        height: 90,
    };

    player.set_size(half);
    let after = listen(&mut player, |player| !player.is_playing());

    let last = &after.pictures.last().expect("pictures").1;
    assert_eq!(last.picture.as_ref().unwrap().size, half);
}

#[test]
fn a_new_look_shows_at_once_while_playback_and_sound_go_on() {
    let (mut editor, film) = two_clips("look_playing");
    let mut player = Player::new(film.clone(), SMALL);
    player.play();
    let first = listen(&mut player, |player| {
        player.position() >= Duration::from_millis(400)
    });
    let clip = editor.layout().clips[0].id;
    let adjustments = Adjustments {
        brightness: 100,
        ..Adjustments::default()
    };
    editor
        .apply(Edit::SetAdjustments { clip, adjustments })
        .unwrap();

    let again = player.set_film(editor.film());

    // Nothing has to be asked for again: the playing film brings it.
    assert!(!again);
    assert!(player.is_playing());
    let rest = listen(&mut player, |player| {
        player.position() >= Duration::from_millis(900)
    });
    let mut samples = first.samples;
    samples.extend_from_slice(&rest.samples);
    assert!(samples == film_sound(&film, 0, samples.len()));
    let (_, last) = rest.pictures.last().unwrap();
    let frame = Film::frame_of(last.time);
    let found = common::colour_at(last.picture.as_ref().unwrap(), 160, 90)[0];
    assert!(found > grey(frame) + 30, "picture {frame} has grey {found}");
}

#[test]
fn a_new_look_while_paused_is_to_be_shown_again() {
    let (mut editor, film) = two_clips("look_paused");
    let mut player = Player::new(film, SMALL);
    let clip = editor.layout().clips[0].id;
    let effect = Some(Effect::Soft);
    editor.apply(Edit::SetEffect { clip, effect }).unwrap();

    assert!(player.set_film(editor.film()));
}

#[test]
fn a_changed_title_card_is_shown_anew() {
    let mut editor = Editor::new().unwrap();
    let card = |background| TitleCard {
        font: Default::default(),
        text: "Title".into(),
        style: TextStyle::Plain,
        background,
        colours: Default::default(),
        animation: Default::default(),
    };
    let edit = Edit::InsertTitleCard {
        playhead: Duration::ZERO,
        card: card(common::RED),
    };
    let Some(Item::Clip(clip)) = editor.apply(edit).unwrap() else {
        panic!("no clip was added");
    };
    let mut player = Player::new(editor.film(), SMALL);
    player.seek(Duration::ZERO);
    loop {
        let shown = next_picture(&mut player);
        if shown.exact {
            common::assert_colour(&shown.picture.unwrap(), 2, 2, common::RED);
            break;
        }
    }

    editor
        .apply(Edit::SetTitleCard {
            clip,
            card: card(common::BLUE),
        })
        .unwrap();

    assert!(player.set_film(editor.film()));
    player.show(Duration::ZERO);
    let shown = next_picture(&mut player);
    common::assert_colour(&shown.picture.unwrap(), 2, 2, common::BLUE);
}

/// Six clips of one second, so that there is time for the player to react.
fn long_film(name: &str) -> (Editor, Film) {
    let (mut editor, _) = two_clips(name);
    let clips = editor.layout().clips;
    for clip in clips.iter().cycle().take(4) {
        let source = clip.source().unwrap().to_owned();
        editor.apply(Edit::AddMedia(source)).unwrap();
    }
    let film = editor.film();
    (editor, film)
}

/// Plays on a window that is too slow: it takes a picture only every `every`.
fn listen_slowly(
    player: &mut Player,
    every: Duration,
    mut enough: impl FnMut(&Player) -> bool,
) -> Heard {
    let feed = player.sound_feed();
    let mut heard = Heard {
        samples: Vec::new(),
        pictures: Vec::new(),
    };
    let started = Instant::now();
    let mut taken = started;
    let mut pulled = 0u64;
    while !enough(player) {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "playback hangs"
        );
        std::thread::sleep(Duration::from_millis(5));
        let due = (started.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE)) as u64;
        let mut chunk = vec![0.0; (due - pulled) as usize * CHANNELS];
        pulled = due;
        let count = feed.fill(&mut chunk, Duration::ZERO);
        heard.samples.extend_from_slice(&chunk[..count * CHANNELS]);
        if taken.elapsed() >= every {
            taken = Instant::now();
            if let Some(shown) = player.take_picture() {
                heard.pictures.push((player.position(), shown));
            }
        }
    }
    heard
}

fn heights(heard: &Heard) -> Vec<u32> {
    let mut heights: Vec<u32> = heard
        .pictures
        .iter()
        .map(|(_, shown)| shown.picture.as_ref().unwrap().size.height)
        .collect();
    heights.dedup();
    heights
}

const SLOW: Duration = Duration::from_millis(100);

#[test]
fn a_slow_window_gets_smaller_pictures_while_the_sound_goes_on() {
    let (_editor, film) = long_film("adapt");
    let mut player = Player::new(film.clone(), SMALL);
    player.adapt_quality();
    player.play();

    let heard = listen_slowly(&mut player, SLOW, |player| !player.is_playing());

    assert_eq!(heights(&heard), [180, 120, 90]);
    assert!(heard.samples == film_sound(&film, 0, heard.samples.len()));
    assert_eq!(heard.samples.len(), film.samples() as usize * CHANNELS);
    // Every picture is still the one of its time.
    for (_, shown) in &heard.pictures {
        let picture = shown.picture.as_ref().unwrap();
        let grey = common::colour_at(picture, picture.size.width / 2, picture.size.height / 2)[0];
        assert_eq!(
            u64::from(grey.saturating_sub(13) / 6),
            Film::frame_of(shown.time) % 30
        );
    }
}

#[test]
fn a_paused_picture_is_shown_in_full_quality() {
    let (_editor, film) = long_film("adapt_pause");
    let mut player = Player::new(film, SMALL);
    player.adapt_quality();
    player.play();
    let heard = listen_slowly(&mut player, SLOW, |player| {
        player.position() >= Duration::from_secs(3)
    });
    assert_ne!(heights(&heard).last(), Some(&180));

    player.pause();
    let shown = next_picture(&mut player);

    assert!(shown.exact);
    assert_eq!(shown.picture.as_ref().unwrap().size, SMALL);
    assert_eq!(
        Film::frame_of(shown.time),
        Film::frame_of(player.position())
    );
    assert!(!player.is_busy());
}

#[test]
fn the_picture_at_the_end_of_the_film_is_shown_in_full_quality() {
    let (_editor, film) = long_film("adapt_end");
    let mut player = Player::new(film.clone(), SMALL);
    player.adapt_quality();
    player.play();
    listen_slowly(&mut player, SLOW, |player| !player.is_playing());

    let shown = next_picture(&mut player);

    assert!(shown.exact);
    assert_eq!(shown.picture.as_ref().unwrap().size, SMALL);
    assert_eq!(Film::frame_of(shown.time), film.frames() - 1);
}

#[test]
fn playback_ends_although_the_device_is_late_by_more_than_it_asks_for() {
    let mut editor = Editor::new().unwrap();
    let card = editor
        .apply(Edit::InsertTitleCard {
            playhead: Duration::ZERO,
            card: TitleCard::default(),
        })
        .unwrap();
    let Some(Item::Clip(clip)) = card else {
        unreachable!()
    };
    let length = Duration::from_millis(500);
    editor.apply(Edit::SetLength { clip, length }).unwrap();
    let mut player = Player::new(editor.film(), SMALL);
    let feed = player.sound_feed();

    player.play();
    let started = Instant::now();
    // It asks for 10 ms every 10 ms, and what it gets is heard 100 ms later.
    let mut chunk = vec![0.0; 480 * CHANNELS];
    while player.is_playing() {
        assert!(started.elapsed() < Duration::from_secs(5), "never ends");
        feed.fill(&mut chunk, Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(10));
        player.take_picture();
    }

    assert_eq!(player.position(), length);
}

#[test]
fn playing_on_after_a_drag_to_the_end_stays_at_the_end() {
    let (_editor, film) = two_clips("resume");
    let mut player = Player::new(film.clone(), SMALL);
    player.seek(film.length());

    player.resume();

    assert!(!player.is_playing());
    assert_eq!(player.position(), film.length());

    player.seek(film.length() / 2);
    player.resume();
    assert!(player.is_playing());
}
