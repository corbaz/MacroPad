//! Screen captures for empty keys: a video of the whole screen with the sound
//! playing on the chosen output, saved as MP4,
//! and a picture of a part of the screen the user selects, saved as PNG.
//!
//! The video is recorded by FFmpeg, which must be installed. The selection uses
//! the system tool: Snipping Tool on Windows, `screencapture` on macOS.

use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn io_err(context: &str, error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Other, format!("{context}: {error}"))
}

/// Finds FFmpeg on the PATH, or in the usual install folders.
fn ffmpeg() -> std::io::Result<PathBuf> {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let from_path = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).map(|dir| dir.join(name)).collect::<Vec<_>>())
        .unwrap_or_default();
    let usual = [r"C:\FFmpeg\bin\ffmpeg.exe", r"C:\Program Files\ffmpeg\bin\ffmpeg.exe", "/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"];
    from_path
        .into_iter()
        .chain(usual.iter().map(PathBuf::from))
        .find(|path| path.is_file())
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "recording the screen needs FFmpeg installed (ffmpeg.org)"))
}

/// A part of the desktop, in physical pixels: one screen.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The macOS screen recording permission, which FFmpeg inherits from MacroPad.
#[cfg(target_os = "macos")]
mod screen_access {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    /// Whether MacroPad may record the screen. When it may not, macOS is asked
    /// once to list MacroPad in its settings, where the owner can allow it.
    pub fn granted() -> bool {
        unsafe { CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() }
    }
}

/// Why FFmpeg stopped at once: its last message, and on macOS the permission
/// that is usually missing.
fn failure_message(status: &str, said: &str) -> String {
    let reason = said.lines().map(str::trim).filter(|line| !line.is_empty()).last().unwrap_or(status);
    let mut message = format!("FFmpeg could not record the screen: {reason}");
    if cfg!(target_os = "macos") {
        message.push_str(". Allow MacroPad in System Settings > Privacy & Security > Screen & System Audio Recording, then open MacroPad again.");
    }
    message
}

/// avfoundation numbers cameras before screens, so the main screen's number
/// depends on how many cameras there are; FFmpeg's device list tells.
#[cfg(target_os = "macos")]
fn main_screen_device() -> usize {
    let listing = ffmpeg()
        .and_then(|ffmpeg| Command::new(ffmpeg).args(["-hide_banner", "-f", "avfoundation", "-list_devices", "true", "-i", ""]).output())
        .map(|output| String::from_utf8_lossy(&output.stderr).into_owned())
        .unwrap_or_default();
    screen_device_in(&listing).unwrap_or(1)
}

#[cfg(not(target_os = "macos"))]
fn main_screen_device() -> usize {
    0
}

/// The number of "Capture screen 0" in an avfoundation device list.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn screen_device_in(listing: &str) -> Option<usize> {
    listing.lines().find(|line| line.ends_with("] Capture screen 0")).and_then(|line| {
        let number = line.trim_end_matches("] Capture screen 0");
        number.rsplit('[').next()?.parse().ok()
    })
}

/// What FFmpeg records from: the whole desktop, or one screen of it, without sound.
fn screen_input(area: Option<Area>) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if cfg!(target_os = "macos") {
        args.extend(["-f", "avfoundation", "-capture_cursor", "1", "-framerate", "30", "-i"].map(String::from));
        args.push(format!("{}:none", main_screen_device()));
        if let Some(area) = area {
            // avfoundation records the main screen; the area is cut from it.
            args.extend(["-filter:v".to_string(), format!("crop={}:{}:{}:{}", area.width, area.height, area.x.max(0), area.y.max(0))]);
        }
        return args;
    }
    args.extend(["-f", "gdigrab", "-framerate", "30"].map(String::from));
    if let Some(area) = area {
        args.extend([
            "-offset_x".to_string(),
            area.x.to_string(),
            "-offset_y".to_string(),
            area.y.to_string(),
            "-video_size".to_string(),
            format!("{}x{}", area.width, area.height),
        ]);
    }
    args.extend(["-i", "desktop"].map(String::from));
    args
}

fn ffmpeg_command() -> std::io::Result<Command> {
    let mut command = Command::new(ffmpeg()?);
    command.args(["-hide_banner", "-loglevel", "error", "-y"]).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

/// A 32-bit float WAV file.
pub fn wav(samples: &[f32], rate: u32, channels: u16) -> Vec<u8> {
    let data = (samples.len() * 4) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(channels) * 4).to_le_bytes());
    out.extend_from_slice(&(channels * 4).to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// A screen video being recorded. `stop` finishes the file.
pub struct ScreenRecorder {
    child: Child,
    path: PathBuf,
    video: PathBuf,
    sound: Option<super::capture::Mixer>,
}

impl ScreenRecorder {
    /// Starts recording the screen into `path`, an MP4 file: every screen, or
    /// only `area`. The sound is the microphone mixed with what the `outputs`
    /// (id and name) play; without any, the video is silent.
    pub fn start(path: &Path, area: Option<Area>, outputs: &[(&str, &str)]) -> std::io::Result<Self> {
        // Without the permission FFmpeg waits forever instead of failing.
        #[cfg(target_os = "macos")]
        if !screen_access::granted() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "macOS has not let MacroPad record the screen yet. Allow it in System Settings > Privacy & Security > Screen & System Audio Recording, then open MacroPad again.",
            ));
        }
        let video = path.with_extension("video.mp4");
        // FFmpeg's own messages say why the screen could not be opened.
        let log_path = path.with_extension("ffmpeg.log");
        let log = std::fs::File::create(&log_path).map_err(|e| io_err("could not start FFmpeg", e))?;
        let mut child = ffmpeg_command()?
            .stderr(log)
            .args(screen_input(area))
            // Even sizes and yuv420p keep the video playable everywhere.
            .args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| io_err("could not start FFmpeg", e))?;
        let sound = super::capture::Mixer::start(outputs, true).ok();
        // FFmpeg quits at once when it cannot open the screen.
        std::thread::sleep(Duration::from_millis(400));
        if let Some(status) = child.try_wait().map_err(|e| io_err("FFmpeg", e))? {
            let said = std::fs::read_to_string(&log_path).unwrap_or_default();
            let _ = std::fs::remove_file(&log_path);
            return Err(Error::new(ErrorKind::Other, failure_message(&status.to_string(), &said)));
        }
        let _ = std::fs::remove_file(&log_path);
        Ok(ScreenRecorder { child, path: path.to_path_buf(), video, sound })
    }

    /// Finishes the video, then joins the captured sound to it.
    pub fn stop(mut self) -> std::io::Result<()> {
        if let Some(stdin) = self.child.stdin.as_mut() {
            let _ = stdin.write_all(b"q");
            let _ = stdin.flush();
        }
        drop(self.child.stdin.take());
        let sound = self.sound.take();
        let wav_path = self.path.with_extension("sound.wav");
        let has_sound = match sound.and_then(super::capture::Mixer::finish) {
            Some(sound) => std::fs::write(&wav_path, wav(&sound.samples, sound.rate, sound.channels)).is_ok(),
            None => false,
        };
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if self.child.try_wait().map_err(|e| io_err("FFmpeg", e))?.is_some() {
                break;
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                return Err(Error::new(ErrorKind::TimedOut, "FFmpeg did not finish the video"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if !has_sound {
            return std::fs::rename(&self.video, &self.path);
        }
        let status = ffmpeg_command()?
            .arg("-i")
            .arg(&self.video)
            .arg("-i")
            .arg(&wav_path)
            .args(["-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-shortest"])
            .arg(&self.path)
            .status()
            .map_err(|e| io_err("could not add the sound", e))?;
        let _ = std::fs::remove_file(&wav_path);
        if status.success() {
            let _ = std::fs::remove_file(&self.video);
            Ok(())
        } else {
            // Keep the video even if the sound could not be joined.
            std::fs::rename(&self.video, &self.path)
        }
    }
}

impl Drop for ScreenRecorder {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
        }
    }
}

/// One screen: its monitor name and where it sits on the desktop.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Screen {
    pub name: String,
    pub area: Area,
    pub primary: bool,
}

/// The screens, main one first. Empty where they cannot be listed (macOS),
/// and then the whole desktop is recorded.
pub fn screens() -> Vec<Screen> {
    #[cfg(windows)]
    {
        let mut list = super::screens_windows::list();
        list.sort_by_key(|screen| (!screen.primary, screen.area.x, screen.area.y));
        list
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Whether the panel opens on the TV. On Windows the pad drives the TV it is
/// plugged into; on macOS it opens on the main screen.
#[cfg(windows)]
pub const PANEL_ON_TV: bool = true;
#[cfg(not(windows))]
pub const PANEL_ON_TV: bool = false;

/// The screen the panel opens on: one with "TV" as a word of its name when
/// `on_tv`, else the main screen, else the first one.
pub fn panel_screen(screens: &[Screen], on_tv: bool) -> Option<&Screen> {
    let is_tv = |screen: &&Screen| screen.name.split(|c: char| !c.is_alphanumeric()).any(|word| word.eq_ignore_ascii_case("tv"));
    let tv = if on_tv { screens.iter().find(is_tv) } else { None };
    tv.or_else(|| screens.iter().find(|screen| screen.primary)).or_else(|| screens.first())
}

/// Whether the system moves a dragged window only when it is dropped, drawing
/// an outline meanwhile: Windows with "Show window contents while dragging"
/// turned off. The panel has no frame, so that outline is invisible and the
/// app moves the panel itself.
pub fn drag_shows_outline() -> bool {
    #[cfg(windows)]
    {
        super::screens_windows::drag_shows_outline()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Where a window dragged by the pointer goes: it moves as far as the pointer
/// did since the drag began. Physical pixels.
pub fn dragged_to(window_start: (i32, i32), pointer_start: (f64, f64), pointer: (f64, f64)) -> (i32, i32) {
    let moved = |start: i32, from: f64, to: f64| start + (to - from).round() as i32;
    (moved(window_start.0, pointer_start.0, pointer.0), moved(window_start.1, pointer_start.1, pointer.1))
}

/// Top-left corner that centres a window of this size on the area.
pub fn centred(area: &Area, width: u32, height: u32) -> (i32, i32) {
    let offset = |space: u32, size: u32| (space.saturating_sub(size) / 2) as i32;
    (area.x + offset(area.width, width), area.y + offset(area.height, height))
}

/// The output that belongs to a screen: a TV or monitor that plays sound over
/// its cable shows up as an output named after it.
pub fn output_of<'a>(screen: &Screen, outputs: &'a [super::AudioDevice]) -> Option<&'a super::AudioDevice> {
    let name = screen.name.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    outputs.iter().find(|output| output.name.to_lowercase().contains(&name))
}

/// Lets the user select a part of the screen and saves it as a PNG in `path`.
/// Returns `Ok(false)` when the selection was cancelled.
pub fn capture_region(path: &Path) -> std::io::Result<bool> {
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("screencapture").args(["-i", "-x"]).arg(path).status().map_err(|e| io_err("screencapture", e))?;
        return Ok(status.success() && path.is_file());
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Snipping Tool puts the selection on the clipboard: wait for a new picture.
        let mut clipboard = arboard::Clipboard::new().map_err(|e| io_err("could not open the clipboard", e))?;
        let _ = clipboard.clear();
        Command::new("explorer.exe").arg("ms-screenclip:").spawn().map_err(|e| io_err("could not open the snipping tool", e))?;
        let deadline = Instant::now() + Duration::from_secs(90);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(250));
            if let Ok(image) = clipboard.get_image() {
                let picture = image::RgbaImage::from_raw(image.width as u32, image.height as u32, image.bytes.into_owned())
                    .ok_or_else(|| Error::new(ErrorKind::InvalidData, "the selection is not a picture"))?;
                picture.save(path).map_err(|e| io_err("could not save the picture", e))?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_screen_is_found_after_the_cameras() {
        let listing = "[AVFoundation indev @ 0x1] AVFoundation video devices:\n\
            [AVFoundation indev @ 0x1] [0] FaceTime HD Camera\n\
            [AVFoundation indev @ 0x1] [1] iPhone Camera\n\
            [AVFoundation indev @ 0x1] [2] Capture screen 0\n\
            [AVFoundation indev @ 0x1] [3] Capture screen 1\n";
        assert_eq!(screen_device_in(listing), Some(2));
        assert_eq!(screen_device_in("no devices"), None);
    }

    #[test]
    fn a_failed_start_reports_what_ffmpeg_said() {
        let message = failure_message("exit status: 1", "\n[avfoundation] Error opening input\nInput/output error\n\n");
        assert!(message.starts_with("FFmpeg could not record the screen: Input/output error"), "{message}");
        let silent = failure_message("exit status: 1", "");
        assert!(silent.starts_with("FFmpeg could not record the screen: exit status: 1"), "{silent}");
    }

    /// Records two seconds of the real screen. Run with `--ignored`.
    #[test]
    fn a_screen_finds_the_output_named_after_it() {
        let device = |name: &str| crate::platform::AudioDevice { id: name.into(), name: name.into(), is_default: false };
        let outputs = [device("Altavoces (G432 Gaming Headset)"), device("Beyond TV (3- High Definition Audio Device)")];
        let screen = |name: &str| Screen { name: name.into(), area: Area { x: 0, y: 0, width: 1, height: 1 }, primary: false };
        assert_eq!(output_of(&screen("Beyond TV"), &outputs).map(|o| o.id.as_str()), Some("Beyond TV (3- High Definition Audio Device)"));
        assert!(output_of(&screen("DELL P2419H"), &outputs).is_none());
        assert!(output_of(&screen(""), &outputs).is_none());
    }

    #[test]
    fn a_dragged_panel_moves_as_far_as_the_pointer() {
        assert_eq!(dragged_to((100, 200), (150.0, 210.0), (150.0, 210.0)), (100, 200));
        assert_eq!(dragged_to((100, 200), (150.0, 210.0), (400.5, 90.0)), (351, 80));
        // Onto a monitor left of or above the main one, at negative coordinates.
        assert_eq!(dragged_to((100, 200), (150.0, 210.0), (-900.0, -300.0)), (-950, -310));
    }

    #[test]
    fn the_panel_opens_on_the_tv_or_on_the_main_screen() {
        let screen = |name: &str, x: i32, primary: bool| Screen { name: name.into(), area: Area { x, y: 0, width: 1920, height: 1080 }, primary };
        let desk = [screen("HP N246v", 0, true), screen("Beyond TV", 1920, false), screen("", 3840, false)];
        assert_eq!(panel_screen(&desk, true).map(|s| s.name.as_str()), Some("Beyond TV"));
        assert_eq!(panel_screen(&desk, false).map(|s| s.name.as_str()), Some("HP N246v"));
        // "TV" must be a word of the name, and without a TV the main screen is used.
        let no_tv = [screen("DELL P2419H", 0, false), screen("TVS Monitor", 1920, false), screen("HP N246v", 3840, true)];
        assert_eq!(panel_screen(&no_tv, true).map(|s| s.name.as_str()), Some("HP N246v"));
        assert!(panel_screen(&[], true).is_none());
        // Centred on the screen, inside it.
        assert_eq!(centred(&desk[1].area, 780, 860), (1920 + 570, 110));
    }

    #[test]
    fn one_screen_is_cut_out_of_the_desktop() {
        let args = screen_input(Some(Area { x: -1920, y: 0, width: 1920, height: 1080 })).join(" ");
        if cfg!(windows) {
            assert!(args.contains("-offset_x -1920 -offset_y 0 -video_size 1920x1080 -i desktop"), "{args}");
        }
        assert!(!screen_input(None).join(" ").contains("offset"));
    }

    #[test]
    fn wav_header_describes_float_samples() {
        let file = wav(&[0.0, 0.5, -0.5, 1.0], 48_000, 2);
        assert_eq!(&file[0..4], b"RIFF");
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([file[20], file[21]]), 3);
        assert_eq!(u16::from_le_bytes([file[22], file[23]]), 2);
        assert_eq!(u32::from_le_bytes([file[24], file[25], file[26], file[27]]), 48_000);
        assert_eq!(u32::from_le_bytes([file[40], file[41], file[42], file[43]]), 16);
        assert_eq!(file.len(), 44 + 16);
    }

    #[test]
    #[ignore]
    fn records_the_real_screen() {
        let path = std::env::temp_dir().join("macropad-screen-test.mp4");
        use crate::platform::SystemAudio;
        let audio = crate::platform::PlatformAudio::new().unwrap().state().unwrap();
        let output = audio.outputs.iter().find(|d| d.is_default).unwrap();
        println!("sound from {}", output.name);
        let recorder = ScreenRecorder::start(&path, None, &[(&output.id, &output.name)]).unwrap();
        // Something must play for the sound to be captured.
        let (id, name) = (output.id.clone(), output.name.clone());
        std::thread::spawn(move || crate::platform::sound_test::play_on_output(&id, &name));
        std::thread::sleep(Duration::from_secs(2));
        recorder.stop().unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        println!("video {size} bytes");
        assert!(size > 10_000);
    }
}
