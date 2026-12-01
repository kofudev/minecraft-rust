//! Tests du moteur de lumière (inter-chunks, surplombs, retrait, coordonnées négatives).
use rustc_hash::FxHashMap;
use voxel_core::chunk::ChunkStatus;
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Dimension};
use voxel_world::{light_new_chunk, update_block, ChunkGenerator, LightWorld, WorldGen};

struct World {
    chunks: FxHashMap<ChunkPos, Chunk>,
    sky: bool,
}

impl LightWorld for World {
    fn chunk(&self, p: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&p)
    }
    fn chunk_mut(&mut self, p: ChunkPos) -> Option<&mut Chunk> {
        self.chunks.get_mut(&p)
    }
    fn has_skylight(&self) -> bool {
        self.sky
    }
}

impl World {
    fn flat(xs: std::ops::RangeInclusive<i32>, zs: std::ops::RangeInclusive<i32>) -> World {
        let stone = registry().default_state("stone");
        let mut chunks = FxHashMap::default();
        for x in xs {
            for z in zs.clone() {
                let mut c = Chunk::new(ChunkPos::new(x, z));
                for lx in 0..16 {
                    for lz in 0..16 {
                        for y in 0..64 {
                            c.set_raw(lx, y, lz, stone);
                        }
                    }
                }
                c.recompute_heightmap();
                c.status = ChunkStatus::Features;
                chunks.insert(c.pos, c);
            }
        }
        World { chunks, sky: true }
    }
    fn light_all(&mut self, order: &[ChunkPos]) {
        for p in order {
            light_new_chunk(self, *p);
        }
    }
    fn keys(&self) -> Vec<ChunkPos> {
        let mut k: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        k.sort();
        k
    }
    fn set(&mut self, p: BlockPos, name: &str) -> Vec<voxel_core::SectionPos> {
        let s = registry().default_state(name);
        self.chunks.get_mut(&p.chunk()).expect("chunk chargé").set_at(p, s);
        update_block(self, p)
    }
    fn block(&self, p: BlockPos) -> u8 {
        let (x, y, z) = p.local();
        self.chunks[&p.chunk()].block_light(x, y, z)
    }
    fn sky(&self, p: BlockPos) -> u8 {
        let (x, y, z) = p.local();
        self.chunks[&p.chunk()].sky_light(x, y, z)
    }
}

#[test]
fn torch_light_crosses_negative_chunk_border_and_is_removed() {
    let mut w = World::flat(-2..=1, -1..=0);
    let k = w.keys();
    w.light_all(&k);
    assert!(w.chunks.values().all(|c| c.status == ChunkStatus::Full));
    let torch = BlockPos::new(-1, 64, -5);
    let changed = w.set(torch, "torch");
    assert!(!changed.is_empty());
    let e = registry().light_emission(registry().default_state("torch"));
    assert_eq!(e, 14);
    assert_eq!(w.block(torch), 14);
    assert_eq!(w.block(BlockPos::new(0, 64, -5)), 13, "chunk voisin (0,-1)");
    assert_eq!(w.block(BlockPos::new(-14, 64, -5)), 1);
    assert_eq!(w.block(BlockPos::new(-15, 64, -5)), 0);
    assert_eq!(w.block(BlockPos::new(-1, 64, 1)), 8, "chunk diagonal (−1,0) : distance 6");
    assert_eq!(w.block(BlockPos::new(-1, 63, -5)), 0, "pierre opaque");
    assert!(changed.iter().any(|s| s.x == 0), "section du voisin signalée : {changed:?}");
    // Retrait.
    w.set(torch, "air");
    for x in -20..10 {
        for z in -15..10 {
            assert_eq!(w.block(BlockPos::new(x, 64, z)), 0, "lumière résiduelle en {x},{z}");
        }
    }
}

#[test]
fn torch_placed_before_neighbor_loads_propagates_on_load() {
    let mut w = World::flat(0..=1, 0..=0);
    let right = w.chunks.remove(&ChunkPos::new(1, 0)).unwrap();
    let k = w.keys();
    w.light_all(&k);
    w.set(BlockPos::new(15, 64, 8), "glowstone");
    assert_eq!(w.block(BlockPos::new(14, 64, 8)), 14);
    // Le voisin arrive ensuite : la lumière doit y entrer.
    w.chunks.insert(right.pos, right);
    light_new_chunk(&mut w, ChunkPos::new(1, 0));
    assert_eq!(w.block(BlockPos::new(16, 64, 8)), 14);
    assert_eq!(w.block(BlockPos::new(20, 64, 8)), 10);
}

#[test]
fn sky_light_under_overhang() {
    let mut w = World::flat(-1..=1, -1..=1);
    let stone = registry().default_state("stone");
    // Toit en y=70 couvrant x 0..=8, z -16..=31 (traverse 3 chunks en z).
    for x in 0..=8 {
        for z in -16..=31 {
            let p = BlockPos::new(x, 70, z);
            w.chunks.get_mut(&p.chunk()).unwrap().set_at(p, stone);
        }
    }
    let k = w.keys();
    w.light_all(&k);
    assert_eq!(w.sky(BlockPos::new(4, 71, 4)), 15);
    assert_eq!(w.sky(BlockPos::new(4, 70, 4)), 0);
    assert_eq!(w.sky(BlockPos::new(8, 69, 4)), 14);
    assert_eq!(w.sky(BlockPos::new(4, 69, 4)), 10, "5 blocs du bord libre le plus proche");
    assert_eq!(w.sky(BlockPos::new(4, 64, 4)), 10);
    assert_eq!(w.sky(BlockPos::new(-1, 64, 4)), 15, "chunk négatif à ciel ouvert");
    // Petit surplomb posé ensuite puis retiré.
    w.set(BlockPos::new(20, 66, 20), "stone");
    assert_eq!(w.sky(BlockPos::new(20, 65, 20)), 14);
    assert_eq!(w.sky(BlockPos::new(20, 64, 20)), 14);
    w.set(BlockPos::new(20, 66, 20), "air");
    assert_eq!(w.sky(BlockPos::new(20, 65, 20)), 15);
    assert_eq!(w.sky(BlockPos::new(20, 64, 20)), 15);
    // L'eau atténue de 1 par bloc.
    w.set(BlockPos::new(-10, 66, -10), "water");
    assert_eq!(w.sky(BlockPos::new(-10, 66, -10)), 14);
    assert_eq!(w.sky(BlockPos::new(-10, 65, -10)), 14, "repris latéralement à 15 - 1");
}

#[test]
fn nether_has_no_sky_light() {
    let mut w = World::flat(0..=0, 0..=0);
    w.sky = false;
    light_new_chunk(&mut w, ChunkPos::new(0, 0));
    assert_eq!(w.sky(BlockPos::new(3, 100, 3)), 0);
}

fn generated_world(order_rev: bool) -> World {
    let g = WorldGen::new(Dimension::Overworld, 1);
    let mut chunks = FxHashMap::default();
    for x in 4..8 {
        for z in 12..16 {
            chunks.insert(ChunkPos::new(x, z), g.generate(ChunkPos::new(x, z)));
        }
    }
    let mut w = World { chunks, sky: true };
    let mut k = w.keys();
    if order_rev {
        k.reverse();
        k.rotate_left(5);
    }
    w.light_all(&k);
    w
}

fn light_signature(w: &World, p: ChunkPos) -> Vec<(u8, u8)> {
    let c = &w.chunks[&p];
    let mut v = Vec::with_capacity(65536);
    for y in 0..256 {
        for z in 0..16 {
            for x in 0..16 {
                v.push((c.sky_light(x, y, z), c.block_light(x, y, z)));
            }
        }
    }
    v
}

#[test]
fn lighting_is_order_independent_and_updates_match_full_relight() {
    let a = generated_world(false);
    let b = generated_world(true);
    for p in a.keys() {
        assert!(light_signature(&a, p) == light_signature(&b, p), "lumière dépendante de l'ordre en {p}");
    }
    // Modifications incrémentales, puis comparaison avec un recalcul complet.
    let mut w = a;
    let top =
        |w: &World, x: i32, z: i32| w.chunks[&BlockPos::new(x, 0, z).chunk()].height(x.rem_euclid(16) as usize, z.rem_euclid(16) as usize);
    let (x0, z0) = (6 * 16 + 15, 13 * 16 + 15);
    let h = top(&w, x0, z0);
    for d in 1..12 {
        w.set(BlockPos::new(x0, h - d, z0), "air");
    }
    w.set(BlockPos::new(x0 + 1, h - 3, z0), "torch");
    w.set(BlockPos::new(x0 - 2, h + 3, z0 + 1), "stone");
    w.set(BlockPos::new(x0, h + 2, z0 - 1), "glowstone");
    w.set(BlockPos::new(x0, h + 2, z0 - 1), "air");
    w.set(BlockPos::new(x0 + 3, h, z0 + 3), "sea_lantern");
    let mut fresh = World { chunks: w.chunks.clone(), sky: true };
    for c in fresh.chunks.values_mut() {
        c.status = ChunkStatus::Features;
    }
    let k = fresh.keys();
    fresh.light_all(&k);
    for p in w.keys() {
        let (sa, sb) = (light_signature(&w, p), light_signature(&fresh, p));
        if sa != sb {
            let i = sa.iter().zip(sb.iter()).position(|(a, b)| a != b).unwrap();
            panic!(
                "chunk {p} : incrémental {:?} != recalcul {:?} à l'index {i} (y={}, z={}, x={})",
                sa[i],
                sb[i],
                i >> 8,
                (i >> 4) & 15,
                i & 15
            );
        }
    }
}
