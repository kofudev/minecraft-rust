//! Générateurs de dimensions. IMPLÉMENTATION PROVISOIRE (terrain plat).
use voxel_core::chunk::ChunkStatus;
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Dimension};

pub trait ChunkGenerator: Send + Sync {
    fn dimension(&self) -> Dimension;
    fn seed(&self) -> i64;
    /// Génère terrain + biomes + décorations (statut `Features`, lumière non calculée).
    fn generate(&self, pos: ChunkPos) -> Chunk;
    /// Point d'apparition sûr (bloc solide sous les pieds, 2 blocs d'air).
    fn find_spawn(&self) -> BlockPos;
}

pub fn generator_for(dim: Dimension, seed: i64) -> Box<dyn ChunkGenerator> {
    Box::new(FlatGenerator { dim, seed })
}

struct FlatGenerator {
    dim: Dimension,
    seed: i64,
}

impl ChunkGenerator for FlatGenerator {
    fn dimension(&self) -> Dimension {
        self.dim
    }
    fn seed(&self) -> i64 {
        self.seed
    }
    fn generate(&self, pos: ChunkPos) -> Chunk {
        let r = registry();
        let (bedrock, stone, dirt, grass) = (r.default_state("bedrock"), 1, r.default_state("dirt"), r.default_state("grass_block"));
        let mut c = Chunk::new(pos);
        for x in 0..16 {
            for z in 0..16 {
                c.set_raw(x, 0, z, bedrock);
                for y in 1..60 {
                    c.set_raw(x, y, z, stone);
                }
                for y in 60..63 {
                    c.set_raw(x, y, z, dirt);
                }
                c.set_raw(x, 63, z, grass);
            }
        }
        c.recompute_heightmap();
        c.status = ChunkStatus::Features;
        c
    }
    fn find_spawn(&self) -> BlockPos {
        BlockPos::new(0, 64, 0)
    }
}
