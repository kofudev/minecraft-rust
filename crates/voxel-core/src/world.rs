//! Accès en lecture au monde (collisions, raycast, meshing).
use crate::aabb::Aabb;
use crate::chunk::Chunk;
use crate::pos::{BlockPos, ChunkPos};
use crate::registry::{registry, BlockStateId, AIR};
use rustc_hash::FxHashMap;

/// Lecture d'états de blocs. `None` = chunk non chargé (différent de l'air).
pub trait BlockGetter {
    fn block_state(&self, pos: BlockPos) -> Option<BlockStateId>;

    /// État ou air si non chargé.
    fn get(&self, pos: BlockPos) -> BlockStateId {
        self.block_state(pos).unwrap_or(AIR)
    }

    /// Ajoute à `out` les boîtes de collision (coordonnées monde) qui intersectent `area`.
    /// Les chunks non chargés sont traités comme pleins (le joueur ne tombe pas dans le vide).
    fn collect_collisions(&self, area: &Aabb, out: &mut Vec<Aabb>) {
        let r = registry();
        let x0 = (area.min.x - 1.0e-7).floor() as i32;
        let y0 = ((area.min.y - 1.0e-7).floor() as i32 - 1).max(0); // -1 : clôtures/murs de 1.5 de haut
        let z0 = (area.min.z - 1.0e-7).floor() as i32;
        let x1 = (area.max.x + 1.0e-7).floor() as i32;
        let y1 = ((area.max.y + 1.0e-7).floor() as i32).min(255);
        let z1 = (area.max.z + 1.0e-7).floor() as i32;
        for x in x0..=x1 {
            for z in z0..=z1 {
                for y in y0..=y1 {
                    let p = BlockPos::new(x, y, z);
                    let base = p.as_dvec3();
                    match self.block_state(p) {
                        None => {
                            let b = Aabb::UNIT.offset(base);
                            if b.intersects(area) {
                                out.push(b);
                            }
                        }
                        Some(s) => {
                            for b in r.collision_shape(s) {
                                let b = b.offset(base);
                                if b.intersects(area) {
                                    out.push(b);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

impl BlockGetter for FxHashMap<ChunkPos, Chunk> {
    fn block_state(&self, pos: BlockPos) -> Option<BlockStateId> {
        if !pos.in_height() {
            return Some(AIR);
        }
        self.get(&pos.chunk()).map(|c| c.get_at(pos))
    }
}

impl BlockGetter for FxHashMap<ChunkPos, Box<Chunk>> {
    fn block_state(&self, pos: BlockPos) -> Option<BlockStateId> {
        if !pos.in_height() {
            return Some(AIR);
        }
        self.get(&pos.chunk()).map(|c| c.get_at(pos))
    }
}
