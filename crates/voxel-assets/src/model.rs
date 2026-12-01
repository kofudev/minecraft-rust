//! Modèles de blocs/items cuits : quads prêts pour le mesher du client.
use crate::atlas::{AtlasSprite, TextureAtlas};
use crate::RawPack;
use std::sync::Arc;
use voxel_core::{registry, Aabb, BlockPos, BlockStateId, Direction, ItemId};

/// Couche de rendu (équivalent RenderType vanilla).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderLayer {
    Solid,
    /// Alpha test avec mipmaps (herbe, feuilles en mode fancy).
    CutoutMipped,
    /// Alpha test sans mipmaps (fleurs, torches, vitres...).
    Cutout,
    /// Mélange alpha, trié (eau, verre teinté, glace, slime).
    Translucent,
}

/// Décalage aléatoire de position (fleurs, herbes, bambou) — OffsetType vanilla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffsetType {
    None,
    XZ,
    XYZ,
}

/// Quad d'un modèle de bloc, coordonnées locales au bloc (0..1, peut dépasser).
#[derive(Clone, Debug, PartialEq)]
pub struct BakedQuad {
    /// Sommets dans l'ordre anti-horaire vu de l'extérieur (normale = `face`).
    pub pos: [[f32; 3]; 4],
    /// UV atlas normalisées par sommet.
    pub uv: [[f32; 2]; 4],
    /// Direction de la face (éclairage directionnel, AO).
    pub face: Direction,
    /// Face masquée si le voisin dans cette direction est opaque (cullface vanilla).
    pub cull: Option<Direction>,
    /// -1 : pas de teinte ; 0 : teinte biome/bloc (herbe, feuilles, eau, redstone...).
    pub tint: i8,
    /// Ombrage directionnel vanilla (haut 1.0, bas 0.5, N/S 0.8, E/O 0.6).
    pub shade: bool,
}

#[derive(Clone, Debug)]
pub struct BakedModel {
    pub quads: Vec<BakedQuad>,
    /// Occlusion ambiante (ambientocclusion des modèles vanilla).
    pub ao: bool,
    pub layer: RenderLayer,
    /// Sprite utilisé pour les particules de casse.
    pub particle: AtlasSprite,
    pub offset: OffsetType,
}

impl BakedModel {
    pub fn empty(particle: AtlasSprite) -> Self {
        Self { quads: Vec::new(), ao: true, layer: RenderLayer::Solid, particle, offset: OffsetType::None }
    }
}

/// Modèles par état de bloc (palette globale vanilla).
pub struct BlockModels {
    /// Variantes pondérées par état ; choix par hash de position (comme vanilla).
    pub per_state: Vec<Vec<(u32, Arc<BakedModel>)>>,
    /// Boîtes de sélection/contour locales par état (raycast client, contour noir).
    pub outlines: Vec<Vec<Aabb>>,
    /// L'état est rendu par le moteur de fluides (eau/lave) plutôt que par quads.
    pub fluid: Vec<bool>,
}

impl BlockModels {
    /// Modèle de l'état pour une position (choix de variante déterministe).
    pub fn get(&self, state: BlockStateId, pos: BlockPos) -> &BakedModel {
        let vars = &self.per_state[(state as usize).min(self.per_state.len() - 1)];
        if vars.len() == 1 {
            return &vars[0].1;
        }
        let total: u32 = vars.iter().map(|v| v.0).sum::<u32>().max(1);
        // Même source d'aléa que le choix de variante vanilla (position -> long).
        let mut r = (pos.hash_seed().unsigned_abs() % total as u64) as u32;
        for (w, m) in vars {
            if r < *w {
                return m;
            }
            r -= w;
        }
        &vars[0].1
    }
    pub fn outline(&self, state: BlockStateId) -> &[Aabb] {
        self.outlines.get(state as usize).map(|v| v.as_slice()).unwrap_or(&[])
    }
    pub fn is_fluid(&self, state: BlockStateId) -> bool {
        self.fluid.get(state as usize).copied().unwrap_or(false)
    }
}

/// Rendu d'un item en main / en inventaire.
#[derive(Clone, Debug)]
pub enum ItemModel {
    /// Item « généré » : calques de sprites (layer0, layer1...) avec teinte éventuelle.
    Flat { layers: Vec<(AtlasSprite, i8)> },
    /// Rendu 3D du modèle d'un état de bloc (icône isométrique en GUI).
    Block { state: BlockStateId },
    /// Rendu spécial (coffre, bouclier, trident...) : rendu par le client, sprite de secours.
    Special { fallback: AtlasSprite },
}

pub struct ItemModels {
    pub per_item: Vec<ItemModel>,
}

impl ItemModels {
    pub fn get(&self, item: ItemId) -> &ItemModel {
        &self.per_item[(item as usize).min(self.per_item.len() - 1)]
    }
}

/// Construit l'atlas puis cuit tous les modèles. Implémentation : voir `model_builtin`
/// (formes intégrées) et le chargeur JSON (pack importé).
pub fn bake_all(pack: &mut RawPack) -> (TextureAtlas, BlockModels, ItemModels) {
    let atlas = crate::fallback::build_atlas_minimal(pack);
    let reg = registry();
    let stone = atlas.sprite("block/stone").clone();
    let mut per_state = Vec::with_capacity(reg.state_count());
    let mut outlines = Vec::with_capacity(reg.state_count());
    let mut fluid = Vec::with_capacity(reg.state_count());
    for s in 0..reg.state_count() as BlockStateId {
        let b = reg.block_of(s);
        let quads = if reg.is_air(s) { Vec::new() } else { cube_quads(&atlas, &format!("block/{}", b.name)) };
        per_state.push(vec![(
            1,
            Arc::new(BakedModel { quads, ao: true, layer: RenderLayer::Solid, particle: stone.clone(), offset: OffsetType::None }),
        )]);
        outlines.push(if reg.is_air(s) { Vec::new() } else { vec![Aabb::UNIT] });
        fluid.push(b.name == "water" || b.name == "lava");
    }
    let per_item = reg
        .items
        .iter()
        .map(|i| match i.as_ref().and_then(|d| reg.item_to_block(d.id)) {
            Some(b) => ItemModel::Block { state: reg.block(b).default_state },
            None => ItemModel::Flat { layers: vec![(atlas.missing.clone(), -1)] },
        })
        .collect();
    (atlas, BlockModels { per_state, outlines, fluid }, ItemModels { per_item })
}

/// Cube complet utilisant la même texture sur les 6 faces.
pub fn cube_quads(atlas: &TextureAtlas, tex: &str) -> Vec<BakedQuad> {
    let sp = atlas.sprite(tex);
    Direction::ALL
        .iter()
        .map(|&d| {
            let pos = face_vertices(d, [0.0; 3], [1.0; 3]);
            BakedQuad {
                pos,
                uv: [sp.uv(0.0, 0.0), sp.uv(0.0, 16.0), sp.uv(16.0, 16.0), sp.uv(16.0, 0.0)],
                face: d,
                cull: Some(d),
                tint: -1,
                shade: true,
            }
        })
        .collect()
}

/// Sommets d'une face d'une boîte [from, to] (0..1), ordre : haut-gauche, bas-gauche,
/// bas-droite, haut-droite vus de l'extérieur (convention des UV vanilla).
pub fn face_vertices(d: Direction, f: [f32; 3], t: [f32; 3]) -> [[f32; 3]; 4] {
    match d {
        Direction::Down => [[f[0], f[1], t[2]], [f[0], f[1], f[2]], [t[0], f[1], f[2]], [t[0], f[1], t[2]]],
        Direction::Up => [[f[0], t[1], f[2]], [f[0], t[1], t[2]], [t[0], t[1], t[2]], [t[0], t[1], f[2]]],
        Direction::North => [[t[0], t[1], f[2]], [t[0], f[1], f[2]], [f[0], f[1], f[2]], [f[0], t[1], f[2]]],
        Direction::South => [[f[0], t[1], t[2]], [f[0], f[1], t[2]], [t[0], f[1], t[2]], [t[0], t[1], t[2]]],
        Direction::West => [[f[0], t[1], f[2]], [f[0], f[1], f[2]], [f[0], f[1], t[2]], [f[0], t[1], t[2]]],
        Direction::East => [[t[0], t[1], t[2]], [t[0], f[1], t[2]], [t[0], f[1], f[2]], [t[0], t[1], f[2]]],
    }
}
