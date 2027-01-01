//! Choosing the part of a clip that is shown. Meanwhile the preview shows the clip's whole
//! picture, on which a frame is moved and resized; all around the frame is dimmed.

use super::handles::{DragOnPicture, GRIP};
use super::{MainView, lock};
use editor::{AspectRatio, ClipId, Edit, Film, PlacedClip, ShownPart};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

/// The width of the frame's line. The grips lie within the frame, as it may reach to the
/// edge of the preview, which would cut them off.
const EDGE: Pixels = px(2.);

/// The clip whose part is being chosen.
struct Chosen {
    clip: ClipId,
    /// Where its whole picture lies in the preview's film, see `Editor::whole_picture_area`.
    area: [f32; 4],
    /// The turn and the film's shape that `area` was measured for.
    measured: (u8, AspectRatio),
}

/// What the mouse holds of the frame.
#[derive(Clone, Copy)]
struct Held {
    /// The corner: right or left (1 or -1), down or up. `None` moves the frame.
    corner: Option<[f32; 2]>,
    pressed_at: Point<Pixels>,
    /// The frame then, as fractions of the picture as it is seen.
    frame: [f32; 4],
}

#[derive(Default)]
pub struct Crop {
    chosen: Option<Chosen>,
    held: Option<Held>,
    /// The film as it is, kept while a part is chosen, for when the editor cannot be asked.
    film: Option<Film>,
}

impl Crop {
    /// The film as the preview is to show it.
    pub(super) fn preview(&mut self, film: Film) -> Film {
        match &self.chosen {
            Some(chosen) => {
                self.film = Some(film.clone());
                film.choosing_part(chosen.clip)
            }
            None => {
                self.film = None;
                film
            }
        }
    }

    pub(super) fn holds(&self) -> bool {
        self.held.is_some()
    }

    /// Lets go of the frame and says whether it was held.
    pub(super) fn release(&mut self) -> bool {
        self.held.take().is_some()
    }
}

/// A frame this close to the film's shape takes it: a hair off would leave thin empty
/// borders that nobody wants.
const NEARLY: f32 = 0.04;

/// A frame being resized, with the film's shape if it was nearly that. `square` is the
/// height per width, in shares of the picture, that has the film's shape.
fn snapped(frame: [f32; 4], [right, down]: [f32; 2], square: f32) -> [f32; 4] {
    let [left, top, width, height] = frame;
    if (width * square / height - 1.0).abs() >= NEARLY {
        return frame;
    }
    // The corner opposite the held one stays.
    let anchor = [
        if right > 0.0 { left } else { left + width },
        if down > 0.0 { top } else { top + height },
    ];
    let room = |anchor: f32, grip: f32| if grip > 0.0 { 1.0 - anchor } else { anchor };
    let width = width
        .min(room(anchor[1], down) / square)
        .min(room(anchor[0], right));
    let height = width * square;
    if width.min(height) < ShownPart::SMALLEST {
        return frame;
    }
    let start = |anchor: f32, grip: f32, length: f32| {
        if grip > 0.0 { anchor } else { anchor - length }
    };
    let left = start(anchor[0], right, width);
    [left, start(anchor[1], down, height), width, height]
}

/// The frame after the mouse has gone `way`, shares of the picture's width and height: moved,
/// or with `corner` held, resized while the opposite corner stays. It never leaves the
/// picture, nor does it get too small.
fn dragged(frame: [f32; 4], corner: Option<[f32; 2]>, way: [f32; 2]) -> [f32; 4] {
    // Along one side: where the frame starts, and how long it is.
    let along = |start: f32, length: f32, grip: Option<f32>, way: f32| match grip {
        None => ((start + way).clamp(0.0, (1.0 - length).max(0.0)), length),
        Some(grip) if grip > 0.0 => {
            let most = (1.0 - start).max(ShownPart::SMALLEST);
            (start, (length + way).clamp(ShownPart::SMALLEST, most))
        }
        Some(_) => {
            let end = start + length;
            let most = end.max(ShownPart::SMALLEST);
            let length = (length - way).clamp(ShownPart::SMALLEST, most);
            (end - length, length)
        }
    };
    let [left, top, width, height] = frame;
    let (left, width) = along(left, width, corner.map(|c| c[0]), way[0]);
    let (top, height) = along(top, height, corner.map(|c| c[1]), way[1]);
    [left, top, width, height]
}

impl MainView {
    /// The clip whose part is being chosen.
    pub(super) fn cropping(&self) -> Option<ClipId> {
        self.crop.chosen.as_ref().map(|chosen| chosen.clip)
    }

    /// Shows the whole picture of a clip, with the frame on it.
    fn start_cropping(&mut self, clip: ClipId, window: &mut Window, cx: &mut Context<Self>) {
        self.end_adjusting(window, cx);
        if self.is_playing() {
            self.set_playhead(self.playhead, window, cx);
        }
        let Some((start, end)) = self.layout.clip(clip).map(|c| (c.start, c.end())) else {
            return;
        };
        if !self.measure_crop(clip) {
            return;
        }
        // The picture that is chosen from has to be the clip's.
        if self.playhead < start || self.playhead >= end {
            self.playhead = start;
        }
        self.film_changed(window, cx);
        self.set_playhead(self.playhead, window, cx);
    }

    /// Notes where the clip's whole picture lies. `false` while that cannot be told.
    fn measure_crop(&mut self, clip: ClipId) -> bool {
        let ratio = self.layout.aspect_ratio;
        let Some(rotation) = self.layout.clip(clip).map(|clip| clip.rotation) else {
            return false;
        };
        let Some(editor) = self.editor.clone().filter(|_| !self.busy) else {
            return false;
        };
        let Some(area) = lock(&editor).whole_picture_area(clip) else {
            return false;
        };
        self.crop.chosen = Some(Chosen {
            clip,
            area,
            measured: (rotation, ratio),
        });
        true
    }

    /// Shows the film again, if a part is being chosen.
    pub(super) fn end_cropping(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.crop.chosen.is_none() {
            return;
        }
        self.crop.held = None;
        self.end_adjusting(window, cx);
        self.crop.chosen = None;
        // While it works with files the editor is held, and waiting for it would freeze the
        // window. What it does ends by reading the film anew.
        if self.busy {
            if let (Some(film), Some(transport)) = (self.crop.film.take(), &mut self.transport) {
                transport.set_film(film);
                self.set_playhead(self.playhead, window, cx);
            }
            cx.notify();
        } else {
            self.film_changed(window, cx);
        }
    }

    /// Ends the choosing once something else is selected or shown, and follows a turn of the
    /// clip or another shape of the film.
    pub(super) fn sync_crop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, measured)) = self.crop.chosen.as_ref().map(|c| (c.clip, c.measured)) else {
            return;
        };
        let selected = self.selection.single() == Some(editor::Item::Clip(id));
        let shown = self
            .layout
            .clip(id)
            .filter(|clip| selected && self.playhead >= clip.start && self.playhead < clip.end());
        match shown.map(|clip| (clip.rotation, self.layout.aspect_ratio)) {
            None => self.end_cropping(window, cx),
            Some(now) if now != measured => {
                if !self.measure_crop(id) {
                    self.end_cropping(window, cx);
                }
            }
            Some(_) => {}
        }
    }

    /// The buttons of the panel: choose a part, and go back to the whole picture.
    pub(super) fn crop_buttons(&self, clip: &PlacedClip, cx: &mut Context<Self>) -> Vec<Button> {
        let id = clip.id;
        let choosing = self.cropping() == Some(id);
        let choose = Button::new("crop").disabled(self.busy);
        let choose = if choosing {
            choose
                .primary()
                .label(t!("crop_done").into_owned())
                .on_click(cx.listener(|this, _, window, cx| this.end_cropping(window, cx)))
        } else {
            choose
                .label(t!("crop").into_owned())
                .tooltip(t!("crop_hint").into_owned())
                .on_click(
                    cx.listener(move |this, _, window, cx| this.start_cropping(id, window, cx)),
                )
        };
        let mut buttons = vec![choose];
        if clip.shown != ShownPart::WHOLE {
            let whole = Button::new("whole-picture")
                .label(t!("whole_picture").into_owned())
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let part = ShownPart::WHOLE;
                    this.apply(Edit::SetShownPart { clip: id, part }, window, cx);
                }));
            buttons.push(whole);
        }
        buttons
    }

    /// The frame on the preview, with everything outside it dimmed.
    pub(super) fn crop_frame(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chosen = self.crop.chosen.as_ref()?;
        let clip = self.layout.clip(chosen.clip)?;
        let [left, top, width, height] = self.picture_in_preview()?;
        let [x, y, w, h] = chosen.area;
        let frame = clip.shown.turned(clip.rotation);
        let [fx, fy, fw, fh] = frame;
        let dim = black().opacity(0.6);
        let shade = |x: f32, y: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(relative(x))
                .top(relative(y))
                .w(relative(w.max(0.0)))
                .h(relative(h.max(0.0)))
                .bg(dim)
        };
        let line = cx.theme().primary;
        let held = move |event: &MouseDownEvent, corner| Held {
            corner,
            pressed_at: event.position,
            frame,
        };
        let corners = [[-1., -1.], [1., -1.], [-1., 1.], [1., 1.]];
        let grips = corners.into_iter().enumerate().map(|(i, corner)| {
            let [right, down] = corner;
            div()
                .id(("crop-grip", i))
                .absolute()
                .map(|grip| match right > 0. {
                    true => grip.right(-EDGE),
                    false => grip.left(-EDGE),
                })
                .map(|grip| match down > 0. {
                    true => grip.bottom(-EDGE),
                    false => grip.top(-EDGE),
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
                        this.hold_crop(held(event, Some(corner)), window, cx);
                    }),
                )
                .on_drag(DragOnPicture, |_, _, _, cx| cx.new(|_| DragOnPicture))
        });
        let frame_box = div()
            .id("crop-frame")
            .absolute()
            .left(relative(fx))
            .top(relative(fy))
            .w(relative(fw))
            .h(relative(fh))
            .border_2()
            .border_color(line)
            .cursor_move()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.hold_crop(held(event, None), window, cx);
                }),
            )
            .on_drag(DragOnPicture, |_, _, _, cx| cx.new(|_| DragOnPicture))
            .children(grips);
        Some(
            div()
                .absolute()
                .left(left + width * x)
                .top(top + height * y)
                .w(width * w)
                .h(height * h)
                .child(shade(0., 0., 1., fy))
                .child(shade(0., fy + fh, 1., 1. - fy - fh))
                .child(shade(0., fy, fx, fh))
                .child(shade(fx + fw, fy, 1. - fx - fw, fh))
                .child(frame_box),
        )
    }

    fn hold_crop(&mut self, held: Held, window: &mut Window, cx: &mut Context<Self>) {
        self.end_adjusting(window, cx);
        self.crop.held = Some(held);
    }

    /// Follows the mouse with the held frame.
    pub(super) fn drag_crop(
        &mut self,
        mouse: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(held), Some(chosen), Some([_, _, width, height])) = (
            self.crop.held,
            self.crop.chosen.as_ref(),
            self.picture_in_preview(),
        ) else {
            return;
        };
        let way = mouse - held.pressed_at;
        if way == Point::default() {
            return;
        }
        let way = [
            way.x / (width * chosen.area[2]),
            way.y / (height * chosen.area[3]),
        ];
        let id = chosen.clip;
        let Some(rotation) = self.layout.clip(id).map(|clip| clip.rotation) else {
            return;
        };
        let mut frame = dragged(held.frame, held.corner, way);
        if let Some(corner) = held.corner {
            // `area` is in shares of the film, so its sides compare like the film's.
            frame = snapped(frame, corner, chosen.area[2] / chosen.area[3]);
        }
        let part = ShownPart::from_turned(frame, rotation);
        self.adjust(Edit::SetShownPart { clip: id, part }, window, cx);
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{dragged, snapped};

    #[track_caller]
    fn assert_frame(found: [f32; 4], expected: [f32; 4]) {
        let close = found
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(close, "{found:?}, expected {expected:?}");
    }

    #[test]
    fn a_moved_frame_stops_at_the_edges_of_the_picture() {
        let frame = [0.2, 0.2, 0.5, 0.4];

        assert_frame(dragged(frame, None, [0.1, -0.1]), [0.3, 0.1, 0.5, 0.4]);
        assert_frame(dragged(frame, None, [2.0, -2.0]), [0.5, 0.0, 0.5, 0.4]);
    }

    #[test]
    fn a_resized_frame_keeps_the_opposite_corner_and_stays_usable() {
        let frame = [0.2, 0.2, 0.5, 0.4];
        let top_left = Some([-1.0, -1.0]);
        let bottom_right = Some([1.0, 1.0]);

        assert_frame(
            dragged(frame, bottom_right, [0.1, 0.1]),
            [0.2, 0.2, 0.6, 0.5],
        );
        assert_frame(
            dragged(frame, bottom_right, [2.0, 2.0]),
            [0.2, 0.2, 0.8, 0.8],
        );
        assert_frame(
            dragged(frame, bottom_right, [-2.0, -2.0]),
            [0.2, 0.2, 0.2, 0.2],
        );
        assert_frame(dragged(frame, top_left, [-2.0, -2.0]), [0.0, 0.0, 0.7, 0.6]);
        assert_frame(dragged(frame, top_left, [2.0, 2.0]), [0.5, 0.4, 0.2, 0.2]);
    }

    #[test]
    fn a_frame_nearly_of_the_film_s_shape_takes_it() {
        let bottom_right = [1.0, 1.0];
        let top_left = [-1.0, -1.0];
        // A picture of the film's shape: as wide as high in shares of it.
        let near = [0.1, 0.2, 0.5, 0.51];

        assert_frame(snapped(near, bottom_right, 1.0), [0.1, 0.2, 0.5, 0.5]);
        assert_frame(snapped(near, top_left, 1.0), [0.1, 0.21, 0.5, 0.5]);
        let far = [0.1, 0.2, 0.5, 0.6];
        assert_frame(snapped(far, bottom_right, 1.0), far);
        // No room below: it gets narrower instead of leaving the picture.
        let low = [0.0, 0.5, 0.51, 0.5];
        assert_frame(snapped(low, bottom_right, 1.0), [0.0, 0.5, 0.5, 0.5]);
    }
}
