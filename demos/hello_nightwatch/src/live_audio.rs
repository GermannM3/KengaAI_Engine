//! Live mixer playback for the interactive episode (P0-3).
//!
//! Builds the soundtrack at startup with `kengai_audio` (seamless rain loop, dark
//! pad loop, outcome ambients, synthesized SFX with filters/reverb), starts the
//! waveOut output (`open_output`) and plays everything through one `AudioMixer`:
//! looping ambience on the Music bus, SFX on the Sfx bus, pause via
//! `set_paused`, outcome crossfades via `crossfade_music`. If no audio device is
//! available the game keeps running silently.

use std::sync::{Arc, Mutex};

use kengai_audio::{
    bandpass, delay, highpass, lowpass, noise_burst, open_output, reverb, tone, AudioClip, AudioMixer, AudioOutput, Bus, PlayParams, VoiceId, Wave,
};

pub const SR: u32 = 48_000;

/// Make a noise/tone buffer seamlessly loopable: the first `fade` samples are an
/// equal-power crossfade between the head and the tail of the extra `fade` samples.
fn make_seamless(mut x: Vec<f32>, fade: usize, channels: usize) -> Vec<f32> {
    let frames = x.len() / channels;
    let f = fade.min(frames / 3).max(1);
    let out_frames = frames - f;
    let mut out = vec![0.0f32; out_frames * channels];
    for i in 0..out_frames {
        for c in 0..channels {
            let v = if i < f {
                let t = i as f32 / f as f32;
                let a = (t * std::f32::consts::FRAC_PI_2).sin();
                let b = (t * std::f32::consts::FRAC_PI_2).cos();
                x[(i * channels) + c] * a + x[((out_frames + i) * channels) + c] * b
            } else {
                x[(i * channels) + c]
            };
            out[i * channels + c] = v;
        }
    }
    out
}

/// Decorrelated stereo rain: band-limited hiss + low rumble per channel.
fn rain_clip(secs: f32) -> AudioClip {
    let frames = (secs * SR as f32) as usize;
    let fade = (SR as f32 * 0.35) as usize;
    let total = frames + fade;
    let mut samples = vec![0.0f32; total * 2];
    let mut rng = 0x1234_5678u32;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        (rng & 0x00FF_FFFF) as f32 / 8_388_608.0 - 1.0
    };
    // one-pole lowpass states for hiss (two bands) and rumble
    let a_hiss = 1.0 - (-2.0 * std::f32::consts::PI * 2600.0 / SR as f32).exp();
    let a_pat = 1.0 - (-2.0 * std::f32::consts::PI * 900.0 / SR as f32).exp();
    let a_rum = 1.0 - (-2.0 * std::f32::consts::PI * 90.0 / SR as f32).exp();
    let a_lp = 1.0 - (-2.0 * std::f32::consts::PI * 520.0 / SR as f32).exp();
    for c in 0..2 {
        let (mut h, mut p, mut r, mut l) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for i in 0..total {
            let n = next();
            h += a_hiss * (n - h);
            p += a_pat * (n - p);
            r += a_rum * (n - r);
            l += a_lp * (r - l);
            // gentle slow swell so the loop breathes (periodic over the loop)
            let ph = i as f32 / frames as f32 * std::f32::consts::TAU;
            let swell = 1.0 + 0.10 * ph.sin() + 0.05 * (2.0 * ph).cos();
            samples[i * 2 + c] = (h * 0.55 + (p - l) * 0.75 + l * 1.6) * 0.29 * swell;
        }
    }
    let seamless = make_seamless(samples, fade, 2);
    AudioClip::from_stereo("rain_loop", SR, seamless)
}

/// Dark periodic pad (E minor, frequencies snapped to the loop period so the loop is phase-continuous).
fn pad_clip(name: &str, notes: &[f32], secs: f32, amp: f32, bright: bool) -> AudioClip {
    let frames = (secs * SR as f32) as usize;
    let mut samples = vec![0.0f32; frames * 2];
    let two_pi = std::f32::consts::TAU;
    for (k, &f) in notes.iter().enumerate() {
        let f0 = (f * secs).round() / secs; // integer number of cycles in the loop
        let lfo_hz = 1.0 + (k % 3) as f32; // integer LFO cycles per loop
        for i in 0..frames {
            let ph = two_pi * f0 * i as f32 / SR as f32;
            let lfo = 0.72 + 0.28 * (two_pi * lfo_hz * i as f32 / SR as f32 + k as f32 * 0.7).sin();
            let v = if bright { ph.sin() + 0.25 * (2.0 * ph).sin() } else { ph.sin() };
            let a = amp * lfo / (1.0 + k as f32 * 0.35);
            // slight stereo detune by using different phase in the right channel
            samples[i * 2] += v * a;
            samples[i * 2 + 1] += (v * 0.92 + 0.08 * (ph + 0.5).sin()) * a;
        }
    }
    // periodic noise bed
    let noise_frames = (secs * SR as f32) as usize;
    let mut n = vec![0.0f32; noise_frames * 2];
    let mut rng = 0x9E37_79B9u32;
    for v in n.iter_mut() {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        *v = (rng & 0xFFFF) as f32 / 32_768.0 - 1.0;
    }
    let fade = (SR as f32 * 0.5) as usize;
    let noisy = make_seamless(n, fade, 2);
    for (i, s) in noisy.iter().enumerate().take(samples.len()) {
        samples[i] += s * 0.035;
    }
    AudioClip::from_stereo(name, SR, samples)
}

fn sfx(name: &str, clip: AudioClip) -> Arc<AudioClip> {
    Arc::new(AudioClip::from_stereo(name, clip.sample_rate, clip.samples))
}

/// Mixer handle + prebuilt clips used by the interactive episode.
pub struct LiveAudio {
    pub mixer: Arc<Mutex<AudioMixer>>,
    output: Option<AudioOutput>,
    rng: u32,
    pub rain: Arc<AudioClip>,
    pub pad: Arc<AudioClip>,
    pub win_amb: Arc<AudioClip>,
    pub lose_amb: Arc<AudioClip>,
    shot: Arc<AudioClip>,
    hit: Arc<AudioClip>,
    growl: Arc<AudioClip>,
    roar: Arc<AudioClip>,
    death: Arc<AudioClip>,
    block: Arc<AudioClip>,
    dash: Arc<AudioClip>,
    hurt: Arc<AudioClip>,
    wave: Arc<AudioClip>,
    victory: Arc<AudioClip>,
    defeat: Arc<AudioClip>,
    rain_voice: Option<VoiceId>,
    pub events_played: u32,
    pub paused: bool,
}

impl LiveAudio {
    /// Build clips and open the waveOut device. Returns `None` when no output is available.
    pub fn start() -> Option<LiveAudio> {
        let sr = SR;
        let mixer = Arc::new(Mutex::new(AudioMixer::new(sr)));
        {
            let mut m = mixer.lock().unwrap();
            m.set_bus_volume(Bus::Master, 0.9);
            m.set_bus_volume(Bus::Music, 0.85);
            m.set_bus_volume(Bus::Sfx, 0.95);
        }
        let rain = Arc::new(rain_clip(4.0));
        let pad = Arc::new(pad_clip("pad_loop", &[82.4, 123.5, 164.8, 196.0, 246.9, 329.6], 6.0, 0.040, false));
        let win_amb = Arc::new(pad_clip("win_amb", &[261.6, 329.6, 392.0, 523.3, 659.3], 4.0, 0.055, true));
        let lose_amb = Arc::new(pad_clip("lose_amb", &[73.4, 110.0, 146.8, 174.6], 4.5, 0.055, false));
        let shot = sfx("shot", lowpass(&delay(&tone(1500.0, 320.0, 0.14, sr, 0.24, 9.0, Wave::Square), 0.05, 0.3, 0.25), 3_800.0));
        let hit = sfx(
            "hit",
            lowpass(
                &AudioClip::from_stereo(
                    "hit_mix",
                    sr,
                    {
                        let a = lowpass(&tone(200.0, 80.0, 0.14, sr, 0.26, 10.0, Wave::Saw), 1_400.0);
                        let b = lowpass(&noise_burst(0.14, sr, 0.22, 14.0, 53, 0.6), 3_200.0);
                        let n = a.samples.len().max(b.samples.len());
                        let mut v = vec![0.0f32; n];
                        for i in 0..n {
                            if i < a.samples.len() {
                                v[i] += a.samples[i];
                            }
                            if i < b.samples.len() {
                                v[i] += b.samples[i];
                            }
                        }
                        v
                    },
                ),
                4_200.0,
            ),
        );
        let growl = sfx("growl", reverb(&lowpass(&tone(128.0, 78.0, 0.55, sr, 0.22, 2.2, Wave::Saw), 900.0), 0.72, 0.4, 0.35, 0.5));
        let roar = sfx(
            "roar",
            reverb(
                &lowpass(
                    &AudioClip::from_stereo(
                        "roar_mix",
                        sr,
                        {
                            let a = tone(120.0, 66.0, 0.9, sr, 0.30, 1.8, Wave::Saw);
                            let b = tone(240.0, 132.0, 0.9, sr, 0.14, 2.2, Wave::Square);
                            let c = noise_burst(0.9, sr, 0.22, 2.0, 113, 0.25);
                            let n = a.samples.len().max(b.samples.len()).max(c.samples.len());
                            let mut v = vec![0.0f32; n];
                            for i in 0..n {
                                if i < a.samples.len() {
                                    v[i] += a.samples[i];
                                }
                                if i < b.samples.len() {
                                    v[i] += b.samples[i];
                                }
                                if i < c.samples.len() {
                                    v[i] += c.samples[i];
                                }
                            }
                            v
                        },
                    ),
                    1_200.0,
                ),
                0.82,
                0.38,
                0.45,
                0.9,
            ),
        );
        let death = sfx(
            "death",
            reverb(
                &lowpass(
                    &AudioClip::from_stereo(
                        "death_mix",
                        sr,
                        {
                            let a = tone(170.0, 48.0, 0.5, sr, 0.24, 2.4, Wave::Saw);
                            let b = noise_burst(0.5, sr, 0.18, 3.4, 61, 0.2);
                            let n = a.samples.len().max(b.samples.len());
                            let mut v = vec![0.0f32; n];
                            for i in 0..n {
                                if i < a.samples.len() {
                                    v[i] += a.samples[i];
                                }
                                if i < b.samples.len() {
                                    v[i] += b.samples[i];
                                }
                            }
                            v
                        },
                    ),
                    1_000.0,
                ),
                0.7,
                0.4,
                0.35,
                0.6,
            ),
        );
        let block = sfx("block", reverb(&tone(980.0, 640.0, 0.16, sr, 0.18, 10.0, Wave::Triangle), 0.6, 0.3, 0.3, 0.4));
        let dash = sfx("dash", highpass(&noise_burst(0.22, sr, 0.20, 8.0, 77, 0.9), 900.0));
        let hurt = sfx("hurt", lowpass(&AudioClip::from_stereo("hurt_mix", sr, {
            let a = tone(190.0, 88.0, 0.26, sr, 0.24, 6.0, Wave::Saw);
            let b = noise_burst(0.20, sr, 0.18, 10.0, 19, 0.4);
            let n = a.samples.len().max(b.samples.len());
            let mut v = vec![0.0f32; n];
            for i in 0..n {
                if i < a.samples.len() { v[i] += a.samples[i]; }
                if i < b.samples.len() { v[i] += b.samples[i]; }
            }
            v
        }), 1_500.0));
        let wave = sfx("wave", reverb(&AudioClip::from_stereo("wave_mix", sr, {
            let a = tone(392.0, 392.0, 0.22, sr, 0.16, 2.4, Wave::Triangle);
            let b = tone(587.3, 587.3, 0.3, sr, 0.14, 2.0, Wave::Triangle);
            let frames = (0.55 * sr as f32) as usize;
            let mut v = vec![0.0f32; frames * 2];
            let off = (0.16 * sr as f32) as usize;
            for f in 0..frames {
                if f < a.frames {
                    v[f * 2] += a.samples[f * 2];
                    v[f * 2 + 1] += a.samples[f * 2 + 1];
                }
                if f >= off && f - off < b.frames {
                    v[f * 2] += b.samples[(f - off) * 2];
                    v[f * 2 + 1] += b.samples[(f - off) * 2 + 1];
                }
            }
            v
        }), 0.72, 0.35, 0.4, 0.7));
        let victory = sfx("victory", reverb(&AudioClip::from_stereo("vic_mix", sr, {
            let notes = [523.3f32, 659.3, 784.0, 1046.5];
            let frames = (1.6 * sr as f32) as usize;
            let mut v = vec![0.0f32; frames * 2];
            for (k, &f) in notes.iter().enumerate() {
                let c = tone(f, f, 1.2, sr, 0.16, 2.2, Wave::Sine);
                let s0 = (k as f32 * 0.11 * sr as f32) as usize;
                let nf = c.frames.min(frames.saturating_sub(s0));
                for i in 0..nf {
                    v[(s0 + i) * 2] += c.samples[i * 2];
                    v[(s0 + i) * 2 + 1] += c.samples[i * 2 + 1];
                }
            }
            v
        }), 0.75, 0.3, 0.45, 1.0));
        let defeat = sfx("defeat", reverb(&AudioClip::from_stereo("def_mix", sr, {
            let a = tone(196.0, 98.0, 1.3, sr, 0.22, 1.8, Wave::Saw);
            let b = tone(98.0, 49.0, 1.4, sr, 0.18, 1.5, Wave::Sine);
            let n = a.samples.len().min(b.samples.len());
            let mut v = vec![0.0f32; n];
            for i in 0..n {
                v[i] = a.samples[i] + b.samples[i];
            }
            v
        }), 0.8, 0.4, 0.45, 1.2));

        let output = match open_output(mixer.clone(), sr) {
            Ok(o) => Some(o),
            Err(e) => {
                eprintln!("[hello_nightwatch] audio output unavailable ({e}) — running silently");
                None
            }
        };
        let mut la = LiveAudio {
            mixer,
            output,
            rng: 0xA11C_E5u32,
            rain,
            pad,
            win_amb,
            lose_amb,
            shot,
            hit,
            growl,
            roar,
            death,
            block,
            dash,
            hurt,
            wave,
            victory,
            defeat,
            rain_voice: None,
            events_played: 0,
            paused: false,
        };
        if la.output.is_some() {
            la.start_ambient();
        }
        Some(la)
    }

    fn jitter(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng & 0xFFFF) as f32 / 65_536.0
    }

    pub fn output_running(&self) -> bool {
        self.output.as_ref().map(|o| o.is_running()).unwrap_or(false)
    }

    /// Start (or restart) the looping rain + pad ambience.
    pub fn start_ambient(&mut self) {
        if self.output.is_none() {
            return;
        }
        let mut m = self.mixer.lock().unwrap();
        m.set_paused(false);
        self.paused = false;
        if let Some(v) = self.rain_voice.take() {
            m.stop_voice(v, 0.25);
        }
        self.rain_voice = Some(m.play(self.rain.clone(), PlayParams::music(0.34, 0.8).with_looping(true)));
        m.crossfade_music(Some(self.pad.clone()), 0.42, 0.6);
    }

    /// Crossfade the music bus to the victory or defeat ambient and play the sting.
    pub fn set_outcome(&mut self, win: bool) {
        if self.output.is_none() {
            return;
        }
        let mut m = self.mixer.lock().unwrap();
        if let Some(v) = self.rain_voice.take() {
            m.stop_voice(v, 0.6);
        }
        if win {
            m.crossfade_music(Some(self.win_amb.clone()), 0.5, 0.9);
            m.play(self.victory.clone(), PlayParams::sfx(0.55, 0.0));
        } else {
            m.crossfade_music(Some(self.lose_amb.clone()), 0.5, 0.9);
            m.play(self.defeat.clone(), PlayParams::sfx(0.55, 0.0));
        }
        self.events_played += 1;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Ok(mut m) = self.mixer.lock() {
            m.set_paused(paused);
        }
    }

    fn sfx_at(&mut self, clip: Arc<AudioClip>, volume: f32, pan: f32) {
        if self.output.is_none() || self.paused {
            return;
        }
        let jit = (self.jitter() - 0.5) * 0.10;
        let mut params = PlayParams::sfx(volume, pan.clamp(-0.8, 0.8));
        params.speed = 1.0 + jit * 0.4;
        if let Ok(mut m) = self.mixer.lock() {
            m.play(clip, params);
        }
        self.events_played += 1;
    }

    pub fn shot(&mut self, pan: f32) {
        self.sfx_at(self.shot.clone(), 0.34, pan);
    }
    pub fn hit(&mut self, pan: f32) {
        self.sfx_at(self.hit.clone(), 0.42, pan);
    }
    pub fn growl(&mut self, pan: f32, boss: bool) {
        let c = if boss { self.roar.clone() } else { self.growl.clone() };
        self.sfx_at(c, if boss { 0.62 } else { 0.32 }, pan);
    }
    pub fn death(&mut self, pan: f32, boss: bool) {
        if boss {
            self.sfx_at(self.roar.clone(), 0.6, pan);
        }
        self.sfx_at(self.death.clone(), 0.44, pan);
    }
    pub fn block(&mut self, pan: f32) {
        self.sfx_at(self.block.clone(), 0.40, pan);
    }
    pub fn dash(&mut self, pan: f32) {
        self.sfx_at(self.dash.clone(), 0.34, pan);
    }
    pub fn hurt(&mut self, pan: f32) {
        self.sfx_at(self.hurt.clone(), 0.50, pan);
    }
    pub fn wave_start(&mut self) {
        self.sfx_at(self.wave.clone(), 0.42, 0.0);
    }

    pub fn shutdown(&mut self) {
        if let Some(o) = self.output.as_ref() {
            println!(
                "[hello_nightwatch] audio: backend={} sr={} events_played={} mixer_frames={} voices={}",
                kengai_audio::backend_name(),
                o.sample_rate(),
                self.events_played,
                o.frames_written(),
                self.mixer.lock().map(|m| m.active_voices()).unwrap_or(0)
            );
        }
        if let Ok(mut m) = self.mixer.lock() {
            m.stop_bus(Bus::Music, 0.05);
            m.stop_bus(Bus::Sfx, 0.05);
        }
        // Drop the output thread cleanly.
        if let Some(o) = self.output.take() {
            o.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seamless_boundary_is_continuous() {
        // ramp 0..1 over 1000 frames + 100 fade frames: the crossfaded loop wraps without a jump.
        let frames = 300usize;
        let mut x = vec![0.0f32; (frames + 40) * 2];
        for i in 0..(frames + 40) {
            let v = (i as f32 / (frames + 40) as f32) * 2.0 - 1.0;
            x[i * 2] = v;
            x[i * 2 + 1] = v;
        }
        let y = make_seamless(x, 40, 2);
        assert_eq!(y.len(), frames * 2);
        // wrap jump == original sample-to-sample step (tiny), not the full ramp jump
        let last = y[(frames - 1) * 2];
        let first = y[0];
        let step = (first - last).abs();
        assert!(step < 0.05, "wrap jump too big: {step}");
    }

    #[test]
    fn live_clips_have_expected_lengths_and_bounds() {
        let rain = rain_clip(1.0);
        assert_eq!(rain.frames, SR as usize);
        assert!(rain.samples.iter().all(|v| v.is_finite() && v.abs() <= 1.5));
        let pad = pad_clip("p", &[82.4, 123.5], 2.0, 0.05, false);
        assert_eq!(pad.frames, 2 * SR as usize);
        // loop wrap of the pad: continuous phase (tiny jump)
        let n = pad.samples.len();
        assert!(((pad.samples[0] - pad.samples[n - 2]).abs()) < 0.05);
        // rain loop wrap: jump across the loop boundary is comparable to a normal sample step
        let rn = rain.samples.len();
        let wrap = (rain.samples[0] - rain.samples[rn - 2]).abs();
        let local_max = (0..64)
            .map(|i| (rain.samples[i * 2] - rain.samples[(i + 1) * 2]).abs())
            .fold(0.0f32, f32::max);
        assert!(wrap < 0.08, "rain wrap jump {wrap}");
        assert!(wrap < local_max * 4.0 + 0.02, "rain wrap {wrap} vs local {local_max}");
    }
}
