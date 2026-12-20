//! Sound processing for the audio enhancer: a three-band equaliser with presets,
//! a volume boost up to 500 %, left/right balance and a limiter that keeps the
//! boosted signal from distorting.

use serde::{Deserialize, Serialize};

/// Boost steps offered by the panel, as multiples of the original volume.
pub const BOOST_STEPS: [f32; 5] = [1.0, 1.5, 2.0, 3.0, 5.0];

/// Positions of the balance on each side of the centre (same scale as the knob).
pub const BALANCE_RANGE: i8 = 5;

/// Equaliser presets: name and gain in dB of the bass, mid and treble bands.
pub const PRESETS: [(&str, [f32; 3]); 8] = [
    ("flat", [0.0, 0.0, 0.0]),
    ("classic", [4.0, -2.0, 5.0]),
    ("rock", [8.0, -3.0, 7.0]),
    ("pop", [-2.0, 6.0, 3.0]),
    ("jazz", [5.0, -3.0, 4.0]),
    ("voice", [-6.0, 7.0, 3.0]),
    ("bass", [10.0, 0.0, 0.0]),
    ("treble", [-4.0, 0.0, 10.0]),
];

/// Centre frequencies of the three bands, in hertz.
const BASS_HZ: f32 = 120.0;
const MID_HZ: f32 = 1_000.0;
const TREBLE_HZ: f32 = 8_000.0;

/// Highest level the limiter lets through, just under full scale.
const CEILING: f32 = 0.95;

/// Everything the owner can set on the enhancer. Stored in the configuration.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Whether the enhancer is processing the sound.
    pub enabled: bool,
    /// Id of the device the processed sound plays on, such as the TV.
    pub output: String,
    /// Name of that device. macOS numbers its devices anew after a restart,
    /// so the name finds it again when the id no longer does.
    pub output_name: String,
    /// Volume multiplier, one of `BOOST_STEPS`.
    pub boost: f32,
    /// Name of the preset in `PRESETS`.
    pub preset: String,
    /// Balance from `-BALANCE_RANGE` (left only) to `BALANCE_RANGE` (right only).
    pub balance: i8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: false, output: String::new(), output_name: String::new(), boost: 1.0, preset: "flat".to_string(), balance: 0 }
    }
}

impl Settings {
    /// Gains of the bass, mid and treble bands; an unknown preset is flat.
    pub fn bands(&self) -> [f32; 3] {
        PRESETS.iter().find(|(name, _)| *name == self.preset).map_or([0.0; 3], |(_, bands)| *bands)
    }

    /// Keeps every value inside what the panel offers.
    pub fn normalized(mut self) -> Self {
        self.boost = BOOST_STEPS.iter().copied().min_by(|a, b| (a - self.boost).abs().total_cmp(&(b - self.boost).abs())).unwrap_or(1.0);
        self.balance = self.balance.clamp(-BALANCE_RANGE, BALANCE_RANGE);
        if !PRESETS.iter().any(|(name, _)| *name == self.preset) {
            self.preset = "flat".to_string();
        }
        self
    }
}

/// One second-order filter section (Robert Bristow-Johnson's audio EQ cookbook).
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

enum Shape {
    LowShelf,
    Peak,
    HighShelf,
}

impl Biquad {
    fn new(shape: Shape, frequency: f32, gain_db: f32, rate: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (frequency / rate).min(0.49);
        let (sin, cos) = w0.sin_cos();
        let (b0, b1, b2, a0, a1, a2) = match shape {
            Shape::Peak => {
                let alpha = sin / (2.0 * 0.9);
                (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a)
            }
            Shape::LowShelf => {
                let k = 2.0 * a.sqrt() * sin / 2.0 * std::f32::consts::SQRT_2;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + k),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - k),
                    (a + 1.0) + (a - 1.0) * cos + k,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - k,
                )
            }
            Shape::HighShelf => {
                let k = 2.0 * a.sqrt() * sin / 2.0 * std::f32::consts::SQRT_2;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + k),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - k),
                    (a + 1.0) - (a - 1.0) * cos + k,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - k,
                )
            }
        };
        Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Processes stereo sound with the current settings.
pub struct Processor {
    /// Bass, mid and treble filters of the left and the right channel.
    filters: [[Biquad; 3]; 2],
    gain: f32,
    left: f32,
    right: f32,
    /// Gain reduction the limiter currently applies, 1.0 when idle.
    reduction: f32,
    release: f32,
}

impl Processor {
    pub fn new(settings: &Settings, rate: f32) -> Self {
        let [bass, mid, treble] = settings.bands();
        let channel = [
            Biquad::new(Shape::LowShelf, BASS_HZ, bass, rate),
            Biquad::new(Shape::Peak, MID_HZ, mid, rate),
            Biquad::new(Shape::HighShelf, TREBLE_HZ, treble, rate),
        ];
        let range = f32::from(BALANCE_RANGE);
        let balance = f32::from(settings.balance.clamp(-BALANCE_RANGE, BALANCE_RANGE));
        Processor {
            filters: [channel, channel],
            // Headroom: the input is lowered by as much as the strongest band
            // raises it, so a preset reshapes loud sound instead of feeding the limiter.
            gain: settings.boost * 10f32.powf(-bass.max(mid).max(treble).max(0.0) / 20.0),
            left: 1.0 - balance.max(0.0) / range,
            right: 1.0 - (-balance).max(0.0) / range,
            reduction: 1.0,
            // The limiter lets go over about 150 ms, so it does not pump.
            release: 1.0 - (-1.0 / (0.15 * rate)).exp(),
        }
    }

    /// Processes one stereo frame in place.
    pub fn frame(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut out = [left, right];
        for (channel, sample) in out.iter_mut().enumerate() {
            for filter in &mut self.filters[channel] {
                *sample = filter.process(*sample);
            }
            *sample *= self.gain;
        }
        // The limiter reacts at once to a peak and recovers slowly.
        let peak = out[0].abs().max(out[1].abs());
        let needed = if peak > CEILING { CEILING / peak } else { 1.0 };
        let recovered = self.reduction + (1.0 - self.reduction) * self.release;
        self.reduction = needed.min(recovered);
        let (l, r) = (out[0] * self.reduction * self.left, out[1] * self.reduction * self.right);
        (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(boost: f32, preset: &str, balance: i8) -> Settings {
        Settings { enabled: true, output: String::new(), output_name: String::new(), boost, preset: preset.to_string(), balance }
    }

    fn sine(frequency: f32, level: f32, rate: f32, length: usize) -> Vec<f32> {
        (0..length).map(|n| level * (2.0 * std::f32::consts::PI * frequency * n as f32 / rate).sin()).collect()
    }

    /// Peak level of the left channel once the filters have settled.
    fn level(processor: &mut Processor, input: &[f32]) -> f32 {
        let output: Vec<f32> = input.iter().map(|s| processor.frame(*s, *s).0).collect();
        output[input.len() / 2..].iter().fold(0.0, |peak, s| peak.max(s.abs()))
    }

    #[test]
    fn flat_and_without_boost_the_sound_is_unchanged() {
        let mut processor = Processor::new(&settings(1.0, "flat", 0), 48_000.0);
        let input = sine(440.0, 0.5, 48_000.0, 9_600);
        // Flat needs no headroom, so nothing is lowered.
        assert!((level(&mut processor, &input) - 0.5).abs() < 0.01);
    }

    #[test]
    fn boost_multiplies_quiet_sound() {
        let mut processor = Processor::new(&settings(3.0, "flat", 0), 48_000.0);
        let input = sine(440.0, 0.1, 48_000.0, 9_600);
        assert!((level(&mut processor, &input) - 0.3).abs() < 0.01);
    }

    #[test]
    fn the_limiter_keeps_boosted_sound_under_full_scale() {
        let mut processor = Processor::new(&settings(5.0, "rock", 0), 48_000.0);
        let input = sine(100.0, 0.9, 48_000.0, 9_600);
        let output: Vec<(f32, f32)> = input.iter().map(|s| processor.frame(*s, *s)).collect();
        assert!(output.iter().all(|(l, r)| l.abs() <= CEILING + 1e-4 && r.abs() <= CEILING + 1e-4));
    }

    #[test]
    fn bass_preset_raises_low_notes_more_than_high_ones() {
        let rate = 48_000.0;
        let low = level(&mut Processor::new(&settings(1.0, "bass", 0), rate), &sine(60.0, 0.1, rate, 24_000));
        let high = level(&mut Processor::new(&settings(1.0, "bass", 0), rate), &sine(5_000.0, 0.1, rate, 24_000));
        // With headroom the bass keeps its level and the rest drops about 10 dB.
        assert!(low / high > 2.5, "60 Hz should stand about 10 dB over 5 kHz: {low} vs {high}");
        assert!((low - 0.1).abs() < 0.02, "60 Hz should keep its level, got {low}");
    }

    #[test]
    fn presets_still_shape_loud_sound() {
        // Videos are mastered close to full scale. Raising the bass must not just
        // hit the limiter: the bass has to end up clearly louder than the treble.
        let rate = 48_000.0;
        let low = level(&mut Processor::new(&settings(1.0, "bass", 0), rate), &sine(60.0, 0.9, rate, 24_000));
        let high = level(&mut Processor::new(&settings(1.0, "bass", 0), rate), &sine(5_000.0, 0.9, rate, 24_000));
        assert!(low / high > 2.5, "bass {low} should be about 10 dB over treble {high}");
    }

    #[test]
    fn balance_sends_the_sound_to_one_side() {
        let mut right_only = Processor::new(&settings(1.0, "flat", BALANCE_RANGE), 48_000.0);
        assert_eq!(right_only.frame(0.5, 0.5), (0.0, 0.5));
        let mut left_only = Processor::new(&settings(1.0, "flat", -BALANCE_RANGE), 48_000.0);
        assert_eq!(left_only.frame(0.5, 0.5), (0.5, 0.0));
    }

    #[test]
    fn settings_are_kept_within_the_offered_values() {
        let odd = Settings { enabled: true, output: "tv".into(), output_name: String::new(), boost: 4.2, preset: "disco".into(), balance: 9 }.normalized();
        assert_eq!((odd.boost, odd.preset.as_str(), odd.balance), (5.0, "flat", 5));
        assert_eq!(Settings::default().bands(), [0.0, 0.0, 0.0]);
        assert_eq!(settings(1.0, "rock", 0).bands(), [8.0, -3.0, 7.0]);
    }
}
