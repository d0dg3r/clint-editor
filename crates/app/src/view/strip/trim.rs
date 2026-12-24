//! Trimming a clip by dragging one of its ends, in the film strip or in the trim bar. One
//! movement of the mouse is one step to undo, and the preview shows the picture at the end
//! that is being moved.

use super::Scale;
use crate::view::{MainView, lock};
use editor::{ClipId, ClipKind, Edge, Edit, Editor, Item, PlacedClip};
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

/// A handle that is held.
#[derive(Clone, Copy)]
pub struct Trimming {
    pub clip: ClipId,
    pub edge: Edge,
    /// Where the mouse was pressed.
    pressed_at: Pixels,
    /// The point in the content where the end was then.
    from: Duration,
    /// How long the clip was shown then.
    shown: Duration,
    /// How the mouse's way is read as time, where the handle is.
    reach: Scale,
    /// The scale of the film strip, held still so that the clips do not move under the mouse.
    pub strip: Scale,
    /// Whether the clip was changed, so that there is a step to end.
    moved: bool,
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
        let id = clip.id;
        let shown = clip.length;
        let from = match edge {
            Edge::Start => clip.content.start,
            Edge::End => clip.content.end,
        };
        let name = match edge {
            Edge::Start => "trim-start",
            Edge::End => "trim-end",
        };
        let handle = div()
            .id((name, id.number()))
            .absolute()
            .top_0()
            .bottom_0()
            .w(HANDLE.min(place.width / 3.))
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
                // Neither is the clip picked up nor the playhead moved.
                cx.stop_propagation();
                if this.busy {
                    return;
                }
                this.end_trim(window, cx);
                this.end_adjusting(window, cx);
                this.strip.trimming = Some(Trimming {
                    clip: id,
                    edge,
                    pressed_at: event.position.x,
                    from,
                    shown,
                    reach: place.reach,
                    strip: place.strip,
                    moved: false,
                });
                this.select(Some(Item::Clip(id)), cx);
            }),
        )
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_drag(DragTrim, |_, _, _, cx| cx.new(|_| DragTrim))
    }

    /// Moves the held end along with the mouse.
    pub(super) fn trim_to(&mut self, mouse: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.strip.trimming else {
            return;
        };
        let Some(clip) = self.layout.clip(held.clip) else {
            return;
        };
        let way = mouse - held.pressed_at;
        let time = clip.content_length(held.reach.time(way.abs()));
        let moved = |from: Duration, later: bool| {
            if later {
                from + time
            } else {
                from.saturating_sub(time)
            }
        };
        let edit = match clip.kind {
            ClipKind::Video { .. } => Edit::Trim {
                clip: held.clip,
                edge: held.edge,
                to: moved(held.from, way > px(0.)),
            },
            // A photo or title card has no source to stay within: pulling either end away
            // from the other shows it for longer.
            ClipKind::Photo { .. } | ClipKind::TitleCard(_) => Edit::SetLength {
                clip: held.clip,
                length: moved(held.shown, (way > px(0.)) == (held.edge == Edge::End)),
            },
        };
        let Some(editor) = self.editor.clone().filter(|_| !self.busy) else {
            return;
        };
        {
            let mut editor = lock(&editor);
            editor.begin_step();
            // The clip may have been deleted with a key in the meantime.
            if editor.apply(edit).is_ok()
                && let Some(clip) = editor.layout().clip(held.clip)
            {
                self.playhead = match held.edge {
                    Edge::Start => clip.start,
                    Edge::End => clip.last_moment(),
                };
            }
        }
        if let Some(held) = &mut self.strip.trimming {
            held.moved = true;
        }
        self.message = None;
        self.film_changed(window, cx);
        // Also where the end could not be moved any further.
        self.set_playhead(self.playhead, window, cx);
    }

    /// The mouse was released.
    pub(super) fn end_trim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(held) = self.strip.trimming.take()
            && held.moved
        {
            self.edit(window, cx, Editor::end_step);
        }
        cx.notify();
    }
}
