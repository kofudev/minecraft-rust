//! Pack original de secours, généré procéduralement (aucun fichier Mojang).
//! IMPLÉMENTATION PROVISOIRE : à remplacer par le générateur complet.
use crate::atlas::{AtlasSprite, TextureAtlas};
use crate::RawPack;
use image::{Rgba, RgbaImage};
use rustc_hash::FxHashMap;

/// Complète `pack` avec toutes les ressources manquantes.
pub fn fill_missing(pack: &mut RawPack) {
    pack.textures.entry("misc/missing".into()).or_insert_with(missing_texture);
    for name in ["gui/widgets", "gui/icons", "font/ascii"] {
        pack.textures.entry(name.into()).or_insert_with(|| RgbaImage::from_pixel(256, 256, Rgba([128, 128, 128, 255])));
    }
}

pub fn missing_texture() -> RgbaImage {
    RgbaImage::from_fn(16, 16, |x, y| if (x < 8) ^ (y < 8) { Rgba([248, 0, 248, 255]) } else { Rgba([0, 0, 0, 255]) })
}

/// Atlas minimal : uniquement la texture manquante.
pub fn build_atlas_minimal(_pack: &RawPack) -> TextureAtlas {
    let image = missing_texture();
    let missing = AtlasSprite { x: 0, y: 0, w: 16, h: 16, u0: 0.0, v0: 0.0, u1: 1.0, v1: 1.0, animation: None };
    TextureAtlas { width: 16, height: 16, image, sprites: FxHashMap::default(), missing }
}

/// CONTRAT (assets-agent) : garantit que `pack.textures` contient chaque nom de `names`
/// (génère une texture originale pour chaque nom manquant, jamais de panique).
pub fn ensure_textures(pack: &mut RawPack, names: &[String]) {
    for n in names {
        pack.textures.entry(n.clone()).or_insert_with(missing_texture);
    }
}
