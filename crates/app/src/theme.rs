//! Light and dark as the system says, with one accent colour.

use gpui_kit::component::Theme;
use gpui_kit::*;

/// Applies the system's appearance. Call again whenever it changes.
pub fn follow_system(window: &mut Window, cx: &mut App) {
    Theme::sync_system_appearance(Some(window), cx);
    // Changing the appearance reloads the colours, so the accent goes on top each time.
    Theme::update(cx, |theme| {
        let accent: Hsla = rgb(0x2563eb).into();
        let hover: Hsla = rgb(0x1d4ed8).into();
        let pressed: Hsla = rgb(0x1e40af).into();
        let on_accent: Hsla = rgb(0xffffff).into();
        let colors = &mut theme.colors;
        colors.primary = accent;
        colors.primary_hover = hover;
        colors.primary_active = pressed;
        colors.primary_foreground = on_accent;
        colors.button_primary = accent;
        colors.button_primary_hover = hover;
        colors.button_primary_active = pressed;
        colors.button_primary_foreground = on_accent;
        colors.ring = accent;
    });
}
