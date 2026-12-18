//! Sound recordings for empty keys: the microphone mixed with what the chosen
//! output is playing, encoded as MP3.

use super::capture::Mixer;
use mp3lame_encoder::{Builder, FlushNoGap, InterleavedPcm, MonoPcm};
use std::io::{Error, ErrorKind};

fn io_err(context: &str, error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Other, format!("{context}: {error}"))
}

/// A recording in progress. `stop` ends it and returns the sound.
pub struct Recorder {
    mixer: Mixer,
}

impl Recorder {
    /// Starts recording the default microphone together with the sound the
    /// outputs (id and name) play.
    pub fn start(outputs: &[(&str, &str)]) -> std::io::Result<Self> {
        Ok(Recorder { mixer: Mixer::start(outputs, true)? })
    }

    /// Ends the recording and returns it as MP3 bytes.
    pub fn stop(self) -> std::io::Result<Vec<u8>> {
        let sound = self.mixer.finish().ok_or_else(|| Error::new(ErrorKind::Other, "nothing was heard: the recording is silent"))?;
        encode_mp3(&sound.samples, sound.rate, sound.channels)
    }
}

/// Encodes interleaved samples between -1 and 1, mono or stereo, as MP3.
pub fn encode_mp3(samples: &[f32], rate: u32, channels: u16) -> std::io::Result<Vec<u8>> {
    let stereo = channels >= 2;
    let mut builder = Builder::new().ok_or_else(|| Error::new(ErrorKind::Other, "the MP3 encoder is unavailable"))?;
    builder.set_num_channels(if stereo { 2 } else { 1 }).map_err(|e| io_err("MP3 channels", e))?;
    builder.set_sample_rate(rate).map_err(|e| io_err("MP3 sample rate", e))?;
    builder.set_brate(mp3lame_encoder::Bitrate::Kbps192).map_err(|e| io_err("MP3 bitrate", e))?;
    builder.set_quality(mp3lame_encoder::Quality::Good).map_err(|e| io_err("MP3 quality", e))?;
    let mut encoder = builder.build().map_err(|e| io_err("MP3 encoder", e))?;
    let mut out = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(samples.len()));
    let encoded = if stereo {
        let frames: Vec<f32> = samples.chunks(usize::from(channels)).flat_map(|frame| [frame[0], frame[1]]).collect();
        encoder.encode_to_vec(InterleavedPcm(&frames), &mut out)
    } else {
        encoder.encode_to_vec(MonoPcm(samples), &mut out)
    };
    encoded.map_err(|e| io_err("could not encode the recording", e))?;
    encoder.flush_to_vec::<FlushNoGap>(&mut out).map_err(|e| io_err("could not finish the recording", e))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: usize, channels: usize) -> Vec<f32> {
        (0..rate).flat_map(|i| std::iter::repeat((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5).take(channels)).collect()
    }

    #[test]
    fn a_tone_encodes_to_mp3_frames() {
        for channels in [1u16, 2] {
            let mp3 = encode_mp3(&tone(48_000, channels.into()), 48_000, channels).unwrap();
            // One second at 192 kbps is about 24 KB, and MP3 frames start with a sync word.
            assert!(mp3.len() > 15_000 && mp3.len() < 32_000, "{channels} channels: size {}", mp3.len());
            assert_eq!(mp3[0], 0xFF);
            assert_eq!(mp3[1] & 0xE0, 0xE0);
        }
    }
}
