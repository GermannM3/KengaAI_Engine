//! KengaAI Audio: dependency-free audio decoding, mixing and buses.
//!
//! Everything is plain Rust (`f32`/`f64` + `Vec` + `Arc`), so the mixer is
//! deterministic and works offline (tests, tools, server-side rendering) as
//! well as in a game runtime. Output is interleaved stereo `f32` frames in
//! `-1..1`; the host (a game runtime or `audio_rodio`) sends the buffer to the
//! sound card.
//!
//! - [`AudioClip`] — stereo clip (`sample_rate`, interleaved `samples`):
//!   [`AudioClip::from_wav_bytes`] decodes RIFF/WAVE PCM 8/16/24/32-bit,
//!   IEEE float 32/64-bit and WAVE_FORMAT_EXTENSIBLE; [`AudioClip::to_wav_pcm16`]
//!   encodes back; [`AudioClip::sine`]/[`AudioClip::noise`] synthesize clips.
//! - [`AudioMixer`] — up to [`MAX_VOICES`] voices with independent sample
//!   rates (linear resampling), speed, looping, equal-power pan and fades;
//!   four buses ([`Bus::Master`], [`Bus::Music`], [`Bus::Sfx`], [`Bus::Voice`])
//!   with volume and mute; music crossfade; sidechain ducking (for example
//!   duck [`Bus::Music`] while a [`Bus::Voice`] line plays); pause; and a
//!   deterministic per-frame `render`.
//! - [`spatial_params`]/[`distance_gain`]/[`pan_from_dir`] — simple 3D
//!   distance attenuation and stereo panning helpers for positional sounds.
//! - [`output`] (`open_output`, [`AudioOutput`], [`device_count`],
//!   [`backend_name`], [`pcm16_from_f32`]) — streams a shared [`AudioMixer`]
//!   to the default sound device: `winmm` waveOut on Windows (16-bit stereo
//!   PCM, [`BUFFER_COUNT`] buffers of [`BUFFER_FRAMES`] frames), a stub on
//!   other platforms.
//! - [`synth`] ([`tone`], [`noise_burst`], [`Wave`]) — deterministic procedural
//!   SFX synthesis (swept oscillators and filtered noise bursts with an
//!   exponential decay envelope); no asset files needed.

pub mod effects;
pub mod filter;
pub mod output;
pub mod synth;

pub use output::{
    backend_name, device_count, open_output, pcm16_from_f32, AudioOutput, BUFFER_COUNT, BUFFER_FRAMES,
};
pub use effects::{delay, reverb};
pub use filter::{apply_filter, bandpass, highpass, lowpass, Biquad, FilterKind};
pub use synth::{noise_burst, tone, Wave};

use std::sync::Arc;

/// Maximum number of simultaneously mixed voices; playing beyond it steals the
/// oldest voice.
pub const MAX_VOICES: usize = 64;

/// Convert decibels to a linear gain (`0 dB` = 1.0).
pub fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

// ---------------------------------------------------------------------------
// Clips
// ---------------------------------------------------------------------------

/// Decoded stereo audio clip: interleaved `[L, R]` samples in `-1..1`.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioClip {
    pub name: String,
    pub sample_rate: u32,
    /// Number of frames (`samples.len() / 2`).
    pub frames: usize,
    pub samples: Vec<f32>,
}

impl AudioClip {
    /// Build a clip from interleaved stereo samples.
    pub fn from_stereo(name: impl Into<String>, sample_rate: u32, samples: Vec<f32>) -> Self {
        let frames = samples.len() / 2;
        let mut samples = samples;
        samples.truncate(frames * 2);
        Self {
            name: name.into(),
            sample_rate: sample_rate.max(1),
            frames,
            samples,
        }
    }

    /// Duration in seconds.
    pub fn duration(&self) -> f32 {
        self.frames as f32 / self.sample_rate.max(1) as f32
    }

    /// Decode a RIFF/WAVE file from memory (PCM 8/16/24/32-bit, IEEE float
    /// 32/64-bit, WAVE_FORMAT_EXTENSIBLE). Mono is duplicated to both channels;
    /// for more than two channels the first two are used.
    pub fn from_wav_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("WAV: нет заголовка RIFF/WAVE".to_string());
        }
        let mut pos = 12usize;
        let mut fmt: Option<WavFmt> = None;
        let mut data: Option<&[u8]> = None;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let size = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
            let body = pos + 8;
            let end = body.checked_add(size).ok_or_else(|| "WAV: размер чанка переполнен".to_string())?;
            if end > bytes.len() {
                return Err(format!("WAV: чанк {:?} обрезан ({} байт нужно, {} есть)", String::from_utf8_lossy(id), size, bytes.len() - body));
            }
            if id == b"fmt " {
                fmt = Some(parse_fmt(&bytes[body..end])?);
            } else if id == b"data" {
                data = Some(&bytes[body..end]);
            }
            pos = end + (size & 1); // chunks are word-aligned
        }
        let fmt = fmt.ok_or_else(|| "WAV: нет чанка fmt".to_string())?;
        let data = data.ok_or_else(|| "WAV: нет чанка data".to_string())?;
        let bps = (fmt.bits / 8) as usize;
        let frame_bytes = bps * fmt.channels as usize;
        if frame_bytes == 0 {
            return Err("WAV: нулевой размер кадра".to_string());
        }
        let frames = data.len() / frame_bytes;
        let mut samples = Vec::with_capacity(frames * 2);
        for f in 0..frames {
            let base = f * frame_bytes;
            let mut ch = [0.0f32; 2];
            for c in 0..fmt.channels.min(2) as usize {
                let p = base + c * bps;
                let v = match (fmt.format, fmt.bits) {
                    (1, 8) => (data[p] as f32 - 128.0) / 128.0,
                    (1, 16) => i16::from_le_bytes([data[p], data[p + 1]]) as f32 / 32768.0,
                    (1, 24) => {
                        let raw = ((data[p] as i32) | ((data[p + 1] as i32) << 8) | ((data[p + 2] as i32) << 16)) << 8 >> 8;
                        raw as f32 / 8_388_608.0
                    }
                    (1, 32) => i32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]) as f32 / 2_147_483_648.0,
                    (3, 32) => f32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]),
                    (3, 64) => {
                        let b = [data[p], data[p + 1], data[p + 2], data[p + 3], data[p + 4], data[p + 5], data[p + 6], data[p + 7]];
                        f64::from_le_bytes(b) as f32
                    }
                    _ => return Err(format!("WAV: формат {} / {} бит не поддерживается", fmt.format, fmt.bits)),
                };
                ch[c] = v;
            }
            let (l, r) = if fmt.channels == 1 { (ch[0], ch[0]) } else { (ch[0], ch[1]) };
            samples.push(l);
            samples.push(r);
        }
        Ok(Self::from_stereo("wav", fmt.sample_rate, samples))
    }

    /// Read and decode a WAV file from disk.
    pub fn from_wav_file(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let bytes = std::fs::read(path.as_ref()).map_err(|e| format!("WAV: чтение {}: {e}", path.as_ref().display()))?;
        Self::from_wav_bytes(&bytes)
    }

    /// Encode this clip as a 16-bit stereo PCM WAV file (44-byte header + data).
    pub fn to_wav_pcm16(&self) -> Vec<u8> {
        encode_wav_pcm16(&self.samples, self.sample_rate)
    }

    /// Deterministic sine tone (both channels), `seconds` long.
    pub fn sine(freq: f32, seconds: f32, sample_rate: u32, amplitude: f32) -> Self {
        let frames = ((seconds.max(0.0) * sample_rate as f32).round() as usize).max(0);
        let mut samples = Vec::with_capacity(frames * 2);
        let sr = sample_rate.max(1) as f32;
        for i in 0..frames {
            let v = (std::f32::consts::TAU * freq * i as f32 / sr).sin() * amplitude;
            samples.push(v);
            samples.push(v);
        }
        Self::from_stereo(format!("sine {} Hz", freq), sample_rate, samples)
    }

    /// Deterministic uniform noise (xorshift) in `-amplitude..amplitude`.
    pub fn noise(seconds: f32, sample_rate: u32, amplitude: f32, seed: u32) -> Self {
        let frames = ((seconds.max(0.0) * sample_rate as f32).round() as usize).max(0);
        let mut samples = Vec::with_capacity(frames * 2);
        let mut x = if seed == 0 { 0x9E37_79B9 } else { seed };
        for _ in 0..frames {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let mut l = (x >> 8) as f32 / 8_388_608.0 - 1.0;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let mut r = (x >> 8) as f32 / 8_388_608.0 - 1.0;
            l *= amplitude;
            r *= amplitude;
            samples.push(l);
            samples.push(r);
        }
        Self::from_stereo("noise", sample_rate, samples)
    }
}

struct WavFmt {
    format: u16,
    channels: u16,
    sample_rate: u32,
    bits: u16,
}

fn parse_fmt(b: &[u8]) -> Result<WavFmt, String> {
    if b.len() < 16 {
        return Err("WAV: чанк fmt короче 16 байт".to_string());
    }
    let mut format = u16::from_le_bytes([b[0], b[1]]);
    let channels = u16::from_le_bytes([b[2], b[3]]);
    let sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    let bits = u16::from_le_bytes([b[14], b[15]]);
    if format == 0xFFFE {
        if b.len() < 40 {
            return Err("WAV: WAVE_FORMAT_EXTENSIBLE короче 40 байт".to_string());
        }
        format = u16::from_le_bytes([b[24], b[25]]);
    }
    if channels == 0 || channels > 8 {
        return Err(format!("WAV: неподдерживаемое число каналов {}", channels));
    }
    if sample_rate == 0 {
        return Err("WAV: нулевая частота дискретизации".to_string());
    }
    if !matches!((format, bits), (1, 8) | (1, 16) | (1, 24) | (1, 32) | (3, 32) | (3, 64)) {
        return Err(format!("WAV: формат {} / {} бит не поддерживается", format, bits));
    }
    Ok(WavFmt {
        format,
        channels,
        sample_rate,
        bits,
    })
}

/// Encode interleaved stereo `f32` samples as a 16-bit PCM WAV byte stream.
pub fn encode_wav_pcm16(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // stereo
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 4).to_le_bytes()); // byte rate
    out.extend_from_slice(&4u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// Mixer
// ---------------------------------------------------------------------------

/// Mixer bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bus {
    Master = 0,
    Music = 1,
    Sfx = 2,
    Voice = 3,
}

impl Bus {
    pub const ALL: [Bus; 4] = [Bus::Master, Bus::Music, Bus::Sfx, Bus::Voice];
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Voice handle returned by [`AudioMixer::play`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VoiceId(pub u64);

/// Parameters for starting a voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayParams {
    pub bus: Bus,
    /// Linear gain (`1.0` = full scale).
    pub volume: f32,
    /// Stereo pan `-1` (left) .. `+1` (right), equal-power law.
    pub pan: f32,
    /// Playback rate multiplier (`1.0` = original speed/pitch).
    pub speed: f32,
    pub looping: bool,
    /// Linear fade-in time in seconds (`0` = immediate).
    pub fade_in: f32,
    /// Offset into the clip in seconds.
    pub start_at: f32,
}

impl Default for PlayParams {
    fn default() -> Self {
        Self {
            bus: Bus::Sfx,
            volume: 1.0,
            pan: 0.0,
            speed: 1.0,
            looping: false,
            fade_in: 0.0,
            start_at: 0.0,
        }
    }
}

impl PlayParams {
    pub fn sfx(volume: f32, pan: f32) -> Self {
        Self {
            bus: Bus::Sfx,
            volume,
            pan,
            ..Self::default()
        }
    }
    pub fn music(volume: f32, fade_in: f32) -> Self {
        Self {
            bus: Bus::Music,
            volume,
            fade_in,
            looping: true,
            ..Self::default()
        }
    }
    pub fn voice(volume: f32) -> Self {
        Self {
            bus: Bus::Voice,
            volume,
            ..Self::default()
        }
    }
    pub fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.speed = speed.max(0.01);
        self
    }
    pub fn with_start(mut self, seconds: f32) -> Self {
        self.start_at = seconds.max(0.0);
        self
    }
}

/// Sidechain ducking: while any voice on `source` bus is active, `target` bus
/// gain is multiplied by `1 - amount` (smoothed with attack/release times and
/// held for `hold` seconds after the source falls silent).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidechainConfig {
    pub source: Bus,
    pub target: Bus,
    /// Duck depth in `0..1` (`0.6` = target drops to 40 % gain).
    pub amount: f32,
    pub attack: f32,
    pub release: f32,
    pub hold: f32,
}

impl Default for SidechainConfig {
    fn default() -> Self {
        Self {
            source: Bus::Voice,
            target: Bus::Music,
            amount: 0.6,
            attack: 0.02,
            release: 0.35,
            hold: 0.15,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct BusState {
    volume: f32,
    muted: bool,
}

#[derive(Clone, Debug)]
struct Voice {
    id: u64,
    clip: Arc<AudioClip>,
    bus: Bus,
    volume: f32,
    pan: f32,
    speed: f32,
    looping: bool,
    /// Fractional frame position in clip frames.
    pos: f64,
    fade_in_rem: f32,
    fade_in_total: f32,
    fade_out_rem: f32,
    fade_out_total: f32,
    age: u64,
}

/// Stereo mixer with buses, fades, crossfade and sidechain ducking.
pub struct AudioMixer {
    pub sample_rate: u32,
    buses: [BusState; 4],
    voices: Vec<Voice>,
    next_id: u64,
    next_age: u64,
    paused: bool,
    sidechain: Option<SidechainConfig>,
    /// Current duck multiplier of the sidechain target (`1.0` = not ducked).
    duck_cur: f32,
    duck_hold: f32,
}

impl AudioMixer {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            buses: [BusState { volume: 1.0, muted: false }; 4],
            voices: Vec::new(),
            next_id: 1,
            next_age: 0,
            paused: false,
            sidechain: None,
            duck_cur: 1.0,
            duck_hold: 0.0,
        }
    }

    pub fn set_bus_volume(&mut self, bus: Bus, volume: f32) {
        self.buses[bus.index()].volume = volume.max(0.0);
    }

    pub fn bus_volume(&self, bus: Bus) -> f32 {
        self.buses[bus.index()].volume
    }

    pub fn set_bus_muted(&mut self, bus: Bus, muted: bool) {
        self.buses[bus.index()].muted = muted;
    }

    pub fn bus_muted(&self, bus: Bus) -> bool {
        self.buses[bus.index()].muted
    }

    pub fn set_sidechain(&mut self, cfg: Option<SidechainConfig>) {
        self.sidechain = cfg;
        if cfg.is_none() {
            self.duck_cur = 1.0;
            self.duck_hold = 0.0;
        }
    }

    pub fn sidechain(&self) -> Option<SidechainConfig> {
        self.sidechain
    }

    /// Current duck multiplier applied to the sidechain target (`1.0` = none).
    pub fn duck_level(&self) -> f32 {
        self.duck_cur
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Number of live voices (including fading-out ones until they finish).
    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    /// Number of live voices on `bus`.
    pub fn active_bus_voices(&self, bus: Bus) -> usize {
        self.voices.iter().filter(|v| v.bus == bus).count()
    }

    /// Start a voice. When [`MAX_VOICES`] are already playing, the oldest voice
    /// is stopped to make room.
    pub fn play(&mut self, clip: Arc<AudioClip>, params: PlayParams) -> VoiceId {
        if clip.frames == 0 {
            let id = VoiceId(self.next_id);
            self.next_id += 1;
            return id;
        }
        if self.voices.len() >= MAX_VOICES {
            if let Some((idx, _)) = self.voices.iter().enumerate().min_by_key(|(_, v)| v.age) {
                self.voices.remove(idx);
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        let age = self.next_age;
        self.next_age += 1;
        let speed = params.speed.max(0.01);
        let start = (params.start_at.max(0.0) * clip.sample_rate as f32) as f64;
        let fade_in = params.fade_in.max(0.0);
        let pos = if params.looping && clip.frames > 0 {
            start % clip.frames as f64
        } else {
            start.min(clip.frames.saturating_sub(1) as f64)
        };
        self.voices.push(Voice {
            id,
            clip,
            bus: params.bus,
            volume: params.volume.max(0.0),
            pan: params.pan.clamp(-1.0, 1.0),
            speed,
            looping: params.looping,
            pos,
            fade_in_rem: fade_in,
            fade_in_total: fade_in,
            fade_out_rem: 0.0,
            fade_out_total: 0.0,
            age,
        });
        VoiceId(id)
    }

    pub fn play_sfx(&mut self, clip: Arc<AudioClip>, volume: f32, pan: f32) -> VoiceId {
        self.play(clip, PlayParams::sfx(volume, pan))
    }

    pub fn play_music(&mut self, clip: Arc<AudioClip>, volume: f32, fade_in: f32) -> VoiceId {
        self.play(clip, PlayParams::music(volume, fade_in))
    }

    pub fn play_voice(&mut self, clip: Arc<AudioClip>, volume: f32) -> VoiceId {
        self.play(clip, PlayParams::voice(volume))
    }

    /// Stop one voice: immediately when `fade_out <= 0`, otherwise with a linear
    /// fade over `fade_out` seconds.
    pub fn stop_voice(&mut self, id: VoiceId, fade_out: f32) {
        if fade_out <= 0.0 {
            self.voices.retain(|v| v.id != id.0);
            return;
        }
        for v in &mut self.voices {
            if v.id == id.0 {
                // Do not extend an already running fade-out.
                if v.fade_out_total <= 0.0 || fade_out < v.fade_out_rem {
                    v.fade_out_rem = fade_out;
                    v.fade_out_total = fade_out;
                }
            }
        }
    }

    /// Stop every voice on `bus` (with an optional fade-out).
    pub fn stop_bus(&mut self, bus: Bus, fade_out: f32) {
        let ids: Vec<u64> = self.voices.iter().filter(|v| v.bus == bus).map(|v| v.id).collect();
        for id in ids {
            self.stop_voice(VoiceId(id), fade_out);
        }
    }

    /// Remove every voice immediately and reset pause/duck state.
    pub fn clear(&mut self) {
        self.voices.clear();
        self.duck_cur = 1.0;
        self.duck_hold = 0.0;
    }

    /// Fade out all current [`Bus::Music`] voices over `duration` seconds and
    /// start `clip` on the music bus with a matching fade-in. When `clip` is
    /// `None` the current music just fades out.
    pub fn crossfade_music(&mut self, clip: Option<Arc<AudioClip>>, volume: f32, duration: f32) -> Option<VoiceId> {
        let d = duration.max(0.0);
        self.stop_bus(Bus::Music, d);
        if d <= 0.0 {
            self.voices.retain(|v| v.bus != Bus::Music);
        }
        clip.map(|c| self.play_music(c, volume, d))
    }

    /// Render `frames` stereo frames into the beginning of `out` (which must
    /// hold at least `frames * 2` floats). While paused the output is silence
    /// and playback state does not advance. Returns nothing; each frame is
    /// clamped to `-1..1`.
    pub fn render(&mut self, out: &mut [f32], frames: usize) {
        let need = frames * 2;
        assert!(out.len() >= need, "AudioMixer::render: буфер {} < {} сэмплов", out.len(), need);
        for s in &mut out[..need] {
            *s = 0.0;
        }
        if self.paused || frames == 0 {
            return;
        }
        let inv_sr = 1.0 / self.sample_rate as f32;
        let sc = self.sidechain;
        let m_gain = if self.buses[Bus::Master.index()].muted {
            0.0
        } else {
            self.buses[Bus::Master.index()].volume
        };
        let g_music = if self.buses[Bus::Music.index()].muted {
            0.0
        } else {
            self.buses[Bus::Music.index()].volume
        };
        let g_sfx = if self.buses[Bus::Sfx.index()].muted {
            0.0
        } else {
            self.buses[Bus::Sfx.index()].volume
        };
        let g_voice = if self.buses[Bus::Voice.index()].muted {
            0.0
        } else {
            self.buses[Bus::Voice.index()].volume
        };
        let mut dead_flags = vec![false; self.voices.len()];
        for f in 0..frames {
            let mut ml = [0.0f32; 4];
            let mut mr = [0.0f32; 4];
            let mut source_active = false;
            for (vi, v) in self.voices.iter_mut().enumerate() {
                if dead_flags[vi] {
                    continue;
                }
                let cf = v.clip.frames as f64;
                if cf <= 0.0 {
                    dead_flags[vi] = true;
                    continue;
                }
                if v.pos >= cf {
                    if v.looping {
                        v.pos %= cf;
                    } else {
                        dead_flags[vi] = true;
                        continue;
                    }
                }
                let i0 = v.pos.floor() as usize;
                let frac = (v.pos - i0 as f64) as f32;
                let i1 = if i0 + 1 < v.clip.frames {
                    i0 + 1
                } else if v.looping {
                    0
                } else {
                    i0
                };
                let l0 = v.clip.samples[i0 * 2];
                let r0 = v.clip.samples[i0 * 2 + 1];
                let l1 = v.clip.samples[i1 * 2];
                let r1 = v.clip.samples[i1 * 2 + 1];
                let sl = l0 + (l1 - l0) * frac;
                let sr = r0 + (r1 - r0) * frac;
                let mut g = v.volume;
                if v.fade_in_total > 0.0 && v.fade_in_rem > 0.0 {
                    g *= (1.0 - v.fade_in_rem / v.fade_in_total).clamp(0.0, 1.0);
                    v.fade_in_rem = (v.fade_in_rem - inv_sr).max(0.0);
                }
                if v.fade_out_total > 0.0 {
                    g *= (v.fade_out_rem / v.fade_out_total).clamp(0.0, 1.0);
                    v.fade_out_rem -= inv_sr;
                    if v.fade_out_rem <= 0.0 {
                        dead_flags[vi] = true;
                    }
                }
                let ang = (v.pan + 1.0) * 0.25 * std::f32::consts::PI;
                let pl = ang.cos();
                let pr = ang.sin();
                let bi = v.bus.index();
                ml[bi] += sl * g * pl;
                mr[bi] += sr * g * pr;
                if let Some(cfg) = sc {
                    if v.bus == cfg.source && !dead_flags[vi] {
                        source_active = true;
                    }
                }
                v.pos += v.speed as f64 * (v.clip.sample_rate as f64 / self.sample_rate as f64);
            }
            // Sidechain ducking envelope (per sample, after voice activity is known).
            let mut duck = 1.0f32;
            if let Some(cfg) = sc {
                let amount = cfg.amount.clamp(0.0, 1.0);
                let target = if source_active || self.duck_hold > 0.0 { 1.0 - amount } else { 1.0 };
                let time = if target < self.duck_cur { cfg.attack } else { cfg.release };
                let step = inv_sr / time.max(1e-4);
                if self.duck_cur < target {
                    self.duck_cur = (self.duck_cur + step).min(target);
                } else if self.duck_cur > target {
                    self.duck_cur = (self.duck_cur - step).max(target);
                }
                if source_active {
                    self.duck_hold = cfg.hold.max(0.0);
                } else if self.duck_hold > 0.0 {
                    self.duck_hold = (self.duck_hold - inv_sr).max(0.0);
                }
                if cfg.target == Bus::Music {
                    duck = self.duck_cur;
                }
            }
            let l = ml[Bus::Master.index()]
                + ml[Bus::Music.index()] * g_music * duck
                + ml[Bus::Sfx.index()] * g_sfx
                + ml[Bus::Voice.index()] * g_voice;
            let r = mr[Bus::Master.index()]
                + mr[Bus::Music.index()] * g_music * duck
                + mr[Bus::Sfx.index()] * g_sfx
                + mr[Bus::Voice.index()] * g_voice;
            out[f * 2] = (l * m_gain).clamp(-1.0, 1.0);
            out[f * 2 + 1] = (r * m_gain).clamp(-1.0, 1.0);
        }
        if dead_flags.iter().any(|&d| d) {
            let mut i = 0;
            self.voices.retain(|_| {
                let d = dead_flags[i];
                i += 1;
                !d
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Spatial helpers
// ---------------------------------------------------------------------------

/// Distance attenuation for a positional sound: `1.0` within `ref_distance`,
/// then inverse-ish rolloff multiplied by a linear fade to `0` at `max_distance`.
pub fn distance_gain(distance: f32, ref_distance: f32, max_distance: f32, rolloff: f32) -> f32 {
    let d = distance.max(0.0);
    let r = ref_distance.max(0.01);
    let m = max_distance.max(r + 0.01);
    if d >= m {
        return 0.0;
    }
    if d <= r {
        return 1.0;
    }
    let k = rolloff.max(0.0);
    let roll = r / (r + k * (d - r));
    let fade = 1.0 - (d - r) / (m - r);
    (roll * fade).clamp(0.0, 1.0)
}

/// Stereo pan from the direction to the sound: dot product of the normalized
/// source direction (in listener space) and the listener's right vector.
pub fn pan_from_dir(source_rel: [f32; 3], listener_right: [f32; 3]) -> f32 {
    let dl = (source_rel[0] * source_rel[0] + source_rel[1] * source_rel[1] + source_rel[2] * source_rel[2]).sqrt();
    let dr = (listener_right[0] * listener_right[0] + listener_right[1] * listener_right[1] + listener_right[2] * listener_right[2]).sqrt();
    if dl < 1e-6 || dr < 1e-6 {
        return 0.0;
    }
    let dot = (source_rel[0] * listener_right[0] + source_rel[1] * listener_right[1] + source_rel[2] * listener_right[2]) / (dl * dr);
    dot.clamp(-1.0, 1.0)
}

/// Build [`PlayParams`] for a sound at `source` heard by a listener at
/// `listener` (`listener_right` = listener's right vector in world space).
#[allow(clippy::too_many_arguments)]
pub fn spatial_params(
    source: [f32; 3],
    listener: [f32; 3],
    listener_right: [f32; 3],
    ref_distance: f32,
    max_distance: f32,
    rolloff: f32,
    bus: Bus,
) -> PlayParams {
    let rel = [source[0] - listener[0], source[1] - listener[1], source[2] - listener[2]];
    let dist = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
    PlayParams {
        bus,
        volume: distance_gain(dist, ref_distance, max_distance, rolloff),
        pan: pan_from_dir(rel, listener_right),
        ..PlayParams::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dc(value: f32, seconds: f32, sample_rate: u32) -> Arc<AudioClip> {
        let frames = (seconds * sample_rate as f32).round() as usize;
        Arc::new(AudioClip::from_stereo("dc", sample_rate, vec![value; frames * 2]))
    }

    fn wav_bytes(format: u16, channels: u16, sample_rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&format.to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&sample_rate.to_le_bytes());
        let block = channels as u32 * (bits as u32 / 8);
        fmt.extend_from_slice(&(sample_rate * block).to_le_bytes());
        fmt.extend_from_slice(&(block as u16).to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        wav_with_chunks(&fmt, data)
    }

    fn wav_with_chunks(fmt: &[u8], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        out.extend_from_slice(fmt);
        if fmt.len() % 2 == 1 {
            out.push(0);
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        let riff_len = (out.len() - 8) as u32;
        out[4..8].copy_from_slice(&riff_len.to_le_bytes());
        out
    }

    #[test]
    fn wav_pcm16_roundtrip() {
        let mut samples = Vec::new();
        for i in 0..64 {
            let l = (i as f32 / 64.0) * 0.8 - 0.4;
            let r = 0.25 * ((i % 8) as f32 - 3.5) / 3.5;
            samples.push(l);
            samples.push(r);
        }
        let clip = AudioClip::from_stereo("test", 44100, samples.clone());
        let bytes = clip.to_wav_pcm16();
        let back = AudioClip::from_wav_bytes(&bytes).expect("decode");
        assert_eq!(back.sample_rate, 44100);
        assert_eq!(back.frames, 64);
        for (a, b) in clip.samples.iter().zip(back.samples.iter()) {
            assert!((a - b).abs() < 1.0 / 16000.0, "pcm16 tolerance: {} vs {}", a, b);
        }
        // Header fields: mono data length and RIFF size.
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize, bytes.len() - 8);
    }

    #[test]
    fn wav_decode_mono8_24bit_and_float() {
        // 8-bit unsigned mono: 128 = 0, 255 ~ +0.99, 0 = -1.0
        let w = wav_bytes(1, 1, 8000, 8, &[128, 255, 0, 192]);
        let c = AudioClip::from_wav_bytes(&w).unwrap();
        assert_eq!(c.frames, 4);
        assert!((c.samples[0]).abs() < 1e-6 && (c.samples[1]).abs() < 1e-6, "mono duplicated: {:?}", c.samples);
        assert!((c.samples[2] - 127.0 / 128.0).abs() < 1e-5);
        assert!((c.samples[4] + 1.0).abs() < 1e-5, "0 = -1.0: {}", c.samples[4]);
        assert!((c.samples[7] - 0.5).abs() < 1e-5, "0xC0 = 64 above 128 -> 0.5: {}", c.samples[7]);
        // 24-bit signed stereo: +0.5 = 0x400000, -0.25 = 0xE00000 (LE: 00 00 E0)
        let data = [0x00, 0x00, 0x40, 0x00, 0x00, 0xE0];
        let w = wav_bytes(1, 2, 48000, 24, &data);
        let c = AudioClip::from_wav_bytes(&w).unwrap();
        assert_eq!(c.sample_rate, 48000);
        assert!((c.samples[0] - 0.5).abs() < 1e-6 && (c.samples[1] + 0.25).abs() < 1e-6, "{:?}", c.samples);
        // IEEE float32 stereo
        let mut data = Vec::new();
        for v in [0.3f32, -0.6f32] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let w = wav_bytes(3, 2, 22050, 32, &data);
        let c = AudioClip::from_wav_bytes(&w).unwrap();
        assert!((c.samples[0] - 0.3).abs() < 1e-6 && (c.samples[1] + 0.6).abs() < 1e-6);
        // IEEE float64 mono
        let data = 0.125f64.to_le_bytes().to_vec();
        let w = wav_bytes(3, 1, 16000, 64, &data);
        let c = AudioClip::from_wav_bytes(&w).unwrap();
        assert!((c.samples[0] - 0.125).abs() < 1e-6 && (c.samples[1] - 0.125).abs() < 1e-6);
    }

    #[test]
    fn wav_decode_extensible_and_extra_chunks() {
        // WAVE_FORMAT_EXTENSIBLE (0xFFFE) carrying PCM16 as subformat; an unknown
        // LIST chunk before fmt must be skipped.
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&0xFFFEu16.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&44100u32.to_le_bytes());
        fmt.extend_from_slice(&(44100u32 * 4).to_le_bytes());
        fmt.extend_from_slice(&4u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        fmt.extend_from_slice(&22u16.to_le_bytes()); // cbSize
        fmt.extend_from_slice(&16u16.to_le_bytes()); // valid bits
        fmt.extend_from_slice(&3u32.to_le_bytes()); // channel mask
        fmt.extend_from_slice(&1u16.to_le_bytes()); // subformat PCM
        fmt.extend_from_slice(&[0u8; 14]);
        assert_eq!(fmt.len(), 40);
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&5u32.to_le_bytes());
        out.extend_from_slice(b"abcde\x00");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        out.extend_from_slice(&fmt);
        let data = [0x00u8, 0x40, 0x00, 0xC0]; // L=+0.5, R=-0.5
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        let n = (out.len() - 8) as u32;
        out[4..8].copy_from_slice(&n.to_le_bytes());
        let c = AudioClip::from_wav_bytes(&out).unwrap();
        assert_eq!(c.frames, 1);
        assert!((c.samples[0] - 0.5).abs() < 1e-4 && (c.samples[1] + 0.5).abs() < 1e-4);
    }

    #[test]
    fn wav_rejects_malformed_input() {
        assert!(AudioClip::from_wav_bytes(b"not a wav").is_err());
        assert!(AudioClip::from_wav_bytes(b"RIFF\x00\x00\x00\x00WAVE").is_err(), "no fmt/data");
        // Valid fmt, no data.
        let w = wav_with_chunks(&[1, 0, 1, 0, 0x44, 0xAC, 0, 0, 0x88, 0x58, 1, 0, 2, 0, 16, 0], &[]);
        assert!(AudioClip::from_wav_bytes(&w).is_ok(), "empty data chunk is a valid silent clip");
        let mut bad = w.clone();
        // Corrupt: declare a data chunk larger than the file.
        bad.extend_from_slice(b"data");
        bad.extend_from_slice(&999u32.to_le_bytes());
        assert!(AudioClip::from_wav_bytes(&bad).is_err(), "truncated chunk must fail");
        // Unsupported format 7 (mu-law) and bad channel count.
        let f = wav_bytes(7, 2, 8000, 8, &[0, 0]);
        assert!(AudioClip::from_wav_bytes(&f).is_err());
        let f = wav_bytes(1, 0, 8000, 16, &[0, 0, 0, 0]);
        assert!(AudioClip::from_wav_bytes(&f).is_err());
        let f = wav_bytes(1, 2, 8000, 12, &[0, 0, 0, 0]);
        assert!(AudioClip::from_wav_bytes(&f).is_err(), "12-bit PCM unsupported");
    }

    #[test]
    fn mix_sums_voices_and_bus_gain() {
        let mut m = AudioMixer::new(1000);
        let a = dc(0.25, 1.0, 1000);
        let b = dc(0.125, 1.0, 1000);
        m.play(a.clone(), PlayParams::sfx(1.0, -1.0)); // hard left: L = v * 1.0, R = 0
        m.play(b.clone(), PlayParams::sfx(1.0, 1.0)); // hard right: R = v * 1.0
        let mut out = vec![0.0f32; 8 * 2];
        m.render(&mut out, 4);
        for f in 0..4 {
            assert!((out[f * 2] - 0.25).abs() < 1e-5, "left {}: {}", f, out[f * 2]);
            assert!((out[f * 2 + 1] - 0.125).abs() < 1e-5, "right {}: {}", f, out[f * 2 + 1]);
        }
        // Bus volume scales the SFX sum; master scales everything.
        m.set_bus_volume(Bus::Sfx, 0.5);
        m.set_bus_volume(Bus::Master, 0.5);
        m.render(&mut out, 2);
        assert!((out[0] - 0.25 * 0.5 * 0.5).abs() < 1e-5, "bus*gain: {}", out[0]);
        assert!((out[1] - 0.125 * 0.5 * 0.5).abs() < 1e-5, "bus*gain R: {}", out[1]);
    }

    #[test]
    fn pan_law_equal_power() {
        let mut m = AudioMixer::new(1000);
        let clip = dc(1.0, 1.0, 1000);
        m.play(clip.clone(), PlayParams::sfx(1.0, 0.0));
        let mut out = vec![0.0f32; 4];
        m.render(&mut out, 2);
        let c = std::f32::consts::FRAC_1_SQRT_2;
        assert!((out[0] - c).abs() < 1e-5 && (out[1] - c).abs() < 1e-5, "centre: {:?}", out);
        m.clear();
        m.play(clip.clone(), PlayParams::sfx(1.0, -1.0));
        m.render(&mut out, 2);
        assert!((out[0] - 1.0).abs() < 1e-5 && out[1].abs() < 1e-5, "hard left: {:?}", out);
        m.clear();
        m.play(clip, PlayParams::sfx(1.0, 1.0));
        m.render(&mut out, 2);
        assert!(out[0].abs() < 1e-5 && (out[1] - 1.0).abs() < 1e-5, "hard right: {:?}", out);
    }

    #[test]
    fn voices_finish_loop_and_resample() {
        // One-shot 0.1 s at 1000 Hz finishes after 100 mixer frames.
        let mut m = AudioMixer::new(1000);
        let c = dc(0.5, 0.1, 1000);
        m.play(c.clone(), PlayParams::sfx(1.0, -1.0));
        assert_eq!(m.active_voices(), 1);
        let mut out = vec![0.0f32; 220 * 2];
        m.render(&mut out, 50);
        assert_eq!(m.active_voices(), 1);
        m.render(&mut out, 50);
        assert!((out[49 * 2] - 0.5).abs() < 1e-5, "last voiced frame");
        m.render(&mut out, 10);
        assert_eq!(m.active_voices(), 0, "one-shot must finish");
        assert!(out[0].abs() < 1e-6 && out[1].abs() < 1e-6, "silence after finish");
        // Looping voice stays alive.
        m.play(c.clone(), PlayParams::sfx(1.0, -1.0).with_looping(true));
        m.render(&mut out, 200); // 2 full loops
        assert_eq!(m.active_voices(), 1, "looping voice must stay active");
        assert!((out[195 * 2] - 0.5).abs() < 1e-5, "loop keeps playing: {}", out[195 * 2]);
        // 100-frame clip at 500 Hz played in a 1000 Hz mixer lasts 200 frames.
        let mut m2 = AudioMixer::new(1000);
        let slow = dc(0.5, 0.2, 500); // 100 frames @ 500 Hz
        m2.play(slow, PlayParams::sfx(1.0, -1.0));
        let mut out2 = vec![0.0f32; 600];
        m2.render(&mut out2, 190);
        assert!(out2[185 * 2] > 0.4, "still playing near the end: {}", out2[185 * 2]);
        assert_eq!(m2.active_voices(), 1);
        m2.render(&mut out2, 30);
        assert_eq!(m2.active_voices(), 0, "resampled clip must end at 200 frames");
    }

    #[test]
    fn fade_in_stop_fade_and_stop_bus() {
        let mut m = AudioMixer::new(1000);
        let c = dc(0.5, 1.0, 1000);
        m.play(
            c.clone(),
            PlayParams {
                fade_in: 0.01,
                pan: -1.0,
                ..PlayParams::sfx(1.0, -1.0)
            },
        );
        let mut out = vec![0.0f32; 100];
        m.render(&mut out, 50);
        // fade_in 0.01 s = 10 samples at 1 kHz: sample 0 = 0, sample 5 = 0.5 gain, sample 10 = full.
        assert!(out[0].abs() < 1e-5, "fade-in starts at zero: {}", out[0]);
        assert!((out[5 * 2] - 0.5 * 0.5).abs() < 0.03, "fade-in mid: {}", out[5 * 2]);
        assert!((out[20 * 2] - 0.5).abs() < 1e-4, "fade-in done: {}", out[20 * 2]);
        // Stop with a 0.02 s fade: level ramps down and the voice disappears.
        let id = m.play(c.clone(), PlayParams::sfx(1.0, -1.0));
        m.render(&mut out, 5); // let the new voice settle (overlaps first one)
        m.stop_voice(id, 0.02);
        m.stop_voice(VoiceId(1), 0.02);
        let mut fade = vec![0.0f32; 40 * 2];
        m.render(&mut fade, 40);
        assert!(fade[0] > 0.1, "fade begins audible: {}", fade[0]);
        assert!(fade[18 * 2].abs() < fade[0] * 0.6, "fade is going down: {}", fade[18 * 2]);
        assert_eq!(m.active_voices(), 0, "voices removed after fade-out");
        assert!(fade[35 * 2].abs() < 1e-6);
        // stop_bus removes voices on that bus only.
        m.play(c.clone(), PlayParams::music(1.0, 0.0));
        m.play(c.clone(), PlayParams::sfx(1.0, 0.0));
        m.stop_bus(Bus::Music, 0.0);
        assert_eq!(m.active_voices(), 1);
        assert_eq!(m.active_bus_voices(Bus::Sfx), 1);
        assert_eq!(m.active_bus_voices(Bus::Music), 0);
    }

    #[test]
    fn crossfade_music_between_tracks() {
        let mut m = AudioMixer::new(1000);
        let a = dc(0.25, 2.0, 1000);
        let b = dc(0.5, 2.0, 1000);
        m.play_music(a, 1.0, 0.0);
        let mut out = vec![0.0f32; 20 * 2];
        m.render(&mut out, 10);
        let base_a = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
        assert!((out[8 * 2] - base_a).abs() < 1e-5, "music A steady: {}", out[8 * 2]);
        // Crossfade to B over 0.1 s (100 samples).
        let id_b = m.crossfade_music(Some(b.clone()), 1.0, 0.1).expect("new music voice");
        assert_eq!(m.active_bus_voices(Bus::Music), 2, "old + new during crossfade");
        let mut mid = vec![0.0f32; 100 * 2];
        m.render(&mut mid, 100);
        let base_b = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        // At the middle of the crossfade both tracks contribute half.
        let mid_frame = 50 * 2;
        assert!(
            (mid[mid_frame] - (base_a * 0.5 + base_b * 0.5)).abs() < 0.02,
            "mid crossfade: {} want {}",
            mid[mid_frame],
            base_a * 0.5 + base_b * 0.5
        );
        // After the fade only B remains at full level.
        assert_eq!(m.active_bus_voices(Bus::Music), 1, "old track faded out");
        let mut after = vec![0.0f32; 8];
        m.render(&mut after, 4);
        assert!((after[0] - base_b).abs() < 1e-4, "new track full: {} want {}", after[0], base_b);
        let _ = id_b;
        // Fade out to silence: crossfade_music(None, ..) leaves no music voice.
        m.crossfade_music(None, 1.0, 0.05);
        let mut tail = vec![0.0f32; 80 * 2];
        m.render(&mut tail, 80);
        assert_eq!(m.active_bus_voices(Bus::Music), 0);
        assert!(tail[75 * 2].abs() < 1e-6);
    }

    #[test]
    fn mute_and_voice_limit() {
        let mut m = AudioMixer::new(1000);
        let c = dc(0.25, 2.0, 1000);
        m.play(c.clone(), PlayParams::music(1.0, 0.0));
        m.play(c.clone(), PlayParams::sfx(1.0, -1.0));
        m.set_bus_muted(Bus::Music, true);
        let mut out = vec![0.0f32; 4];
        m.render(&mut out, 1);
        assert!((out[0] - 0.25).abs() < 1e-5, "music muted, sfx left audible: {}", out[0]);
        m.set_bus_muted(Bus::Music, false);
        m.set_bus_muted(Bus::Sfx, true);
        m.render(&mut out, 1);
        let exp = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
        assert!((out[0] - exp).abs() < 1e-5 && (out[1] - exp).abs() < 1e-5, "only music: {:?}", out);
        // Voice limit: MAX_VOICES + 5 plays keep exactly MAX_VOICES active.
        m.clear();
        for _ in 0..(MAX_VOICES + 5) {
            m.play(c.clone(), PlayParams::sfx(0.01, 0.0).with_looping(true));
        }
        assert_eq!(m.active_voices(), MAX_VOICES);
    }

    #[test]
    fn sidechain_ducks_music_while_voice_plays() {
        let mut m = AudioMixer::new(1000);
        let music = dc(0.25, 2.0, 1000);
        m.play_music(music, 1.0, 0.0);
        m.set_sidechain(Some(SidechainConfig {
            source: Bus::Voice,
            target: Bus::Music,
            amount: 0.5,
            attack: 0.02,
            release: 0.35,
            hold: 0.1,
        }));
        let base = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
        // Play a 0.1 s "voice" (mono, pan 0) — it is mixed on the Voice bus and
        // ducks the music to 50 %.
        let voice = dc(0.1, 0.1, 1000);
        m.play_voice(voice, 1.0);
        let mut out = vec![0.0f32; 700 * 2];
        m.render(&mut out, 700);
        assert_eq!(m.active_voices(), 1, "voice finished, music remains");
        // Duck envelope directly observable:
        // frame 0: duck still ~1 (attack starts), frame 40: fully ducked (0.5)
        assert!(m.duck_level() > 0.99, "recovered after voice ended: {}", m.duck_level());
        // Check music-only level at the end (voice gone): full base.
        assert!((out[690 * 2] - base).abs() < 1e-4, "music back to full: {}", out[690 * 2]);
        // Re-run a short block to inspect the ducked region.
        let mut m2 = AudioMixer::new(1000);
        m2.play_music(dc(0.25, 2.0, 1000), 1.0, 0.0);
        m2.set_sidechain(Some(SidechainConfig {
            source: Bus::Voice,
            target: Bus::Music,
            amount: 0.5,
            attack: 0.02,
            release: 0.35,
            hold: 0.1,
        }));
        m2.play_voice(dc(0.000001, 0.1, 1000), 1.0); // ~silent trigger
        let mut buf = vec![0.0f32; 1400 * 2];
        m2.render(&mut buf, 50);
        let ducked = m2.duck_level();
        assert!((ducked - 0.5).abs() < 0.02, "music ducked to 50%: {}", ducked);
        // Music level in the second block (voice still active) must be ~half.
        m2.render(&mut buf, 40); // frames 50..90, voice active until 100
        assert!((buf[35 * 2] - base * 0.5).abs() < 0.03, "ducked music level: {} want {}", buf[35 * 2], base * 0.5);
        // Voice ends at frame 100; hold 0.1 s (100 samples) then release 0.35 s.
        m2.render(&mut buf, 260); // frames 90..350: hold ends at ~200, release continues
        let hold_level = buf[80 * 2]; // frame 170 (still in hold)
        assert!((hold_level - base * 0.5).abs() < 0.03, "held duck: {} want {}", hold_level, base * 0.5);
        m2.render(&mut buf, 400); // frames 350..750: release completes (~550)
        let end_level = buf[390 * 2]; // frame 740
        assert!((end_level - base).abs() < 1e-3, "duck released: {} want {}", end_level, base);
        // Ducking only affects the target bus, not SFX.
        let mut m3 = AudioMixer::new(1000);
        m3.play_music(dc(0.25, 2.0, 1000), 1.0, 0.0);
        m3.play_sfx(dc(0.25, 2.0, 1000), 1.0, -1.0);
        m3.set_sidechain(Some(SidechainConfig::default()));
        m3.play_voice(dc(0.25, 0.2, 1000), 1.0);
        let mut o = vec![0.0f32; 100 * 2];
        m3.set_bus_volume(Bus::Sfx, 1.0);
        m3.render(&mut o, 100);
        // Sfx at hard left is still 0.25 (not ducked by Voice); music contributes to L too but ducked to 40%.
        assert!(o[90 * 2] >= 0.25, "SFX must not be ducked: {}", o[90 * 2]);
    }

    #[test]
    fn pause_freezes_playback_and_output() {
        let mut m = AudioMixer::new(1000);
        let c = Arc::new(AudioClip::sine(100.0, 0.2, 1000, 0.5));
        m.play(c, PlayParams::sfx(1.0, 0.0));
        let mut out = vec![0.0f32; 30 * 2];
        m.render(&mut out, 10);
        let first10: Vec<f32> = out[..20].to_vec();
        m.set_paused(true);
        assert!(m.is_paused());
        let mut paused = vec![9.0f32; 20 * 2];
        m.render(&mut paused, 20);
        assert!(paused.iter().all(|s| *s == 0.0), "paused output must be silent");
        m.set_paused(false);
        let mut cont = vec![0.0f32; 20 * 2];
        m.render(&mut cont, 10);
        // Reference mixer rendering 20 frames continuously.
        let mut refm = AudioMixer::new(1000);
        refm.play(Arc::new(AudioClip::sine(100.0, 0.2, 1000, 0.5)), PlayParams::sfx(1.0, 0.0));
        let mut refout = vec![0.0f32; 20 * 2];
        refm.render(&mut refout, 20);
        assert_eq!(first10, refout[..20], "first block matches continuous render");
        assert_eq!(&cont[..20], &refout[20..40], "resume continues exactly where it paused");
    }

    #[test]
    fn spatial_attenuation_and_pan() {
        assert_eq!(distance_gain(0.5, 2.0, 30.0, 1.0), 1.0);
        let mid = distance_gain(10.0, 2.0, 30.0, 1.0);
        let far = distance_gain(20.0, 2.0, 30.0, 1.0);
        assert!(mid > 0.0 && mid < 1.0 && far < mid, "monotonic attenuation: {} {}", mid, far);
        assert_eq!(distance_gain(30.0, 2.0, 30.0, 1.0), 0.0);
        assert_eq!(distance_gain(50.0, 2.0, 30.0, 1.0), 0.0);
        assert_eq!(distance_gain(5.0, 2.0, 30.0, 0.0), 1.0 - 3.0 / 28.0);
        assert_eq!(pan_from_dir([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]), 1.0);
        assert_eq!(pan_from_dir([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]), -1.0);
        assert!(pan_from_dir([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]).abs() < 1e-6, "in front = centre");
        assert_eq!(pan_from_dir([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]), 0.0);
        // Spatial params: listener at origin looking down -Z (right = +X).
        let right = spatial_params([10.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0], 2.0, 30.0, 1.0, Bus::Sfx);
        let left = spatial_params([-10.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0], 2.0, 30.0, 1.0, Bus::Sfx);
        assert!(right.pan > 0.9 && left.pan < -0.9, "pan sides: {} {}", right.pan, left.pan);
        assert!((right.volume - left.volume).abs() < 1e-6 && right.volume > 0.0 && right.volume < 1.0);
        let near = spatial_params([0.0, 0.0, -1.0], [0.0; 3], [1.0, 0.0, 0.0], 2.0, 30.0, 1.0, Bus::Sfx);
        assert_eq!(near.volume, 1.0);
        assert!(near.pan.abs() < 1e-6);
    }

    #[test]
    fn deterministic_render_and_synthesis() {
        let seq = || {
            let mut m = AudioMixer::new(44100);
            m.set_bus_volume(Bus::Music, 0.7);
            m.set_sidechain(Some(SidechainConfig::default()));
            m.play_music(Arc::new(AudioClip::sine(220.0, 1.0, 44100, 0.2)), 1.0, 0.2);
            m.play_sfx(Arc::new(AudioClip::noise(0.3, 44100, 0.15, 7)), 1.0, -0.4);
            m.play_voice(Arc::new(AudioClip::sine(440.0, 0.25, 44100, 0.3)), 0.8);
            let mut out = vec![0.0f32; 4410 * 2];
            m.render(&mut out, 4410);
            m.crossfade_music(Some(Arc::new(AudioClip::sine(330.0, 1.0, 44100, 0.2))), 1.0, 0.3);
            let mut tail = vec![0.0f32; 8820 * 2];
            m.render(&mut tail, 8820);
            out.extend_from_slice(&tail);
            (out, m.active_voices(), m.duck_level())
        };
        let a = seq();
        let b = seq();
        assert_eq!(a.0, b.0, "mixer output must be deterministic bit for bit");
        assert_eq!(a.1, b.1);
        assert_eq!(a.2, b.2);
        let peak = a.0.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.15 && peak <= 1.0, "audible, within range: {}", peak);
        // Sine and noise synthesis are deterministic and bounded.
        let s1 = AudioClip::sine(440.0, 0.05, 8000, 0.5);
        let s2 = AudioClip::sine(440.0, 0.05, 8000, 0.5);
        assert_eq!(s1, s2);
        assert_eq!(s1.frames, 400);
        assert!((s1.duration() - 0.05).abs() < 1e-6);
        assert!(s1.samples.iter().all(|v| v.abs() <= 0.5 + 1e-6));
        let n1 = AudioClip::noise(0.05, 8000, 0.2, 42);
        let n2 = AudioClip::noise(0.05, 8000, 0.2, 42);
        assert_eq!(n1, n2);
        assert!(n1.samples.iter().all(|v| v.abs() <= 0.2 + 1e-6));
        assert!(n1.samples.iter().any(|v| v.abs() > 0.01));
        // db_to_linear sanity.
        assert!((db_to_linear(0.0) - 1.0).abs() < 1e-6);
        assert!((db_to_linear(-6.0206) - 0.5).abs() < 1e-3);
    }
}
