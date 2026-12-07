//! Access to the user's local CS2 install: finding it, indexing its VPK
//! archives and turning compiled assets into something the editor can render.
//!
//! Nothing from Valve is shipped with the editor. Assets are read from the
//! user's install and converted into a local cache at runtime.

pub mod extract;
pub mod locate;
pub mod vdf;
pub mod vpk;

use std::path::PathBuf;

pub use locate::{find_cs2, Cs2Install};
pub use vpk::{Vpk, VpkEntry};

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a VPK file (bad signature)")]
    BadSignature,
    #[error("unsupported VPK version {0}")]
    UnsupportedVersion(u32),
    #[error("corrupt VPK directory: {0}")]
    Corrupt(&'static str),
    #[error("file not found in VPK: {0}")]
    NotFound(String),
    #[error("CS2 install not found")]
    Cs2NotFound,
    #[error("extraction tool failed: {0}")]
    Extract(String),
}

/// A browsable prop: the source path used in maps and an optional cached render model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropAsset {
    /// e.g. `models/props/de_dust/.../crate.vmdl` (what the `.vmap` references)
    pub model: String,
    /// glTF in the local cache, once extracted.
    pub cached: Option<PathBuf>,
}

/// Lists every model under `models/props*` in the VPK, as source (`.vmdl`) paths.
pub fn list_props(vpk: &Vpk) -> Vec<PropAsset> {
    let mut props: Vec<PropAsset> = vpk
        .entries()
        .filter(|e| e.path.starts_with("models/props") && e.path.ends_with(".vmdl_c"))
        .map(|e| PropAsset {
            model: e.path.trim_end_matches("_c").to_owned(),
            cached: None,
        })
        .collect();
    props.sort_by(|a, b| a.model.cmp(&b.model));
    props
}
