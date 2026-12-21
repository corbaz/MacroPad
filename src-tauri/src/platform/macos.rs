//! Audio control on macOS through CoreAudio.
//!
//! The CoreAudio C API is stable, so it is declared here directly instead of
//! relying on a binding crate whose names change between releases.

use super::{scalar_from_steps, steps_from_scalar, AudioState, AudioDevice, SystemAudio};
use std::io::{Error, ErrorKind};
use std::os::raw::{c_char, c_void};

type AudioObjectID = u32;
type OSStatus = i32;

#[repr(C)]
struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
struct AudioBuffer {
    number_channels: u32,
    data_byte_size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct AudioBufferList {
    number_buffers: u32,
    buffers: [AudioBuffer; 1],
}

const SCOPE_GLOBAL: u32 = four_cc(b"glob");
const SCOPE_OUTPUT: u32 = four_cc(b"outp");
const SCOPE_INPUT: u32 = four_cc(b"inpt");
/// `kAudioObjectPropertyElementMain`: the control for the whole device.
const ELEMENT_MAIN: u32 = 0;
const PROPERTY_NAME: u32 = four_cc(b"lnam");
const HARDWARE_DEVICES: u32 = four_cc(b"dev#");
const HARDWARE_DEFAULT_OUTPUT: u32 = four_cc(b"dOut");
const HARDWARE_DEFAULT_INPUT: u32 = four_cc(b"dIn ");
const DEVICE_STREAMS: u32 = four_cc(b"stm#");
const DEVICE_VOLUME: u32 = four_cc(b"volm");
const DEVICE_MUTE: u32 = four_cc(b"mute");
const DEVICE_STREAM_CONFIGURATION: u32 = four_cc(b"slay");

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

/// The audio system itself (`kAudioObjectSystemObject`): the object that
/// holds the device list and the default devices. Object 0 is "unknown".
const SYSTEM: AudioObjectID = 1;

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        object: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: *mut u32,
        data: *mut c_void,
    ) -> OSStatus;
    fn AudioObjectGetPropertyDataSize(
        object: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: *mut u32,
    ) -> OSStatus;
    fn AudioObjectSetPropertyData(
        object: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: u32,
        data: *const c_void,
    ) -> OSStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringGetCString(string: *const c_void, buffer: *mut c_char, buffer_size: isize, encoding: u32) -> bool;
    fn CFRelease(value: *const c_void);
}

/// Builds a CoreAudio four-character code such as `b"dOut"`.
const fn four_cc(code: &[u8; 4]) -> u32 {
    ((code[0] as u32) << 24) | ((code[1] as u32) << 16) | ((code[2] as u32) << 8) | code[3] as u32
}

pub struct PlatformAudio;

/// macOS lists a Bluetooth headset microphone as soon as the headset is on, so
/// there is nothing to connect.
pub fn connect_microphone(_id: &str) -> std::io::Result<()> {
    Ok(())
}

fn address(selector: u32, scope: u32, element: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { selector, scope, element }
}

fn io_err(context: &str, status: OSStatus) -> Error {
    Error::new(ErrorKind::Other, format!("{context} (CoreAudio status {status})"))
}

unsafe fn get<T>(object: AudioObjectID, selector: u32, scope: u32, element: u32, context: &str) -> std::io::Result<T> {
    let address = address(selector, scope, element);
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    let mut size = std::mem::size_of::<T>() as u32;
    let status = AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, value.as_mut_ptr().cast());
    if status != 0 {
        return Err(io_err(context, status));
    }
    Ok(value.assume_init())
}

unsafe fn get_array<T: Copy>(object: AudioObjectID, selector: u32, scope: u32, element: u32, context: &str) -> std::io::Result<Vec<T>> {
    let address = address(selector, scope, element);
    let mut size = 0u32;
    let status = AudioObjectGetPropertyDataSize(object, &address, 0, std::ptr::null(), &mut size);
    if status != 0 {
        return Err(io_err(context, status));
    }
    let mut items: Vec<T> = Vec::with_capacity(size as usize / std::mem::size_of::<T>());
    let status = AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, items.as_mut_ptr().cast());
    if status != 0 {
        return Err(io_err(context, status));
    }
    items.set_len(size as usize / std::mem::size_of::<T>());
    Ok(items)
}

unsafe fn set<T>(object: AudioObjectID, selector: u32, scope: u32, element: u32, value: &T, context: &str) -> std::io::Result<()> {
    let address = address(selector, scope, element);
    let status = AudioObjectSetPropertyData(
        object,
        &address,
        0,
        std::ptr::null(),
        std::mem::size_of::<T>() as u32,
        (value as *const T).cast(),
    );
    if status != 0 {
        return Err(io_err(context, status));
    }
    Ok(())
}

/// Reads a CoreAudio device name, which CoreAudio returns as a CFString.
unsafe fn device_name(device: AudioObjectID) -> Option<String> {
    let raw: *const c_void = get(device, PROPERTY_NAME, SCOPE_GLOBAL, ELEMENT_MAIN, "name").ok()?;
    if raw.is_null() {
        return None;
    }
    let mut buffer = vec![0 as c_char; 512];
    let copied = CFStringGetCString(raw, buffer.as_mut_ptr(), buffer.len() as isize, K_CF_STRING_ENCODING_UTF8);
    CFRelease(raw);
    if !copied {
        return None;
    }
    let bytes: Vec<u8> = buffer.iter().take_while(|byte| **byte != 0).map(|byte| *byte as u8).collect();
    String::from_utf8(bytes).ok()
}

/// Number of output channels of a device; a device without output streams is not an output.
unsafe fn output_channels(device: AudioObjectID) -> Option<u32> {
    channels(device, SCOPE_OUTPUT)
}

/// Number of channels a device has in `scope` (output or input), or `None` when
/// it has no streams in that direction.
unsafe fn channels(device: AudioObjectID, scope: u32) -> Option<u32> {
    let streams: Vec<AudioObjectID> = get_array(device, DEVICE_STREAMS, scope, ELEMENT_MAIN, "streams").ok()?;
    if streams.is_empty() {
        return None;
    }
    // A device can expose several streams; reserve room for the full list up front.
    const CAPACITY: usize = 4096;
    let mut storage = vec![0u8; CAPACITY];
    let mut size = CAPACITY as u32;
    let address = address(DEVICE_STREAM_CONFIGURATION, scope, ELEMENT_MAIN);
    let status = AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, storage.as_mut_ptr().cast());
    if status != 0 {
        return None;
    }
    let list = &*(storage.as_ptr() as *const AudioBufferList);
    let buffers = std::slice::from_raw_parts(list.buffers.as_ptr(), list.number_buffers as usize);
    Some(buffers.iter().map(|buffer| buffer.number_channels).sum())
}

fn default_output() -> std::io::Result<AudioObjectID> {
    unsafe { get(SYSTEM, HARDWARE_DEFAULT_OUTPUT, SCOPE_GLOBAL, ELEMENT_MAIN, "no audio output is available") }
}

/// Devices report one volume per channel; the panel shows their average.
/// Where a device keeps its volume: one control per channel (1 = left, 2 =
/// right), or a single control for the whole device, as the built-in
/// speakers of Apple silicon MacBooks have (no balance there).
fn volume_elements(device: AudioObjectID) -> std::io::Result<Vec<u32>> {
    let channels = unsafe { output_channels(device) }.ok_or_else(|| io_err("output has no channels", 0))?;
    let per_channel = unsafe { get::<f32>(device, DEVICE_VOLUME, SCOPE_OUTPUT, 1, "volume unavailable") }.is_ok();
    Ok(if per_channel { (1..=channels).collect() } else { vec![ELEMENT_MAIN] })
}

/// Whether the output is muted. CoreAudio keeps mute as a 32-bit number, on
/// the whole device or, on some devices, on the first channel.
fn output_muted(device: AudioObjectID) -> std::io::Result<bool> {
    unsafe { get::<u32>(device, DEVICE_MUTE, SCOPE_OUTPUT, ELEMENT_MAIN, "mute unavailable") }
        .or_else(|_| unsafe { get::<u32>(device, DEVICE_MUTE, SCOPE_OUTPUT, 1, "mute unavailable") })
        .map(|value| value != 0)
}

/// The volume of each channel, or the single volume of the whole device.
fn channel_volumes(device: AudioObjectID) -> std::io::Result<Vec<f32>> {
    volume_elements(device)?
        .into_iter()
        .map(|element| unsafe { get(device, DEVICE_VOLUME, SCOPE_OUTPUT, element, "volume unavailable") })
        .collect()
}

/// The master volume is the loudest channel; balance lowers the other one.
fn loudest(values: &[f32]) -> f32 {
    values.iter().copied().fold(0.0, f32::max)
}

/// Writes every channel volume for a master level and balance (channels 1 and
/// 2 are left and right; the whole-device control takes the master level).
fn set_channels(device: AudioObjectID, master: f32, balance: i8) -> std::io::Result<()> {
    let (left, right) = super::channel_levels(master, balance);
    for channel in volume_elements(device)? {
        let level = match channel {
            1 => left,
            2 => right,
            _ => master,
        };
        unsafe { set(device, DEVICE_VOLUME, SCOPE_OUTPUT, channel, &level, "could not set the volume")? };
    }
    Ok(())
}

impl PlatformAudio {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self)
    }
}

impl SystemAudio for PlatformAudio {
    fn state(&self) -> std::io::Result<AudioState> {
        let default_id = default_output().unwrap_or(0);
        let default_input: AudioObjectID =
            unsafe { get(SYSTEM, HARDWARE_DEFAULT_INPUT, SCOPE_GLOBAL, ELEMENT_MAIN, "no input") }.unwrap_or(0);
        let devices: Vec<AudioObjectID> =
            unsafe { get_array(SYSTEM, HARDWARE_DEVICES, SCOPE_GLOBAL, ELEMENT_MAIN, "could not list audio outputs")? };
        let mut outputs = Vec::new();
        let mut inputs = Vec::new();
        for device in devices {
            // One device (a headset) can be both an output and a microphone.
            if unsafe { output_channels(device) }.is_some() {
                let name = unsafe { device_name(device) }.unwrap_or_else(|| format!("Output {device}"));
                outputs.push(AudioDevice { id: device.to_string(), name, is_default: device == default_id });
            }
            if unsafe { channels(device, SCOPE_INPUT) }.is_some() {
                let name = unsafe { device_name(device) }.unwrap_or_else(|| format!("Input {device}"));
                inputs.push(AudioDevice { id: device.to_string(), name, is_default: device == default_input });
            }
        }

        let (steps, muted) = if default_id == 0 {
            (0, false)
        } else {
            let steps = channel_volumes(default_id).map(|volumes| steps_from_scalar(loudest(&volumes))).unwrap_or(0);
            let muted = output_muted(default_id).unwrap_or(false);
            (steps, muted)
        };
        let balance = channel_volumes(default_id)
            .ok()
            .filter(|volumes| volumes.len() >= 2)
            .map(|volumes| super::balance_from_levels(volumes[0], volumes[1]));
        let mic_steps = (default_input != 0)
            // Many microphones only expose the volume of their first channel.
            .then(|| {
                [ELEMENT_MAIN, 1]
                    .into_iter()
                    .find_map(|element| unsafe { get::<f32>(default_input, DEVICE_VOLUME, SCOPE_INPUT, element, "no mic volume") }.ok())
            })
            .flatten()
            .map(steps_from_scalar);
        let mut state = AudioState { steps, muted, outputs, inputs, balance, mic_steps };
            super::sort_devices(&mut state);
            Ok(state)
    }

    fn set_steps(&self, steps: u8) -> std::io::Result<()> {
        let device = default_output()?;
        let volumes = channel_volumes(device)?;
        // Keep the balance: both stereo channels follow the new volume in proportion.
        let balance = if volumes.len() >= 2 { super::balance_from_levels(volumes[0], volumes[1]) } else { 0 };
        set_channels(device, scalar_from_steps(steps), balance)
    }

    fn set_balance(&self, balance: i8) -> std::io::Result<()> {
        let device = default_output()?;
        let volumes = channel_volumes(device)?;
        if volumes.len() < 2 {
            return Err(io_err("balance needs a stereo output", 0));
        }
        set_channels(device, loudest(&volumes), balance)
    }

    fn set_mic_steps(&self, steps: u8) -> std::io::Result<()> {
        let device: AudioObjectID = unsafe { get(SYSTEM, HARDWARE_DEFAULT_INPUT, SCOPE_GLOBAL, ELEMENT_MAIN, "no microphone is available")? };
        let scalar = scalar_from_steps(steps);
        unsafe { set(device, DEVICE_VOLUME, SCOPE_INPUT, ELEMENT_MAIN, &scalar, "could not set the microphone volume") }
            .or_else(|_| unsafe { set(device, DEVICE_VOLUME, SCOPE_INPUT, 1, &scalar, "could not set the microphone volume") })
    }

    fn set_muted(&self, muted: bool) -> std::io::Result<()> {
        let device = default_output()?;
        let value = u32::from(muted);
        unsafe { set(device, DEVICE_MUTE, SCOPE_OUTPUT, ELEMENT_MAIN, &value, "could not change mute") }
            .or_else(|_| unsafe { set(device, DEVICE_MUTE, SCOPE_OUTPUT, 1, &value, "could not change mute") })
    }

    fn set_default_output(&self, id: &str) -> std::io::Result<()> {
        let device: AudioObjectID = id.parse().map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid output device"))?;
        unsafe { set(SYSTEM, HARDWARE_DEFAULT_OUTPUT, SCOPE_GLOBAL, ELEMENT_MAIN, &device, "could not change the audio output") }
    }

    fn set_default_input(&self, id: &str) -> std::io::Result<()> {
        let device: AudioObjectID = id.parse().map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid input device"))?;
        unsafe { set(SYSTEM, HARDWARE_DEFAULT_INPUT, SCOPE_GLOBAL, ELEMENT_MAIN, &device, "could not change the microphone") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_character_codes_match_the_coreaudio_constants() {
        assert_eq!(four_cc(b"dOut"), 0x644F_7574);
        assert_eq!(four_cc(b"glob"), 0x676C_6F62);
    }

    /// Exercises the real CoreAudio output and leaves the volume as it found it.
    ///
    /// Audio is not reachable from an SSH session on macOS; the check reports
    /// that plainly instead of pretending to have run.
    #[test]
    fn controls_the_real_audio_output() {
        let audio = PlatformAudio::new().unwrap();
        let report = super::super::audio_self_check(&audio).unwrap();
        eprintln!("{report}");
    }
}
