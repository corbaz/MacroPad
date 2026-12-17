//! Platform abstraction. Shared code only sees these traits and types.

pub mod launcher;

#[cfg(target_os = "windows")]
#[path = "windows.rs"]
pub mod sys;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
pub mod sys;

pub use sys::PlatformAudio;
pub use sys::app_is_foreground;

pub const VOLUME_STEPS: u8 = 10;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct AudioState {
    /// Master volume from 0 to `VOLUME_STEPS`.
    pub steps: u8,
    pub muted: bool,
    pub outputs: Vec<OutputDevice>,
}

/// Name of the event emitted to the UI whenever the audio state changes.
pub const AUDIO_CHANGED_EVENT: &str = "pad://audio-changed";

/// Converts a 0.0–1.0 scalar into whole steps, so 0.46 becomes 5.
pub fn steps_from_scalar(scalar: f32) -> u8 {
    (scalar.clamp(0.0, 1.0) * f32::from(VOLUME_STEPS)).round() as u8
}

/// Converts whole steps into a 0.0–1.0 scalar.
pub fn scalar_from_steps(steps: u8) -> f32 {
    f32::from(steps.min(VOLUME_STEPS)) / f32::from(VOLUME_STEPS)
}

pub trait SystemAudio {
    fn state(&self) -> std::io::Result<AudioState>;
    fn set_steps(&self, steps: u8) -> std::io::Result<()>;
    fn set_muted(&self, muted: bool) -> std::io::Result<()>;
    fn set_default_output(&self, id: &str) -> std::io::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_round_to_the_nearest_value() {
        assert_eq!(steps_from_scalar(0.0), 0);
        assert_eq!(steps_from_scalar(0.46), 5);
        assert_eq!(steps_from_scalar(0.44), 4);
        assert_eq!(steps_from_scalar(1.0), 10);
        assert_eq!(steps_from_scalar(1.7), 10);
    }

    #[test]
    fn steps_and_scalars_invert_each_other() {
        for steps in 0..=VOLUME_STEPS {
            assert_eq!(steps_from_scalar(scalar_from_steps(steps)), steps);
        }
        assert_eq!(scalar_from_steps(99), 1.0);
    }
}
