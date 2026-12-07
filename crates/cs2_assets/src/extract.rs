//! Converts compiled CS2 assets (`.vmdl_c`, `.vmat_c`, `.vtex_c`) into glTF/PNG
//! in a local cache, using the Source 2 Viewer CLI (ValveResourceFormat) as an
//! external tool. Download it separately and point the editor at the executable.
//!
//! ⚠ The CLI flags below are UNVERIFIED against the current CLI version; check
//! `Source2Viewer-CLI --help` when setting this up (milestone M6).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::AssetError;

#[derive(Debug, Clone)]
pub struct Extractor {
    /// Path to `Source2Viewer-CLI(.exe)`.
    pub cli: PathBuf,
    /// Cache root, e.g. `<project>/asset_cache`.
    pub cache_dir: PathBuf,
}

impl Extractor {
    /// Where the glTF for `model` (a `.vmdl` source path) ends up.
    pub fn cached_model_path(&self, model: &str) -> PathBuf {
        self.cache_dir.join(Path::new(model).with_extension("glb"))
    }

    pub fn is_cached(&self, model: &str) -> bool {
        self.cached_model_path(model).is_file()
    }

    /// The command that would extract `model` from `vpk` into the cache.
    pub fn command(&self, vpk: &Path, model: &str) -> Command {
        let mut cmd = Command::new(&self.cli);
        cmd.arg("--input")
            .arg(vpk)
            .arg("--vpk_filepath")
            .arg(format!("{model}_c"))
            .arg("--output")
            .arg(&self.cache_dir)
            .arg("--decompile")
            .arg("--gltf_export_format")
            .arg("glb");
        cmd
    }

    /// Extracts `model` unless it is already cached. Returns the cached path.
    pub fn extract_model(&self, vpk: &Path, model: &str) -> Result<PathBuf, AssetError> {
        let out = self.cached_model_path(model);
        if out.is_file() {
            return Ok(out);
        }
        std::fs::create_dir_all(&self.cache_dir)?;
        let result = self.command(vpk, model).output()?;
        if !result.status.success() {
            return Err(AssetError::Extract(String::from_utf8_lossy(&result.stderr).into_owned()));
        }
        if out.is_file() {
            Ok(out)
        } else {
            Err(AssetError::Extract(format!("tool succeeded but {} was not written", out.display())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_path_mirrors_model_path() {
        let ex = Extractor { cli: "cli".into(), cache_dir: "cache".into() };
        assert_eq!(
            ex.cached_model_path("models/props/crate.vmdl"),
            PathBuf::from("cache").join("models/props/crate.glb")
        );
    }
}
