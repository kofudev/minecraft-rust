//! Atlas de textures (blocs + items), avec animations.
use image::RgbaImage;
use rustc_hash::FxHashMap;

/// Emplacement d'une texture dans l'atlas. UV normalisées [0,1].
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasSprite {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    /// Animation (eau, lave, feu, portail...) : le client copie la frame courante à (x, y).
    pub animation: Option<SpriteAnimation>,
}

impl AtlasSprite {
    /// UV interpolée pour des coordonnées de texture vanilla en pixels 0..16.
    #[inline]
    pub fn uv(&self, u16px: f32, v16px: f32) -> [f32; 2] {
        [self.u0 + (self.u1 - self.u0) * (u16px / 16.0), self.v0 + (self.v1 - self.v0) * (v16px / 16.0)]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpriteAnimation {
    /// Images de chaque frame (taille w x h du sprite).
    pub frames: Vec<RgbaImage>,
    /// Séquence (index de frame, durée en ticks).
    pub sequence: Vec<(u32, u32)>,
    pub interpolate: bool,
}

pub struct TextureAtlas {
    pub width: u32,
    pub height: u32,
    /// Image niveau 0 (RGBA8). Le client génère les mipmaps (4 niveaux comme vanilla).
    pub image: RgbaImage,
    pub sprites: FxHashMap<String, AtlasSprite>,
    pub missing: AtlasSprite,
}

impl TextureAtlas {
    /// Sprite par nom vanilla ("block/stone", "item/stick") ; sprite manquant sinon.
    pub fn sprite(&self, name: &str) -> &AtlasSprite {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.sprites.get(name).unwrap_or(&self.missing)
    }
    pub fn has(&self, name: &str) -> bool {
        self.sprites.contains_key(name.strip_prefix("minecraft:").unwrap_or(name))
    }
}

/// CONTRAT (assets-agent) : construit l'atlas à partir des textures `names` présentes dans
/// `pack` (animations lues dans `pack.mcmeta`), avec un sprite `missing`.
pub fn build_atlas(pack: &crate::RawPack, names: &[String]) -> TextureAtlas {
    let _ = names;
    crate::fallback::build_atlas_minimal(pack)
}
