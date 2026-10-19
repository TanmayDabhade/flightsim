//! Where the game finds its files. A shipped build keeps `assets/` and `tiles/` beside the executable; a
//! `cargo run` build falls back to the source tree. Bevy's own asset loading follows the same rule.

use std::path::PathBuf;

fn beside_exe(name: &str) -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join(name);
    p.exists().then_some(p)
}

pub fn assets_dir() -> PathBuf {
    beside_exe("assets").unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")))
}

/// `CIRCUIT_TILES` wins, then `tiles/` beside the executable, then the repo's `tiles/`.
pub fn tiles_dir() -> PathBuf {
    std::env::var_os("CIRCUIT_TILES")
        .map(PathBuf::from)
        .or_else(|| beside_exe("tiles"))
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../tiles")))
}

/// Per-user folder for settings and saves.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Circuit"))
    }
    #[cfg(target_os = "macos")]
    {
        Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/Circuit"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
        Some(base.join("Circuit"))
    }
}
