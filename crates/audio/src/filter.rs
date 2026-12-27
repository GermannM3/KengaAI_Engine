//! Deterministic biquad filters for [`AudioClip`]: low-pass, high-pass and band-pass.
//!
//! All filters are direct-form-II transposed RBJ cookbook biquads computed in
//! `f32` per channel, so the same input always produces the same output. They
//! are meant for offline conditioning of synthesized or recorded clips (rain
//! hiss, thunder, muffled room tone, radio voices) before they are mixed.
//!
//! ```
//! use kengai_audio::{lowpass, AudioClip};
//! let raw = AudioClip::noise(0.25, 48_000, 0.4, 7);
//! let soft = lowpass(&raw, 1_200.0);
//! assert_eq!(soft.frames, raw.frames);
//! assert_eq!(soft.sample_rate, raw.sample_rate);
//! ```

use crate::AudioClip;

/// Filter response of [`Biquad`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    /// Second-order low-pass (`-12 dB/oct` above the cutoff).
    LowPass,
    /// Second-order high-pass (`-12 dB/oct` below the cutoff).
    HighPass,
    /// Constant-skirt band-pass with `0 dB` peak gain at the centre frequency.
    BandPass,
}

/// Second-order IIR section (transposed direct form II) with built-in clamping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// Build a filter for `kind` with cutoff/centre `cutoff_hz` and quality `q`
    /// at `sample_rate`. Cutoff is clamped to `10 .. 0.45 * sample_rate` and `q`
    /// to `0.1 .. 10`; non-finite arguments fall back to safe defaults
    /// (cutoff `1 kHz`, `q = 1`, `sample_rate = 48 kHz`).
    pub fn new(kind: FilterKind, cutoff_hz: f32, q: f32, sample_rate: u32) -> Self {
        let sr = if sample_rate == 0 || !(sample_rate as f32).is_finite() { 48_000.0 } else { sample_rate as f32 };
        let fc = if cutoff_hz.is_finite() { cutoff_hz.clamp(10.0, 0.45 * sr) } else { 1_000.0f32.min(0.45 * sr) };
        let q = if q.is_finite() { q.clamp(0.1, 10.0) } else { 1.0 };
        let w0 = std::f32::consts::TAU * fc / sr;
        let (sin_w, cos_w) = w0.sin_cos();
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = match kind {
            FilterKind::LowPass => {
                let k = 1.0 - cos_w;
                ((k * 0.5, k, k * 0.5))
            }
            FilterKind::HighPass => {
                let k = 1.0 + cos_w;
                ((k * 0.5, -k, k * 0.5))
            }
            FilterKind::BandPass => (alpha, 0.0, -alpha),
        };
        let inv = 1.0 / a0;
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: (-2.0 * cos_w) * inv,
            a2: (1.0 - alpha) * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Clear the filter state (delay line).
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// Process one sample. Non-finite inputs are treated as silence and the
    /// output is always finite.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        if y.is_finite() {
            y
        } else {
            self.reset();
            0.0
        }
    }
}

/// Apply a biquad filter to every channel of `clip` (length, sample rate and
/// name prefix are preserved; the result name gets `-kind@cutoff` appended).
pub fn apply_filter(clip: &AudioClip, kind: FilterKind, cutoff_hz: f32, q: f32) -> AudioClip {
    let mut left = Biquad::new(kind, cutoff_hz, q, clip.sample_rate);
    let mut right = Biquad::new(kind, cutoff_hz, q, clip.sample_rate);
    let mut samples = Vec::with_capacity(clip.samples.len());
    for pair in clip.samples.chunks_exact(2) {
        samples.push(left.process(pair[0]));
        samples.push(right.process(pair[1]));
    }
    let tag = match kind {
        FilterKind::LowPass => "lp",
        FilterKind::HighPass => "hp",
        FilterKind::BandPass => "bp",
    };
    AudioClip::from_stereo(format!("{}-{}@{}", clip.name, tag, cutoff_hz.round() as i64), clip.sample_rate, samples)
}

/// 2nd-order Butterworth low-pass (`q = 0.7071`): keeps everything below
/// `cutoff_hz`, rolls off `12 dB/oct` above it. Typical uses: softening rain
/// hiss, distant thunder, making a voice sound muffled.
pub fn lowpass(clip: &AudioClip, cutoff_hz: f32) -> AudioClip {
    apply_filter(clip, FilterKind::LowPass, cutoff_hz, std::f32::consts::FRAC_1_SQRT_2)
}

/// 2nd-order Butterworth high-pass (`q = 0.7071`): removes DC and everything
/// below `cutoff_hz` (`12 dB/oct`). Typical uses: thin UI blips, removing rumble.
pub fn highpass(clip: &AudioClip, cutoff_hz: f32) -> AudioClip {
    apply_filter(clip, FilterKind::HighPass, cutoff_hz, std::f32::consts::FRAC_1_SQRT_2)
}

/// Constant-skirt band-pass around `center_hz` with quality `q` (higher `q` =
/// narrower band). Peak gain is `0 dB` at the centre frequency.
pub fn bandpass(clip: &AudioClip, center_hz: f32, q: f32) -> AudioClip {
    apply_filter(clip, FilterKind::BandPass, center_hz, q)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn tone(freq: f32, amp: f32, secs: f32, sr: u32) -> AudioClip {
        AudioClip::sine(freq, secs, sr, amp)
    }

    fn mix(a: &AudioClip, b: &AudioClip) -> AudioClip {
        let samples = a.samples.iter().zip(b.samples.iter()).map(|(x, y)| x + y).collect();
        AudioClip::from_stereo("mix", a.sample_rate, samples)
    }

    /// Skip the first 20 ms so filter start-up transients do not skew the RMS.
    fn tail_rms(clip: &AudioClip, sr: u32) -> f32 {
        let skip = (sr / 50) as usize * 2;
        rms(&clip.samples[skip.min(clip.samples.len())..])
    }

    #[test]
    fn lowpass_keeps_lows_and_cuts_highs() {
        let sr = 48_000;
        let low = tone(120.0, 0.5, 0.5, sr);
        let high = tone(9_000.0, 0.5, 0.5, sr);
        let both = mix(&low, &high);
        let lp = lowpass(&both, 600.0);
        assert_eq!(lp.frames, both.frames);
        assert_eq!(lp.sample_rate, sr);
        assert!(lp.name.starts_with("mix-lp@600"), "name: {}", lp.name);
        // The 9 kHz component must lose more than 35 dB relative to its input.
        let hi_in = tail_rms(&high, sr);
        let hi_out = tail_rms(&lowpass(&high, 600.0), sr);
        assert!(hi_out < hi_in * 0.02, "9 kHz not attenuated enough: {hi_out} vs {hi_in}");
        // The 120 Hz component stays close to its original level.
        let lo_in = tail_rms(&low, sr);
        let lo_out = tail_rms(&lp, sr);
        assert!((lo_out - lo_in).abs() < lo_in * 0.06, "120 Hz changed: {lo_out} vs {lo_in}");
        // Deterministic: same input, same bytes.
        assert_eq!(lp.samples, lowpass(&both, 600.0).samples);
    }

    #[test]
    fn highpass_removes_dc_and_lows() {
        let sr = 48_000;
        let dc: Vec<f32> = vec![0.5; (sr as usize) * 2]; // 0.5 s stereo DC
        let dc_clip = AudioClip::from_stereo("dc", sr, dc);
        let hp = highpass(&dc_clip, 2_000.0);
        let skip = (sr / 20) as usize * 2;
        let mean: f32 = hp.samples[skip..].iter().sum::<f32>() / hp.samples[skip..].len() as f32;
        assert!(mean.abs() < 1e-3, "DC left after high-pass: {mean}");
        assert!(hp.name.starts_with("dc-hp@2000"));
        // Low tone is cut, high tone passes almost unchanged.
        let low = tone(100.0, 0.5, 0.5, sr);
        let high = tone(6_000.0, 0.5, 0.5, sr);
        assert!(tail_rms(&highpass(&low, 2_000.0), sr) < tail_rms(&low, sr) * 0.03);
        let r_in = tail_rms(&high, sr);
        let r_out = tail_rms(&highpass(&high, 2_000.0), sr);
        assert!((r_out - r_in).abs() < r_in * 0.08, "6 kHz changed: {r_out} vs {r_in}");
    }

    #[test]
    fn bandpass_keeps_the_centre() {
        let sr = 48_000;
        let center = tone(1_000.0, 0.5, 0.5, sr);
        let bp = bandpass(&center, 1_000.0, 2.0);
        let r_in = tail_rms(&center, sr);
        let r_out = tail_rms(&bp, sr);
        assert!(r_out > r_in * 0.8 && r_out < r_in * 1.25, "centre gain off: {r_out} vs {r_in}");
        let far_low = tone(80.0, 0.5, 0.5, sr);
        let far_high = tone(9_000.0, 0.5, 0.5, sr);
        assert!(tail_rms(&bandpass(&far_low, 1_000.0, 2.0), sr) < tail_rms(&far_low, sr) * 0.08);
        assert!(tail_rms(&bandpass(&far_high, 1_000.0, 2.0), sr) < tail_rms(&far_high, sr) * 0.08);
    }

    #[test]
    fn clamps_bad_arguments_and_stays_finite() {
        let sr = 48_000;
        let noise = AudioClip::noise(0.1, sr, 0.6, 3);
        for (fc, q) in [(0.0, 1.0), (-500.0, 1.0), (f32::NAN, f32::NAN), (1.0e9, 0.0), (1_000.0, -3.0), (f32::INFINITY, f32::INFINITY)] {
            for kind in [FilterKind::LowPass, FilterKind::HighPass, FilterKind::BandPass] {
                let out = apply_filter(&noise, kind, fc, q);
                assert_eq!(out.frames, noise.frames);
                assert!(out.samples.iter().all(|s| s.is_finite()), "non-finite output for {kind:?} fc={fc} q={q}");
            }
        }
        // The default filter instead of NaN must stay a valid audio signal (not silence).
        let out = apply_filter(&noise, FilterKind::LowPass, f32::NAN, f32::NAN);
        assert!(rms(&out.samples) > 0.01);
        // Non-finite input samples are treated as silence.
        let mut bq = Biquad::new(FilterKind::LowPass, 1_000.0, 0.707, sr);
        let mut y = 0.0;
        for k in 0..200 {
            y = bq.process(if k % 7 == 0 { f32::NAN } else { 0.25 });
            assert!(y.is_finite());
        }
        // A reset clears the state: the same step input gives the same first sample.
        let mut a = Biquad::new(FilterKind::LowPass, 1_000.0, 0.707, sr);
        let mut b = Biquad::new(FilterKind::LowPass, 1_000.0, 0.707, sr);
        for _ in 0..50 {
            a.process(1.0);
        }
        a.reset();
        assert_eq!(a.process(1.0), b.process(1.0));
    }
}
