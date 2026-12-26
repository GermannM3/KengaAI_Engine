//! Sound-card output for `kengai_audio`: streams a shared [`AudioMixer`] to the
//! default output device.
//!
//! On Windows the backend is `winmm.dll` waveOut: 16-bit stereo PCM at the mixer
//! sample rate, the default mapper device, [`BUFFER_COUNT`] buffers of
//! [`BUFFER_FRAMES`] frames kept in flight and refilled by polling `WHDR_DONE`
//! (no callbacks, no COM, no extra crates). On other platforms the module
//! compiles to a stub: [`backend_name`] is `"null"`, [`device_count`] is `0` and
//! [`open_output`] returns an error, so callers can degrade to silence.
//!
//! ```no_run
//! use std::sync::{Arc, Mutex};
//! use kengai_audio::{open_output, AudioClip, AudioMixer, PlayParams};
//!
//! let mixer = Arc::new(Mutex::new(AudioMixer::new(44100)));
//! let clip = Arc::new(AudioClip::from_wav_file("music.wav")?);
//! mixer.lock().unwrap().play(clip, PlayParams::music(0.8, 0.3));
//! // The output thread renders 1024-frame blocks from the mixer until dropped.
//! let out = open_output(mixer.clone(), 44100)?;
//! std::thread::sleep(std::time::Duration::from_secs(1));
//! println!("frames sent to the device: {}", out.frames_written());
//! out.stop();
//! # Ok::<(), String>(())
//! ```

use crate::AudioMixer;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Stereo frames rendered into every device buffer (about 23 ms at 44.1 kHz).
pub const BUFFER_FRAMES: usize = 1024;
/// Number of buffers kept queued in the device (about 70 ms of slack at 44.1 kHz).
pub const BUFFER_COUNT: usize = 3;

/// Name of the compiled output backend: `"waveOut"` on Windows, `"null"` elsewhere.
pub fn backend_name() -> &'static str {
    if cfg!(windows) {
        "waveOut"
    } else {
        "null"
    }
}

/// Number of output devices visible to the backend (0 on non-Windows or when
/// the machine has no sound card / audio service).
pub fn device_count() -> usize {
    #[cfg(windows)]
    {
        win::num_devs()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Convert interleaved `f32` samples in `-1..1` to 16-bit PCM (`i16`), clamping
/// out-of-range values. Returns the number of samples written
/// (`min(samples.len(), out.len())`).
pub fn pcm16_from_f32(samples: &[f32], out: &mut [i16]) -> usize {
    let n = samples.len().min(out.len());
    for (o, &s) in out.iter_mut().zip(samples.iter()).take(n) {
        let v = if s.is_nan() { 0.0 } else { s.clamp(-1.0, 1.0) };
        *o = (v * 32767.0).round() as i16;
    }
    n
}

struct Shared {
    stop: AtomicBool,
    running: AtomicBool,
    frames: AtomicU64,
    buffers: AtomicU64,
    error: Mutex<Option<String>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            running: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            buffers: AtomicU64::new(0),
            error: Mutex::new(None),
        }
    }
    fn set_error(&self, msg: String) {
        if let Ok(mut e) = self.error.lock() {
            *e = Some(msg);
        }
    }
}

/// Handle to a running output thread. Dropping it (or calling [`stop`]) stops
/// playback, releases the device and joins the thread.
///
/// [`stop`]: AudioOutput::stop
pub struct AudioOutput {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    sample_rate: u32,
}

impl std::fmt::Debug for AudioOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutput")
            .field("sample_rate", &self.sample_rate)
            .field("running", &self.is_running())
            .field("frames_written", &self.frames_written())
            .finish()
    }
}

impl AudioOutput {
    /// True while the output thread is alive and the device is open.
    pub fn is_running(&self) -> bool {
        self.thread.is_some() && self.shared.running.load(Ordering::SeqCst) && !self.shared.stop.load(Ordering::SeqCst)
    }

    /// Sample rate the device was opened with (must match the mixer).
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Total stereo frames submitted to the device (including queued buffers).
    pub fn frames_written(&self) -> u64 {
        self.shared.frames.load(Ordering::Relaxed)
    }

    /// Total device buffers submitted.
    pub fn buffers_written(&self) -> u64 {
        self.shared.buffers.load(Ordering::Relaxed)
    }

    /// Last backend error (device open/write failure), if any.
    pub fn last_error(&self) -> Option<String> {
        self.shared.error.lock().ok().and_then(|e| e.clone())
    }

    /// Stop playback, close the device and wait for the output thread.
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

/// Start streaming `mixer` to the default output device at `sample_rate` (must
/// equal `mixer.sample_rate`). The mixer is rendered on a dedicated thread in
/// blocks of [`BUFFER_FRAMES`] stereo frames; the caller keeps mutating the
/// mixer (play/stop voices, buses, sidechain) whenever it likes.
pub fn open_output(mixer: Arc<Mutex<AudioMixer>>, sample_rate: u32) -> Result<AudioOutput, String> {
    if sample_rate == 0 {
        return Err("вывод звука: нулевая частота дискретизации".to_string());
    }
    let mixer_rate = match mixer.lock() {
        Ok(m) => m.sample_rate,
        Err(p) => p.into_inner().sample_rate,
    };
    if mixer_rate != sample_rate {
        return Err(format!(
            "вывод звука: частота устройству {} Гц не совпадает с частотой микшера {} Гц",
            sample_rate, mixer_rate
        ));
    }
    if device_count() == 0 {
        return Err(format!("вывод звука ({}): звуковые устройства не найдены", backend_name()));
    }
    let shared = Arc::new(Shared::new());
    shared.running.store(true, Ordering::SeqCst);
    let thread_shared = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("kengai-audio-out".to_string())
        .spawn(move || run_stream(mixer, sample_rate, thread_shared));
    match spawned {
        Ok(thread) => {
            // Wait briefly for the device open result so immediate errors are
            // reported synchronously to the caller.
            for _ in 0..200 {
                if !shared.running.load(Ordering::SeqCst) {
                    break;
                }
                if shared.buffers.load(Ordering::Relaxed) > 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            if !shared.running.load(Ordering::SeqCst) {
                let _ = thread.join();
                let msg = shared
                    .error
                    .lock()
                    .ok()
                    .and_then(|e| e.clone())
                    .unwrap_or_else(|| "вывод звука: устройство не открылось".to_string());
                return Err(msg);
            }
            Ok(AudioOutput {
                shared,
                thread: Some(thread),
                sample_rate,
            })
        }
        Err(e) => {
            shared.running.store(false, Ordering::SeqCst);
            Err(format!("вывод звука: не удалось запустить поток: {}", e))
        }
    }
}

#[cfg(windows)]
fn run_stream(mixer: Arc<Mutex<AudioMixer>>, sample_rate: u32, shared: Arc<Shared>) {
    win::run(mixer, sample_rate, shared);
}

#[cfg(not(windows))]
fn run_stream(_mixer: Arc<Mutex<AudioMixer>>, _sample_rate: u32, shared: Arc<Shared>) {
    shared.set_error("вывод звука (waveOut) реализован только для Windows".to_string());
    shared.running.store(false, Ordering::SeqCst);
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    const MMSYSERR_NOERROR: u32 = 0;
    const MMSYSERR_BADDEVICEID: u32 = 2;
    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const WAVE_FORMAT_PCM: u16 = 1;
    const CALLBACK_NULL: u32 = 0;
    const WAVERR_BUSY: u32 = 33;
    const WAVERR_STILLPLAYING: u32 = 33;
    const WHDR_DONE: u32 = 0x0000_0001;

    #[repr(C)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut c_void,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        dw_reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutGetNumDevs() -> u32;
        fn waveOutOpen(
            phwo: *mut *mut c_void,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveOutPrepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutWrite(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutReset(hwo: *mut c_void) -> u32;
        fn waveOutUnprepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutClose(hwo: *mut c_void) -> u32;
    }

    pub fn num_devs() -> usize {
        unsafe { waveOutGetNumDevs() as usize }
    }

    unsafe fn cleanup(hwo: *mut c_void, headers: &mut [WaveHdr], prepared: usize) {
        // Stop playback first: waveOutReset marks queued buffers as done.
        waveOutReset(hwo);
        let hdr_size = size_of::<WaveHdr>() as u32;
        for h in headers.iter_mut().take(prepared) {
            for _ in 0..50 {
                let rc = waveOutUnprepareHeader(hwo, h as *mut WaveHdr, hdr_size);
                if rc != WAVERR_STILLPLAYING {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        waveOutClose(hwo);
    }

    pub fn run(mixer: Arc<Mutex<AudioMixer>>, sample_rate: u32, shared: Arc<Shared>) {
        unsafe {
            let wf = WaveFormatEx {
                w_format_tag: WAVE_FORMAT_PCM,
                n_channels: 2,
                n_samples_per_sec: sample_rate,
                n_avg_bytes_per_sec: sample_rate * 4,
                n_block_align: 4,
                w_bits_per_sample: 16,
                cb_size: 0,
            };
            let mut hwo: *mut c_void = std::ptr::null_mut();
            let rc = waveOutOpen(&mut hwo, WAVE_MAPPER, &wf, 0, 0, CALLBACK_NULL);
            if rc != MMSYSERR_NOERROR {
                let msg = if rc == MMSYSERR_BADDEVICEID {
                    "waveOutOpen: нет звукового устройства (WAVE_MAPPER)".to_string()
                } else {
                    format!("waveOutOpen: ошибка {}", rc)
                };
                shared.set_error(msg);
                shared.running.store(false, Ordering::SeqCst);
                return;
            }
            let hdr_size = size_of::<WaveHdr>() as u32;
            let mut buffers: Vec<Vec<i16>> = (0..BUFFER_COUNT).map(|_| vec![0i16; BUFFER_FRAMES * 2]).collect();
            let mut headers: Box<[WaveHdr]> = (0..BUFFER_COUNT)
                .map(|i| WaveHdr {
                    lp_data: buffers[i].as_mut_ptr() as *mut c_void,
                    dw_buffer_length: (BUFFER_FRAMES * 2 * 2) as u32,
                    dw_bytes_recorded: 0,
                    dw_user: i,
                    dw_flags: 0,
                    dw_loops: 0,
                    lp_next: std::ptr::null_mut(),
                    dw_reserved: 0,
                })
                .collect::<Vec<_>>()
                .into_boxed_slice();
            let mut prepared = 0usize;
            for i in 0..BUFFER_COUNT {
                let rc = waveOutPrepareHeader(hwo, &mut headers[i], hdr_size);
                if rc != MMSYSERR_NOERROR {
                    shared.set_error(format!("waveOutPrepareHeader: ошибка {}", rc));
                    cleanup(hwo, &mut headers, prepared);
                    shared.running.store(false, Ordering::SeqCst);
                    return;
                }
                prepared += 1;
            }
            let mut fbuf = vec![0f32; BUFFER_FRAMES * 2];
            let mut queued = [false; BUFFER_COUNT];
            while !shared.stop.load(Ordering::SeqCst) {
                let mut wrote = false;
                for i in 0..BUFFER_COUNT {
                    if shared.stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let done = (headers[i].dw_flags & WHDR_DONE) != 0;
                    if queued[i] && !done {
                        continue; // still in the device queue
                    }
                    // Render the next block from the mixer (never hold the lock
                    // across the FFI call).
                    {
                        let mut m = match mixer.lock() {
                            Ok(g) => g,
                            Err(p) => p.into_inner(),
                        };
                        m.render(&mut fbuf, BUFFER_FRAMES);
                    }
                    pcm16_from_f32(&fbuf, &mut buffers[i]);
                    headers[i].dw_flags &= !WHDR_DONE;
                    headers[i].dw_buffer_length = (BUFFER_FRAMES * 2 * 2) as u32;
                    headers[i].dw_bytes_recorded = 0;
                    let rc = waveOutWrite(hwo, &mut headers[i], hdr_size);
                    if rc == MMSYSERR_NOERROR {
                        queued[i] = true;
                        wrote = true;
                        shared.frames.fetch_add(BUFFER_FRAMES as u64, Ordering::Relaxed);
                        shared.buffers.fetch_add(1, Ordering::Relaxed);
                    } else if rc == WAVERR_BUSY {
                        queued[i] = false;
                    } else {
                        shared.set_error(format!("waveOutWrite: ошибка {}", rc));
                        shared.stop.store(true, Ordering::SeqCst);
                        break;
                    }
                }
                if !wrote {
                    // All buffers are in flight (or the device refused a write):
                    // poll again shortly.
                    std::thread::sleep(Duration::from_millis(3));
                }
            }
            cleanup(hwo, &mut headers, prepared);
            shared.running.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm16_conversion_scales_and_clamps() {
        let src = [-2.0f32, -1.0, -0.5, 0.0, 0.5, 1.0, 2.0, f32::NAN];
        let mut out = [0i16; 8];
        let n = pcm16_from_f32(&src, &mut out);
        assert_eq!(n, 8);
        assert_eq!(out[0], -32767);
        assert_eq!(out[1], -32767);
        assert!((out[2] as i32 + 16384).abs() <= 1, "half negative: {}", out[2]);
        assert_eq!(out[3], 0);
        assert!((out[4] as i32 - 16384).abs() <= 1, "half positive: {}", out[4]);
        assert_eq!(out[5], 32767);
        assert_eq!(out[6], 32767);
        assert_eq!(out[7], 0, "NaN must become silence");
        // Shorter destination limits the count.
        let mut small = [1i16; 3];
        assert_eq!(pcm16_from_f32(&src, &mut small), 3);
        assert_eq!(small[0], -32767);
        assert_eq!(small[2], out[2]);
    }

    #[test]
    fn open_output_validates_arguments() {
        let mixer = Arc::new(Mutex::new(AudioMixer::new(44100)));
        assert!(open_output(mixer.clone(), 0).is_err(), "zero rate must be rejected");
        let e = open_output(mixer.clone(), 22050).unwrap_err();
        assert!(e.contains("22050") && e.contains("44100"), "rate mismatch message: {}", e);
        // Matching rate: either a device exists (no CI runner has one) or a
        // clear error is returned; it must never panic.
        match open_output(mixer.clone(), 44100) {
            Ok(out) => {
                assert!(out.is_running());
                assert_eq!(out.sample_rate(), 44100);
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
                while out.frames_written() == 0 && std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                assert!(out.frames_written() > 0, "device must consume buffers");
                out.stop();
            }
            Err(e) => {
                assert!(!e.is_empty(), "error must explain why output did not open");
            }
        }
    }

    #[test]
    fn backend_probe_is_consistent() {
        let name = backend_name();
        let n = device_count();
        if cfg!(windows) {
            assert_eq!(name, "waveOut");
        } else {
            assert_eq!(name, "null");
            assert_eq!(n, 0);
            let mixer = Arc::new(Mutex::new(AudioMixer::new(44100)));
            assert!(open_output(mixer, 44100).is_err(), "non-Windows stub must refuse output");
        }
    }
}
