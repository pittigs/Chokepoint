//! Finds the CS2 install via Steam.

use std::path::{Path, PathBuf};

use crate::vdf;

/// Steam app id of Counter-Strike 2.
pub const CS2_APP_ID: &str = "730";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cs2Install {
    /// `.../steamapps/common/Counter-Strike Global Offensive`
    pub root: PathBuf,
}

impl Cs2Install {
    pub fn from_root(root: impl Into<PathBuf>) -> Option<Self> {
        let install = Self { root: root.into() };
        install.main_vpk().is_file().then_some(install)
    }

    /// `game/csgo` — compiled game content.
    pub fn game_dir(&self) -> PathBuf {
        self.root.join("game").join("csgo")
    }

    /// The main asset archive (props, materials, ...).
    pub fn main_vpk(&self) -> PathBuf {
        self.game_dir().join("pak01_dir.vpk")
    }

    /// `content/csgo_addons` — where Workshop Tools addons (and our `.vmap`s) live.
    pub fn addons_content_dir(&self) -> PathBuf {
        self.root.join("content").join("csgo_addons")
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("game").join("bin").join("win64")
    }

    /// Valve's asset compiler, installed with the CS2 Workshop Tools.
    pub fn resource_compiler(&self) -> PathBuf {
        self.bin_dir().join("resourcecompiler.exe")
    }

    pub fn has_workshop_tools(&self) -> bool {
        self.resource_compiler().is_file()
    }
}

/// Library folders listed in `steamapps/libraryfolders.vdf`, plus the Steam dir itself.
pub fn steam_libraries(steam_root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![steam_root.to_path_buf()];
    let file = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Some(root) = std::fs::read_to_string(file).ok().and_then(|t| vdf::parse(&t)) {
        if let Some(folders) = root.get("libraryfolders") {
            for (_, folder) in folders.entries() {
                if let Some(path) = folder.get("path").and_then(vdf::Vdf::as_str) {
                    let p = PathBuf::from(path);
                    if !libs.contains(&p) {
                        libs.push(p);
                    }
                }
            }
        }
    }
    libs
}

fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") {
            if let Ok(path) = key.get_value::<String, _>("SteamPath") {
                roots.push(PathBuf::from(path));
            }
        }
        if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\WOW6432Node\\Valve\\Steam") {
            if let Ok(path) = key.get_value::<String, _>("InstallPath") {
                roots.push(PathBuf::from(path));
            }
        }
        roots.push(PathBuf::from("C:\\Program Files (x86)\\Steam"));
    }
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join(".steam/steam"));
        roots.push(home.join(".local/share/Steam"));
    }
    roots
}

/// Looks for CS2 in every Steam library. `CS2_PATH` overrides the search.
pub fn find_cs2() -> Option<Cs2Install> {
    if let Some(p) = std::env::var_os("CS2_PATH") {
        return Cs2Install::from_root(p);
    }
    steam_roots()
        .iter()
        .flat_map(|r| steam_libraries(r))
        .find_map(|lib| {
            Cs2Install::from_root(lib.join("steamapps").join("common").join("Counter-Strike Global Offensive"))
        })
}
