//! Test sounds for one device, without changing the system defaults: a short
//! chime on an output, or a short recording from a microphone played back.
//!
//! cpal talks to WASAPI on Windows and CoreAudio on macOS, so this file has no
//! platform-specific code of its own.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::{Error, ErrorKind};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long the microphone test records.
pub const RECORD_SECONDS: f32 = 3.0;

fn io_err(context: &str, error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Other, format!("{context}: {error}"))
}

/// Finds a device by the id or name the panel shows. On Windows the cpal id is
/// the same endpoint id the panel uses; names are the fallback on macOS.
pub(crate) fn find(devices: impl Iterator<Item = cpal::Device>, id: &str, name: &str) -> Option<cpal::Device> {
    let devices: Vec<cpal::Device> = devices.collect();
    let by_id = devices.iter().position(|device| {
        device.id().map(|found| found.to_string().ends_with(id)).unwrap_or(false)
    });
    let by_name = || devices.iter().position(|device| device.description().map(|d| d.name() == name).unwrap_or(false));
    let index = by_id.or_else(by_name)?;
    devices.into_iter().nth(index)
}

/// Plays a short two-note chime on the given output.
pub fn play_on_output(id: &str, name: &str) -> std::io::Result<()> {
    let host = cpal::default_host();
    let devices = host.output_devices().map_err(|e| io_err("could not list outputs", e))?;
    let device = find(devices, id, name).ok_or_else(|| Error::new(ErrorKind::NotFound, format!("{name} is not available")))?;
    let config = device.default_output_config().map_err(|e| io_err("output has no usable format", e))?;
    let rate = config.sample_rate() as f32;
    play(&device, &config.config(), chime(rate))
}

/// Records from the given microphone, then plays the recording on the default output.
pub fn record_and_play_back(id: &str, name: &str) -> std::io::Result<()> {
    let host = cpal::default_host();
    let devices = host.input_devices().map_err(|e| io_err("could not list microphones", e))?;
    let device = find(devices, id, name).ok_or_else(|| Error::new(ErrorKind::NotFound, format!("{name} is not available")))?;
    let config = device.default_input_config().map_err(|e| io_err("microphone has no usable format", e))?.config();
    let channels = usize::from(config.channels);
    let input_rate = config.sample_rate as f32;

    let recorded = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sink = recorded.clone();
    let stream = device
        .build_input_stream::<f32, _, _>(
            config.clone(),
            move |data: &[f32], _| {
                if let Ok(mut samples) = sink.lock() {
                    samples.extend(to_mono(data, channels));
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| io_err("could not open the microphone", e))?;
    stream.play().map_err(|e| io_err("could not start recording", e))?;
    std::thread::sleep(Duration::from_secs_f32(RECORD_SECONDS));
    drop(stream);
    let voice = recorded.lock().map(|samples| samples.clone()).unwrap_or_default();
    if voice.is_empty() {
        return Err(Error::new(ErrorKind::Other, "the microphone sent no sound"));
    }

    let output = host.default_output_device().ok_or_else(|| Error::new(ErrorKind::NotFound, "no audio output"))?;
    let out_config = output.default_output_config().map_err(|e| io_err("output has no usable format", e))?;
    let out_rate = out_config.sample_rate() as f32;
    play(&output, &out_config.config(), resample(&normalize(&voice), input_rate, out_rate))
}

/// Plays mono samples on every channel of `device` and waits until they end.
fn play(device: &cpal::Device, config: &cpal::StreamConfig, samples: Vec<f32>) -> std::io::Result<()> {
    let channels = usize::from(config.channels);
    let seconds = samples.len() as f32 / config.sample_rate as f32;
    let mut position = 0usize;
    let stream = device
        .build_output_stream::<f32, _, _>(
            config.clone(),
            move |data: &mut [f32], _| {
                for frame in data.chunks_mut(channels) {
                    let value = samples.get(position).copied().unwrap_or(0.0);
                    position += 1;
                    frame.fill(value);
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| io_err("could not open the output", e))?;
    stream.play().map_err(|e| io_err("could not start playback", e))?;
    // A little extra time lets the device drain its buffer before the stream closes.
    std::thread::sleep(Duration::from_secs_f32(seconds + 0.25));
    Ok(())
}

/// Two soft notes (A5 then E6) with a short fade, about 0.6 seconds long.
fn chime(rate: f32) -> Vec<f32> {
    let note = |frequency: f32, length: f32| {
        let count = (rate * length) as usize;
        (0..count).map(move |index| {
            let t = index as f32 / rate;
            let fade = (1.0 - index as f32 / count as f32).powf(1.5);
            (std::f32::consts::TAU * frequency * t).sin() * 0.25 * fade
        })
    };
    note(880.0, 0.25).chain(note(1318.5, 0.35)).collect()
}

/// Averages interleaved channels into one.
pub(crate) fn to_mono(data: &[f32], channels: usize) -> Vec<f32> {
    data.chunks(channels.max(1)).map(|frame| frame.iter().sum::<f32>() / frame.len() as f32).collect()
}

/// Largest boost applied to a recording, so near-silence is not blown up into hiss.
const MAX_GAIN: f32 = 30.0;

/// Raises a recording so its loudest point reaches 0.8. Microphones record far
/// below full scale, and played back as they are they sound much quieter than
/// everything else at the same volume.
pub(crate) fn normalize(samples: &[f32]) -> Vec<f32> {
    let peak = samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak == 0.0 {
        return samples.to_vec();
    }
    let gain = (0.8 / peak).min(MAX_GAIN);
    samples.iter().map(|sample| sample * gain).collect()
}

/// Linear resampling from one rate to another; plenty for a voice check.
pub(crate) fn resample(samples: &[f32], from: f32, to: f32) -> Vec<f32> {
    if samples.is_empty() || from == to {
        return samples.to_vec();
    }
    let length = (samples.len() as f32 * to / from) as usize;
    (0..length)
        .map(|index| {
            let source = index as f32 * from / to;
            let base = source as usize;
            let next = (base + 1).min(samples.len() - 1);
            let weight = source - base as f32;
            samples[base] * (1.0 - weight) + samples[next] * weight
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chime_is_short_and_quiet() {
        let samples = chime(48_000.0);
        assert_eq!(samples.len(), 12_000 + 16_800);
        assert!(samples.iter().all(|sample| sample.abs() <= 0.25));
    }

    #[test]
    fn quiet_recordings_are_raised_to_a_clear_level() {
        let quiet = vec![0.02, -0.04, 0.01];
        let loud = normalize(&quiet);
        assert!((loud[1] + 0.8).abs() < 1e-6);
        assert!((loud[0] - 0.4).abs() < 1e-6);
        // Silence stays silence instead of amplifying noise without limit.
        assert_eq!(normalize(&[0.0, 0.0]), vec![0.0, 0.0]);
        let hiss = normalize(&[0.001, -0.001]);
        assert!(hiss.iter().all(|s| s.abs() <= 0.001 * MAX_GAIN + 1e-6));
    }

    #[test]
    fn stereo_is_mixed_to_mono() {
        assert_eq!(to_mono(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
        assert_eq!(to_mono(&[0.2, 0.4], 1), vec![0.2, 0.4]);
    }

    #[test]
    fn resampling_keeps_the_duration() {
        let one_second = vec![0.5; 44_100];
        let resampled = resample(&one_second, 44_100.0, 48_000.0);
        assert_eq!(resampled.len(), 48_000);
        assert!(resampled.iter().all(|sample| (sample - 0.5).abs() < 1e-6));
        assert_eq!(resample(&[0.1, 0.2], 48_000.0, 48_000.0), vec![0.1, 0.2]);
    }

    #[test]
    fn unknown_devices_are_reported() {
        let error = play_on_output("no-such-device", "No such device").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
    }
}
