//! Time-based effects for [`AudioClip`]: feedback echo ([`delay`]) and a small
//! Schroeder room reverb ([`reverb`]).
//!
//! Everything is plain `f32` arithmetic on the interleaved stereo samples, so
//! the result is deterministic and works offline (tests, tools, server-side
//! rendering) without any device. Both effects keep the dry signal and add a
//! wet part controlled by `mix` (`0` = dry only, `1` = wet only) and append a
//! tail so echoes / reverberation are not cut off abruptly.
//!
//! ```
//! use kengai_audio::{delay, reverb, AudioClip};
//! let dry = AudioClip::sine(440.0, 0.25, 48_000, 0.4);
//! let echo = delay(&dry, 0.08, 0.4, 0.5);
//! let room = reverb(&echo, 0.6, 0.4, 0.3, 0.6);
//! assert!(room.frames > echo.frames);
//! ```

use crate::AudioClip;

fn finite(v: f32, def: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        def
    }
}

/// Stereo feedback echo: the input is repeated every `delay_secs` with each
/// repeat multiplied by `feedback` (four repeats are rendered), then blended
/// with the dry signal by `mix`. The result length is
/// `clip.frames + 4 * delay_frames`; the right channel is delayed by a few
/// extra samples (haas-like widening when `delay_secs` is not tiny).
///
/// `delay_secs` is clamped to `0..2` (non-finite → `0.25`), `feedback` to
/// `0..0.95` (non-finite → `0.4`), `mix` to `0..1` (non-finite → `0.5`).
pub fn delay(clip: &AudioClip, delay_secs: f32, feedback: f32, mix: f32) -> AudioClip {
    let sr = clip.sample_rate.max(1);
    let d_secs = finite(delay_secs, 0.25).clamp(0.0, 2.0);
    let fb = finite(feedback, 0.4).clamp(0.0, 0.95);
    let mix = finite(mix, 0.5).clamp(0.0, 1.0);
    let d_l = ((d_secs * sr as f32).round() as usize).max(1);
    let d_r = d_l + (sr as usize / 3000).max(1); // small right-channel offset (haas)
    let repeats = 4usize;
    let out_frames = clip.frames + repeats * d_r.max(d_l);
    let mut out = vec![0.0f32; out_frames * 2];
    for ch in 0..2 {
        let d = if ch == 0 { d_l } else { d_r };
        // wet[n] = x[n - d] + fb * wet[n - d]
        let mut wet = vec![0.0f32; out_frames];
        for n in 0..out_frames {
            let x = if n >= d && n - d < clip.frames { clip.samples[(n - d) * 2 + ch] } else { 0.0 };
            let prev = if n >= d { wet[n - d] } else { 0.0 };
            wet[n] = x + fb * prev;
        }
        for n in 0..out_frames {
            let dry = if n < clip.frames { clip.samples[n * 2 + ch] } else { 0.0 };
            let w = wet[n];
            out[n * 2 + ch] = if w.is_finite() { dry * (1.0 - mix) + w * mix } else { dry };
        }
    }
    AudioClip::from_stereo(format!("{}-delay{}ms", clip.name, (d_secs * 1000.0).round() as i64), sr, out)
}

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
    feedback: f32,
    damp: f32,
}

impl Comb {
    fn new(len: usize, feedback: f32, damp: f32) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            store: 0.0,
            feedback,
            damp,
        }
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.buf[self.idx];
        self.store = y * (1.0 - self.damp) + self.store * self.damp;
        let v = x + self.store * self.feedback;
        self.buf[self.idx] = if v.is_finite() { v } else { 0.0 };
        self.idx = (self.idx + 1) % self.buf.len();
        y
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let bufout = self.buf[self.idx];
        let y = bufout - x;
        let v = x + bufout * 0.5;
        self.buf[self.idx] = if v.is_finite() { v } else { 0.0 };
        self.idx = (self.idx + 1) % self.buf.len();
        y
    }
}

/// Schroeder room reverb: four parallel damped comb filters followed by two
/// series all-pass filters per channel (right-channel delays are slightly
/// longer for stereo width), then blended with the dry signal by `mix`. The
/// result length is `clip.frames + tail_frames` where `tail_frames =
/// tail_secs * sample_rate`.
///
/// `room_size` (`0.1..1`, larger = longer tail), `damping` (`0..1`, larger =
/// darker tail), `mix` (`0..1`) and `tail_secs` (`0..4`) are clamped;
/// non-finite arguments fall back to `0.6 / 0.4 / 0.3 / 0.6`.
pub fn reverb(clip: &AudioClip, room_size: f32, damping: f32, mix: f32, tail_secs: f32) -> AudioClip {
    let sr = clip.sample_rate.max(1);
    let room = finite(room_size, 0.6).clamp(0.1, 1.0);
    let damp = finite(damping, 0.4).clamp(0.0, 1.0) * 0.6;
    let mix = finite(mix, 0.3).clamp(0.0, 1.0);
    let tail = finite(tail_secs, 0.6).clamp(0.0, 4.0);
    let tail_frames = (tail * sr as f32).round() as usize;
    let out_frames = clip.frames + tail_frames;
    let scale = sr as f32 / 44_100.0;
    // Freeverb-style comb / all-pass lengths at 44.1 kHz.
    let comb_l = [1116.0f32, 1188.0, 1277.0, 1356.0];
    let comb_stereo = 23.0f32;
    let all_l = [556.0f32, 441.0];
    let all_stereo = 23.0f32;
    let fb = 0.70 + room * 0.28;
    let mut out = vec![0.0f32; out_frames * 2];
    for ch in 0..2 {
        let off = if ch == 0 { 0.0 } else { comb_stereo };
        let mut combs: Vec<Comb> = comb_l
            .iter()
            .map(|len| {
                let n = (((len + off) * scale) as usize).max(8);
                Comb::new(n, fb, damp)
            })
            .collect();
        let aoff = if ch == 0 { 0.0 } else { all_stereo };
        let mut aps: Vec<Allpass> = all_l.iter().map(|len| Allpass::new((((len + aoff) * scale) as usize).max(4))).collect();
        let mut wet = vec![0.0f32; out_frames];
        for n in 0..out_frames {
            let x = if n < clip.frames { clip.samples[n * 2 + ch] } else { 0.0 };
            let mut acc = 0.0f32;
            for c in combs.iter_mut() {
                acc += c.process(x);
            }
            acc *= 0.25;
            for ap in aps.iter_mut() {
                acc = ap.process(acc);
            }
            wet[n] = acc;
        }
        for n in 0..out_frames {
            let dry = if n < clip.frames { clip.samples[n * 2 + ch] } else { 0.0 };
            let w = wet[n];
            out[n * 2 + ch] = if w.is_finite() { dry * (1.0 - mix) + w * mix } else { dry };
        }
    }
    AudioClip::from_stereo(format!("{}-reverb{}", clip.name, (room * 100.0).round() as i64), sr, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn impulse(frames: usize, sr: u32, amp: f32) -> AudioClip {
        let mut s = vec![0.0f32; frames * 2];
        s[0] = amp;
        s[1] = amp;
        AudioClip::from_stereo("imp", sr, s)
    }

    fn energy(clip: &AudioClip, from_frame: usize, to_frame: usize) -> f32 {
        let a = from_frame.min(clip.frames) * 2;
        let b = to_frame.min(clip.frames) * 2;
        clip.samples[a..b].iter().map(|s| s * s).sum()
    }

    #[test]
    fn delay_produces_echoes_with_feedback() {
        let sr = 48_000;
        let imp = impulse(4_800, sr, 1.0); // 0.1 s
        let d = delay(&imp, 0.05, 0.5, 1.0); // 2400 frames, 4 repeats
        assert!(d.name.starts_with("imp-delay50ms"));
        assert_eq!(d.sample_rate, sr);
        // delay_frames = 2400 + right-channel haas offset (sr / 3000 = 16), four repeats.
        assert_eq!(d.frames, 4_800 + 4 * (2_400 + 48_000 / 3_000));
        let get = |frame: usize| d.samples[frame * 2];
        assert!((get(0) - 0.0).abs() < 1e-6, "mix=1: dry is gone, echo starts at the delay");
        assert!((get(2_400) - 1.0).abs() < 1e-3, "first echo: {}", get(2_400));
        assert!((get(4_800) - 0.5).abs() < 1e-3, "second echo: {}", get(4_800));
        assert!((get(7_200) - 0.25).abs() < 1e-3, "third echo: {}", get(7_200));
        assert!((get(9_600) - 0.125).abs() < 1e-3, "fourth echo: {}", get(9_600));
        // Everything around the echo positions stays silent for an impulse input.
        assert!(energy(&d, 10, 2_300) < 1e-9);
        // Feedback 0 -> a single echo, no later repeats; deterministic.
        let single = delay(&imp, 0.05, 0.0, 1.0);
        assert!((single.samples[2_400 * 2] - 1.0).abs() < 1e-3);
        assert!(energy(&single, 2_500, single.frames) < 1e-9);
        assert_eq!(d.samples, delay(&imp, 0.05, 0.5, 1.0).samples);
    }

    #[test]
    fn delay_mix_zero_keeps_dry() {
        let sr = 48_000;
        let dry = AudioClip::sine(330.0, 0.2, sr, 0.5);
        let out = delay(&dry, 0.03, 0.6, 0.0);
        assert_eq!(out.frames, dry.frames + 4 * ((0.03 * sr as f32).round() as usize + (sr as usize / 3000).max(1)));
        assert_eq!(&out.samples[..dry.samples.len()], &dry.samples[..], "mix=0 must be bit-exact dry");
        assert!(energy(&out, dry.frames, out.frames) < 1e-9, "tail must be silent at mix=0");
    }

    #[test]
    fn reverb_has_decaying_tail_and_keeps_dry_at_zero_mix() {
        let sr = 48_000;
        let imp = impulse(2_400, sr, 1.0); // 0.05 s
        let room = reverb(&imp, 0.8, 0.2, 1.0, 0.5);
        assert!(room.name.starts_with("imp-reverb80"));
        assert_eq!(room.frames, 2_400 + 24_000);
        assert!(room.samples.iter().all(|s| s.is_finite()));
        let e1 = energy(&room, 2_400, 2_400 + 7_200);
        let e2 = energy(&room, 9_600, 9_600 + 7_200);
        let e3 = energy(&room, 16_800, 26_400);
        assert!(e1 > 1e-4, "reverb tail must carry energy: {e1}");
        assert!(e1 > e2 && e2 > e3, "tail must decay: {e1} > {e2} > {e3}");
        // Larger room -> more tail energy; dry-only mix keeps the input unchanged.
        let small = reverb(&imp, 0.2, 0.2, 1.0, 0.5);
        let big = reverb(&imp, 1.0, 0.2, 1.0, 0.5);
        assert!(energy(&big, 2_400, big.frames) > energy(&small, 2_400, small.frames));
        let dry_only = reverb(&imp, 0.8, 0.2, 0.0, 0.5);
        assert_eq!(&dry_only.samples[..imp.samples.len()], &imp.samples[..]);
        assert!(energy(&dry_only, imp.frames, dry_only.frames) < 1e-9);
        // More damping -> darker (less) tail energy for the same room.
        let bright = reverb(&imp, 0.8, 0.0, 1.0, 0.5);
        let dark = reverb(&imp, 0.8, 1.0, 1.0, 0.5);
        assert!(energy(&bright, 2_400, bright.frames) > energy(&dark, 2_400, dark.frames));
        // Deterministic and stereo-decorrelated (channels differ).
        let again = reverb(&imp, 0.8, 0.2, 1.0, 0.5);
        assert_eq!(room.samples, again.samples);
        let diff = room.samples.chunks_exact(2).any(|p| (p[0] - p[1]).abs() > 1e-4);
        assert!(diff, "left/right reverb tails must differ");
    }

    #[test]
    fn effects_clamp_bad_arguments_and_stay_finite() {
        let sr = 48_000;
        let noise = AudioClip::noise(0.1, sr, 0.5, 5);
        for (d, fb, mix) in [(f32::NAN, f32::NAN, f32::NAN), (-1.0, 5.0, 9.0), (1e9, -3.0, -1.0), (f32::INFINITY, 0.0, 1.0)] {
            let out = delay(&noise, d, fb, mix);
            assert!(out.frames >= noise.frames && out.samples.iter().all(|s| s.is_finite()), "delay d={d} fb={fb} mix={mix}");
        }
        for (room, damp, mix, tail) in [(f32::NAN, f32::NAN, f32::NAN, f32::NAN), (-3.0, 5.0, 2.0, 99.0), (0.5, -1.0, -1.0, -2.0), (f32::INFINITY, 0.5, 0.5, 0.2)] {
            let out = reverb(&noise, room, damp, mix, tail);
            assert!(out.frames >= noise.frames && out.samples.iter().all(|s| s.is_finite()), "reverb room={room} damp={damp} mix={mix} tail={tail}");
        }
        // tail_secs = 0 -> no extra frames.
        assert_eq!(reverb(&noise, 0.5, 0.5, 0.3, 0.0).frames, noise.frames);
        // Delay of 0 s still works (clamped to 1 frame) and stays finite.
        let tiny = delay(&noise, 0.0, 0.3, 0.4);
        assert!(tiny.frames > noise.frames && tiny.samples.iter().all(|s| s.is_finite()));
    }
}
