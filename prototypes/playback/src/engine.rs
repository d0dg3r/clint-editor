//! Three decoder threads, one composing thread, and a short queue of finished frames.
//! The benchmark and the window both consume that queue, so they measure the same thing.
use crate::compose::{Compositor, Timing};
use crate::decode::{self, DecodeConfig, Picture};
use crate::media::{self, FPS, FRAMES};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const DECODE_AHEAD: usize = 6;
const COMPOSE_AHEAD: usize = 3;
/// Shorter jumps forward are played through instead of seeking.
const READ_THROUGH: usize = 20;

struct TrackState { seek: Option<(usize, bool)>, queue: VecDeque<(usize, Picture)>, ended: bool, quit: bool }
struct Track { shared: Arc<(Mutex<TrackState>, Condvar)>, position: Option<usize>, thread: Option<std::thread::JoinHandle<()>> }

impl Track {
    fn new(path: PathBuf, config: DecodeConfig) -> Self {
        let shared = Arc::new((Mutex::new(TrackState { seek: None, queue: VecDeque::new(), ended: true, quit: false }), Condvar::new()));
        let theirs = shared.clone();
        let thread = std::thread::spawn(move || {
            let (lock, cv) = &*theirs;
            let mut source = decode::open(&path, &config);
            loop {
                let mut st = lock.lock().unwrap();
                while !st.quit && st.seek.is_none() && (st.ended || st.queue.len() >= DECODE_AHEAD) { st = cv.wait(st).unwrap(); }
                if st.quit { return; }
                if let Some((k, keyframe)) = st.seek.take() {
                    drop(st);
                    source.seek(k, keyframe);
                    continue;
                }
                drop(st);
                let frame = source.next();
                let mut st = lock.lock().unwrap();
                if st.seek.is_some() { continue; }
                match frame { Some(f) => st.queue.push_back(f), None => st.ended = true }
                cv.notify_all();
            }
        });
        Track { shared, position: None, thread: Some(thread) }
    }

    fn prepare(&mut self, k: usize, keyframe: bool) {
        if !keyframe && self.position.is_some_and(|p| k > p && k <= p + READ_THROUGH) { return; }
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap();
        st.seek = Some((k, keyframe));
        st.ended = false;
        st.queue.clear();
        cv.notify_all();
    }

    fn get(&mut self, k: usize, keyframe: bool) -> Option<Picture> {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap();
        self.position = (!keyframe).then_some(k);
        loop {
            while let Some((n, picture)) = st.queue.pop_front() {
                cv.notify_all();
                if n >= k || keyframe { return Some(picture); }
            }
            if st.ended { self.position = None; return None; }
            st = cv.wait(st).unwrap();
        }
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().quit = true;
        self.shared.1.notify_all();
        self.thread.take().unwrap().join().ok();
    }
}

pub struct Composed { pub k: usize, pub size: (u32, u32), pub bgra: Vec<u8>, pub requested: Option<Instant>, pub done: Instant }

#[derive(Clone, PartialEq)]
pub struct Setup { pub decode: DecodeConfig, pub variant: String }

#[derive(Default, Clone)]
pub struct Stats {
    pub wrong_frames: usize,
    pub composed: usize,
    pub wait_decode: Duration,
    pub upload: Duration,
    pub gpu_and_map: Duration,
    pub copy: Duration,
    pub adapter: String,
}

struct State {
    setup: Setup,
    size: (u32, u32),
    seek: Option<(usize, Instant)>,
    /// The pending seek may show the nearest key frame instead (while dragging).
    keyframe: bool,
    playing: bool,
    /// Film time runs from frame `.1` at instant `.0`. None until the first frame is shown.
    clock: Option<(Instant, usize)>,
    /// Compose as fast as possible instead of skipping late frames.
    unpaced: bool,
    out: VecDeque<Composed>,
    stats: Stats,
    quit: bool,
}

pub struct Engine { shared: Arc<(Mutex<State>, Condvar)>, thread: Option<std::thread::JoinHandle<()>> }

fn due(clock: (Instant, usize)) -> usize { clock.1 + (clock.0.elapsed().as_secs_f64() * FPS as f64) as usize }

impl Engine {
    pub fn new(setup: Setup, size: (u32, u32)) -> Self {
        let state = State { setup, size, seek: Some((0, Instant::now())), keyframe: false, playing: false, clock: None, unpaced: false, out: VecDeque::new(), stats: Stats::default(), quit: false };
        let shared = Arc::new((Mutex::new(state), Condvar::new()));
        let theirs = shared.clone();
        let thread = Some(std::thread::spawn(move || run(&theirs)));
        Engine { shared, thread }
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let r = f(&mut self.shared.0.lock().unwrap());
        self.shared.1.notify_all();
        r
    }

    pub fn seek(&self, k: usize) { self.seek_to(k, false) }
    pub fn seek_to(&self, k: usize, keyframe: bool) { self.with(|s| { s.keyframe = keyframe; s.seek = Some((k.min(FRAMES - 1), Instant::now())); s.out.clear(); s.clock = None; }) }
    pub fn play(&self, on: bool) { self.with(|s| { s.playing = on; s.clock = None; }) }
    pub fn set_unpaced(&self, on: bool) { self.with(|s| s.unpaced = on) }
    pub fn set_size(&self, size: (u32, u32)) { self.with(|s| s.size = size) }
    pub fn set_setup(&self, setup: Setup, k: usize) {
        self.with(|s| { s.setup = setup; s.seek = Some((k, Instant::now())); s.out.clear(); s.clock = None; s.stats = Stats { adapter: s.stats.adapter.clone(), ..Default::default() } })
    }
    pub fn stats(&self) -> Stats { self.with(|s| s.stats.clone()) }
    pub fn reset_stats(&self) { self.with(|s| s.stats = Stats { adapter: s.stats.adapter.clone(), ..Default::default() }) }

    /// The newest frame that is due now. Never blocks: the window calls this on every redraw.
    pub fn take_due(&self) -> Option<Composed> {
        self.with(|s| {
            if s.clock.is_none() && s.playing && let Some(first) = s.out.front() { s.clock = Some((Instant::now(), first.k)); }
            let limit = if s.playing { s.clock.map_or(0, due) } else { usize::MAX };
            let mut best = None;
            while s.out.front().is_some_and(|f| f.k <= limit) { best = s.out.pop_front(); }
            best
        })
    }

    /// The next frame, whether due or not. For the benchmark.
    pub fn wait_next(&self) -> Composed {
        let mut s = self.shared.0.lock().unwrap();
        loop {
            if let Some(f) = s.out.pop_front() { self.shared.1.notify_all(); return f; }
            s = self.shared.1.wait_timeout(s, Duration::from_secs(20)).map(|(s, t)| { assert!(!t.timed_out(), "engine stalled"); s }).unwrap();
        }
    }
}

impl Drop for Engine {
    /// Waits for all threads: exiting while FFmpeg or the driver still runs crashed at exit.
    fn drop(&mut self) { self.with(|s| s.quit = true); self.thread.take().unwrap().join().ok(); }
}

fn run((lock, cv): &(Mutex<State>, Condvar)) {
    let mut gpu = Compositor::new();
    lock.lock().unwrap().stats.adapter = gpu.adapter.clone();
    let mut setup: Option<Setup> = None;
    let mut tracks: Vec<Track> = vec![];
    let mut next = 0;
    loop {
        let mut st = lock.lock().unwrap();
        while !st.quit && st.seek.is_none() && !(st.playing && st.out.len() < COMPOSE_AHEAD && next < FRAMES) { st = cv.wait(st).unwrap(); }
        if st.quit { return; }
        let requested = st.seek.take().map(|(k, at)| { next = k; at });
        let k = match st.clock {
            // Too late already: skip ahead rather than fall behind.
            Some(clock) if requested.is_none() && !st.unpaced => next.max(due(clock)).min(FRAMES - 1),
            _ => next,
        };
        let keyframe = requested.is_some() && std::mem::take(&mut st.keyframe);
        let size = st.size;
        let wanted = st.setup.clone();
        drop(st);

        if setup.as_ref() != Some(&wanted) {
            tracks = media::clips(&wanted.variant).into_iter().map(|p| Track::new(p, wanted.decode.clone())).collect();
            setup = Some(wanted);
        }
        let begin = Instant::now();
        for t in &mut tracks { t.prepare(k, keyframe); }
        let pictures: Vec<_> = tracks.iter_mut().filter_map(|t| t.get(k, keyframe)).collect();
        next = k + 1;
        let Ok(pictures) = <[Picture; 3]>::try_from(pictures) else {
            eprintln!("no picture for frame {k}");
            next = FRAMES;
            continue;
        };
        let waited = begin.elapsed();
        let wrong = if keyframe { 0 } else { pictures.iter().filter(|p| { let y = &p.planes()[0]; media::read_barcode(y.data, y.stride) != k }).count() };
        let (bgra, Timing { upload, gpu_and_map, copy }) = gpu.compose(&pictures, size);

        let mut st = lock.lock().unwrap();
        st.stats.wrong_frames += wrong;
        st.stats.composed += 1;
        st.stats.wait_decode += waited;
        st.stats.upload += upload;
        st.stats.gpu_and_map += gpu_and_map;
        st.stats.copy += copy;
        // While dragging, an outdated frame is still worth showing, so only a changed setup discards it.
        if Some(&st.setup) == setup.as_ref() && (requested.is_some() || st.seek.is_none()) {
            st.out.push_back(Composed { k, size, bgra, requested, done: Instant::now() });
        }
        cv.notify_all();
    }
}
