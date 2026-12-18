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

/// What FFmpeg records from: the whole desktop, or one screen of it, without sound.
fn screen_input(area: Option<Area>) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if cfg!(target_os = "macos") {
        args.extend(["-f", "avfoundation", "-capture_cursor", "1", "-framerate", "30", "-i", "1:none"].map(String::from));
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
        let video = path.with_extension("video.mp4");
        let mut child = ffmpeg_command()?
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
            return Err(Error::new(ErrorKind::Other, format!("FFmpeg could not record the screen ({status})")));
        }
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
