//! The dialog before an export: the preset, with what it is for and about how large the file
//! gets, and under "Advanced" the codec and the frame rate.

use crate::view::chooser;
use editor::{AspectRatio, Codec, FrameRate, Preset, Size, writable_codecs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use gpui_kit::*;
use rust_i18n::t;
use std::time::Duration;

/// The user wants the film exported like this. The one who listens closes the dialog; closing
/// it here would drop the dialog before it is heard.
#[derive(Clone, Copy)]
pub struct Chosen {
    pub preset: Preset,
    pub codec: Codec,
    pub frame_rate: FrameRate,
}

pub struct ExportDialog {
    preset: Preset,
    codec: Codec,
    /// The codecs to choose from: H.264, and what turns out to work here besides it.
    codecs: Vec<Codec>,
    advanced: bool,
    aspect_ratio: AspectRatio,
    /// The film's own at first; choosing another does not change the film.
    frame_rate: FrameRate,
    length: Duration,
}

impl EventEmitter<Chosen> for ExportDialog {}

impl ExportDialog {
    /// Offers to export a film of this shape, frame rate and length.
    pub fn new(
        aspect_ratio: AspectRatio,
        frame_rate: FrameRate,
        length: Duration,
        cx: &mut Context<Self>,
    ) -> Self {
        // Trying the encoders takes a moment; the dialog does not wait for it.
        let probe = cx
            .background_executor()
            .spawn(async { writable_codecs(None) });
        cx.spawn(async move |this, cx| {
            let writable = probe.await;
            this.update(cx, |this, cx| {
                this.codecs = Codec::ALL
                    .into_iter()
                    .filter(|codec| *codec == Codec::H264 || writable.contains(codec))
                    .collect();
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self {
            preset: Preset::default(),
            codec: Codec::default(),
            codecs: vec![Codec::H264],
            advanced: false,
            aspect_ratio,
            frame_rate,
            length,
        }
    }

    /// Shows `dialog` over the window.
    pub fn open(dialog: Entity<Self>, window: &mut Window, cx: &mut App) {
        window.open_dialog(cx, move |frame, _, _| {
            frame
                .title(t!("export_film").into_owned())
                .width(px(520.))
                .close_button(false)
                .child(dialog.clone())
        });
    }

    fn preset_button(&self, preset: Preset, cx: &mut Context<Self>) -> Button {
        let (id, name, description) = match preset {
            Preset::FullHd => (
                "preset-full-hd",
                t!("preset_full_hd"),
                t!("preset_full_hd_hint"),
            ),
            Preset::UltraHd => (
                "preset-ultra-hd",
                t!("preset_ultra_hd"),
                t!("preset_ultra_hd_hint"),
            ),
            Preset::Vertical => (
                "preset-vertical",
                t!("preset_vertical"),
                t!("preset_vertical_hint"),
            ),
            Preset::Small => ("preset-small", t!("preset_small"), t!("preset_small_hint")),
        };
        let Size { width, height } = preset.size(self.aspect_ratio);
        let bytes =
            preset.estimated_bytes(self.codec, self.aspect_ratio, self.frame_rate, self.length);
        let content = div()
            .flex()
            .flex_col()
            .items_start()
            .w_full()
            .child(div().font_weight(FontWeight::BOLD).child(name.into_owned()))
            .child(
                div()
                    .w_full()
                    .text_sm()
                    .whitespace_normal()
                    .child(description.into_owned()),
            )
            .child(
                div()
                    .text_xs()
                    .child(format!("{width} × {height} · {}", file_size(bytes))),
            );
        chooser(id, self.preset == preset)
            .h_auto()
            .py_2()
            .w(relative(0.49))
            .child(content)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.preset = preset;
                cx.notify();
            }))
    }

    fn advanced(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let choices = self.codecs.iter().map(|&codec| {
            let (id, name) = match codec {
                Codec::H264 => ("codec-h264", "H.264"),
                Codec::Hevc => ("codec-hevc", "HEVC"),
                Codec::Av1 => ("codec-av1", "AV1"),
            };
            chooser(id, self.codec == codec)
                .label(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.codec = codec;
                    cx.notify();
                }))
        });
        let choices: Vec<_> = choices.collect();
        let rates = [FrameRate::Thirty, FrameRate::Sixty].map(|rate| {
            let (id, name) = match rate {
                FrameRate::Thirty => ("rate-30", t!("rate_30")),
                FrameRate::Sixty => ("rate-60", t!("rate_60")),
            };
            chooser(id, self.frame_rate == rate)
                .label(name.into_owned())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.frame_rate = rate;
                    cx.notify();
                }))
        });
        let muted = |text: std::borrow::Cow<'_, str>| {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(text.into_owned())
        };
        let hint = match self.codec {
            Codec::H264 => t!("codec_h264_hint"),
            Codec::Hevc => t!("codec_hevc_hint"),
            Codec::Av1 => t!("codec_av1_hint"),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().gap_2().children(choices))
            .child(muted(hint))
            .child(div().flex().gap_2().mt_2().children(rates))
            .child(muted(t!("rate_hint")))
    }
}

/// About how large a file is, as people write it.
fn file_size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes < 1.0 {
        t!("size_below_one_mb").into_owned()
    } else if megabytes < 1000.0 {
        t!("size_mb", number = format!("{megabytes:.0}")).into_owned()
    } else {
        let number = format!("{:.1}", megabytes / 1000.0);
        let number = number.replace('.', &t!("decimal_mark"));
        t!("size_gb", number = number).into_owned()
    }
}

impl Render for ExportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let presets = Preset::ALL.map(|preset| self.preset_button(preset, cx));
        let toggle = Button::new("advanced")
            .ghost()
            .label(format!(
                "{} {}",
                if self.advanced { "▾" } else { "▸" },
                t!("advanced")
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                this.advanced = !this.advanced;
                cx.notify();
            }));
        let cancel = Button::new("cancel-export-dialog")
            .label(t!("cancel").into_owned())
            .on_click(|_, window, cx| window.close_dialog(cx));
        let start = Button::new("start-export")
            .primary()
            .label(t!("start_export").into_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.emit(Chosen {
                    preset: this.preset,
                    codec: this.codec,
                    frame_rate: this.frame_rate,
                });
            }));
        let choices = div()
            .id("export-choices")
            .flex()
            .flex_col()
            .gap_3()
            // In a small window only this scrolls; the buttons below stay in sight.
            .max_h(window.viewport_size().height - px(150.))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_y_2()
                    .children(presets),
            )
            .child(div().flex().child(toggle))
            .children(self.advanced.then(|| self.advanced(cx)));
        div().flex().flex_col().gap_3().child(choices).child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(cancel)
                .child(start),
        )
    }
}
