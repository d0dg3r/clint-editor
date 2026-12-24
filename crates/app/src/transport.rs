//! The playback controls below the preview: play and pause, the film time and the playhead.

use crate::sound::Output;
use crate::view::MainView;
use editor::{Film, Player, Size};
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::*;
use rust_i18n::t;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

actions!(clint, [TogglePlay]);

/// The key context in which the space bar plays and pauses.
pub const CONTEXT: &str = "Clint";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("space", TogglePlay, Some(CONTEXT))]);
}

pub struct Transport {
    // Dropped first: it pulls from the player.
    pub output: Output,
    pub player: Player,
    /// Where the bar of the playhead was drawn last.
    bar: Rc<Cell<Bounds<Pixels>>>,
    /// While the playhead is dragged: whether the film was playing before.
    dragging: Option<bool>,
}

impl Transport {
    /// Also returns why there is no sound, if so.
    pub fn new(film: Film, size: Size) -> (Transport, Option<String>) {
        let player = Player::new(film, size);
        let (output, silent_because) = Output::open(player.sound_feed());
        let transport = Transport {
            output,
            player,
            bar: Rc::default(),
            dragging: None,
        };
        (transport, silent_because)
    }

    pub fn toggle_play(&mut self) {
        if self.dragging.is_some() {
            return;
        }
        if self.player.is_playing() {
            self.player.pause();
        } else {
            self.player.play();
        }
    }

    fn time_at(&self, x: Pixels) -> Duration {
        let bar = self.bar.get();
        if bar.size.width <= px(0.) {
            return Duration::ZERO;
        }
        let part = ((x - bar.origin.x) / bar.size.width).clamp(0.0, 1.0);
        self.player.length().mul_f64(f64::from(part))
    }

    pub fn start_drag(&mut self, x: Pixels) {
        self.dragging = Some(self.player.is_playing());
        self.player.scrub(self.time_at(x));
    }

    /// Returns whether the playhead was being dragged.
    pub fn drag_to(&mut self, x: Pixels) -> bool {
        if self.dragging.is_some() {
            self.player.scrub(self.time_at(x));
        }
        self.dragging.is_some()
    }

    /// Shows the exact picture where the drag ended, and plays on if the film was playing.
    pub fn end_drag(&mut self, x: Pixels) -> bool {
        let Some(was_playing) = self.dragging.take() else {
            return false;
        };
        self.player.seek(self.time_at(x));
        if was_playing {
            self.player.play();
        }
        true
    }

    pub fn controls(&self, cx: &mut Context<MainView>) -> impl IntoElement {
        let (position, length) = (self.player.position(), self.player.length());
        let playing = self.player.is_playing() || self.dragging == Some(true);
        let label = if playing { t!("pause") } else { t!("play") };
        let play = Button::new("play")
            .label(label.into_owned())
            .min_w(px(96.))
            .disabled(length.is_zero())
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)));

        let part = if length.is_zero() {
            0.0
        } else {
            (position.as_secs_f32() / length.as_secs_f32()).min(1.0)
        };
        let bounds = self.bar.clone();
        let bar = div()
            .id("playhead")
            .flex_1()
            .h(px(24.))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.start_drag(event.position.x, cx)
                }),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(6.))
                    .rounded_full()
                    .bg(cx.theme().border)
                    .child(
                        // Only tells where the bar is.
                        canvas(move |drawn, _, _| bounds.set(drawn), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        div()
                            .h_full()
                            .w(relative(part))
                            .rounded_full()
                            .bg(cx.theme().primary),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(-4.))
                            .left(relative(part))
                            .ml(px(-7.))
                            .size(px(14.))
                            .rounded_full()
                            .bg(cx.theme().primary),
                    ),
            );

        div()
            .flex()
            .items_center()
            .gap_3()
            .child(play)
            .child(div().child(format!("{} / {}", clock(position), clock(length))))
            .child(bar)
    }
}

/// A time as minutes, seconds and tenths, with hours only when there are some.
fn clock(time: Duration) -> String {
    let tenths = (time.as_millis() + 50) / 100;
    let (seconds, tenth) = (tenths / 10, tenths % 10);
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if minutes >= 60 {
        format!("{}:{:02}:{seconds:02}.{tenth}", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}:{seconds:02}.{tenth}")
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Duration, clock};

    #[test]
    fn times_are_read_as_minutes_and_seconds() {
        assert_eq!(clock(Duration::ZERO), "0:00.0");
        assert_eq!(clock(Duration::from_millis(61_960)), "1:02.0");
        assert_eq!(clock(Duration::from_secs(3723)), "1:02:03.0");
    }
}
