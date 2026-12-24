//! GPUI window that shows the engine's frames, by hand or as an automatic measurement.
use crate::bench::{self, Playback, ms};
use crate::decode::{Backend, DecodeConfig};
use crate::engine::{Composed, Engine, Setup};
use crate::media::{FPS, FRAMES, VARIANTS};
use gpui_kit::*;
use std::sync::Arc;
use std::time::Instant;

const SIZES: [(u32, u32); 3] = [(1920, 1080), (1280, 720), (960, 540)];
const MARGIN: f32 = 16.0;

/// Steps of the automatic measurement.
enum Auto { Warmup(Instant), Seeks { left: Vec<usize>, waiting: bool, since: Instant }, Drag { start: Instant, shown: usize, last: usize }, Play(Instant), Done }

struct Preview {
    engine: Engine,
    setup: Setup,
    hw: Option<String>,
    size: usize,
    image: Option<Arc<RenderImage>>,
    k: usize,
    playing: bool,
    dragging: bool,
    keyframes: bool,
    pending: Option<(usize, Instant)>,
    playback: Playback,
    seeks: Vec<f64>,
    redraws: Vec<Instant>,
    auto: Option<Auto>,
    drag_rate: f64,
}

impl Preview {
    fn show(&mut self, f: Composed, window: &mut Window) {
        self.k = f.k;
        let buffer = image::RgbaImage::from_raw(f.size.0, f.size.1, f.bgra).unwrap();
        let next = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        // Without this every frame would stay in GPUI's texture atlas for good.
        if let Some(old) = self.image.replace(next) { window.drop_image(old).ok(); }
        if let Some(requested) = f.requested { self.pending = Some((f.k, requested)); }
        else if self.playing { self.playback.shown.push((f.k, Instant::now())); }
    }

    fn seek(&mut self, k: usize, cx: &mut Context<Self>) {
        self.engine.seek(k);
        self.playback.shown.clear();
        cx.notify();
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        self.playing = !self.playing;
        self.playback.shown.clear();
        self.engine.play(self.playing);
        cx.notify();
    }

    fn change(&mut self, f: impl FnOnce(&mut Setup), cx: &mut Context<Self>) {
        f(&mut self.setup);
        self.seeks.clear();
        self.playback.shown.clear();
        self.engine.set_setup(self.setup.clone(), self.k);
        cx.notify();
    }

    fn slider_to(&mut self, x: Pixels, window: &Window, cx: &mut Context<Self>) {
        let width = f32::from(window.viewport_size().width) - 2.0 * MARGIN;
        let part = ((f32::from(x) - MARGIN) / width).clamp(0.0, 1.0);
        let k = (part * (FRAMES - 1) as f32) as usize;
        self.k = k;
        self.engine.seek_to(k, self.keyframes);
        self.playback.shown.clear();
        cx.notify();
    }

    fn step_auto(&mut self, cx: &mut Context<Self>) {
        let mut next = None;
        match self.auto.as_mut() {
            Some(Auto::Warmup(at)) if at.elapsed().as_secs() >= 2 => next = Some(Auto::Seeks { left: bench::seek_targets(30).collect(), waiting: false, since: Instant::now() }),
            Some(Auto::Seeks { left, waiting, since }) => {
                if self.pending.is_none() && self.seeks.len() + left.len() == 30 && *waiting { *waiting = false; *since = Instant::now(); }
                if !*waiting && since.elapsed().as_millis() > 60 { // same pause as in bench.rs
                    if let Some(k) = left.pop() { *waiting = true; self.engine.seek(k); }
                    else { next = Some(Auto::Drag { start: Instant::now(), shown: 0, last: usize::MAX }); }
                }
            }
            Some(Auto::Drag { start, last, shown }) => {
                let t = start.elapsed().as_secs_f64();
                if t < 4.0 {
                    let k = bench::drag_position(t);
                    if k != *last { *last = k; self.engine.seek_to(k, true); }
                } else {
                    self.drag_rate = *shown as f64 / 4.0;
                    self.engine.seek(200);
                    self.engine.play(true);
                    self.playing = true;
                    self.playback.shown.clear();
                    self.redraws.clear();
                    next = Some(Auto::Play(Instant::now()));
                }
            }
            Some(Auto::Play(start)) if start.elapsed().as_secs() >= 12 => {
                let (dropped, gap) = self.playback.result();
                let mut seeks = self.seeks[..30].to_vec();
                let (p50, p95) = (bench::percentile(&mut seeks, 0.5), bench::percentile(&mut seeks, 0.95));
                let mut frames: Vec<f64> = self.redraws.windows(2).map(|w| ms(w[1] - w[0])).collect();
                println!("window {:<12} {:<14} {}p | seek {p50:.0}/{p95:.0} ms | drag {:.1}/s | dropped {:.2}% gap {gap:.0} ms | redraw interval 50/99%: {:.1}/{:.1} ms | wrong {} | {}",
                    self.setup.variant, self.setup.decode.label(), SIZES[self.size].1, self.drag_rate, dropped * 100.0,
                    bench::percentile(&mut frames, 0.5), bench::percentile(&mut frames, 0.99), self.engine.stats().wrong_frames,
                    bench::verdict(p50, p95, dropped, gap, self.drag_rate));
                next = Some(Auto::Done);
                cx.quit();
            }
            _ => {}
        }
        if next.is_some() { self.auto = next; }
    }
}

fn button(id: &'static str, label: String, active: bool) -> Stateful<Div> {
    div().id(id).px_3().py_1().rounded_md().cursor_pointer()
        .bg(rgb(if active { 0x3b82f6 } else { 0x33363d })).hover(|s| s.bg(rgb(0x4b5563))).child(label)
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.playing { self.redraws.push(Instant::now()); }
        if let Some(f) = self.engine.take_due() {
            let was_seek = f.requested.is_some();
            self.show(f, window);
            if let Some(Auto::Drag { shown, .. }) = &mut self.auto { *shown += usize::from(was_seek); }
            if was_seek {
                // The callback runs at the start of the redraw after this one, so the frame is out by then.
                cx.on_next_frame(window, |this, _, _| {
                    if let Some((_, at)) = this.pending.take() && !matches!(this.auto, Some(Auto::Drag { .. } | Auto::Play(_))) { this.seeks.push(ms(at.elapsed())); }
                });
            }
        }
        self.step_auto(cx);
        window.request_animation_frame();

        let (dropped, gap) = if self.playback.shown.len() > 1 { self.playback.result() } else { (0.0, 0.0) };
        let mut seeks = self.seeks.clone();
        let stats = self.engine.stats();
        let per = |d: std::time::Duration| ms(d) / stats.composed.max(1) as f64;
        let status = format!(
            "frame {} ({:.1} s)   |   last seek {:.0} ms, median {:.0}, 95% {:.0} ({} seeks)   |   dropped {:.1}%, longest gap {:.0} ms   |   wrong frames {}",
            self.k, self.k as f64 / FPS as f64, self.seeks.last().copied().unwrap_or(0.0),
            if seeks.is_empty() { 0.0 } else { bench::percentile(&mut seeks, 0.5) }, if seeks.is_empty() { 0.0 } else { bench::percentile(&mut seeks, 0.95) }, seeks.len(),
            dropped * 100.0, gap, stats.wrong_frames);
        let detail = format!("per frame: waiting for decoders {:.1} ms, upload {:.1}, GPU and readback {:.1}, copy {:.1}   |   {}",
            per(stats.wait_decode), per(stats.upload), per(stats.gpu_and_map), per(stats.copy), stats.adapter);

        let library = self.setup.decode.backend == Backend::Library;
        let hw = self.setup.decode.hw.is_some();
        let hw_name = self.hw.clone();
        let mut bar = div().flex().flex_wrap().gap_2()
            .child(button("play", if self.playing { "Pause".into() } else { "Play".into() }, false).on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx))))
            .child(button("lib", "FFmpeg library".into(), library).on_click(cx.listener(|this, _, _, cx| this.change(|s| s.decode.backend = Backend::Library, cx))))
            .child(button("prog", "FFmpeg program".into(), !library).on_click(cx.listener(|this, _, _, cx| this.change(|s| s.decode.backend = Backend::Program, cx))))
            .child(button("hw", format!("GPU decoding ({})", self.hw.as_deref().unwrap_or("none")), hw).on_click(cx.listener(move |this, _, _, cx| {
                let hw_name = hw_name.clone();
                this.change(|s| s.decode.hw = if s.decode.hw.is_some() { None } else { hw_name }, cx)
            })))
            .child(button("size", format!("Preview {}p", SIZES[self.size].1), false).on_click(cx.listener(|this, _, _, cx| {
                this.size = (this.size + 1) % SIZES.len();
                this.engine.set_size(SIZES[this.size]);
                let k = this.k;
                this.seek(k, cx);
            })));
        bar = bar.child(button("keys", "Key frames while dragging".into(), self.keyframes).on_click(cx.listener(|this, _, _, cx| { this.keyframes = !this.keyframes; cx.notify(); })));
        for (name, _) in VARIANTS {
            bar = bar.child(button(name, name.into(), self.setup.variant == name).on_click(cx.listener(move |this, _, _, cx| this.change(|s| s.variant = name.into(), cx))));
        }
        let part = self.k as f32 / (FRAMES - 1) as f32;
        div().size_full().flex().flex_col().gap_2().p(px(MARGIN)).bg(rgb(0x1c1e22)).text_color(rgb(0xe5e7eb)).text_sm()
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                if this.dragging && e.pressed_button == Some(MouseButton::Left) { this.slider_to(e.position.x, window, cx); }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| if std::mem::take(&mut this.dragging) { let k = this.k; this.seek(k, cx); }))
            .child(div().child("PROTOTYPE: main track with two video overlays, all 1080p at 30 fps"))
            .child(div().flex_1().min_h_0().children(self.image.clone().map(|i| img(i).size_full().object_fit(ObjectFit::Contain))))
            .child(div().id("slider").h(px(28.)).w_full().rounded_md().bg(rgb(0x33363d)).cursor_pointer()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| { this.dragging = true; this.slider_to(e.position.x, window, cx); }))
                .child(div().h_full().w(relative(part)).rounded_md().bg(rgb(0x3b82f6))))
            .child(bar)
            .child(div().child(status))
            .child(div().text_color(rgb(0x9ca3af)).child(detail))
    }
}

pub fn run(variant: String, decode: DecodeConfig, hw: Option<String>, size: usize, auto: bool) {
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let setup = Setup { decode, variant };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(gpui_kit::size(px(1400.), px(980.)), cx)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("Playback prototype");
            cx.new(|_| Preview {
                engine: Engine::new(setup.clone(), SIZES[size]),
                setup, hw, size, image: None, k: 0, playing: false, dragging: false, keyframes: true, pending: None,
                playback: Playback::default(), seeks: vec![], redraws: vec![],
                auto: auto.then(|| Auto::Warmup(Instant::now())), drag_rate: 0.0,
            })
        }).expect("failed to open window");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    });
}
