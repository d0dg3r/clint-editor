//! HDR videos (HLG and PQ) in the colours of an ordinary screen.

mod common;

use common::hdr::{Curve, FFV1_10, Light, shown, video, video_through};
use common::{BLUE, assert_colour, colour_at, ms};
use editor::{Decoding, Edit, Editor, Item, Look, Overlay, Picture, Place, ShownPart, Size};
use std::path::Path;
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 640,
    height: 360,
};

const CURVES: [(Curve, &str); 2] = [(Curve::Hlg, "hlg"), (Curve::Pq, "pq")];

/// Greys and colours below where highlights are rolled off.
const PATCHES: [Light; 8] = [
    [0.02, 0.02, 0.02],
    [0.18, 0.18, 0.18],
    [0.4, 0.4, 0.4],
    [0.65, 0.65, 0.65],
    [0.4, 0.1, 0.05],
    [0.08, 0.3, 0.1],
    [0.1, 0.06, 0.5],
    [0.6, 0.5, 0.05],
];

fn editor_with(file: &Path, decoding: Decoding) -> Editor {
    let mut editor = Editor::with_decoding(decoding).unwrap();
    editor.apply(Edit::AddMedia(file.to_owned())).unwrap();
    editor
}

/// The middle of the `n`th of `strips` strips.
fn middle(picture: &Picture, n: usize, strips: usize) -> (u32, u32) {
    let x = picture.size.width as usize * (2 * n + 1) / (2 * strips);
    (x as u32, picture.size.height / 2)
}

/// The colours of the published formulas, within what rounding costs.
#[track_caller]
fn assert_patches(picture: &Picture, tolerance: u8, context: &str) {
    for (n, light) in PATCHES.into_iter().enumerate() {
        let (x, y) = middle(picture, n, PATCHES.len());
        let (found, expected) = (colour_at(picture, x, y), shown(light));
        assert!(
            found
                .iter()
                .zip(expected)
                .all(|(f, e)| f.abs_diff(e) <= tolerance),
            "{context}: patch {n} is {found:?}, expected {expected:?}"
        );
    }
}

#[test]
fn hdr_videos_show_the_colours_of_an_ordinary_screen() {
    let dir = common::folder("hdr_colours");
    for (curve, name) in CURVES {
        let file = dir.join(format!("{name}.mkv"));
        video(&file, curve, FFV1_10, (640, 360), 3, &PATCHES);
        for decoding in [Decoding::Auto, Decoding::CpuOnly] {
            let picture = editor_with(&file, decoding)
                .picture_at(Duration::ZERO, PREVIEW)
                .unwrap();

            assert_patches(&picture, 2, &format!("{name}, {decoding:?}"));
        }
    }
}

/// The formats a decoder hands over: AV1 gives P010 on the graphics card and yuv420p10le on
/// the CPU; other chroma layouts are converted first.
#[test]
fn every_way_of_decoding_ten_bits_gives_the_same_colours() {
    let dir = common::folder("hdr_layouts");
    let av1: &[&str] = &["-c:v", "libsvtav1", "-crf", "1", "-pix_fmt", "yuv420p10le"];
    for (curve, name) in CURVES {
        let mut files = vec![dir.join(format!("{name}.mp4"))];
        video(&files[0], curve, av1, (640, 360), 10, &PATCHES);
        for format in ["yuv422p10le", "yuv444p10le", "yuv420p12le"] {
            files.push(dir.join(format!("{name}_{format}.mkv")));
            let codec = ["-c:v", "ffv1", "-pix_fmt", format];
            video(
                files.last().unwrap(),
                curve,
                &codec,
                (640, 360),
                3,
                &PATCHES,
            );
        }
        for file in files {
            for decoding in [Decoding::Auto, Decoding::CpuOnly] {
                let picture = editor_with(&file, decoding)
                    .picture_at(Duration::ZERO, PREVIEW)
                    .unwrap();

                assert_patches(&picture, 3, &format!("{file:?}, {decoding:?}"));
            }
        }
    }
}

/// Takes the colours out of the video stream itself, so that only the MP4's `colr` box says
/// what they are. `more` are further settings of the stream's own, which the box outvotes.
fn tagged_in_the_container_only(source: &Path, target: &Path, more: &str) {
    let strip = format!(
        "av1_metadata=color_primaries=2:transfer_characteristics=2:matrix_coefficients=2{more}"
    );
    let status = common::tool("ffmpeg")
        .arg("-i")
        .arg(source)
        .args([
            "-c",
            "copy",
            "-bsf:v",
            &strip,
            "-movflags",
            "+write_colr",
            "-y",
        ])
        .arg(target)
        .status()
        .expect("cannot run ffmpeg");
    assert!(status.success(), "ffmpeg failed for {target:?}");
}

const AV1_10: &[&str] = &["-c:v", "libsvtav1", "-crf", "1", "-pix_fmt", "yuv420p10le"];

/// The large one is made smaller on the graphics card, if there is one.
#[test]
fn hdr_tagged_only_in_the_container_is_converted() {
    let dir = common::folder("hdr_container");
    for (curve, name) in CURVES {
        for (width, height) in [(640, 360), (3840, 2160)] {
            let tagged = dir.join(format!("{name}_{width}_tagged.mp4"));
            video(&tagged, curve, AV1_10, (width, height), 3, &PATCHES);
            let file = dir.join(format!("{name}_{width}.mp4"));
            tagged_in_the_container_only(&tagged, &file, "");
            for decoding in [Decoding::Auto, Decoding::CpuOnly] {
                let picture = editor_with(&file, decoding)
                    .picture_at(Duration::ZERO, PREVIEW)
                    .unwrap();

                assert_patches(&picture, 3, &format!("{name} {width}, {decoding:?}"));
            }
        }
    }
}

/// H.265 as phones write it, which the pinned `ffmpeg` cannot make everywhere.
#[test]
fn ten_bit_hevc_tagged_only_in_the_container_is_converted() {
    let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media");
    for (_, name) in CURVES {
        let file = media.join(format!("{name}_container.mp4"));
        for decoding in [Decoding::Auto, Decoding::CpuOnly] {
            let picture = editor_with(&file, decoding)
                .picture_at(Duration::ZERO, PREVIEW)
                .unwrap();

            assert_patches(&picture, 3, &format!("{name}, {decoding:?}"));
        }
    }
}

/// A stream that says nothing of its own counts as limited range to its decoder.
#[test]
fn hdr_in_full_range_tagged_only_in_the_container_is_converted() {
    let dir = common::folder("hdr_full_range");
    for (curve, name) in CURVES {
        let tagged = dir.join(format!("{name}_tagged.mp4"));
        let full = ",scale=out_range=pc";
        video_through(&tagged, curve, full, AV1_10, (640, 360), 3, &PATCHES);
        let file = dir.join(format!("{name}.mp4"));
        tagged_in_the_container_only(&tagged, &file, ":color_range=tv");
        for decoding in [Decoding::Auto, Decoding::CpuOnly] {
            let picture = editor_with(&file, decoding)
                .picture_at(Duration::ZERO, PREVIEW)
                .unwrap();

            assert_patches(&picture, 3, &format!("{name}, {decoding:?}"));
        }
    }
}

/// The preview makes a large picture smaller on the graphics card, if there is one.
#[test]
fn a_large_hdr_video_shown_small_keeps_its_colours() {
    let dir = common::folder("hdr_large");
    let av1: &[&str] = &["-c:v", "libsvtav1", "-crf", "1", "-pix_fmt", "yuv420p10le"];
    for (curve, name) in CURVES {
        let file = dir.join(format!("{name}.mp4"));
        video(&file, curve, av1, (3840, 2160), 3, &PATCHES);

        let picture = editor_with(&file, Decoding::Auto)
            .picture_at(Duration::ZERO, PREVIEW)
            .unwrap();

        println!("decoded with {:?}", picture.hardware_decoder);
        assert_patches(&picture, 3, name);
    }
}

/// Reference white, twice that, the brightest of a phone (1000 cd/m²) and beyond.
#[test]
fn highlights_are_rolled_off_instead_of_clipped() {
    let dir = common::folder("hdr_highlights");
    let strips = [1.0, 2.0, 1000.0 / 203.0].map(|value| [value; 3]);
    for (curve, name) in CURVES {
        let file = dir.join(format!("{name}.mkv"));
        video(&file, curve, FFV1_10, (640, 360), 3, &strips);

        let picture = editor_with(&file, Decoding::Auto)
            .picture_at(Duration::ZERO, PREVIEW)
            .unwrap();

        let [white, bright, brightest] = [0, 1, 2].map(|n| {
            let (x, y) = middle(&picture, n, strips.len());
            colour_at(&picture, x, y)[0]
        });
        let found = [white, bright, brightest];
        assert!((225..=250).contains(&white), "{name}: {found:?}");
        assert!(bright >= white + 5, "{name}: {found:?}");
        assert!(brightest >= bright + 2, "{name}: {found:?}");
        assert!(brightest < 255, "{name}: {found:?}");
    }
}

#[test]
fn thumbnails_and_effect_previews_show_the_same_colours() {
    let dir = common::folder("hdr_thumbnails");
    let file = dir.join("hlg.mkv");
    video(&file, Curve::Hlg, FFV1_10, (640, 360), 3, &PATCHES);

    let picture = Editor::new()
        .unwrap()
        .thumbnails()
        .picture(
            &file,
            Duration::ZERO,
            0,
            ShownPart::WHOLE,
            Look::default(),
            PREVIEW,
        )
        .unwrap();

    assert_patches(&picture, 2, "thumbnail");
}

#[test]
fn the_exported_film_has_the_colours_of_the_preview() {
    let dir = common::folder("hdr_export");
    let file = dir.join("pq.mkv");
    video(&file, Curve::Pq, FFV1_10, (640, 360), 15, &PATCHES);
    let editor = editor_with(&file, Decoding::Auto);
    let target = dir.join("film.mp4");
    let ffmpeg = Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));

    editor
        .export(&target)
        .with_ffmpeg(ffmpeg)
        .run(&Default::default(), |_| {})
        .unwrap();

    // Read back as the ordinary video it now is.
    let exported = editor_with(&target, Decoding::CpuOnly)
        .picture_at(ms(200), PREVIEW)
        .unwrap();
    assert_patches(&exported, 4, "export");
}

/// An HDR video lies over an ordinary one, partly see through, and is followed by it.
#[test]
fn hdr_and_ordinary_videos_mix() {
    let dir = common::folder("hdr_mixed");
    let (ordinary, hdr) = (dir.join("blue.mp4"), dir.join("hlg.mov"));
    common::video(&ordinary, (640, 360), 30, common::H264, |_, _, _| BLUE);
    let grey = [0.18; 3];
    // Half transparent, in the one codec here that keeps 10 bits and alpha.
    let ffv1_with_alpha = ["-c:v", "ffv1", "-pix_fmt", "yuva420p10le"];
    let half = ",format=yuva420p10le,geq=lum=p(X\\,Y):cb=p(X\\,Y):cr=p(X\\,Y):a=512";
    video_through(
        &hdr,
        Curve::Hlg,
        half,
        &ffv1_with_alpha,
        (640, 360),
        30,
        &[grey],
    );
    let alone = editor_with(&ordinary, Decoding::Auto)
        .picture_at(ms(500), PREVIEW)
        .unwrap();

    let mut editor = editor_with(&ordinary, Decoding::Auto);
    editor.apply(Edit::AddMedia(hdr.clone())).unwrap();
    let edit = Edit::AddOverlay {
        path: hdr,
        at: ms(0),
    };
    let Some(Item::Overlay(id)) = editor.apply(edit).unwrap() else {
        panic!("no overlay was added");
    };
    let mut to: Overlay = editor.layout().overlay(id).unwrap().settings.clone();
    to.place = Place::Middle([0.5, 0.5]);
    editor.apply(Edit::SetOverlay { overlay: id, to }).unwrap();

    let over = editor.picture_at(ms(500), PREVIEW).unwrap();
    let after = editor.picture_at(ms(1500), PREVIEW).unwrap();

    // Outside the overlay the ordinary video is exactly as without it.
    assert_eq!(over.bgra[..400], alone.bgra[..400]);
    assert_colour(&over, 10, 10, colour_at(&alone, 10, 10));
    let mix = [0, 1, 2].map(|i| ((u16::from(shown(grey)[i]) + u16::from(BLUE[i])) / 2) as u8);
    assert_colour(&over, 320, 180, mix);
    // The clip itself has no film behind it, so it is not see through.
    assert_colour(&after, 320, 180, shown(grey));
}
