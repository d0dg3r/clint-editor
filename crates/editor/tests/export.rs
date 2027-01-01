mod common;

use common::sound::{peak, tone_video, zero_crossing_pitch};

use common::{BLUE, RED};
use editor::{
    Adjustments, AspectRatio, Borders, CHANNELS, Codec, Colours, Edit, Editor, Effect, ExportError,
    Film, Item, PictureError, Place, Preset, SAMPLE_RATE, Size, Speed, Text, TextStyle, TitleCard,
    Transition, TransitionKind,
};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const SMALL: Size = Size {
    width: 320,
    height: 180,
};
const FULL_HD: Size = Size {
    width: 1920,
    height: 1080,
};

/// The `ffmpeg` program of the pinned build.
fn ffmpeg() -> std::path::PathBuf {
    Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX))
}

/// A film of three seconds: two seconds of quarters, then one second of blue.
fn film(dir: &Path) -> Editor {
    let (first, second) = (dir.join("quarters.mp4"), dir.join("blue.mp4"));
    common::video(
        &first,
        (320, 180),
        60,
        common::H264,
        |frame, x, y| match common::quarters(320, 180)(frame, x, y) {
            // A grey bar that moves, so a picture at the wrong time is noticed.
            _ if x >= frame * 5 && x < frame * 5 + 20 => [128; 3],
            colour => colour,
        },
    );
    common::video(&second, (320, 180), 30, common::H264, |_, _, _| BLUE);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(first)).unwrap();
    editor.apply(Edit::AddMedia(second)).unwrap();
    editor
}

fn export(editor: &Editor, target: &Path) {
    editor
        .export(target)
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |_| {})
        .unwrap();
}

/// What `ffprobe` says about one entry, one line per value.
fn probe(file: &Path, stream: &str, entries: &str) -> String {
    let output = common::tool("ffprobe")
        .args(["-count_frames", "-select_streams", stream])
        .args(["-show_entries", entries, "-of", "default=nw=1"])
        .arg(file)
        .output()
        .unwrap();
    assert!(output.status.success(), "ffprobe failed for {file:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[track_caller]
fn assert_has(report: &str, line: &str) {
    assert!(
        report.lines().any(|l| l == line),
        "no line {line} in:\n{report}"
    );
}

/// One picture of a full HD file, upright or not, as `ffmpeg` decodes it: red, green, blue.
fn decoded(file: &Path, frame: u32) -> Vec<u8> {
    decoded_in(file, frame, FULL_HD)
}

/// Like `decoded`, of a file with pictures of `size`.
fn decoded_in(file: &Path, frame: u32, size: Size) -> Vec<u8> {
    let output = common::tool("ffmpeg")
        .arg("-i")
        .arg(file)
        .args([
            "-vf",
            &format!("select=eq(n\\,{frame}),scale=in_color_matrix=bt709:in_range=tv"),
        ])
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let length = (size.width * size.height * 3) as usize;
    assert_eq!(output.stdout.len(), length, "no frame {frame}");
    output.stdout
}

#[test]
fn a_film_is_exported_in_full_hd_with_h264_and_sound() {
    let dir = common::folder("export");
    let mut editor = film(&dir);
    let target = dir.join("film.mp4");

    export(&editor, &target);

    let video = probe(
        &target,
        "v",
        "stream=codec_name,width,height,r_frame_rate,nb_read_frames,pix_fmt,color_space",
    );
    assert_has(&video, "codec_name=h264");
    assert_has(&video, "width=1920");
    assert_has(&video, "height=1080");
    assert_has(&video, "r_frame_rate=30/1");
    assert_has(&video, "nb_read_frames=90");
    assert_has(&video, "pix_fmt=yuv420p");
    assert_has(&video, "color_space=bt709");
    let sound = probe(
        &target,
        "a",
        "stream=codec_name,sample_rate,channels:format=duration",
    );
    assert_has(&sound, "codec_name=aac");
    assert_has(&sound, "sample_rate=48000");
    assert_has(&sound, "channels=2");
    let duration: f64 = sound
        .lines()
        .find_map(|l| l.strip_prefix("duration="))
        .unwrap()
        .parse()
        .unwrap();
    assert!((duration - 3.0).abs() < 0.1, "{duration} s long");

    assert_pictures_match_the_preview(&mut editor, &target, FULL_HD, &[0, 29, 59, 60, 89]);
}

/// The pictures of an exported file are those of the preview.
#[track_caller]
fn assert_pictures_match_the_preview(
    editor: &mut Editor,
    target: &Path,
    size: Size,
    frames: &[u32],
) {
    // The pictures are those of the preview.
    for &frame in frames {
        // The middle of the frame's time, safe from rounding.
        let time = Duration::from_secs_f64(f64::from(frame) / 30.0);
        let preview = editor.picture_at(time, size).unwrap();
        let exported = decoded_in(target, frame, size);
        let total: u64 = (preview.bgra.as_chunks::<4>().0.iter())
            .zip(exported.as_chunks::<3>().0)
            .flat_map(|(p, e)| {
                [
                    p[2].abs_diff(e[0]),
                    p[1].abs_diff(e[1]),
                    p[0].abs_diff(e[2]),
                ]
            })
            .map(u64::from)
            .sum();
        let mean = total as f64 / exported.len() as f64;
        assert!(mean < 2.0, "frame {frame} differs by {mean:.2} on average");
    }
}

#[test]
fn a_film_is_exported_in_its_aspect_ratio_with_borders_and_rotation() {
    let dir = common::folder("export_tall");
    let mut editor = film(&dir);
    let clips: Vec<_> = editor.layout().clips.iter().map(|clip| clip.id).collect();
    let edits = [
        Edit::SetAspectRatio(AspectRatio::Tall),
        // The quarters stay wide: a blurred copy above and below. The blue is turned
        // upright, with black beside it.
        Edit::Rotate { clip: clips[1] },
        Edit::SetBorders {
            clip: clips[1],
            borders: Borders::Black,
        },
    ];
    for edit in edits {
        editor.apply(edit).unwrap();
    }
    let target = dir.join("film.mp4");

    export(&editor, &target);

    let video = probe(&target, "v", "stream=width,height,nb_read_frames");
    assert_has(&video, "width=1080");
    assert_has(&video, "height=1920");
    assert_has(&video, "nb_read_frames=90");
    let upright = Size {
        width: 1080,
        height: 1920,
    };
    assert_pictures_match_the_preview(&mut editor, &target, upright, &[0, 45, 75]);
}

#[test]
fn effects_and_adjustments_are_exported_as_the_preview_shows_them() {
    let dir = common::folder("export_looks");
    let mut editor = film(&dir);
    let clips: Vec<_> = editor.layout().clips.iter().map(|clip| clip.id).collect();
    let adjustments = Adjustments {
        brightness: 30,
        contrast: 20,
        saturation: -40,
    };
    let edits = [
        Edit::SetEffect {
            clip: clips[0],
            effect: Some(Effect::OldFilm),
        },
        Edit::SetAdjustments {
            clip: clips[1],
            adjustments,
        },
        Edit::SetEffect {
            clip: clips[1],
            effect: Some(Effect::Dream),
        },
    ];
    for edit in edits {
        editor.apply(edit).unwrap();
    }
    let target = dir.join("film.mp4");

    export(&editor, &target);

    assert_pictures_match_the_preview(&mut editor, &target, FULL_HD, &[75]);
    // Encoding smooths film grain, so the old film is compared as seen from a distance.
    for frame in [0, 45] {
        let time = Duration::from_secs_f64(f64::from(frame) / 30.0);
        let preview = editor.picture_at(time, FULL_HD).unwrap();
        let shown = preview.bgra.as_chunks::<4>().0;
        let shown = block_means(shown.iter().map(|p| [p[2], p[1], p[0]]));
        let exported = decoded(&target, frame);
        let exported = block_means(exported.as_chunks::<3>().0.iter().copied());
        let apart = (shown.iter().zip(&exported))
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>()
            / shown.len() as f64;
        assert!(
            apart < 2.0,
            "frame {frame} differs by {apart:.2} on average"
        );
    }
}

/// The mean colour of each square of 16 pixels of a full HD picture.
fn block_means(pixels: impl Iterator<Item = [u8; 3]>) -> Vec<f64> {
    let mut sums = vec![0u32; 120 * 68 * 3];
    for (i, pixel) in pixels.enumerate() {
        let block = (i / 1920 / 16) * 120 + i % 1920 / 16;
        for (channel, value) in pixel.into_iter().enumerate() {
            sums[block * 3 + channel] += u32::from(value);
        }
    }
    // The last row of blocks is only half as high and left out.
    sums.truncate(120 * 67 * 3);
    sums.into_iter().map(|sum| f64::from(sum) / 256.0).collect()
}

/// A short film of one red clip, and an earlier film at the target.
fn red_film_over_an_old_one(test: &str) -> (Editor, std::path::PathBuf) {
    let dir = common::folder(test);
    let source = dir.join("red.mp4");
    common::video(&source, (320, 180), 30, common::H264, |_, _, _| RED);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(source)).unwrap();
    let target = dir.join("film.mp4");
    std::fs::write(&target, "the old film").unwrap();
    (editor, target)
}

/// The old film is as it was, and nothing was added beside it.
#[track_caller]
fn assert_untouched(target: &Path) {
    assert_eq!(std::fs::read_to_string(target).unwrap(), "the old film");
    let mut names: Vec<_> = std::fs::read_dir(target.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "red.mp4")
        .collect();
    names.sort();
    assert_eq!(names, ["film.mp4"]);
}

#[test]
fn a_cancelled_export_leaves_nothing_behind() {
    let (editor, target) = red_film_over_an_old_one("cancel");
    let cancel = AtomicBool::new(false);
    let mut shares = Vec::new();

    let result = editor
        .export(&target)
        .with_ffmpeg(ffmpeg())
        .run(&cancel, |share| {
            shares.push(share);
            cancel.store(shares.len() == 5, Ordering::Relaxed);
        });

    assert_eq!(result, Err(ExportError::Cancelled));
    assert_eq!(shares.len(), 5);
    assert_untouched(&target);
}

#[test]
fn progress_grows_to_the_whole_and_the_old_film_is_replaced() {
    let (editor, target) = red_film_over_an_old_one("progress");
    let mut shares = vec![0.0];

    editor
        .export(&target)
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |share| shares.push(share))
        .unwrap();

    assert!(
        shares.windows(2).all(|pair| pair[0] < pair[1]),
        "{shares:?}"
    );
    assert_eq!(shares.last(), Some(&1.0));
    assert_has(&probe(&target, "v", "stream=codec_name"), "codec_name=h264");
}

#[test]
fn an_export_that_fails_on_the_way_leaves_nothing_behind() {
    let (editor, target) = red_film_over_an_old_one("fails");
    let source = target.with_file_name("red.mp4");
    let job = editor.export(&target).with_ffmpeg(ffmpeg());
    drop(editor);
    // Still there, but no video any more.
    std::fs::write(&source, "broken").unwrap();

    let result = job.run(&AtomicBool::new(false), |_| {});

    assert_eq!(
        result,
        Err(ExportError::Picture(PictureError::CannotDecode {
            path: source
        }))
    );
    assert_untouched(&target);
}

/// Stands in for a program that gives up, as with a full drive.
#[cfg(unix)]
#[test]
fn what_the_program_complains_about_is_reported() {
    let (editor, target) = red_film_over_an_old_one("complains");
    // Not written by the test: Linux refuses to start a file that was just written while
    // another test starts a program.
    let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/failing-ffmpeg.sh");

    let result = editor
        .export(&target)
        .with_ffmpeg(&program)
        .run(&AtomicBool::new(false), |_| {});

    assert_eq!(
        result,
        Err(ExportError::Encoding {
            detail: "No space left on device".into()
        })
    );
    assert_untouched(&target);
}

#[test]
fn a_missing_program_is_reported() {
    let (editor, target) = red_film_over_an_old_one("no_program");

    let result = editor
        .export(&target)
        .with_ffmpeg(target.with_file_name("no-such-ffmpeg"))
        .run(&AtomicBool::new(false), |_| {});

    assert_eq!(result, Err(ExportError::NoProgram));
    assert_untouched(&target);
}

#[test]
fn a_file_of_the_film_is_never_overwritten() {
    let (editor, target) = red_film_over_an_old_one("onto_source");
    let source = target.with_file_name("red.mp4");
    let before = std::fs::read(&source).unwrap();

    let result = editor
        .export(&source)
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |_| {});

    assert_eq!(result, Err(ExportError::TargetIsSource));
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

#[test]
fn an_empty_film_and_a_folder_that_is_not_there_are_reported() {
    let (editor, target) = red_film_over_an_old_one("nowhere");

    let empty = Editor::new()
        .unwrap()
        .export(&target)
        .run(&AtomicBool::new(false), |_| {});
    let nowhere = editor
        .export(target.with_file_name("missing").join("film.mp4"))
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |_| {});

    assert_eq!(empty, Err(ExportError::EmptyFilm));
    assert!(matches!(nowhere, Err(ExportError::CannotWrite { .. })));
    assert_untouched(&target);
}

#[test]
fn the_exported_film_sounds_like_the_preview() {
    let dir = common::folder("export_sound");
    let (low, high) = (dir.join("low.mp4"), dir.join("high.mp4"));
    tone_video(&low, 1, 400, 48_000, &["-c:a", "aac"]);
    tone_video(&high, 1, 1000, 44_100, &["-c:a", "aac"]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(low)).unwrap();
    editor.apply(Edit::AddMedia(high)).unwrap();
    let target = dir.join("film.mp4");

    export(&editor, &target);

    let output = common::tool("ffmpeg")
        .arg("-i")
        .arg(&target)
        .args(["-map", "0:a", "-f", "f32le", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let left: Vec<f32> = output
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(CHANNELS)
        .map(|&sample| f32::from_le_bytes(sample))
        .collect();
    // AAC works in blocks, so the end may be a little longer.
    let second = SAMPLE_RATE as usize;
    assert!(left.len().abs_diff(2 * second) < 2048, "{}", left.len());
    for (from, pitch) in [(second / 4, 400), (second * 5 / 4, 1000)] {
        let half = &left[from..from + second / 2];
        assert!(peak(half) > 0.3, "only {}", peak(half));
        let found = zero_crossing_pitch(half);
        assert!(found.abs_diff(pitch) <= 4, "{found} Hz instead of {pitch}");
    }
}

#[test]
fn a_film_with_missing_originals_is_not_exported_and_they_are_named() {
    let (mut editor, target) = red_film_over_an_old_one("missing");
    let dir = target.parent().unwrap();
    let blue = dir.join("blue.mp4");
    common::video(&blue, (320, 180), 30, common::H264, |_, _, _| BLUE);
    editor.apply(Edit::AddMedia(blue.clone())).unwrap();
    let red = dir.join("red.mp4");
    std::fs::remove_file(&red).unwrap();
    std::fs::remove_file(&blue).unwrap();

    let result = editor
        .export(&target)
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |_| {});

    assert_eq!(
        result,
        Err(ExportError::Missing {
            paths: vec![red, blue]
        })
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "the old film");
}

#[test]
fn edits_made_while_a_film_is_exported_do_not_change_it() {
    let (mut editor, target) = red_film_over_an_old_one("edited_meanwhile");
    let job = editor.export(&target).with_ffmpeg(ffmpeg());
    let clip = editor.layout().clips[0].id;
    editor.apply(Edit::Delete(vec![Item::Clip(clip)])).unwrap();

    job.run(&AtomicBool::new(false), |_| {}).unwrap();

    let video = probe(&target, "v", "stream=nb_read_frames");
    assert_has(&video, "nb_read_frames=30");
}

#[test]
fn a_title_card_is_exported_as_previewed_and_is_silent() {
    let dir = common::folder("export_title_card");
    let tone = dir.join("tone.mp4");
    tone_video(&tone, 1, 440, SAMPLE_RATE, common::H264);
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::InsertTitleCard {
            playhead: Duration::ZERO,
            card: TitleCard {
                font: Default::default(),
                text: "Grüße".into(),
                style: TextStyle::Big,
                background: common::BLUE,
                colours: Default::default(),
                animation: Default::default(),
            },
        })
        .unwrap();
    editor.apply(Edit::AddMedia(tone)).unwrap();

    let film = editor.film();
    let mut samples = vec![0.0; film.samples() as usize * CHANNELS];
    film.sound().read(0, &mut samples).unwrap();
    let card_end = 3 * SAMPLE_RATE as usize * CHANNELS;
    assert_eq!(peak(&samples[..card_end]), 0.0);
    assert!(peak(&samples[card_end..]) > 0.1);

    let target = dir.join("film.mp4");
    export(&editor, &target);

    let video = probe(&target, "v:0", "stream=nb_read_frames");
    assert_has(&video, "nb_read_frames=120");
    let preview = editor.picture_at(Duration::from_secs(1), FULL_HD).unwrap();
    let exported = decoded(&target, 30);
    let difference: u64 = preview
        .bgra
        .chunks(4)
        .zip(exported.chunks(3))
        .map(|(p, e)| {
            (0..3)
                .map(|i| u64::from(p[2 - i].abs_diff(e[i])))
                .sum::<u64>()
        })
        .sum();
    let mean = difference as f64 / (1920.0 * 1080.0 * 3.0);
    assert!(mean < 3.0, "the export differs from the preview by {mean}");
}

#[test]
fn photos_are_exported_like_videos() {
    let dir = common::folder("export_photo");
    let (photo, video) = (dir.join("red.jpg"), dir.join("blue.mp4"));
    common::photo(&photo, (320, 180), |_, _| RED);
    common::video(&video, (320, 180), 30, common::H264, |_, _, _| BLUE);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(photo.clone())).unwrap();
    editor.apply(Edit::AddMedia(video)).unwrap();
    let target = dir.join("film.mp4");

    export(&editor, &target);

    let report = probe(&target, "v", "stream=nb_read_frames");
    assert_has(&report, "nb_read_frames=150");
    let red = decoded(&target, 60);
    assert!(red[0] > 200 && red[2] < 60, "{:?}", &red[..3]);

    let over_it = editor
        .export(&photo)
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |_| {});
    assert_eq!(over_it, Err(ExportError::TargetIsSource));
    std::fs::remove_file(&photo).unwrap();
    let without = editor
        .export(&target)
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |_| {});
    let paths = vec![photo];
    assert_eq!(without, Err(ExportError::Missing { paths }));
}

#[test]
fn a_transition_is_exported_as_the_preview_shows_it() {
    let dir = common::folder("export_transition");
    let mut editor = film(&dir);
    let clip = editor.layout().clips[0].id;
    let transition = Some(Transition {
        kind: TransitionKind::Wipe,
        length: Duration::from_secs(1),
    });
    editor
        .apply(Edit::SetTransition { clip, transition })
        .unwrap();
    let target = dir.join("film.mp4");

    export(&editor, &target);

    // Half of the second clip's second: from 1.5 s to 2 s, and the film ends at 2.5 s.
    let video = probe(&target, "v", "stream=nb_read_frames");
    assert_has(&video, "nb_read_frames=75");
    assert_pictures_match_the_preview(&mut editor, &target, FULL_HD, &[0, 44, 52, 74]);
}

#[test]
fn a_clip_with_changed_speed_is_exported_as_previewed() {
    let dir = common::folder("export_speed");
    let mut editor = film(&dir);
    let clip = editor.layout().clips[0].id;
    let speed = Speed::Double;
    editor.apply(Edit::SetSpeed { clip, speed }).unwrap();
    let target = dir.join("film.mp4");

    export(&editor, &target);

    let video = probe(&target, "v", "stream=nb_read_frames");
    assert_has(&video, "nb_read_frames=60");
    // After half a second the source is at its picture 30, whose bar starts at 900 of 1920.
    let shown = decoded(&target, 15);
    let grey = shown[(100 * 1920 + 960) * 3];
    assert!(grey.abs_diff(128) < 12, "{grey}");
    assert_pictures_match_the_preview(&mut editor, &target, FULL_HD, &[0, 15, 45]);
}

#[test]
fn overlays_are_exported_as_the_preview_shows_and_sounds_them() {
    let dir = common::folder("export_overlays");
    let mut editor = film(&dir);
    let (logo, tone) = (dir.join("logo.png"), dir.join("tone.mp4"));
    common::photo(&logo, (160, 90), |_, _| RED);
    tone_video(&tone, 1, 440, SAMPLE_RATE, common::H264);
    for (path, at) in [(logo, 0), (tone, 1)] {
        let at = Duration::from_secs(at);
        editor.apply(Edit::AddOverlay { path, at }).unwrap();
    }
    // The second one lies over the first.
    let mut to = editor.layout().overlays[1].settings.clone();
    to.place = Place::Middle([0.7, 0.25]);
    to.opacity = 70;
    let overlay = editor.layout().overlays[1].id;
    editor.apply(Edit::SetOverlay { overlay, to }).unwrap();
    let target = dir.join("film.mp4");

    export(&editor, &target);

    assert_pictures_match_the_preview(&mut editor, &target, FULL_HD, &[0, 45, 75]);
    let output = common::tool("ffmpeg")
        .arg("-i")
        .arg(&target)
        .args(["-map", "0:a", "-ac", "1", "-f", "f32le", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let samples: Vec<f32> = (output.stdout.as_chunks::<4>().0.iter())
        .map(|&sample| f32::from_le_bytes(sample))
        .collect();
    let half = SAMPLE_RATE as usize / 2;
    assert!(peak(&samples[..half]) < 0.01);
    assert!(peak(&samples[half * 5 / 2..][..half]) > 0.2);
}

#[test]
fn a_text_is_exported_as_the_preview_shows_it() {
    let dir = common::folder("export_text");
    let mut editor = film(&dir);
    let text = Text {
        words: "Grüße aus Zürich".into(),
        style: TextStyle::Box,
        scale: 2.0,
        ..Text::default()
    };
    let without = editor.picture_at(Duration::from_secs(1), FULL_HD).unwrap();
    let at = Duration::ZERO;
    editor.apply(Edit::AddText { at, text }).unwrap();
    let with = editor.picture_at(Duration::from_secs(1), FULL_HD).unwrap();
    assert!(with.bgra != without.bgra, "the text is in the preview");
    let target = dir.join("film.mp4");

    export(&editor, &target);

    assert_pictures_match_the_preview(&mut editor, &target, FULL_HD, &[30, 75]);
}

fn export_as(editor: &Editor, target: &Path, preset: Preset) {
    editor
        .export(target)
        .with_preset(preset)
        .with_ffmpeg(ffmpeg())
        .run(&AtomicBool::new(false), |_| {})
        .unwrap();
}

#[test]
fn the_presets_keep_the_films_aspect_ratio_at_their_resolution() {
    let dir = common::folder("export_presets");
    let mut editor = film(&dir);
    let presets = [(Preset::UltraHd, 3840, 2160), (Preset::Small, 1280, 720)];
    for (preset, width, height) in presets {
        let target = dir.join(format!("{width}.mp4"));

        export_as(&editor, &target, preset);

        let video = probe(
            &target,
            "v",
            "stream=codec_name,width,height,nb_read_frames",
        );
        assert_has(&video, "codec_name=h264");
        assert_has(&video, &format!("width={width}"));
        assert_has(&video, &format!("height={height}"));
        assert_has(&video, "nb_read_frames=90");
        let size = Size { width, height };
        assert_pictures_match_the_preview(&mut editor, &target, size, &[0, 75]);
    }
}

#[test]
fn vertical_exports_a_wide_film_in_nine_to_sixteen_with_each_clips_borders() {
    let dir = common::folder("export_vertical");
    let mut editor = film(&dir);
    let clips: Vec<_> = editor.layout().clips.iter().map(|clip| clip.id).collect();
    editor
        .apply(Edit::SetBorders {
            clip: clips[1],
            borders: Borders::Black,
        })
        .unwrap();
    let target = dir.join("film.mp4");

    export_as(&editor, &target, Preset::Vertical);

    assert_eq!(editor.layout().aspect_ratio, AspectRatio::Wide);
    let video = probe(&target, "v", "stream=width,height");
    assert_has(&video, "width=1080");
    assert_has(&video, "height=1920");
    // As previewed once the whole film is upright.
    editor
        .apply(Edit::SetAspectRatio(AspectRatio::Tall))
        .unwrap();
    let upright = Size {
        width: 1080,
        height: 1920,
    };
    assert_pictures_match_the_preview(&mut editor, &target, upright, &[0, 75]);
}

/// Every codec can be written on a machine whose graphics card cannot encode.
#[cfg(unix)]
#[test]
fn without_a_graphics_card_the_processor_writes_every_codec() {
    let dir = common::folder("export_processor");
    let mut editor = film(&dir);
    let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/no-graphics-ffmpeg.sh");
    let codecs = [
        (Codec::H264, "h264", "libopenh264"),
        (Codec::Hevc, "hevc", "libkvazaar"),
        (Codec::Av1, "av1", "libsvtav1"),
    ];
    for (codec, name, encoder) in codecs {
        let target = dir.join(format!("{name}.mp4"));

        editor
            .export(&target)
            .with_codec(codec)
            .with_preset(Preset::Small)
            .with_ffmpeg(&program)
            .run(&AtomicBool::new(false), |_| {})
            .unwrap();

        let video = probe(
            &target,
            "v",
            "stream=codec_name,nb_read_frames:stream_tags=encoder",
        );
        assert_has(&video, &format!("codec_name={name}"));
        assert_has(&video, "nb_read_frames=90");
        assert!(video.contains(encoder), "not by {encoder}:\n{video}");
        let size = Size {
            width: 1280,
            height: 720,
        };
        assert_pictures_match_the_preview(&mut editor, &target, size, &[75]);
    }
}

/// With whatever encodes best on this machine.
#[test]
fn hevc_and_av1_are_written_as_chosen() {
    let dir = common::folder("export_codecs");
    let editor = film(&dir);
    for (codec, name) in [(Codec::Hevc, "hevc"), (Codec::Av1, "av1")] {
        let target = dir.join(format!("{name}.mp4"));

        editor
            .export(&target)
            .with_codec(codec)
            .with_ffmpeg(ffmpeg())
            .run(&AtomicBool::new(false), |_| {})
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));

        let video = probe(&target, "v", "stream=codec_name,width,nb_read_frames");
        assert_has(&video, &format!("codec_name={name}"));
        assert_has(&video, "width=1920");
        assert_has(&video, "nb_read_frames=90");
    }
}

/// A detailed, moving, grainy picture, which takes all the bits an encoder is given.
#[test]
fn the_size_of_the_file_is_estimated_beforehand() {
    for rate in [30, 60] {
        assert_size_is_estimated(rate);
    }
}

fn assert_size_is_estimated(rate: u32) {
    let dir = common::folder(&format!("export_estimate_{rate}"));
    let source = dir.join("busy.mp4");
    let made = common::tool("ffmpeg")
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "testsrc2=size=1280x720:rate={rate}:duration=4,noise=alls=8:allf=t"
        ))
        .args(["-c:v", "libopenh264", "-b:v", "40M", "-pix_fmt", "yuv420p"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(made.success());
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(source)).unwrap();
    let layout = editor.layout();

    for preset in [Preset::FullHd, Preset::Small] {
        let target = dir.join("film.mp4");

        export_as(&editor, &target, preset);

        let (ratio, frame_rate) = (layout.aspect_ratio, layout.frame_rate);
        assert_eq!(frame_rate.per_second(), rate);
        let estimate = preset.estimated_bytes(Codec::H264, ratio, frame_rate, layout.length);
        let size = std::fs::metadata(&target).unwrap().len();
        let share = size as f64 / estimate as f64;
        assert!(
            (0.6..1.5).contains(&share),
            "{preset:?} at {rate}: {size} bytes, estimated {estimate}"
        );
    }
}

#[cfg(unix)]
#[test]
fn the_processor_takes_over_when_the_graphics_card_gives_up() {
    let (editor, target) = red_film_over_an_old_one("graphics_busy");
    let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media/busy-graphics-ffmpeg.sh");
    let mut shares = vec![0.0];

    editor
        .export(&target)
        .with_ffmpeg(&program)
        .run(&AtomicBool::new(false), |share| shares.push(share))
        .unwrap();

    let video = probe(
        &target,
        "v",
        "stream=codec_name,nb_read_frames:stream_tags=encoder",
    );
    assert_has(&video, "nb_read_frames=30");
    assert!(video.contains("libopenh264"), "{video}");
    assert!(
        shares.windows(2).all(|pair| pair[0] < pair[1]),
        "{shares:?}"
    );
}

/// What is put at the very end of the film is seen in the last picture, as in the preview.
#[test]
fn what_is_added_or_dragged_to_the_end_is_in_the_last_picture_of_the_export() {
    let dir = common::folder("export_at_the_end");
    let photo = dir.join("red.png");
    common::photo(&photo, (320, 180), |_, _| common::RED);
    let white = dir.join("white.png");
    common::photo(&white, (320, 180), |_, _| [255; 3]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(photo)).unwrap();
    let end = editor.layout().length;
    let without = editor
        .picture_at(end - Duration::from_millis(34), SMALL)
        .unwrap();
    let added = editor.apply(Edit::AddOverlay {
        path: white,
        at: Duration::ZERO,
    });
    let Some(editor::Item::Overlay(overlay)) = added.unwrap() else {
        panic!("no overlay")
    };
    editor
        .apply(Edit::MoveOverlay {
            overlay,
            to: end + Duration::from_secs(9),
        })
        .unwrap();
    editor
        .apply(Edit::AddText {
            at: end,
            text: Text {
                words: "The end".to_owned(),
                ..Text::default()
            },
        })
        .unwrap();

    // The picture that the export writes last.
    let film = editor.film();
    let layout = film.layout();
    let last = Film::frame_time(film.frames() - 1);
    assert!(
        layout.overlays[0].start <= last,
        "{:?}",
        layout.overlays[0].start
    );
    assert!(layout.texts[0].start <= last, "{:?}", layout.texts[0].start);
    let picture = film.pictures(SMALL).frame(film.frames() - 1).unwrap();
    assert_ne!(picture.bgra, without.bgra);
}

/// A program that lists these encoders, of which only the H.264 one works.
#[cfg(unix)]
#[test]
fn only_codecs_that_an_encoder_can_write_are_offered() {
    use std::os::unix::fs::PermissionsExt as _;
    let program = common::folder("writable_codecs").join("ffmpeg");
    std::fs::write(
        &program,
        "#!/bin/sh\ncase \"$*\" in\n*-encoders*) echo ' V..... libopenh264 V..... libsvtav1';;\n\
         *libsvtav1*) exit 1;;\nesac\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(editor::writable_codecs(Some(&program)), [Codec::H264]);
    assert_eq!(
        editor::writable_codecs(Some(&program.with_file_name("none"))),
        []
    );
    assert!(editor::writable_codecs(Some(&ffmpeg())).contains(&Codec::H264));
}

#[test]
fn what_a_crashed_export_left_beside_the_target_is_removed_by_the_next() {
    let dir = common::folder("export_leftovers");
    let abandoned = dir.join(".clint-export-999999-0");
    let running = dir.join(".clint-export-999999-1");
    for folder in [&abandoned, &running] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("sound.raw"), [0; 8]).unwrap();
        std::fs::write(folder.join("lock"), []).unwrap();
    }
    let held = std::fs::File::open(running.join("lock")).unwrap();
    held.try_lock().unwrap();
    let mut editor = Editor::new().unwrap();
    let card = TitleCard::default();
    let playhead = Duration::ZERO;
    editor
        .apply(Edit::InsertTitleCard { playhead, card })
        .unwrap();

    export(&editor, &dir.join("film.mp4"));

    assert!(!abandoned.exists());
    assert!(running.join("sound.raw").exists());
}

#[test]
fn chosen_colours_are_the_same_in_the_export_as_in_the_preview() {
    let dir = common::folder("export_colours");
    let chosen = Colours {
        text: Some([230, 40, 40]),
        background: Some(editor::Background::Colour([240, 220, 40])),
    };
    let mut editor = Editor::new().unwrap();
    let playhead = Duration::ZERO;
    let card = TitleCard {
        font: Default::default(),
        text: "HHHH".into(),
        style: TextStyle::Big,
        background: [0x1f, 0x5c, 0x63],
        colours: chosen,
        animation: Default::default(),
    };
    editor
        .apply(Edit::InsertTitleCard { playhead, card })
        .unwrap();
    let text = Text {
        words: "HHHH".into(),
        position: Some([0.5, 0.2]),
        colours: chosen,
        animation: Default::default(),
        ..Text::default()
    };
    editor.apply(Edit::AddText { at: playhead, text }).unwrap();
    let target = dir.join("film.mp4");

    export(&editor, &target);

    let preview = editor.picture_at(Duration::ZERO, FULL_HD).unwrap();
    let exported = decoded(&target, 0);
    let (mut boxes, mut total) = (0, 0u64);
    for y in 0..FULL_HD.height {
        for x in 0..FULL_HD.width {
            let seen = common::colour_at(&preview, x, y);
            let at = ((y * FULL_HD.width + x) * 3) as usize;
            let written = &exported[at..at + 3];
            total += (0..3)
                .map(|i| u64::from(seen[i].abs_diff(written[i])))
                .sum::<u64>();
            boxes += u32::from(written[0] > 220 && written[1] > 200 && written[2] < 70);
        }
    }
    let mean = total as f64 / f64::from(FULL_HD.width * FULL_HD.height * 3);
    assert!(mean < 3.0, "the pictures differ by {mean:.2}");
    // Both boxes are there.
    assert!(boxes > 20_000, "{boxes}");
}
