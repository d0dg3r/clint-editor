//! The keys of the main window.

use gpui_kit::*;

/// Where the keys apply: the main window, but neither while text is typed nor while a menu
/// is open, which takes keys for itself and lets the rest go by.
pub const CONTEXT: &str = "Editor";
const ON_THE_FILM: Option<&str> = Some("Editor && !Input && !PopupMenu");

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
        KeyBinding::new("space", TogglePlay, ON_THE_FILM),
        KeyBinding::new("s", Split, ON_THE_FILM),
        KeyBinding::new("ctrl-d", Duplicate, ON_THE_FILM),
        // In a text field these keys stay with the words and the system clipboard.
        KeyBinding::new("ctrl-c", CopySelected, ON_THE_FILM),
        KeyBinding::new("ctrl-x", CutSelected, ON_THE_FILM),
        KeyBinding::new("ctrl-v", PasteCopied, ON_THE_FILM),
        KeyBinding::new("ctrl-a", SelectAllClips, ON_THE_FILM),
        KeyBinding::new("delete", DeleteSelected, ON_THE_FILM),
        KeyBinding::new("backspace", DeleteSelected, ON_THE_FILM),
        KeyBinding::new("ctrl-z", Undo, ON_THE_FILM),
        KeyBinding::new("ctrl-shift-z", Redo, ON_THE_FILM),
        KeyBinding::new("left", PreviousFrame, ON_THE_FILM),
        KeyBinding::new("right", NextFrame, ON_THE_FILM),
        KeyBinding::new("shift-left", PreviousSecond, ON_THE_FILM),
        KeyBinding::new("shift-right", NextSecond, ON_THE_FILM),
        KeyBinding::new("home", ToStart, ON_THE_FILM),
        KeyBinding::new("end", ToEnd, ON_THE_FILM),
        KeyBinding::new("escape", Deselect, ON_THE_FILM),
        // "=" and "+" share a key on some keyboards and not on others.
        KeyBinding::new("ctrl-+", ZoomIn, ON_THE_FILM),
        KeyBinding::new("ctrl-=", ZoomIn, ON_THE_FILM),
        KeyBinding::new("ctrl--", ZoomOut, ON_THE_FILM),
        KeyBinding::new("ctrl-0", ZoomFit, ON_THE_FILM),
    ]);
}
