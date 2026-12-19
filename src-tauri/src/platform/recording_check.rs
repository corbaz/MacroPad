//! Checks every source a recording uses, from inside the app so the system
//! applies the app's own permissions: the microphone, the sound an output
//! plays and a short screen video. See `--check-recording`.

use super::capture::{active_rms, Capture, Source};
use cpal::traits::{DeviceTrait, HostTrait};
use std::path::Path;
use std::time::Duration;

/// Below this the captured sound counts as silence.
const SILENCE: f32 = 1e-4;

/// Runs the checks and returns one line per check.
pub fn run(folder: &Path) -> String {
    let mut lines = vec![format!("microphone permission: {:?}", super::permissions::microphone())];

    lines.push(match Capture::start(Source::Microphone) {
        Ok(capture) => {
            std::thread::sleep(Duration::from_secs(2));
            describe("microphone", &capture.finish().samples)
        }
        Err(error) => format!("microphone: failed: {error}"),
    });

    let output = cpal::default_host().default_output_device().and_then(|device| device.description().ok()).map(|d| d.name().to_string());
    let Some(output) = output else {
        lines.push("output: none".into());
        return lines.join("\n");
    };
    lines.push(match Capture::start(Source::Output(String::new(), output.clone())) {
        Ok(capture) => {
            std::thread::sleep(Duration::from_millis(300));
            let played = super::sound_test::play_on_output("", &output);
            let level = describe(&format!("output {output}"), &capture.finish().samples);
            format!("{level} (chime: {played:?})")
        }
        Err(error) => format!("output {output}: failed: {error}"),
    });

    let video = folder.join("recording-check.mp4");
    lines.push(match super::screen::ScreenRecorder::start(&video, None, &[("", output.as_str())]) {
        Ok(recorder) => {
            std::thread::sleep(Duration::from_millis(500));
            let _ = super::sound_test::play_on_output("", &output);
            std::thread::sleep(Duration::from_secs(2));
            match recorder.stop() {
                Ok(()) => format!("screen video: {} ({} bytes)", video.display(), std::fs::metadata(&video).map(|m| m.len()).unwrap_or(0)),
                Err(error) => format!("screen video: failed: {error}"),
            }
        }
        Err(error) => format!("screen video: failed: {error}"),
    });
    lines.join("\n")
}

fn describe(name: &str, samples: &[f32]) -> String {
    let level = active_rms(samples);
    let verdict = if level > SILENCE { "sound" } else { "SILENCE" };
    format!("{name}: {verdict}, {} samples, level {level:.5}", samples.len())
}
