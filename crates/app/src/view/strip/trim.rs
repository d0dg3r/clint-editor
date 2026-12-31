//! Trimming a clip or a sound by dragging one of its ends, and moving a sound by dragging it.
//! One movement of the mouse is one step to undo. While a clip is trimmed, the preview shows
//! the picture at the end that is being moved.

use super::Scale;
use crate::view::{MARGIN, MainView, lock};
use editor::{ClipKind, Edge, Edit, Editor, Item, PlacedClip};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use std::time::Duration;

const HANDLE: Pixels = px(12.);

/// The drag of a handle. It shows nothing at the mouse.
pub struct DragTrim;

impl Render for DragTrim {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// What is being dragged and from where.
#[derive(Clone, Copy)]
pub struct Held {
    pub item: Item,
    /// The end that is held; `None` for a sound held as a whole.
    pub edge: Option<Edge>,
    /// The point in the content where the end was when it was taken; for a whole sound, the
    /// film time it started at.
    pub from: Duration,
    /// How long a clip was shown then.
    pub shown: Duration,
    pub place: Place,
}

/// The film time of the picture at one end of a clip.
fn edge_time(clip: &PlacedClip, edge: Edge) -> Duration {
    match edge {
        Edge::Start => clip.start,
        Edge::End => clip.last_moment(),
    }
}

/// A handle or a sound that the mouse holds.
#[derive(Clone, Copy)]
pub struct Trimming {
    pub item: Item,
    pub edge: Option<Edge>,
    /// Where the mouse was pressed.
    pressed_at: Pixels,
    from: Duration,
    shown: Duration,
    /// For a sound, the film time of the end that is held, or of its start.
    film: Duration,
    /// How the mouse's way is read as time, where the handle is.
    reach: Scale,
    /// The scale of the film strip, held still so that the clips do not move under the mouse.
    pub strip: Scale,
    /// Whether something was changed, so that there is a step to end.
    moved: bool,
}

impl super::Strip {
    /// Whether a sound or an end of something is held and has been moved.
    pub(in crate::view) fn drags_edge(&self) -> bool {
        self.trimming.is_some_and(|held| held.moved)
    }

    /// Lets go of whatever the mouse holds in the strip, without ending a step.
    pub(in crate::view) fn let_go(&mut self) {
        self.trimming = None;
        self.held_text = None;
        self.held_overlay = None;
        self.snapped = None;
    }
}

/// What a handle needs to know about where it is.
#[derive(Clone, Copy)]
pub struct Place {
    /// How film time lies where the handle is.
    pub reach: Scale,
    /// How film time lies in the film strip.
    pub strip: Scale,
    /// The width of what the handle is an end of.
    pub width: Pixels,
}

impl MainView {
    /// A handle on one end of a clip, to be laid into the element that stands for it.
    pub(super) fn trim_handle(
        &self,
        clip: &PlacedClip,
        edge: Edge,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let from = match edge {
            Edge::Start => clip.content.start,
            Edge::End => clip.content.end,
        };
        let held = Held {
            item: Item::Clip(clip.id),
            edge: Some(edge),
            from,
            shown: clip.length,
            place,
        };
        self.handle(held, edge, cx)
    }

    /// A handle on one end of anything that has two, taking hold of `held`.
    pub(super) fn handle(&self, held: Held, edge: Edge, cx: &mut Context<Self>) -> Stateful<Div> {
        let number = match held.item {
            Item::Clip(id) => id.number(),
            Item::Sound(id) => id.number(),
            Item::Text(id) => id.number(),
            Item::Transition(id) => id.number(),
            Item::Overlay(id) => id.number(),
        };
        let name = match edge {
            Edge::Start => "trim-start",
            Edge::End => "trim-end",
        };
        let handle = div()
            .id((name, number))
            .absolute()
            .top_0()
            .bottom_0()
            .w(HANDLE.min(held.place.width / 3.))
            .flex()
            .items_center()
            .justify_center()
            .bg(cx.theme().primary)
            .cursor_col_resize()
            .child(div().w(px(2.)).h_1_3().bg(cx.theme().primary_foreground));
        match edge {
            Edge::Start => handle.left_0().rounded_l_md(),
            Edge::End => handle.right_0().rounded_r_md(),
        }
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.hold(held, event, window, cx);
            }),
        )
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_drag(DragTrim, |_, _, _, cx| cx.new(|_| DragTrim))
    }

    /// The mouse was pressed on a handle or a sound.
    pub(super) fn hold(
        &mut self,
        held: Held,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Neither is what lies below picked up nor the playhead moved.
        cx.stop_propagation();
        if self.busy {
            return;
        }
        self.end_trim(window, cx);
        self.end_adjusting(window, cx);
        let sound = match held.item {
            Item::Sound(id) => self.layout.sound(id),
            _ => None,
        };
        let film = sound.map_or(Duration::ZERO, |sound| match held.edge {
            Some(Edge::End) => sound.end(),
            _ => sound.start,
        });
        self.strip.trimming = Some(Trimming {
            film,
            item: held.item,
            edge: held.edge,
            pressed_at: event.position.x,
            from: held.from,
            shown: held.shown,
            reach: held.place.reach,
            strip: held.place.strip,
            moved: false,
        });
        self.select(Some(held.item), cx);
    }

    /// The change that the mouse, now at `mouse`, asks for.
    fn dragged(&mut self, held: Trimming, mouse: Pixels, window: &Window) -> Option<Edit> {
        let way = mouse - held.pressed_at;
        let time = held.reach.time(way.abs());
        let moved = |from: Duration, time: Duration, later: bool| {
            if later {
                from + time
            } else {
                from.saturating_sub(time)
            }
        };
        let later = way > px(0.);
        match (held.item, held.edge) {
            (Item::Clip(id), Some(edge)) => {
                let clip = self.layout.clip(id)?;
                let time = clip.content_length(time);
                Some(match clip.kind {
                    ClipKind::Video { .. } => Edit::Trim {
                        clip: id,
                        edge,
                        to: moved(held.from, time, later),
                    },
                    // A photo or title card has no source to stay within: pulling either end away from
                    // the other shows it for longer.
                    ClipKind::Photo { .. } | ClipKind::TitleCard(_) => Edit::SetLength {
                        clip: id,
                        length: moved(held.shown, time, later == (edge == Edge::End)),
                    },
                })
            }
            (Item::Sound(sound), Some(edge)) => {
                let at = moved(held.film, time, later);
                let (end, latest) = (Duration::ZERO, Duration::MAX);
                let at = self.snap(Some(held.item), at, end, latest, held.strip, window);
                // As far in the source as the end has gone in the film.
                let to = (held.from + at).saturating_sub(held.film);
                Some(Edit::TrimSound { sound, edge, to })
            }
            (Item::Sound(sound), None) => {
                // It does not leave the window, where it could not be taken again.
                let width = window.viewport_size().width - MARGIN * 2.;
                let seen = self.strip.viewport.scroll + width;
                let placed = self.layout.sound(sound)?;
                let (length, pinned) = (placed.length, placed.clip.is_some());
                let latest = if pinned {
                    self.latest_anchored()
                } else {
                    Duration::MAX
                };
                let to = moved(held.from, time, later);
                let to = self.snap(Some(held.item), to, length, latest, held.strip, window);
                let to = to.min(held.strip.time(seen - HANDLE * 2.));
                Some(Edit::MoveSound { sound, to })
            }
            // Clips are moved by dropping them.
            (Item::Clip(_), None) => None,
            // Texts and overlays are held in their lanes, see `text_lane` and
            // `overlay_lanes`.
            (Item::Text(_) | Item::Overlay(_) | Item::Transition(_), _) => None,
        }
    }

    /// Moves what is held along with the mouse.
    pub(super) fn trim_to(&mut self, mouse: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.strip.trimming else {
            return;
        };
        let Some(edit) = self.dragged(held, mouse, window) else {
            return;
        };
        let Some(editor) = self.editor.clone().filter(|_| !self.busy) else {
            return;
        };
        // The edge picture is shown on its own: a transition would mix it with another.
        let mut exact = None;
        {
            let mut editor = lock(&editor);
            editor.begin_step();
            // It may have been deleted with a key in the meantime.
            if editor.apply(edit).is_ok()
                && let (Item::Clip(id), Some(edge)) = (held.item, held.edge)
                && let Some(clip) = editor.layout().clip(id)
            {
                if !self.recording_holds() {
                    self.playhead = edge_time(clip, edge);
                    self.remember_playhead();
                }
                let cuts = editor.film_without_transitions();
                let exact_time = cuts.layout().clip(id).map(|clip| edge_time(clip, edge));
                exact = exact_time.map(|time| (cuts, time));
            }
        }
        if let Some(held) = &mut self.strip.trimming {
            held.moved = true;
        }
        self.message = None;
        self.film_changed(window, cx);
        if let Item::Sound(id) = held.item {
            let ends = self.layout.sound(id).map(|sound| match held.edge {
                Some(Edge::Start) => vec![sound.start],
                Some(Edge::End) => vec![sound.end()],
                None => vec![sound.start, sound.end()],
            });
            self.check_snap(&ends.unwrap_or_default(), cx);
        }
        // Also where the end could not be moved any further. A sound changes no picture,
        // and playback goes on.
        if matches!(held.item, Item::Clip(_)) {
            self.set_playhead(self.playhead, window, cx);
            if let (Some((cuts, time)), Some(transport)) = (exact, &mut self.transport) {
                transport.set_film(cuts);
                transport.player.show(time);
            }
        }
    }

    /// The mouse was released.
    pub(in crate::view) fn end_trim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(held) = self.strip.trimming.take()
            && held.moved
        {
            self.edit(window, cx, Editor::end_step);
        }
        self.strip.snapped = None;
        cx.notify();
    }
}
