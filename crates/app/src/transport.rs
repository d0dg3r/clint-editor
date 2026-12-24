//! Playback in the window: the player with its sound output, and play and pause with the
//! film time between the preview and the film strip.

use crate::messages::decimal;
use crate::sound::Output;
use crate::view::MainView;
use editor::{Film, Player, Size};
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

/// The resolution the preview is composed in, as the shorter side of the picture. Playback
/// takes less while pictures are dropped.
const PREVIEW: u32 = 1080;

/// The size the preview of this film is composed in.
fn preview_size(film: &Film) -> Size {
    film.layout().aspect_ratio.size(PREVIEW)
}

pub struct Transport {
    // Dropped first: it pulls from the player.
    pub output: Output,
    pub player: Player,
    /// While the playhead is dragged: whether the film was playing before.
    pub dragging: Option<bool>,
    /// Whether the film was playing at the last redraw.
    pub was_playing: bool,
    /// Where playback is to pause by itself, to show a part of the film.
    pub stop_at: Option<Duration>,
}

impl Transport {
    /// Also returns why there is no sound, if so.
    pub fn new(film: Film) -> (Transport, Option<String>) {
        let size = preview_size(&film);
        let mut player = Player::new(film, size);
        player.adapt_quality();
        let (output, silent_because) = Output::open(player.sound_feed());
        let transport = Transport {
            output,
            player,
            dragging: None,
            was_playing: false,
            stop_at: None,
        };
        (transport, silent_because)
    }

    /// Takes over an edited film, see `Player::set_film`.
    pub fn set_film(&mut self, film: Film) -> bool {
        self.player.set_size(preview_size(&film));
        self.player.set_film(film)
    }

    /// The play button and where the playhead stands in the film. The length is told: while
    /// a clip is trimmed, the player holds a film without transitions, which is longer.
    pub fn controls(
        &self,
        position: Duration,
        length: Duration,
        // Without room for words, the play button has its sign only.
        narrow: bool,
        cx: &mut Context<MainView>,
    ) -> impl IntoElement {
        let playing = self.player.is_playing() || self.dragging == Some(true);
        let (label, hint) = if playing {
            (t!("pause"), t!("pause_keys"))
        } else {
            (t!("play"), t!("play_keys"))
        };
        let play = Button::new("play")
            .tooltip(hint.into_owned())
            .map(|button| {
                if narrow {
                    button.icon(if playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                } else {
                    button.label(label.into_owned()).min_w(px(96.))
                }
            })
            .disabled(length.is_zero())
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)));
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(play)
            .child(div().child(format!("{} / {}", clock(position), clock(length))))
    }
}

/// A time as minutes, seconds and tenths, with hours only when there are some.
fn clock(time: Duration) -> String {
    let tenths = (time.as_millis() + 50) / 100;
    let (seconds, tenth) = (tenths / 10, tenths % 10);
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    let clock = if minutes >= 60 {
        format!("{}:{:02}:{seconds:02}.{tenth}", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}:{seconds:02}.{tenth}")
    };
    decimal(&clock)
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
