//! The lanes below the main track: the sounds where they lie in film time, with their
//! waveforms. A sound is moved by dragging it and trimmed by dragging its ends.

use super::trim::{Held, Place};
use super::{Scale, is_low, waveforms};
use crate::messages::file_name;
use crate::view::MainView;
use crate::view::pin::pin_mark;
use editor::{Edge, Item, PlacedSound};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const LANE: f32 = 36.;
const GAP: f32 = 4.;
/// More lanes than this are scrolled, so that the preview stays usably large.
const LANES_SHOWN: f32 = 3.5;
/// And as many in a low window.
const LOW_LANES_SHOWN: f32 = 1.;

impl MainView {
    /// `None` without sounds. `width` is that of the window's part of the strip.
    pub(super) fn sound_lanes(
        &mut self,
        scale: Scale,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let lanes = self
            .layout
            .sounds
            .iter()
            .map(|sound| sound.lane + 1)
            .max()?;
        let seen = self.strip.viewport.scroll + width;
        let shown = if is_low(window) {
            LOW_LANES_SHOWN
        } else {
            LANES_SHOWN
        };
        let scrolls = lanes as f32 > shown;
        let sounds: Vec<AnyElement> = self
            .layout
            .sounds
            .clone()
            .iter()
            .map(|sound| self.sound(sound, scale, seen, cx))
            .collect();
        let height = |lanes: f32| px(lanes * (LANE + GAP) - GAP);
        Some(
            div()
                .id("sound-lanes")
                .max_h(height(shown))
                .overflow_y_scroll()
                // The wheel moves through the lanes here, not along the strip.
                .on_scroll_wheel(move |event, _, cx| {
                    let down = matches!(event.delta, ScrollDelta::Lines(by) if by.x == 0.)
                        || matches!(event.delta, ScrollDelta::Pixels(by) if by.x == px(0.));
                    if scrolls && down && !event.modifiers.control {
                        cx.stop_propagation();
                    }
                })
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(height(lanes as f32))
                        .children(sounds),
                ),
        )
    }

    fn sound(
        &mut self,
        sound: &PlacedSound,
        scale: Scale,
        // Where the window ends, in the strip.
        seen: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = sound.id;
        let item = Item::Sound(id);
        let left = scale.x(sound.start);
        // A long sound ends at the window's edge, and so does the handle at its end.
        let width = scale.x(sound.length).min(seen - left).max(px(6.));
        let selected = self.selection.contains(item);
        let color = cx.theme().primary;
        let waveform = self.strip.waveforms.get(&sound.source, cx).map(|waveform| {
            let per_pixel = scale.time(px(1.));
            div().absolute().size_full().child(waveforms::drawing(
                waveform,
                sound.content.start,
                per_pixel,
                color,
            ))
        });
        // What lies past the film's end is not heard.
        let past = (sound.end() > self.layout.length).then(|| {
            let from = scale.x(self.layout.length.saturating_sub(sound.start));
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .left(from.min(width))
                .bg(cx.theme().background.opacity(0.7))
        });
        let label = div()
            .absolute()
            .left(px(14.))
            .top(px(1.))
            .max_w((width - px(28.)).max(px(0.)))
            .px_1()
            .rounded_sm()
            .bg(cx.theme().background.opacity(0.75))
            .text_xs()
            .flex()
            .items_center()
            .gap_1()
            .children(sound.clip.map(|_| pin_mark(color)))
            .child(div().min_w_0().truncate().child(file_name(&sound.source)));
        let group = SharedString::from(format!("sound-{}", id.number()));
        let place = Place {
            reach: scale,
            strip: scale,
            width,
        };
        let held = |edge, from| Held {
            item,
            edge,
            from,
            shown: sound.length,
            place,
        };
        let ends = [
            (Edge::Start, sound.content.start),
            (Edge::End, sound.content.end),
        ];
        let handles = ends.map(|(edge, from)| {
            self.handle(held(Some(edge), from), edge, cx)
                .when(!selected, |handle| {
                    handle
                        .opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
        });
        let whole = held(None, sound.start);
        div()
            .id(("sound", id.number()))
            .group(group)
            .absolute()
            .left(left)
            .top(px(sound.lane as f32 * (LANE + GAP)))
            .w(width)
            .h(px(LANE))
            .overflow_hidden()
            .rounded_md()
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .when(selected, |block| {
                block.border_2().border_color(cx.theme().primary)
            })
            .cursor_grab()
            .children(waveform)
            .child(label)
            .children(past)
            .children(handles)
            .capture_any_mouse_down(cx.listener(move |this, event, window, cx| {
                this.extend_press(item, event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.hold(whole, event, window, cx);
                }),
            )
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_drag(super::trim::DragTrim, |_, _, _, cx| {
                cx.new(|_| super::trim::DragTrim)
            })
            .into_any_element()
    }
}
