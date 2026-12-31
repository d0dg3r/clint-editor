//! The main track: the clips as wide as they are long, with thumbnails and names.

use super::trim::Place;
use super::{Scale, clip_name, is_low};
use crate::view::MainView;
use crate::view::keys::Duplicate;
use crate::view::transition::incoming;
use editor::{ClipId, Edge, Item, Layout, PlacedClip};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::ops::Range;
use std::time::Duration;

const HEIGHT: Pixels = px(68.);
const LOW_HEIGHT: Pixels = px(40.);

fn height(window: &Window) -> Pixels {
    if is_low(window) { LOW_HEIGHT } else { HEIGHT }
}

/// A clip being dragged to another place.
pub struct DragClip {
    pub id: ClipId,
    /// What moves: this clip, or all the selected ones if it is one of them. `None` if the
    /// selection holds something that cannot move with them.
    pub moving: Option<Vec<ClipId>>,
    name: String,
}

/// What follows the mouse while a clip is dragged. It lives as long as the drag.
pub struct Ghost {
    name: String,
    /// The clips the drag stands for.
    pub clips: Vec<ClipId>,
    /// Where in the clip it was taken, from its top left.
    held_at: Point<Pixels>,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(cx.theme().primary)
            .text_color(cx.theme().primary_foreground)
            .text_sm()
            .child(self.name.clone());
        // This is laid where the clip would be, so the label is moved on to the mouse.
        let beside = px(8.);
        div()
            .pl(self.held_at.x + beside)
            .pt(self.held_at.y + beside)
            .child(label)
    }
}

/// Where a dragged clip would go.
#[derive(Clone, Copy)]
pub struct Landing {
    /// The index the clip will have.
    pub index: usize,
    /// The place of the mark, in the film as it is now.
    mark: Duration,
}

impl Landing {
    /// Behind all the clips that stay whose middle lies left of the mouse. Nothing while
    /// the mouse is still over the clip that was `pressed`: a hand that slips moves nothing.
    pub fn at(
        layout: &Layout,
        moving: &[ClipId],
        pressed: ClipId,
        mouse: Duration,
    ) -> Option<Landing> {
        let held = layout.clips.iter().position(|clip| clip.id == pressed)?;
        if drawn(layout, held).contains(&mouse) {
            return None;
        }
        let moves = |clip: &PlacedClip| moving.contains(&clip.id);
        let first = layout.clips.iter().position(moves)?;
        let others: Vec<&PlacedClip> = layout.clips.iter().filter(|c| !moves(c)).collect();
        let index = others
            .iter()
            .filter(|clip| clip.start + clip.length / 2 < mouse)
            .count();
        // In the middle of a transition, where the clips meet on the strip.
        let seam = |id: ClipId| {
            let i = layout.clips.iter().position(|clip| clip.id == id)?;
            Some(layout.clips[i].start + incoming(layout, i) / 2)
        };
        // Together already, and staying where they are.
        let together = (layout.clips.get(first..first + moving.len()))
            .is_some_and(|block| block.iter().all(moves));
        let mark = if together && index == first {
            seam(layout.clips[first].id)?
        } else {
            (others.get(index).and_then(|clip| seam(clip.id))).unwrap_or(layout.length)
        };
        Some(Landing { index, mark })
    }
}

/// The film time over which a clip is drawn: overlapping clips share their transition,
/// each drawn up to its middle.
fn drawn(layout: &Layout, index: usize) -> Range<Duration> {
    let clip = &layout.clips[index];
    let behind = clip.transition.map_or(Duration::ZERO, |t| t.length / 2);
    clip.start + incoming(layout, index) / 2..clip.end() - behind
}

impl MainView {
    pub(super) fn main_track(
        &mut self,
        scale: Scale,
        seen: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let clips: Vec<AnyElement> = self
            .layout
            .clips
            .clone()
            .iter()
            .enumerate()
            .map(|(index, clip)| {
                let span = drawn(&self.layout, index);
                self.clip(clip, span, scale, seen, window, cx)
            })
            .collect();
        let mark = self
            .strip
            .landing
            .filter(|_| cx.has_active_drag())
            .map(|landing| {
                div()
                    .absolute()
                    // A little taller than the clips, so that it stands out from their pictures.
                    .top(px(-4.))
                    .bottom(px(-4.))
                    .left((scale.x(landing.mark) - px(3.)).max(px(0.)))
                    .w(px(6.))
                    .rounded_sm()
                    .bg(cx.theme().primary)
            });
        div()
            .relative()
            .h(height(window))
            .w_full()
            .bg(cx.theme().muted)
            .children(clips)
            .children(mark)
    }

    fn clip(
        &mut self,
        clip: &PlacedClip,
        // The stretch of film time it is drawn over.
        span: Range<Duration>,
        scale: Scale,
        // The width of the window's part of the strip.
        seen: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = clip.id;
        let name = clip_name(clip);
        // A gap of two pixels tells neighbours apart.
        let width = (scale.x(span.end - span.start) - px(2.)).max(px(2.));
        // What of the clip is in the window.
        let from = self.strip.viewport.scroll - scale.x(span.start);
        let tiles = self.strip.thumbnails.tiles(
            clip,
            clip.content_at(span.start)..clip.content_at(span.end),
            (width, height(window)),
            from..from + seen,
            scale.of_content(clip),
            window,
        );
        let selected = self.selection.contains(Item::Clip(id));
        // Its handles stay in sight where it alone is selected.
        let alone = self.selection.single() == Some(Item::Clip(id));
        let label = div()
            .absolute()
            // Clear of the handle at the start.
            .left(px(14.))
            .bottom(px(4.))
            .max_w(width - px(28.))
            .px_1()
            .rounded_sm()
            .bg(hsla(0., 0., 0., 0.65))
            .text_color(white())
            .text_xs()
            .truncate()
            .child(name.clone());
        let frame = div()
            .absolute()
            .size_full()
            .rounded_md()
            .border_color(cx.theme().primary)
            .border_3();
        // A selected clip takes the other selected ones along. Kept with the drag, so that
        // what moves stays the same if the selection ends under way.
        let moving = if selected && !alone {
            self.layout.clips_carrying(self.selection.items())
        } else {
            Some(vec![id])
        };
        let dragged_name = match &moving {
            Some(clips) if clips.len() > 1 => t!("clips_count", count = clips.len()).into_owned(),
            _ => name.clone(),
        };
        // The handles are there on the selected clip and on the one under the mouse.
        let group = SharedString::from(format!("clip-{}", id.number()));
        let place = Place {
            reach: scale,
            strip: scale,
            width,
        };
        let handles = [Edge::Start, Edge::End].map(|edge| {
            self.trim_handle(clip, edge, place, cx)
                .when(!alone, |handle| {
                    handle
                        .opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
        });
        let view = cx.weak_entity();
        div()
            .id(("clip", id.number()))
            .group(group)
            .absolute()
            .top_0()
            .left(scale.x(span.start))
            .w(width)
            .h_full()
            .overflow_hidden()
            .rounded_md()
            .bg(black())
            .cursor_grab()
            .children(tiles)
            .child(label)
            .children(selected.then_some(frame))
            .children(handles)
            .capture_any_mouse_down(cx.listener(move |this, event, window, cx| {
                this.extend_press(Item::Clip(id), event, window, cx);
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.select(Some(Item::Clip(id)), cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // On a selected clip the menu is for the whole selection.
                    if !this.selection.contains(Item::Clip(id)) {
                        this.select(Some(Item::Clip(id)), cx);
                    }
                    // The menu's action goes to what has the focus.
                    window.focus(&this.focus, cx);
                    NativeMenu::new()
                        .menu(t!("duplicate").into_owned(), Box::new(Duplicate))
                        .show(event.position, window, cx);
                }),
            )
            .on_drag(
                DragClip {
                    id,
                    moving,
                    name: dragged_name,
                },
                move |dragged, held_at, _, cx| {
                    let ghost = cx.new(|_| Ghost {
                        name: dragged.name.clone(),
                        clips: dragged.moving.clone().unwrap_or_else(|| vec![dragged.id]),
                        held_at,
                    });
                    let held = ghost.downgrade();
                    view.update(cx, |this, _| this.strip.ghost = Some(held))
                        .ok();
                    ghost
                },
            )
            .into_any_element()
    }
}
