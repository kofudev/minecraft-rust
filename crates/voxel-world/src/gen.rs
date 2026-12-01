//! Générateurs de dimensions (Overworld, Nether, End) reproduisant la chaîne 1.16.5 :
//! bruit (`NoiseChunkGenerator`) -> biomes -> surface -> bedrock -> carvers -> décorations.
//!
//! Pureté / indépendance de l'ordre : le *terrain* d'un chunk (avant décorations) est une
//! fonction pure de (graine, position). Les décorations d'un chunk D sont calculées sur le
//! terrain des 3x3 chunks autour de D (plus ses propres écritures) avec la graine vanilla
//! `setDecorationSeed(seed, D.x*16, D.z*16)`. Le chunk C final = terrain(C) + écritures des
//! 9 chunks D voisins tombant dans C, fusionnées dans un ordre fixe avec une priorité de blocs.
//! Des caches internes (terrain, décorations) évitent les recalculs sans changer le résultat.
use crate::biome;
use crate::blocks::{b, blocks_motion, is_air, is_fluid, is_leaves, is_log, name};
use crate::carver::{apply_carvers, CarveCtx, CarverKind};
use crate::features::{self, GenRegion, Terrain};
use crate::layers::BiomeLayers;
use crate::rng::{obfuscate_seed, JavaRandom};
use crate::surface::Surfaces;
use crate::terrain::{fuzzy_biome, BiomeSource, EndBiomes, NetherBiomes, NoiseGen, Settings};
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use voxel_core::chunk::ChunkStatus;
use voxel_core::{registry, BlockPos, BlockStateId, Chunk, ChunkPos, Dimension};

pub trait ChunkGenerator: Send + Sync {
    fn dimension(&self) -> Dimension;
    fn seed(&self) -> i64;
    /// Génère terrain + biomes + décorations (statut `Features`, lumière non calculée).
    fn generate(&self, pos: ChunkPos) -> Chunk;
    /// Point d'apparition sûr (bloc solide sous les pieds, 2 blocs d'air).
    fn find_spawn(&self) -> BlockPos;
}

pub fn generator_for(dim: Dimension, seed: i64) -> Box<dyn ChunkGenerator> {
    Box::new(WorldGen::new(dim, seed))
}

type Writes = FxHashMap<ChunkPos, Vec<(u32, BlockStateId)>>;

/// Résultat des décorations d'un chunk : blocs par chunk cible + entités de bloc (monde).
struct Deco {
    writes: Writes,
    bes: Vec<(voxel_core::BlockPos, voxel_core::BlockEntity)>,
}

/// Cache LRU approximatif, partagé entre threads.
struct Cache<T> {
    map: Mutex<FxHashMap<ChunkPos, (Arc<T>, u64)>>,
    tick: AtomicU64,
    cap: usize,
}

impl<T> Cache<T> {
    fn new(cap: usize) -> Self {
        Self { map: Mutex::new(FxHashMap::default()), tick: AtomicU64::new(0), cap: cap.max(16) }
    }
    fn get_or(&self, pos: ChunkPos, f: impl FnOnce() -> T) -> Arc<T> {
        let t = self.tick.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut m) = self.map.lock() {
            if let Some(e) = m.get_mut(&pos) {
                e.1 = t;
                return e.0.clone();
            }
        }
        let v = Arc::new(f());
        if let Ok(mut m) = self.map.lock() {
            if m.len() >= self.cap {
                let mut ticks: Vec<u64> = m.values().map(|e| e.1).collect();
                ticks.sort_unstable();
                let cut = ticks[ticks.len() / 4];
                m.retain(|_, e| e.1 > cut);
            }
            m.entry(pos).or_insert_with(|| (v.clone(), t));
        }
        v
    }
}

/// Générateur générique (une instance par dimension et par graine).
pub struct WorldGen {
    dim: Dimension,
    seed: i64,
    noise: NoiseGen,
    biomes: BiomeSource,
    surfaces: Surfaces,
    zoom_seed: i64,
    terrain_cache: Cache<Terrain>,
    deco_cache: Cache<Deco>,
    pub(crate) structs: crate::structures::Structures,
}

impl WorldGen {
    pub fn new(dim: Dimension, seed: i64) -> Self {
        Self::with_cache_capacity(dim, seed, 768)
    }
    /// `cap` : nombre de chunks de terrain (et de décorations) gardés en cache.
    pub fn with_cache_capacity(dim: Dimension, seed: i64, cap: usize) -> Self {
        let (settings, biomes) = match dim {
            Dimension::Overworld => (Settings::overworld(), BiomeSource::Overworld(Box::new(BiomeLayers::new(seed)))),
            Dimension::Nether => (Settings::nether(), BiomeSource::Nether(Box::new(NetherBiomes::new(seed)))),
            Dimension::End => (Settings::end(), BiomeSource::End(Box::new(EndBiomes::new(seed)))),
        };
        let sea = settings.sea_level;
        Self {
            dim,
            seed,
            noise: NoiseGen::new(seed, settings),
            biomes,
            surfaces: Surfaces::new(seed, sea),
            zoom_seed: obfuscate_seed(seed),
            terrain_cache: Cache::new(cap),
            deco_cache: Cache::new(cap),
            structs: crate::structures::Structures::new(),
        }
    }

    /// Biome bruit (cellule 4x4) en coordonnées quart.
    pub fn noise_biome(&self, qx: i32, qz: i32) -> i32 {
        self.biomes.at(qx, qz)
    }

    /// Biome d'un bloc (zoom flou vanilla).
    pub fn biome_at(&self, x: i32, y: i32, z: i32) -> i32 {
        let zy = if self.dim == Dimension::Overworld { 0 } else { y };
        fuzzy_biome(self.zoom_seed, x, zy, z, &|qx, _, qz| self.biomes.at(qx, qz))
    }

    pub(crate) fn terrain(&self, pos: ChunkPos) -> Arc<Terrain> {
        self.terrain_cache.get_or(pos, || self.build_terrain(pos))
    }

    /// Terrain pur d'un chunk (bruit, biomes, surface, bedrock, carvers).
    pub fn build_terrain(&self, pos: ChunkPos) -> Terrain {
        let mut chunk = Chunk::new(pos);
        let (q0x, q0z) = (pos.x * 4 - 2, pos.z * 4 - 2);
        let grid = self.biomes.region(q0x, q0z, 9, 9);
        let at = |qx: i32, qz: i32| -> i32 {
            let ix = (qx - q0x).clamp(0, 8);
            let iz = (qz - q0z).clamp(0, 8);
            grid[(iz * 9 + ix) as usize]
        };
        self.noise.fill_chunk(&mut chunk, pos, &at);
        for cz in 0..4 {
            for cx in 0..4 {
                let bio = at(pos.x * 4 + cx as i32, pos.z * 4 + cz as i32) as u8;
                for cy in 0..64 {
                    chunk.set_biome_cell(cx, cy, cz, bio);
                }
            }
        }
        // Surface (même Random que le bedrock : setBaseChunkSeed).
        let mut r = JavaRandom::new(0);
        r.set_base_chunk_seed(pos.x, pos.z);
        let overworld = self.dim == Dimension::Overworld;
        let (def, fluid) = (self.noise.default_block, self.noise.default_fluid);
        for m in 0..16 {
            for n in 0..16 {
                let (x, z) = (pos.x * 16 + m, pos.z * 16 + n);
                let mut top = 255;
                while top >= 0 && is_air(chunk.get(m as usize, top, n as usize)) {
                    top -= 1;
                }
                let q = top + 1;
                let noise = self.noise.surface.depth_at(x, z, m);
                let bio = fuzzy_biome(self.zoom_seed, x, if overworld { 0 } else { q }, z, &|qx, _, qz| at(qx, qz));
                self.surfaces.build(&mut chunk, &mut r, bio, x, z, q, noise, def, fluid);
            }
        }
        self.noise.place_bedrock(&mut chunk, &mut r);
        // Carvers (liste du biome du chunk courant, comme vanilla).
        let carvers: &[CarverKind] = match self.dim {
            Dimension::Overworld => {
                if biome::is_ocean(at(pos.x * 4, pos.z * 4)) {
                    &[CarverKind::Cave { probability: 0.06666667 }, CarverKind::Canyon { probability: 0.02 }]
                } else {
                    &[CarverKind::Cave { probability: 0.14285715 }, CarverKind::Canyon { probability: 0.02 }]
                }
            }
            Dimension::Nether => &[CarverKind::NetherCave],
            Dimension::End => &[],
        };
        if !carvers.is_empty() {
            let zoom = self.zoom_seed;
            let top_at = move |x: i32, _y: i32, z: i32| -> BlockStateId {
                let bio = fuzzy_biome(zoom, x, 0, z, &|qx, _, qz| at(qx, qz));
                crate::blocks::st(biome::top_material(bio))
            };
            let mut ctx = CarveCtx::new(&mut chunk, pos.x, pos.z, self.noise.s.sea_level, &top_at);
            apply_carvers(&mut ctx, self.seed, carvers);
        }
        let mut biome_grid = [0i32; 36];
        for iz in 0..6 {
            for ix in 0..6 {
                biome_grid[(iz * 6 + ix) as usize] = at(pos.x * 4 - 1 + ix, pos.z * 4 - 1 + iz);
            }
        }
        let mut t = Terrain { chunk, top: [-1; 256], biome_grid };
        t.compute_top();
        t
    }

    fn decorations(&self, d: ChunkPos) -> Arc<Deco> {
        self.deco_cache.get_or(d, || {
            let ts: Vec<Arc<Terrain>> =
                (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))).map(|(dx, dz)| self.terrain(d.offset(dx, dz))).collect();
            let refs: [&Terrain; 9] = std::array::from_fn(|i| ts[i].as_ref());
            let mut region = GenRegion::new(d, refs, self.zoom_seed);
            match self.dim {
                Dimension::Overworld => features::overworld::decorate(&mut region, self.seed),
                Dimension::Nether => features::nether::decorate(&mut region, self.seed),
                Dimension::End => features::end::decorate(&mut region, self.seed),
            }
            let bes = std::mem::take(&mut region.block_entities);
            Deco { writes: region.into_writes(), bes }
        })
    }

    /// Couche de neige et glace (`FREEZE_TOP_LAYER`) sur le chunk final.
    fn freeze_top_layer(&self, c: &mut Chunk, t: &Terrain) {
        let k = b();
        let reg = registry();
        let pos = c.pos;
        for lz in 0..16usize {
            for lx in 0..16usize {
                let (x, z) = (pos.x * 16 + lx as i32, pos.z * 16 + lz as i32);
                let mut y = 255;
                while y >= 0 {
                    let s = c.get(lx, y, lz);
                    if blocks_motion(s) || is_fluid(s) {
                        break;
                    }
                    y -= 1;
                }
                let m = y + 1;
                if !(1..255).contains(&m) {
                    continue;
                }
                let bio = t.block_biome(self.zoom_seed, x, z);
                let below = c.get(lx, m - 1, lz);
                if name(below) == "water" && reg.prop(below, "level") == Some("0") && biome::is_cold_at(bio, x, m - 1, z) {
                    c.set_raw(lx, m - 1, lz, k.ice);
                }
                if biome::is_cold_at(bio, x, m, z) && is_air(c.get(lx, m, lz)) {
                    let below = c.get(lx, m - 1, lz);
                    let ok = below != k.ice
                        && below != k.packed_ice
                        && name(below) != "barrier"
                        && (reg.is_full_cube(below) || is_leaves(below));
                    if ok {
                        c.set_raw(lx, m, lz, k.snow);
                        if let Some(s) = reg.with_prop(below, "snowy", "true") {
                            c.set_raw(lx, m - 1, lz, s);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn biome_region(&self, q0x: i32, q0z: i32, w: usize, h: usize) -> Vec<i32> {
        self.biomes.region(q0x, q0z, w, h)
    }

    fn spawn_overworld(&self) -> BlockPos {
        let mut r = JavaRandom::new(self.seed);
        let grid = self.biomes.region(-64, -64, 129, 129);
        let mut found: Option<(i32, i32)> = None;
        let mut m = 0;
        for p in -64..=64 {
            for q in -64..=64 {
                let bio = grid[((p + 64) * 129 + (q + 64)) as usize];
                if biome::is_spawn_biome(bio) {
                    if found.is_none() || r.next_int_bounded(m + 1) == 0 {
                        found = Some((q << 2, p << 2));
                    }
                    m += 1;
                }
            }
        }
        let cp = found.map(|(x, z)| ChunkPos::from_block_xz(x, z)).unwrap_or_default();
        let (mut i, mut j, mut k, mut l) = (0i32, 0i32, 0i32, -1i32);
        for _ in 0..1024 {
            if i > -16 && i <= 16 && j > -16 && j <= 16 {
                let c = self.generate(cp.offset(i, j));
                let t = self.terrain(c.pos);
                if let Some(p) = spawn_in_chunk(self, &c, &t) {
                    return p;
                }
            }
            if i == j || (i < 0 && i == -j) || (i > 0 && i == 1 - j) {
                let o = k;
                k = -l;
                l = o;
            }
            i += k;
            j += l;
            if (i.abs() > 3 || j.abs() > 3) && i.abs().max(j.abs()) > 8 {
                break;
            }
        }
        self.fallback_spawn(cp)
    }

    /// Recherche simple d'une colonne sûre (sol solide, 2 blocs d'air) autour d'un chunk.
    fn fallback_spawn(&self, around: ChunkPos) -> BlockPos {
        for ring in 0i32..8 {
            for dz in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dz.abs()) != ring {
                        continue;
                    }
                    let c = self.generate(around.offset(dx, dz));
                    let max_y = if self.dim == Dimension::Nether { 120 } else { 250 };
                    for lz in 0..16usize {
                        for lx in 0..16usize {
                            let mut y = max_y;
                            while y > 1 {
                                let ground = c.get(lx, y - 1, lz);
                                if registry().is_full_cube(ground)
                                    && !is_fluid(ground)
                                    && ground != b().bedrock
                                    && is_air(c.get(lx, y, lz))
                                    && is_air(c.get(lx, y + 1, lz))
                                {
                                    return c.pos.block(lx as i32, y, lz as i32);
                                }
                                y -= 1;
                            }
                        }
                    }
                }
            }
        }
        BlockPos::new(around.x * 16 + 8, 100, around.z * 16 + 8)
    }
}

/// `PlayerRespawnLogic.getSpawnPosInChunk` (sol = matériau « top » du biome, herbe ou podzol),
/// renforcé : deux blocs d'air au-dessus.
fn spawn_in_chunk(g: &WorldGen, c: &Chunk, t: &Terrain) -> Option<BlockPos> {
    for lx in 0..16usize {
        for lz in 0..16usize {
            let (x, z) = (c.pos.x * 16 + lx as i32, c.pos.z * 16 + lz as i32);
            let top_name = biome::top_material(t.block_biome(g.zoom_seed, x, z));
            if top_name != "grass_block" && top_name != "podzol" {
                continue;
            }
            let i = c.height(lx, lz) - 1;
            if i < 0 {
                continue;
            }
            let mut k = i + 1;
            while k >= 0 {
                let s = c.get(lx, k, lz);
                if is_fluid(s) {
                    break;
                }
                if name(s) == top_name {
                    if is_air(c.get(lx, k + 1, lz)) && is_air(c.get(lx, k + 2, lz)) {
                        return Some(BlockPos::new(x, k + 1, z));
                    }
                    break;
                }
                k -= 1;
            }
        }
    }
    None
}

/// Priorité de fusion des écritures de décorations concurrentes.
fn priority(s: BlockStateId) -> u8 {
    if is_air(s) {
        0
    } else if is_log(s) {
        4
    } else if is_leaves(s) || name(s).ends_with("mushroom_block") || name(s).ends_with("wart_block") || name(s) == "shroomlight" {
        3
    } else if blocks_motion(s) && !is_fluid(s) {
        2
    } else {
        1
    }
}

impl ChunkGenerator for WorldGen {
    fn dimension(&self) -> Dimension {
        self.dim
    }
    fn seed(&self) -> i64 {
        self.seed
    }
    fn generate(&self, pos: ChunkPos) -> Chunk {
        let t = self.terrain(pos);
        let mut chunk = t.chunk.clone();
        for dz in -1..=1 {
            for dx in -1..=1 {
                let w = self.decorations(pos.offset(dx, dz));
                for (p, be) in &w.bes {
                    if p.x >> 4 == pos.x && p.z >> 4 == pos.z {
                        chunk.block_entities.insert(*p, be.clone());
                    }
                }
                if let Some(list) = w.writes.get(&pos) {
                    for &(idx, s) in list {
                        let (lx, y, lz) = ((idx & 15) as usize, (idx >> 8) as i32, ((idx >> 4) & 15) as usize);
                        let cur = chunk.get(lx, y, lz);
                        if cur == s {
                            continue;
                        }
                        let ter = t.chunk.get(lx, y, lz);
                        if cur == ter || priority(s) > priority(cur) {
                            chunk.set_raw(lx, y, lz, s);
                        }
                    }
                }
            }
        }
        self.structs.apply(self, &mut chunk);
        if self.dim == Dimension::Overworld {
            self.freeze_top_layer(&mut chunk, &t);
        }
        chunk.recompute_heightmap();
        chunk.status = ChunkStatus::Features;
        chunk.revision = 0;
        chunk.dirty = false;
        chunk
    }
    fn find_spawn(&self) -> BlockPos {
        match self.dim {
            Dimension::Overworld => self.spawn_overworld(),
            Dimension::Nether => self.fallback_spawn(ChunkPos::new(0, 0)),
            // Vanilla : plateforme d'obsidienne (100, 48, 0) créée à l'arrivée ; ici surface sûre
            // de l'île principale (hors piliers).
            Dimension::End => self.fallback_spawn(ChunkPos::new(6, 0)),
        }
    }
}

/// Biome (ID vanilla) d'un biome bruit Overworld, utilitaire pour les outils/tests.
pub fn overworld_biome_name(b: i32) -> String {
    registry().biome(b as u8).map(|d| d.name.clone()).unwrap_or_else(|| format!("#{b}"))
}
