use rodio::source::{SineWave, Source};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct AudioAsset {
    pub name: String,
    pub path: Option<PathBuf>,
    pub duration: Option<Duration>,
}

pub struct AudioSystem {
    _stream: Option<OutputStream>,
    stream_handle: Option<OutputStreamHandle>,
    master_sink: Option<Sink>,
    sfx_sink: Option<Sink>,
    music_sink: Option<Sink>,
    ambient_sink: Option<Sink>,
    registered_assets: HashMap<String, AudioAsset>,
    master_volume: f32,
    sfx_volume: f32,
    music_volume: f32,
    ambient_volume: f32,
}

impl Default for AudioSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioSystem {
    pub fn new() -> Self {
        match OutputStream::try_default() {
            Ok((stream, handle)) => {
                let master_sink = Sink::try_new(&handle).ok();
                let sfx_sink = Sink::try_new(&handle).ok();
                let music_sink = Sink::try_new(&handle).ok();
                let ambient_sink = Sink::try_new(&handle).ok();
                Self {
                    _stream: Some(stream),
                    stream_handle: Some(handle),
                    master_sink,
                    sfx_sink,
                    music_sink,
                    ambient_sink,
                    registered_assets: HashMap::new(),
                    master_volume: 1.0,
                    sfx_volume: 1.0,
                    music_volume: 0.7,
                    ambient_volume: 0.5,
                }
            }
            Err(e) => {
                eprintln!("[AudioSystem] No audio device available: {}", e);
                Self {
                    _stream: None,
                    stream_handle: None,
                    master_sink: None,
                    sfx_sink: None,
                    music_sink: None,
                    ambient_sink: None,
                    registered_assets: HashMap::new(),
                    master_volume: 1.0,
                    sfx_volume: 1.0,
                    music_volume: 0.7,
                    ambient_volume: 0.5,
                }
            }
        }
    }

    pub fn is_available(&self) -> bool {
        self.stream_handle.is_some()
    }

    pub fn register_asset(&mut self, name: impl Into<String>, path: impl AsRef<Path>) {
        let name_str = name.into();
        let p = path.as_ref().to_path_buf();
        let duration = File::open(&p)
            .ok()
            .and_then(|f| Decoder::new(BufReader::new(f)).ok())
            .and_then(|d| d.total_duration());
        self.registered_assets.insert(
            name_str.clone(),
            AudioAsset {
                name: name_str,
                path: Some(p),
                duration,
            },
        );
    }

    pub fn get_asset(&self, name: &str) -> Option<&AudioAsset> {
        self.registered_assets.get(name)
    }

    pub fn play_sfx(&self, name: &str) -> bool {
        let Some(asset) = self.registered_assets.get(name) else {
            return false;
        };
        let Some(ref path) = asset.path else { return false; };
        let Some(ref _handle) = self.stream_handle else {
            return false;
        };
        let Ok(file) = File::open(path) else { return false; };
        let buf = BufReader::new(file);
        let Ok(src) = Decoder::new(buf) else { return false; };
        let Some(ref sink) = self.sfx_sink else { return false; };
        sink.append(src.buffered());
        true
    }

    pub fn play_sfx_beep(&self, freq: f32, dur_ms: u64) {
        let Some(ref _handle) = self.stream_handle else { return; };
        let Some(ref sink) = self.sfx_sink else { return; };
        let source = SineWave::new(freq)
            .take_duration(Duration::from_millis(dur_ms))
            .amplify(0.15);
        sink.append(source);
    }

    pub fn play_music_file(&self, path: impl AsRef<Path>, looping: bool) -> bool {
        let Some(ref _handle) = self.stream_handle else { return false; };
        let Some(ref sink) = self.music_sink else { return false; };
        let Ok(file) = File::open(path) else { return false; };
        let buf = BufReader::new(file);
        let Ok(src) = Decoder::new(buf) else { return false; };
        let src: Box<dyn Source<Item = f32> + Send> = if looping {
            Box::new(src.repeat_infinite())
        } else {
            Box::new(src)
        };
        sink.stop();
        sink.append(src.convert_samples());
        true
    }

    pub fn play_music_asset(&self, name: &str, looping: bool) -> bool {
        let Some(asset) = self.registered_assets.get(name) else {
            return false;
        };
        let Some(ref path) = asset.path else { return false; };
        self.play_music_file(path, looping)
    }

    pub fn play_ambient_asset(&self, name: &str) -> bool {
        let Some(asset) = self.registered_assets.get(name) else {
            return false;
        };
        let Some(ref path) = asset.path else { return false; };
        let Some(ref _handle) = self.stream_handle else { return false; };
        let Some(ref sink) = self.ambient_sink else { return false; };
        let Ok(file) = File::open(path) else { return false; };
        let buf = BufReader::new(file);
        let Ok(src) = Decoder::new(buf) else { return false; };
        sink.stop();
        sink.append(src.repeat_infinite().convert_samples());
        true
    }

    pub fn set_master_volume(&mut self, v: f32) {
        self.master_volume = v.clamp(0.0, 1.0);
        self.apply_volumes();
    }

    pub fn set_sfx_volume(&mut self, v: f32) {
        self.sfx_volume = v.clamp(0.0, 1.0);
        self.apply_volumes();
    }

    pub fn set_music_volume(&mut self, v: f32) {
        self.music_volume = v.clamp(0.0, 1.0);
        self.apply_volumes();
    }

    pub fn set_ambient_volume(&mut self, v: f32) {
        self.ambient_volume = v.clamp(0.0, 1.0);
        self.apply_volumes();
    }

    fn apply_volumes(&self) {
        if let Some(ref s) = self.master_sink {
            s.set_volume(self.master_volume);
        }
        if let Some(ref s) = self.sfx_sink {
            s.set_volume(self.sfx_volume * self.master_volume);
        }
        if let Some(ref s) = self.music_sink {
            s.set_volume(self.music_volume * self.master_volume);
        }
        if let Some(ref s) = self.ambient_sink {
            s.set_volume(self.ambient_volume * self.master_volume);
        }
    }

    pub fn pause_all(&self) {
        if let Some(ref s) = self.sfx_sink { s.pause(); }
        if let Some(ref s) = self.music_sink { s.pause(); }
        if let Some(ref s) = self.ambient_sink { s.pause(); }
    }

    pub fn resume_all(&self) {
        if let Some(ref s) = self.sfx_sink { s.play(); }
        if let Some(ref s) = self.music_sink { s.play(); }
        if let Some(ref s) = self.ambient_sink { s.play(); }
    }

    pub fn stop_all(&self) {
        if let Some(ref s) = self.sfx_sink { s.stop(); }
        if let Some(ref s) = self.music_sink { s.stop(); }
        if let Some(ref s) = self.ambient_sink { s.stop(); }
    }

    pub fn music_empty(&self) -> bool {
        self.music_sink.as_ref().map(|s| s.empty()).unwrap_or(true)
    }

    pub fn sfx_len(&self) -> usize {
        self.registered_assets.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_creation_does_not_panic() {
        let _audio = AudioSystem::new();
    }

    #[test]
    fn asset_registration_works() {
        let mut audio = AudioSystem::new();
        audio.register_asset("test", "C:\\invalid\\path.wav");
        assert_eq!(audio.sfx_len(), 1);
        assert!(audio.get_asset("test").is_some());
    }

    #[test]
    fn volume_controls_clamp_correctly() {
        let mut audio = AudioSystem::new();
        audio.set_master_volume(2.0);
        audio.set_sfx_volume(-0.5);
        assert!((audio.master_volume - 1.0).abs() < 1e-6);
        assert!((audio.sfx_volume - 0.0).abs() < 1e-6);
    }
}
