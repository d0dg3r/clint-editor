//! The frame on the preview around the selected text or overlay, by which it is moved and,
//! with the grip in one corner, resized.

use super::{MainView, lock};
use editor::{Corner, Item, OVERLAY_SIZE, Place, Size, TEXT_SCALE, Text};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// The shorter side of the picture the preview composes, as in `transport.rs`.
const PREVIEW: u32 = 1080;
pub(super) const GRIP: Pixels = px(14.);

/// What is held on the preview.
#[derive(Clone, Copy)]
struct Held {
    /// The grip in the corner resizes; anywhere else moves.
    resize: bool,
    pressed_at: Point<Pixels>,
    /// The middle then, as fractions of the picture.
    middle: [f32; 2],
    /// The text's scale or the overlay's size then.
    size: f32,
    /// How wide it was then.
    width: Pixels,
    /// Where the grip is from the middle: right or left, down or up.
    grip: [f32; 2],
    /// How much wider it gets as the grip moves: 2 where it grows to both sides.
    growth: f32,
}

/// The drag of a text or overlay on the preview. It shows nothing at the mouse.
pub(super) struct DragOnPicture;

impl Render for DragOnPicture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Default)]
pub struct Handles {
    /// Where the preview is in the window, as of the last drawing.
    preview: Option<Bounds<Pixels>>,
    /// Where the selected text lies on the picture, and what that was measured for.
    area: Option<(Text, Size, Option<[f32; 4]>)>,
    held: Option<Held>,
}

/// What a frame goes around.
struct Framed {
    /// Left, top, width and height as fractions of the picture.
    area: [f32; 4],
    size: f32,
    /// The corner it stays in while it is resized, if it lies in one.
    corner: Option<Corner>,
}

impl MainView {
    /// The size of the film's picture, whose shape the user chooses.
    fn film_size(&self) -> Size {
        self.layout.aspect_ratio.size(PREVIEW)
    }

    /// Where the selected text lies on the picture. Measured only when it has changed, and
    /// not while the editor is busy with files.
    fn text_area(&mut self) -> Option<[f32; 4]> {
        let text = self.selected_text()?.text.clone();
        let size = self.film_size();
        if self
            .handles
            .area
            .as_ref()
            .is_none_or(|(of, at, _)| *of != text || *at != size)
        {
            let editor = self.editor.clone().filter(|_| !self.busy)?;
            let area = lock(&editor).text_area(&text, size);
            self.handles.area = Some((text, size, area));
        }
        self.handles.area.as_ref()?.2
    }

    /// The selected text or overlay, if it is in the picture the preview shows.
    fn framed(&mut self) -> Option<Framed> {
        let playing = self
            .transport
            .as_ref()
            .is_some_and(|transport| transport.player.is_playing());
        let playhead = self.playhead;
        if playing || playhead >= self.layout.length {
            return None;
        }
        match self.selection.single()? {
            Item::Text(_) => {
                let text = self.selected_text()?;
                if playhead < text.start || playhead >= text.end() {
                    return None;
                }
                let size = text.text.scale;
                Some(Framed {
                    area: self.text_area()?,
                    size,
                    corner: None,
                })
            }
            Item::Overlay(_) => {
                let overlay = self.selected_overlay()?;
                if playhead < overlay.start || playhead >= overlay.end() {
                    return None;
                }
                Some(Framed {
                    area: overlay.area(self.layout.aspect_ratio),
                    size: overlay.settings.size,
                    corner: match overlay.settings.place {
                        Place::Corner(corner) => Some(corner),
                        Place::Middle(_) => None,
                    },
                })
            }
            Item::Clip(_) | Item::Sound(_) | Item::Transition(_) => None,
        }
    }

    /// The preview with the frame on it.
    pub(super) fn preview_with_handles(&mut self, cx: &mut Context<Self>) -> Div {
        let area = self.preview.element();
        let view = cx.entity();
        let measure = canvas(
            move |bounds, _, cx| {
                let view = view.clone();
                cx.defer(move |cx| {
                    view.update(cx, |this, cx| {
                        if this.handles.preview != Some(bounds) {
                            this.handles.preview = Some(bounds);
                            cx.notify();
                        }
                    });
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let frame = self.frame(cx);
        let crop = self.crop_frame(cx);
        area.relative()
            .child(measure)
            .child(self.places.preview())
            .children(frame)
            .children(crop)
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DragOnPicture>, window, cx| {
                    this.drag_on_picture(event.event.position, window, cx);
                    this.drag_crop(event.event.position, window, cx);
                }),
            )
    }

    /// Where the film's picture lies within the preview: left, top, width and height.
    pub(super) fn picture_in_preview(&self) -> Option<[Pixels; 4]> {
        let size = self.handles.preview?.size;
        let film = self.film_size();
        let shape = film.width as f32 / film.height as f32;
        let width = size.width.min(size.height * shape);
        let height = width / shape;
        Some([
            (size.width - width) / 2.,
            (size.height - height) / 2.,
            width,
            height,
        ])
    }

    fn frame(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let Framed {
            area: [x, y, w, h],
            size,
            corner,
        } = self.framed()?;
        let [left, top, width, height] = self.picture_in_preview()?;
        let shown = width * w;
        // In a corner the grip is on the opposite one, which is free to move.
        let (grip_at, growth) = match corner {
            None => ([1., 1.], 2.),
            Some(Corner::TopLeft) => ([1., 1.], 1.),
            Some(Corner::TopRight) => ([-1., 1.], 1.),
            Some(Corner::BottomLeft) => ([1., -1.], 1.),
            Some(Corner::BottomRight) => ([-1., -1.], 1.),
        };
        let held = move |event: &MouseDownEvent, resize| Held {
            resize,
            pressed_at: event.position,
            middle: [x + w / 2., y + h / 2.],
            size,
            width: shown,
            grip: grip_at,
            growth,
        };
        let line = cx.theme().primary;
        let [right, down] = grip_at;
        let grip = div()
            .id("frame-grip")
            .absolute()
            .map(|grip| match right > 0. {
                true => grip.right(-GRIP / 2.),
                false => grip.left(-GRIP / 2.),
            })
            .map(|grip| match down > 0. {
                true => grip.bottom(-GRIP / 2.),
                false => grip.top(-GRIP / 2.),
            })
            .size(GRIP)
            .rounded_sm()
            .bg(line)
            .map(|grip| match right == down {
                true => grip.cursor_nwse_resize(),
                false => grip.cursor_nesw_resize(),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    cx.stop_propagation();
                    this.hold_frame(held(event, true), window, cx);
                }),
            )
            .on_drag(DragOnPicture, |_, _, _, cx| cx.new(|_| DragOnPicture));
        Some(
            div()
                .id("frame")
                .absolute()
                .left(left + width * x)
                .top(top + height * y)
                .w(shown)
                .h(height * h)
                .border_2()
                .border_color(line)
                .cursor_move()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event, window, cx| {
                        this.hold_frame(held(event, false), window, cx);
                    }),
                )
                .on_drag(DragOnPicture, |_, _, _, cx| cx.new(|_| DragOnPicture))
                .child(grip),
        )
    }

    fn hold_frame(&mut self, held: Held, window: &mut Window, cx: &mut Context<Self>) {
        self.end_adjusting(window, cx);
        self.handles.held = Some(held);
    }

    fn drag_on_picture(
        &mut self,
        mouse: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(held), Some([_, _, width, height])) =
            (self.handles.held, self.picture_in_preview())
        else {
            return;
        };
        let way = mouse - held.pressed_at;
        if way == Point::default() {
            return;
        }
        let middle = [
            held.middle[0] + way.x / width,
            held.middle[1] + way.y / height,
        ];
        let wider = held.width + way.x * held.grip[0] * held.growth;
        let factor = wider.max(px(1.)) / held.width.max(px(1.));
        match self.selection.single() {
            Some(Item::Text(_)) => self.change_text(window, cx, |text| {
                if held.resize {
                    let scale = held.size * factor;
                    text.scale = scale.clamp(*TEXT_SCALE.start(), *TEXT_SCALE.end());
                } else {
                    text.position = Some(middle);
                }
            }),
            Some(Item::Overlay(_)) => self.change_overlay(window, cx, |overlay| {
                if held.resize {
                    let size = held.size * factor;
                    overlay.size = size.clamp(*OVERLAY_SIZE.start(), *OVERLAY_SIZE.end());
                } else {
                    overlay.place = Place::Middle(middle);
                }
            }),
            _ => {}
        }
    }

    /// Gives up what the mouse has dragged so far: a text, overlay, sound or edge goes back
    /// to where it was, nothing is left to undo, and letting go of the mouse does nothing
    /// more. `false` if dragging has changed nothing.
    pub(super) fn cancel_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A step of a slider or of typing is not the mouse's.
        let held = self.handles.held.is_some() || self.crop.holds() || self.strip.holds_in_lane();
        if !(self.strip.drags_edge() || self.adjusting && held) {
            return false;
        }
        let Some(editor) = self.editor.clone() else {
            return false;
        };
        self.handles.held = None;
        self.crop.release();
        self.strip.let_go();
        self.adjusting = false;
        lock(&editor).cancel_step();
        self.film_changed(window, cx);
        // The preview may show where a text or overlay was dragged to.
        if !self.is_playing() {
            self.set_playhead(self.playhead, window, cx);
        }
        true
    }

    /// The mouse was released: what was dragged on the preview or in a lane is one step.
    pub(super) fn release_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_picture = self.handles.held.take().is_some() | self.crop.release();
        let snapped = self.strip.end_snapping();
        let text = self.strip.release_text();
        let overlay = self.strip.release_overlay();
        if on_picture || text || overlay {
            self.end_adjusting(window, cx);
        }
        // What was held in a lane is shown now, unless it was put at the playhead, which
        // stays where it is then.
        if text || overlay {
            if !self.is_playing() {
                self.set_playhead(self.playhead, window, cx);
            }
            if snapped != Some(self.playhead) {
                self.show_selected_text(window, cx);
                self.show_selected_overlay(window, cx);
            }
        }
        if snapped.is_some() {
            cx.notify();
        }
    }
}
