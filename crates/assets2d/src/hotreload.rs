//! Hot-reloadable manifest handle: reloads the JSON when the file changes on disk.

use std::path::{Path, PathBuf};

use crate::anim::Library;
use crate::manifest::{parse_manifest, AnimManifest};

/// Keeps the last successfully parsed manifest and its clip library, and
/// re-reads the file when its bytes changed (checked by content hash, so it
/// works even when the file system timestamp granularity is coarse).
#[derive(Debug, Clone)]
pub struct HotManifest {
    path: PathBuf,
    hash: u64,
    manifest: AnimManifest,
    library: Library,
}

pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl HotManifest {
    /// Load a manifest file from disk.
    pub fn load(path: impl AsRef<Path>) -> Result<HotManifest, String> {
        let path = path.as_ref().to_path_buf();
        let bytes = std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let text = String::from_utf8(bytes.clone()).map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest = parse_manifest(&text)?;
        let library = Library::from_manifest(&manifest);
        Ok(HotManifest { path, hash: fnv1a(&bytes), manifest, library })
    }

    /// Re-read the file if its contents changed. Returns `Ok(true)` when the
    /// manifest and library were replaced. On a read/parse error the previous
    /// manifest is kept and the error is returned.
    pub fn reload_if_changed(&mut self) -> Result<bool, String> {
        let bytes = std::fs::read(&self.path).map_err(|e| format!("read {}: {e}", self.path.display()))?;
        let h = fnv1a(&bytes);
        if h == self.hash {
            return Ok(false);
        }
        let text = String::from_utf8(bytes).map_err(|e| format!("{}: {e}", self.path.display()))?;
        let manifest = parse_manifest(&text)?;
        let library = Library::from_manifest(&manifest);
        self.manifest = manifest;
        self.library = library;
        self.hash = h;
        Ok(true)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn manifest(&self) -> &AnimManifest {
        &self.manifest
    }

    pub fn library(&self) -> &Library {
        &self.library
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("kengai_assets2d_{}_{}.json", tag, std::process::id()))
    }

    const A: &str = r#"{"hero":{"height_m":2.25,"states":{"idle":{"texture":"a.png","loop":true}}}}"#;
    const B: &str = r#"{"hero":{"height_m":2.4,"states":{"idle":{"texture":"a.png","loop":true},"run":{"textures":["r1.png","r2.png"],"fps":9.5,"loop":true}}}}"#;

    #[test]
    fn hot_manifest_reloads_on_content_change() {
        let p = temp_path("hot");
        std::fs::write(&p, A).unwrap();
        let mut hm = HotManifest::load(&p).expect("load");
        assert_eq!(hm.library().actor("hero").unwrap().def.height_m, Some(2.25));
        assert!(hm.library().clip("hero", "run").is_none());
        // unchanged file -> no reload
        assert_eq!(hm.reload_if_changed(), Ok(false));
        // rewrite with a different manifest -> reload
        std::fs::write(&p, B).unwrap();
        assert_eq!(hm.reload_if_changed(), Ok(true));
        assert_eq!(hm.library().actor("hero").unwrap().def.height_m, Some(2.4));
        assert_eq!(hm.library().clip("hero", "run").unwrap().fps, 9.5);
        // same second reload is a no-op
        assert_eq!(hm.reload_if_changed(), Ok(false));
        // broken JSON keeps the previous manifest and reports an error
        std::fs::write(&p, "{broken").unwrap();
        assert!(hm.reload_if_changed().is_err());
        assert_eq!(hm.library().actor("hero").unwrap().def.height_m, Some(2.4));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn load_missing_or_invalid_file_errors() {
        let p = temp_path("missing");
        let _ = std::fs::remove_file(&p);
        assert!(HotManifest::load(&p).is_err());
        let q = temp_path("invalid");
        std::fs::write(&q, "not json").unwrap();
        assert!(HotManifest::load(&q).is_err());
        let _ = std::fs::remove_file(&q);
    }
}
