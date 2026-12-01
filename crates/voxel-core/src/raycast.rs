//! Raycast voxel (DDA, Amanatides & Woo) avec test fin des formes.
use crate::aabb::Aabb;
use crate::direction::Direction;
use crate::pos::BlockPos;
use crate::registry::{registry, BlockStateId};
use crate::world::BlockGetter;
use glam::DVec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockHit {
    pub pos: BlockPos,
    pub face: Direction,
    /// Point d'impact (monde).
    pub point: DVec3,
    pub state: BlockStateId,
    pub distance: f64,
}

/// Lance un rayon de `from` vers `from + dir * max_dist`.
/// `shape_of` remplit les boîtes locales (0..1) ciblables d'un état (vide = ignoré).
pub fn raycast<G: BlockGetter + ?Sized>(
    world: &G,
    from: DVec3,
    dir: DVec3,
    max_dist: f64,
    shape_of: &mut dyn FnMut(BlockPos, BlockStateId, &mut Vec<Aabb>),
) -> Option<BlockHit> {
    let len = dir.length();
    if len < 1e-12 || max_dist <= 0.0 {
        return None;
    }
    let d = dir / len;
    let to = from + d * max_dist;
    let mut cell = BlockPos::from_vec(from);
    let step = [d.x.signum() as i32, d.y.signum() as i32, d.z.signum() as i32];
    let next_boundary = |p: f64, s: i32| if s > 0 { p.floor() + 1.0 } else { p.floor() };
    let mut t_max = [0.0f64; 3];
    let mut t_delta = [f64::INFINITY; 3];
    let comps = [d.x, d.y, d.z];
    let pcomps = [from.x, from.y, from.z];
    for i in 0..3 {
        if comps[i].abs() > 1e-12 {
            t_max[i] = (next_boundary(pcomps[i], step[i]) - pcomps[i]) / comps[i];
            if t_max[i] < 0.0 {
                t_max[i] = 0.0;
            }
            t_delta[i] = (1.0 / comps[i]).abs();
        } else {
            t_max[i] = f64::INFINITY;
        }
    }
    let mut boxes = Vec::with_capacity(4);
    let max_steps = (max_dist * 3.0) as usize + 4;
    for _ in 0..max_steps {
        if let Some(state) = world.block_state(cell) {
            if !registry().is_air(state) {
                boxes.clear();
                shape_of(cell, state, &mut boxes);
                let base = cell.as_dvec3();
                let mut best: Option<(f64, Direction)> = None;
                for b in &boxes {
                    if let Some((t, face)) = b.offset(base).clip_segment(from, to) {
                        if best.map(|(bt, _)| t < bt).unwrap_or(true) {
                            best = Some((t, face));
                        }
                    }
                }
                if let Some((t, face)) = best {
                    let point = from + (to - from) * t;
                    return Some(BlockHit { pos: cell, face, point, state, distance: t * max_dist });
                }
            }
        }
        // Avance d'une cellule.
        let axis = if t_max[0] < t_max[1] {
            if t_max[0] < t_max[2] {
                0
            } else {
                2
            }
        } else if t_max[1] < t_max[2] {
            1
        } else {
            2
        };
        if t_max[axis] > max_dist {
            return None;
        }
        match axis {
            0 => cell.x += step[0],
            1 => cell.y += step[1],
            _ => cell.z += step[2],
        }
        t_max[axis] += t_delta[axis];
    }
    None
}

/// Raycast utilisant les formes de collision du registry (cube complet par défaut pour
/// les blocs non vides sans collision, ex. fleurs : à affiner avec les formes de contour).
pub fn raycast_collision<G: BlockGetter + ?Sized>(world: &G, from: DVec3, dir: DVec3, max_dist: f64) -> Option<BlockHit> {
    raycast(world, from, dir, max_dist, &mut |_, s, out| {
        let r = registry();
        if r.has_flag(s, crate::registry::flags::FLUID) && r.collision_shape(s).is_empty() {
            return;
        }
        let shape = r.collision_shape(s);
        if shape.is_empty() {
            out.push(Aabb::UNIT);
        } else {
            out.extend_from_slice(shape);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Chunk;
    use crate::pos::ChunkPos;
    use rustc_hash::FxHashMap;

    #[test]
    fn dda_hits_block_in_negative_coordinates() {
        let mut map: FxHashMap<ChunkPos, Chunk> = FxHashMap::default();
        let target = BlockPos::new(-5, 64, -7);
        let mut c = Chunk::new(target.chunk());
        c.set_at(target, 1);
        map.insert(target.chunk(), c);
        let from = DVec3::new(-4.5, 65.62, -3.5);
        let to = target.center();
        let hit = raycast_collision(&map, from, to - from, 8.0).expect("doit toucher");
        assert_eq!(hit.pos, target);
        assert_eq!(hit.face, Direction::South);
        let miss = raycast_collision(&map, from, DVec3::new(0.0, 1.0, 0.0), 8.0);
        assert!(miss.is_none());
    }
}
