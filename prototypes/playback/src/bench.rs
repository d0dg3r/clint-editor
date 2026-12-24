//! Measurements without a window. `Limits` are the values agreed before measuring.
use crate::engine::{Engine, Setup};
use crate::media::FRAMES;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_micros(16_667);

#[derive(Default)]
pub struct Playback { pub shown: Vec<(usize, Instant)> }

impl Playback {
    /// Share of film frames never shown, and the longest pause between two shown frames.
    pub fn result(&self) -> (f64, f64) {
        let (Some(first), Some(last)) = (self.shown.first(), self.shown.last()) else { return (1.0, f64::INFINITY) };
        let expected = last.0 - first.0 + 1;
        let gap = self.shown.windows(2).map(|w| w[1].1 - w[0].1).max().unwrap_or_default();
        (1.0 - self.shown.len() as f64 / expected as f64, ms(gap))
    }
}

pub fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1000.0 }

pub fn percentile(values: &mut [f64], p: f64) -> f64 {
    if values.is_empty() { return f64::NAN; }
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * p).round() as usize]
}

/// Same pseudo-random positions for every configuration.
pub fn seek_targets(n: usize) -> impl Iterator<Item = usize> {
    let mut x = 12345u64;
    (0..n).map(move |_| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 33) as usize % (FRAMES - 60)
    })
}

/// Playhead position while dragging: 20 s of film forward, then back, in 4 s.
pub fn drag_position(t: f64) -> usize {
    let phase = if t < 2.0 { t / 2.0 } else { 2.0 - t / 2.0 };
    300 + (phase.max(0.0) * 600.0) as usize
}

pub fn verdict(median: f64, p95: f64, dropped: f64, gap: f64, drag: f64) -> String {
    let mut bad = vec![];
    if !(median <= 150.0 && p95 <= 300.0) { bad.push("seek"); }
    if !(dropped <= 0.01 && gap <= 100.0) { bad.push("playback"); }
    if !(drag >= 10.0) { bad.push("drag"); }
    if bad.is_empty() { "PASS".into() } else { format!("FAIL {}", bad.join("+")) }
}

/// Busy CPU time of the whole machine, in core-seconds, so that ffmpeg processes count too.
pub fn cpu_busy() -> f64 {
    let Ok(stat) = std::fs::read_to_string("/proc/stat") else { return f64::NAN };
    let v: Vec<f64> = stat.lines().next().unwrap().split_whitespace().skip(1).map(|x| x.parse().unwrap()).collect();
    (v[0] + v[1] + v[2] + v[5] + v[6]) / 100.0
}

pub fn header() {
    println!("{:<12} {:<14} {:>9} | {:>7} {:>7} {:>7} | {:>7} {:>7} {:>6} | {:>6} {:>6} | {:>7} | {:>5} | {:>20} | verdict",
        "clips", "decoder", "preview", "seek50", "seek95", "seekmax", "dropped", "gap ms", "cores", "drag/s", "key/s", "max fps", "wrong", "ms: dec/up/gpu/copy");
}

pub fn run(setup: Setup, size: (u32, u32)) {
    let engine = Engine::new(setup.clone(), size);
    engine.wait_next();

    let mut seeks: Vec<f64> = seek_targets(30).map(|k| {
        engine.seek(k);
        let f = engine.wait_next();
        assert_eq!(f.k, k);
        let latency = ms(f.done - f.requested.unwrap());
        std::thread::sleep(Duration::from_millis(60)); // let read-ahead settle, as after a click
        latency
    }).collect();
    let (median, p95, max) = (percentile(&mut seeks, 0.5), percentile(&mut seeks, 0.95), percentile(&mut seeks, 1.0));

    let [drag, drag_key] = [false, true].map(|keyframe| {
    let start = Instant::now();
    let (mut shown, mut last) = (0, usize::MAX);
    while start.elapsed().as_secs_f64() < 4.0 {
        let k = drag_position(start.elapsed().as_secs_f64());
        if k != last { engine.seek_to(k, keyframe); last = k; }
        std::thread::sleep(TICK);
        shown += usize::from(engine.take_due().is_some());
    }
    shown as f64 / 4.0
    });

    engine.seek(200);
    engine.wait_next();
    let wrong_seeks = engine.stats().wrong_frames;
    engine.reset_stats();
    engine.play(true);
    let mut playback = Playback::default();
    let (start, busy) = (Instant::now(), cpu_busy());
    while start.elapsed() < Duration::from_secs(8) {
        if let Some(f) = engine.take_due() { playback.shown.push((f.k, Instant::now())); }
        std::thread::sleep(TICK);
    }
    let cores = (cpu_busy() - busy) / start.elapsed().as_secs_f64();
    let (dropped, gap) = playback.result();
    let wrong = engine.stats().wrong_frames;

    engine.set_unpaced(true);
    engine.seek(600);
    engine.wait_next();
    engine.reset_stats();
    let start = Instant::now();
    let mut n = 0;
    while start.elapsed() < Duration::from_secs(4) && n < FRAMES - 650 { engine.wait_next(); n += 1; }
    let fps = n as f64 / start.elapsed().as_secs_f64();
    let s = engine.stats();
    let per = |d: Duration| ms(d) / s.composed.max(1) as f64;

    println!("{:<12} {:<14} {:>9} | {:>7.0} {:>7.0} {:>7.0} | {:>6.1}% {:>7.0} {:>6.1} | {:>6.1} {:>6.1} | {:>7.0} | {:>5} | {:>20} | {}",
        setup.variant, setup.decode.label(), format!("{}p", size.1), median, p95, max, dropped * 100.0, gap, cores, drag, drag_key, fps, wrong_seeks + wrong + s.wrong_frames,
        format!("{:.1}/{:.1}/{:.1}/{:.1}", per(s.wait_decode), per(s.upload), per(s.gpu_and_map), per(s.copy)),
        verdict(median, p95, dropped, gap, drag.max(drag_key)));
}
