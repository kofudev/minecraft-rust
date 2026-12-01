//! `LakeFeature` 1.16.5 (lacs d'eau et de lave, 16x8x16 à partir de l'origine - 8).
use super::{height, Heightmap, TreeWorld};
use crate::biome;
use crate::blocks::{b, is_air, is_dirt, is_fluid, is_solid};
use crate::rng::JavaRandom;
use voxel_core::{BlockPos, BlockStateId};

/// Place un lac ; `biome_at(x, z)` sert au gel de surface et au choix herbe/mycélium.
pub fn place_lake(
    w: &mut dyn TreeWorld,
    r: &mut JavaRandom,
    mut pos: BlockPos,
    fluid: BlockStateId,
    biome_at: &dyn Fn(i32, i32) -> i32,
) -> bool {
    let c = b();
    while pos.y > 5 && is_air(w.get_block(pos)) {
        pos = pos.down();
    }
    if pos.y <= 4 {
        return false;
    }
    pos = pos.offset(-8, -4, -8);
    let mut bs = [false; 2048];
    let n = r.next_int_bounded(4) + 4;
    for _ in 0..n {
        let d = r.next_double() * 6.0 + 3.0;
        let e = r.next_double() * 4.0 + 2.0;
        let f = r.next_double() * 6.0 + 3.0;
        let g = r.next_double() * (16.0 - d - 2.0) + 1.0 + d / 2.0;
        let h = r.next_double() * (8.0 - e - 4.0) + 2.0 + e / 2.0;
        let k = r.next_double() * (16.0 - f - 2.0) + 1.0 + f / 2.0;
        for l in 1..15 {
            for m in 1..15 {
                for nn in 1..7 {
                    let o = (l as f64 - g) / (d / 2.0);
                    let p = (nn as f64 - h) / (e / 2.0);
                    let q = (m as f64 - k) / (f / 2.0);
                    if o * o + p * p + q * q < 1.0 {
                        bs[(l * 16 + m) * 8 + nn] = true;
                    }
                }
            }
        }
    }
    let at = |j: usize, s: usize, t: usize| bs[(j * 16 + s) * 8 + t];
    let edge = |j: usize, s: usize, t: usize| {
        !at(j, s, t)
            && ((j < 15 && at(j + 1, s, t))
                || (j > 0 && at(j - 1, s, t))
                || (s < 15 && at(j, s + 1, t))
                || (s > 0 && at(j, s - 1, t))
                || (t < 7 && at(j, s, t + 1))
                || (t > 0 && at(j, s, t - 1)))
    };
    for j in 0..16 {
        for s in 0..16 {
            for t in 0..8 {
                if edge(j, s, t) {
                    let st = w.get_block(pos.offset(j as i32, t as i32, s as i32));
                    if t >= 4 && is_fluid(st) {
                        return false;
                    }
                    if t < 4 && !is_solid(st) && st != fluid {
                        return false;
                    }
                }
            }
        }
    }
    for j in 0..16 {
        for s in 0..16 {
            for t in 0..8 {
                if at(j, s, t) {
                    w.set_block(pos.offset(j as i32, t as i32, s as i32), if t >= 4 { c.cave_air } else { fluid });
                }
            }
        }
    }
    for j in 0..16 {
        for s in 0..16 {
            for t in 4..8 {
                if at(j, s, t) {
                    let bp = pos.offset(j as i32, t as i32 - 1, s as i32);
                    // Lumière du ciel > 0 approchée : colonne à ciel ouvert au-dessus.
                    let open = height(w, Heightmap::MotionBlocking, bp.x, bp.z) <= bp.y + 1;
                    if is_dirt(w.get_block(bp)) && open {
                        let top = biome::top_material(biome_at(bp.x, bp.z));
                        w.set_block(bp, if top == "mycelium" { c.mycelium } else { c.grass_block });
                    }
                }
            }
        }
    }
    if fluid == c.lava {
        for j in 0..16 {
            for s in 0..16 {
                for t in 0..8 {
                    if edge(j, s, t) && (t < 4 || r.next_int_bounded(2) != 0) {
                        let p = pos.offset(j as i32, t as i32, s as i32);
                        if is_solid(w.get_block(p)) {
                            w.set_block(p, c.stone);
                        }
                    }
                }
            }
        }
    }
    if fluid == c.water {
        for j in 0..16 {
            for s in 0..16 {
                let p = pos.offset(j, 4, s);
                if crate::blocks::is_water_block(w.get_block(p)) && biome::is_cold_at(biome_at(p.x, p.z), p.x, p.y, p.z) {
                    w.set_block(p, c.ice);
                }
            }
        }
    }
    true
}
