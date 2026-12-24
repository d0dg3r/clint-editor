//! The keys of the main window.

use gpui_kit::*;

/// Where the keys apply: the main window, but not while text is typed.
pub const CONTEXT: &str = "Editor";
const OUTSIDE_TEXT: Option<&str> = Some("Editor && !Input");

gpui_kit::actions!(
    clint,
    [DeleteSelected, Undo, Redo, Deselect, TogglePlay, Split]
);

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("space", TogglePlay, OUTSIDE_TEXT),
        KeyBinding::new("s", Split, OUTSIDE_TEXT),
        KeyBinding::new("delete", DeleteSelected, OUTSIDE_TEXT),
        KeyBinding::new("backspace", DeleteSelected, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-z", Undo, OUTSIDE_TEXT),
        KeyBinding::new("ctrl-shift-z", Redo, OUTSIDE_TEXT),
        KeyBinding::new("escape", Deselect, OUTSIDE_TEXT),
    ]);
}
