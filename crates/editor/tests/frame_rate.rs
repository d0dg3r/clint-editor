//! A film has 30 or 60 pictures per second, which its first video selects.

mod common;

use common::sound::add_sound;
use editor::{
    AspectRatio, Codec, Edit, Editor, Film, FrameRate, Item, Overlay, Place, Preset, SAMPLE_RATE,
    Size, Speed, TitleCard, Transition, TransitionKind,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Half a second of red with `rate` pictures per second.
fn clip(dir: &Path, rate: u32) -> PathBuf {
    let file = dir.join(format!("at_{rate}.mp4"));
    common::video_at(&file, rate, (64, 36), rate / 2, common::H264, |_, _, _| {
        common::RED
    });
    file
}

/// A film of one video with `rate` pictures per second.
fn film_of(dir: &Path, rate: u32) -> Editor {
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(clip(dir, rate))).unwrap();
    editor
}

#[test]
fn a_first_video_above_45_pictures_per_second_selects_60() {
    let dir = common::folder("rate_selected");
    for (source, film) in [
        (25, FrameRate::Thirty),
        (30, FrameRate::Thirty),
        (45, FrameRate::Thirty),
        (46, FrameRate::Sixty),
        (50, FrameRate::Sixty),
        (60, FrameRate::Sixty),
        (120, FrameRate::Sixty),
    ] {
        let editor = film_of(&dir, source);
        assert_eq!(editor.layout().frame_rate, film, "a source at {source}");
    }
}

#[test]
fn photos_title_cards_and_later_videos_do_not_select_the_frame_rate() {
    let dir = common::folder("rate_first_video");
    let photo = dir.join("photo.png");
    common::photo(&photo, (64, 36), |_, _| common::BLUE);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(photo)).unwrap();
    let card = TitleCard::default();
    let playhead = Duration::ZERO;
    editor
        .apply(Edit::InsertTitleCard { playhead, card })
        .unwrap();
    assert_eq!(editor.layout().frame_rate, FrameRate::Thirty);

    editor.apply(Edit::AddMedia(clip(&dir, 60))).unwrap();
    assert_eq!(editor.layout().frame_rate, FrameRate::Sixty);

    // Neither one at the end nor one put before the first.
    editor.apply(Edit::AddMedia(clip(&dir, 30))).unwrap();
    let path = clip(&dir, 25);
    editor.apply(Edit::InsertMedia { path, playhead }).unwrap();
    assert_eq!(editor.layout().frame_rate, FrameRate::Sixty);
}

#[test]
fn undo_and_redo_take_the_frame_rate_along() {
    let dir = common::folder("rate_undo");
    let mut editor = film_of(&dir, 60);

    editor.undo();
    assert_eq!(editor.layout().frame_rate, FrameRate::Thirty);
    editor.redo();
    assert_eq!(editor.layout().frame_rate, FrameRate::Sixty);

    // A film without a video has no first one yet.
    let video = editor.layout().clips[0].id;
    editor.apply(Edit::Delete(Item::Clip(video))).unwrap();
    editor.apply(Edit::AddMedia(clip(&dir, 30))).unwrap();
    assert_eq!(editor.layout().frame_rate, FrameRate::Thirty);
}

#[test]
fn a_saved_project_keeps_its_frame_rate() {
    let dir = common::folder("rate_saved");
    let project = dir.join("film.clint");
    let mut editor = film_of(&dir, 60);
    editor.save_as(&project).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(&project).unwrap();

    assert_eq!(reopened.layout().frame_rate, FrameRate::Sixty);
}

/// Saves the film as the app wrote it before films had a frame rate, and opens that.
fn reopened_as_from_before(mut editor: Editor, project: &Path) -> Editor {
    editor.save_as(project).unwrap();
    drop(editor);
    let text = std::fs::read_to_string(project).unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["version"], 4);
    json["version"] = serde_json::json!(3);
    std::fs::write(project, json.to_string()).unwrap();

    let mut reopened = Editor::new().unwrap();
    reopened.open(project).unwrap();
    reopened
}

#[test]
fn a_project_from_before_stays_at_30() {
    let dir = common::folder("rate_made_before");
    let project = dir.join("film.clint");
    let photo = dir.join("photo.png");
    common::photo(&photo, (64, 36), |_, _| common::BLUE);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(photo)).unwrap();

    let mut reopened = reopened_as_from_before(editor, &project);
    reopened.apply(Edit::AddMedia(clip(&dir, 60))).unwrap();
    assert_eq!(reopened.layout().frame_rate, FrameRate::Thirty);

    // Also after it has been saved in the new form.
    assert_eq!(reopened.save_status().wait(), editor::SaveState::Saved);
    drop(reopened);
    let mut again = Editor::new().unwrap();
    again.open(&project).unwrap();
    let video = again.layout().clips[1].id;
    again.apply(Edit::Delete(Item::Clip(video))).unwrap();
    again.apply(Edit::AddMedia(clip(&dir, 60))).unwrap();
    assert_eq!(again.layout().frame_rate, FrameRate::Thirty);
}

/// A project can hold sounds alone, once its clips are deleted.
#[test]
fn a_project_from_before_with_only_a_sound_stays_at_30() {
    let dir = common::folder("rate_made_before_sound");
    let project = dir.join("film.clint");
    let tone = dir.join("tone.mp4");
    common::sound::tone_video(&tone, 1, 440, 48_000, &["-c:a", "aac"]);
    let mut editor = film_of(&dir, 30);
    let at = Duration::ZERO;
    editor.apply(Edit::AddSound { path: tone, at }).unwrap();
    let video = editor.layout().clips[0].id;
    editor.apply(Edit::Delete(Item::Clip(video))).unwrap();

    let mut reopened = reopened_as_from_before(editor, &project);
    reopened.apply(Edit::AddMedia(clip(&dir, 60))).unwrap();

    assert_eq!(reopened.layout().frame_rate, FrameRate::Thirty);
}

#[test]
fn an_empty_project_from_before_may_still_choose() {
    let dir = common::folder("rate_made_before_empty");
    let project = dir.join("film.clint");
    let mut editor = film_of(&dir, 30);
    let video = editor.layout().clips[0].id;
    editor.apply(Edit::Delete(Item::Clip(video))).unwrap();

    let mut reopened = reopened_as_from_before(editor, &project);
    reopened.apply(Edit::AddMedia(clip(&dir, 60))).unwrap();

    assert_eq!(reopened.layout().frame_rate, FrameRate::Sixty);
}

/// Eight upright bars that write the number of a picture in binary, white for one.
fn numbered(frame: u32, x: u32, width: u32) -> [u8; 3] {
    let bit = x * 8 / width;
    if frame >> bit & 1 == 1 {
        [235; 3]
    } else {
        [20; 3]
    }
}

/// A video of 160 by 90 whose pictures say their numbers.
fn counting(dir: &Path, rate: u32, frames: u32) -> PathBuf {
    let file = dir.join(format!("counting_{rate}_{frames}.mp4"));
    common::video_at(
        &file,
        rate,
        (160, 90),
        frames,
        common::H264,
        |frame, x, _| numbered(frame, x, 160),
    );
    file
}

/// The pictures of an exported 720p film, each as RGB.
fn decoded(file: &Path) -> Vec<Vec<u8>> {
    let output = common::tool("ffmpeg")
        .arg("-i")
        .arg(file)
        .args(["-fps_mode", "passthrough"])
        .args(["-vf", "scale=in_color_matrix=bt709:in_range=tv"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let (pictures, _) = output.stdout.as_chunks::<{ 1280 * 720 * 3 }>();
    pictures.iter().map(|picture| picture.to_vec()).collect()
}

/// The number that is written `down` pixels from the top, over the bars from `left` on,
/// `width` wide.
fn number_in(picture: &[u8], [left, down, width]: [usize; 3]) -> u32 {
    (0..8)
        .filter(|bit| {
            let x = left + (2 * bit + 1) * width / 16;
            picture[(down * 1280 + x) * 3] > 128
        })
        .map(|bit| 1 << bit)
        .sum()
}

/// Exports the film and says for each picture of the file the number written there.
fn exported_numbers(editor: &Editor, target: &Path, at: [usize; 3]) -> Vec<u32> {
    export(editor, target);
    decoded(target)
        .iter()
        .map(|picture| number_in(picture, at))
        .collect()
}

/// The numbers of the whole picture.
const WHOLE: [usize; 3] = [0, 360, 1280];

fn export(editor: &Editor, target: &Path) {
    export_at(editor, target, None);
}

/// As the film says, or at the rate chosen for this export.
fn export_at(editor: &Editor, target: &Path, chosen: Option<FrameRate>) {
    let program = Path::new(env!("FFMPEG_DIR"))
        .join("bin")
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let mut job = editor
        .export(target)
        .with_ffmpeg(program)
        .with_preset(Preset::Small);
    if let Some(rate) = chosen {
        job = job.with_frame_rate(rate);
    }
    job.run(&AtomicBool::new(false), |_| {}).unwrap();
}

/// What `ffprobe` says about one entry of one stream.
fn probe(file: &Path, stream: &str, entry: &str) -> String {
    let output = common::tool("ffprobe")
        .args(["-count_frames", "-select_streams", stream])
        .args(["-show_entries", &format!("stream={entry}")])
        .args(["-of", "default=nw=1:nk=1"])
        .arg(file)
        .output()
        .unwrap();
    assert!(output.status.success(), "ffprobe failed for {file:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// The time at which the sound of a file first gets loud, in seconds.
fn first_heard(file: &Path) -> f64 {
    let output = common::tool("ffmpeg")
        .arg("-i")
        .arg(file)
        .args(["-map", "0:a", "-ac", "1", "-f", "f32le", "-"])
        .output()
        .unwrap();
    let (samples, _) = output.stdout.as_chunks::<4>();
    let heard = samples
        .iter()
        .map(|&sample| f32::from_le_bytes(sample))
        .position(|sample| sample.abs() > 0.2)
        .unwrap();
    heard as f64 / f64::from(SAMPLE_RATE)
}

#[test]
fn a_60_film_is_exported_with_60_different_pictures_a_second_and_sound_in_step() {
    let dir = common::folder("rate_export");
    // Four seconds, with a tone in the last half second.
    let silent = counting(&dir, 60, 240);
    let source = dir.join("with_sound.mp4");
    let tone = "gte(t,3.5)*0.5*sin(2*PI*440*t)";
    add_sound(&silent, &source, 4, tone, 48_000, &["-c:a", "aac"]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(source)).unwrap();
    let target = dir.join("film.mp4");

    let numbers = exported_numbers(&editor, &target, WHOLE);

    assert_eq!(probe(&target, "v", "r_frame_rate"), "60/1");
    assert_eq!(numbers, (0..240).collect::<Vec<_>>());
    for stream in ["v", "a"] {
        let length: f64 = probe(&target, stream, "duration").parse().unwrap();
        assert!((length - 4.0).abs() < 0.05, "{stream} lasts {length} s");
    }
    let heard = first_heard(&target);
    assert!((heard - 3.5).abs() < 0.03, "the tone begins at {heard} s");
}

#[test]
fn slower_and_faster_clips_are_right_at_60() {
    let dir = common::folder("rate_speed");
    let cases: [(Speed, Vec<u32>); 2] = [
        // Each picture of the source twice, or every other one.
        (Speed::Half, (0..120).map(|picture| picture / 2).collect()),
        (Speed::Double, (0..30).map(|picture| picture * 2).collect()),
    ];
    for (speed, expected) in cases {
        let mut editor = Editor::new().unwrap();
        editor
            .apply(Edit::AddMedia(counting(&dir, 60, 60)))
            .unwrap();
        let clip = editor.layout().clips[0].id;
        editor.apply(Edit::SetSpeed { clip, speed }).unwrap();

        let numbers = exported_numbers(&editor, &dir.join("film.mp4"), WHOLE);

        assert_eq!(numbers, expected, "{speed:?}");
    }
}

#[test]
fn an_overlay_moves_60_times_a_second_in_a_60_film() {
    let dir = common::folder("rate_overlay");
    let mut editor = film_of(&dir, 60);
    let path = counting(&dir, 60, 30);
    let at = Duration::ZERO;
    let added = editor.apply(Edit::AddOverlay { path, at }).unwrap();
    let Some(Item::Overlay(overlay)) = added else {
        panic!("no overlay")
    };
    // Over the whole picture.
    let to = Overlay {
        place: Place::Middle([0.5, 0.5]),
        size: 1.0,
        ..editor.layout().overlays[0].settings.clone()
    };
    editor.apply(Edit::SetOverlay { overlay, to }).unwrap();

    let numbers = exported_numbers(&editor, &dir.join("film.mp4"), WHOLE);

    assert_eq!(numbers, (0..30).collect::<Vec<_>>());
}

#[test]
fn a_transition_changes_60_times_a_second_in_a_60_film() {
    let dir = common::folder("rate_transition");
    let mut editor = film_of(&dir, 60);
    let blue = dir.join("blue.mp4");
    common::video_at(&blue, 60, (64, 36), 30, common::H264, |_, _, _| {
        common::BLUE
    });
    editor.apply(Edit::AddMedia(blue)).unwrap();
    let clip = editor.layout().clips[0].id;
    let transition = Some(Transition {
        kind: TransitionKind::Fade,
        length: common::ms(300),
    });
    editor
        .apply(Edit::SetTransition { clip, transition })
        .unwrap();
    let target = dir.join("film.mp4");

    export(&editor, &target);

    let output = common::tool("ffmpeg")
        .arg("-i")
        .arg(&target)
        .args(["-fps_mode", "passthrough"])
        .args([
            "-vf",
            "crop=2:2:640:360,scale=in_color_matrix=bt709:in_range=tv",
        ])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    let (pictures, _) = output.stdout.as_chunks::<12>();
    let red: Vec<u8> = pictures.iter().map(|picture| picture[0]).collect();
    // Half a second of each, of which the longest possible 0.25 s are both: pictures 15
    // to 29 of 45.
    assert_eq!(red.len(), 45);
    let changing = &red[15..30];
    assert!(
        changing
            .windows(2)
            .all(|pair| pair[0] > pair[1].saturating_add(2)),
        "{changing:?}"
    );
}

/// Two seconds of counting pictures at `rate` with a tone from the second one on, then
/// half a second of red and of blue with a fade between them: 2.75 s.
fn counting_red_and_blue(dir: &Path, rate: u32) -> Editor {
    let silent = counting(dir, rate, 2 * rate);
    let source = dir.join(format!("tone_{rate}.mp4"));
    let tone = "gte(t,1)*0.5*sin(2*PI*440*t)";
    add_sound(&silent, &source, 2, tone, 48_000, &["-c:a", "aac"]);
    let mut editor = Editor::new().unwrap();
    editor.apply(Edit::AddMedia(source)).unwrap();
    editor.apply(Edit::AddMedia(clip(dir, rate))).unwrap();
    let blue = dir.join("blue.mp4");
    common::video_at(&blue, rate, (64, 36), rate / 2, common::H264, |_, _, _| {
        common::BLUE
    });
    editor.apply(Edit::AddMedia(blue)).unwrap();
    let clip = editor.layout().clips[1].id;
    let transition = Some(Transition {
        kind: TransitionKind::Fade,
        length: common::ms(250),
    });
    editor
        .apply(Edit::SetTransition { clip, transition })
        .unwrap();
    editor
}

/// What every export of `counting_red_and_blue` has, whatever its rate. Gives its pictures.
fn check_length_and_sound(target: &Path, rate: &str) -> Vec<Vec<u8>> {
    assert_eq!(probe(target, "v", "r_frame_rate"), rate);
    for stream in ["v", "a"] {
        let length: f64 = probe(target, stream, "duration").parse().unwrap();
        assert!((length - 2.75).abs() < 0.05, "{stream} lasts {length} s");
    }
    let heard = first_heard(target);
    assert!((heard - 1.0).abs() < 0.03, "the tone begins at {heard} s");
    decoded(target)
}

/// The red in the middle of each picture, which must fall from each to the next.
fn assert_fading(pictures: &[Vec<u8>]) {
    let red: Vec<u8> = pictures
        .iter()
        .map(|picture| picture[(360 * 1280 + 640) * 3])
        .collect();
    assert!(
        red.windows(2)
            .all(|pair| pair[0] > pair[1].saturating_add(2)),
        "{red:?}"
    );
}

#[test]
fn a_30_film_can_be_exported_with_60_pictures_a_second() {
    let dir = common::folder("rate_chosen_60");
    let editor = counting_red_and_blue(&dir, 30);
    let target = dir.join("film.mp4");

    export_at(&editor, &target, Some(FrameRate::Sixty));

    let pictures = check_length_and_sound(&target, "60/1");
    assert_eq!(pictures.len(), 165);
    let numbers: Vec<u32> = pictures[..120]
        .iter()
        .map(|picture| number_in(picture, WHOLE))
        .collect();
    // Each picture of the source twice.
    assert_eq!(numbers, (0..120).map(|n| n / 2).collect::<Vec<_>>());
    // The fade goes on in every picture, from 2.25 s to 2.5 s.
    assert_fading(&pictures[135..150]);
    assert_eq!(editor.layout().frame_rate, FrameRate::Thirty);
}

#[test]
fn a_60_film_can_be_exported_with_30_pictures_a_second() {
    let dir = common::folder("rate_chosen_30");
    let editor = counting_red_and_blue(&dir, 60);
    let target = dir.join("film.mp4");

    export_at(&editor, &target, Some(FrameRate::Thirty));

    let pictures = check_length_and_sound(&target, "30/1");
    // 82 and a half, of which the last is written whole.
    assert_eq!(pictures.len(), 83);
    let numbers: Vec<u32> = pictures[..60]
        .iter()
        .map(|picture| number_in(picture, WHOLE))
        .collect();
    // Every other picture of the source.
    assert_eq!(numbers, (0..60).map(|n| n * 2).collect::<Vec<_>>());
    assert_fading(&pictures[68..75]);
    assert_eq!(editor.layout().frame_rate, FrameRate::Sixty);
}

#[test]
fn a_60_film_is_expected_to_be_half_as_large_again() {
    let second = Duration::from_secs(100);
    let size = |rate| Preset::FullHd.estimated_bytes(Codec::H264, AspectRatio::Wide, rate, second);

    // 12 and 18 million bits of picture a second, with 192,000 of sound.
    assert_eq!(size(FrameRate::Thirty), 152_400_000);
    assert_eq!(size(FrameRate::Sixty), 227_400_000);
}

/// The preview shows 30 pictures a second, also of a 60 film: a step goes to the next of
/// those, and a cut there begins with the picture that was seen.
#[test]
fn splitting_after_stepping_keeps_the_picture_that_was_shown() {
    let dir = common::folder("rate_step");
    let mut editor = Editor::new().unwrap();
    editor
        .apply(Edit::AddMedia(counting(&dir, 60, 60)))
        .unwrap();
    let size = Size {
        width: 160,
        height: 90,
    };
    // Twelve steps and, between two of the preview's pictures, a click.
    for at in [Film::frame_time(12), common::ms(725)] {
        let shown = editor.picture_at(at, size).unwrap();

        editor.apply(Edit::Split { at }).unwrap();

        assert_eq!(editor.picture_at(at, size).unwrap().bgra, shown.bgra);
        let layout = editor.layout();
        assert_eq!(layout.clips.last().unwrap().start, at);
        editor.undo();
    }
}
