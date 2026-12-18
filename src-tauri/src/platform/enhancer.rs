//! Runs the audio enhancer: takes the sound the system plays into the virtual
//! cable, processes it and plays it on the chosen device.
//!
//! The system's default output is set to the cable's playback side; the cable
//! hands the same sound to its recording side, which is captured here. The
//! cable is VB-Cable on Windows ("CABLE Input" and "CABLE Output") and
//! BlackHole on macOS (one device, "BlackHole 2ch", for both sides).

use crate::dsp::{Processor, Settings};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::io::{Error, ErrorKind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

/// Name the virtual cable gives its playback device, which becomes the system default.
#[cfg(not(target_os = "macos"))]
pub const CABLE_PLAYBACK: &str = "CABLE Input";
#[cfg(target_os = "macos")]
pub const CABLE_PLAYBACK: &str = "BlackHole";
/// Name of the cable's recording side, where the system sound comes out.
#[cfg(not(target_os = "macos"))]
pub const CABLE_RECORDING: &str = "CABLE Output";
#[cfg(target_os = "macos")]
pub const CABLE_RECORDING: &str = "BlackHole";
/// The cable to install, named in errors.
#[cfg(not(target_os = "macos"))]
pub const CABLE_PRODUCT: &str = "VB-Cable";
#[cfg(target_os = "macos")]
pub const CABLE_PRODUCT: &str = "BlackHole 2ch";

/// Sound kept waiting between capture and playback, in seconds. Less risks
/// gaps, more adds delay.
const TARGET_DELAY: f32 = 0.04;
const MAX_DELAY: f32 = 0.15;

fn io_err(context: &str, error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Other, format!("{context}: {error}"))
}

/// A running enhancer. Dropping it stops the sound processing.
pub struct Enhancer {
    stop: mpsc::Sender<()>,
    settings: Arc<Mutex<Settings>>,
    generation: Arc<AtomicU64>,
}

impl Enhancer {
    /// Starts processing towards the output with this id or name.
    pub fn start(settings: Settings, output_id: &str, output_name: &str) -> std::io::Result<Self> {
        let settings = Arc::new(Mutex::new(settings));
        let generation = Arc::new(AtomicU64::new(0));
        let (stop, stopped) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let (thread_settings, thread_generation) = (settings.clone(), generation.clone());
        let (id, name) = (output_id.to_string(), output_name.to_string());
        // Audio streams must stay on the thread that created them.
        std::thread::spawn(move || match run(&id, &name, thread_settings, thread_generation) {
            Ok(streams) => {
                let _ = ready.send(Ok(()));
                let _ = stopped.recv();
                drop(streams);
            }
            Err(error) => {
                let _ = ready.send(Err(error));
            }
        });
        started.recv().map_err(|e| io_err("the enhancer did not start", e))??;
        Ok(Enhancer { stop, settings, generation })
    }

    /// Applies new settings without interrupting the sound.
    pub fn update(&self, settings: Settings) {
        if let Ok(mut current) = self.settings.lock() {
            *current = settings;
            self.generation.fetch_add(1, Ordering::Release);
        }
    }
}

impl Drop for Enhancer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

fn name_of(device: &cpal::Device) -> String {
    device.description().map(|d| d.name().to_string()).unwrap_or_default()
}

fn find_output(id: &str, name: &str) -> Option<cpal::Device> {
    let devices: Vec<cpal::Device> = cpal::default_host().output_devices().ok()?.collect();
    let by_id = devices.iter().position(|device| device.id().map(|found| found.to_string().ends_with(id)).unwrap_or(false));
    let index = by_id.or_else(|| devices.iter().position(|device| name_of(device) == name))?;
    devices.into_iter().nth(index)
}

/// Stereo frames waiting to be played, and the capture rate they were taken at.
type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

fn run(id: &str, name: &str, settings: Arc<Mutex<Settings>>, generation: Arc<AtomicU64>) -> std::io::Result<(cpal::Stream, cpal::Stream)> {
    let host = cpal::default_host();
    let input = host
        .input_devices()
        .map_err(|e| io_err("could not list recording devices", e))?
        .find(|device| name_of(device).contains(CABLE_RECORDING))
        .ok_or_else(|| Error::new(ErrorKind::NotFound, format!("the virtual cable ({CABLE_PRODUCT}) is not installed")))?;
    let output = find_output(id, name).ok_or_else(|| Error::new(ErrorKind::NotFound, format!("{name} is not available")))?;

    let input_config = input.default_input_config().map_err(|e| io_err("the cable has no usable format", e))?;
    let output_config = output.default_output_config().map_err(|e| io_err("the output has no usable format", e))?;
    if input_config.sample_format() != cpal::SampleFormat::F32 || output_config.sample_format() != cpal::SampleFormat::F32 {
        return Err(Error::new(ErrorKind::Unsupported, "the devices do not use floating-point sound"));
    }
    let (in_rate, out_rate) = (input_config.sample_rate() as f32, output_config.sample_rate() as f32);
    let (in_channels, out_channels) = (input_config.channels() as usize, output_config.channels() as usize);

    let queue: Queue = Arc::new(Mutex::new(VecDeque::new()));
    let capture_queue = queue.clone();
    let capture = input
        .build_input_stream(
            input_config.config(),
            move |data: &[f32], _| {
                let Ok(mut queue) = capture_queue.lock() else { return };
                for frame in data.chunks(in_channels) {
                    let left = frame[0];
                    let right = *frame.get(1).unwrap_or(&left);
                    queue.push_back([left, right]);
                }
                // Too much waiting sound means growing delay: drop the oldest.
                let limit = (MAX_DELAY * in_rate) as usize;
                if queue.len() > limit {
                    let excess = queue.len() - (TARGET_DELAY * in_rate) as usize;
                    queue.drain(..excess);
                }
            },
            |error| eprintln!("enhancer capture error: {error}"),
            None,
        )
        .map_err(|e| io_err("could not record from the cable", e))?;

    let initial = settings.lock().map_err(|_| io_err("settings", "poisoned"))?.clone();
    let mut processor = Processor::new(&initial, out_rate);
    let mut seen = generation.load(Ordering::Acquire);
    // Playback walks the captured sound at the capture rate, so different rates
    // on each side are converted by linear interpolation.
    let step = in_rate / out_rate;
    let mut position = 0.0f32;
    let mut started = false;
    let playback = output
        .build_output_stream(
            output_config.config(),
            move |data: &mut [f32], _| {
                let current = generation.load(Ordering::Acquire);
                if current != seen {
                    if let Ok(settings) = settings.lock() {
                        processor = Processor::new(&settings, out_rate);
                    }
                    seen = current;
                }
                let Ok(mut queue) = queue.lock() else { return };
                // Wait for a little sound before starting, so playback does not stutter.
                if !started && queue.len() < (TARGET_DELAY * in_rate) as usize {
                    data.fill(0.0);
                    return;
                }
                started = true;
                for frame in data.chunks_mut(out_channels) {
                    let index = position as usize;
                    let (left, right) = match (queue.get(index), queue.get(index + 1)) {
                        (Some(a), Some(b)) => {
                            let t = position - index as f32;
                            (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
                        }
                        (Some(a), None) => (a[0], a[1]),
                        _ => (0.0, 0.0),
                    };
                    let (left, right) = processor.frame(left, right);
                    for (channel, sample) in frame.iter_mut().enumerate() {
                        *sample = match channel {
                            0 => left,
                            1 => right,
                            _ => 0.0,
                        };
                    }
                    if out_channels == 1 {
                        frame[0] = (left + right) / 2.0;
                    }
                    position += step;
                }
                let consumed = (position as usize).min(queue.len());
                queue.drain(..consumed);
                position -= consumed as f32;
            },
            |error| eprintln!("enhancer playback error: {error}"),
            None,
        )
        .map_err(|e| io_err("could not play on the output", e))?;

    capture.play().map_err(|e| io_err("could not start recording", e))?;
    playback.play().map_err(|e| io_err("could not start playback", e))?;
    Ok((capture, playback))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Starts the enhancer from the cable to the current default output without
    /// rerouting the system, so nothing is heard. Run with `--ignored`.
    #[test]
    #[ignore]
    fn starts_on_the_real_devices() {
        use crate::platform::SystemAudio;
        let audio = crate::platform::PlatformAudio::new().unwrap();
        let output = audio.state().unwrap().outputs.into_iter().find(|d| d.is_default).unwrap();
        let enhancer = Enhancer::start(Settings { enabled: true, ..Default::default() }, &output.id, &output.name).unwrap();
        enhancer.update(Settings { boost: 2.0, preset: "rock".into(), ..Default::default() });
        std::thread::sleep(std::time::Duration::from_millis(500));
        println!("enhancer ran on {}", output.name);
    }
}
