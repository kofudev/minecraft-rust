//! Emplacements des fichiers du jeu.
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct GamePaths {
    pub root: PathBuf,
}

impl GamePaths {
    pub fn new(explicit: Option<PathBuf>) -> GamePaths {
        let root = explicit.or_else(|| std::env::var_os("FERROCUBE_DIR").map(PathBuf::from)).unwrap_or_else(default_root);
        let _ = std::fs::create_dir_all(&root);
        GamePaths { root }
    }
    pub fn saves(&self) -> PathBuf {
        self.root.join("saves")
    }
    pub fn options(&self) -> PathBuf {
        self.root.join("options.json")
    }
    pub fn servers(&self) -> PathBuf {
        self.root.join("servers.json")
    }
    pub fn screenshots(&self) -> PathBuf {
        self.root.join("screenshots")
    }
    pub fn imported_assets(&self) -> PathBuf {
        self.root.join("assets-1.16.5")
    }
}

fn default_root() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join(".ferrocube");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Library/Application Support/ferrocube");
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".ferrocube");
    }
    PathBuf::from(".ferrocube")
}
