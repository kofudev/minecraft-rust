//! Pack original de secours, généré procéduralement (aucun fichier Mojang).
//!
//! Chaque texture absente est dessinée par [`crate::texgen`] selon son nom vanilla :
//! `block/*`, `item/*` (atlas), `gui/*`, `font/ascii`, `environment/*`, `misc/*`,
//! `particle/*`, `entity/*` (hors atlas). Les sons manquants sont synthétisés.
use crate::atlas::{AtlasSprite, TextureAtlas};
use crate::texgen::{self, Tex};
use crate::RawPack;
use image::{Rgba, RgbaImage};
use rustc_hash::FxHashMap;

/// Complète `pack` avec toutes les ressources hors atlas manquantes (GUI, police,
/// environnement, particules, entités, `misc/missing`), les textures d'atlas
/// supplémentaires ([`extra_atlas_textures`]) et les sons manquants.
pub fn fill_missing(pack: &mut RawPack) {
    pack.textures.entry("misc/missing".into()).or_insert_with(missing_texture);
    let mut names = offatlas_textures();
    names.extend(extra_atlas_textures());
    ensure_textures(pack, &names);
    crate::sound::fill_missing(&mut pack.sounds);
}

/// Garantit que `pack.textures` contient chaque nom de `names` (préfixe `minecraft:`
/// toléré) : génère une texture originale pour chaque nom manquant, avec son `.mcmeta`
/// d'animation le cas échéant. Ne panique jamais, ne remplace rien d'existant.
pub fn ensure_textures(pack: &mut RawPack, names: &[String]) {
    for n in names {
        let n = n.strip_prefix("minecraft:").unwrap_or(n);
        if pack.textures.contains_key(n) {
            continue;
        }
        let t = generate(n);
        if let Some(m) = t.mcmeta {
            pack.mcmeta.entry(n.to_string()).or_insert(m);
        }
        pack.textures.insert(n.to_string(), t.img);
    }
}

/// Dessine la texture originale correspondant au nom vanilla `name` (sans extension).
pub fn generate(name: &str) -> Tex {
    let (kind, rest) = name.split_once('/').unwrap_or(("", name));
    match kind {
        "block" => texgen::blocks::generate(rest),
        "item" => texgen::items::generate(rest),
        "gui" => texgen::gui::generate(rest).map(Tex::still).unwrap_or_else(|| Tex::still(missing_texture())),
        "font" => Tex::still(texgen::glyphs::ascii_sheet()),
        "entity" => Tex::still(texgen::entity::generate(rest)),
        "environment" | "misc" | "particle" | "mob_effect" | "painting" => {
            texgen::env::generate(kind, rest).map(Tex::still).unwrap_or_else(|| Tex::still(missing_texture()))
        }
        // Nom sans dossier : traité comme un bloc (pack mal formé, modèle approximatif).
        _ => texgen::blocks::generate(rest),
    }
}

/// Textures à inclure dans l'atlas blocs/items même si aucun modèle ne les référence :
/// étapes de casse (`block/destroy_stage_0..9`, atlas blocs depuis 1.15), fluides et feu
/// (rendus par code), emplacements d'armure vides de l'inventaire.
pub fn extra_atlas_textures() -> Vec<String> {
    let mut v: Vec<String> = (0..10).map(|i| format!("block/destroy_stage_{i}")).collect();
    for n in ["water_still", "water_flow", "water_overlay", "lava_still", "lava_flow", "fire_0", "fire_1", "soul_fire_0", "soul_fire_1"] {
        v.push(format!("block/{n}"));
    }
    for n in ["helmet", "chestplate", "leggings", "boots", "shield"] {
        v.push(format!("item/empty_armor_slot_{n}"));
    }
    // Variantes de l'arc / arbalète tendus (overrides vanilla) rendues en main.
    for i in 0..3 {
        v.push(format!("item/bow_pulling_{i}"));
        v.push(format!("item/crossbow_pulling_{i}"));
    }
    v.push("item/crossbow_arrow".to_string());
    v
}

/// Toutes les textures hors atlas produites par le pack original.
pub fn offatlas_textures() -> Vec<String> {
    let mut v = vec!["font/ascii".to_string(), "misc/missing".to_string()];
    v.extend(texgen::gui::NAMES.iter().map(|n| format!("gui/{n}")));
    v.extend(texgen::env::names());
    v.extend(texgen::entity::NAMES.iter().map(|n| format!("entity/{n}")));
    v
}

pub fn missing_texture() -> RgbaImage {
    RgbaImage::from_fn(16, 16, |x, y| if (x < 8) ^ (y < 8) { Rgba([248, 0, 248, 255]) } else { Rgba([0, 0, 0, 255]) })
}

/// Atlas minimal (ancien point d'entrée provisoire, conservé pour compatibilité) :
/// délègue à [`crate::atlas::build_atlas`] avec toutes les textures `block/` et `item/`
/// présentes dans le pack.
pub fn build_atlas_minimal(pack: &RawPack) -> TextureAtlas {
    let mut names: Vec<String> = pack.textures.keys().filter(|k| k.starts_with("block/") || k.starts_with("item/")).cloned().collect();
    names.sort();
    crate::atlas::build_atlas(pack, &names)
}

#[allow(dead_code)]
fn empty_atlas() -> TextureAtlas {
    let image = missing_texture();
    let missing = AtlasSprite { x: 0, y: 0, w: 16, h: 16, u0: 0.0, v0: 0.0, u1: 1.0, v1: 1.0, animation: None };
    TextureAtlas { width: 16, height: 16, image, sprites: FxHashMap::default(), missing }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_core::registry;

    fn magenta_pixels(img: &RgbaImage) -> usize {
        img.pixels().filter(|p| p[0] > 240 && p[1] < 10 && p[2] > 240 && p[3] > 0).count()
    }

    /// Tous les blocs du registry (+ variantes de faces courantes) et tous les items :
    /// 100 % générés, aucun damier magenta.
    #[test]
    fn ensure_textures_couvre_registry() {
        let reg = registry();
        let mut names = Vec::new();
        for b in &reg.blocks {
            names.push(format!("block/{}", b.name));
            for s in ["_top", "_side", "_bottom", "_front", "_end"] {
                names.push(format!("block/{}{s}", b.name));
            }
        }
        for i in reg.items.iter().flatten() {
            names.push(format!("minecraft:item/{}", i.name));
        }
        let mut pack = RawPack::default();
        ensure_textures(&mut pack, &names);
        ensure_textures(&mut pack, &extra_atlas_textures());
        for n in &names {
            let n = n.strip_prefix("minecraft:").unwrap_or(n);
            let img = pack.textures.get(n).unwrap_or_else(|| panic!("{n} absent"));
            assert_eq!(magenta_pixels(img), 0, "{n} contient du magenta");
        }
        let atlas = crate::atlas::build_atlas(&pack, &names);
        assert!(atlas.has("block/stone") && atlas.has("item/iron_pickaxe") && atlas.has("block/destroy_stage_9"));
        assert!(atlas.sprite("block/water_still").animation.is_some());
    }

    #[test]
    fn fill_missing_produit_les_feuilles_hors_atlas() {
        let mut pack = RawPack::default();
        fill_missing(&mut pack);
        for n in offatlas_textures() {
            assert!(pack.textures.contains_key(&n), "{n}");
        }
        for n in extra_atlas_textures() {
            assert!(pack.textures.contains_key(&n), "{n}");
        }
        assert!(!pack.sounds.variants("block.stone.break").is_empty());
    }

    #[test]
    fn ne_remplace_pas_l_existant() {
        let mut pack = RawPack::default();
        let mine = RgbaImage::from_pixel(32, 32, Rgba([1, 2, 3, 255]));
        pack.textures.insert("block/stone".into(), mine.clone());
        ensure_textures(&mut pack, &["block/stone".into()]);
        assert_eq!(pack.textures["block/stone"], mine);
    }
}
