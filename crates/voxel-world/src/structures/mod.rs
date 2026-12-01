#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::manual_strip)]
//! Structures vanilla 1.16.5 générées par code (aucun template NBT).
//!
//! Principe (pur, indépendant de l'ordre des chunks) :
//! 1. Les positions de départ suivent `StructureFeature` : grille espacement/séparation/sel
//!    (`setLargeFeatureWithSalt`), probabilité par chunk (puits de mine), anneaux (strongholds).
//!    Le biome de validité est celui de la cellule bruit (cx*4+2, cz*4+2).
//! 2. Pour un départ valide, tout le plan de la structure (`Blueprint` : blocs + entités de bloc
//!    en coordonnées monde) est généré depuis la graine vanilla du chunk de départ, avec le terrain
//!    *pur* (avant décorations) comme seule dépendance. Les plans sont mis en cache.
//! 3. Pour chaque chunk généré, on recalcule les départs dans le rayon de la structure et on ne
//!    copie que les blocs tombant dans ce chunk (équivalent du découpage par `BoundingBox`).
//!
//! Les donjons (`monster_room`) sont une feature de décoration : voir [`dungeon`].
pub mod dungeon;
pub mod fortress;
pub mod loot;
pub mod mineshaft;
pub mod piece;
pub mod scattered;
pub mod stronghold;
#[cfg(test)]
mod tests;

use crate::biome::id::*;
use crate::gen::WorldGen;
use crate::rng::JavaRandom;
use piece::{Blueprint, Env};
use rustc_hash::FxHashMap;
use std::sync::{Arc, Mutex};
use voxel_core::{BlockStateId, Chunk, ChunkPos, Dimension};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Mineshaft,
    DesertPyramid,
    JungleTemple,
    SwampHut,
    Stronghold,
    NetherFortress,
}

impl Kind {
    pub const OVERWORLD: [Kind; 5] = [Kind::Mineshaft, Kind::DesertPyramid, Kind::JungleTemple, Kind::SwampHut, Kind::Stronghold];
    pub const NETHER: [Kind; 1] = [Kind::NetherFortress];
    /// Rayon maximal (en chunks) autour du chunk de départ où la structure peut écrire des blocs.
    pub fn radius(self) -> i32 {
        match self {
            Kind::Mineshaft => 7,
            Kind::DesertPyramid | Kind::JungleTemple | Kind::SwampHut => 2,
            Kind::Stronghold => 9,
            Kind::NetherFortress => 9,
        }
    }
    /// (espacement, séparation, sel) de `StructureSettings.DEFAULTS` pour les structures en grille.
    fn grid(self) -> Option<(i32, i32, i32)> {
        match self {
            Kind::DesertPyramid => Some((32, 8, 14357617)),
            Kind::JungleTemple => Some((32, 8, 14357619)),
            Kind::SwampHut => Some((32, 8, 14357620)),
            Kind::NetherFortress => Some((27, 4, 30084232)),
            _ => None,
        }
    }
}

/// `StructureFeature.getPotentialFeatureChunk` ; laisse `r` dans l'état vanilla (après les tirages).
fn potential_chunk(r: &mut JavaRandom, seed: i64, spacing: i32, sep: i32, salt: i32, cx: i32, cz: i32) -> (i32, i32) {
    let rx = cx.div_euclid(spacing);
    let rz = cz.div_euclid(spacing);
    r.set_large_feature_with_salt(seed, rx, rz, salt);
    let dx = r.next_int_bounded(spacing - sep);
    let dz = r.next_int_bounded(spacing - sep);
    (rx * spacing + dx, rz * spacing + dz)
}

fn is_mesa(b: i32) -> bool {
    matches!(
        b,
        BADLANDS
            | BADLANDS_PLATEAU
            | WOODED_BADLANDS_PLATEAU
            | ERODED_BADLANDS
            | MODIFIED_BADLANDS_PLATEAU
            | MODIFIED_WOODED_BADLANDS_PLATEAU
    )
}

/// Le chunk (cx, cz) est-il un départ valide de `kind` (hors strongholds) ?
pub fn is_start(kind: Kind, env: &dyn Env, cx: i32, cz: i32) -> bool {
    let seed = env.world_seed();
    let mut r = JavaRandom::new(0);
    let biome = |env: &dyn Env| env.noise_biome(cx * 4 + 2, cz * 4 + 2);
    match kind {
        Kind::Mineshaft => {
            r.set_large_feature_seed(seed, cx, cz);
            r.next_double() < 0.004 && biome(env) != MUSHROOM_FIELDS && biome(env) != MUSHROOM_FIELD_SHORE
        }
        Kind::DesertPyramid | Kind::JungleTemple | Kind::SwampHut | Kind::NetherFortress => {
            let (sp, se, salt) = kind.grid().unwrap_or((32, 8, 0));
            let (px, pz) = potential_chunk(&mut r, seed, sp, se, salt, cx, cz);
            if (px, pz) != (cx, cz) {
                return false;
            }
            match kind {
                Kind::NetherFortress => r.next_int_bounded(5) < 2,
                Kind::DesertPyramid => matches!(biome(env), DESERT | DESERT_HILLS | DESERT_LAKES),
                Kind::JungleTemple => matches!(biome(env), JUNGLE | JUNGLE_HILLS | MODIFIED_JUNGLE | BAMBOO_JUNGLE | BAMBOO_JUNGLE_HILLS),
                _ => matches!(biome(env), SWAMP | SWAMP_HILLS),
            }
        }
        Kind::Stronghold => false,
    }
}

fn build(kind: Kind, env: &dyn Env, cx: i32, cz: i32) -> Blueprint {
    match kind {
        Kind::Mineshaft => mineshaft::build(env, cx, cz, is_mesa(env.noise_biome(cx * 4 + 2, cz * 4 + 2))),
        Kind::DesertPyramid | Kind::JungleTemple | Kind::SwampHut => scattered::build(kind, env, cx, cz),
        Kind::NetherFortress => fortress::build(env, cx, cz),
        Kind::Stronghold => stronghold::build(env, cx, cz),
    }
}

/// Départs de structures dont le plan peut toucher le chunk (cx, cz), après vérification du biome.
pub fn starts_near(kind: Kind, env: &dyn Env, st: &Structures, cx: i32, cz: i32) -> Vec<(i32, i32)> {
    let rad = kind.radius();
    let mut out = Vec::new();
    match kind {
        Kind::Mineshaft => {
            for sz in cz - rad..=cz + rad {
                for sx in cx - rad..=cx + rad {
                    if is_start(kind, env, sx, sz) {
                        out.push((sx, sz));
                    }
                }
            }
        }
        Kind::Stronghold => out = st.stronghold_near(env, cx, cz, rad),
        _ => {
            let (sp, se, salt) = kind.grid().unwrap_or((32, 8, 0));
            let seed = env.world_seed();
            let mut r = JavaRandom::new(0);
            for rz in (cz - rad).div_euclid(sp)..=(cz + rad).div_euclid(sp) {
                for rx in (cx - rad).div_euclid(sp)..=(cx + rad).div_euclid(sp) {
                    let (px, pz) = potential_chunk(&mut r, seed, sp, se, salt, rx * sp, rz * sp);
                    if (px - cx).abs() <= rad && (pz - cz).abs() <= rad && is_start(kind, env, px, pz) {
                        out.push((px, pz));
                    }
                }
            }
        }
    }
    out
}

/// Plans de structures en cache et positions de strongholds.
pub struct Structures {
    cache: Mutex<FxHashMap<(Kind, i32, i32), Arc<Blueprint>>>,
    strongholds: Mutex<stronghold::Rings>,
}

impl Default for Structures {
    fn default() -> Self {
        Self::new()
    }
}

impl Structures {
    pub fn new() -> Self {
        Self { cache: Mutex::new(FxHashMap::default()), strongholds: Mutex::new(stronghold::Rings::default()) }
    }

    #[cfg(test)]
    pub(crate) fn strongholds_for_test(&self, env: &dyn Env) -> Vec<(i32, i32)> {
        self.strongholds.lock().map(|mut g| g.near(env, 0, 0, 400)).unwrap_or_default()
    }

    fn stronghold_near(&self, env: &dyn Env, cx: i32, cz: i32, rad: i32) -> Vec<(i32, i32)> {
        let Ok(mut g) = self.strongholds.lock() else { return Vec::new() };
        g.near(env, cx, cz, rad)
    }

    /// Plan (mis en cache) de la structure démarrant au chunk (sx, sz).
    pub fn blueprint(&self, kind: Kind, env: &dyn Env, sx: i32, sz: i32) -> Arc<Blueprint> {
        if let Ok(c) = self.cache.lock() {
            if let Some(b) = c.get(&(kind, sx, sz)) {
                return b.clone();
            }
        }
        let bp = Arc::new(build(kind, env, sx, sz));
        if let Ok(mut c) = self.cache.lock() {
            if c.len() >= 96 {
                c.clear();
            }
            c.insert((kind, sx, sz), bp.clone());
        }
        bp
    }

    /// Écrit dans `chunk` les blocs de toutes les structures qui l'intersectent.
    pub fn apply(&self, env: &WorldGen, chunk: &mut Chunk) {
        use crate::gen::ChunkGenerator;
        let kinds: &[Kind] = match env.dimension() {
            Dimension::Overworld => &Kind::OVERWORLD,
            Dimension::Nether => &Kind::NETHER,
            Dimension::End => &[],
        };
        let pos = chunk.pos;
        for &kind in kinds {
            for (sx, sz) in starts_near(kind, env, self, pos.x, pos.z) {
                let bp = self.blueprint(kind, env, sx, sz);
                copy_into(&bp, chunk);
            }
        }
    }
}

/// Copie dans `chunk` les blocs/entités du plan situés dans ce chunk.
pub fn copy_into(bp: &Blueprint, chunk: &mut Chunk) {
    let pos = chunk.pos;
    let bedrock = crate::blocks::b().bedrock;
    if let Some(m) = bp.chunks.get(&(pos.x, pos.z)) {
        // Ordre déterministe indépendant du hachage.
        let mut v: Vec<(u32, BlockStateId)> = m.iter().map(|(k, s)| (*k, *s)).collect();
        v.sort_unstable_by_key(|e| e.0);
        for (idx, s) in v {
            let (lx, y, lz) = ((idx & 15) as usize, (idx >> 8) as i32, ((idx >> 4) & 15) as usize);
            if chunk.get(lx, y, lz) == bedrock {
                continue;
            }
            chunk.set_raw(lx, y, lz, s);
        }
    }
    for (p, be) in &bp.block_entities {
        if p.x >> 4 == pos.x && p.z >> 4 == pos.z {
            chunk.block_entities.insert(*p, be.clone());
        }
    }
}

impl Env for WorldGen {
    fn world_seed(&self) -> i64 {
        use crate::gen::ChunkGenerator;
        self.seed()
    }
    fn env_dim(&self) -> Dimension {
        use crate::gen::ChunkGenerator;
        self.dimension()
    }
    fn noise_biome(&self, qx: i32, qz: i32) -> i32 {
        WorldGen::noise_biome(self, qx, qz)
    }
    fn terrain_top(&self, x: i32, z: i32) -> i32 {
        let t = self.terrain(ChunkPos::new(x >> 4, z >> 4));
        t.top[((z & 15) * 16 + (x & 15)) as usize] as i32 + 1
    }
    fn terrain_block(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        if !(0..256).contains(&y) {
            return 0;
        }
        let t = self.terrain(ChunkPos::new(x >> 4, z >> 4));
        t.chunk.get((x & 15) as usize, y, (z & 15) as usize)
    }
    fn biome_region(&self, q0x: i32, q0z: i32, w: usize, h: usize) -> Vec<i32> {
        WorldGen::biome_region(self, q0x, q0z, w, h)
    }
}
