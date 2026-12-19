//! macOS microphone permission. CoreAudio alone does not always make macOS ask:
//! without an answer the microphone records silence, so the app asks through
//! AVFoundation and says plainly when it is not allowed.

use block2::RcBlock;
use objc2::msg_send;
use objc2::runtime::{AnyClass, Bool};
use objc2_foundation::NSString;

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {}

/// AVAuthorizationStatus values.
const NOT_DETERMINED: isize = 0;
const AUTHORIZED: isize = 3;

/// Ok when the microphone may be recorded. The first time, macOS shows its
/// question and the recording waits for the next try; the answer is not
/// awaited here, since a command must not block while the dialog is open.
pub fn microphone() -> Result<(), String> {
    let Some(device) = AnyClass::get(c"AVCaptureDevice") else { return Ok(()) };
    // AVMediaTypeAudio.
    let audio = NSString::from_str("soun");
    let status: isize = unsafe { msg_send![device, authorizationStatusForMediaType: &*audio] };
    match status {
        AUTHORIZED => Ok(()),
        NOT_DETERMINED => {
            let answered = RcBlock::new(|_granted: Bool| {});
            unsafe {
                let _: () = msg_send![device, requestAccessForMediaType: &*audio, completionHandler: &*answered];
            }
            Err("Allow MacroPad to use the microphone in the dialog macOS shows, then record again.".into())
        }
        _ => Err("macOS does not let MacroPad use the microphone. Allow it in System Settings > Privacy & Security > Microphone, then record again.".into()),
    }
}
