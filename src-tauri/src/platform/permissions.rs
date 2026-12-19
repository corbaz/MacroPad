//! Permissions the system must grant before recording. Windows asks for none;
//! macOS asks the owner once per app for the microphone.

#[cfg(target_os = "macos")]
#[path = "permissions_macos.rs"]
mod platform;

#[cfg(target_os = "macos")]
pub use platform::microphone;

/// Whether the microphone may be recorded. Elsewhere it always may.
#[cfg(not(target_os = "macos"))]
pub fn microphone() -> Result<(), String> {
    Ok(())
}
