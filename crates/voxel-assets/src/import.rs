//! Import local d'un pack 1.16.5 extrait (dossier contenant `assets/minecraft`).
//! IMPLÉMENTATION PROVISOIRE.
use crate::RawPack;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("dossier introuvable ou invalide : {0}")]
    Missing(String),
}

pub fn load_pack(root: &Path) -> Result<RawPack, ImportError> {
    if !root.join("assets/minecraft").is_dir() {
        return Err(ImportError::Missing(root.display().to_string()));
    }
    Ok(RawPack::default())
}
