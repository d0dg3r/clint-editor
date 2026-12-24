//! When the preview composes smaller pictures, and when it goes back.

use editor::{PreviewQuality, Size};

const FULL: Size = Size {
    width: 1920,
    height: 1080,
};

/// Plays `pictures` film pictures, of which every `every`th is not shown (0 for none).
/// Returns the heights the preview was composed in along the way, without repetitions.
fn play(quality: &mut PreviewQuality, pictures: u64, every: u64) -> Vec<u32> {
    let mut heights = vec![quality.reduce(FULL).height];
    let mut frame = 0;
    while frame < pictures {
        let dropped = u64::from(every > 0 && frame % every == 0);
        frame += 1 + dropped;
        quality.picture(dropped);
        let height = quality.reduce(FULL).height;
        if heights.last() != Some(&height) {
            heights.push(height);
        }
    }
    heights
}

#[test]
fn smooth_playback_stays_in_full_quality() {
    let mut quality = PreviewQuality::default();
    assert_eq!(play(&mut quality, 3000, 0), [1080]);
    assert_eq!(quality.reduce(FULL), FULL);
}

#[test]
fn dropped_pictures_lower_the_resolution_step_by_step() {
    let mut quality = PreviewQuality::default();
    assert_eq!(play(&mut quality, 600, 3), [1080, 720, 540]);
    let lowest = Size {
        width: 960,
        height: 540,
    };
    assert_eq!(quality.reduce(FULL), lowest);
}

/// The notebook of the prototype dropped 1.7 % with 1080p: more than the 1 % allowed.
#[test]
fn a_few_drops_above_the_limit_are_enough() {
    let mut quality = PreviewQuality::default();
    assert_eq!(play(&mut quality, 320, 59), [1080, 720]);
}

/// Such as at a cut where a file has to be opened.
#[test]
fn a_single_stall_lowers_nothing() {
    let mut quality = PreviewQuality::default();
    play(&mut quality, 100, 0);
    quality.picture(30);
    assert_eq!(play(&mut quality, 3000, 0), [1080]);
}

/// Decoders start up and the sound device settles.
#[test]
fn what_is_lost_right_after_a_start_does_not_count() {
    let mut quality = PreviewQuality::default();
    for _ in 0..20 {
        quality.start();
        for _ in 0..5 {
            quality.picture(1);
        }
    }
    assert_eq!(quality.reduce(FULL), FULL);
}

#[test]
fn the_resolution_is_raised_again_once_playback_runs_smoothly() {
    let mut quality = PreviewQuality::default();
    play(&mut quality, 600, 3);
    assert_eq!(play(&mut quality, 900, 0), [540, 720, 1080]);
}

/// A weak machine that is smooth with small pictures only must not go up and down all the
/// time: each failed try makes it wait longer for the next.
#[test]
fn a_failed_try_to_raise_is_not_repeated_soon() {
    let mut quality = PreviewQuality::default();
    let mut switches = Vec::new();
    let mut height = 1080;
    // Half an hour in which 1080p drops every tenth picture and 720p none.
    let mut frame = 0;
    while frame < 30 * 60 * 30 {
        let dropped = u64::from(height == 1080 && frame % 10 == 0);
        frame += 1 + dropped;
        quality.picture(dropped);
        let now = quality.reduce(FULL).height;
        if now != height {
            height = now;
            switches.push(frame);
        }
    }
    // Without waiting longer it would be over 300.
    assert!(switches.len() <= 24, "{} switches", switches.len());
    let waits: Vec<u64> = switches.windows(2).map(|pair| pair[1] - pair[0]).collect();
    // The longest wait is minutes, not seconds.
    assert!(waits.iter().any(|&wait| wait > 30 * 120), "{waits:?}");
    assert_eq!(height, 720);
}

#[test]
fn reduced_sizes_are_even() {
    let mut quality = PreviewQuality::default();
    play(&mut quality, 320, 3);
    let size = quality.reduce(Size {
        width: 320,
        height: 180,
    });
    assert_eq!((size.width % 2, size.height % 2), (0, 0));
}
