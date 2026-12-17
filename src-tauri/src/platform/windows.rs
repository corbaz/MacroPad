//! Audio control on Windows through WASAPI.

use super::{scalar_from_steps, steps_from_scalar, AudioState, OutputDevice, SystemAudio};
use std::io::{Error, ErrorKind};
use windows::core::{PCWSTR, PWSTR, Result};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::*;
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

/// COM objects are not `Send`, so the state holds nothing and every call creates
/// its own enumerator. Creating one is cheap.
pub struct PlatformAudio;

/// Name of the event emitted to the UI whenever the audio state changes.
const CLSCTX_ALL_VALUE: CLSCTX = CLSCTX_ALL;

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe {
        // Every thread that talks to COM must initialise it. This is idempotent, and
        // the single-threaded apartment is the mode the window system expects.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL_VALUE)
    }
}

fn io_err(context: &str, error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Other, format!("{context}: {error}"))
}

fn pwstr_to_string(value: PWSTR) -> String {
    unsafe { value.to_string().unwrap_or_default() }
}

/// Reads a `VT_LPWSTR` property value, such as a device friendly name.
fn propvariant_to_string(value: &windows::Win32::System::Com::StructuredStorage::PROPVARIANT) -> Option<String> {
    const VT_LPWSTR: u16 = 31;
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        if inner.vt.0 != VT_LPWSTR || inner.Anonymous.pwszVal.is_null() {
            return None;
        }
        inner.Anonymous.pwszVal.to_string().ok()
    }
}

/// Reports whether a window of this application is in the foreground.
///
/// Windows reports a focus loss when focus moves into the panel's own web
/// content, because that content lives in a child window. Asking the system
/// who is in the foreground tells the two cases apart.
pub fn app_is_foreground() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return false;
        }
        let mut process_id = 0u32;
        GetWindowThreadProcessId(foreground, Some(&mut process_id));
        process_id == std::process::id()
    }
}

impl PlatformAudio {
    pub fn new() -> std::io::Result<Self> {
        // Fails when the audio service is unavailable.
        enumerator().map_err(|e| io_err("audio service unavailable", e))?;
        Ok(Self)
    }

    unsafe fn default_endpoint() -> Result<IMMDevice> {
        enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)
    }

    unsafe fn endpoint_volume() -> Result<IAudioEndpointVolume> {
        Self::default_endpoint()?.Activate(CLSCTX_ALL, None)
    }
}

impl SystemAudio for PlatformAudio {
    fn state(&self) -> std::io::Result<AudioState> {
        unsafe {
            let default_id = Self::default_endpoint()
                .and_then(|d| d.GetId())
                .map(pwstr_to_string)
                .unwrap_or_default();

            let endpoints = enumerator()
                .and_then(|e| e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE))
                .map_err(|e| io_err("could not list audio outputs", e))?;
            let count = endpoints.GetCount().map_err(|e| io_err("could not count audio outputs", e))?;
            let mut outputs = Vec::new();
            for index in 0..count {
                let Ok(device) = endpoints.Item(index) else { continue };
                let Ok(raw_id) = device.GetId() else { continue };
                let id = pwstr_to_string(raw_id);
                let name = device
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|store: IPropertyStore| store.GetValue(&PKEY_Device_FriendlyName))
                    .ok()
                    .and_then(|value| propvariant_to_string(&value))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| id.clone());
                outputs.push(OutputDevice { is_default: id == default_id, id, name });
            }

            // The default endpoint may be missing when no output is connected.
            let (steps, muted) = Self::endpoint_volume()
                .and_then(|volume| {
                    let scalar = volume.GetMasterVolumeLevelScalar()?;
                    let muted = volume.GetMute()?;
                    Ok((steps_from_scalar(scalar), muted.as_bool()))
                })
                .unwrap_or((0, false));

            Ok(AudioState { steps, muted, outputs })
        }
    }

    fn set_steps(&self, steps: u8) -> std::io::Result<()> {
        unsafe {
            let volume = Self::endpoint_volume().map_err(|e| io_err("no audio output is available", e))?;
            volume
                .SetMasterVolumeLevelScalar(scalar_from_steps(steps), std::ptr::null())
                .map_err(|e| io_err("could not set the volume", e))
        }
    }

    fn set_muted(&self, muted: bool) -> std::io::Result<()> {
        unsafe {
            let volume = Self::endpoint_volume().map_err(|e| io_err("no audio output is available", e))?;
            volume.SetMute(muted, std::ptr::null()).map_err(|e| io_err("could not change mute", e))
        }
    }

    fn set_default_output(&self, id: &str) -> std::io::Result<()> {
        set_default_endpoint(id)
    }
}

/// Switches the default output device.
///
/// Windows exposes no documented API for this. Every application that does it
/// (SoundSwitch, EarTrumpet) calls the undocumented `IPolicyConfig` interface,
/// defined here with the vtable layout it has had since Windows 7.
// The interface method names must match the COM interface, so snake case is not used.
#[allow(non_snake_case)]
fn set_default_endpoint(id: &str) -> std::io::Result<()> {
    #[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    unsafe trait IPolicyConfig: windows::core::IUnknown {
        fn GetMixFormat(&self, device: PCWSTR, format: *mut *mut std::ffi::c_void) -> Result<()>;
        fn GetDeviceFormat(&self, device: PCWSTR, _flags: i32, format: *mut *mut std::ffi::c_void) -> Result<()>;
        fn ResetDeviceFormat(&self, device: PCWSTR) -> Result<()>;
        fn SetDeviceFormat(&self, device: PCWSTR, _old: *mut std::ffi::c_void, new: *mut std::ffi::c_void) -> Result<()>;
        fn SetProcessingFormat(&self, device: PCWSTR, format: *mut std::ffi::c_void) -> Result<()>;
        fn GetShareMode(&self, device: PCWSTR, mode: *mut std::ffi::c_void) -> Result<()>;
        fn SetShareMode(&self, device: PCWSTR, mode: *mut std::ffi::c_void) -> Result<()>;
        fn GetPropertyValue(&self, device: PCWSTR, key: *const std::ffi::c_void, value: *mut std::ffi::c_void) -> Result<()>;
        fn SetPropertyValue(&self, device: PCWSTR, key: *const std::ffi::c_void, value: *mut std::ffi::c_void) -> Result<()>;
        fn SetDefaultEndpoint(&self, device: PCWSTR, role: i32) -> Result<()>;
        fn SetEndpointVisibility(&self, device: PCWSTR, visible: i32) -> Result<()>;
    }

    const POLICY_CONFIG_CLIENT: windows::core::GUID =
        windows::core::GUID::from_u128(0x870a_f99c_171d_4f9e_af0d_e63d_f40c_2bc9);

    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
            .map_err(|e| io_err("policy configuration unavailable", e))?;
        let device: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
        // Apply to the three audio roles: console, multimedia and communications.
        for role in 0..3 {
            policy
                .SetDefaultEndpoint(PCWSTR(device.as_ptr()), role)
                .map_err(|e| io_err("could not change the audio output", e))?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    /// Exercises the real Windows audio endpoints and leaves the volume as it found it.
    #[test]
    fn controls_the_real_audio_output() {
        let audio = PlatformAudio::new().unwrap();
        let before = audio.state().unwrap();
        if before.outputs.is_empty() {
            return;
        }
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
