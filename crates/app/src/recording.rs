//! Records a spoken comment from the default microphone and writes it as 16-bit WAV.

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

/// Why the microphone did not record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicError {
    /// There is no input device, or it cannot be opened.
    Missing,
    /// The system refused access to the microphone.
    Refused,
}

/// A recording that is under way. Dropping it stops the microphone.
pub struct Recording {
    _stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
    channels: u16,
}

impl Recording {
    /// Opens the default microphone and starts collecting samples.
    pub fn start() -> Result<Recording, MicError> {
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or(MicError::Missing)?;
        let supported = device.default_input_config().map_err(mic_error)?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let config: cpal::StreamConfig = supported.into();
        let samples = Arc::new(Mutex::new(Vec::new()));
        let stream = match supported.sample_format() {
            SampleFormat::I8 => input::<i8>(&device, config, samples.clone())?,
            SampleFormat::I16 => input::<i16>(&device, config, samples.clone())?,
            SampleFormat::I32 => input::<i32>(&device, config, samples.clone())?,
            SampleFormat::F32 => input::<f32>(&device, config, samples.clone())?,
            SampleFormat::U8 => input::<u8>(&device, config, samples.clone())?,
            SampleFormat::U16 => input::<u16>(&device, config, samples.clone())?,
            _ => return Err(MicError::Missing),
        };
        stream.play().map_err(mic_error)?;
        Ok(Recording {
            _stream: stream,
            samples,
            sample_rate,
            channels,
        })
    }

    /// Stops the microphone and writes what was heard as 16-bit WAV.
    pub fn finish(self, path: &Path) -> Result<(), MicError> {
        let samples = self
            .samples
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        drop(self._stream);
        let pcm: Vec<i16> = samples
            .iter()
            .map(|sample| (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
            .collect();
        write_wav(path, self.sample_rate, self.channels, &pcm).map_err(|_| MicError::Missing)
    }
}

fn input<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    samples: Arc<Mutex<Vec<f32>>>,
) -> Result<cpal::Stream, MicError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let mut samples = samples.lock().unwrap_or_else(PoisonError::into_inner);
                samples.extend(data.iter().copied().map(f32::from_sample));
            },
            |error| editor::fault("microphone", error),
            None,
        )
        .map_err(mic_error)
}

fn mic_error(error: cpal::Error) -> MicError {
    match error.kind() {
        cpal::ErrorKind::PermissionDenied => MicError::Refused,
        _ => MicError::Missing,
    }
}

/// Writes interleaved 16-bit PCM. Whisper can read this form.
fn write_wav(path: &Path, sample_rate: u32, channels: u16, samples: &[i16]) -> io::Result<()> {
    let data_len = (samples.len() * 2) as u32;
    let mut file = File::create(path)?;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + data_len).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&channels.to_le_bytes())?;
    file.write_all(&sample_rate.to_le_bytes())?;
    let byte_rate = sample_rate * u32::from(channels) * 2;
    file.write_all(&byte_rate.to_le_bytes())?;
    file.write_all(&(channels * 2).to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_len.to_le_bytes())?;
    for sample in samples {
        file.write_all(&sample.to_le_bytes())?;
    }
    Ok(())
}
