//! Décorations (features) : arbres, minerais, végétation, lacs, Nether, End.
//!
//! API publique pour le gameplay (pousses d'arbres, champignons) :
//! `place_tree(world, pos, kind, rng, from_sapling)` et `place_huge_mushroom(world, pos, red, rng)`
//! sur tout monde implémentant [`TreeWorld`].
pub mod end;
pub mod lake;
pub mod nether;
pub mod ore;
pub mod overworld;
pub mod tree;
pub mod vegetation;

pub use tree::{place_huge_mushroom, place_tree, TreeKind};

use crate::blocks::{blocks_motion, is_air, is_fluid, is_leaves};
use rustc_hash::FxHashMap;
use voxel_core::{BlockPos, BlockStateId, ChunkPos};

/// Accès en lecture/écriture aux blocs pour les décorations (génération ou pousse en jeu).
pub trait TreeWorld {
    /// État du bloc (air hors du monde ou si inconnu).
    fn get_block(&self, pos: BlockPos) -> BlockStateId;
    /// Écrit un bloc (ignoré hors des zones modifiables).
    fn set_block(&mut self, pos: BlockPos, state: BlockStateId);
    /// y maximal pouvant contenir un bloc non-air dans la colonne (optimisation des heightmaps).
    fn top_hint(&self, _x: i32, _z: i32) -> i32 {
        255
    }
}

/// Types de heightmaps vanilla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heightmap {
    WorldSurface,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

impl Heightmap {
    #[inline]
    pub fn test(self, s: BlockStateId) -> bool {
        match self {
            Heightmap::WorldSurface => !is_air(s),
            Heightmap::OceanFloor => blocks_motion(s),
            Heightmap::MotionBlocking => blocks_motion(s) || is_fluid(s),
            Heightmap::MotionBlockingNoLeaves => (blocks_motion(s) || is_fluid(s)) && !is_leaves(s),
        }
    }
}

/// Première hauteur libre (y du plus haut bloc satisfaisant + 1 ; 0 si aucun).
pub fn height(w: &(impl TreeWorld + ?Sized), kind: Heightmap, x: i32, z: i32) -> i32 {
    let mut y = w.top_hint(x, z).min(255);
    while y >= 0 {
        if kind.test(w.get_block(BlockPos::new(x, y, z))) {
            return y + 1;
        }
        y -= 1;
    }
    0
}

/// Chunk de terrain (avant décorations) et métadonnées utiles aux features.
pub struct Terrain {
    pub chunk: voxel_core::Chunk,
    /// y du plus haut bloc non-air par colonne (index z*16+x), -1 si vide.
    pub top: [i16; 256],
    /// Biomes bruit (quart) sur [cx*4-1, cx*4+5) x [cz*4-1, cz*4+5) (row-major z, x).
    pub biome_grid: [i32; 36],
}

impl Terrain {
    pub fn compute_top(&mut self) {
        for lz in 0..16 {
            for lx in 0..16 {
                let mut y = 255;
                while y >= 0 && is_air(self.chunk.get(lx, y, lz)) {
                    y -= 1;
                }
                self.top[lz * 16 + lx] = y as i16;
            }
        }
    }
    /// Biome (zoom flou vanilla, colonnes) d'un bloc du chunk, depuis la grille locale.
    pub fn block_biome(&self, zoom_seed: i64, x: i32, z: i32) -> i32 {
        let fallback = self.biome_grid[14];
        crate::terrain::fuzzy_biome(zoom_seed, x, 0, z, &|qx, _, qz| self.noise_biome(qx, qz).unwrap_or(fallback))
    }
    /// Biome bruit de la cellule quart (qx, qz) si elle est dans la grille.
    pub fn noise_biome(&self, qx: i32, qz: i32) -> Option<i32> {
        let p = self.chunk.pos;
        let ix = qx - (p.x * 4 - 1);
        let iz = qz - (p.z * 4 - 1);
        if (0..6).contains(&ix) && (0..6).contains(&iz) {
            Some(self.biome_grid[(iz * 6 + ix) as usize])
        } else {
            None
        }
    }
}

/// Région de décoration d'un chunk D : terrain des 3x3 chunks autour de D + écritures de D.
/// Les décisions de D ne dépendent que du terrain (pur) et de ses propres écritures : le
/// résultat est donc identique quel que soit le chunk en cours de génération.
pub struct GenRegion<'a> {
    pub center: ChunkPos,
    pub terrain: [&'a Terrain; 9],
    /// Écritures par section (9 chunks x 16 sections), `NONE` = pas d'écriture.
    overlay: Vec<Option<Box<[u16; 4096]>>>,
    col_top: Box<[i16; 2304]>,
    pub zoom_seed: i64,
    /// Entités de bloc créées par les décorations (coffres, générateurs), en coordonnées monde.
    pub block_entities: Vec<(BlockPos, voxel_core::BlockEntity)>,
}

const NONE: u16 = u16::MAX;

impl<'a> GenRegion<'a> {
    pub fn new(center: ChunkPos, terrain: [&'a Terrain; 9], zoom_seed: i64) -> Self {
        Self { center, terrain, overlay: vec![None; 144], col_top: Box::new([-1; 2304]), zoom_seed, block_entities: Vec::new() }
    }
    #[inline]
    fn index(&self, x: i32, z: i32) -> Option<usize> {
        let dx = x.div_euclid(16) - self.center.x + 1;
        let dz = z.div_euclid(16) - self.center.z + 1;
        if (0..3).contains(&dx) && (0..3).contains(&dz) {
            Some((dz * 3 + dx) as usize)
        } else {
            None
        }
    }
    /// Bloc du terrain d'origine (sans les écritures).
    pub fn terrain_block(&self, p: BlockPos) -> BlockStateId {
        match self.index(p.x, p.z) {
            Some(i) => self.terrain[i].chunk.get_at(p),
            None => 0,
        }
    }
    /// Biome du bloc (zoom flou vanilla, biomes en colonnes).
    pub fn biome_at(&self, x: i32, z: i32) -> i32 {
        let center = self.terrain[4];
        crate::terrain::fuzzy_biome(self.zoom_seed, x, 0, z, &|qx, _, qz| {
            let cx = (qx * 4).div_euclid(16) - self.center.x + 1;
            let cz = (qz * 4).div_euclid(16) - self.center.z + 1;
            let t = if (0..3).contains(&cx) && (0..3).contains(&cz) { self.terrain[(cz * 3 + cx) as usize] } else { center };
            t.noise_biome(qx, qz).or_else(|| center.noise_biome(qx, qz)).unwrap_or(center.biome_grid[14])
        })
    }
    /// Écritures groupées par chunk cible (index local y<<8|z<<4|x).
    pub fn into_writes(self) -> FxHashMap<ChunkPos, Vec<(u32, BlockStateId)>> {
        let mut out: FxHashMap<ChunkPos, Vec<(u32, BlockStateId)>> = FxHashMap::default();
        for (i, sec) in self.overlay.iter().enumerate() {
            let Some(sec) = sec else { continue };
            let (ci, sy) = (i / 16, (i % 16) as u32);
            let cp = self.center.offset(ci as i32 % 3 - 1, ci as i32 / 3 - 1);
            let v = out.entry(cp).or_default();
            for (j, &st) in sec.iter().enumerate() {
                if st != NONE {
                    // j = y<<8 | z<<4 | x (index de section) ; index colonne = (sy*16 + y)<<8 | z<<4 | x.
                    v.push(((sy << 12) | j as u32, st));
                }
            }
        }
        out.retain(|_, v| !v.is_empty());
        out
    }
    /// Nombre de blocs écrits (diagnostic).
    pub fn write_count(&self) -> usize {
        self.overlay.iter().flatten().map(|s| s.iter().filter(|&&v| v != NONE).count()).sum()
    }
}

impl TreeWorld for GenRegion<'_> {
    #[inline]
    fn get_block(&self, p: BlockPos) -> BlockStateId {
        if !(0..256).contains(&p.y) {
            return 0;
        }
        let Some(ci) = self.index(p.x, p.z) else { return 0 };
        let (lx, lz) = (p.x.rem_euclid(16) as usize, p.z.rem_euclid(16) as usize);
        if let Some(sec) = &self.overlay[ci * 16 + (p.y >> 4) as usize] {
            let v = sec[((p.y as usize & 15) << 8) | (lz << 4) | lx];
            if v != NONE {
                return v;
            }
        }
        self.terrain[ci].chunk.get(lx, p.y, lz)
    }
    fn set_block(&mut self, p: BlockPos, s: BlockStateId) {
        if !(0..256).contains(&p.y) {
            return;
        }
        let Some(ci) = self.index(p.x, p.z) else { return };
        let (lx, lz) = (p.x.rem_euclid(16) as usize, p.z.rem_euclid(16) as usize);
        let sec = self.overlay[ci * 16 + (p.y >> 4) as usize].get_or_insert_with(|| Box::new([NONE; 4096]));
        sec[((p.y as usize & 15) << 8) | (lz << 4) | lx] = s;
        let e = &mut self.col_top[ci * 256 + lz * 16 + lx];
        if p.y as i16 > *e {
            *e = p.y as i16;
        }
    }
    fn top_hint(&self, x: i32, z: i32) -> i32 {
        match self.index(x, z) {
            Some(i) => {
                let c = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
                (self.terrain[i].top[c] as i32).max(self.col_top[i * 256 + c] as i32)
            }
            None => -1,
        }
    }
}

/// Monde de test minimal (HashMap) implémentant `TreeWorld`.
#[derive(Default)]
pub struct MapWorld(pub FxHashMap<BlockPos, BlockStateId>);

impl TreeWorld for MapWorld {
    fn get_block(&self, p: BlockPos) -> BlockStateId {
        self.0.get(&p).copied().unwrap_or(0)
    }
    fn set_block(&mut self, p: BlockPos, s: BlockStateId) {
        self.0.insert(p, s);
    }
}
