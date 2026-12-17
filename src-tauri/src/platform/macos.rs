//! Audio control on macOS through CoreAudio.
//!
//! The CoreAudio C API is stable, so it is declared here directly instead of
//! relying on a binding crate whose names change between releases.

use super::{scalar_from_steps, steps_from_scalar, AudioState, OutputDevice, SystemAudio};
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
const ELEMENT_MAIN: u32 = four_cc(b"main");
const PROPERTY_NAME: u32 = four_cc(b"lnam");
const HARDWARE_DEVICES: u32 = four_cc(b"dev#");
const HARDWARE_DEFAULT_OUTPUT: u32 = four_cc(b"dOut");
const DEVICE_STREAMS: u32 = four_cc(b"stm#");
const DEVICE_VOLUME: u32 = four_cc(b"volm");
const DEVICE_MUTE: u32 = four_cc(b"mute");
const DEVICE_STREAM_CONFIGURATION: u32 = four_cc(b"slay");

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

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
    let status = AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, std::ptr::null_mut());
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
    let streams: Vec<AudioObjectID> = get_array(device, DEVICE_STREAMS, SCOPE_OUTPUT, ELEMENT_MAIN, "streams").ok()?;
    if streams.is_empty() {
        return None;
    }
    // A device can expose several streams; reserve room for the full list up front.
    const CAPACITY: usize = 4096;
    let mut storage = vec![0u8; CAPACITY];
    let mut size = CAPACITY as u32;
    let address = address(DEVICE_STREAM_CONFIGURATION, SCOPE_OUTPUT, ELEMENT_MAIN);
    let status = AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, storage.as_mut_ptr().cast());
    if status != 0 {
        return None;
    }
    let list = &*(storage.as_ptr() as *const AudioBufferList);
    let buffers = std::slice::from_raw_parts(list.buffers.as_ptr(), list.number_buffers as usize);
    Some(buffers.iter().map(|buffer| buffer.number_channels).sum())
}

fn default_output() -> std::io::Result<AudioObjectID> {
    unsafe { get(0, HARDWARE_DEFAULT_OUTPUT, SCOPE_GLOBAL, ELEMENT_MAIN, "no audio output is available") }
}

/// Devices report one volume per channel; the panel shows their average.
fn channel_volumes(device: AudioObjectID) -> std::io::Result<Vec<f32>> {
    let channels = unsafe { output_channels(device) }.ok_or_else(|| io_err("output has no channels", 0))?;
    (1..=channels)
        .map(|channel| unsafe { get(device, DEVICE_VOLUME, SCOPE_OUTPUT, channel, "volume unavailable") })
        .collect()
}

fn mean(values: &[f32]) -> f32 {
    if values.is_empty() { 0.0 } else { values.iter().sum::<f32>() / values.len() as f32 }
}

impl PlatformAudio {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self)
    }
}

impl SystemAudio for PlatformAudio {
    fn state(&self) -> std::io::Result<AudioState> {
        let default_id = default_output().unwrap_or(0);
        let devices: Vec<AudioObjectID> =
            unsafe { get_array(0, HARDWARE_DEVICES, SCOPE_GLOBAL, ELEMENT_MAIN, "could not list audio outputs")? };
        let mut outputs = Vec::new();
        for device in devices {
            if unsafe { output_channels(device) }.is_none() {
                continue;
            }
            let name = unsafe { device_name(device) }.unwrap_or_else(|| format!("Output {device}"));
            outputs.push(OutputDevice { id: device.to_string(), name, is_default: device == default_id });
        }

        let (steps, muted) = if default_id == 0 {
            (0, false)
        } else {
            let steps = channel_volumes(default_id).map(|volumes| steps_from_scalar(mean(&volumes))).unwrap_or(0);
            let muted = unsafe { get(default_id, DEVICE_MUTE, SCOPE_OUTPUT, 1, "mute unavailable") }.unwrap_or(false);
            (steps, muted)
        };
        Ok(AudioState { steps, muted, outputs })
    }

    fn set_steps(&self, steps: u8) -> std::io::Result<()> {
        let device = default_output()?;
        let scalar = scalar_from_steps(steps);
        for channel in 1..=channel_volumes(device)?.len() as u32 {
            unsafe { set(device, DEVICE_VOLUME, SCOPE_OUTPUT, channel, &scalar, "could not set the volume")? };
        }
        Ok(())
    }

    fn set_muted(&self, muted: bool) -> std::io::Result<()> {
        let device = default_output()?;
        unsafe { set(device, DEVICE_MUTE, SCOPE_OUTPUT, 1, &muted, "could not change mute") }
    }

    fn set_default_output(&self, id: &str) -> std::io::Result<()> {
        let device: AudioObjectID = id.parse().map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid output device"))?;
        unsafe { set(0, HARDWARE_DEFAULT_OUTPUT, SCOPE_GLOBAL, ELEMENT_MAIN, &device, "could not change the audio output") }
    }
}

/// On macOS the window system tracks focus for the whole window, including its
/// web content, so the focus events the app receives can be trusted as they are.
pub fn app_is_foreground() -> bool {
    false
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
    #[test]
    fn controls_the_real_audio_output() {
        let audio = PlatformAudio::new().unwrap();
        let before = audio.state().unwrap();
        assert!(!before.outputs.is_empty(), "no audio output was found");
        assert_eq!(before.outputs.iter().filter(|device| device.is_default).count(), 1);

        let target = if before.steps == 4 { 6 } else { 4 };
        audio.set_steps(target).unwrap();
        assert_eq!(audio.state().unwrap().steps, target);

        audio.set_muted(!before.muted).unwrap();
        assert_eq!(audio.state().unwrap().muted, !before.muted);

        audio.set_muted(before.muted).unwrap();
        audio.set_steps(before.steps).unwrap();
        let after = audio.state().unwrap();
        assert_eq!((after.steps, after.muted), (before.steps, before.muted));
        assert_eq!(after.outputs, before.outputs);
    }
}
