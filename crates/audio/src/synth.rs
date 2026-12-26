//! Deterministic procedural sound effects for [`AudioClip`].
//!
//! Tiny building blocks for game SFX that need no asset files at all:
//! [`tone`] — a swept oscillator with an exponential decay envelope, and
//! [`noise_burst`] — filtered noise with an exponential decay, e.g. for
//! blaster shots, explosions, pickups and UI blips. Everything is plain
//! arithmetic on `f32`, so the same arguments always produce the same samples.

use crate::AudioClip;
use std::f32::consts::TAU;

/// Oscillator waveform used by [`tone`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Sine,
    Square,
    Triangle,
    Saw,
}

impl Wave {
    /// Evaluate one sample at `phase` in `0..1`.
    #[inline]
    pub fn sample(self, phase: f32) -> f32 {
        let p = phase - phase.floor();
        match self {
            Wave::Sine => (p * TAU).sin(),
            Wave::Square => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Wave::Triangle => {
                if p < 0.25 {
                    p * 4.0
                } else if p < 0.75 {
                    2.0 - p * 4.0
                } else {
                    p * 4.0 - 4.0
                }
            }
            Wave::Saw => p * 2.0 - 1.0,
        }
    }
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

fn frame_count(seconds: f32, sample_rate: u32) -> usize {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    let n = (seconds * sample_rate.max(1) as f32).round();
    if !n.is_finite() || n <= 0.0 {
        0
    } else {
        n.min(60.0 * 192_000.0) as usize
    }
}

/// Edge fade length in seconds (linear fade in/out that keeps the first and
/// last samples at zero, so short clips never click).
fn edge_fade(t: f32, seconds: f32) -> f32 {
    let f = (seconds * 0.25).min(0.0025).max(0.0);
    if f <= 0.0 {
        return 1.0;
    }
    let a = (t / f).clamp(0.0, 1.0);
    let b = ((seconds - t) / f).clamp(0.0, 1.0);
    a.min(b)
}

/// Swept oscillator with an exponential decay envelope.
///
/// The frequency glides from `freq_start` to `freq_end` (exponentially while
/// both are positive — musical pitch sweeps; linearly otherwise). The
/// amplitude is `amplitude * exp(-decay * t)` with `decay >= 0` (per second),
/// plus a ≤ 2.5 ms linear fade at both ends so the clip never clicks. The clip
/// is stereo with identical channels. Invalid numbers (`NaN`/infinite
/// frequency, amplitude or decay) fall back to safe defaults; a non-positive or
/// non-finite `seconds` yields an empty clip.
#[allow(clippy::too_many_arguments)]
pub fn tone(
    freq_start: f32,
    freq_end: f32,
    seconds: f32,
    sample_rate: u32,
    amplitude: f32,
    decay: f32,
    wave: Wave,
) -> AudioClip {
    let sr = sample_rate.max(1);
    let frames = frame_count(seconds, sr);
    let f0 = finite_or(freq_start, 440.0).clamp(1.0, 20_000.0);
    let f1 = finite_or(freq_end, f0).clamp(1.0, 20_000.0);
    let amp = finite_or(amplitude, 0.0).clamp(-1.0, 1.0);
    let dec = finite_or(decay, 0.0).max(0.0);
    let dur = frames as f32 / sr as f32;
    let mut samples = Vec::with_capacity(frames * 2);
    let mut phase = 0.0f32;
    let exp_sweep = freq_start > 0.0 && freq_end > 0.0 && (f0 / f1).abs() < 1e6 && (f1 / f0).abs() < 1e6;
    for i in 0..frames {
        let t = i as f32 / sr as f32;
        let u = if frames > 1 { i as f32 / (frames - 1) as f32 } else { 0.0 };
        let f = if exp_sweep {
            f0 * (f1 / f0).powf(u)
        } else {
            f0 + (f1 - f0) * u
        };
        phase += f / sr as f32;
        if phase >= 1024.0 {
            phase -= phase.floor();
        }
        let env = (-dec * t).exp() * edge_fade(t, dur);
        let v = (wave.sample(phase) * amp * env).clamp(-1.0, 1.0);
        samples.push(v);
        samples.push(v);
    }
    let name = format!("tone {:?} {:.0}->{:.0} Hz", wave, f0, f1);
    AudioClip::from_stereo(name, sr, samples)
}

/// Deterministic filtered-noise burst with an exponential decay envelope.
///
/// Uniform noise in `-1..1` from two independent xorshift generators (slight
/// stereo width: left and right use different channels), a one-pole lowpass
/// (`lowpass` in `0..1`: small values give a dark rumble, `1.0` is raw white
/// noise), amplitude `amplitude * exp(-decay * t)` and a ≤ 2.5 ms linear edge
/// fade. The same `seed` always yields the same clip.
pub fn noise_burst(
    seconds: f32,
    sample_rate: u32,
    amplitude: f32,
    decay: f32,
    seed: u32,
    lowpass: f32,
) -> AudioClip {
    let sr = sample_rate.max(1);
    let frames = frame_count(seconds, sr);
    let amp = finite_or(amplitude, 0.0).clamp(-1.0, 1.0);
    let dec = finite_or(decay, 0.0).max(0.0);
    let k = finite_or(lowpass, 1.0).clamp(0.001, 1.0);
    let dur = frames as f32 / sr as f32;
    let mut xl = if seed == 0 { 0x9E37_79B9 } else { seed };
    let mut xr = (xl ^ 0x85EB_CA6B).rotate_left(7) | 1;
    let mut yl = 0.0f32;
    let mut yr = 0.0f32;
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / sr as f32;
        xl ^= xl << 13;
        xl ^= xl >> 17;
        xl ^= xl << 5;
        xr ^= xr << 13;
        xr ^= xr >> 17;
        xr ^= xr << 5;
        let nl = (xl >> 8) as f32 / 8_388_608.0 - 1.0;
        let nr = (xr >> 8) as f32 / 8_388_608.0 - 1.0;
        yl += k * (nl - yl);
        yr += k * (nr - yr);
        let env = (-dec * t).exp() * edge_fade(t, dur);
        samples.push((yl * amp * env).clamp(-1.0, 1.0));
        samples.push((yr * amp * env).clamp(-1.0, 1.0));
    }
    let name = format!("noise {:.2} s lp {:.2} seed {}", seconds, k, seed);
    AudioClip::from_stereo(name, sr, samples)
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

    #[test]
    fn tone_is_deterministic_bounded_and_decays() {
        let a = tone(880.0, 220.0, 0.2, 44100, 0.5, 15.0, Wave::Sine);
        let b = tone(880.0, 220.0, 0.2, 44100, 0.5, 15.0, Wave::Sine);
        assert_eq!(a, b, "same arguments must give the same clip");
        assert_eq!(a.frames, 8820);
        assert_eq!(a.samples.len(), a.frames * 2);
        assert!(a.samples.iter().all(|v| v.is_finite() && v.abs() <= 0.5 + 1e-6));
        assert!(a.samples.chunks_exact(2).all(|p| (p[0] - p[1]).abs() < 1e-7), "tone is centred");
        // Edges fade from/to silence (first sample is exactly zero, the tail fades below 1 %).
        assert!(a.samples[0].abs() < 1e-6, "first sample must start from zero");
        let tail_peak = a.samples[a.samples.len() - 24..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail_peak < 0.01, "tail must fade out: peak {}", tail_peak);
        // Exponential decay: the first 20 ms are much louder than the last 20 ms.
        let head = rms(&a.samples[..(882 * 2)]);
        let tail = rms(&a.samples[a.samples.len() - 882 * 2..]);
        assert!(head > 5.0 * tail, "envelope must decay: head {} tail {}", head, tail);
        assert!(head > 0.1 && tail < 0.04, "levels: head {} tail {}", head, tail);
        // A 880->220 Hz sweep over 0.2 s makes ~110 oscillations -> ~220 zero crossings.
        let mut crossings = 0usize;
        for w in a.samples.chunks_exact(2).map(|p| p[0]).collect::<Vec<_>>().windows(2) {
            if (w[0] >= 0.0) != (w[1] >= 0.0) {
                crossings += 1;
            }
        }
        assert!((180..=260).contains(&crossings), "sweep zero crossings: {}", crossings);
        // Every waveform produces a bounded, non-silent clip.
        for w in [Wave::Square, Wave::Triangle, Wave::Saw] {
            let c = tone(440.0, 440.0, 0.05, 8000, 0.8, 2.0, w);
            assert_eq!(c.frames, 400);
            assert!(c.samples.iter().all(|v| v.is_finite() && v.abs() <= 0.8 + 1e-6));
            assert!(rms(&c.samples) > 0.2, "{:?} too quiet: {}", w, rms(&c.samples));
        }
        // Wave shapes at fixed phases.
        assert!((Wave::Square.sample(0.25) - 1.0).abs() < 1e-6 && (Wave::Square.sample(0.75) + 1.0).abs() < 1e-6);
        assert!((Wave::Triangle.sample(0.0)).abs() < 1e-6 && (Wave::Triangle.sample(0.5)).abs() < 1e-6);
        assert!((Wave::Triangle.sample(0.25) - 1.0).abs() < 1e-6);
        assert!((Wave::Saw.sample(0.0) + 1.0).abs() < 1e-6 && (Wave::Saw.sample(0.5)).abs() < 1e-6);
    }

    #[test]
    fn noise_burst_is_deterministic_bounded_and_filtered() {
        let a = noise_burst(0.4, 44100, 0.6, 8.0, 42, 0.5);
        let b = noise_burst(0.4, 44100, 0.6, 8.0, 42, 0.5);
        let c = noise_burst(0.4, 44100, 0.6, 8.0, 43, 0.5);
        assert_eq!(a, b, "same seed must give the same burst");
        assert_ne!(a.samples, c.samples, "different seeds must differ");
        assert_eq!(a.frames, 17640);
        assert!(a.samples.iter().all(|v| v.is_finite() && v.abs() <= 0.6 + 1e-6));
        // Stereo width: the two channels are not identical.
        let diff = a.samples.chunks_exact(2).filter(|p| (p[0] - p[1]).abs() > 1e-4).count();
        assert!(diff > 1000, "noise should have stereo width: {} frames differ", diff);
        // Decay: start much louder than the tail.
        let head = rms(&a.samples[..(2205 * 2)]);
        let tail = rms(&a.samples[a.samples.len() - 2205 * 2..]);
        assert!(head > 4.0 * tail, "noise envelope must decay: head {} tail {}", head, tail);
        // A stronger lowpass smooths adjacent samples more than raw noise.
        let raw = noise_burst(0.2, 44100, 0.6, 0.5, 7, 1.0);
        let dark = noise_burst(0.2, 44100, 0.6, 0.5, 7, 0.05);
        let rough = |clip: &AudioClip| {
            let mid: Vec<f32> = clip.samples.chunks_exact(2).map(|p| p[0]).collect();
            mid.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (mid.len() - 1) as f32
        };
        assert!(rough(&dark) < rough(&raw) * 0.6, "lowpass must smooth: dark {} raw {}", rough(&dark), rough(&raw));
        assert!(rms(&dark.samples) < rms(&raw.samples), "filtered noise is quieter");
    }

    #[test]
    fn synth_edge_cases_stay_safe() {
        assert_eq!(tone(440.0, 440.0, 0.0, 44100, 0.5, 1.0, Wave::Sine).frames, 0);
        assert_eq!(tone(440.0, 440.0, -1.0, 44100, 0.5, 1.0, Wave::Sine).frames, 0);
        assert_eq!(tone(440.0, 440.0, f32::NAN, 44100, 0.5, 1.0, Wave::Sine).frames, 0);
        assert_eq!(noise_burst(0.0, 44100, 0.5, 1.0, 1, 0.5).frames, 0);
        // Zero amplitude is silence of the right length.
        let silent = tone(440.0, 440.0, 0.05, 8000, 0.0, 1.0, Wave::Saw);
        assert_eq!(silent.frames, 400);
        assert!(silent.samples.iter().all(|v| *v == 0.0));
        let silent_n = noise_burst(0.05, 8000, 0.0, 1.0, 1, 0.5);
        assert_eq!(silent_n.frames, 400);
        assert!(silent_n.samples.iter().all(|v| *v == 0.0));
        // Pathological arguments never panic and never produce NaN/inf.
        let weird = tone(f32::NAN, f32::INFINITY, 0.05, 8000, 5.0, f32::NAN, Wave::Square);
        assert_eq!(weird.frames, 400);
        assert!(weird.samples.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        let weird_n = noise_burst(0.05, 8000, f32::NAN, -5.0, 0, f32::NAN);
        assert!(weird_n.samples.iter().all(|v| v.is_finite()));
        // Duration does not depend on the sample rate.
        let lo = tone(300.0, 600.0, 0.25, 8000, 0.4, 4.0, Wave::Triangle);
        let hi = tone(300.0, 600.0, 0.25, 48000, 0.4, 4.0, Wave::Triangle);
        assert_eq!(lo.frames, 2000);
        assert_eq!(hi.frames, 12000);
        assert!((lo.duration() - hi.duration()).abs() < 1e-4);
        // Non-positive decay means no decay (envelope only fades at the edges).
        let flat = tone(440.0, 440.0, 0.1, 8000, 0.5, -3.0, Wave::Sine);
        assert!(rms(&flat.samples) > 0.3, "negative decay must be clamped to 0");
        // Clips are valid WAV sources (encode/decode roundtrip keeps the shape).
        let bytes = hi.to_wav_pcm16();
        let back = AudioClip::from_wav_bytes(&bytes).expect("synth clip must encode as WAV");
        assert_eq!(back.frames, hi.frames);
        assert_eq!(back.sample_rate, 48000);
    }
}
