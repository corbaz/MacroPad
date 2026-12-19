//! Sound captured for recordings: the microphone, and what an output is playing
//! (loopback), mixed together so a recording holds both the voice and the sound
//! that was heard.
//!
//! cpal talks to WASAPI on Windows and CoreAudio on macOS. On macOS (14.2 and
//! later) capturing an output goes through a system audio tap, which needs the
//! usage descriptions in `Info.plist` and the owner's permission.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::{Error, ErrorKind};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

fn io_err(context: &str, error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Other, format!("{context}: {error}"))
}

/// Where a capture takes its sound from.
pub enum Source {
    /// The default microphone.
    Microphone,
    /// What the output with this id and name is playing.
    Output(String, String),
}

/// Captured sound: interleaved samples, their rate and channel count.
pub struct Sound {
    pub samples: Vec<f32>,
    pub rate: u32,
    pub channels: u16,
}

/// A capture in progress.
pub struct Capture {
    stop: mpsc::Sender<()>,
    samples: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    channels: u16,
}

impl Capture {
    pub fn start(source: Source) -> std::io::Result<Self> {
        let samples = Arc::new(Mutex::new(Vec::new()));
        let (stop, stopped) = mpsc::channel::<()>();
        let (ready, started) = mpsc::channel();
        let sink = samples.clone();
        // Audio streams must stay on the thread that created them.
        std::thread::spawn(move || {
            let opened = (|| {
                let host = cpal::default_host();
                let (device, config) = match &source {
                    Source::Microphone => {
                        let device = host.default_input_device().ok_or_else(|| Error::new(ErrorKind::NotFound, "no microphone is connected"))?;
                        let config = device.default_input_config().map_err(|e| io_err("the microphone has no usable format", e))?;
                        (device, config)
                    }
                    Source::Output(id, name) => {
                        let devices = host.output_devices().map_err(|e| io_err("could not list outputs", e))?;
                        let device = super::sound_test::find(devices, id, name).ok_or_else(|| Error::new(ErrorKind::NotFound, "the output is gone"))?;
                        let config = device.default_output_config().map_err(|e| io_err("the output has no usable format", e))?;
                        (device, config)
                    }
                };
                let config = config.config();
                let (rate, channels) = (config.sample_rate, config.channels);
                let begun = Instant::now();
                // An output sends nothing while it is silent: the gap is filled
                // with silence so the sound stays in step with the clock.
                let stream = device
                    .build_input_stream::<f32, _, _>(
                        config,
                        move |data: &[f32], _| {
                            let Ok(mut samples) = sink.lock() else { return };
                            let width = usize::from(channels);
                            let expected = (begun.elapsed().as_secs_f64() * f64::from(rate)) as usize * width;
                            let behind = expected.saturating_sub(samples.len() + data.len());
                            if behind > rate as usize / 10 * width {
                                let filled = samples.len() + behind - behind % width;
                                samples.resize(filled, 0.0);
                            }
                            samples.extend_from_slice(data);
                        },
                        |error| eprintln!("capture error: {error}"),
                        None,
                    )
                    .map_err(|e| io_err("could not capture the sound", e))?;
                stream.play().map_err(|e| io_err("could not capture the sound", e))?;
                Ok::<_, Error>((stream, rate, channels))
            })();
            match opened {
                Ok((stream, rate, channels)) => {
                    let _ = ready.send(Ok((rate, channels)));
                    let _ = stopped.recv();
                    drop(stream);
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            }
        });
        let (rate, channels) = started.recv().map_err(|e| io_err("the capture did not start", e))??;
        Ok(Capture { stop, samples, rate, channels })
    }

    /// Ends the capture and returns its sound.
    pub fn finish(self) -> Sound {
        let _ = self.stop.send(());
        std::thread::sleep(Duration::from_millis(100));
        let samples = self.samples.lock().map(|mut samples| std::mem::take(&mut *samples)).unwrap_or_default();
        Sound { samples, rate: self.rate, channels: self.channels }
    }
}

/// The microphone and one or more outputs captured side by side.
pub struct Mixer {
    microphone: Option<Capture>,
    outputs: Vec<Capture>,
}

impl Mixer {
    /// Starts every capture that can be opened; fails only when none can.
    pub fn start(outputs: &[(&str, &str)], with_microphone: bool) -> std::io::Result<Self> {
        let microphone = if with_microphone { Capture::start(Source::Microphone) } else { Err(Error::new(ErrorKind::NotFound, "no microphone wanted")) };
        let outputs: Vec<Capture> =
            outputs.iter().filter_map(|(id, name)| Capture::start(Source::Output(id.to_string(), name.to_string())).ok()).collect();
        if outputs.is_empty() {
            if let Err(error) = &microphone {
                return Err(Error::new(error.kind(), error.to_string()));
            }
        }
        Ok(Mixer { microphone: microphone.ok(), outputs })
    }

    /// Ends the captures and returns them mixed in stereo, or `None` when
    /// nothing but silence was captured.
    pub fn finish(self) -> Option<Sound> {
        let microphone = self.microphone.map(Capture::finish);
        let played = combine(self.outputs.into_iter().map(Capture::finish).collect());
        keep_sources(played.as_ref(), microphone.as_ref());
        mix(played, microphone)
    }
}

/// Adds the sound of several outputs into one stereo sound, at the rate of
/// the first that played something. Silent outputs are left out.
pub fn combine(outputs: Vec<Sound>) -> Option<Sound> {
    let mut playing = outputs.into_iter().filter(|sound| !is_silent(sound));
    let first = playing.next()?;
    let rate = first.rate;
    let mut total: Vec<[f32; 2]> = Vec::new();
    for sound in std::iter::once(first).chain(playing) {
        let width = usize::from(sound.channels.max(1));
        let channel = |index: usize| -> Vec<f32> {
            let samples: Vec<f32> = sound.samples.chunks(width).map(|frame| *frame.get(index).unwrap_or(&frame[0])).collect();
            super::sound_test::resample(&samples, sound.rate as f32, rate as f32)
        };
        let (left, right) = (channel(0), channel(1));
        if total.len() < left.len() {
            total.resize(left.len(), [0.0, 0.0]);
        }
        for (index, frame) in total.iter_mut().enumerate().take(left.len()) {
            frame[0] += left[index];
            frame[1] += right.get(index).copied().unwrap_or(left[index]);
        }
    }
    Some(Sound { samples: total.into_iter().flatten().collect(), rate, channels: 2 })
}

/// Keeps the last recording's two sources, unmixed, in the temp folder
/// (`macropad-last-played.wav`, `macropad-last-voice.wav`), to check a mix.
fn keep_sources(played: Option<&Sound>, voice: Option<&Sound>) {
    let dir = std::env::temp_dir();
    for (name, sound) in [("macropad-last-played.wav", played), ("macropad-last-voice.wav", voice)] {
        let path = dir.join(name);
        match sound {
            Some(sound) => {
                let _ = std::fs::write(path, super::screen::wav(&sound.samples, sound.rate, sound.channels));
            }
            None => {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn is_silent(sound: &Sound) -> bool {
    sound.samples.iter().all(|sample| sample.abs() < 1e-4)
}

/// Loudness of the parts that carry sound: pauses would make speech and
/// music look quieter than they are.
pub(crate) fn active_rms(samples: &[f32]) -> f32 {
    let (sum, count) = samples.iter().filter(|s| s.abs() > 0.01).fold((0.0f64, 0usize), |(sum, count), s| (sum + f64::from(s * s), count + 1));
    if count == 0 { 0.0 } else { (sum / count as f64).sqrt() as f32 }
}

#[cfg(test)]
fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()))
}

/// Loudness every recording is brought to (about -16 dBFS RMS).
const TARGET_RMS: f32 = 0.16;
/// How loud the voice sits against what was playing.
const VOICE_LEVEL: f32 = 1.0;
/// How far the played sound is lowered while someone speaks (about -6 dB).
const DUCK: f32 = 0.5;
/// Below this frequency a microphone picks up rumble and breath, not voice.
const VOICE_HIGH_PASS_HZ: f32 = 100.0;

/// Removes the low rumble under a voice with a one-pole high-pass filter.
fn high_pass(samples: &mut [f32], rate: u32, cutoff: f32) {
    let rc = 1.0 / (std::f32::consts::TAU * cutoff);
    let alpha = rc / (rc + 1.0 / rate as f32);
    let (mut previous_in, mut previous_out) = (0.0f32, 0.0f32);
    for sample in samples.iter_mut() {
        let out = alpha * (previous_out + *sample - previous_in);
        previous_in = *sample;
        previous_out = out;
        *sample = out;
    }
}

/// Power lines run at 50 Hz (most of the world) or 60 Hz (the Americas); a
/// headset cable picks that up as a steady hum with its harmonics.
const MAINS_FREQUENCIES: [f32; 2] = [50.0, 60.0];
/// Harmonics checked for hum, up to about 1 kHz.
const HUM_HARMONICS: u32 = 20;
/// A harmonic counts as hum when it is this much stronger in power (about
/// 6 dB) than the sound halfway to either neighbouring harmonic.
const HUM_PROMINENCE: f64 = 4.0;

/// Power of one frequency in each one-second block (Goertzel). Each block is
/// faded in and out (Hann window) so a strong tone does not spill into the
/// frequencies next to it.
fn tone_powers(samples: &[f32], rate: u32, frequency: f32) -> Vec<f64> {
    let coefficient = 2.0 * (std::f64::consts::TAU * f64::from(frequency) / f64::from(rate)).cos();
    samples
        .chunks(rate as usize)
        .map(|block| {
            let (mut s1, mut s2) = (0.0f64, 0.0f64);
            let step = std::f64::consts::TAU / block.len() as f64;
            for (index, &sample) in block.iter().enumerate() {
                let fade = 0.5 - 0.5 * (step * index as f64).cos();
                let s = f64::from(sample) * fade + coefficient * s1 - s2;
                s2 = s1;
                s1 = s;
            }
            s1 * s1 + s2 * s2 - coefficient * s1 * s2 + f64::MIN_POSITIVE
        })
        .collect()
}

/// Power of one frequency over the whole sound.
#[cfg(test)]
fn tone_power(samples: &[f32], rate: u32, frequency: f32) -> f64 {
    tone_powers(samples, rate, frequency).iter().sum()
}

/// Harmonics much weaker than the strongest one (30 dB) are left alone: they
/// are inaudible, and in near-silence any tone would seem to stand out.
const HUM_FLOOR: f64 = 1e-3;
/// Speech covers the hum while it lasts, so a harmonic is hum when it stands
/// out in at least this share of the seconds.
const HUM_SHARE: f64 = 1.0 / 3.0;

/// The harmonics of `base` that stand out from the sound around them, with
/// their total power.
fn hum_harmonics(samples: &[f32], rate: u32, base: f32) -> Vec<(f32, f64)> {
    (1..=HUM_HARMONICS)
        .map(|harmonic| base * harmonic as f32)
        .filter(|&frequency| frequency + base < rate as f32 / 2.0)
        .filter_map(|frequency| {
            let tone = tone_powers(samples, rate, frequency);
            let (below, above) = (tone_powers(samples, rate, frequency - base / 2.0), tone_powers(samples, rate, frequency + base / 2.0));
            let standing = (0..tone.len()).filter(|&block| tone[block] > below[block].max(above[block]) * HUM_PROMINENCE).count();
            (standing as f64 >= tone.len() as f64 * HUM_SHARE).then(|| (frequency, tone.iter().sum()))
        })
        .collect()
}

/// Removes a steady mains hum: finds which power-line frequency hums and cuts
/// each harmonic that stands out with a narrow notch, so the voice between
/// them is kept. Sound without hum is left untouched.
fn remove_hum(samples: &mut [f32], rate: u32) {
    let audible = |mut harmonics: Vec<(f32, f64)>| {
        let strongest = harmonics.iter().fold(0.0f64, |top, &(_, power)| top.max(power));
        harmonics.retain(|&(_, power)| power >= strongest * HUM_FLOOR);
        harmonics
    };
    let harmonics = MAINS_FREQUENCIES
        .iter()
        .map(|&base| audible(hum_harmonics(samples, rate, base)))
        .max_by_key(Vec::len)
        .unwrap_or_default();
    // One standing tone may be a held note; hum shows on several harmonics.
    if harmonics.len() < 2 {
        return;
    }
    for (frequency, _) in harmonics {
        // Wide enough to follow the power line drifting by a fraction of a hertz.
        let width = (frequency / 30.0).max(2.0);
        let w0 = std::f64::consts::TAU * f64::from(frequency) / f64::from(rate);
        let alpha = w0.sin() * f64::from(width / frequency) / 2.0;
        let (a0, cos) = (1.0 + alpha, w0.cos());
        let (b0, b1, a1, a2) = (1.0 / a0, -2.0 * cos / a0, -2.0 * cos / a0, (1.0 - alpha) / a0);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for sample in samples.iter_mut() {
            let x = f64::from(*sample);
            let y = b0 * x + b1 * x1 + b0 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            *sample = y as f32;
        }
    }
}

/// How much the voice is speaking at each sample, from 0 (silent) to 1. The
/// voice's level is followed over 20 ms; above the threshold it counts as
/// speech, and the result moves in 10 ms and settles back over 300 ms, so the
/// music does not pump between words.
fn speaking(voice: &[f32], rate: u32, threshold: f32) -> Vec<f32> {
    let level_speed = 1.0 - (-1.0 / (0.02 * rate as f32)).exp();
    let attack = 1.0 - (-1.0 / (0.01 * rate as f32)).exp();
    let release = 1.0 - (-1.0 / (0.3 * rate as f32)).exp();
    let (mut level, mut active) = (0.0f32, 0.0f32);
    voice
        .iter()
        .map(|sample| {
            level += (sample * sample - level) * level_speed;
            let target = if level.sqrt() > threshold { 1.0 } else { 0.0 };
            active += (target - active) * if target > active { attack } else { release };
            active
        })
        .collect()
}
/// Largest boost given to either side, so near-silence is not blown up into hiss.
const MAX_GAIN: f32 = 30.0;
/// Above this level peaks are rounded off instead of lowering everything.
const LIMIT_KNEE: f32 = 0.8;

/// Brings samples to a loudness, judged by their average level rather than
/// their loudest instant, so one click cannot make all of it quiet.
fn level_to(samples: &mut [f32], target: f32) {
    let rms = active_rms(samples);
    if rms > 0.0 {
        let gain = (target / rms).min(MAX_GAIN);
        samples.iter_mut().for_each(|sample| *sample *= gain);
    }
}

/// Length of the stretches the voice is levelled in.
const VOICE_STRETCH_SECONDS: f32 = 0.5;
/// A stretch is speech when it is this much louder (about 12 dB) than the
/// room noise around it, the quietest stretch within a few seconds. The noise
/// is judged nearby because it rises and falls with the microphone's gain.
const SPEECH_OVER_NOISE: f32 = 4.0;
/// How far around a stretch, in stretches, its room noise is looked for (4 s).
const NOISE_REACH: usize = 8;
/// Stretches this much quieter than the voice at its loudest (40 dB) are
/// never speech.
const PAUSE_BELOW_SPEECH: f32 = 0.01;
/// Room noise is taken to sit at least this far under the voice at its
/// loudest (20 dB), for speech that runs on without a pause to measure it.
const NOISE_BELOW_SPEECH: f32 = 0.1;
/// Largest boost one stretch of voice gets over another (about 36 dB).
const VOICE_MAX_GAIN: f32 = 64.0;

/// Brings every stretch of speech to the same loudness, then the whole voice
/// to `target`. A headset microphone can change its gain mid-recording (some
/// get louder once their output starts playing), so one gain for the whole
/// recording would leave part of the voice quiet. Pauses take the gain of the
/// speech before them, so room noise is not raised to the level of speech.
fn level_voice(samples: &mut [f32], rate: u32, target: f32) {
    let stretch = ((rate as f32 * VOICE_STRETCH_SECONDS) as usize).max(1);
    let loudness: Vec<f32> = samples
        .chunks(stretch)
        .map(|part| (part.iter().map(|s| f64::from(s * s)).sum::<f64>() / part.len() as f64).sqrt() as f32)
        .collect();
    let mut sorted: Vec<f32> = loudness.iter().copied().filter(|&level| level > 1e-6).collect();
    sorted.sort_by(f32::total_cmp);
    // Judged from nearly the loudest stretch, so one shout or click does not set it.
    let loudest = sorted.get(sorted.len().saturating_sub(1) * 19 / 20).copied().unwrap_or(0.0);
    let noise_near = |index: usize| {
        loudness[index.saturating_sub(NOISE_REACH)..(index + NOISE_REACH + 1).min(loudness.len())]
            .iter()
            .copied()
            .filter(|&level| level > 1e-6)
            .fold(loudest * NOISE_BELOW_SPEECH, f32::min)
    };
    let is_speech = |index: usize| {
        let level = loudness[index];
        level > noise_near(index) * SPEECH_OVER_NOISE && level > loudest * PAUSE_BELOW_SPEECH && level > 1e-4
    };
    // Every speech stretch is brought to the loud one; the rest keep the
    // gain of the speech before them (or after, before the first word).
    let mut gains: Vec<Option<f32>> =
        (0..loudness.len()).map(|index| is_speech(index).then(|| (loudest / loudness[index]).min(VOICE_MAX_GAIN))).collect();
    let first = gains.iter().flatten().next().copied();
    let mut held = first.unwrap_or(1.0);
    for gain in gains.iter_mut() {
        held = gain.unwrap_or(held);
        *gain = Some(held);
    }
    // Moves from one stretch's gain to the next across the stretch, so there are no steps.
    let gain_at = |index: usize| gains.get(index).copied().flatten().unwrap_or(held);
    for (index, sample) in samples.iter_mut().enumerate() {
        let (part, offset) = (index / stretch, (index % stretch) as f32 / stretch as f32);
        let (from, to) = if offset < 0.5 {
            (gain_at(part.saturating_sub(1)), gain_at(part))
        } else {
            (gain_at(part), gain_at(part + 1))
        };
        let through = if offset < 0.5 { offset + 0.5 } else { offset - 0.5 };
        *sample *= from + (to - from) * through;
    }
    // The whole voice is set by its typical stretch of speech, so one knock
    // or shout cannot make all of it quieter.
    let mut speech: Vec<f32> = samples
        .chunks(stretch)
        .enumerate()
        .filter(|&(index, _)| is_speech(index))
        .map(|(_, part)| active_rms(part))
        .filter(|&level| level > 0.0)
        .collect();
    speech.sort_by(f32::total_cmp);
    match speech.get(speech.len() / 2) {
        Some(&typical) => {
            let gain = (target / typical).min(MAX_GAIN * VOICE_MAX_GAIN);
            samples.iter_mut().for_each(|sample| *sample *= gain);
        }
        None => level_to(samples, target),
    }
}

/// Voice peaks above this many times its loudness are pressed down.
const VOICE_PEAK: f32 = 2.0;
/// How hard: a peak this many times over the threshold ends up only its
/// eighth root over it.
const VOICE_RATIO: f32 = 8.0;

/// Presses down sudden loud sounds in the voice (a knock on the microphone,
/// a laugh), reacting in 2 ms and letting go over 150 ms, so they stay near
/// the level of speech instead of jumping out of the recording.
fn compress_voice(samples: &mut [f32], rate: u32, loudness: f32) {
    let threshold = loudness * VOICE_PEAK;
    let attack = 1.0 - (-1.0 / (0.002 * rate as f32)).exp();
    let release = 1.0 - (-1.0 / (0.15 * rate as f32)).exp();
    let mut envelope = 0.0f32;
    for sample in samples.iter_mut() {
        let size = sample.abs();
        envelope += (size - envelope) * if size > envelope { attack } else { release };
        if envelope > threshold {
            *sample *= (threshold / envelope).powf(1.0 - 1.0 / VOICE_RATIO);
        }
    }
}

/// How quiet the microphone becomes while nobody speaks (about -12 dB), so
/// room noise does not fill the pauses.
const PAUSE_FLOOR: f32 = 0.25;
/// The microphone opens this early (50 ms) before speech, so the start of a
/// word is not cut.
const PAUSE_LOOKAHEAD_SECONDS: f32 = 0.05;

/// Rounds off peaks above the knee so they never reach full scale; quieter
/// sound passes untouched.
fn soft_limit(sample: f32) -> f32 {
    let size = sample.abs();
    if size <= LIMIT_KNEE {
        return sample;
    }
    // The ceiling stays just under full scale.
    let room = 0.98 - LIMIT_KNEE;
    let over = size - LIMIT_KNEE;
    (LIMIT_KNEE + room * (over / room).tanh()).copysign(sample)
}

/// Mixes what the outputs played with the microphone (on both channels), at
/// the played sound's rate. Each side is brought to the same loudness, the
/// played sound is lowered while the voice speaks, and peaks are rounded off.
pub fn mix(output: Option<Sound>, microphone: Option<Sound>) -> Option<Sound> {
    let output = output.filter(|sound| !is_silent(sound));
    let microphone = microphone.filter(|sound| !is_silent(sound));
    let rate = output.as_ref().or(microphone.as_ref())?.rate;
    let mut played: Vec<f32> = output
        .as_ref()
        .map(|sound| {
            let width = usize::from(sound.channels.max(1));
            sound.samples.chunks(width).flat_map(|frame| [frame[0], *frame.get(1).unwrap_or(&frame[0])]).collect()
        })
        .unwrap_or_default();
    level_to(&mut played, TARGET_RMS);
    let mut voice = microphone
        .as_ref()
        .map(|sound| {
            let mono = super::sound_test::to_mono(&sound.samples, usize::from(sound.channels.max(1)));
            super::sound_test::resample(&mono, sound.rate as f32, rate as f32)
        })
        .unwrap_or_default();
    remove_hum(&mut voice, rate);
    high_pass(&mut voice, rate, VOICE_HIGH_PASS_HZ);
    let loudness = if played.is_empty() { TARGET_RMS } else { TARGET_RMS * VOICE_LEVEL };
    level_voice(&mut voice, rate, loudness);
    compress_voice(&mut voice, rate, loudness);
    // Speech counts from about a third of the voice's usual level.
    let talking = speaking(&voice, rate, loudness * 0.35);
    let ahead = (rate as f32 * PAUSE_LOOKAHEAD_SECONDS) as usize;
    for (index, sample) in voice.iter_mut().enumerate() {
        let later = talking.get(index + ahead).or(talking.last()).copied().unwrap_or(0.0);
        let open = talking[index].max(later);
        *sample *= PAUSE_FLOOR + (1.0 - PAUSE_FLOOR) * open;
    }
    let frames = (played.len() / 2).max(voice.len());
    let mut samples = Vec::with_capacity(frames * 2);
    for index in 0..frames {
        let speech = voice.get(index).copied().unwrap_or(0.0);
        let duck = 1.0 - DUCK * talking.get(index).copied().unwrap_or(0.0);
        for channel in 0..2 {
            let music = played.get(index * 2 + channel).copied().unwrap_or(0.0);
            samples.push(soft_limit(music * duck + speech));
        }
    }
    Some(Sound { samples, rate, channels: 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize, amplitude: f32, channels: usize) -> Vec<f32> {
        (0..frames).flat_map(|i| std::iter::repeat((i as f32 * 0.07).sin() * amplitude).take(channels)).collect()
    }

    #[test]
    fn quiet_music_is_raised_above_a_loud_voice() {
        // YouTube captured quietly, the voice close to the microphone.
        let output = Sound { samples: tone(4800, 0.05, 2), rate: 48_000, channels: 2 };
        let microphone = Sound { samples: tone(4800, 0.6, 1), rate: 48_000, channels: 1 };
        let music = mix(Some(Sound { samples: tone(4800, 0.05, 2), rate: 48_000, channels: 2 }), None).unwrap();
        let voice = mix(None, Some(Sound { samples: tone(4800, 0.6, 1), rate: 48_000, channels: 1 })).unwrap();
        assert!((active_rms(&music.samples) - TARGET_RMS).abs() < 0.01, "music {}", active_rms(&music.samples));
        assert!((active_rms(&voice.samples) - TARGET_RMS).abs() < 0.01, "voice {}", active_rms(&voice.samples));
        let both = mix(Some(output), Some(microphone)).unwrap();
        assert_eq!(both.channels, 2);
        assert!(peak(&both.samples) < 1.0);
    }

    #[test]
    fn one_click_does_not_make_the_music_quiet() {
        let mut samples = tone(48_000, 0.05, 2);
        samples[1000] = 1.0;
        let mixed = mix(Some(Sound { samples, rate: 48_000, channels: 2 }), None).unwrap();
        assert!(active_rms(&mixed.samples) > TARGET_RMS * 0.9, "{}", active_rms(&mixed.samples));
    }

    #[test]
    fn the_music_is_lowered_while_the_voice_speaks_and_returns_after() {
        let rate = 48_000u32;
        let music = tone(rate as usize * 2, 0.2, 2);
        // Voice only in the first second.
        let voice: Vec<f32> = (0..rate as usize * 2).map(|i| if i < rate as usize { (i as f32 * 0.05).sin() * 0.3 } else { 0.0 }).collect();
        let alone = mix(Some(Sound { samples: music.clone(), rate, channels: 2 }), None).unwrap();
        let both = mix(Some(Sound { samples: music, rate, channels: 2 }), Some(Sound { samples: voice, rate, channels: 1 })).unwrap();
        // At the end, long after the voice stopped, the music is back at its level.
        let end = both.samples.len() - 2000;
        let (late_alone, late_both) = (active_rms(&alone.samples[end..]), active_rms(&both.samples[end..]));
        assert!((late_alone - late_both).abs() < 0.01, "alone {late_alone}, both {late_both}");
        // While speaking, the voice is the louder part: removing it leaves the music lowered.
        let middle = rate as usize; // frame 0.5 s
        let music_while_talking = active_rms(&alone.samples[middle - 2000..middle]) * (1.0 - DUCK);
        assert!(music_while_talking < late_alone * 0.6);
    }

    /// A voice-like tone at 200 Hz plus a hum at `base` and its odd harmonics,
    /// like a headset cable picking up the power line.
    fn humming_voice(rate: u32, base: f32) -> Vec<f32> {
        let tau = std::f32::consts::TAU;
        (0..rate as usize * 2)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let hum: f32 = [1.0, 3.0, 5.0, 9.0].iter().map(|h| (tau * base * h * t).sin() * 0.02).sum();
                (tau * 230.0 * t).sin() * 0.1 + hum
            })
            .collect()
    }

    fn level_db(samples: &[f32], rate: u32, frequency: f32) -> f64 {
        10.0 * tone_power(samples, rate, frequency).log10()
    }

    #[test]
    fn mains_hum_is_removed_and_the_voice_kept() {
        let rate = 48_000;
        for base in [50.0, 60.0] {
            let original = humming_voice(rate, base);
            let mut cleaned = original.clone();
            remove_hum(&mut cleaned, rate);
            // Judge after the filters have settled.
            let (before, after) = (&original[rate as usize / 2..], &cleaned[rate as usize / 2..]);
            for harmonic in [1.0, 3.0, 5.0, 9.0] {
                let drop = level_db(before, rate, base * harmonic) - level_db(after, rate, base * harmonic);
                assert!(drop > 20.0, "{base} Hz hum x{harmonic} only dropped {drop:.1} dB");
            }
            let voice = level_db(before, rate, 230.0) - level_db(after, rate, 230.0);
            assert!(voice.abs() < 1.0, "the voice changed by {voice:.1} dB with {base} Hz hum");
        }
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    /// A microphone recording: each part lasts some seconds and holds speech (a
    /// tone) at one level over room noise at another.
    fn talk(rate: u32, parts: &[(f32, f32, f32)]) -> Vec<f32> {
        let mut seed = 1u32;
        let mut samples = Vec::new();
        for &(seconds, speech, noise) in parts {
            for _ in 0..(seconds * rate as f32) as usize {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let random = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
                samples.push((samples.len() as f32 * 0.05).sin() * speech + random * noise);
            }
        }
        samples
    }

    /// The left channel of the voice alone, as the recording mixes it.
    fn mixed_voice(rate: u32, samples: Vec<f32>) -> Vec<f32> {
        let mixed = mix(None, Some(Sound { samples, rate, channels: 1 })).unwrap();
        mixed.samples.iter().step_by(2).copied().collect()
    }

    fn between(samples: &[f32], rate: u32, from: f32, to: f32) -> f32 {
        rms(&samples[(from * rate as f32) as usize..(to * rate as f32) as usize])
    }

    #[test]
    fn a_voice_that_starts_quiet_is_raised_to_the_level_of_the_rest() {
        // The headset microphone gets 20 dB louder, noise and all, once its output starts playing.
        let rate = 48_000u32;
        let quiet = [(1.0, 0.01, 0.001), (0.5, 0.0, 0.001)];
        let loud = [(1.0, 0.1, 0.01), (0.5, 0.0, 0.01)];
        let parts: Vec<_> = [quiet, quiet, loud, loud].concat();
        let voice = mixed_voice(rate, talk(rate, &parts));
        let (start, end) = (between(&voice, rate, 1.7, 2.3), between(&voice, rate, 4.7, 5.3));
        let difference = 20.0 * (end / start).log10();
        assert!(difference.abs() < 2.0, "the start is {difference:.1} dB quieter than the end");
    }

    #[test]
    fn room_noise_in_pauses_is_kept_well_below_speech() {
        let rate = 48_000u32;
        let voice = mixed_voice(rate, talk(rate, &[(1.0, 0.1, 0.01), (1.0, 0.0, 0.01), (1.0, 0.1, 0.01)]));
        let (speech, pause) = (between(&voice, rate, 0.2, 0.8), between(&voice, rate, 1.4, 1.7));
        assert!(pause < speech * 0.05, "the pause is {:.1} dB under speech", 20.0 * (pause / speech).log10());
    }

    #[test]
    fn a_click_at_the_end_is_not_raised_to_speech() {
        let rate = 48_000u32;
        let mut samples = talk(rate, &[(1.0, 0.1, 0.01), (1.5, 0.0, 0.01)]);
        // The click of stopping the recording, in the last fifth of a second.
        let end = samples.len();
        samples[end - rate as usize / 5..].iter_mut().enumerate().for_each(|(i, s)| *s += (i as f32 * 0.4).sin() * 0.02);
        let voice = mixed_voice(rate, samples);
        let (speech, tail) = (between(&voice, rate, 0.2, 0.8), between(&voice, rate, 2.3, 2.5));
        assert!(tail < speech * 0.1, "the end is {:.1} dB under speech", 20.0 * (tail / speech).log10());
    }

    #[test]
    fn a_sudden_loud_sound_is_held_near_the_voice() {
        let rate = 48_000u32;
        let mut samples = talk(rate, &[(3.0, 0.1, 0.005)]);
        let second = rate as usize;
        // A knock on the microphone for a tenth of a second.
        samples[second + second / 2..second + second / 2 + second / 10].iter_mut().for_each(|s| *s *= 9.0);
        let voice = mixed_voice(rate, samples);
        let (speech, knock) = (between(&voice, rate, 0.4, 0.9), between(&voice, rate, 1.5, 1.6));
        assert!(knock < speech * 2.0, "the knock is {:.1} dB over speech", 20.0 * (knock / speech).log10());
    }

    #[test]
    fn a_voice_without_hum_is_left_alone() {
        let rate = 48_000;
        let original: Vec<f32> = (0..rate as usize).map(|i| (i as f32 * 0.03).sin() * 0.1).collect();
        let mut cleaned = original.clone();
        remove_hum(&mut cleaned, rate);
        assert_eq!(cleaned, original);
    }

    #[test]
    fn rumble_under_the_voice_is_removed() {
        let rate = 48_000;
        let mut rumble: Vec<f32> = (0..rate).map(|i| (i as f32 * 30.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5).collect();
        high_pass(&mut rumble, rate as u32, VOICE_HIGH_PASS_HZ);
        assert!(active_rms(&rumble[4800..]) < 0.5 * 0.707 * 0.4, "{}", active_rms(&rumble[4800..]));
    }

    #[test]
    fn peaks_are_rounded_off_below_full_scale() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert!(soft_limit(3.0) <= 0.98 && soft_limit(3.0) > 0.95);
        assert!(soft_limit(-3.0) > -1.0);
    }

    #[test]
    fn only_the_outputs_that_played_are_combined() {
        let silent = Sound { samples: vec![0.0; 8], rate: 48_000, channels: 2 };
        let headset = Sound { samples: vec![0.1, 0.2, 0.3, 0.4], rate: 48_000, channels: 2 };
        let combined = combine(vec![silent, headset]).unwrap();
        assert_eq!(combined.rate, 48_000);
        assert_eq!(combined.samples, vec![0.1, 0.2, 0.3, 0.4]);
        assert!(combine(vec![Sound { samples: vec![0.0; 4], rate: 48_000, channels: 2 }]).is_none());
    }

    #[test]
    fn all_silence_is_nothing() {
        assert!(mix(Some(Sound { samples: vec![0.0; 8], rate: 44_100, channels: 2 }), None).is_none());
    }
}

#[cfg(test)]
mod remix {
    use super::*;
    fn read(path: &std::path::Path) -> Sound {
        let bytes = std::fs::read(path).unwrap();
        let channels = u16::from_le_bytes([bytes[22], bytes[23]]);
        let rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        let samples = bytes[44..].chunks(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        Sound { samples, rate, channels }
    }
    #[test]
    #[ignore]
    fn remix_last_recording() {
        let dir = std::env::temp_dir();
        let played = read(&dir.join("macropad-last-played.wav"));
        let voice = read(&dir.join("macropad-last-voice.wav"));
        let mixed = mix(Some(played), Some(voice)).unwrap();
        std::fs::write(dir.join("macropad-remix.wav"), crate::platform::screen::wav(&mixed.samples, mixed.rate, mixed.channels)).unwrap();
    }
}

/// Real-device check: plays a chime on the default output while capturing
/// that output, and reports how loud the captured sound was.
#[cfg(test)]
mod real_devices {
    use super::*;

    #[test]
    #[ignore]
    fn captures_what_the_default_output_plays() {
        let device = cpal::default_host().default_output_device().expect("no output");
        let name = device.description().map(|d| d.name().to_string()).unwrap_or_default();
        let capture = Capture::start(Source::Output(String::new(), name.clone())).expect("capture did not start");
        std::thread::sleep(Duration::from_millis(300));
        crate::platform::sound_test::play_on_output("", &name).expect("chime did not play");
        let sound = capture.finish();
        let level = active_rms(&sound.samples);
        eprintln!("{name}: {} samples at {} Hz x{}, level {level}", sound.samples.len(), sound.rate, sound.channels);
        assert!(level > 1e-4, "the output was captured as silence");
    }
}
