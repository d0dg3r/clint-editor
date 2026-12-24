//! Texts over the picture in the window: adding one, its settings in the panel, and moving
//! and resizing it on the preview. Its lane is in `strip/text_lane.rs`.

use super::panel::Section;
use super::strip::seconds;
use super::{MainView, lock};
use crate::messages;
use editor::Size;
use editor::{Edit, Item, PlacedText, SHOWN_LENGTH, TEXT_SCALE, Text, TextId, TextStyle};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderScale, SliderState, SliderValue};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

/// The shorter side of the picture the preview composes, as in `transport.rs`.
const PREVIEW: u32 = 1080;
/// The longest fade the sliders offer.
const LONGEST_FADE: f32 = 5.;
const GRIP: Pixels = px(14.);

/// The settings with a slider, in the order of their sections.
#[derive(Clone, Copy)]
enum Setting {
    Length,
    Opacity,
    FadeIn,
    FadeOut,
}

impl Setting {
    const ALL: [Setting; 4] = [Self::Length, Self::Opacity, Self::FadeIn, Self::FadeOut];

    fn get(self, text: &Text) -> f32 {
        match self {
            Self::Length => text.length.as_secs_f32(),
            Self::Opacity => text.opacity as f32,
            Self::FadeIn => text.fade_in.as_secs_f32(),
            Self::FadeOut => text.fade_out.as_secs_f32(),
        }
    }

    fn set(self, text: &mut Text, value: f32) {
        let time = || Duration::from_millis((f64::from(value) * 1000.).round() as u64);
        match self {
            Self::Length => text.length = time(),
            Self::Opacity => text.opacity = value.round() as u32,
            Self::FadeIn => text.fade_in = time(),
            Self::FadeOut => text.fade_out = time(),
        }
    }

    fn title(self, text: &Text) -> String {
        let (name, value) = match self {
            Self::Length => (t!("length"), seconds(text.length)),
            Self::Opacity => (t!("opacity"), format!("{} %", text.opacity)),
            Self::FadeIn => (t!("fade_in"), seconds(text.fade_in)),
            Self::FadeOut => (t!("fade_out"), seconds(text.fade_out)),
        };
        format!("{name}: {value}")
    }
}

/// What is held on the preview.
#[derive(Clone, Copy)]
struct Held {
    /// The grip in the corner resizes; anywhere else moves.
    resize: bool,
    pressed_at: Point<Pixels>,
    /// The middle of the text then, as fractions of the picture.
    middle: [f32; 2],
    scale: f32,
    /// How wide it was then.
    width: Pixels,
}

/// The drag of a text on the preview. It shows nothing at the mouse.
struct DragOnPicture;

impl Render for DragOnPicture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The controls of texts that keep a state of their own.
pub struct TextControls {
    words: Entity<TextareaState>,
    /// What the text field was last set to.
    shown: Option<(TextId, String)>,
    sliders: [Entity<SliderState>; 4],
    /// Where the preview is in the window, as of the last drawing.
    preview: Option<Bounds<Pixels>>,
    /// Where the selected text lies on the picture, and what that was measured for.
    area: Option<(Text, Size, Option<[f32; 4]>)>,
    held: Option<Held>,
    _events: Vec<Subscription>,
}

impl TextControls {
    pub fn new(window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let words = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6));
        let typed = cx.subscribe_in(
            &words,
            window,
            |this, words, event, window, cx| match event {
                InputEvent::Change => {
                    let words = words.read(cx).value().to_string();
                    this.change_text(window, cx, |text| text.words = words);
                }
                InputEvent::Blur => this.end_adjusting(window, cx),
                _ => {}
            },
        );
        let sliders = Setting::ALL.map(|setting| {
            cx.new(|_| match setting {
                Setting::Length => SliderState::new()
                    .min(SHOWN_LENGTH.start().as_secs_f32())
                    .max(SHOWN_LENGTH.end().as_secs_f32())
                    .step(0.1)
                    .scale(SliderScale::Logarithmic),
                Setting::Opacity => SliderState::new().min(0.).max(100.).step(1.),
                Setting::FadeIn | Setting::FadeOut => {
                    SliderState::new().min(0.).max(LONGEST_FADE).step(0.1)
                }
            })
        });
        let mut events: Vec<Subscription> = Setting::ALL
            .into_iter()
            .zip(&sliders)
            .map(|(setting, slider)| {
                cx.subscribe_in(
                    slider,
                    window,
                    move |this, _, event, window, cx| match event {
                        SliderEvent::Change(value) => {
                            let value = value.end();
                            this.change_text(window, cx, |text| setting.set(text, value));
                        }
                        SliderEvent::Release(_) => this.end_adjusting(window, cx),
                    },
                )
            })
            .collect();
        events.push(typed);
        Self {
            words,
            shown: None,
            sliders,
            preview: None,
            area: None,
            held: None,
            _events: events,
        }
    }
}

impl MainView {
    /// Writes a new text at the playhead and selects it.
    pub(super) fn add_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edit = Edit::AddText {
            at: self.playhead,
            text: Text {
                words: t!("new_text").into_owned(),
                ..Text::default()
            },
        };
        match self.edit(window, cx, |editor| editor.apply(edit)) {
            Some(Ok(Some(item))) => self.show_added(item, window, cx),
            Some(Err(error)) => self.message = Some(messages::edit(&error)),
            _ => {}
        }
    }

    pub(super) fn selected_text(&self) -> Option<&PlacedText> {
        let Some(Item::Text(id)) = self.selection else {
            return None;
        };
        self.layout.texts.iter().find(|text| text.id == id)
    }

    /// Changes the selected text as part of the step under way, which `end_adjusting` ends.
    fn change_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Text),
    ) {
        let Some(placed) = self.selected_text() else {
            return;
        };
        let (id, mut to) = (placed.id, placed.text.clone());
        change(&mut to);
        if to != placed.text {
            self.adjust(Edit::SetText { text: id, to }, window, cx);
        }
    }

    /// Moves the playhead into the selected text if it is elsewhere, so that what is being
    /// changed is seen.
    pub(super) fn show_selected_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.selected_text() else {
            return;
        };
        if self.playhead < text.start || self.playhead >= text.end() {
            // Where it has appeared completely.
            let shown = text.start + text.text.fade_in.min(text.text.length / 2);
            self.set_playhead(shown, window, cx);
        }
    }

    /// Brings the field and sliders up to date with the selected text. Call before each
    /// drawing of the panel.
    pub(super) fn sync_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, text)) = self
            .selected_text()
            .map(|placed| (placed.id, placed.text.clone()))
        else {
            self.texts.shown = None;
            return;
        };
        for (setting, slider) in Setting::ALL.into_iter().zip(&self.texts.sliders) {
            let value = SliderValue::Single(setting.get(&text));
            slider.update(cx, |slider, cx| {
                if slider.value() != value {
                    slider.set_value(value, window, cx);
                }
            });
        }
        let now = Some((id, text.words.clone()));
        if now != self.texts.shown {
            self.texts.words.update(cx, |state, cx| {
                // Setting what is there already would move the cursor.
                if state.value() != text.words.as_str() {
                    state.set_value(text.words.clone(), window, cx);
                }
            });
            self.texts.shown = now;
        }
    }

    /// The panel's sections for a text.
    pub(super) fn text_sections(&self, text: &Text, cx: &mut Context<Self>) -> Vec<Section> {
        let styles = TextStyle::ALL.into_iter().enumerate().map(|(i, style)| {
            let button = Button::new(("text-style", i)).label(super::title_card::style_name(style));
            button
                .when(text.style == style, |button| button.primary())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.end_adjusting(window, cx);
                    this.change_text(window, cx, |text| text.style = style);
                    this.end_adjusting(window, cx);
                }))
        });
        let styles = div().flex().flex_wrap().gap_2().children(styles);
        let mut sections = vec![
            Section {
                title: t!("text").into_owned(),
                body: Textarea::new(&self.texts.words).into_any_element(),
            },
            Section {
                title: t!("style").into_owned(),
                body: styles.into_any_element(),
            },
        ];
        for (setting, slider) in Setting::ALL.into_iter().zip(&self.texts.sliders) {
            sections.push(Section {
                title: setting.title(text),
                body: Slider::new(slider).disabled(self.busy).into_any_element(),
            });
        }
        sections
    }

    /// The size of the film's picture, whose shape the user chooses.
    fn film_size(&self) -> Size {
        self.layout.aspect_ratio.size(PREVIEW)
    }

    /// Where the selected text lies on the picture. Measured only when it has changed, and
    /// not while the editor is busy with files.
    fn selected_area(&mut self) -> Option<[f32; 4]> {
        let text = self.selected_text()?.text.clone();
        let size = self.film_size();
        if self
            .texts
            .area
            .as_ref()
            .is_none_or(|(of, at, _)| *of != text || *at != size)
        {
            let editor = self.editor.clone().filter(|_| !self.busy)?;
            let area = lock(&editor).text_area(&text, size);
            self.texts.area = Some((text, size, area));
        }
        self.texts.area.as_ref()?.2
    }

    /// Whether the selected text is in the picture the preview shows.
    fn text_is_shown(&self) -> bool {
        let playing = self
            .transport
            .as_ref()
            .is_some_and(|transport| transport.player.is_playing());
        !playing
            && self.playhead < self.layout.length
            && self
                .selected_text()
                .is_some_and(|text| self.playhead >= text.start && self.playhead < text.end())
    }

    /// The preview with the frame of the selected text on it, by which it is moved and
    /// resized.
    pub(super) fn preview_with_text(&mut self, cx: &mut Context<Self>) -> Div {
        let area = self.preview.element(self.layout.clips.is_empty(), cx);
        let view = cx.entity();
        let measure = canvas(
            move |bounds, _, cx| {
                let view = view.clone();
                cx.defer(move |cx| {
                    view.update(cx, |this, cx| {
                        if this.texts.preview != Some(bounds) {
                            this.texts.preview = Some(bounds);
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
        let frame = self.text_is_shown().then(|| self.text_frame(cx)).flatten();
        area.relative()
            .child(measure)
            .children(frame)
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DragOnPicture>, window, cx| {
                    this.drag_on_picture(event.event.position, window, cx);
                }),
            )
    }

    /// Where the film's picture lies within the preview: left, top, width and height.
    fn picture_in_preview(&self) -> Option<[Pixels; 4]> {
        let size = self.texts.preview?.size;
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

    fn text_frame(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let [x, y, w, h] = self.selected_area()?;
        let [left, top, width, height] = self.picture_in_preview()?;
        let scale = self.selected_text()?.text.scale;
        let shown = width * w;
        let held = move |event: &MouseDownEvent, resize| Held {
            resize,
            pressed_at: event.position,
            middle: [x + w / 2., y + h / 2.],
            scale,
            width: shown,
        };
        let line = cx.theme().primary;
        let grip = div()
            .id("text-grip")
            .absolute()
            .right(-GRIP / 2.)
            .bottom(-GRIP / 2.)
            .size(GRIP)
            .rounded_sm()
            .bg(line)
            .cursor_nwse_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    cx.stop_propagation();
                    this.hold_text(held(event, true), window, cx);
                }),
            )
            .on_drag(DragOnPicture, |_, _, _, cx| cx.new(|_| DragOnPicture));
        Some(
            div()
                .id("text-frame")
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
                        this.hold_text(held(event, false), window, cx);
                    }),
                )
                .on_drag(DragOnPicture, |_, _, _, cx| cx.new(|_| DragOnPicture))
                .child(grip),
        )
    }

    fn hold_text(&mut self, held: Held, window: &mut Window, cx: &mut Context<Self>) {
        self.end_adjusting(window, cx);
        self.texts.held = Some(held);
    }

    fn drag_on_picture(
        &mut self,
        mouse: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(held), Some([_, _, width, height])) =
            (self.texts.held, self.picture_in_preview())
        else {
            return;
        };
        let way = mouse - held.pressed_at;
        self.change_text(window, cx, |text| {
            if held.resize {
                // It grows to both sides, so the corner goes half as far as the width.
                let factor = (held.width + way.x * 2.).max(px(1.)) / held.width.max(px(1.));
                text.scale = (held.scale * factor).clamp(*TEXT_SCALE.start(), *TEXT_SCALE.end());
            } else {
                text.position = Some([
                    held.middle[0] + way.x / width,
                    held.middle[1] + way.y / height,
                ]);
            }
        });
    }

    /// The mouse was released: what was dragged on the preview or in the lane is one step.
    pub(super) fn release_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_picture = self.texts.held.take().is_some();
        let in_lane = self.strip.release_text();
        if on_picture || in_lane {
            self.end_adjusting(window, cx);
        }
    }
}
