//! Données du launcher : réglages (`launcher.json`), pseudo, liste de serveurs partagée avec
//! le jeu (`servers.json`, même format que `voxel-client/src/screens/multiplayer.rs`) et skin.
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// Dossier du jeu par défaut, identique à `voxel-client/src/paths.rs` :
/// `FERROCUBE_DIR`, sinon `%APPDATA%\.ferrocube` (Windows), `~/Library/Application Support/ferrocube`
/// (macOS) ou `~/.ferrocube`.
pub fn default_game_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("FERROCUBE_DIR") {
        return PathBuf::from(d);
    }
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

/// Réglages propres au launcher, rangés dans le dossier du jeu par défaut (`launcher.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub username: String,
    /// Dossier du jeu choisi par l'utilisateur (sinon [`default_game_dir`]).
    pub game_dir: Option<PathBuf>,
    /// Exécutable du jeu choisi à la main (sinon détection automatique).
    pub game_exe: Option<PathBuf>,
    /// Arguments ajoutés à chaque lancement (ex. `--width 1280 --height 720`).
    pub extra_args: String,
    /// Réduire la fenêtre du launcher pendant la partie.
    pub minimize_on_launch: bool,
    /// Adresse du dernier serveur rejoint (présélection).
    pub last_server: Option<String>,
    /// Mots de passe retenus à la demande du joueur, clé `pseudo@adresse` (pseudo en minuscules).
    /// Enregistrés **en clair** dans ce fichier : l'écran Compte le dit avant de cocher la case.
    pub saved_passwords: std::collections::BTreeMap<String, String>,
    /// Ne pas chercher de mise à jour au démarrage (réglage Options).
    pub skip_update_check: bool,
}

/// Clé d'un mot de passe retenu (le serveur ignore la casse du pseudo).
pub fn password_key(username: &str, address: &str) -> String {
    format!("{}@{}", username.to_ascii_lowercase(), address.trim())
}

impl Config {
    pub fn load(path: &Path) -> Config {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let s = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        write_atomic(path, s.as_bytes())
    }
    pub fn game_dir(&self) -> PathBuf {
        self.game_dir.clone().unwrap_or_else(default_game_dir)
    }
}

/// Écrit via un fichier temporaire puis renomme (pas de fichier à moitié écrit).
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Pseudo valide : 3 à 16 caractères parmi `A-Z a-z 0-9 _`.
pub fn validate_username(name: &str) -> Result<(), String> {
    let n = name.chars().count();
    if n < 3 {
        return Err("Le pseudo doit contenir au moins 3 caractères.".into());
    }
    if n > 16 {
        return Err("Le pseudo ne peut pas dépasser 16 caractères.".into());
    }
    if let Some(c) = name.chars().find(|c| !(c.is_ascii_alphanumeric() || *c == '_')) {
        return Err(format!("Caractère « {c} » refusé : lettres sans accent, chiffres et _ uniquement."));
    }
    Ok(())
}

/// Pseudo enregistré par le jeu dans `options.json` (champ `username`), s'il est valide.
pub fn username_from_options(game_dir: &Path) -> Option<String> {
    let s = std::fs::read_to_string(game_dir.join("options.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&s).ok()?;
    let name = v.get("username")?.as_str()?.trim().to_string();
    validate_username(&name).ok().map(|_| name)
}

/// Entrée de `servers.json` (format du menu Multijoueur du jeu).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    pub name: String,
    pub address: String,
}

/// Lit `servers.json` ; fichier absent ou illisible : liste vide (comme le jeu), 1000 entrées au plus.
pub fn load_servers(path: &Path) -> Vec<ServerEntry> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<ServerEntry>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .take(1000)
        .collect()
}

pub fn save_servers(path: &Path, list: &[ServerEntry]) -> std::io::Result<()> {
    let s = serde_json::to_string_pretty(list).map_err(std::io::Error::other)?;
    write_atomic(path, s.as_bytes())
}

/// Port par défaut des serveurs Ferrocube.
pub const DEFAULT_PORT: u16 = voxel_net::DEFAULT_PORT;

/// Sépare `hôte[:port]` (IPv6 entre crochets ou nue). Port par défaut : [`DEFAULT_PORT`].
pub fn split_host_port(addr: &str) -> Option<(String, u16)> {
    let addr = addr.trim();
    if addr.is_empty() || addr.chars().any(char::is_whitespace) {
        return None;
    }
    let (host, port) = if let Some(rest) = addr.strip_prefix('[') {
        let (h, tail) = rest.split_once(']')?;
        match tail {
            "" => (h, None),
            t => (h, Some(t.strip_prefix(':')?)),
        }
    } else if addr.matches(':').count() == 1 {
        let (h, p) = addr.split_once(':')?;
        (h, Some(p))
    } else {
        (addr, None)
    };
    if host.is_empty() {
        return None;
    }
    let port = match port {
        None => DEFAULT_PORT,
        Some(p) => p.parse::<u16>().ok().filter(|p| *p != 0)?,
    };
    Some((host.to_string(), port))
}

/// Valide le formulaire « serveur » ; renvoie l'entrée nettoyée.
pub fn validate_server(name: &str, address: &str) -> Result<ServerEntry, String> {
    let name = name.trim();
    let address = address.trim();
    if name.is_empty() {
        return Err("Donnez un nom au serveur.".into());
    }
    if name.chars().count() > 48 {
        return Err("Nom trop long (48 caractères au plus).".into());
    }
    if address.is_empty() {
        return Err("Indiquez l'adresse du serveur (hôte ou hôte:port).".into());
    }
    if address.len() > 261 || split_host_port(address).is_none() {
        return Err(format!("Adresse « {address} » invalide : attendu hôte ou hôte:port (port 1 à 65535)."));
    }
    Ok(ServerEntry { name: name.to_string(), address: address.to_string() })
}

/// Erreur de validation d'une skin.
#[derive(Debug, PartialEq, Eq)]
pub enum SkinError {
    TooLarge(usize),
    NotPng,
    BadSize(u32, u32),
    Corrupt,
}

impl fmt::Display for SkinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SkinError::TooLarge(n) => {
                write!(f, "Fichier trop lourd ({} Kio) : 32 Kio au plus.", n.div_ceil(1024))
            }
            SkinError::NotPng => write!(f, "Ce fichier n'est pas une image PNG."),
            SkinError::BadSize(w, h) => {
                write!(f, "L'image fait {w}x{h} pixels : une skin doit faire exactement 64x64.")
            }
            SkinError::Corrupt => write!(f, "Image PNG illisible ou endommagée."),
        }
    }
}

/// Vérifie qu'un fichier est une skin acceptée par le jeu (PNG 64x64, 32 Kio au plus,
/// même règle que `voxel_net::is_skin_png`) et qu'elle se décode ; renvoie l'image RGBA.
pub fn validate_skin(bytes: &[u8]) -> Result<image::RgbaImage, SkinError> {
    if bytes.len() > voxel_net::MAX_SKIN_BYTES {
        return Err(SkinError::TooLarge(bytes.len()));
    }
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[..8] != SIG || &bytes[12..16] != b"IHDR" {
        return Err(SkinError::NotPng);
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if (w, h) != (64, 64) || !voxel_net::is_skin_png(bytes) {
        return Err(SkinError::BadSize(w, h));
    }
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).map_err(|_| SkinError::Corrupt)?;
    Ok(img.to_rgba8())
}

/// Installe une skin validée en `<dossier>/skin.png` ; l'ancienne est gardée en `skin-precedente.png`.
pub fn install_skin(game_dir: &Path, bytes: &[u8]) -> Result<(), String> {
    validate_skin(bytes).map_err(|e| e.to_string())?;
    let dst = game_dir.join("skin.png");
    backup_skin(game_dir).map_err(|e| format!("Sauvegarde de l'ancienne skin impossible : {e}"))?;
    write_atomic(&dst, bytes).map_err(|e| format!("Écriture de {} impossible : {e}", dst.display()))
}

/// Retire `skin.png` (le jeu reprend sa skin par défaut) en la gardant en `skin-precedente.png`.
pub fn backup_skin(game_dir: &Path) -> std::io::Result<bool> {
    let cur = game_dir.join("skin.png");
    if !cur.is_file() {
        return Ok(false);
    }
    std::fs::copy(&cur, game_dir.join("skin-precedente.png"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ferrocube-launcher-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn usernames() {
        assert!(validate_username("Tomy_42").is_ok());
        assert!(validate_username("abc").is_ok());
        assert!(validate_username("A234567890123456").is_ok());
        assert!(validate_username("ab").is_err());
        assert!(validate_username("A2345678901234567").is_err());
        assert!(validate_username("Tomé").is_err());
        assert!(validate_username("a b c").is_err());
        assert!(validate_username("x-y-z").is_err());
        assert!(validate_username("").is_err());
    }

    #[test]
    fn skins() {
        assert!(validate_skin(&png(64, 64)).is_ok());
        assert_eq!(validate_skin(&png(64, 32)).unwrap_err(), SkinError::BadSize(64, 32));
        assert_eq!(validate_skin(&png(128, 128)).unwrap_err(), SkinError::BadSize(128, 128));
        assert_eq!(validate_skin(b"GIF89a.................."), Err(SkinError::NotPng));
        assert!(matches!(validate_skin(&vec![0u8; 40_000]), Err(SkinError::TooLarge(_))));
        // En-tête PNG 64x64 correct mais données tronquées.
        let mut broken = png(64, 64);
        broken.truncate(40);
        assert_eq!(validate_skin(&broken).unwrap_err(), SkinError::Corrupt);
    }

    #[test]
    fn skin_install_keeps_backup() {
        let d = tmp_dir("skin");
        assert!(install_skin(&d, &png(32, 32)).is_err());
        assert!(!d.join("skin.png").exists());
        let a = png(64, 64);
        install_skin(&d, &a).unwrap();
        assert_eq!(std::fs::read(d.join("skin.png")).unwrap(), a);
        install_skin(&d, &a).unwrap();
        assert_eq!(std::fs::read(d.join("skin-precedente.png")).unwrap(), a);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn servers_json_same_format_as_game() {
        let d = tmp_dir("servers");
        let p = d.join("servers.json");
        assert!(load_servers(&p).is_empty());
        // Fichier tel qu'écrit par le jeu (serde_json::to_string_pretty de Vec<ServerEntry>).
        std::fs::write(&p, "[\n  {\n    \"name\": \"Serveur Ferrocube\",\n    \"address\": \"localhost:25575\"\n  }\n]").unwrap();
        let list = load_servers(&p);
        assert_eq!(list, vec![ServerEntry { name: "Serveur Ferrocube".into(), address: "localhost:25575".into() }]);
        let mut list2 = list.clone();
        list2.push(ServerEntry { name: "B".into(), address: "10.0.0.2".into() });
        save_servers(&p, &list2).unwrap();
        assert_eq!(load_servers(&p), list2);
        std::fs::write(&p, "pas du json").unwrap();
        assert!(load_servers(&p).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn addresses() {
        assert_eq!(split_host_port("localhost"), Some(("localhost".into(), DEFAULT_PORT)));
        assert_eq!(split_host_port("play.example.org:25565"), Some(("play.example.org".into(), 25565)));
        assert_eq!(split_host_port("[::1]:4000"), Some(("::1".into(), 4000)));
        assert_eq!(split_host_port("::1"), Some(("::1".into(), DEFAULT_PORT)));
        assert_eq!(split_host_port("host:0"), None);
        assert_eq!(split_host_port("host:99999"), None);
        assert_eq!(split_host_port(":25575"), None);
        assert_eq!(split_host_port("a b"), None);
        assert!(validate_server("", "localhost").is_err());
        assert!(validate_server("Maison", "").is_err());
        assert_eq!(validate_server(" Maison ", " 192.168.1.10:25575 ").unwrap().address, "192.168.1.10:25575");
    }

    #[test]
    fn config_roundtrip_and_options_username() {
        let d = tmp_dir("cfg");
        let p = d.join("launcher.json");
        assert_eq!(Config::load(&p), Config::default());
        let c = Config { username: "Tomy".into(), extra_args: "--width 1280".into(), minimize_on_launch: true, ..Default::default() };
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p), c);
        std::fs::write(d.join("options.json"), r#"{"username":"Bob_7","fov":70}"#).unwrap();
        assert_eq!(username_from_options(&d).as_deref(), Some("Bob_7"));
        std::fs::write(d.join("options.json"), r#"{"username":"é"}"#).unwrap();
        assert_eq!(username_from_options(&d), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
