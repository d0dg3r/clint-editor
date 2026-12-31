//! The keys of the main window.

use gpui_kit::*;

/// Where the keys apply: the main window, but not while text is typed.
pub const CONTEXT: &str = "Editor";
const OUTSIDE_TEXT: Option<&str> = Some("Editor && !Input");

gpui_kit::actions!(
    clint,
    [
        DeleteSelected,
        Undo,
        Redo,
        Deselect,
        TogglePlay,
        Split,
        Duplicate,
        CopySelected,
        CutSelected,
        PasteCopied,
        SelectAllClips,
        ZoomIn,
        ZoomOut,
        ZoomFit,
        PreviousFrame,
        NextFrame,
        PreviousSecond,
        NextSecond,
        ToStart,
        ToEnd
    ]
);

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("space", TogglePlay, OUTSIDE_TEXT),
        KeyBinding::new("s", Split, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-d", Duplicate, OUTSIDE_TEXT),
        // In a text field these keys stay with the words and the system clipboard.
        KeyBinding::new("ctrl-c", CopySelected, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-x", CutSelected, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-v", PasteCopied, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-a", SelectAllClips, OUTSIDE_TEXT),
        KeyBinding::new("delete", DeleteSelected, OUTSIDE_TEXT),
        KeyBinding::new("backspace", DeleteSelected, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-z", Undo, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-shift-z", Redo, OUTSIDE_TEXT),
        KeyBinding::new("left", PreviousFrame, OUTSIDE_TEXT),
        KeyBinding::new("right", NextFrame, OUTSIDE_TEXT),
        KeyBinding::new("shift-left", PreviousSecond, OUTSIDE_TEXT),
        KeyBinding::new("shift-right", NextSecond, OUTSIDE_TEXT),
        KeyBinding::new("home", ToStart, OUTSIDE_TEXT),
        KeyBinding::new("end", ToEnd, OUTSIDE_TEXT),
        KeyBinding::new("escape", Deselect, OUTSIDE_TEXT),
        // "=" and "+" share a key on some keyboards and not on others.
        KeyBinding::new("ctrl-+", ZoomIn, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-=", ZoomIn, OUTSIDE_TEXT),
        KeyBinding::new("ctrl--", ZoomOut, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-0", ZoomFit, OUTSIDE_TEXT),
    ]);
}
