//! `clint --measure a.mp4 b.mp4 …`: adds the videos, then seeks, drags the playhead and
//! plays through the window, prints what it measured and quits.
//! Run a release build for numbers that mean something.

use editor::Shown;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SEEKS: usize = 30;
const DRAG: Duration = Duration::from_secs(4);
/// The longest part of the film that is played.
const PLAY: Duration = Duration::from_secs(20);

pub struct Measure {
    pub videos: Vec<PathBuf>,
    step: Step,
    first: Vec<Duration>,
    exact: Vec<Duration>,
    drag_pictures: u32,
    /// Redraws of the window while playing: it cannot show more pictures than that.
    redraws: u32,
    playing_since: Option<Instant>,
    played: Duration,
    decoder: Option<&'static str>,
    memory_before_playing: Option<u64>,
}

enum Step {
    Loading,
    Seek {
        number: usize,
        asked: Option<Instant>,
        has_first: bool,
    },
    Drag(Option<Instant>),
    Play(bool),
    Done,
}

/// What the window has to do next.
pub enum Next {
    Nothing,
    Seek(Duration),
    Scrub(Duration),
    Play,
    Quit,
}

impl Measure {
    /// `Some` if the program was started to measure.
    pub fn from_arguments() -> Option<Measure> {
        let mut arguments = std::env::args_os().skip(1);
        if arguments.next()? != "--measure" {
            return None;
        }
        Some(Measure {
            videos: arguments.map(PathBuf::from).collect(),
            step: Step::Loading,
            first: Vec::new(),
            exact: Vec::new(),
            drag_pictures: 0,
            redraws: 0,
            playing_since: None,
            played: Duration::ZERO,
            decoder: None,
            memory_before_playing: None,
        })
    }

    pub fn start(&mut self) {
        self.step = Step::Seek {
            number: 0,
            asked: None,
            has_first: false,
        };
    }

    /// Call for every picture once it is on the screen.
    pub fn shown(&mut self, shown: &Shown) {
        if let Ok(picture) = &shown.picture {
            self.decoder = picture.hardware_decoder.or(self.decoder);
        }
        match &mut self.step {
            Step::Seek {
                number,
                asked,
                has_first,
            } => {
                let Some(at) = *asked else { return };
                if !*has_first {
                    self.first.push(at.elapsed());
                    *has_first = true;
                }
                if shown.exact {
                    self.exact.push(at.elapsed());
                    *number += 1;
                    *asked = None;
                }
            }
            Step::Drag(Some(_)) => self.drag_pictures += 1,
            _ => {}
        }
    }

    /// Call once per frame of the window. `redraws` says whether it is drawn anew.
    pub fn step(
        &mut self,
        film_length: Duration,
        position: Duration,
        playing: bool,
        redraws: bool,
    ) -> Next {
        match &mut self.step {
            Step::Loading | Step::Done => Next::Nothing,
            Step::Seek {
                number,
                asked,
                has_first,
            } => {
                if *number == SEEKS {
                    self.step = Step::Drag(None);
                    return Next::Nothing;
                }
                if asked.is_some() {
                    return Next::Nothing;
                }
                *asked = Some(Instant::now());
                *has_first = false;
                // Spread over the film in an order that looks random but repeats.
                let part = ((*number * 17 + 5) % SEEKS) as f64 / SEEKS as f64;
                Next::Seek(film_length.mul_f64(part))
            }
            Step::Drag(start) => {
                let started = *start.get_or_insert_with(Instant::now);
                let passed = started.elapsed();
                if passed < DRAG {
                    // There and back once.
                    let part = passed.as_secs_f64() / DRAG.as_secs_f64();
                    Next::Scrub(film_length.mul_f64(1.0 - (2.0 * part - 1.0).abs()))
                } else {
                    self.step = Step::Play(false);
                    Next::Seek(Duration::ZERO)
                }
            }
            Step::Play(false) => {
                self.memory_before_playing = resident_memory();
                self.step = Step::Play(true);
                self.playing_since = Some(Instant::now());
                Next::Play
            }
            Step::Play(true) => {
                if playing && position < PLAY {
                    self.redraws += u32::from(redraws);
                    return Next::Nothing;
                }
                self.played = self.playing_since.map_or(Duration::ZERO, |at| at.elapsed());
                self.step = Step::Done;
                Next::Quit
            }
        }
    }

    pub fn report(
        &self,
        film: Duration,
        statistics: editor::Statistics,
        preview: editor::Size,
    ) -> String {
        let percentile = |times: &[Duration], part: f64| {
            let mut times = times.to_vec();
            times.sort();
            let index = ((times.len() as f64 - 1.0) * part).round() as usize;
            times.get(index).map_or(0, |time| time.as_millis())
        };
        let seeks = |times: &[Duration]| {
            format!(
                "median {} ms, 95% {} ms",
                percentile(times, 0.5),
                percentile(times, 0.95)
            )
        };
        let frames = statistics.shown + statistics.dropped;
        let memory = |bytes: Option<u64>| {
            bytes.map_or("unknown".into(), |bytes| format!("{} MB", bytes >> 20))
        };
        format!(
            "film: {:.1} s, decoder: {}\n\
             seek to the first picture: {}\n\
             seek to the exact picture: {}\n\
             pictures per second while dragging: {:.1}\n\
             playback: {frames} pictures, {} dropped ({:.1}%), longest gap {} ms\n\
             window redraws per second while playing: {:.1}\n\
             preview at the end of playback: {} x {}\n\
             memory before and after playing: {} and {}",
            film.as_secs_f64(),
            self.decoder.unwrap_or("CPU"),
            seeks(&self.first),
            seeks(&self.exact),
            f64::from(self.drag_pictures) / DRAG.as_secs_f64(),
            statistics.dropped,
            100.0 * statistics.dropped as f64 / frames.max(1) as f64,
            statistics.longest_gap.as_millis(),
            f64::from(self.redraws) / self.played.as_secs_f64().max(0.001),
            preview.width,
            preview.height,
            memory(self.memory_before_playing),
            memory(resident_memory()),
        )
    }
}

/// The memory the program holds right now; only known on Linux.
fn resident_memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kilobytes * 1024)
}
