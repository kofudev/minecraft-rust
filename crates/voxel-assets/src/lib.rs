//! voxel-assets : catalogue de ressources du client.
//!
//! CONTRAT (consommé par voxel-client) — les types publics de ce fichier, `atlas.rs` et
//! `model.rs` sont stables ; l'implémentation évolue derrière.
//!
//! Principe de fidélité : toutes les ressources suivent la **disposition d'un resource pack
//! vanilla 1.16.5** (mêmes noms `block/stone`, `item/stick`, `gui/widgets`, mêmes tailles
//! et mêmes coordonnées UV dans les feuilles GUI/entités). Le pack de secours original
//! (généré procéduralement, aucun fichier Mojang) respecte ces dispositions ; un pack
//! importé localement depuis un JAR 1.16.5 légitime les remplace sans changer le code.

pub mod atlas;
pub mod community;
pub mod fallback;
pub mod font;
pub mod import;
pub mod model;
pub mod model_bake;
pub mod model_builtin;
pub mod model_def;
pub mod model_item;
pub mod model_shape;
mod model_tests;
pub mod render_layer;
pub mod sound;
pub mod texgen;

pub use atlas::{AtlasSprite, SpriteAnimation, TextureAtlas};
pub use font::FontMetrics;
pub use model::{BakedModel, BakedQuad, BlockModels, ItemModel, ItemModels, OffsetType, RenderLayer};
pub use sound::{SoundLibrary, SoundVariant};

use image::RgbaImage;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};

/// Origine des ressources chargées.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetSource {
    /// Pack original généré (par défaut, redistribuable).
    Fallback,
    /// Ressources extraites localement d'une installation 1.16.5 (jamais redistribuées).
    Imported { root: PathBuf },
}

/// Options de chargement.
#[derive(Clone, Debug, Default)]
pub struct LoadOptions {
    /// Dossier d'un pack importé (contenant `assets/minecraft/...`). None = secours.
    pub imported_root: Option<PathBuf>,
}

/// Toutes les ressources nécessaires au client.
pub struct Assets {
    pub source: AssetSource,
    /// Atlas blocs + items (comme `textures/atlas/blocks.png` vanilla).
    pub atlas: TextureAtlas,
    /// Textures hors atlas, par nom vanilla sans extension : "gui/widgets", "gui/icons",
    /// "gui/container/inventory", "font/ascii", "environment/sun", "entity/pig/pig", "misc/...".
    pub textures: FxHashMap<String, RgbaImage>,
    pub block_models: BlockModels,
    pub item_models: ItemModels,
    pub font: FontMetrics,
    pub sounds: SoundLibrary,
    /// Traductions du pack importé (`lang/fr_fr.json`), clé vanilla -> texte. Vide avec le pack de secours.
    pub lang: FxHashMap<String, String>,
    /// Raison pour laquelle le pack importé demandé a été ignoré (None s'il est chargé ou absent).
    pub import_error: Option<String>,
}

impl Assets {
    /// Charge le pack importé s'il est valide, sinon le pack original de secours.
    /// Ne panique jamais : toute ressource manquante est remplacée (journalisé).
    pub fn load(opts: &LoadOptions) -> Assets {
        let mut import_error = None;
        let imported = opts.imported_root.as_deref().and_then(|root| match import::load_pack(root) {
            Ok(p) => Some((root.to_path_buf(), p)),
            Err(e) => {
                log::warn!("pack importé ignoré ({}) : {e}", root.display());
                import_error = Some(e.to_string());
                None
            }
        });
        let (source, mut pack) = match imported {
            Some((root, p)) => (AssetSource::Imported { root }, p),
            None => (AssetSource::Fallback, RawPack::default()),
        };
        // Complète tout ce qui manque avec le pack original.
        fallback::fill_missing(&mut pack);
        let (atlas, block_models, item_models) = model::bake_all(&mut pack);
        let font = font::FontMetrics::from_image(pack.textures.get("font/ascii"));
        let sounds = std::mem::take(&mut pack.sounds);
        let lang = std::mem::take(&mut pack.lang);
        Assets { source, atlas, textures: pack.textures, block_models, item_models, font, sounds, lang, import_error }
    }

    /// Nom traduit d'un objet ou bloc (`item.minecraft.x` puis `block.minecraft.x`), None sans traduction.
    pub fn translated_name(&self, name: &str) -> Option<&str> {
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        self.lang.get(&format!("item.minecraft.{n}")).or_else(|| self.lang.get(&format!("block.minecraft.{n}"))).map(String::as_str)
    }

    /// Texture hors atlas ; une texture « manquante » (damier) si absente.
    pub fn texture(&self, name: &str) -> &RgbaImage {
        self.textures.get(name).unwrap_or_else(|| self.textures.get("misc/missing").expect("texture de secours"))
    }
}

/// Pack brut avant cuisson : images par nom, JSON de modèles/blockstates éventuels, sons.
#[derive(Default)]
pub struct RawPack {
    /// Toutes les textures par nom vanilla sans extension ("block/stone", "gui/widgets"...).
    pub textures: FxHashMap<String, RgbaImage>,
    /// Métadonnées d'animation `.png.mcmeta` (JSON brut) par nom de texture.
    pub mcmeta: FxHashMap<String, String>,
    /// JSON `blockstates/<bloc>.json` (pack importé uniquement).
    pub blockstates: FxHashMap<String, String>,
    /// JSON `models/<chemin>.json` par nom ("block/cube_all", "item/stick").
    pub models: FxHashMap<String, String>,
    pub sounds: SoundLibrary,
    /// Langue du pack importé (`lang/fr_fr.json`), vide sinon.
    pub lang: FxHashMap<String, String>,
}

/// Répertoire conventionnel de l'import local (exclu de Git).
pub fn default_import_dir(project_root: &Path) -> PathBuf {
    project_root.join(".local-assets").join("1.16.5")
}
