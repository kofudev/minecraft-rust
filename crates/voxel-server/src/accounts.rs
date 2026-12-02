//! Comptes des joueurs du serveur dédié : pseudo + mot de passe (haché Argon2id), `accounts.json`.
//!
//! Il n'y a pas de service d'authentification central (pas de compte Mojang) : chaque serveur garde ses
//! propres comptes. Au premier passage, un pseudo inconnu **crée** son compte avec le mot de passe
//! envoyé ; ensuite le mot de passe doit correspondre. Le mot de passe circule en clair dans le `Hello`
//! (pas de chiffrement du transport) : réseau de confiance ou VPN uniquement.
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Longueur minimale / maximale d'un mot de passe (en caractères).
pub const MIN_PASSWORD: usize = 4;
pub const MAX_PASSWORD: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub enum AuthOutcome {
    /// Mot de passe non demandé par ce serveur.
    Open,
    /// Compte existant, mot de passe correct.
    LoggedIn,
    /// Nouveau compte créé avec ce mot de passe.
    Registered,
}

pub struct Accounts {
    /// Fichier `accounts.json` (absent : comptes en mémoire seulement, pour les tests).
    path: Option<PathBuf>,
    /// Mot de passe exigé à la connexion.
    pub required: bool,
    /// Pseudo en minuscules -> hachage PHC (`$argon2id$...`).
    map: Mutex<BTreeMap<String, String>>,
}

impl Accounts {
    /// Serveur sans comptes (solo, LAN, tests) : tout le monde entre sans mot de passe.
    pub fn open_access() -> Self {
        Accounts { path: None, required: false, map: Mutex::new(BTreeMap::new()) }
    }

    /// Charge `path` (créé à la première inscription). Un fichier illisible est signalé et ignoré.
    pub fn load(path: Option<PathBuf>, required: bool) -> Self {
        let mut map = BTreeMap::new();
        if let Some(p) = &path {
            match std::fs::read_to_string(p) {
                Ok(t) => match serde_json::from_str::<BTreeMap<String, String>>(&t) {
                    Ok(m) => map = m.into_iter().map(|(k, v)| (k.to_ascii_lowercase(), v)).collect(),
                    Err(e) => log::error!("{} illisible ({e}) : aucun compte chargé", p.display()),
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => log::error!("{} : {e}", p.display()),
            }
        }
        Accounts { path, required, map: Mutex::new(map) }
    }

    pub fn count(&self) -> usize {
        self.map.lock().map(|m| m.len()).unwrap_or(0)
    }

    fn save(&self, map: &BTreeMap<String, String>) {
        let Some(p) = &self.path else { return };
        match serde_json::to_vec_pretty(map) {
            Ok(data) => {
                if let Err(e) = crate::storage::write_atomic(p, &data) {
                    log::error!("écriture de {} : {e}", p.display());
                }
            }
            Err(e) => log::error!("comptes : {e}"),
        }
    }

    /// Vérifie (ou crée) le compte `name`. `Err` : raison lisible du refus.
    pub fn authenticate(&self, name: &str, password: &str) -> Result<AuthOutcome, String> {
        if !self.required {
            return Ok(AuthOutcome::Open);
        }
        let n = password.chars().count();
        if n == 0 {
            return Err("Ce serveur demande un mot de passe (choisissez-en un à la première connexion)".into());
        }
        if !(MIN_PASSWORD..=MAX_PASSWORD).contains(&n) {
            return Err(format!("Mot de passe de {MIN_PASSWORD} à {MAX_PASSWORD} caractères"));
        }
        let key = name.to_ascii_lowercase();
        let existing = self.map.lock().map_err(|_| "comptes indisponibles".to_string())?.get(&key).cloned();
        match existing {
            Some(hash) => {
                let ok =
                    PasswordHash::new(&hash).map(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok()).unwrap_or(false);
                if ok {
                    Ok(AuthOutcome::LoggedIn)
                } else {
                    Err("Mot de passe incorrect".into())
                }
            }
            None => {
                let salt = SaltString::generate(&mut OsRng);
                let hash = Argon2::default().hash_password(password.as_bytes(), &salt).map_err(|e| format!("hachage : {e}"))?.to_string();
                let mut map = self.map.lock().map_err(|_| "comptes indisponibles".to_string())?;
                // Deux inscriptions simultanées du même pseudo : la première gagne.
                if map.contains_key(&key) {
                    return Err("Compte en cours de création, réessayez".into());
                }
                map.insert(key, hash);
                self.save(&map);
                Ok(AuthOutcome::Registered)
            }
        }
    }

    /// Supprime le compte (commande console `account reset <pseudo>`) : le joueur choisira un
    /// nouveau mot de passe à sa prochaine connexion. Renvoie vrai si le compte existait.
    pub fn reset(&self, name: &str) -> bool {
        let Ok(mut map) = self.map.lock() else { return false };
        let removed = map.remove(&name.to_ascii_lowercase()).is_some();
        if removed {
            self.save(&map);
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_then_login_and_reject_wrong_password() {
        let dir = std::env::temp_dir().join(format!("fc-acc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("accounts.json");
        let a = Accounts::load(Some(p.clone()), true);
        assert!(a.authenticate("Kofu", "").is_err(), "mot de passe requis");
        assert!(a.authenticate("Kofu", "abc").is_err(), "trop court");
        assert_eq!(a.authenticate("Kofu", "secret1"), Ok(AuthOutcome::Registered));
        assert_eq!(a.authenticate("kofu", "secret1"), Ok(AuthOutcome::LoggedIn), "pseudo insensible à la casse");
        assert_eq!(a.authenticate("Kofu", "mauvais"), Err("Mot de passe incorrect".into()));
        // Rechargé depuis le disque : le hachage est conservé, jamais le mot de passe en clair.
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains("$argon2id$") && !raw.contains("secret1"), "{raw}");
        let b = Accounts::load(Some(p.clone()), true);
        assert_eq!(b.authenticate("KOFU", "secret1"), Ok(AuthOutcome::LoggedIn));
        assert!(b.reset("Kofu"));
        assert_eq!(b.authenticate("Kofu", "nouveau"), Ok(AuthOutcome::Registered));
        assert_eq!(Accounts::open_access().authenticate("x", ""), Ok(AuthOutcome::Open));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
