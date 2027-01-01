//! Reducing the steady noise of a recording: what is heard, by numbers.

mod common;

use common::sound::video_with_sound;
use editor::{
    CHANNELS, ClipId, Edit, Editor, Item, Levels, NoiseReduction, Player, SAMPLE_RATE, Size,
    SoundId, Speed,
};
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SECOND: usize = SAMPLE_RATE as usize;

/// White noise from `-amplitude` to `amplitude` that is the same in every run.
fn noise(amplitude: f64) -> impl FnMut() -> f64 {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        amplitude * (state as f64 / u64::MAX as f64 * 2.0 - 1.0)
    }
}

fn tone(pitch: f64, amplitude: f64, n: usize) -> f64 {
    amplitude * (TAU * pitch * n as f64 / SECOND as f64).sin()
}

/// A 16-bit mono WAV file of `seconds` with the samples `sample` gives.
fn wav(path: &Path, seconds: usize, mut sample: impl FnMut(usize) -> f64) -> PathBuf {
    let data: Vec<u8> = (0..seconds * SECOND)
        .flat_map(|n| ((sample(n).clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes())
        .collect();
    let mut bytes = Vec::from(*b"RIFF");
    bytes.extend((36 + data.len() as u32).to_le_bytes());
    bytes.extend(*b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(SAMPLE_RATE.to_le_bytes());
    bytes.extend((SAMPLE_RATE * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(*b"data");
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(data);
    std::fs::write(path, bytes).unwrap();
    path.to_owned()
}

/// A film as long as `source`, with it as its only sound.
fn film_with(dir: &Path, seconds: u32, source: PathBuf) -> (Editor, SoundId) {
    let video = dir.join("silent.mp4");
    common::video(&video, (320, 180), seconds * 30, common::H264, |_, _, _| {
        common::RED
    });
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let added = editor.apply(Edit::AddSound {
        path: source,
        at: Default::default(),
    });
    let Ok(Some(Item::Sound(id))) = added else {
        panic!("no sound: {added:?}");
    };
    (editor, id)
}

fn reduce(editor: &mut Editor, item: Item, noise: NoiseReduction) {
    let levels = Levels {
        noise,
        ..Levels::default()
    };
    editor.apply(Edit::SetLevels { item, levels }).unwrap();
}

/// The left channel of the whole film.
fn whole(editor: &Editor) -> Vec<f32> {
    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    samples.into_iter().step_by(CHANNELS).collect()
}

fn db(value: f64) -> f64 {
    20.0 * value.max(1e-12).log10()
}

fn rms(samples: &[f32]) -> f64 {
    let sum: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
    db((sum / samples.len() as f64).sqrt())
}

/// The amplitude of the tone of `pitch` in the samples, and what is left without the tones
/// of `pitches`, both in decibels.
fn tone_and_rest(samples: &[f32], pitches: &[f64]) -> (Vec<f64>, f64) {
    let mut rest: Vec<f32> = samples.to_vec();
    let mut tones = Vec::new();
    for &pitch in pitches {
        let phase = |n: usize| TAU * pitch * n as f64 / SECOND as f64;
        let (mut sine, mut cosine) = (0.0, 0.0);
        for (n, &sample) in samples.iter().enumerate() {
            sine += f64::from(sample) * phase(n).sin();
            cosine += f64::from(sample) * phase(n).cos();
        }
        let scale = 2.0 / samples.len() as f64;
        let (sine, cosine) = (sine * scale, cosine * scale);
        tones.push(db(sine.hypot(cosine)));
        for (n, sample) in rest.iter_mut().enumerate() {
            *sample -= (sine * phase(n).sin() + cosine * phase(n).cos()) as f32;
        }
    }
    (tones, rms(&rest))
}

#[test]
fn steady_noise_under_a_tone_gets_quieter_and_the_tone_keeps_its_level() {
    let dir = common::folder("noise_tone");
    let mut hiss = noise(0.025);
    let source = wav(&dir.join("noisy.wav"), 8, |n| tone(1000.0, 0.2, n) + hiss());
    let (mut editor, sound) = film_with(&dir, 8, source);
    let before = whole(&editor);

    let mut found = Vec::new();
    for strength in [NoiseReduction::Light, NoiseReduction::Strong] {
        reduce(&mut editor, Item::Sound(sound), strength);
        let after = whole(&editor);
        for at in [0, 3, 7] {
            let second = at * SECOND..(at + 1) * SECOND;
            let (tones, rest) = tone_and_rest(&after[second.clone()], &[1000.0]);
            let (tones_before, rest_before) = tone_and_rest(&before[second], &[1000.0]);
            println!(
                "{strength:?} at {at} s: tone {:+.2} dB, noise {:+.1} dB",
                tones[0] - tones_before[0],
                rest - rest_before
            );
            assert!((tones[0] - tones_before[0]).abs() < 0.5);
            found.push((strength, rest - rest_before));
        }
    }
    for (strength, change) in found {
        match strength {
            NoiseReduction::Light => assert!(change < -5.0, "{change}"),
            _ => assert!(change < -12.0, "{change}"),
        }
    }
}

#[test]
fn mains_hum_under_a_tone_gets_quieter_and_the_tone_keeps_its_level() {
    let dir = common::folder("noise_hum");
    let mains = [50.0, 150.0, 250.0];
    let source = wav(&dir.join("hum.wav"), 8, |n| {
        tone(1000.0, 0.2, n) + tone(50.0, 0.05, n) + tone(150.0, 0.03, n) + tone(250.0, 0.02, n)
    });
    let (mut editor, sound) = film_with(&dir, 8, source);
    let second = 3 * SECOND..4 * SECOND;
    let pitches = [1000.0, mains[0], mains[1], mains[2]];
    let (before, _) = tone_and_rest(&whole(&editor)[second.clone()], &pitches);

    for (strength, least) in [(NoiseReduction::Light, 7.0), (NoiseReduction::Strong, 20.0)] {
        reduce(&mut editor, Item::Sound(sound), strength);
        let (after, _) = tone_and_rest(&whole(&editor)[second.clone()], &pitches);
        let change: Vec<f64> = after.iter().zip(&before).map(|(a, b)| a - b).collect();
        println!("{strength:?}: tone, 50, 150, 250 Hz: {change:.1?} dB");
        assert!(change[0].abs() < 0.5);
        assert!(
            change[1..].iter().all(|&change| change < -least),
            "{change:?}"
        );
    }
}

/// Something like speech: a voice that glides, in syllables of a quarter of a second with
/// short pauses.
fn speech(n: usize) -> f64 {
    let t = n as f64 / SECOND as f64;
    let within = t % 0.4;
    let loud = (within / 0.02).min((0.25 - within) / 0.02).clamp(0.0, 1.0);
    // The fundamental goes from 130 to 170 Hz and back.
    let phase = TAU * 150.0 * t - 20.0 / 0.7 * (TAU * 0.7 * t).cos();
    let harmonics: f64 = (1..=12)
        .map(|k| (phase * f64::from(k)).sin() / f64::from(k))
        .sum();
    0.12 * loud * harmonics
}

/// The samples of the syllables, or of the pauses between them, from 1 s to 7 s.
fn parts(samples: &[f32], syllables: bool) -> Vec<f32> {
    (SECOND..7 * SECOND)
        .filter(|&n| {
            let within = (n as f64 / SECOND as f64) % 0.4;
            if syllables {
                (0.03..0.22).contains(&within)
            } else {
                (0.28..0.37).contains(&within)
            }
        })
        .map(|n| samples[n])
        .collect()
}

#[test]
fn speech_keeps_its_level_while_the_noise_in_its_pauses_gets_quieter() {
    let dir = common::folder("noise_speech");
    let mut hiss = noise(0.01);
    let source = wav(&dir.join("speech.wav"), 8, |n| speech(n) + hiss());
    let (mut editor, sound) = film_with(&dir, 8, source);
    let before = whole(&editor);

    for (strength, least) in [(NoiseReduction::Light, 6.0), (NoiseReduction::Strong, 15.0)] {
        reduce(&mut editor, Item::Sound(sound), strength);
        let after = whole(&editor);
        let speech = rms(&parts(&after, true)) - rms(&parts(&before, true));
        let pauses = rms(&parts(&after, false)) - rms(&parts(&before, false));
        println!("{strength:?}: speech {speech:+.2} dB, pauses {pauses:+.1} dB");
        assert!(speech.abs() < 1.0, "{speech}");
        assert!(pauses < -least, "{pauses}");
    }
}

#[test]
fn reducing_noise_does_not_move_the_sound_in_time() {
    let dir = common::folder("noise_delay");
    let mut hiss = noise(0.003);
    let source = wav(&dir.join("speech.wav"), 8, |n| speech(n) + hiss());
    let (mut editor, sound) = film_with(&dir, 8, source);
    let before = whole(&editor);
    reduce(&mut editor, Item::Sound(sound), NoiseReduction::Strong);
    let after = whole(&editor);

    let likeness = |lag: i64| -> f64 {
        (SECOND..2 * SECOND)
            .map(|n| f64::from(before[n]) * f64::from(after[(n as i64 + lag) as usize]))
            .sum()
    };
    let best = (-2000..=2000)
        .max_by(|&a, &b| likeness(a).total_cmp(&likeness(b)))
        .unwrap();
    assert_eq!(best, 0);
}

#[test]
fn off_leaves_the_sound_as_it_was() {
    let dir = common::folder("noise_off");
    let mut hiss = noise(0.025);
    let source = wav(&dir.join("noisy.wav"), 4, |n| tone(1000.0, 0.2, n) + hiss());
    let (mut editor, sound) = film_with(&dir, 4, source);
    let before = whole(&editor);
    reduce(&mut editor, Item::Sound(sound), NoiseReduction::Strong);
    assert_ne!(whole(&editor), before);
    reduce(&mut editor, Item::Sound(sound), NoiseReduction::Off);
    assert_eq!(whole(&editor), before);
}

/// The largest difference between two stretches of sound, in decibels of full scale.
fn apart(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    db(a.iter()
        .zip(b)
        .fold(0.0, |most, (a, b)| f64::from((a - b).abs()).max(most)))
}

/// A film of one video with a tone under noise, and its clip.
fn noisy_video(dir: &Path, rate: u32, codec: &[&str]) -> (Editor, ClipId) {
    let video = dir.join("noisy.mp4");
    let sound = "0.2*sin(2*PI*1000*t)+0.05*(random(0)-0.5)";
    video_with_sound(&video, 8, &format!("{sound}|{sound}"), rate, codec);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let clip = editor.layout().clips[0].id;
    (editor, clip)
}

const PCM: &[&str] = &["-c:a", "pcm_s16le", "-f", "mov"];
// Without noise that the decoder makes up anew each time.
const AAC: &[&str] = &["-c:a", "aac", "-b:a", "192k", "-aac_pns", "0"];

#[test]
fn seeking_gives_what_playing_through_gives() {
    // Sound as a camera writes it has to be decoded and resampled after a seek.
    for (name, rate, codec) in [("pcm", 48_000, PCM), ("aac", 44_100, AAC)] {
        let dir = common::folder(&format!("noise_seek_{name}"));
        let (mut editor, clip) = noisy_video(&dir, rate, codec);
        let [as_it_is, cleaned] = [NoiseReduction::Off, NoiseReduction::Strong].map(|noise| {
            reduce(&mut editor, Item::Clip(clip), noise);
            seeking_differs_by(&editor)
        });
        println!("{name}: seeking differs by {as_it_is:.1?} dB, cleaned by {cleaned:.1?} dB");
        if name == "pcm" {
            let same = apart(&[0.0], &[0.0]);
            assert!(
                cleaned.iter().all(|&apart| apart == same),
                "not the same samples"
            );
        } else {
            // The decoder itself is not exact after a seek; cleaning adds nothing to that.
            for (cleaned, as_it_is) in cleaned.iter().zip(&as_it_is) {
                assert!(
                    *cleaned <= as_it_is.max(-60.0) + 1.0,
                    "{cleaned}, {as_it_is}"
                );
            }
        }
    }
}

/// How far what is read after each of some jumps is from what playing through gives.
fn seeking_differs_by(editor: &Editor) -> Vec<f64> {
    let film = editor.film();
    let through = whole(editor);
    let mut jumping = film.sound();
    let places = [5.3, 1.0, 1.05, 3.7, 0.0, 7.5, 2.2];
    let differs = places.map(|at: f64| {
        let from = (at * SECOND as f64) as usize;
        let read = |mix: &mut editor::SoundMix| {
            let mut out = vec![0.0; SECOND / 5 * CHANNELS];
            mix.read(from as u64, &mut out).unwrap();
            out.into_iter().step_by(CHANNELS).collect::<Vec<f32>>()
        };
        let expected = &through[from..from + SECOND / 5];
        let anew = apart(&read(&mut film.sound()), expected);
        anew.max(apart(&read(&mut jumping), expected))
    });
    differs.to_vec()
}

#[test]
fn nothing_is_heard_at_a_cut_made_by_splitting() {
    for (name, rate, codec, most) in [("pcm", 48_000, PCM, -200.0), ("aac", 44_100, AAC, -60.0)] {
        let dir = common::folder(&format!("noise_split_{name}"));
        let (mut editor, clip) = noisy_video(&dir, rate, codec);
        reduce(&mut editor, Item::Clip(clip), NoiseReduction::Strong);
        let unsplit = whole(&editor);

        editor
            .apply(Edit::Split {
                at: Duration::from_millis(3700),
            })
            .unwrap();
        let clips = &editor.layout().clips;
        assert!(
            clips
                .iter()
                .all(|c| c.levels.noise == NoiseReduction::Strong)
        );

        let difference = apart(&whole(&editor), &unsplit);
        println!("{name}: split differs by {difference:.1} dB at most");
        assert!(difference <= most, "{name}: {difference}");
    }
}

#[test]
fn slower_and_faster_clips_are_cleaned_and_stay_in_step() {
    let dir = common::folder("noise_speed");
    let video = dir.join("burst.mp4");
    // A burst of a tone from 2 s on, in noise.
    let sound = "0.3*sin(2*PI*1000*t)*between(t,2,3)+0.02*(random(0)-0.5)";
    video_with_sound(&video, 8, &format!("{sound}|{sound}"), 48_000, PCM);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let clip = editor.layout().clips[0].id;

    for speed in Speed::ALL {
        editor.apply(Edit::SetSpeed { clip, speed }).unwrap();
        reduce(&mut editor, Item::Clip(clip), NoiseReduction::Off);
        let before = whole(&editor);
        reduce(&mut editor, Item::Clip(clip), NoiseReduction::Strong);
        let after = whole(&editor);
        assert_eq!(before.len(), after.len());

        let onset = |samples: &[f32]| {
            let loud = samples
                .chunks(48)
                .position(|c| common::sound::peak(c) > 0.15);
            loud.expect("the burst") as f64 / 1000.0
        };
        let quiet = 0..(SECOND as f64 / speed.factor()) as usize;
        let noise = rms(&after[quiet.clone()]) - rms(&before[quiet]);
        println!(
            "{speed:?}: burst at {:.3} s and {:.3} s, noise {noise:+.1} dB",
            onset(&before),
            onset(&after)
        );
        assert!((onset(&before) - onset(&after)).abs() < 0.005);
        // Where the stretching puts it, as exactly as it does without the reduction.
        assert!((onset(&after) - 2.0 / speed.factor()).abs() < 0.05);
        assert!(noise < -10.0, "{noise}");
    }
}

#[test]
fn switching_is_heard_while_playing_without_a_new_start() {
    let dir = common::folder("noise_live");
    let mut hiss = noise(0.025);
    let source = wav(&dir.join("noisy.wav"), 8, |n| tone(1000.0, 0.2, n) + hiss());
    let (mut editor, sound) = film_with(&dir, 8, source);
    let size = Size {
        width: 64,
        height: 36,
    };
    let mut player = Player::new(editor.film(), size);
    let feed = player.sound_feed();
    let pull = || {
        let mut samples = vec![0.0; 480 * CHANNELS];
        let count = feed.fill(&mut samples, Duration::ZERO);
        std::thread::sleep(Duration::from_millis(10));
        samples.truncate(count * CHANNELS);
        samples.into_iter().step_by(CHANNELS).collect::<Vec<f32>>()
    };
    let listen = |length: usize| {
        let mut heard = Vec::new();
        for _ in 0..500 {
            heard.extend(pull());
            if heard.len() >= length {
                break;
            }
        }
        assert!(heard.len() >= length, "only {} samples", heard.len());
        heard
    };
    // The middle one of short pieces: what is made anew may not go on in phase.
    let middle = |heard: &[f32]| {
        let (mut tones, mut rests): (Vec<f64>, Vec<f64>) = (heard.as_chunks::<480>().0.iter())
            .map(|piece| {
                let (tones, rest) = tone_and_rest(piece, &[1000.0]);
                (tones[0], rest)
            })
            .unzip();
        tones.sort_by(f64::total_cmp);
        rests.sort_by(f64::total_cmp);
        (tones[tones.len() / 2], rests[rests.len() / 2])
    };
    player.play();
    let (level, before) = middle(&listen(SECOND / 2));
    let at = player.position();

    reduce(&mut editor, Item::Sound(sound), NoiseReduction::Strong);
    assert!(!player.set_film(editor.film()), "the picture is the same");
    assert!(player.is_playing());
    let after = listen(SECOND);

    // Behind the little that was made before.
    let (tone, rest) = middle(&after[SECOND / 2..SECOND]);
    println!(
        "while playing: tone {tone:.2} dB, noise {:+.1} dB",
        rest - before
    );
    assert!(rest - before < -12.0, "{before} and {rest}");
    assert!((tone - level).abs() < 0.5, "{level} and {tone}");
    assert!(player.position() > at);
}

#[test]
fn undo_and_redo_restore_it_and_a_saved_project_keeps_it() {
    let dir = common::folder("noise_saved");
    let mut hiss = noise(0.025);
    let source = wav(&dir.join("noisy.wav"), 4, |n| tone(1000.0, 0.2, n) + hiss());
    let (mut editor, sound) = film_with(&dir, 4, source);
    let item = Item::Sound(sound);
    let chosen = |editor: &Editor| editor.layout().sounds[0].levels.noise;
    let as_it_was = whole(&editor);

    reduce(&mut editor, item, NoiseReduction::Light);
    let light = whole(&editor);
    editor.undo();
    assert_eq!(chosen(&editor), NoiseReduction::Off);
    assert_eq!(whole(&editor), as_it_was);
    editor.redo();
    assert_eq!(chosen(&editor), NoiseReduction::Light);
    assert_eq!(whole(&editor), light);

    let project = dir.join("film.clint");
    editor.save_as(&project).unwrap();
    let text = std::fs::read_to_string(&project).unwrap();
    assert!(text.contains(r#""version": 6"#), "{text}");
    assert!(text.contains(r#""noise": "light""#), "{text}");

    let mut again = Editor::new().unwrap();
    again.open(&project).unwrap();
    assert_eq!(chosen(&again), NoiseReduction::Light);
    assert_eq!(whole(&again), light);

    // As version 5 wrote it: without the field.
    let mut older: serde_json::Value = serde_json::from_str(&text).unwrap();
    older["version"] = 5.into();
    let levels = older["sounds"][0]["levels"].as_object_mut().unwrap();
    assert!(levels.remove("noise").is_some());
    let older = older.to_string();
    std::fs::write(&project, older).unwrap();
    again.open(&project).unwrap();
    assert_eq!(chosen(&again), NoiseReduction::Off);
}

#[test]
fn copies_keep_it() {
    let dir = common::folder("noise_copies");
    let (mut editor, clip) = noisy_video(&dir, 48_000, PCM);
    reduce(&mut editor, Item::Clip(clip), NoiseReduction::Strong);

    editor.apply(Edit::Duplicate { clips: vec![clip] }).unwrap();
    editor.copy(&[Item::Clip(clip)]);
    let end = editor.layout().length;
    editor.apply(Edit::Paste { at: end }).unwrap();

    let clips = &editor.layout().clips;
    assert_eq!(clips.len(), 3);
    assert!(
        clips
            .iter()
            .all(|c| c.levels.noise == NoiseReduction::Strong)
    );
}

#[test]
fn the_exported_film_is_cleaned_as_the_preview_is() {
    let dir = common::folder("noise_export");
    let (mut editor, clip) = noisy_video(&dir, 48_000, PCM);
    reduce(&mut editor, Item::Clip(clip), NoiseReduction::Strong);
    let preview = whole(&editor);
    let target = dir.join("film.mp4");
    let never = std::sync::atomic::AtomicBool::new(false);
    let ffmpeg = Path::new(env!("FFMPEG_DIR"))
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

    let second = 3 * SECOND..4 * SECOND;
    let (heard, heard_noise) = tone_and_rest(&preview[second.clone()], &[1000.0]);
    let (written, written_noise) = tone_and_rest(&exported[second], &[1000.0]);
    println!("preview {heard_noise:.1} dB of noise, export {written_noise:.1} dB");
    assert!((heard[0] - written[0]).abs() < 0.5);
    // The export's own coding adds a little.
    assert!((heard_noise - written_noise).abs() < 3.0);
}
