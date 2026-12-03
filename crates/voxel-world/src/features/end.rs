//! Décorations de l'End 1.16.5 : piliers d'obsidienne (`SpikeFeature`, positions et hauteurs
//! dérivées de la graine), cages de barreaux, plantes de chorus (`ChorusFlowerBlock.generatePlant`),
//! petites îles flottantes (`EndIslandFeature`).
use super::{height, GenRegion, Heightmap, TreeWorld};
use crate::biome::id::*;
use crate::blocks::{b, is_air, name, st};
use crate::rng::{floor, JavaRandom};
use voxel_core::{registry, BlockPos, BlockStateId};

/// Pilier : centre (x, z), rayon, hauteur, cage de barreaux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spike {
    pub x: i32,
    pub z: i32,
    pub radius: i32,
    pub height: i32,
    pub guarded: bool,
}

/// `SpikeFeature.getSpikesForLevel`.
pub fn spikes(seed: i64) -> Vec<Spike> {
    let mut r = JavaRandom::new(seed);
    let l = r.next_long() & 65535;
    let mut list: Vec<i32> = (0..10).collect();
    let mut sr = JavaRandom::new(l);
    for i in (2..=list.len()).rev() {
        let j = sr.next_int_bounded(i as i32) as usize;
        list.swap(i - 1, j);
    }
    (0..10)
        .map(|i| {
            let a = 2.0 * (-std::f64::consts::PI + (std::f64::consts::PI / 10.0) * i as f64);
            let k = list[i];
            Spike { x: floor(42.0 * a.cos()), z: floor(42.0 * a.sin()), radius: 2 + k / 3, height: 76 + k * 3, guarded: k == 1 || k == 2 }
        })
        .collect()
}

fn place_spike(w: &mut dyn TreeWorld, s: &Spike) {
    let c = b();
    let r = s.radius;
    for x in s.x - r..=s.x + r {
        for z in s.z - r..=s.z + r {
            for y in 0..=s.height + 10 {
                let (dx, dz) = ((x - s.x) as i64, (z - s.z) as i64);
                if dx * dx + dz * dz <= (r * r + 1) as i64 && y < s.height {
                    w.set_block(BlockPos::new(x, y, z), c.obsidian);
                } else if y > 65 {
                    w.set_block(BlockPos::new(x, y, z), 0);
                }
            }
        }
    }
    if s.guarded {
        let reg = registry();
        for j in -2..=2i32 {
            for k in -2..=2i32 {
                for l in 0..=3 {
                    let (bl, bl2, bl3) = (j.abs() == 2, k.abs() == 2, l == 3);
                    if bl || bl2 || bl3 {
                        let bl4 = j == -2 || j == 2 || bl3;
                        let bl5 = k == -2 || k == 2 || bl3;
                        let t = |v: bool| if v { "true" } else { "false" };
                        let st = reg
                            .state_with(
                                "iron_bars",
                                &[
                                    ("north", t(bl4 && k != -2)),
                                    ("south", t(bl4 && k != 2)),
                                    ("west", t(bl5 && j != -2)),
                                    ("east", t(bl5 && j != 2)),
                                ],
                            )
                            .unwrap_or(0);
                        w.set_block(BlockPos::new(s.x + j, s.height + l, s.z + k), st);
                    }
                }
            }
        }
    }
    w.set_block(BlockPos::new(s.x, s.height, s.z), c.bedrock);
}

/// `EndGatewayFeature` (passerelle générée des hautes terres : sortie exacte (100, 50, 0), sans
/// données de bloc ; le jeu reconnaît une passerelle sans données comme telle).
pub fn end_gateway(w: &mut dyn TreeWorld, pos: BlockPos) {
    let c = b();
    let gw = st("end_gateway");
    for y in pos.y - 2..=pos.y + 2 {
        for z in pos.z - 1..=pos.z + 1 {
            for x in pos.x - 1..=pos.x + 1 {
                let (fx, fy, fz) = (x == pos.x, y == pos.y, z == pos.z);
                let f3 = (y - pos.y).abs() == 2;
                let s = if fx && fy && fz {
                    gw
                } else if fy {
                    0
                } else if (f3 && fx && fz) || ((fx || fz) && !f3) {
                    c.bedrock
                } else {
                    0
                };
                w.set_block(BlockPos::new(x, y, z), s);
            }
        }
    }
}

/// `EndIslandFeature`.
pub fn end_island(w: &mut dyn TreeWorld, r: &mut JavaRandom, pos: BlockPos) {
    let es = b().end_stone;
    let mut f = (r.next_int_bounded(3) + 4) as f32;
    let mut i = 0;
    while f > 0.5 {
        for j in floor(-f as f64)..=(f.ceil() as i32) {
            for k in floor(-f as f64)..=(f.ceil() as i32) {
                if (j * j + k * k) as f32 <= (f + 1.0) * (f + 1.0) {
                    w.set_block(pos.offset(j, i, k), es);
                }
            }
        }
        f = (f as f64 - (r.next_int_bounded(2) as f64 + 0.5)) as f32;
        i -= 1;
    }
}

const H: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

fn all_neighbors_empty(w: &dyn TreeWorld, p: BlockPos, except: Option<(i32, i32)>) -> bool {
    H.iter().all(|&d| Some((d.0, d.1)) == except || is_air(w.get_block(p.offset(d.0, 0, d.1))))
}

/// `ChorusFlowerBlock.generatePlant` (connexions recalculées à la fin).
pub fn chorus_plant(w: &mut dyn TreeWorld, r: &mut JavaRandom, pos: BlockPos, max_dist: i32) {
    let mut plants: Vec<BlockPos> = vec![pos];
    let mut flowers: Vec<BlockPos> = Vec::new();
    w.set_block(pos, st("chorus_plant"));
    grow(w, r, pos, pos, max_dist, 0, &mut plants, &mut flowers);
    let reg = registry();
    let plant = st("chorus_plant");
    for p in plants {
        if name(w.get_block(p)) != "chorus_plant" {
            continue;
        }
        let conn = |q: BlockPos, down: bool| {
            let n = name(w.get_block(q));
            n == "chorus_plant" || n == "chorus_flower" || (down && n == "end_stone")
        };
        let t = |v: bool| if v { "true" } else { "false" };
        let s = reg
            .state_with(
                "chorus_plant",
                &[
                    ("down", t(conn(p.down(), true))),
                    ("up", t(conn(p.up(), false))),
                    ("north", t(conn(p.north(), false))),
                    ("south", t(conn(p.south(), false))),
                    ("west", t(conn(p.west(), false))),
                    ("east", t(conn(p.east(), false))),
                ],
            )
            .unwrap_or(plant);
        w.set_block(p, s);
    }
    let _ = flowers;
}

#[allow(clippy::too_many_arguments)]
fn grow(
    w: &mut dyn TreeWorld,
    r: &mut JavaRandom,
    pos: BlockPos,
    root: BlockPos,
    max_dist: i32,
    depth: i32,
    plants: &mut Vec<BlockPos>,
    flowers: &mut Vec<BlockPos>,
) {
    let plant: BlockStateId = st("chorus_plant");
    let mut i = r.next_int_bounded(4) + 1;
    if depth == 0 {
        i += 1;
    }
    for j in 0..i {
        let p = pos.offset(0, j + 1, 0);
        if !all_neighbors_empty(w, p, None) {
            return;
        }
        w.set_block(p, plant);
        plants.push(p);
    }
    let mut grew = false;
    if depth < 4 {
        let mut k = r.next_int_bounded(4);
        if depth == 0 {
            k += 1;
        }
        for _ in 0..k {
            let d = H[r.next_int_bounded(4) as usize];
            let p = pos.offset(d.0, i, d.1);
            if (p.x - root.x).abs() < max_dist
                && (p.z - root.z).abs() < max_dist
                && is_air(w.get_block(p))
                && is_air(w.get_block(p.down()))
                && all_neighbors_empty(w, p, Some((-d.0, -d.1)))
            {
                grew = true;
                w.set_block(p, plant);
                plants.push(p);
                grow(w, r, p, root, max_dist, depth + 1, plants, flowers);
            }
        }
    }
    if !grew {
        let p = pos.offset(0, i, 0);
        w.set_block(p, registry().state_with("chorus_flower", &[("age", "5")]).unwrap_or(0));
        flowers.push(p);
    }
}

pub fn decorate(w: &mut GenRegion, seed: i64) {
    let d = w.center;
    let origin = BlockPos::new(d.x * 16, 0, d.z * 16);
    let mut r = JavaRandom::new(0);
    let dseed = r.set_decoration_seed(seed, origin.x, origin.z);
    let bio = w.terrain[4].noise_biome(d.x * 4 + 2, d.z * 4 + 2).unwrap_or(THE_END);
    match bio {
        THE_END => {
            r.set_feature_seed(dseed, 0, 4);
            for s in spikes(seed) {
                if s.x.div_euclid(16) == d.x && s.z.div_euclid(16) == d.z {
                    place_spike(w, &s);
                }
            }
        }
        SMALL_END_ISLANDS => {
            r.set_feature_seed(dseed, 0, 0);
            if r.next_int_bounded(14) == 0 {
                let p = origin.offset(r.next_int_bounded(16), 55 + r.next_int_bounded(16), r.next_int_bounded(16));
                end_island(w, &mut r, p);
                if r.next_int_bounded(4) == 0 {
                    let p = origin.offset(r.next_int_bounded(16), 55 + r.next_int_bounded(16), r.next_int_bounded(16));
                    end_island(w, &mut r, p);
                }
            }
        }
        END_HIGHLANDS => {
            // SURFACE_STRUCTURES (4) : `Biome.generateFeatures` numérote d'abord les 13 structures
            // enregistrées à cette étape (avant-poste, manoir, temples, igloo, portail en ruine, épave,
            // cabane, monument, ruines, cité de l'End, village, bastion), puis END_GATEWAY (1/700).
            r.set_feature_seed(dseed, 13, 4);
            if r.next_int_bounded(700) == 0 {
                let x = origin.x + r.next_int_bounded(16);
                let z = origin.z + r.next_int_bounded(16);
                let k = height(w, Heightmap::MotionBlocking, x, z);
                if k > 0 {
                    let y = k + 3 + r.next_int_bounded(7);
                    end_gateway(w, BlockPos::new(x, y, z));
                }
            }
            r.set_feature_seed(dseed, 0, 8);
            let n = r.next_int_bounded(5);
            for _ in 0..n {
                let x = origin.x + r.next_int_bounded(16);
                let z = origin.z + r.next_int_bounded(16);
                let y = height(w, Heightmap::MotionBlocking, x, z);
                let p = BlockPos::new(x, y, z);
                if y > 0 && is_air(w.get_block(p)) && name(w.get_block(p.down())) == "end_stone" {
                    chorus_plant(w, &mut r, p, 8);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spikes_are_ten_on_a_circle() {
        let s = spikes(42);
        assert_eq!(s.len(), 10);
        assert_eq!(s.iter().filter(|s| s.guarded).count(), 2);
        let mut heights: Vec<i32> = s.iter().map(|s| s.height).collect();
        heights.sort();
        assert_eq!(heights, (0..10).map(|k| 76 + 3 * k).collect::<Vec<_>>());
        for sp in &s {
            let d = ((sp.x * sp.x + sp.z * sp.z) as f64).sqrt();
            assert!((40.0..=43.0).contains(&d), "{sp:?}");
        }
    }
}
