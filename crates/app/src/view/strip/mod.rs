//! The film strip below the preview: lanes above each other on one scale of film time, with
//! the playhead across them. It takes the drags that move the playhead and reorder clips.
//! The trim bar above it shows the source of the selected clip.

mod main_track;
mod overlay_lanes;
mod ruler;
mod seams;
mod sound_lanes;
mod text_lane;
mod thumbnails;
mod trim;
mod trim_bar;
mod waveforms;

use super::{MARGIN, MainView};
use editor::{ClipKind, Item, PlacedClip, Thumbnails, Waveforms};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use main_track::{DragClip, Landing};
use overlay_lanes::{DragOverlay, HeldOverlay};
use ruler::Scrub;
use rust_i18n::t;
use std::time::Duration;
use text_lane::{DragText, HeldText};
use trim::{DragTrim, Trimming};
use trim_bar::ScrubSource;

/// A shorter film does not fill the whole width, so that clips stay a handy size.
const SHORTEST_SHOWN: f32 = 8.;

/// View state of the strip.
pub struct Strip {
    thumbnails: thumbnails::Cache,
    /// Where the clip being dragged would land.
    landing: Option<Landing>,
    waveforms: waveforms::Cache,
    /// The handle or sound held by the mouse.
    trimming: Option<Trimming>,
    /// The text held in its lane.
    held_text: Option<HeldText>,
    /// The overlay held in its lane.
    held_overlay: Option<HeldOverlay>,
}

impl Strip {
    pub fn new(maker: Option<Thumbnails>, waveforms: Option<Waveforms>) -> Strip {
        Strip {
            thumbnails: thumbnails::Cache::new(maker),
            waveforms: waveforms::Cache::new(waveforms),
            landing: None,
            trimming: None,
            held_text: None,
            held_overlay: None,
        }
    }

    /// Holds back new pictures on the clips for a moment.
    pub fn hold_thumbnails(&mut self, held: bool) {
        self.thumbnails.paused = held;
    }

    /// Tries again to make the pictures that could not be made.
    pub fn retry_thumbnails(&mut self) {
        self.thumbnails.retry_failed();
        self.waveforms.retry_failed();
    }
}

/// How film time lies across the window. All lanes use the same.
#[derive(Clone, Copy)]
struct Scale {
    pixels_per_second: f32,
}

impl Scale {
    fn fit(length: Duration, width: Pixels) -> Scale {
        // A little room behind the film to drop a clip at its end.
        let shown = (length.as_secs_f32() * 1.03).max(SHORTEST_SHOWN);
        Scale {
            pixels_per_second: f32::from(width).max(1.) / shown,
        }
    }

    /// From a scale of film time to the one of a clip's content lying in the same place.
    fn of_content(self, clip: &PlacedClip) -> Scale {
        Scale {
            pixels_per_second: self.pixels_per_second / clip.speed.factor() as f32,
        }
    }

    /// And back: from a scale of a clip's content to the one of film time.
    fn of_film(self, clip: &PlacedClip) -> Scale {
        Scale {
            pixels_per_second: self.pixels_per_second * clip.speed.factor() as f32,
        }
    }

    fn x(&self, time: Duration) -> Pixels {
        px(time.as_secs_f32() * self.pixels_per_second)
    }

    fn time(&self, x: Pixels) -> Duration {
        Duration::from_secs_f32((f32::from(x) / self.pixels_per_second).max(0.))
    }
}

/// What a clip is called on the strip and in the panel.
pub fn clip_name(clip: &PlacedClip) -> String {
    match &clip.kind {
        ClipKind::TitleCard(card) => match card.text.trim().lines().next() {
            Some(line) => line.to_owned(),
            None => t!("title_card").into_owned(),
        },
        _ => clip
            .source()
            .map(crate::messages::file_name)
            .unwrap_or_default(),
    }
}

/// A length such as "2.5 s".
pub fn seconds(length: Duration) -> String {
    let number = format!("{:.1}", length.as_secs_f64());
    let number = number.replace('.', &t!("decimal_separator"));
    t!("seconds", number = number).into_owned()
}

impl MainView {
    /// The trim bar, while a clip is selected, and the film strip below it.
    pub(super) fn film_area(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let width = window.viewport_size().width - MARGIN * 2.;
        let scale = self
            .strip
            .trimming
            .map_or_else(|| Scale::fit(self.extent(), width), |held| held.strip);
        // Both show thumbnails, which are kept for as long as one of them does.
        self.strip.thumbnails.begin();
        let trim_bar = self.trim_bar(scale, window, cx);
        let film_strip = self.film_strip(scale, width, window, cx);
        self.strip.thumbnails.finish(window, cx);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DragTrim>, window, cx| {
                    this.trim_to(event.event.position.x, window, cx);
                }),
            )
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ScrubSource>, window, cx| {
                    this.seek_source(event.event.position.x, window, cx);
                }),
            )
            // Wherever the mouse is let go.
            .capture_any_mouse_up(cx.listener(|this, _, window, cx| this.end_trim(window, cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.end_trim(window, cx)),
            )
            .children(trim_bar)
            .child(film_strip)
    }

    /// The film time the strip has to show: the film, and the start of every sound, also
    /// of one that lies past the film's end.
    fn extent(&self) -> Duration {
        let length = self.layout.length;
        let starts = self.layout.sounds.iter().map(|sound| sound.start);
        let past = starts.filter(|&start| start >= length).max();
        past.map_or(length, |start| start + Duration::from_secs(1))
    }

    fn film_strip(
        &mut self,
        scale: Scale,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let ruler = self.ruler(scale, cx);
        let text_lane = self.text_lane(scale, cx);
        let overlay_lanes = self.overlay_lanes(scale, cx);
        let seams = self.seams(scale, cx);
        let main_track = self.main_track(scale, window, cx);
        let sound_lanes = self.sound_lanes(scale, width, cx);
        let playhead = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(scale.x(self.playhead) - px(1.))
            .w(px(2.))
            .bg(cx.theme().foreground);
        div()
            .id("strip")
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .overflow_hidden()
            // A click beside the clips ends the selection.
            .on_click(cx.listener(|this, _, _, cx| this.select(None, cx)))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<Scrub>, _, cx| {
                    let time = scale.time(event.event.position.x - event.bounds.left());
                    this.scrub_to(time, cx);
                }),
            )
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DragClip>, _, cx| {
                    let inside = event.bounds.contains(&event.event.position);
                    let dragged = event.drag(cx).id;
                    this.strip.landing = inside
                        .then(|| {
                            let x = event.event.position.x - event.bounds.left();
                            Landing::at(&this.layout, dragged, scale.time(x))
                        })
                        .flatten();
                    cx.notify();
                }),
            )
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DragText>, window, cx| {
                    this.drag_text(event.event.position.x, scale, window, cx);
                }),
            )
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DragOverlay>, window, cx| {
                    this.drag_overlay(event.event.position, scale, window, cx);
                },
            ))
            .on_drop(cx.listener(|this, dragged: &DragClip, window, cx| {
                if let Some(landing) = this.strip.landing.take() {
                    this.selection = Some(Item::Clip(dragged.id));
                    let to = landing.index;
                    this.apply(
                        editor::Edit::MoveClip {
                            clip: dragged.id,
                            to,
                        },
                        window,
                        cx,
                    );
                }
            }))
            .child(ruler)
            .children(text_lane)
            .children(overlay_lanes)
            .children(seams)
            .child(main_track)
            .children(sound_lanes)
            .child(playhead)
    }
}
