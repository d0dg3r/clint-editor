//! Sounds laid over the clips, volume and fades: what is heard and where things lie.

mod common;

use common::sound::{peak, video_with_sound};
use editor::{
    CHANNELS, Edge, Edit, Editor, Item, Levels, PEAKS_PER_SECOND, SAMPLE_RATE, Size, SoundId,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SECOND: usize = SAMPLE_RATE as usize;

fn secs(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds)
}

/// A sound file, both channels alike, whose samples an `aevalsrc` expression gives.
fn sound_file(path: &Path, seconds: u32, expression: &str, rate: u32, codec: &str) -> PathBuf {
    let source = format!("aevalsrc='{expression}|{expression}':s={rate}:d={seconds}");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", &source, "-c:a", codec, "-y"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
    path.to_owned()
}

/// A sound file with a tone of `pitch` hertz at `volume` of full scale.
fn tone(path: &Path, seconds: u32, pitch: u32, volume: f32) -> PathBuf {
    let expression = format!("{volume}*sin(2*PI*{pitch}*t)");
    sound_file(path, seconds, &expression, 48_000, "pcm_s16le")
}

/// A video with a tone at half of full scale in both channels.
fn loud_video(path: &Path, seconds: u32) {
    let tone = "0.5*sin(2*PI*400*t)";
    let both = format!("{tone}|{tone}");
    video_with_sound(
        path,
        seconds,
        &both,
        48_000,
        &["-c:a", "pcm_s16le", "-f", "mov"],
    );
}

/// The left channel of the whole film.
fn whole(editor: &Editor) -> Vec<f32> {
    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    samples.into_iter().step_by(CHANNELS).collect()
}

/// The loudest sample in a tenth of a second from `at`.
fn loudness(samples: &[f32], at: f64) -> f32 {
    let from = (at * SECOND as f64) as usize;
    peak(&samples[from..from + SECOND / 10])
}

#[track_caller]
fn assert_loudness(samples: &[f32], at: f64, expected: f32) {
    let found = loudness(samples, at);
    assert!(
        (found - expected).abs() < 0.03,
        "at {at} s: {found}, expected {expected}"
    );
}

/// An editor with a silent video of `seconds` on the main track.
fn silent_film(dir: &Path, seconds: u32) -> Editor {
    let video = dir.join("silent.mp4");
    common::video(&video, (320, 180), seconds * 30, common::H264, |_, _, _| {
        common::RED
    });
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    editor
}

fn add_sound(editor: &mut Editor, path: PathBuf, at: f64) -> SoundId {
    match editor.apply(Edit::AddSound { path, at: secs(at) }) {
        Ok(Some(Item::Sound(id))) => id,
        other => panic!("no sound added: {other:?}"),
    }
}

#[test]
fn a_sound_starts_at_the_playhead_and_is_mixed_with_the_clips() {
    let dir = common::folder("mix_overlap");
    let video = dir.join("video.mp4");
    loud_video(&video, 3);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let quiet = tone(&dir.join("quiet.wav"), 1, 1000, 0.2);

    let id = add_sound(&mut editor, quiet, 1.0);

    let sound = &editor.layout().sounds[0];
    assert_eq!(
        (sound.id, sound.start, sound.length),
        (id, secs(1.0), secs(1.0))
    );
    let heard = whole(&editor);
    assert_loudness(&heard, 0.5, 0.5);
    assert_loudness(&heard, 2.5, 0.5);
    let together = loudness(&heard, 1.5);
    assert!(together > 0.6 && together < 0.72, "{together}");
}

#[test]
fn a_file_without_sound_is_not_added() {
    let dir = common::folder("mix_no_sound");
    let mut editor = silent_film(&dir, 1);
    let path = dir.join("silent.mp4");

    let error = editor
        .apply(Edit::AddSound {
            path: path.clone(),
            at: Duration::ZERO,
        })
        .unwrap_err();

    assert_eq!(
        error,
        editor::EditError::CannotOpen {
            path,
            reason: editor::OpenError::NoSound
        }
    );
    assert!(editor.layout().sounds.is_empty());
}

#[test]
fn sounds_keep_their_film_time_when_clips_change() {
    let dir = common::folder("mix_keep_time");
    let mut editor = silent_film(&dir, 2);
    let first = editor.layout().clips[0].id;
    editor
        .apply(Edit::AddMedia(dir.join("silent.mp4")))
        .unwrap();
    let beep = tone(&dir.join("beep.wav"), 1, 1000, 0.4);
    add_sound(&mut editor, beep, 2.5);

    editor
        .apply(Edit::MoveClips {
            clips: vec![first],
            to: 1,
        })
        .unwrap();
    assert_eq!(editor.layout().sounds[0].start, secs(2.5));
    editor.apply(Edit::Delete(vec![Item::Clip(first)])).unwrap();
    assert_eq!(editor.layout().sounds[0].start, secs(2.5));
}

#[test]
fn overlapping_sounds_get_further_lanes() {
    let dir = common::folder("mix_lanes");
    let mut editor = silent_film(&dir, 1);
    let second = tone(&dir.join("second.wav"), 2, 300, 0.2);
    for at in [0.0, 1.0, 2.0, 4.0] {
        add_sound(&mut editor, second.clone(), at);
    }

    let lanes =
        |editor: &Editor| -> Vec<usize> { editor.layout().sounds.iter().map(|s| s.lane).collect() };
    assert_eq!(lanes(&editor), [0, 1, 0, 0]);

    let id = editor.layout().sounds[3].id;
    editor
        .apply(Edit::MoveSound {
            sound: id,
            to: secs(1.5),
        })
        .unwrap();
    assert_eq!(lanes(&editor), [0, 1, 0, 2]);
}

#[test]
fn a_moved_and_trimmed_sound_plays_the_part_that_is_left_at_its_film_time() {
    let dir = common::folder("mix_trim");
    let mut editor = silent_film(&dir, 6);
    // Loud only from the second second of the file on.
    let steps = "if(lt(t,1),0.2,0.6)*sin(2*PI*500*t)";
    let path = sound_file(&dir.join("steps.wav"), 4, steps, 48_000, "pcm_s16le");
    let id = add_sound(&mut editor, path, 0.0);

    editor
        .apply(Edit::MoveSound {
            sound: id,
            to: secs(1.0),
        })
        .unwrap();
    editor
        .apply(Edit::TrimSound {
            sound: id,
            edge: Edge::Start,
            to: secs(0.5),
        })
        .unwrap();
    editor
        .apply(Edit::TrimSound {
            sound: id,
            edge: Edge::End,
            to: secs(3.0),
        })
        .unwrap();

    let sound = editor.layout().sounds[0].clone();
    assert_eq!((sound.start, sound.length), (secs(1.5), secs(2.5)));
    assert_eq!(sound.content, secs(0.5)..secs(3.0));
    let heard = whole(&editor);
    assert_loudness(&heard, 1.3, 0.0);
    assert_loudness(&heard, 1.6, 0.2);
    assert_loudness(&heard, 2.1, 0.6);
    assert_loudness(&heard, 3.8, 0.6);
    assert_loudness(&heard, 4.1, 0.0);
}

#[test]
fn one_drag_is_one_undo_step_and_a_deleted_sound_comes_back() {
    let dir = common::folder("mix_undo");
    let mut editor = silent_film(&dir, 2);
    let beep = tone(&dir.join("beep.wav"), 1, 1000, 0.4);
    let id = add_sound(&mut editor, beep, 0.0);

    for to in [0.2, 0.4, 0.6] {
        editor.begin_step();
        editor
            .apply(Edit::MoveSound {
                sound: id,
                to: secs(to),
            })
            .unwrap();
    }
    editor.end_step();
    editor.undo();
    assert_eq!(editor.layout().sounds[0].start, Duration::ZERO);

    editor.apply(Edit::Delete(vec![Item::Sound(id)])).unwrap();
    assert!(editor.layout().sounds.is_empty());
    editor.undo();
    assert_eq!(editor.layout().sounds[0].id, id);
}

#[test]
fn volume_and_fades_are_heard_for_sounds_and_clips() {
    let dir = common::folder("mix_levels");
    let video = dir.join("video.mp4");
    loud_video(&video, 4);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let clip = Item::Clip(editor.layout().clips[0].id);
    let levels = Levels {
        volume: 50,
        fade_in: secs(1.0),
        fade_out: secs(2.0),
        ..Levels::default()
    };

    editor
        .apply(Edit::SetLevels { item: clip, levels })
        .unwrap();

    assert_eq!(editor.layout().clips[0].levels, levels);
    let heard = whole(&editor);
    // Half of 0.5, halfway up, full, and halfway down.
    assert_loudness(&heard, 0.45, 0.125);
    assert_loudness(&heard, 1.5, 0.25);
    assert_loudness(&heard, 2.95, 0.125);
    assert!(loudness(&heard, 3.9) < 0.02);

    let muted = Levels {
        volume: 0,
        ..Levels::default()
    };
    editor
        .apply(Edit::SetLevels {
            item: clip,
            levels: muted,
        })
        .unwrap();
    assert_eq!(peak(&whole(&editor)), 0.0);

    let quiet = tone(&dir.join("quiet.wav"), 2, 1000, 0.2);
    let sound = Item::Sound(add_sound(&mut editor, quiet, 1.0));
    let louder = Levels {
        volume: 200,
        fade_in: secs(0.0),
        fade_out: secs(1.0),
        ..Levels::default()
    };
    editor
        .apply(Edit::SetLevels {
            item: sound,
            levels: louder,
        })
        .unwrap();
    let heard = whole(&editor);
    assert_loudness(&heard, 1.2, 0.4);
    assert_loudness(&heard, 2.45, 0.2);
}

#[test]
fn what_lies_past_the_end_is_not_heard_and_the_fade_out_ends_with_the_film() {
    let dir = common::folder("mix_end");
    let mut editor = silent_film(&dir, 2);
    let long = tone(&dir.join("long.wav"), 10, 500, 0.6);
    let id = add_sound(&mut editor, long, 0.0);
    let levels = Levels {
        fade_out: secs(1.0),
        ..Levels::default()
    };
    editor
        .apply(Edit::SetLevels {
            item: Item::Sound(id),
            levels,
        })
        .unwrap();

    let film = editor.film();
    assert_eq!(film.samples(), 2 * SECOND as u64);
    let mut samples = vec![1.0; 3 * SECOND * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    let left: Vec<f32> = samples.into_iter().step_by(CHANNELS).collect();

    assert_loudness(&left, 0.5, 0.6);
    assert_loudness(&left, 1.45, 0.3);
    assert_eq!(peak(&left[2 * SECOND..]), 0.0);
    assert_eq!(editor.layout().sounds[0].length, secs(10.0));
}

#[test]
fn a_loud_mix_is_turned_down_without_being_distorted() {
    let dir = common::folder("mix_loud");
    let mut editor = silent_film(&dir, 3);
    let loud = tone(&dir.join("loud.wav"), 1, 100, 0.9);
    // Three at once from the second second: 2.7 times full scale.
    for _ in 0..3 {
        add_sound(&mut editor, loud.clone(), 1.0);
    }
    let soft = tone(&dir.join("soft.wav"), 1, 100, 0.5);
    add_sound(&mut editor, soft, 0.0);

    let heard = whole(&editor);

    // Alone, the soft one is as it was recorded.
    assert_loudness(&heard, 0.3, 0.5);
    let steady = &heard[SECOND + SECOND / 4..SECOND + 3 * SECOND / 4];
    assert!(peak(steady) <= 0.981, "{}", peak(steady));
    assert!(peak(steady) > 0.95, "{}", peak(steady));
    // Still a pure tone: cut off peaks would flatten it.
    let rms = (steady.iter().map(|s| s * s).sum::<f32>() / steady.len() as f32).sqrt();
    let ratio = peak(steady) / rms;
    assert!((ratio - std::f32::consts::SQRT_2).abs() < 0.02, "{ratio}");
    assert!(peak(&heard) <= 0.981);

    // In pieces as at once, also around where the gain changes.
    let mut sound = editor.film().sound();
    let pieces: Vec<f32> = (0..3 * SECOND as u64 / 700)
        .flat_map(|piece| {
            let mut samples = vec![0.0; 700 * CHANNELS];
            sound.read(piece * 700, &mut samples).unwrap();
            samples.into_iter().step_by(CHANNELS).collect::<Vec<_>>()
        })
        .collect();
    let different = heard.iter().zip(&pieces).position(|(a, b)| a != b);
    assert_eq!(different, None);
    // No jumps: a 100 Hz tone moves little from one sample to the next.
    let jump = heard
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(jump < 0.05, "{jump}");
}

#[test]
fn sounds_are_kept_with_the_project_and_a_missing_one_can_be_found_again() {
    let dir = common::folder("mix_reopen");
    let (data, project) = (dir.join("data"), dir.join("film.clint"));
    let beep = tone(&dir.join("beep.wav"), 2, 1000, 0.4);
    let mut editor = silent_film(&dir, 3);
    editor.resume(&data).unwrap();
    // `resume` starts over, with the saved project that has no name.
    editor
        .apply(Edit::AddMedia(dir.join("silent.mp4")))
        .unwrap();
    let id = add_sound(&mut editor, beep.clone(), 1.0);
    let levels = Levels {
        volume: 70,
        fade_in: secs(0.5),
        fade_out: secs(0.25),
        ..Levels::default()
    };
    editor
        .apply(Edit::SetLevels {
            item: Item::Sound(id),
            levels,
        })
        .unwrap();
    editor.save_as(&project).unwrap();
    let saved = editor.layout().sounds;
    drop(editor);

    let mut editor = Editor::new().unwrap();
    editor.open(&project).unwrap();
    assert_eq!(editor.layout().sounds, saved);
    assert!(editor.missing().is_empty());

    let moved = dir.join("moved.wav");
    std::fs::rename(&beep, &moved).unwrap();
    editor.open(&project).unwrap();
    assert_eq!(editor.missing(), std::slice::from_ref(&beep));
    assert_eq!(peak(&whole(&editor)), 0.0);
    editor
        .apply(Edit::Relocate {
            from: beep,
            to: moved.clone(),
        })
        .unwrap();
    assert_eq!(editor.layout().sounds[0].source, moved);
    assert!(peak(&whole(&editor)) > 0.2);
}

#[test]
fn a_change_of_volume_is_heard_while_playing_without_a_restart() {
    let dir = common::folder("mix_live");
    let mut editor = silent_film(&dir, 5);
    let long = tone(&dir.join("long.wav"), 5, 500, 0.6);
    let id = add_sound(&mut editor, long, 0.0);
    let size = Size {
        width: 64,
        height: 36,
    };
    let mut player = editor::Player::new(editor.film(), size);
    let feed = player.sound_feed();
    let pull = || {
        let mut samples = vec![0.0; 480 * CHANNELS];
        let count = feed.fill(&mut samples, Duration::ZERO);
        std::thread::sleep(Duration::from_millis(10));
        samples[..count * CHANNELS].to_vec()
    };
    player.play();
    let mut before = Vec::new();
    for _ in 0..500 {
        before.extend(pull());
        if before.len() > SECOND / 2 {
            break;
        }
    }
    assert!((peak(&before) - 0.6).abs() < 0.03, "{}", peak(&before));
    let at = player.position();

    let levels = Levels {
        volume: 50,
        ..Levels::default()
    };
    editor
        .apply(Edit::SetLevels {
            item: Item::Sound(id),
            levels,
        })
        .unwrap();
    assert!(!player.set_film(editor.film()), "the picture is the same");
    assert!(player.is_playing());
    let after: Vec<f32> = (0..40).flat_map(|_| pull()).collect();

    // At most the little that was kept is still loud.
    let settled = &after[after.len() / 2..];
    assert!((peak(settled) - 0.3).abs() < 0.03, "{}", peak(settled));
    assert!(player.position() > at);
}

#[test]
fn a_waveform_follows_the_loudness_of_the_file() {
    let dir = common::folder("mix_waveform");
    let beep = "0.8*sin(2*PI*1000*t)*between(t,1,2)";
    let beep = sound_file(&dir.join("beep.m4a"), 3, beep, 44_100, "aac");
    let editor = Editor::new().unwrap();

    let waveform = editor.waveforms().of(&beep).unwrap();

    let second = PEAKS_PER_SECOND as usize;
    assert!(
        waveform.peaks.len().abs_diff(3 * second) <= 5,
        "{}",
        waveform.peaks.len()
    );
    assert!(peak(&waveform.peaks[..second * 9 / 10]) < 0.05);
    assert!(peak(&waveform.peaks[second * 12 / 10..second * 18 / 10]) > 0.7);
    assert!(peak(&waveform.peaks[second * 22 / 10..]) < 0.05);
}

#[test]
fn the_exported_film_has_the_same_mix() {
    let dir = common::folder("mix_export");
    let video = dir.join("video.mp4");
    loud_video(&video, 2);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let loud = tone(&dir.join("loud.wav"), 1, 400, 0.9);
    add_sound(&mut editor, loud.clone(), 1.0);
    let preview = whole(&editor);
    let target = dir.join("film.mp4");

    let never = std::sync::atomic::AtomicBool::new(false);
    let ffmpeg = std::path::Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    editor
        .export(&target)
        .with_ffmpeg(ffmpeg)
        .run(&never, |_| {})
        .unwrap();

    let decoded = common::tool("ffmpeg")
        .arg("-i")
        .arg(&target)
        .args([
            "-map", "0:a", "-f", "f32le", "-ac", "2", "-ar", "48000", "-",
        ])
        .output()
        .unwrap();
    let exported: Vec<f32> = decoded
        .stdout
        .as_chunks::<{ 4 * CHANNELS }>()
        .0
        .iter()
        .map(|frame| f32::from_le_bytes(frame[..4].try_into().unwrap()))
        .collect();
    for at in [0.45, 1.45] {
        let (heard, written) = (loudness(&preview, at), loudness(&exported, at));
        assert!(
            (heard - written).abs() < 0.05,
            "at {at} s: {heard} and {written}"
        );
    }
    assert!(peak(&exported) < 1.0);

    std::fs::remove_file(&loud).unwrap();
    let error = editor.export(&target).run(&never, |_| {}).unwrap_err();
    assert_eq!(error, editor::ExportError::Missing { paths: vec![loud] });
}

#[test]
fn a_split_clip_keeps_the_fade_in_in_front_and_the_fade_out_behind() {
    let dir = common::folder("mix_split");
    let video = dir.join("video.mp4");
    loud_video(&video, 4);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let clip = Item::Clip(editor.layout().clips[0].id);
    let levels = Levels {
        volume: 50,
        fade_in: secs(1.0),
        fade_out: secs(1.0),
        ..Levels::default()
    };
    editor
        .apply(Edit::SetLevels { item: clip, levels })
        .unwrap();
    let unsplit = whole(&editor);

    editor.apply(Edit::Split { at: secs(2.0) }).unwrap();

    let clips = editor.layout().clips;
    assert_eq!(
        clips[0].levels,
        Levels {
            fade_out: Duration::ZERO,
            ..levels
        }
    );
    assert_eq!(
        clips[1].levels,
        Levels {
            fade_in: Duration::ZERO,
            ..levels
        }
    );
    let split = whole(&editor);
    for at in [0.45, 1.5, 1.95, 2.0, 2.5, 3.45] {
        let (before, after) = (loudness(&unsplit, at), loudness(&split, at));
        assert!(
            (before - after).abs() < 0.02,
            "at {at} s: {before} and {after}"
        );
    }
}

#[test]
fn a_trimmed_video_is_heard_from_where_it_begins() {
    let dir = common::folder("mix_trimmed_video");
    let video = dir.join("video.mp4");
    let steps = "if(lt(t,1),0.2,0.6)*sin(2*PI*500*t)";
    let both = format!("{steps}|{steps}");
    video_with_sound(
        &video,
        2,
        &both,
        48_000,
        &["-c:a", "pcm_s16le", "-f", "mov"],
    );
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let clip = editor.layout().clips[0].id;

    editor
        .apply(Edit::Trim {
            clip,
            edge: Edge::Start,
            to: secs(1.0),
        })
        .unwrap();

    assert_loudness(&whole(&editor), 0.0, 0.6);
}

#[test]
fn sound_files_added_with_others_start_at_the_playhead_and_undo_with_them() {
    let dir = common::folder("mix_add_files");
    let mut editor = silent_film(&dir, 2);
    let first = tone(&dir.join("first.wav"), 1, 300, 0.2);
    let second = tone(&dir.join("second.wav"), 1, 500, 0.2);
    let video = dir.join("silent.mp4");

    let added = editor.add_files(&[first.clone(), video, second], secs(0.5));

    assert!(added.refused.is_empty(), "{:?}", added.refused);
    let layout = editor.layout();
    let starts: Vec<Duration> = layout.sounds.iter().map(|sound| sound.start).collect();
    assert_eq!(starts, [secs(0.5), secs(0.5)]);
    assert_eq!(layout.clips.len(), 2);
    editor.undo();
    assert!(editor.layout().sounds.is_empty());
    assert_eq!(editor.layout().clips.len(), 1);
}

#[test]
fn the_sound_of_a_video_can_be_added_as_a_sound() {
    let dir = common::folder("mix_add_sounds");
    let mut editor = silent_film(&dir, 2);
    let video = dir.join("video.mp4");
    loud_video(&video, 1);

    let added = editor.add_sounds(&[video, dir.join("silent.mp4")], secs(0.5));

    assert_eq!(added.items.len(), 1);
    assert_eq!(added.refused.len(), 1);
    assert_eq!(editor.layout().clips.len(), 1);
    assert_loudness(&whole(&editor), 1.0, 0.5);
}

#[test]
fn a_change_of_sounds_asks_for_no_new_picture_and_is_no_change_of_looks() {
    let dir = common::folder("mix_not_seen");
    let mut editor = silent_film(&dir, 5);
    let size = Size {
        width: 64,
        height: 36,
    };
    let mut player = editor::Player::new(editor.film(), size);
    player.show(secs(1.0));

    let id = add_sound(&mut editor, tone(&dir.join("a.wav"), 2, 500, 0.5), 0.0);
    assert!(!player.set_film(editor.film()));
    player.play();
    let to = secs(2.0);
    editor.apply(Edit::MoveSound { sound: id, to }).unwrap();
    assert!(!player.set_film(editor.film()));
    assert!(player.is_playing());
}

#[test]
fn a_mono_file_keeps_its_level_on_both_sides() {
    let dir = common::folder("mixing_mono");
    let mono = dir.join("mono.wav");
    let status = common::tool("ffmpeg")
        .args([
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='0.5*sin(2*PI*400*t)':s=48000:d=2",
        ])
        .args(["-c:a", "pcm_s16le", "-y"])
        .arg(&mono)
        .status()
        .unwrap();
    assert!(status.success());
    let stereo = tone(&dir.join("stereo.wav"), 2, 400, 0.5);
    let mut editor = silent_film(&dir, 6);
    add_sound(&mut editor, mono.clone(), 0.0);
    add_sound(&mut editor, stereo, 3.0);

    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();

    let side = |at: usize, side: usize| {
        let from = at * SECOND * CHANNELS;
        let tenth = &samples[from..from + SECOND / 10 * CHANNELS];
        tenth
            .iter()
            .skip(side)
            .step_by(CHANNELS)
            .fold(0.0f32, |peak, s| peak.max(s.abs()))
    };
    for at in [1, 4] {
        for channel in 0..CHANNELS {
            let found = side(at, channel);
            assert!((found - 0.5).abs() < 0.005, "{found} at {at} s");
        }
    }

    // Several loud ones together are turned down, never over the top.
    for _ in 0..4 {
        add_sound(&mut editor, mono.clone(), 0.0);
    }
    let together = whole(&editor);
    let loudest = peak(&together);
    assert!(loudest > 0.9 && loudest <= 0.98, "{loudest}");
}
