//! Plays the player's sound: on the system's default output, or silently in real time if
//! there is none. The player takes its time from whoever pulls, so it runs either way.

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use editor::{CHANNELS, SAMPLE_RATE, SoundFeed};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub enum Output {
    Device {
        /// Plays for as long as it exists.
        _stream: cpal::Stream,
        /// Set when the device is gone and another output has to be opened.
        lost: Arc<AtomicBool>,
    },
    Silent {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    },
}

impl Output {
    /// The default device, or silence with a note why. `CLINT_SOUND=off` is silent on
    /// purpose, for runs that must not be heard.
    pub fn open(feed: SoundFeed) -> (Output, Option<String>) {
        if std::env::var_os("CLINT_SOUND").is_some_and(|value| value == "off") {
            return (Output::silent(feed), None);
        }
        match Output::device(feed.clone()) {
            Ok(output) => (output, None),
            Err(error) => (Output::silent(feed), Some(error)),
        }
    }

    /// Whether the device has stopped working.
    pub fn is_lost(&self) -> bool {
        matches!(self, Output::Device { lost, .. } if lost.load(Ordering::Relaxed))
    }

    fn device(feed: SoundFeed) -> Result<Output, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no output device")?;
        // PipeWire, PulseAudio and Windows convert this to whatever the hardware wants.
        let config = cpal::StreamConfig {
            channels: CHANNELS as u16,
            sample_rate: SAMPLE_RATE,
            buffer_size: cpal::BufferSize::Default,
        };
        let lost = Arc::new(AtomicBool::new(false));
        let on_error = {
            let lost = lost.clone();
            move |error: cpal::Error| {
                use cpal::ErrorKind::{DeviceNotAvailable, StreamInvalidated};
                editor::fault("sound output", &error);
                if matches!(error.kind(), DeviceNotAvailable | StreamInvalidated) {
                    lost.store(true, Ordering::Relaxed);
                }
            }
        };
        let stream = device
            .build_output_stream(
                config,
                move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    let time = info.timestamp();
                    let latency = time.playback.saturating_duration_since(time.callback);
                    feed.fill(out, latency);
                },
                on_error,
                None,
            )
            .map_err(|error| error.to_string())?;
        stream.play().map_err(|error| error.to_string())?;
        Ok(Output::Device {
            _stream: stream,
            lost,
        })
    }

    pub fn silent(feed: SoundFeed) -> Output {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let started = Instant::now();
            let mut pulled = 0;
            let mut samples = Vec::new();
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let due = (started.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE)) as u64;
                samples.resize((due - pulled) as usize * CHANNELS, 0.0);
                pulled = due;
                feed.fill(&mut samples, Duration::ZERO);
            }
        });
        Output::Silent {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Output::Silent { stop, thread } = self {
            stop.store(true, Ordering::Relaxed);
            if let Some(thread) = thread.take() {
                let _ = thread.join();
            }
        }
    }
}
