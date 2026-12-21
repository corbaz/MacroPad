//! Audio control on Windows through WASAPI.

use super::{scalar_from_steps, steps_from_scalar, AudioState, AudioDevice, SystemAudio};
use std::io::{Error, ErrorKind};
use windows::core::{GUID, PCWSTR, PWSTR, Result};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0_0, KSPROPERTY_TYPE_GET};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::*;
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

/// COM objects are not `Send`, so the state holds nothing and every call creates
/// its own enumerator. Creating one is cheap.
pub struct PlatformAudio;

/// The output volume and mute act on, when not the default one.
static CONTROLLED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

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
        let controlled = CONTROLLED.lock().ok().and_then(|id| id.clone());
        let device = match controlled {
            Some(id) => {
                let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
                enumerator()?.GetDevice(PCWSTR(wide.as_ptr()))?
            }
            None => Self::default_endpoint()?,
        };
        device.Activate(CLSCTX_ALL, None)
    }

    unsafe fn mic_volume() -> Result<IAudioEndpointVolume> {
        enumerator()?.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

impl SystemAudio for PlatformAudio {
    fn state(&self) -> std::io::Result<AudioState> {
        unsafe {
            let outputs = devices(eRender).map_err(|e| io_err("could not list audio outputs", e))?;
            // A machine without a microphone still has working outputs.
            let inputs = devices(eCapture).unwrap_or_default();

            // The default endpoint may be missing when no output is connected.
            let (steps, muted) = Self::endpoint_volume()
                .and_then(|volume| {
                    let scalar = volume.GetMasterVolumeLevelScalar()?;
                    let muted = volume.GetMute()?;
                    Ok((steps_from_scalar(scalar), muted.as_bool()))
                })
                .unwrap_or((0, false));

            let balance = Self::endpoint_volume()
                .and_then(|volume| {
                    if volume.GetChannelCount()? < 2 {
                        return Ok(None);
                    }
                    Ok(Some(super::balance_from_levels(volume.GetChannelVolumeLevelScalar(0)?, volume.GetChannelVolumeLevelScalar(1)?)))
                })
                .unwrap_or(None);
            let mic_steps = Self::mic_volume().and_then(|volume| volume.GetMasterVolumeLevelScalar()).ok().map(steps_from_scalar);
            let mut state = AudioState { steps, muted, outputs, inputs, balance, mic_steps };
            super::sort_devices(&mut state);
            Ok(state)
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

    fn set_default_input(&self, id: &str) -> std::io::Result<()> {
        // A headset microphone Windows left disconnected is connected first.
        connect_microphone(id)?;
        // A recording device id carries its own direction, so the same call applies.
        set_default_endpoint(id)
    }

    fn set_balance(&self, balance: i8) -> std::io::Result<()> {
        unsafe {
            let volume = Self::endpoint_volume().map_err(|e| io_err("no audio output is available", e))?;
            if volume.GetChannelCount().map_err(|e| io_err("could not read the channels", e))? < 2 {
                return Err(io_err("balance needs a stereo output", "mono device"));
            }
            let master = volume.GetMasterVolumeLevelScalar().map_err(|e| io_err("could not read the volume", e))?;
            let (left, right) = super::channel_levels(master, balance);
            volume.SetChannelVolumeLevelScalar(0, left, std::ptr::null()).map_err(|e| io_err("could not set the balance", e))?;
            volume.SetChannelVolumeLevelScalar(1, right, std::ptr::null()).map_err(|e| io_err("could not set the balance", e))
        }
    }

    fn control_output(&self, id: Option<&str>) {
        if let Ok(mut controlled) = CONTROLLED.lock() {
            *controlled = id.map(str::to_string);
        }
    }

    fn set_mic_steps(&self, steps: u8) -> std::io::Result<()> {
        unsafe {
            let volume = Self::mic_volume().map_err(|e| io_err("no microphone is available", e))?;
            volume
                .SetMasterVolumeLevelScalar(scalar_from_steps(steps), std::ptr::null())
                .map_err(|e| io_err("could not set the microphone volume", e))
        }
    }
}

/// Groups the endpoints of one physical device: a Bluetooth headset's stereo
/// output and its hands-free microphone share it.
const PKEY_DEVICE_CONTAINER_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x8c7e_d206_3f8a_4827_b3ab_ae9e_1fae_fc6c), pid: 2 };

unsafe fn container(device: &IMMDevice) -> Option<GUID> {
    const VT_CLSID: u16 = 72;
    let value = device.OpenPropertyStore(STGM_READ).ok()?.GetValue(&PKEY_DEVICE_CONTAINER_ID).ok()?;
    let inner = &value.Anonymous.Anonymous;
    (inner.vt.0 == VT_CLSID && !inner.Anonymous.puuid.is_null()).then(|| *inner.Anonymous.puuid)
}

/// The driver device behind an endpoint, and its id.
unsafe fn driver(device: &IMMDevice) -> Result<(IMMDevice, String)> {
    let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None)?;
    let raw = topology.GetConnector(0)?.GetDeviceIdConnectedTo()?;
    let id = pwstr_to_string(raw);
    CoTaskMemFree(Some(raw.0 as *const _));
    let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    Ok((enumerator()?.GetDevice(PCWSTR(wide.as_ptr()))?, id))
}

/// A Bluetooth headset carries its microphone in the hands-free profile, which
/// Windows often leaves disconnected while the stereo profile plays: the
/// microphone then shows as unplugged although the headset is on. It counts as
/// available when the headset's output is playing.
unsafe fn sleeping_headset_mic(device: &IMMDevice, playing: &[GUID]) -> bool {
    container(device).is_some_and(|id| playing.contains(&id))
        && driver(device).is_ok_and(|(_, id)| id.to_ascii_lowercase().contains("bthhfenum"))
}

/// Asks the Bluetooth driver to connect the hands-free profile again, the call
/// behind "Connect" in the classic Sound control panel.
unsafe fn reconnect(device: &IMMDevice) -> Result<()> {
    const KSPROPSETID_BT_AUDIO: GUID = GUID::from_u128(0x7fa0_6c40_b8f6_4c7e_8556_e8c3_3a12_e54d);
    const KSPROPERTY_ONESHOT_RECONNECT: u32 = 0;
    let control: IKsControl = driver(device)?.0.Activate(CLSCTX_ALL, None)?;
    let mut property = KSIDENTIFIER::default();
    property.Anonymous.Anonymous =
        KSIDENTIFIER_0_0 { Set: KSPROPSETID_BT_AUDIO, Id: KSPROPERTY_ONESHOT_RECONNECT, Flags: KSPROPERTY_TYPE_GET };
    let mut returned = 0;
    control.KsProperty(&property, std::mem::size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut returned)
}

/// Connects a microphone that is listed but not yet connected, and waits until
/// Windows reports it ready. An active microphone is left alone.
pub fn connect_microphone(id: &str) -> std::io::Result<()> {
    unsafe {
        let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        let device = enumerator()
            .and_then(|e| e.GetDevice(PCWSTR(wide.as_ptr())))
            .map_err(|e| io_err("microphone not found", e))?;
        let active = |device: &IMMDevice| device.GetState().is_ok_and(|state| state == DEVICE_STATE_ACTIVE);
        if active(&device) {
            return Ok(());
        }
        reconnect(&device).map_err(|e| io_err("could not connect the headset microphone", e))?;
        for _ in 0..50 {
            if active(&device) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Err(io_err("the headset microphone did not connect", "is the headset on and paired?"))
    }
}

/// Lists the devices of one direction (`eRender` for outputs, `eCapture` for
/// microphones) and marks the system default. Microphones include the ones of
/// Bluetooth headsets Windows has not connected yet.
unsafe fn devices(flow: EDataFlow) -> Result<Vec<AudioDevice>> {
    let enumerator = enumerator()?;
    let default_id = enumerator
        .GetDefaultAudioEndpoint(flow, eConsole)
        .and_then(|d| d.GetId())
        .map(pwstr_to_string)
        .unwrap_or_default();
    let wanted = if flow == eCapture { DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0) } else { DEVICE_STATE_ACTIVE };
    let endpoints = enumerator.EnumAudioEndpoints(flow, wanted)?;
    let mut playing: Option<Vec<GUID>> = None;
    let mut list = Vec::new();
    for index in 0..endpoints.GetCount()? {
        let Ok(device) = endpoints.Item(index) else { continue };
        if device.GetState().is_ok_and(|state| state != DEVICE_STATE_ACTIVE) {
            // The containers of the outputs in use, read once and only when needed.
            let playing = playing.get_or_insert_with(|| active_containers(&enumerator, eRender));
            if !sleeping_headset_mic(&device, playing) {
                continue;
            }
        }
        let Ok(raw_id) = device.GetId() else { continue };
        let id = pwstr_to_string(raw_id);
        let name = device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store: IPropertyStore| store.GetValue(&PKEY_Device_FriendlyName))
            .ok()
            .and_then(|value| propvariant_to_string(&value))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| id.clone());
        list.push(AudioDevice { is_default: id == default_id, id, name });
    }
    Ok(list)
}

unsafe fn active_containers(enumerator: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<GUID> {
    let Ok(endpoints) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return Vec::new() };
    (0..endpoints.GetCount().unwrap_or(0))
        .filter_map(|index| endpoints.Item(index).ok())
        .filter_map(|device| container(&device))
        .collect()
}

/// Switches the default output device.
///
/// Windows exposes no documented API for this. Every application that does it
/// (SoundSwitch, EarTrumpet) calls the undocumented `IPolicyConfig` interface,
/// defined here with the vtable layout it has had since Windows 7. The method
/// order is the contract: every slot must be declared, used or not.
// The interface method names must match the COM interface, so snake case is not used.
#[allow(non_snake_case)]
fn set_default_endpoint(id: &str) -> std::io::Result<()> {
    #[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    unsafe trait IPolicyConfig: windows::core::IUnknown {
        fn GetMixFormat(&self, device: PCWSTR, format: *mut *mut std::ffi::c_void) -> Result<()>;
        fn GetDeviceFormat(&self, device: PCWSTR, _flags: i32, format: *mut *mut std::ffi::c_void) -> Result<()>;
        fn ResetDeviceFormat(&self, device: PCWSTR) -> Result<()>;
        fn SetDeviceFormat(&self, device: PCWSTR, _old: *mut std::ffi::c_void, new: *mut std::ffi::c_void) -> Result<()>;
        fn GetProcessingPeriod(&self, device: PCWSTR, _flags: i32, default: *mut i64, minimum: *mut i64) -> Result<()>;
        fn SetProcessingPeriod(&self, device: PCWSTR, period: *mut i64) -> Result<()>;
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

    /// Re-selecting the current defaults goes through the same system call as a
    /// real switch without changing what the machine is using.
    #[test]
    fn balance_and_microphone_volume_round_trip() {
        let audio = PlatformAudio::new().unwrap();
        let before = audio.state().unwrap();
        // Writing back the current values changes nothing audible.
        match before.balance {
            Some(balance) => audio.set_balance(balance).unwrap(),
            // A mono output has no balance and must refuse one.
            None => assert!(audio.set_balance(0).is_err()),
        }
        if let Some(steps) = before.mic_steps {
            audio.set_mic_steps(steps).unwrap();
        }
        let after = audio.state().unwrap();
        // The volume itself is left out: the self-test running in parallel moves it.
        assert_eq!((after.balance, after.mic_steps), (before.balance, before.mic_steps));
        println!("balance {:?} mic {:?}", after.balance, after.mic_steps);
    }

    #[test]
    fn reselecting_the_default_devices_is_accepted() {
        let audio = PlatformAudio::new().unwrap();
        let before = audio.state().unwrap();
        if let Some(output) = before.outputs.iter().find(|d| d.is_default) {
            audio.set_default_output(&output.id).unwrap();
        }
        if let Some(input) = before.inputs.iter().find(|d| d.is_default) {
            audio.set_default_input(&input.id).unwrap();
        }
        let after = audio.state().unwrap();
        assert_eq!(after.outputs, before.outputs);
        assert_eq!(after.inputs, before.inputs);
    }

    #[test]
    fn lists_microphones_with_at_most_one_default() {
        let state = PlatformAudio::new().unwrap().state().unwrap();
        assert!(state.inputs.iter().filter(|device| device.is_default).count() <= 1);
        let output_ids: Vec<&str> = state.outputs.iter().map(|d| d.id.as_str()).collect();
        assert!(state.inputs.iter().all(|device| !output_ids.contains(&device.id.as_str())));
        eprintln!("{} microphone(s): {:?}", state.inputs.len(), state.inputs.iter().map(|d| &d.name).collect::<Vec<_>>());
    }

    /// Run by hand with a Bluetooth headset on whose microphone Windows left
    /// disconnected: it must be listed, and choosing it connects it.
    #[test]
    #[ignore]
    fn a_headset_microphone_left_disconnected_is_listed_and_connects() {
        let audio = PlatformAudio::new().unwrap();
        let before = audio.state().unwrap();
        let state = |id: &str| unsafe {
            let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
            enumerator().unwrap().GetDevice(PCWSTR(wide.as_ptr())).unwrap().GetState().unwrap()
        };
        let mic = before.inputs.iter().find(|d| state(&d.id) != DEVICE_STATE_ACTIVE).expect("no disconnected headset microphone listed");
        eprintln!("listed: {}", mic.name);
        connect_microphone(&mic.id).unwrap();
        assert_eq!(state(&mic.id), DEVICE_STATE_ACTIVE);
    }

    /// Exercises the real Windows audio endpoints and leaves the volume as it found it.
    #[test]
    fn controls_the_real_audio_output() {
        let audio = PlatformAudio::new().unwrap();
        let report = super::super::audio_self_check(&audio).unwrap();
        eprintln!("{report}");
    }
}

