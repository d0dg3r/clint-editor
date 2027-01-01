//! The look section of the settings panel: the effects, shown as small pictures of the
//! selected clip, and the sliders for brightness, contrast and saturation.

use super::preview::render_image;
use super::{MainView, lock};
use editor::{Adjustments, ClipId, Edit, Effect, Look, PlacedClip, ShownPart, Size, Thumbnails};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::*;
use rust_i18n::t;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Three previews side by side fill the panel.
const PREVIEW_WIDTH: Pixels = px(76.);
const PREVIEW_HEIGHT: Pixels = px(43.);

/// The adjustments in the order of their sliders.
#[derive(Clone, Copy)]
enum Adjustment {
    Brightness,
    Contrast,
    Saturation,
}

impl Adjustment {
    const ALL: [Adjustment; 3] = [Self::Brightness, Self::Contrast, Self::Saturation];

    fn value(self, adjustments: &mut Adjustments) -> &mut i8 {
        match self {
            Self::Brightness => &mut adjustments.brightness,
            Self::Contrast => &mut adjustments.contrast,
            Self::Saturation => &mut adjustments.saturation,
        }
    }

    fn name(self) -> String {
        match self {
            Self::Brightness => t!("brightness"),
            Self::Contrast => t!("contrast"),
            Self::Saturation => t!("saturation"),
        }
        .into_owned()
    }
}

/// What the previews show.
#[derive(Clone, PartialEq)]
struct Subject {
    source: PathBuf,
    time: Duration,
    /// Quarter turns of the clip.
    rotation: u8,
    shown: ShownPart,
    size: (u32, u32),
}

pub struct LookPanel {
    maker: Option<Arc<Mutex<Thumbnails>>>,
    /// What the previews are or are being made of.
    subject: Option<Subject>,
    /// In the order of `choices`; empty until they are made.
    previews: Vec<Option<Arc<RenderImage>>>,
    sliders: [Entity<SliderState>; 3],
    /// A slider is being dragged: its edits are one step.
    pub dragging: bool,
    _sliders: Vec<Subscription>,
}

impl LookPanel {
    pub fn new(
        maker: Option<Thumbnails>,
        window: &mut Window,
        cx: &mut Context<MainView>,
    ) -> LookPanel {
        let limit = f32::from(Adjustments::LIMIT);
        let sliders = Adjustment::ALL.map(|_| {
            cx.new(|_| {
                SliderState::new()
                    .min(-limit)
                    .max(limit)
                    .step(1.)
                    .default_value(0.)
            })
        });
        let subscriptions = Adjustment::ALL
            .into_iter()
            .zip(&sliders)
            .map(|(which, slider)| {
                cx.subscribe_in(
                    slider,
                    window,
                    move |this, _, event, window, cx| match event {
                        SliderEvent::Change(value) => {
                            this.adjust_look(which, value.end() as i8, window, cx)
                        }
                        SliderEvent::Release(_) => this.end_look_step(cx),
                    },
                )
            })
            .collect();
        LookPanel {
            maker: maker.map(|maker| Arc::new(Mutex::new(maker))),
            subject: None,
            previews: Vec::new(),
            sliders,
            dragging: false,
            _sliders: subscriptions,
        }
    }

    /// Makes the previews anew at the next drawing, for when files may be readable again.
    pub fn retry(&mut self) {
        if self.previews.iter().all(Option::is_none) {
            self.subject = None;
        }
    }
}

/// No effect first, then all of them.
fn choices() -> impl Iterator<Item = Option<Effect>> {
    std::iter::once(None).chain(Effect::ALL.map(Some))
}

fn effect_name(effect: Option<Effect>) -> String {
    match effect {
        None => t!("effect_none"),
        Some(Effect::BlackAndWhite) => t!("effect_black_and_white"),
        Some(Effect::Sepia) => t!("effect_sepia"),
        Some(Effect::Warm) => t!("effect_warm"),
        Some(Effect::Cool) => t!("effect_cool"),
        Some(Effect::Vivid) => t!("effect_vivid"),
        Some(Effect::Faded) => t!("effect_faded"),
        Some(Effect::FilmNoir) => t!("effect_film_noir"),
        Some(Effect::OldFilm) => t!("effect_old_film"),
        Some(Effect::Soft) => t!("effect_soft"),
        Some(Effect::Dream) => t!("effect_dream"),
    }
    .into_owned()
}

impl MainView {
    /// The titles and bodies of the sections about the look of a clip.
    pub(super) fn look_sections(
        &mut self,
        clip: &PlacedClip,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [(String, AnyElement); 2] {
        // Not anew for every movement of the frame.
        if let Some(source) = clip.source().filter(|_| !self.crop.holds()) {
            let time = clip.content_at(clip.start + clip.length / 2);
            let turned = (clip.rotation, clip.shown);
            self.make_previews(source.to_owned(), time, turned, window, cx);
        }
        [
            (
                t!("effect").into_owned(),
                self.effects(clip.id, clip.look, cx),
            ),
            (
                t!("adjustments").into_owned(),
                self.adjustments(clip.look.adjustments, window, cx),
            ),
        ]
    }

    fn effects(&self, clip: ClipId, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let choices = choices().enumerate().map(|(i, effect)| {
            let chosen = look.effect == effect;
            let picture = div()
                .w(PREVIEW_WIDTH)
                .h(PREVIEW_HEIGHT)
                .rounded_sm()
                .overflow_hidden()
                .bg(black())
                .children(
                    self.look
                        .previews
                        .get(i)
                        .cloned()
                        .flatten()
                        .map(|picture| img(picture).size_full()),
                );
            // The frame keeps its width, so that choosing moves nothing.
            let framed = div()
                .rounded_md()
                .border_2()
                .border_color(if chosen {
                    cx.theme().primary
                } else {
                    transparent_black()
                })
                .child(picture);
            div()
                .id(("effect", i))
                .w(PREVIEW_WIDTH + px(4.))
                .cursor_pointer()
                .child(framed)
                .child(
                    div()
                        .text_xs()
                        .text_center()
                        .truncate()
                        .child(effect_name(effect)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.apply(Edit::SetEffect { clip, effect }, window, cx);
                }))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(choices)
            .into_any_element()
    }

    fn adjustments(
        &mut self,
        mut adjustments: Adjustments,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sliders = Adjustment::ALL
            .into_iter()
            .zip(&self.look.sliders)
            .map(|(which, slider)| {
                let value = *which.value(&mut adjustments);
                // Undo and another selection move the slider too.
                if slider.read(cx).value().end() != f32::from(value) {
                    slider.update(cx, |slider, cx| {
                        slider.set_value(f32::from(value), window, cx)
                    });
                }
                let label = div()
                    .flex()
                    .justify_between()
                    .text_sm()
                    .child(which.name())
                    .child(value.to_string());
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(label)
                    .child(div().px_2().child(Slider::new(slider)))
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(sliders)
            .into_any_element()
    }

    /// One movement of a slider, of possibly many.
    fn adjust_look(
        &mut self,
        which: Adjustment,
        value: i8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor::Item::Clip(id)) = self.selection.single() else {
            return;
        };
        let Some(clip) = self.layout.clip(id) else {
            return;
        };
        let mut adjustments = clip.look.adjustments;
        *which.value(&mut adjustments) = value;
        self.look.dragging = true;
        let edit = Edit::SetAdjustments {
            clip: id,
            adjustments,
        };
        self.edit(window, cx, |editor| {
            editor.begin_step();
            editor.apply(edit).map(|_| ())
        });
    }

    /// Ends the step of a slider drag, if one is open.
    pub(super) fn end_look_step(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.look.dragging) {
            return;
        }
        self.strip.hold_thumbnails(false);
        if let Some(editor) = &self.editor {
            let mut editor = lock(editor);
            editor.end_step();
            self.can_undo = editor.can_undo();
            self.can_redo = editor.can_redo();
        }
        cx.notify();
    }

    /// Has the previews made in the background, once for each clip.
    fn make_previews(
        &mut self,
        source: PathBuf,
        // The middle of a clip tells more than its first picture, which is often black.
        time: Duration,
        (rotation, shown): (u8, ShownPart),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(maker) = self.look.maker.clone() else {
            return;
        };
        let pixels = |length: Pixels| (f32::from(length) * window.scale_factor()).round() as u32;
        let subject = Subject {
            source,
            time,
            rotation,
            shown,
            size: (pixels(PREVIEW_WIDTH), pixels(PREVIEW_HEIGHT)),
        };
        if self.look.subject.as_ref() == Some(&subject) {
            return;
        }
        self.look.subject = Some(subject.clone());
        for picture in self.look.previews.drain(..).flatten() {
            if let Err(error) = window.drop_image(picture) {
                editor::fault("cannot release an effect preview", error);
            }
        }
        let wanted = subject.clone();
        let task = cx.background_executor().spawn(async move {
            let size = Size {
                width: wanted.size.0,
                height: wanted.size.1,
            };
            let looks: Vec<Look> = choices()
                .map(|effect| Look {
                    effect,
                    ..Look::default()
                })
                .collect();
            lock(&maker)
                .pictures(
                    &wanted.source,
                    wanted.time,
                    wanted.rotation,
                    wanted.shown,
                    &looks,
                    size,
                )
                .map_err(|error| editor::fault("effect preview", error))
                .map(|pictures| pictures.into_iter().map(render_image).collect())
                .unwrap_or_default()
        });
        cx.spawn(async move |this, cx| {
            let previews: Vec<Option<Arc<RenderImage>>> = task.await;
            this.update(cx, |this, cx| {
                // Another clip may have been selected in the meantime.
                if this.look.subject.as_ref() == Some(&subject) {
                    this.look.previews = previews;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
