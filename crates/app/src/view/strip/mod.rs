//! The film strip below the preview: lanes above each other on one scale of film time, with
//! the playhead across them. It takes the drags that move the playhead and reorder clips.
//! The trim bar above it shows the source of the selected clip.

mod main_track;
mod overlay_lanes;
mod ruler;
mod seams;
mod snap;
mod sound_lanes;
mod text_lane;
mod thumbnails;
mod trim;
mod trim_bar;
mod viewport;
mod waveforms;

use super::selection::extending;
use super::{MARGIN, MainView};
use editor::{ClipId, ClipKind, Item, PlacedClip, Thumbnails, Waveforms};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use main_track::{DragClip, Ghost, Landing};
use overlay_lanes::{DragOverlay, HeldOverlay};
use ruler::Scrub;
use rust_i18n::t;
use std::time::Duration;
use text_lane::{DragText, HeldText};
use trim::{DragTrim, Trimming};
use trim_bar::ScrubSource;
use viewport::{STEP, Viewport};

/// A shorter film does not fill the whole width, so that clips stay a handy size.
const SHORTEST_SHOWN: f32 = 8.;
/// A window lower than this has no room for full text and overlay lanes beside the trim bar.
const SHORT: Pixels = px(800.);
/// Below this height, as in the smallest window, everything under the preview is squeezed.
const LOW: Pixels = px(600.);

pub fn is_low(window: &Window) -> bool {
    window.viewport_size().height < LOW
}

/// View state of the strip.
pub struct Strip {
    thumbnails: thumbnails::Cache,
    /// Where the clip being dragged would land.
    landing: Option<Landing>,
    /// What follows the mouse in the latest drag of clips.
    ghost: Option<WeakEntity<Ghost>>,
    waveforms: waveforms::Cache,
    /// The handle or sound held by the mouse.
    trimming: Option<Trimming>,
    /// The text held in its lane.
    held_text: Option<HeldText>,
    /// The overlay held in its lane.
    held_overlay: Option<HeldOverlay>,
    /// The playhead is held on the ruler.
    on_ruler: bool,
    /// The film time that what is dragged has snapped to.
    snapped: Option<Duration>,
    /// Whether Alt was held when what is dragged last moved.
    alt: bool,
    viewport: Viewport,
    /// The playhead at the last drawing: the strip follows it when it moves.
    seen_playhead: Duration,
    /// Where the scroll bar's thumb is held, from its left end.
    thumb_held: Pixels,
    /// The width at the last drawing.
    width: Pixels,
}

impl Strip {
    pub fn new(maker: Option<Thumbnails>, waveforms: Option<Waveforms>) -> Strip {
        Strip {
            thumbnails: thumbnails::Cache::new(maker),
            waveforms: waveforms::Cache::new(waveforms),
            landing: None,
            ghost: None,
            trimming: None,
            held_text: None,
            held_overlay: None,
            on_ruler: false,
            snapped: None,
            alt: false,
            viewport: Viewport::default(),
            seen_playhead: Duration::ZERO,
            thumb_held: px(0.),
            width: px(0.),
        }
    }

    /// The clips that are being dragged, if any are.
    pub(in crate::view) fn dragged_clips(&self, cx: &App) -> Option<Vec<ClipId>> {
        let ghost = self.ghost.as_ref().and_then(WeakEntity::upgrade)?;
        cx.has_active_drag().then(|| ghost.read(cx).clips.clone())
    }

    /// Lets go of dragged clips: they stay where they are.
    pub(in crate::view) fn leave_clips(&mut self) {
        self.landing = None;
        self.ghost = None;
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
        let shown = Scale::shown(length);
        Scale {
            pixels_per_second: f32::from(width).max(1.) / shown,
        }
    }

    /// The seconds a strip for this much film shows, with a little room behind the film to
    /// drop a clip at its end.
    fn shown(length: Duration) -> f32 {
        (length.as_secs_f32() * 1.03).max(SHORTEST_SHOWN)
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
    kind_name(&clip.kind)
}

pub fn kind_name(kind: &ClipKind) -> String {
    match kind {
        ClipKind::TitleCard(card) => match card.text.trim().lines().next() {
            Some(line) => line.to_owned(),
            None => t!("title_card").into_owned(),
        },
        ClipKind::Video { source } | ClipKind::Photo { source } => {
            crate::messages::file_name(source)
        }
    }
}

/// A length such as "2.5 s".
pub fn seconds(length: Duration) -> String {
    let number = crate::messages::decimal(&format!("{:.1}", length.as_secs_f64()));
    t!("seconds", number = number).into_owned()
}

impl MainView {
    /// The trim bar, while a clip is selected, and the film strip below it.
    pub(super) fn film_area(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let width = strip_width(window);
        let held = self.strip.trimming.map(|held| held.strip);
        let scale = held.unwrap_or_else(|| self.scale(width));
        let content = self.strip_content(scale);
        // Nothing may move under the mouse while something is held.
        let holding = held.is_some()
            || self.strip.held_text.is_some()
            || self.strip.held_overlay.is_some()
            || self.scrubbing();
        if !holding {
            let mut view = self.strip.viewport.clamped(width, content);
            if self.playhead != self.strip.seen_playhead {
                view = view.following(scale.x(self.playhead), width, content);
            }
            self.strip.viewport = view;
        }
        self.strip.seen_playhead = self.playhead;
        self.strip.width = width;
        // Both show thumbnails, which are kept for as long as one of them does.
        self.strip.thumbnails.begin();
        let trim_bar = self.trim_bar(scale, window, cx);
        let low = is_low(window);
        let short = window.viewport_size().height < SHORT;
        let collapsed = low || short && trim_bar.is_some();
        // Nothing to show before there is anything in the film.
        let film_strip = (!self.layout.clips.is_empty() || !self.layout.sounds.is_empty())
            .then(|| self.film_strip(scale, width, collapsed, window, cx));
        let scroll_bar = self.scroll_bar(width, content, cx);
        self.strip.thumbnails.finish(window, cx);
        div()
            .flex()
            .flex_col()
            .map(|area| if low { area.gap_1() } else { area.gap_3() })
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
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DragThumb>, _, cx| {
                    let left = event.event.position.x - MARGIN - this.strip.thumb_held;
                    this.scroll_strip_to(left * (content / width), width, content, cx);
                }),
            )
            // Wherever the mouse is let go.
            .capture_any_mouse_up(cx.listener(|this, _, window, cx| this.end_trim(window, cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.end_trim(window, cx)),
            )
            .children(trim_bar)
            .children(film_strip)
            .children(scroll_bar)
    }

    /// Whether the playhead has left the part of the strip that was drawn last.
    pub(super) fn strip_turns(&self) -> bool {
        let width = self.strip.width;
        let scale = self.scale(width);
        let view = self.strip.viewport;
        view.following(scale.x(self.playhead), width, self.strip_content(scale)) != view
    }

    fn scrubbing(&self) -> bool {
        self.transport
            .as_ref()
            .is_some_and(|transport| transport.dragging.is_some())
    }

    /// The scale of the film strip as it is zoomed.
    fn scale(&self, width: Pixels) -> Scale {
        let fit = Scale::fit(self.extent(), width).pixels_per_second;
        let zoom = self.strip.viewport.zoom.min(Viewport::most(fit));
        Scale {
            pixels_per_second: fit * zoom,
        }
    }

    /// Zooms by `factor`, holding still what lies `anchor` pixels from the left of the strip;
    /// without one the playhead, or the middle while that is not to be seen.
    fn zoom_strip(
        &mut self,
        factor: f32,
        anchor: Option<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.strip.trimming.is_some() {
            return;
        }
        let width = strip_width(window);
        let fit = Scale::fit(self.extent(), width).pixels_per_second;
        let most = Viewport::most(fit);
        let mut view = self.strip.viewport;
        view.zoom = view.zoom.min(most);
        let anchor = anchor.unwrap_or_else(|| {
            let playhead = self.scale(width).x(self.playhead) - view.scroll;
            if playhead >= px(0.) && playhead <= width {
                playhead
            } else {
                width / 2.
            }
        });
        // The strip's width while it is not zoomed, which may be more than the window's.
        let fitted = self
            .strip_content(Scale::fit(self.extent(), width))
            .max(width);
        self.strip.viewport = view.zoomed(factor, anchor, width, most, fitted);
        cx.notify();
    }

    pub(super) fn zoom_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.zoom_strip(STEP, None, window, cx);
    }

    pub(super) fn zoom_out(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.zoom_strip(1. / STEP, None, window, cx);
    }

    pub(super) fn zoom_to_fit(&mut self, cx: &mut Context<Self>) {
        self.strip.viewport = Viewport::default();
        cx.notify();
    }

    /// The buttons that zoom the film strip.
    pub(super) fn zoom_buttons(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.layout.clips.is_empty() && self.layout.sounds.is_empty();
        let fit = Scale::fit(self.extent(), strip_width(window)).pixels_per_second;
        let zoom = self.strip.viewport.zoom.min(Viewport::most(fit));
        let button = |id: &'static str, icon: IconName, tooltip: std::borrow::Cow<'_, str>| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .tooltip(tooltip.into_owned())
        };
        div()
            .flex()
            .child(
                button("zoom-out", IconName::Minus, t!("zoom_out"))
                    .disabled(empty || zoom <= 1.)
                    .on_click(cx.listener(|this, _, window, cx| this.zoom_out(window, cx))),
            )
            .child(
                button("zoom-fit", IconName::Maximize, t!("zoom_fit"))
                    .disabled(empty || zoom <= 1.)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_to_fit(cx))),
            )
            .child(
                button("zoom-in", IconName::Plus, t!("zoom_in"))
                    .disabled(empty || zoom >= Viewport::most(fit))
                    .on_click(cx.listener(|this, _, window, cx| this.zoom_in(window, cx))),
            )
    }

    fn scroll_strip_to(
        &mut self,
        scroll: Pixels,
        width: Pixels,
        content: Pixels,
        cx: &mut Context<Self>,
    ) {
        let view = Viewport {
            scroll,
            ..self.strip.viewport
        };
        self.strip.viewport = view.clamped(width, content);
        cx.notify();
    }

    /// Ctrl and the wheel zoom at the mouse; the wheel alone scrolls.
    fn wheel_strip(
        &mut self,
        event: &ScrollWheelEvent,
        content: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let way = event.delta.pixel_delta(window.line_height());
        if event.modifiers.control || event.modifiers.platform {
            let towards = if way.y == px(0.) { way.x } else { way.y };
            if towards != px(0.) {
                let factor = if towards > px(0.) { STEP } else { 1. / STEP };
                let anchor = event.position.x - MARGIN;
                self.zoom_strip(factor, Some(anchor), window, cx);
            }
        } else {
            let sideways = if way.x == px(0.) { way.y } else { way.x };
            let width = strip_width(window);
            let scroll = self.strip.viewport.scroll - sideways;
            self.scroll_strip_to(scroll, width, content, cx);
        }
    }

    /// Below the strip while it is wider than the window: where the window is in it.
    fn scroll_bar(
        &mut self,
        width: Pixels,
        content: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if content <= width + px(1.) {
            return None;
        }
        let size = (width * (width / content)).max(px(32.));
        let scroll = self.strip.viewport.scroll;
        let left = (width - size) * (scroll / (content - width));
        let thumb = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(left)
            .w(size)
            .rounded_full()
            .bg(cx.theme().muted_foreground.opacity(0.6));
        Some(
            div()
                .id("strip-scroll")
                .relative()
                .w_full()
                .h(px(10.))
                .flex_none()
                .rounded_full()
                .bg(cx.theme().muted)
                .child(thumb)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let x = event.position.x - MARGIN;
                        let held = x - left;
                        // Beside the thumb, it comes to the mouse.
                        this.strip.thumb_held = if held < px(0.) || held > size {
                            size / 2.
                        } else {
                            held
                        };
                        let to = (x - this.strip.thumb_held) * (content / width);
                        this.scroll_strip_to(to, width, content, cx);
                    }),
                )
                .on_drag(DragThumb, |_, _, _, cx| cx.new(|_| DragThumb)),
        )
    }

    /// The film time the strip has to show: the film, and the start of every sound, also
    /// of one that lies past the film's end.
    fn extent(&self) -> Duration {
        let length = self.layout.length;
        let starts = self.layout.sounds.iter().map(|sound| sound.start);
        let past = starts.filter(|&start| start >= length).max();
        past.map_or(length, |start| start + Duration::from_secs(1))
    }

    /// How wide the strip is drawn: what it shows without scrolling, and further to the end
    /// of whatever lies past the film's end, which is reached by scrolling.
    fn strip_content(&self, scale: Scale) -> Pixels {
        let sounds = self.layout.sounds.iter().map(|sound| sound.end());
        let texts = self.layout.texts.iter().map(|text| text.end());
        let overlays = self.layout.overlays.iter().map(|overlay| overlay.end());
        let last = sounds
            .chain(texts)
            .chain(overlays)
            .max()
            .unwrap_or_default();
        let shown = Duration::from_secs_f32(Scale::shown(self.extent()));
        scale.x(shown.max(last))
    }

    fn film_strip(
        &mut self,
        scale: Scale,
        width: Pixels,
        collapsed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let scroll = self.strip.viewport.scroll;
        let content = self.strip_content(scale);
        let ruler = self.ruler(scale, width, cx);
        let text_lane = self.text_lane(scale, collapsed, cx);
        let overlay_lanes = self.overlay_lanes(scale, collapsed, cx);
        let seams = self.seams(scale, cx);
        let main_track = self.main_track(scale, width, window, cx);
        let sound_lanes = self.sound_lanes(scale, width, window, cx);
        let snap_line = self.snap_line(scale, cx);
        let playhead = self
            .places
            .playhead(move |time| Some(scale.x(time) - scroll));
        // All lanes, as wide as the zoom makes them and moved by the scrolling.
        let lanes = div()
            .relative()
            .left(-scroll)
            .w(content.max(width))
            .flex()
            .flex_col()
            .gap_1()
            .child(ruler)
            .children(text_lane)
            .children(overlay_lanes)
            .children(seams)
            .child(main_track)
            .children(sound_lanes)
            .children(snap_line);
        div()
            .id("strip")
            .w_full()
            .overflow_hidden()
            .on_scroll_wheel(
                cx.listener(move |this, event: &ScrollWheelEvent, window, cx| {
                    this.wheel_strip(event, content, window, cx);
                }),
            )
            // Whatever is clicked here, the keys are the film's again, not a text field's.
            .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
            }))
            // A click beside the clips ends the selection.
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                // A Ctrl+click that missed takes nothing away.
                if !extending(event.modifiers()) {
                    this.select(None, cx);
                }
            }))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<Scrub>, window, cx| {
                    // Escape may have let go of it.
                    if this.strip.on_ruler {
                        let x = event.event.position.x - event.bounds.left();
                        let time = scale.time(x + this.strip.viewport.scroll);
                        this.scrub_ruler(time, scale, window, cx);
                    }
                }),
            )
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DragClip>, _, cx| {
                    let inside = event.bounds.contains(&event.event.position);
                    let dragged = event.drag(cx);
                    let (moving, pressed) = (dragged.moving.clone(), dragged.id);
                    this.strip.landing = moving.filter(|_| inside).and_then(|moving| {
                        let x = event.event.position.x - event.bounds.left();
                        let time = scale.time(x + this.strip.viewport.scroll);
                        Landing::at(&this.layout, &moving, pressed, time)
                    });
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
                let Some(moving) = dragged.moving.clone() else {
                    this.message = Some(t!("move_only_clips").into_owned());
                    cx.notify();
                    return;
                };
                if let Some(landing) = this.strip.landing.take() {
                    // A drag of a selected clip keeps the selection.
                    if !this.selection.contains(Item::Clip(dragged.id)) {
                        this.selection.set(Some(Item::Clip(dragged.id)));
                    }
                    let edit = editor::Edit::MoveClips {
                        clips: moving,
                        to: landing.index,
                    };
                    this.apply(edit, window, cx);
                }
            }))
            .relative()
            .child(lanes)
            .child(playhead)
    }
}

/// The drag of the scroll bar's thumb. It shows nothing at the mouse.
struct DragThumb;

impl Render for DragThumb {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The part of the window the film strip is seen in.
fn strip_width(window: &Window) -> Pixels {
    window.viewport_size().width - MARGIN * 2.
}

/// The height of a lane of texts or overlays, and of one collapsed to a thin line.
const ROW: Pixels = px(24.);
const LINE: Pixels = px(6.);

/// How high the rows of those lanes are.
fn row_height(collapsed: bool) -> Pixels {
    if collapsed { LINE } else { ROW }
}
