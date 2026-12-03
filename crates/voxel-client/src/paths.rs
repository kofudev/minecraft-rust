//! Emplacements des fichiers du jeu.
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct GamePaths {
    pub root: PathBuf,
}

impl GamePaths {
    /// Dossier du jeu : `--game-dir`, sinon `FERROCUBE_DIR`, sinon le dossier par défaut du système.
    pub fn root_for(explicit: Option<PathBuf>) -> PathBuf {
        explicit.or_else(|| std::env::var_os("FERROCUBE_DIR").map(PathBuf::from)).unwrap_or_else(default_root)
    }
    pub fn new(explicit: Option<PathBuf>) -> GamePaths {
        let root = Self::root_for(explicit);
        let _ = std::fs::create_dir_all(&root);
        let paths = GamePaths { root };
        // Packs de shaders : exemples copiés au premier lancement, dossier connu du rendu.
        crate::render::shaderpack::install_builtin(&paths.shaderpacks());
        crate::render::shaderpack::set_packs_dir(paths.shaderpacks());
        paths
    }
    /// Packs de shaders Ferrocube (un dossier par pack, voir docs/SHADERS.md).
    pub fn shaderpacks(&self) -> PathBuf {
        self.root.join("shaderpacks")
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
    /// Skin du joueur (PNG 64x64), envoyée aux serveurs et affichée sur son personnage.
    pub fn skin(&self) -> PathBuf {
        self.root.join("skin.png")
    }
    /// Lit et valide `skin.png` ; vide si absente ou invalide (skin par défaut).
    pub fn load_skin(&self) -> Vec<u8> {
        match std::fs::read(self.skin()) {
            Ok(b) if voxel_net::is_skin_png(&b) => b,
            Ok(_) => {
                log::warn!("skin.png ignorée : PNG 64x64 de 32 Kio au plus attendu");
                Vec::new()
            }
            Err(_) => Vec::new(),
        }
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
