//! Sound processing for the audio enhancer: a ten-band graphic equaliser with
//! the presets of Winamp and VLC, a volume boost up to 500 %, left/right
//! balance and a limiter that keeps the boosted signal from distorting.

use serde::{Deserialize, Serialize};

/// Boost steps offered by the panel, as multiples of the original volume.
pub const BOOST_STEPS: [f32; 5] = [1.0, 1.5, 2.0, 3.0, 5.0];

/// Positions of the balance on each side of the centre (same scale as the knob).
pub const BALANCE_RANGE: i8 = 5;

/// Centre frequencies of the ten bands, in hertz: the ones of Winamp and VLC.
pub const BAND_HZ: [f32; 10] = [60.0, 170.0, 310.0, 600.0, 1_000.0, 3_000.0, 6_000.0, 12_000.0, 14_000.0, 16_000.0];

/// An equaliser curve: the gain in dB of every band, and how much the whole
/// sound is lowered so the curve changes its colour rather than its volume.
#[derive(Debug, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    /// Volume compensation in dB, relative to Flat.
    pub preamp: f32,
    pub gains: [f32; 10],
}

const fn preset_of(name: &'static str, vlc_preamp: f32, gains: [f32; 10]) -> Preset {
    // VLC stores Flat with a preamp of 12 dB; the others are relative to it.
    Preset { name, preamp: vlc_preamp - 12.0, gains }
}

/// The presets of Winamp, as VLC ships them (modules/audio_filter/equalizer_presets.h).
pub const PRESETS: [Preset; 18] = [
    preset_of("flat", 12.0, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    preset_of("classical", 12.0, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -7.2, -7.2, -7.2, -9.6]),
    preset_of("club", 6.0, [0.0, 0.0, 8.0, 5.6, 5.6, 5.6, 3.2, 0.0, 0.0, 0.0]),
    preset_of("dance", 5.0, [9.6, 7.2, 2.4, 0.0, 0.0, -5.6, -7.2, -7.2, 0.0, 0.0]),
    preset_of("fullbass", 5.0, [-8.0, 9.6, 9.6, 5.6, 1.6, -4.0, -8.0, -10.4, -11.2, -11.2]),
    preset_of("fullbasstreble", 4.0, [7.2, 5.6, 0.0, -7.2, -4.8, 1.6, 8.0, 11.2, 12.0, 12.0]),
    preset_of("fulltreble", 3.0, [-9.6, -9.6, -9.6, -4.0, 2.4, 11.2, 16.0, 16.0, 16.0, 16.8]),
    preset_of("headphones", 4.0, [4.8, 11.2, 5.6, -3.2, -2.4, 1.6, 4.8, 9.6, 12.8, 14.4]),
    preset_of("largehall", 5.0, [10.4, 10.4, 5.6, 5.6, 0.0, -4.8, -4.8, -4.8, 0.0, 0.0]),
    preset_of("live", 7.0, [-4.8, 0.0, 4.0, 5.6, 5.6, 5.6, 4.0, 2.4, 2.4, 2.4]),
    preset_of("party", 6.0, [7.2, 7.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.2, 7.2]),
    preset_of("pop", 6.0, [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6]),
    preset_of("reggae", 8.0, [0.0, 0.0, 0.0, -5.6, 0.0, 6.4, 6.4, 0.0, 0.0, 0.0]),
    preset_of("rock", 5.0, [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2]),
    preset_of("ska", 6.0, [-2.4, -4.8, -4.0, 0.0, 4.0, 5.6, 8.8, 9.6, 11.2, 9.6]),
    preset_of("soft", 5.0, [4.8, 1.6, 0.0, -2.4, 0.0, 4.0, 8.0, 9.6, 11.2, 12.0]),
    preset_of("softrock", 7.0, [4.0, 4.0, 2.4, 0.0, -4.0, -5.6, -3.2, 0.0, 2.4, 8.8]),
    preset_of("techno", 5.0, [8.0, 5.6, 0.0, -5.6, -4.8, 0.0, 8.0, 9.6, 9.6, 8.8]),
];

/// The curve every start of the app brings back: Party lifts the bass and the
/// highs and leaves the voices as they are.
pub const DEFAULT_PRESET: &str = "party";

/// The boost every start of the app brings back: 300 %.
pub const DEFAULT_BOOST: f32 = 3.0;

/// Presets of earlier builds, which had three bands, and the curve that replaces them.
const RENAMED: [(&str, &str); 3] = [("classic", "classical"), ("bass", "fullbass"), ("treble", "fulltreble")];

/// The curve with this name; an unknown name is Flat.
pub fn preset(name: &str) -> &'static Preset {
    PRESETS.iter().find(|p| p.name == name).unwrap_or(&PRESETS[0])
}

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
        Settings { enabled: false, output: String::new(), output_name: String::new(), boost: DEFAULT_BOOST, preset: DEFAULT_PRESET.to_string(), balance: 0 }
    }
}

impl Settings {
    /// The settings a new start of the app uses: the default boost and curve
    /// and the balance in the middle. The switch and the output are kept.
    pub fn at_start(self) -> Self {
        Settings { boost: DEFAULT_BOOST, preset: DEFAULT_PRESET.to_string(), balance: 0, ..self }
    }

    /// The equaliser curve of the chosen preset.
    pub fn curve(&self) -> &'static Preset {
        preset(&self.preset)
    }

    /// Keeps every value inside what the panel offers.
    pub fn normalized(mut self) -> Self {
        self.boost = BOOST_STEPS.iter().copied().min_by(|a, b| (a - self.boost).abs().total_cmp(&(b - self.boost).abs())).unwrap_or(1.0);
        self.balance = self.balance.clamp(-BALANCE_RANGE, BALANCE_RANGE);
        if let Some((_, new)) = RENAMED.iter().find(|(old, _)| *old == self.preset) {
            self.preset = new.to_string();
        }
        if !PRESETS.iter().any(|p| p.name == self.preset) {
            self.preset = "flat".to_string();
        }
        self
    }
}

/// One second-order peaking filter (Robert Bristow-Johnson's audio EQ cookbook).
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

impl Biquad {
    fn peak(frequency: f32, q: f32, gain_db: f32, rate: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (frequency / rate).min(0.49);
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Biquad {
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * cos / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha / a) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    /// Level change in dB the filter gives a tone of `frequency`.
    fn response_db(&self, frequency: f32, rate: f32) -> f64 {
        let w = 2.0 * std::f64::consts::PI * f64::from(frequency) / f64::from(rate);
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (b0, b1, b2, a1, a2) = (f64::from(self.b0), f64::from(self.b1), f64::from(self.b2), f64::from(self.a1), f64::from(self.a2));
        let (nr, ni) = (b0 + b1 * c1 + b2 * c2, -(b1 * s1 + b2 * s2));
        let (dr, di) = (1.0 + a1 * c1 + a2 * c2, -(a1 * s1 + a2 * s2));
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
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

/// How narrow each band is: it reaches halfway (on a log scale) to its
/// neighbours, so the unevenly spaced bands of Winamp neither overlap nor
/// leave gaps.
fn band_q(band: usize) -> f32 {
    let f = BAND_HZ[band];
    let edge = |a: f32, b: f32| (a * b).sqrt();
    let upper = if band + 1 < BAND_HZ.len() { edge(f, BAND_HZ[band + 1]) } else { f * f / edge(BAND_HZ[band - 1], f) };
    let lower = if band > 0 { edge(BAND_HZ[band - 1], f) } else { f * f / upper };
    f / (upper - lower)
}

/// The filters that draw `gains` at the band centres. Neighbouring bands
/// overlap, so each filter's gain is solved from how much every band moves the
/// others (the way professional graphic equalisers are designed), then
/// refined once against the real response.
fn graphic_eq(gains: &[f32; 10], rate: f32) -> Vec<Biquad> {
    let bands = BAND_HZ.len();
    let build = |filter_gains: &[f64]| -> Vec<Biquad> {
        (0..bands).map(|band| Biquad::peak(BAND_HZ[band], band_q(band), filter_gains[band] as f32, rate)).collect()
    };
    let response = |filters: &[Biquad], at: usize| -> f64 { filters.iter().map(|f| f.response_db(BAND_HZ[at], rate)).sum() };
    // How much a band set to `PROTOTYPE` dB moves every band centre, per dB.
    const PROTOTYPE: f64 = 12.0;
    let mut interaction = vec![vec![0.0; bands]; bands];
    for band in 0..bands {
        let filter = Biquad::peak(BAND_HZ[band], band_q(band), PROTOTYPE as f32, rate);
        for (at, row) in interaction.iter_mut().enumerate() {
            row[band] = filter.response_db(BAND_HZ[at], rate) / PROTOTYPE;
        }
    }
    let target: Vec<f64> = gains.iter().map(|g| f64::from(*g)).collect();
    let mut filter_gains = solve(&interaction, &target);
    let first = build(&filter_gains);
    let error: Vec<f64> = (0..bands).map(|at| target[at] - response(&first, at)).collect();
    let correction = solve(&interaction, &error);
    for (gain, fix) in filter_gains.iter_mut().zip(correction) {
        *gain += fix;
    }
    build(&filter_gains).into_iter().zip(&filter_gains).filter(|(_, gain)| gain.abs() > 1e-3).map(|(filter, _)| filter).collect()
}

/// Solves `matrix * x = values` by Gaussian elimination with partial pivoting.
fn solve(matrix: &[Vec<f64>], values: &[f64]) -> Vec<f64> {
    let n = values.len();
    let mut rows: Vec<Vec<f64>> = matrix.iter().zip(values).map(|(row, value)| row.iter().copied().chain([*value]).collect()).collect();
    for column in 0..n {
        let pivot = (column..n).max_by(|a, b| rows[*a][column].abs().total_cmp(&rows[*b][column].abs())).unwrap_or(column);
        rows.swap(column, pivot);
        let lead = rows[column][column];
        if lead.abs() < 1e-12 {
            continue;
        }
        for row in column + 1..n {
            let factor = rows[row][column] / lead;
            for k in column..=n {
                rows[row][k] -= factor * rows[column][k];
            }
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let rest: f64 = (row + 1..n).map(|k| rows[row][k] * x[k]).sum();
        x[row] = if rows[row][row].abs() < 1e-12 { 0.0 } else { (rows[row][n] - rest) / rows[row][row] };
    }
    x
}

/// Processes stereo sound with the current settings.
pub struct Processor {
    /// The bands with a gain, for the left and the right channel.
    filters: [Vec<Biquad>; 2],
    gain: f32,
    left: f32,
    right: f32,
    /// Gain reduction the limiter currently applies, 1.0 when idle.
    reduction: f32,
    release: f32,
}

impl Processor {
    pub fn new(settings: &Settings, rate: f32) -> Self {
        let curve = settings.curve();
        let channel = if curve.gains.iter().all(|gain| *gain == 0.0) { Vec::new() } else { graphic_eq(&curve.gains, rate) };
        let range = f32::from(BALANCE_RANGE);
        let balance = f32::from(settings.balance.clamp(-BALANCE_RANGE, BALANCE_RANGE));
        Processor {
            filters: [channel.clone(), channel],
            // The preset's own compensation keeps the loudness close to Flat;
            // the limiter catches the peaks of the raised bands.
            gain: settings.boost * 10f32.powf(curve.preamp / 20.0),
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
        let input = sine(12_000.0, 0.9, 48_000.0, 9_600);
        let output: Vec<(f32, f32)> = input.iter().map(|s| processor.frame(*s, *s)).collect();
        assert!(output.iter().all(|(l, r)| l.abs() <= CEILING + 1e-4 && r.abs() <= CEILING + 1e-4));
    }

    /// Level change in dB a quiet tone of `frequency` gets from a preset.
    fn response_db(preset: &str, frequency: f32) -> f32 {
        response_db_at(preset, frequency, 48_000.0)
    }

    fn response_db_at(preset: &str, frequency: f32, rate: f32) -> f32 {
        // RMS, not peaks: near the top of the range a cycle has only three samples.
        let input = sine(frequency, 0.01, rate, 48_000);
        let mut processor = Processor::new(&settings(1.0, preset, 0), rate);
        let output: Vec<f32> = input.iter().map(|s| processor.frame(*s, *s).0).collect();
        let rms = |samples: &[f32]| (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        let half = input.len() / 2;
        20.0 * (rms(&output[half..]) / rms(&input[half..])).log10()
    }

    #[test]
    fn the_presets_are_the_ten_band_curves_of_winamp_and_vlc() {
        let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            ["flat", "classical", "club", "dance", "fullbass", "fullbasstreble", "fulltreble", "headphones", "largehall", "live", "party", "pop", "reggae", "rock", "ska", "soft", "softrock", "techno"]
        );
        assert_eq!(BAND_HZ, [60.0, 170.0, 310.0, 600.0, 1_000.0, 3_000.0, 6_000.0, 12_000.0, 14_000.0, 16_000.0]);
        let rock = preset("rock");
        assert_eq!(rock.gains, [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2]);
        assert_eq!(rock.preamp, -7.0, "VLC lowers rock by 7 dB against flat");
        assert_eq!(preset("pop").gains, [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6]);
    }

    #[test]
    fn every_band_moves_its_frequency_by_its_gain() {
        // A graphic equaliser: at each band centre the level follows the
        // slider, plus the volume compensation of the preset.
        for rate in [44_100.0, 48_000.0] {
            for curve in &PRESETS {
                let name = curve.name;
                for (band, frequency) in BAND_HZ.iter().enumerate() {
                    let expected = curve.gains[band] + curve.preamp;
                    let measured = response_db_at(name, *frequency, rate);
                    assert!((measured - expected).abs() < 1.0, "{name} at {frequency} Hz: expected {expected:.1} dB, got {measured:.1} dB at {rate} Hz");
                }
            }
        }
    }

    #[test]
    fn pop_lifts_the_voices_over_the_cymbals_and_rock_does_the_opposite() {
        assert!(response_db("pop", 600.0) - response_db("pop", 12_000.0) > 8.0);
        assert!(response_db("rock", 12_000.0) - response_db("rock", 600.0) > 15.0);
    }

    #[test]
    fn presets_still_shape_loud_sound() {
        // Videos are mastered close to full scale. Raising the bass must not just
        // hit the limiter: the bass has to end up clearly louder than the treble.
        let rate = 48_000.0;
        let low = level(&mut Processor::new(&settings(1.0, "fullbass", 0), rate), &sine(170.0, 0.9, rate, 24_000));
        let high = level(&mut Processor::new(&settings(1.0, "fullbass", 0), rate), &sine(6_000.0, 0.9, rate, 24_000));
        assert!(low / high > 4.0, "bass {low} should stand far over treble {high}");
    }

    #[test]
    fn soft_brings_back_the_highs_that_fade_with_age() {
        // Hearing past 60 loses the high frequencies first, where the
        // consonants live; Soft lifts 3 kHz and up over the mids.
        assert!(response_db("soft", 6_000.0) - response_db("soft", 600.0) > 8.0);
        assert!(response_db("soft", 3_000.0) > response_db("soft", 600.0));
    }

    #[test]
    fn every_start_brings_back_party_at_three_hundred_percent() {
        assert_eq!((Settings::default().boost, Settings::default().preset.as_str()), (3.0, "party"));
        let chosen = Settings { enabled: true, output: "tv".into(), output_name: "TV".into(), boost: 1.5, preset: "rock".into(), balance: 4 };
        let started = chosen.at_start();
        assert_eq!((started.boost, started.preset.as_str(), started.balance), (3.0, "party", 0));
        // The switch and the output stay as the owner left them.
        assert_eq!((started.enabled, started.output.as_str(), started.output_name.as_str()), (true, "tv", "TV"));
    }

    #[test]
    fn presets_of_earlier_builds_map_to_their_closest_curve() {
        let renamed = |old: &str| settings(1.0, old, 0).normalized().preset;
        assert_eq!(renamed("classic"), "classical");
        assert_eq!(renamed("bass"), "fullbass");
        assert_eq!(renamed("treble"), "fulltreble");
        assert_eq!(renamed("jazz"), "flat");
        assert_eq!(renamed("voice"), "flat");
        assert_eq!(renamed("rock"), "rock");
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
        assert_eq!(Settings::default().curve().name, "party");
        assert_eq!(settings(1.0, "rock", 0).curve().name, "rock");
    }
}
