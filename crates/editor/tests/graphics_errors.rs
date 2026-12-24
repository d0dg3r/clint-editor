//! A graphics card that runs out of memory or is lost does not end the program: the
//! picture or export fails with a reason, and the next one works. The failures are
//! injected.

mod common;

use editor::{
    Edit, Editor, ExportError, GraphicsFault, PictureError, RenderError, Size, TitleCard,
};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const PREVIEW: Size = Size {
    width: 320,
    height: 180,
};

/// A video, then a title card that it changes into.
fn film(dir: &Path) -> Editor {
    let video = dir.join("red.mp4");
    common::video(&video, (320, 180), 30, common::H264, |_, _, _| common::RED);
    let mut editor = Editor::new().unwrap();
    let clip = editor.apply(Edit::AddMedia(video)).unwrap().unwrap();
    editor
        .apply(Edit::InsertTitleCard {
            playhead: Duration::ZERO,
            card: TitleCard::default(),
        })
        .unwrap();
    let editor::Item::Clip(clip) = clip else {
        unreachable!()
    };
    editor
        .apply(Edit::SetTransition {
            clip,
            transition: Some(editor::Transition {
                kind: editor::TransitionKind::Fade,
                length: Duration::from_millis(400),
            }),
        })
        .unwrap();
    editor
}

#[test]
fn a_picture_fails_with_a_reason_and_the_next_one_is_drawn() {
    let dir = common::folder("graphics_preview");
    let mut editor = film(&dir);

    // A single clip and a transition take different ways through the renderer.
    for time in [Duration::ZERO, Duration::from_millis(800)] {
        editor.inject_graphics_fault(GraphicsFault::OutOfMemory);
        assert_eq!(
            editor.picture_at(time, PREVIEW).unwrap_err(),
            PictureError::Render(RenderError::OutOfMemory)
        );
        editor.picture_at(time, PREVIEW).unwrap();

        editor.inject_graphics_fault(GraphicsFault::DeviceLost);
        assert!(matches!(
            editor.picture_at(time, PREVIEW),
            Err(PictureError::Render(RenderError::NoGraphics(_)))
        ));
        editor.picture_at(time, PREVIEW).unwrap();
    }
    let picture = editor.picture_at(Duration::ZERO, PREVIEW).unwrap();
    common::assert_colour(&picture, 160, 90, common::RED);
}

#[test]
fn an_export_fails_with_a_reason_and_keeps_the_old_film() {
    let dir = common::folder("graphics_export");
    let editor = film(&dir);
    let target = dir.join("film.mp4");
    std::fs::write(&target, "the old film").unwrap();
    let export = || {
        let program = Path::new(env!("FFMPEG_DIR"))
            .join("bin")
            .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
        editor
            .export(&target)
            .with_ffmpeg(program)
            .run(&AtomicBool::new(false), |_| {})
    };

    editor.inject_graphics_fault(GraphicsFault::OutOfMemory);

    assert_eq!(
        export(),
        Err(ExportError::Picture(PictureError::Render(
            RenderError::OutOfMemory
        )))
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "the old film");
    export().unwrap();
}
