//! Platform abstraction. Shared code only sees these traits and types.

pub mod drop_target;
pub mod enhancer;
pub mod icon;
pub mod launcher;
pub mod permissions;
pub mod capture;
pub mod closer;
pub mod recorder;
pub mod recording_check;
pub mod github_cli;
pub mod peer;
pub mod screen;
#[cfg(windows)]
pub mod screens_windows;
pub mod sound_test;

#[cfg(target_os = "windows")]
#[path = "windows.rs"]
pub mod sys;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
pub mod sys;

pub use sys::{connect_microphone, PlatformAudio};

pub const VOLUME_STEPS: u8 = 10;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct AudioState {
    /// Master volume from 0 to `VOLUME_STEPS`.
    pub steps: u8,
    pub muted: bool,
    pub outputs: Vec<AudioDevice>,
    /// Microphones and other recording devices.
    pub inputs: Vec<AudioDevice>,
    /// Left/right balance from `-BALANCE_RANGE` (left) to `BALANCE_RANGE` (right);
    /// `None` when the output is not stereo.
    pub balance: Option<i8>,
    /// Volume of the default microphone from 0 to `VOLUME_STEPS`, if there is one.
    pub mic_steps: Option<u8>,
}

/// Positions of the balance knob on each side of the centre.
pub const BALANCE_RANGE: i8 = 5;

/// Left and right channel levels for a master volume and a balance position:
/// the side the balance turns away from is lowered, the other keeps the volume.
pub fn channel_levels(master: f32, balance: i8) -> (f32, f32) {
    let balance = balance.clamp(-BALANCE_RANGE, BALANCE_RANGE);
    let cut = |toward: i8| master * (1.0 - f32::from(toward.max(0)) / f32::from(BALANCE_RANGE));
    (cut(balance), cut(-balance))
}

/// The balance position that produced these channel levels.
pub fn balance_from_levels(left: f32, right: f32) -> i8 {
    let master = left.max(right);
    if master <= f32::EPSILON {
        return 0;
    }
    let range = f32::from(BALANCE_RANGE);
    if right >= left {
        ((1.0 - left / master) * range).round() as i8
    } else {
        -((1.0 - right / master) * range).round() as i8
    }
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
    fn set_default_input(&self, id: &str) -> std::io::Result<()>;
    /// Sets the left/right balance of the default output, keeping its volume.
    fn set_balance(&self, balance: i8) -> std::io::Result<()>;
    /// Sets the volume of the default microphone.
    fn set_mic_steps(&self, steps: u8) -> std::io::Result<()>;
    /// Makes volume and mute act on this output instead of the default one,
    /// or on the default again with `None`. The enhancer uses it so the volume
    /// applies after its boost, on the device that is actually heard.
    fn control_output(&self, _id: Option<&str>) {}
}

/// Orders outputs and microphones by name, ignoring case, so the panel lists
/// them alphabetically on every platform.
pub fn sort_devices(state: &mut AudioState) {
    let key = |device: &AudioDevice| device.name.to_lowercase();
    state.outputs.sort_by_key(key);
    state.inputs.sort_by_key(key);
}

/// Sets the volume to `steps` (at most `VOLUME_STEPS`). Turning the volume while
/// muted also unmutes, the way a physical volume control does.
pub fn set_volume(audio: &impl SystemAudio, steps: u8) -> std::io::Result<()> {
    let muted = audio.state()?.muted;
    audio.set_steps(steps.min(VOLUME_STEPS))?;
    if muted {
        audio.set_muted(false)?;
    }
    Ok(())
}

/// Makes this output the default one and unmutes it: choosing an output means
/// the owner wants to hear it.
pub fn choose_output(audio: &impl SystemAudio, id: &str) -> std::io::Result<()> {
    audio.set_default_output(id)?;
    audio.set_muted(false)
}

/// Moves the volume up or down by `delta` steps, within 0 and `VOLUME_STEPS`.
/// Like `set_volume`, it unmutes.
pub fn step_volume(audio: &impl SystemAudio, delta: i8) -> std::io::Result<()> {
    let current = i16::from(audio.state()?.steps);
    let target = (current + i16::from(delta)).clamp(0, i16::from(VOLUME_STEPS)) as u8;
    set_volume(audio, target)
}

/// Exercises the real audio output and leaves the volume and mute state as it
/// found them. Returns a one-line report, or the reason the check could not run.
pub fn audio_self_check(audio: &impl SystemAudio) -> Result<String, String> {
    let before = audio.state().map_err(|e| format!("could not read the audio state: {e}"))?;
    if before.outputs.is_empty() {
        return Err("no audio output was found".to_string());
    }
    let defaults = before.outputs.iter().filter(|device| device.is_default).count();
    if defaults != 1 {
        return Err(format!("expected exactly one default output, found {defaults}"));
    }

    let target = if before.steps == 4 { 6 } else { 4 };
    audio.set_steps(target).map_err(|e| format!("could not set the volume: {e}"))?;
    let during = audio.state().map_err(|e| format!("could not read the audio state: {e}"))?;
    if during.steps != target {
        return Err(format!("volume was set to {target} but reads {}", during.steps));
    }

    audio.set_muted(!before.muted).map_err(|e| format!("could not change mute: {e}"))?;
    let muted = audio.state().map_err(|e| format!("could not read the audio state: {e}"))?.muted;
    if muted != !before.muted {
        return Err(format!("mute was set to {} but reads {}", !before.muted, muted));
    }

    audio.set_muted(before.muted).map_err(|e| format!("could not restore mute: {e}"))?;
    audio.set_steps(before.steps).map_err(|e| format!("could not restore the volume: {e}"))?;
    let after = audio.state().map_err(|e| format!("could not read the audio state: {e}"))?;
    if (after.steps, after.muted) != (before.steps, before.muted) {
        return Err(format!(
            "volume was {} / mute {} before the check and {} / {} after",
            before.steps, before.muted, after.steps, after.muted
        ));
    }
    if after.outputs != before.outputs {
        return Err("the list of audio outputs changed during the check".to_string());
    }

    let names: Vec<&str> = after.outputs.iter().map(|device| device.name.as_str()).collect();
    Ok(format!(
        "ok: {} output(s) [{}], volume {} -> {} -> {}, mute {} -> {} -> {}",
        names.len(),
        names.join("; "),
        before.steps,
        target,
        after.steps,
        before.muted,
        !before.muted,
        after.muted
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeAudio(RefCell<AudioState>);

    impl FakeAudio {
        fn new(steps: u8, muted: bool) -> Self {
            FakeAudio(RefCell::new(AudioState { steps, muted, outputs: Vec::new(), inputs: Vec::new(), balance: Some(0), mic_steps: None }))
        }
    }

    impl SystemAudio for FakeAudio {
        fn state(&self) -> std::io::Result<AudioState> {
            Ok(self.0.borrow().clone())
        }
        fn set_steps(&self, steps: u8) -> std::io::Result<()> {
            self.0.borrow_mut().steps = steps;
            Ok(())
        }
        fn set_muted(&self, muted: bool) -> std::io::Result<()> {
            self.0.borrow_mut().muted = muted;
            Ok(())
        }
        fn set_default_output(&self, _id: &str) -> std::io::Result<()> {
            Ok(())
        }
        fn set_default_input(&self, _id: &str) -> std::io::Result<()> {
            Ok(())
        }
        fn set_balance(&self, balance: i8) -> std::io::Result<()> {
            self.0.borrow_mut().balance = Some(balance);
            Ok(())
        }
        fn set_mic_steps(&self, steps: u8) -> std::io::Result<()> {
            self.0.borrow_mut().mic_steps = Some(steps);
            Ok(())
        }
    }

    #[test]
    fn balance_lowers_the_opposite_channel() {
        assert_eq!(channel_levels(0.8, 0), (0.8, 0.8));
        // Turned fully right: the left channel is silent, the right keeps the volume.
        assert_eq!(channel_levels(0.8, BALANCE_RANGE), (0.0, 0.8));
        let (left, right) = channel_levels(1.0, -2);
        assert!((right - 0.6).abs() < 1e-6);
        assert_eq!(left, 1.0);
        // Out-of-range positions are clamped.
        assert_eq!(channel_levels(0.5, 9), (0.0, 0.5));
    }

    #[test]
    fn balance_is_read_back_from_the_channels() {
        for balance in -BALANCE_RANGE..=BALANCE_RANGE {
            let (left, right) = channel_levels(0.7, balance);
            assert_eq!(balance_from_levels(left, right), balance);
        }
        // A silent output has no balance to report.
        assert_eq!(balance_from_levels(0.0, 0.0), 0);
    }

    #[test]
    fn devices_are_listed_alphabetically() {
        let device = |name: &str| AudioDevice { id: name.to_string(), name: name.to_string(), is_default: false };
        let mut state = AudioState {
            steps: 0,
            muted: false,
            outputs: vec![device("CABLE In"), device("altavoces"), device("Beyond TV")],
            inputs: vec![device("Micrófono"), device("Auriculares")],
            balance: None,
            mic_steps: None,
        };
        sort_devices(&mut state);
        let names = |list: &[AudioDevice]| list.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&state.outputs), ["altavoces", "Beyond TV", "CABLE In"]);
        assert_eq!(names(&state.inputs), ["Auriculares", "Micrófono"]);
    }

    #[test]
    fn stepping_the_volume_moves_one_step_and_stays_in_range() {
        let audio = FakeAudio::new(5, false);
        step_volume(&audio, 1).unwrap();
        assert_eq!(audio.state().unwrap().steps, 6);
        step_volume(&audio, -1).unwrap();
        step_volume(&audio, -1).unwrap();
        assert_eq!(audio.state().unwrap().steps, 4);

        let top = FakeAudio::new(10, false);
        step_volume(&top, 1).unwrap();
        assert_eq!(top.state().unwrap().steps, 10);
        let bottom = FakeAudio::new(0, false);
        step_volume(&bottom, -1).unwrap();
        assert_eq!(bottom.state().unwrap().steps, 0);
    }

    #[test]
    fn changing_the_volume_while_muted_unmutes() {
        let up = FakeAudio::new(3, true);
        step_volume(&up, 1).unwrap();
        assert_eq!((up.state().unwrap().steps, up.state().unwrap().muted), (4, false));

        let down = FakeAudio::new(3, true);
        step_volume(&down, -1).unwrap();
        assert_eq!((down.state().unwrap().steps, down.state().unwrap().muted), (2, false));

        let knob = FakeAudio::new(3, true);
        set_volume(&knob, 8).unwrap();
        assert_eq!((knob.state().unwrap().steps, knob.state().unwrap().muted), (8, false));
    }

    #[test]
    fn choosing_an_output_brings_its_sound_back() {
        // A muted output that is chosen plays at once: choosing it means
        // the owner wants to hear it.
        let audio = FakeAudio::new(4, true);
        choose_output(&audio, "tv").unwrap();
        assert_eq!((audio.state().unwrap().steps, audio.state().unwrap().muted), (4, false));
    }

    #[test]
    fn setting_the_volume_clamps_to_ten() {
        let audio = FakeAudio::new(3, false);
        set_volume(&audio, 42).unwrap();
        assert_eq!(audio.state().unwrap().steps, 10);
    }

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
