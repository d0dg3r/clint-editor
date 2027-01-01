//! Bringing clips and sounds to the same loudness. The loudness of what is heard is measured
//! with the `ebur128` filter of the `ffmpeg` program, over the mix of the film.

mod common;

use common::sound::{added_sound, sound_file, video_file};
use common::{ms, started};
use editor::{
    CHANNELS, Edge, Edit, Editor, ExportError, Item, Levels, NoiseReduction, SoundId, Speed,
};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const SECOND: usize = 48_000;

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// Noise that comes and goes like syllables, `level` of full scale at its loudest.
fn speech(level: f32) -> String {
    format!("{level}*(2*random(0)-1)*(0.55+0.45*sin(2*PI*4*t))")
}

/// The mix of the film, once everything is measured.
fn heard(editor: &Editor) -> Vec<f32> {
    editor.loudness().wait();
    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    samples
}

/// Integrated loudness in LUFS and true peak in dBFS of a piece of the mix, from `from` to
/// `to` seconds, as `ffmpeg` measures them.
fn measured(samples: &[f32], from: usize, to: usize) -> (f64, f64) {
    let piece = &samples[from * SECOND * CHANNELS..to * SECOND * CHANNELS];
    let mut child = common::tool("ffmpeg")
        .args(["-loglevel", "info", "-nostats"])
        .args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "-"])
        .args([
            "-af",
            "ebur128=peak=true:framelog=verbose",
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let bytes: Vec<u8> = piece.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&bytes).unwrap());
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    let summary = &said[said.rfind("Summary:").expect("no summary")..];
    let number = |after: &str| {
        let line = summary
            .lines()
            .find(|l| l.trim().starts_with(after))
            .unwrap();
        line.split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    (number("I:"), number("Peak:"))
}

fn even_all(editor: &mut Editor) {
    editor.apply(Edit::EvenLoudness { on: true }).unwrap();
}

fn even_sound(editor: &mut Editor, sound: SoundId) {
    let levels = Levels {
        even: true,
        ..editor.layout().sound(sound).unwrap().levels
    };
    let item = Item::Sound(sound);
    editor.apply(Edit::SetLevels { item, levels }).unwrap();
}

/// A film of two videos with very different loudness, ten seconds each.
fn quiet_and_loud(dir: &Path) -> Editor {
    let quiet = video_file(&dir.join("quiet.mov"), 10, &speech(0.04));
    let loud = video_file(&dir.join("loud.mov"), 10, &speech(0.8));
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(quiet)).unwrap();
    editor.apply(Edit::AddMedia(loud)).unwrap();
    editor
}

#[test]
fn two_recordings_of_very_different_level_become_about_equally_loud() {
    let dir = common::folder("loudness_equal");
    let mut editor = quiet_and_loud(&dir);
    let before = heard(&editor);
    let apart = measured(&before, 10, 20).0 - measured(&before, 0, 10).0;
    assert!(apart > 20.0, "{apart}");

    even_all(&mut editor);

    let after = heard(&editor);
    let (quiet, quiet_peak) = measured(&after, 0, 10);
    let (loud, loud_peak) = measured(&after, 10, 20);
    println!("quiet {quiet} LUFS {quiet_peak} dBTP, loud {loud} LUFS {loud_peak} dBTP");
    assert!((quiet - loud).abs() < 1.0, "{quiet} and {loud}");
    assert!((loud + 18.0).abs() < 1.0, "{loud}");
    assert!(quiet_peak < 0.0 && loud_peak < 0.0);
}

#[test]
fn the_volume_still_applies_on_top() {
    let dir = common::folder("loudness_volume");
    let mut editor = quiet_and_loud(&dir);
    even_all(&mut editor);
    let even = measured(&heard(&editor), 0, 10).0;

    let clip = editor.layout().clips[0].clone();
    let levels = Levels {
        volume: 50,
        ..clip.levels
    };
    let item = Item::Clip(clip.id);
    editor.apply(Edit::SetLevels { item, levels }).unwrap();

    let halved = measured(&heard(&editor), 0, 10).0;
    assert!((even - halved - 6.0).abs() < 0.3, "{even} then {halved}");
}

#[test]
fn a_recording_with_high_peaks_is_not_raised_over_full_scale() {
    let dir = common::folder("loudness_peaks");
    // Quiet speech with a short click of nearly full scale.
    let clicks = format!("{}+0.7*between(t,5,5.002)", speech(0.03));
    let video = video_file(&dir.join("click.mov"), 10, &clicks);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    even_all(&mut editor);

    let (loudness, peak) = measured(&heard(&editor), 0, 10);

    assert!(peak <= -0.8, "{peak} dBTP");
    assert!(loudness < -18.0, "{loudness}");
}

#[test]
fn silence_and_faint_noise_are_not_raised() {
    let dir = common::folder("loudness_silence");
    for (name, expression) in [("silent", "0".to_owned()), ("faint", speech(0.0015))] {
        let video = video_file(&dir.join(format!("{name}.mov")), 5, &expression);
        let mut editor = Editor::new().unwrap();
        editor.apply(Edit::AddMedia(video)).unwrap();
        let before = heard(&editor);

        even_all(&mut editor);

        assert!(heard(&editor) == before, "{name} was changed");
    }
}

#[test]
fn only_the_used_part_of_a_source_counts_and_trimming_keeps_it_right() {
    let dir = common::folder("loudness_used");
    // Loud for the first ten seconds, quiet for the last ten.
    let expression = format!("if(lt(t,10),{},{})", speech(0.8), speech(0.05));
    let video = video_file(&dir.join("both.mov"), 20, &expression);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let clip = editor.layout().clips[0].id;
    let trim = |editor: &mut Editor, to| {
        let edge = Edge::Start;
        editor.apply(Edit::Trim { clip, edge, to }).unwrap();
    };
    trim(&mut editor, secs(11));
    even_all(&mut editor);

    let quiet_part = measured(&heard(&editor), 0, 9).0;
    assert!((quiet_part + 18.0).abs() < 1.0, "{quiet_part}");

    // With the loud part back the whole is turned down to the level.
    trim(&mut editor, Duration::ZERO);
    let whole = heard(&editor);
    let (loud, quiet) = (measured(&whole, 0, 10).0, measured(&whole, 10, 20).0);
    assert!((loud + 18.0).abs() < 1.5, "{loud}");
    assert!(loud - quiet > 15.0, "{loud} and {quiet}");
}

#[test]
fn a_split_and_a_change_of_speed_leave_the_film_without_a_jump() {
    let dir = common::folder("loudness_split");
    let expression = format!("if(lt(t,6),{},{})", speech(0.5), speech(0.05));
    let video = video_file(&dir.join("both.mov"), 12, &expression);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    even_all(&mut editor);
    let before = heard(&editor);

    editor.apply(Edit::Split { at: secs(6) }).unwrap();

    assert!(heard(&editor) == before, "the split changed the film");

    // Played faster, the part is evened by as much as before.
    let second = editor.layout().clips[1].id;
    let gain = |editor: &mut Editor, end: usize| {
        let even = measured(&heard(editor), 6, end).0;
        editor.apply(Edit::EvenLoudness { on: false }).unwrap();
        let plain = measured(&heard(editor), 6, end).0;
        assert!(editor.undo());
        even - plain
    };
    let was = gain(&mut editor, 12);
    let speed = Speed::Double;
    editor
        .apply(Edit::SetSpeed {
            clip: second,
            speed,
        })
        .unwrap();
    let is = gain(&mut editor, 9);
    assert!((was - is).abs() < 0.2, "{was} then {is}");
}

#[test]
fn switching_all_clips_is_one_step() {
    let dir = common::folder("loudness_step");
    let mut editor = quiet_and_loud(&dir);
    let before = heard(&editor);
    even_all(&mut editor);
    let after = heard(&editor);
    let even = |editor: &Editor| {
        let clips = editor.layout().clips;
        clips
            .iter()
            .map(|clip| clip.levels.even)
            .collect::<Vec<_>>()
    };
    assert_eq!(even(&editor), [true, true]);

    assert!(editor.undo());
    assert_eq!(even(&editor), [false, false]);
    assert!(heard(&editor) == before);

    assert!(editor.redo());
    assert_eq!(even(&editor), [true, true]);
    assert!(heard(&editor) == after);
}

#[test]
fn saving_and_opening_keeps_it_and_nothing_is_measured_again() {
    let dir = common::folder("loudness_saved");
    let data = dir.join("data");
    let video = video_file(&dir.join("quiet.mov"), 5, &speech(0.04));
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(video.clone())).unwrap();
    even_all(&mut editor);
    let before = heard(&editor);
    editor.finish_saving().unwrap();
    drop(editor);

    let editor = started(&data);

    assert!(editor.layout().clips[0].levels.even);
    let film = editor.film();
    assert!(!editor.loudness().is_measuring(&video));
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    assert!(samples == before);
}

#[test]
fn a_changed_source_is_measured_again() {
    let dir = common::folder("loudness_changed");
    let data = dir.join("data");
    let video = video_file(&dir.join("take.mov"), 5, &speech(0.04));
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(video.clone())).unwrap();
    even_all(&mut editor);
    heard(&editor);
    editor.finish_saving().unwrap();
    drop(editor);
    // Recorded again under the same name, much louder.
    video_file(&video, 6, &speech(0.8));

    let editor = started(&data);

    let loud = measured(&heard(&editor), 0, 5).0;
    assert!((loud + 18.0).abs() < 1.0, "{loud}");
}

#[test]
fn an_export_waits_for_the_measurement() {
    let dir = common::folder("loudness_export");
    // A tone that comes and goes, which the encoder of the film does not make quieter.
    let tone = "0.04*sin(2*PI*1000*t)*(0.55+0.45*sin(2*PI*4*t))";
    let quiet = video_file(&dir.join("quiet.mov"), 20, tone);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(quiet)).unwrap();
    even_all(&mut editor);

    // Without waiting.
    let film = dir.join("film.mp4");
    let cancel = std::sync::atomic::AtomicBool::new(false);
    editor
        .export(&film)
        .with_ffmpeg(common::tool("ffmpeg").get_program())
        .run(&cancel, |_| {})
        .unwrap();

    let decoded = common::tool("ffmpeg")
        .arg("-i")
        .arg(&film)
        .args(["-vn", "-f", "f32le", "-ar", "48000", "-ac", "2", "-"])
        .output()
        .unwrap();
    let samples: Vec<f32> = (decoded.stdout.as_chunks::<4>().0.iter())
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    let loudness = measured(&samples, 0, 19).0;
    assert!((loudness + 18.0).abs() < 1.0, "{loudness}");
}

#[test]
fn a_sound_can_be_evened_too_and_so_can_a_copy() {
    let dir = common::folder("loudness_sound");
    let quiet = sound_file(&dir.join("quiet.wav"), 5, &speech(0.04));
    let video = video_file(&dir.join("silent.mov"), 20, "0");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let sound = added_sound(&mut editor, quiet, Duration::ZERO);

    even_sound(&mut editor, sound);
    let items = vec![Item::Sound(sound)];
    editor
        .apply(Edit::CopyTo {
            items,
            at: ms(10_000),
        })
        .unwrap();

    let after = heard(&editor);
    let (first, second) = (measured(&after, 0, 5).0, measured(&after, 10, 15).0);
    assert!((first + 18.0).abs() < 1.0, "{first}");
    assert!((first - second).abs() < 0.1, "{first} and {second}");
}

#[test]
fn cutting_a_moment_out_of_a_recording_leaves_no_step_in_loudness() {
    let dir = common::folder("loudness_cut_out");
    let expression = format!("if(lt(t,6),{},{})", speech(0.5), speech(0.1));
    let video = video_file(&dir.join("both.mov"), 12, &expression);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    even_all(&mut editor);
    let before = heard(&editor);

    editor.apply(Edit::Split { at: secs(5) }).unwrap();
    editor.apply(Edit::Split { at: secs(7) }).unwrap();
    let middle = Item::Clip(editor.layout().clips[1].id);
    editor.apply(Edit::Delete(vec![middle])).unwrap();

    // Both rests are heard as loud as before: the one measure still spans both.
    let after = heard(&editor);
    let (first, was_first) = (measured(&after, 0, 5).0, measured(&before, 0, 5).0);
    let (rest, was_rest) = (measured(&after, 5, 10).0, measured(&before, 7, 12).0);
    assert!((first - was_first).abs() < 1.0, "{was_first} then {first}");
    assert!((rest - was_rest).abs() < 1.0, "{was_rest} then {rest}");
}

#[test]
fn a_project_from_before_opens_with_everything_as_recorded() {
    let dir = common::folder("loudness_older");
    let data = dir.join("data");
    let video = video_file(&dir.join("quiet.mov"), 5, &speech(0.04));
    let project = dir.join("film.clint");
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(video)).unwrap();
    editor.save_as(&project).unwrap();
    let recorded = heard(&editor);
    drop(editor);
    let text = std::fs::read_to_string(&project).unwrap();
    let older = text.replace("\"version\": 6", "\"version\": 5");
    assert!(!older.contains("\"even\""), "{older}");
    std::fs::write(&project, older).unwrap();

    let mut editor = started(&data);
    editor.open(&project).unwrap();

    assert!(!editor.layout().clips[0].levels.even);
    assert!(heard(&editor) == recorded);
}

/// The part of the mix between two times, in seconds.
fn part(samples: &[f32], from: usize, to: usize) -> &[f32] {
    &samples[from * SECOND * CHANNELS..to * SECOND * CHANNELS]
}

#[test]
fn steady_noise_is_not_raised() {
    let dir = common::folder("loudness_steady");
    // About -40 LUFS, well above what counts as silence.
    let video = video_file(&dir.join("noise.mov"), 10, "0.017*(2*random(0)-1)");
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let before = heard(&editor);

    even_all(&mut editor);

    let after = measured(&heard(&editor), 0, 10).0;
    let was = measured(&before, 0, 10).0;
    assert!((after - was).abs() < 0.1, "{was} then {after}");
}

/// A recording of twelve seconds that is loud for six and quiet for six, split there and
/// evened: both halves have the measure of the whole.
fn two_halves(dir: &Path) -> Editor {
    let expression = format!("if(lt(t,6),{},{})", speech(0.5), speech(0.05));
    let video = video_file(&dir.join("both.mov"), 12, &expression);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    even_all(&mut editor);
    editor.apply(Edit::Split { at: secs(6) }).unwrap();
    editor
}

#[test]
fn nothing_done_to_one_piece_changes_how_loud_another_is() {
    let dir = common::folder("loudness_apart");
    let mut editor = two_halves(&dir);
    let before = heard(&editor);
    let clip = editor.layout().clips[1].id;

    let (edge, to) = (Edge::End, secs(9));
    editor.apply(Edit::Trim { clip, edge, to }).unwrap();

    let after = heard(&editor);
    assert!(part(&after, 0, 6) == part(&before, 0, 6), "trimming");
    // The trimmed one is evened by what it uses now.
    let trimmed = measured(&after, 6, 9).0;
    assert!((trimmed + 18.0).abs() < 1.0, "{trimmed}");

    editor.apply(Edit::Delete(vec![Item::Clip(clip)])).unwrap();
    assert!(heard(&editor) == part(&before, 0, 6), "deleting");
}

#[test]
fn switching_it_again_measures_each_piece_by_itself() {
    let dir = common::folder("loudness_again");
    for one in [true, false] {
        let mut editor = two_halves(&dir);
        let quiet = editor.layout().clips[1].clone();
        if one {
            let item = Item::Clip(quiet.id);
            for even in [false, true] {
                let levels = Levels {
                    even,
                    ..quiet.levels
                };
                editor.apply(Edit::SetLevels { item, levels }).unwrap();
            }
        } else {
            even_all(&mut editor);
        }

        let quiet = measured(&heard(&editor), 6, 12).0;
        assert!((quiet + 18.0).abs() < 1.0, "{quiet}");
    }
}

#[test]
fn copies_and_a_saved_project_keep_what_a_piece_is_measured_over() {
    let dir = common::folder("loudness_kept_over");
    let data = dir.join("data");
    let expression = format!("if(lt(t,6),{},{})", speech(0.5), speech(0.05));
    let video = video_file(&dir.join("both.mov"), 12, &expression);
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(video)).unwrap();
    even_all(&mut editor);
    editor.apply(Edit::Split { at: secs(6) }).unwrap();
    let before = heard(&editor);
    let clip = editor.layout().clips[1].id;

    editor.apply(Edit::Duplicate { clips: vec![clip] }).unwrap();
    editor.copy(&[Item::Clip(clip)]);
    editor.apply(Edit::Paste { at: secs(13) }).unwrap();

    let after = heard(&editor);
    for from in [6, 12, 18] {
        assert!(
            part(&after, from + 1, from + 5) == part(&before, 7, 11),
            "{from}"
        );
    }
    editor.finish_saving().unwrap();
    drop(editor);
    assert!(heard(&started(&data)) == after);
}

#[test]
fn a_noisy_recording_with_reduced_noise_reaches_the_loudness() {
    let dir = common::folder("loudness_noisy");
    let expression = format!(
        "0.15*sin(2*PI*700*t)*gt(sin(2*PI*0.7*t),0)*(0.55+0.45*sin(2*PI*4*t))+{}",
        "0.1*(2*random(0)-1)"
    );
    let video = video_file(&dir.join("noisy.mov"), 10, &expression);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let clip = editor.layout().clips[0].clone();
    let levels = Levels {
        even: true,
        noise: NoiseReduction::Strong,
        ..clip.levels
    };
    let item = Item::Clip(clip.id);

    editor.apply(Edit::SetLevels { item, levels }).unwrap();

    let loudness = measured(&heard(&editor), 0, 10).0;
    assert!((loudness + 18.0).abs() < 1.0, "{loudness}");
}

#[test]
fn a_clip_held_back_by_a_loud_moment_says_so() {
    let dir = common::folder("loudness_held");
    let clicks = format!("{}+0.7*between(t,5,5.002)", speech(0.03));
    let clicked = video_file(&dir.join("click.mov"), 10, &clicks);
    let plain = video_file(&dir.join("plain.mov"), 10, &speech(0.04));
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(clicked)).unwrap();
    editor.apply(Edit::AddMedia(plain)).unwrap();
    even_all(&mut editor);
    heard(&editor);

    let held: Vec<bool> = (editor.layout().clips.iter())
        .map(|clip| {
            let item = Item::Clip(clip.id);
            editor.loudness().held_back(&editor.layout(), item)
        })
        .collect();

    assert_eq!(held, [true, false]);
}

#[test]
fn a_very_quiet_recording_says_that_it_stays_quieter() {
    let dir = common::folder("loudness_too_quiet");
    let quiet = video_file(&dir.join("quiet.mov"), 10, &speech(0.008));
    let plain = video_file(&dir.join("plain.mov"), 10, &speech(0.04));
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(quiet)).unwrap();
    editor.apply(Edit::AddMedia(plain)).unwrap();
    even_all(&mut editor);
    let mix = heard(&editor);

    // Raised by 20 dB, the quiet one is still clearly below the other.
    let (low, high) = (measured(&mix, 0, 10).0, measured(&mix, 10, 20).0);
    assert!(high - low > 2.0, "{low} and {high} LUFS");
    let said: Vec<(bool, bool)> = (editor.layout().clips.iter())
        .map(|clip| {
            let (layout, item) = (editor.layout(), Item::Clip(clip.id));
            let loudness = editor.loudness();
            (
                loudness.too_quiet(&layout, item),
                loudness.held_back(&layout, item),
            )
        })
        .collect();
    assert_eq!(said, [(true, false), (false, false)]);
}

/// Below -50 LUFS nothing is raised at all, and it has to be said the more.
#[test]
fn a_recording_too_quiet_to_be_raised_says_so_unless_it_is_only_noise() {
    let dir = common::folder("loudness_below_the_floor");
    let recordings = [
        ("speech", speech(0.0015)),
        ("noise", "0.0008*(2*random(0)-1)".to_owned()),
        ("silence", "0".to_owned()),
    ];
    let mut editor = Editor::new().unwrap();
    for (name, expression) in recordings {
        let video = video_file(&dir.join(format!("{name}.mov")), 10, &expression);
        editor.apply(Edit::AddMedia(video)).unwrap();
    }
    let before = heard(&editor);
    even_all(&mut editor);

    assert!(heard(&editor) == before, "something was changed");
    let layout = editor.layout();
    let said: Vec<bool> = (layout.clips.iter())
        .map(|clip| editor.loudness().too_quiet(&layout, Item::Clip(clip.id)))
        .collect();
    assert_eq!(said, [true, false, false]);
}

#[test]
fn a_short_recording_does_not_wait_for_a_long_one() {
    let dir = common::folder("loudness_turns");
    let long = dir.join("long.flac");
    let status = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"])
        .args(["-t", "3600", "-y"])
        .arg(&long)
        .status()
        .unwrap();
    assert!(status.success());
    let short = sound_file(&dir.join("short.wav"), 4, &speech(0.04));
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::AddMedia(video_file(&dir.join("v.mov"), 5, "0")))
        .unwrap();
    let first = added_sound(&mut editor, long.clone(), Duration::ZERO);
    even_sound(&mut editor, first);
    editor.film();
    let second = added_sound(&mut editor, short.clone(), Duration::ZERO);
    even_sound(&mut editor, second);
    editor.film();

    let measuring = editor.loudness();
    let mut seen = 0;
    while measuring.is_measuring(&short) {
        seen = measuring.wait_for_more(seen);
    }

    assert!(measuring.is_measuring(&long));
}

#[test]
fn damaged_measurements_are_made_anew() {
    let dir = common::folder("loudness_damaged");
    let data = dir.join("data");
    let video = video_file(&dir.join("quiet.mov"), 5, &speech(0.04));
    let mut editor = started(&data);
    editor.apply(Edit::AddMedia(video)).unwrap();
    even_all(&mut editor);
    let before = heard(&editor);
    editor.finish_saving().unwrap();
    drop(editor);
    let kept = std::fs::read_dir(data.join("loudness")).unwrap();
    let kept: Vec<PathBuf> = kept.map(|entry| entry.unwrap().path()).collect();
    let [file] = &kept[..] else {
        panic!("{kept:?}");
    };
    let whole = std::fs::read(file).unwrap();

    for damaged in [
        Vec::new(),
        vec![0; whole.len()],
        whole[..whole.len() - 16].to_vec(),
    ] {
        std::fs::write(file, damaged).unwrap();
        assert!(heard(&started(&data)) == before);
    }
}

#[test]
fn an_export_that_cannot_measure_says_so() {
    let dir = common::folder("loudness_unmeasurable");
    let video = video_file(&dir.join("video.mov"), 5, &speech(0.4));
    let sound = sound_file(&dir.join("sound.wav"), 5, &speech(0.04));
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let id = added_sound(&mut editor, sound.clone(), Duration::ZERO);
    even_sound(&mut editor, id);
    std::fs::write(&sound, b"no sound any more").unwrap();

    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = editor
        .export(dir.join("film.mp4"))
        .with_ffmpeg(common::tool("ffmpeg").get_program())
        .run(&cancel, |_| {});

    assert_eq!(result, Err(ExportError::Loudness { path: sound }));
}

#[test]
fn a_mono_recording_is_evened_as_loud_as_it_is_heard() {
    let dir = common::folder("loudness_mono");
    let both = sound_file(&dir.join("both.wav"), 6, &format!("{0}|{0}", speech(0.04)));
    let one = sound_file(&dir.join("one.wav"), 6, &speech(0.04));
    let silent = video_file(&dir.join("silent.mov"), 6, "0");
    let heard_at = [both, one].map(|path| {
        let mut editor = Editor::new().unwrap();
        editor.apply(Edit::AddMedia(silent.clone())).unwrap();
        let sound = added_sound(&mut editor, path, Duration::ZERO);
        even_sound(&mut editor, sound);
        measured(&heard(&editor), 1, 5).0
    });
    assert!((heard_at[0] - heard_at[1]).abs() < 0.5, "{heard_at:?}");
}
