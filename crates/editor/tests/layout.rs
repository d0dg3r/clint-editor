mod common;

use editor::{Edit, Editor};
use std::time::Duration;

#[test]
fn an_added_video_becomes_a_clip_on_the_main_track() {
    let dir = common::folder("added_video");
    let file = dir.join("holiday.mp4");
    common::video(
        &file,
        (320, 180),
        60,
        common::H264,
        common::quarters(320, 180),
    );
    let mut editor = Editor::new().unwrap();

    editor.apply(Edit::AddVideo(file.clone())).unwrap();

    let layout = editor.layout();
    assert_eq!(layout.clips.len(), 1);
    assert_eq!(layout.clips[0].source(), Some(file.as_path()));
    assert_eq!(layout.clips[0].start, Duration::ZERO);
    assert_eq!(layout.clips[0].length, Duration::from_secs(2));
    assert_eq!(layout.length, Duration::from_secs(2));
}
