//! Configuration du serveur dédié (`server.properties`, `ops.json`).
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use voxel_core::{Difficulty, GameMode};

/// Paramètres de `server.properties` (sous-ensemble vanilla).
#[derive(Clone, Debug, PartialEq)]
pub struct DedicatedConfig {
    pub port: u16,
    /// Adresse d'écoute : boucle locale par défaut ; `0.0.0.0` pour le LAN (explicite).
    pub bind: IpAddr,
    pub seed: Option<i64>,
    pub gamemode: GameMode,
    pub difficulty: Difficulty,
    pub view_distance: u8,
    pub max_players: usize,
    pub motd: String,
    pub level_name: String,
    /// Mot de passe obligatoire (comptes `accounts.json` créés à la première connexion).
    pub require_password: bool,
}

impl Default for DedicatedConfig {
    fn default() -> Self {
        Self {
            port: voxel_net::DEFAULT_PORT,
            bind: IpAddr::V4(Ipv4Addr::LOCALHOST),
            seed: None,
            gamemode: GameMode::Survival,
            difficulty: Difficulty::Normal,
            view_distance: 10,
            max_players: 20,
            motd: "Un serveur Ferrocube".into(),
            level_name: "world".into(),
            require_password: true,
        }
    }
}

impl DedicatedConfig {
    pub fn addr(&self) -> SocketAddr {
        SocketAddr::new(self.bind, self.port)
    }

    pub fn to_properties(&self) -> String {
        format!(
            "# Configuration du serveur Ferrocube (format server.properties)\n\
             # bind=127.0.0.1 : accessible uniquement depuis cette machine ; bind=0.0.0.0 pour le réseau local.\n\
             # Aucune authentification : ne pas exposer sur Internet.\n\
             server-port={}\nbind={}\nlevel-seed={}\ngamemode={}\ndifficulty={}\nview-distance={}\nmax-players={}\nmotd={}\nlevel-name={}\nrequire-password={}\n",
            self.port,
            self.bind,
            self.seed.map(|s| s.to_string()).unwrap_or_default(),
            self.gamemode.name(),
            self.difficulty.name(),
            self.view_distance,
            self.max_players,
            self.motd,
            self.level_name,
            self.require_password
        )
    }

    /// Analyse un fichier `server.properties` ; les clés inconnues ou invalides sont signalées et ignorées.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut c = Self::default();
        let mut warn = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                warn.push(format!("ligne {} ignorée : {line}", n + 1));
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let ok = match k {
                "server-port" => v.parse().map(|p| c.port = p).is_ok(),
                "bind" | "server-ip" => {
                    if v.is_empty() {
                        true
                    } else {
                        v.parse().map(|a| c.bind = a).is_ok()
                    }
                }
                "level-seed" => {
                    c.seed = crate::storage::seed_from_text(v);
                    true
                }
                "gamemode" => GameMode::from_name(v).map(|g| c.gamemode = g).is_some(),
                "difficulty" => Difficulty::from_name(v).map(|d| c.difficulty = d).is_some(),
                "view-distance" => v.parse::<u8>().map(|d| c.view_distance = d.clamp(2, 32)).is_ok(),
                "max-players" => v.parse::<usize>().map(|m| c.max_players = m.clamp(1, 1000)).is_ok(),
                "motd" => {
                    c.motd = v.chars().take(59).collect();
                    true
                }
                "require-password" => v.parse().map(|b| c.require_password = b).is_ok(),
                "level-name" => {
                    let s = crate::storage::sanitize_folder_name(v);
                    c.level_name = s;
                    true
                }
                _ => {
                    warn.push(format!("clé inconnue ignorée : {k}"));
                    true
                }
            };
            if !ok {
                warn.push(format!("valeur invalide pour {k} : {v}"));
            }
        }
        (c, warn)
    }

    /// Charge `path`, ou le crée avec les valeurs par défaut s'il est absent.
    pub fn load_or_create(path: &Path) -> std::io::Result<(Self, Vec<String>)> {
        match fs::read_to_string(path) {
            Ok(t) => Ok(Self::parse(&t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let c = Self::default();
                fs::write(path, c.to_properties())?;
                Ok((c, vec![format!("{} créé avec les valeurs par défaut", path.display())]))
            }
            Err(e) => Err(e),
        }
    }
}

/// Lit `ops.json` (liste de noms, ou objets `{"name": ...}` comme vanilla).
pub fn read_ops(path: &Path) -> Vec<String> {
    let Ok(t) = fs::read_to_string(path) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else {
        log::error!("{} illisible : ignoré", path.display());
        return Vec::new();
    };
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| e.as_str().map(String::from).or_else(|| e.get("name").and_then(|n| n.as_str()).map(String::from)))
                .filter(|n| crate::storage::valid_username(n))
                .collect()
        })
        .unwrap_or_default()
}

pub fn write_ops(path: &Path, ops: &[String]) {
    let v: Vec<serde_json::Value> = ops.iter().map(|n| serde_json::json!({ "name": n, "level": 4 })).collect();
    if let Ok(data) = serde_json::to_vec_pretty(&v) {
        if let Err(e) = crate::storage::write_atomic(path, &data) {
            log::error!("écriture de {} : {e}", path.display());
        }
    }
}

/// Ajoute des opérateurs (liste « a,b c ») à `ops.json` sans retirer les existants.
/// Les noms invalides sont ignorés et renvoyés pour être signalés.
pub fn add_ops(path: &Path, list: &str) -> Vec<String> {
    let mut ops = read_ops(path);
    let mut invalid = Vec::new();
    for n in list.split([',', ' ', ';']).map(str::trim).filter(|n| !n.is_empty()) {
        if !crate::storage::valid_username(n) {
            invalid.push(n.to_string());
        } else if !ops.iter().any(|o| o.eq_ignore_ascii_case(n)) {
            ops.push(n.to_string());
        }
    }
    write_ops(path, &ops);
    invalid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_ops_merges_and_rejects_invalid() {
        let dir = std::env::temp_dir().join(format!("fc-ops-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let p = dir.join("ops.json");
        write_ops(&p, &["Alice".into()]);
        let bad = add_ops(&p, "Bob, alice ../x;Carol");
        assert_eq!(bad, vec!["../x".to_string()]);
        assert_eq!(read_ops(&p), vec!["Alice", "Bob", "Carol"]);
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn properties_roundtrip_and_defaults() {
        let c = DedicatedConfig::default();
        assert!(c.bind.is_loopback(), "boucle locale par défaut");
        let (back, warn) = DedicatedConfig::parse(&c.to_properties());
        assert!(warn.is_empty(), "{warn:?}");
        assert_eq!(back, c);
        let (c2, warn) = DedicatedConfig::parse("server-port=abc\nbind=0.0.0.0\nlevel-name=../../etc\ngamemode=creative\nfoo=bar\n");
        assert_eq!(c2.port, voxel_net::DEFAULT_PORT);
        assert!(!c2.bind.is_loopback());
        assert!(!c2.level_name.contains('/'));
        assert_eq!(c2.gamemode, GameMode::Creative);
        assert_eq!(warn.len(), 2);
    }
}
