//! Décorations du Nether 1.16.5 : minerais (quartz, or, magma, gravier, blackstone, débris
//! antiques), glowstone, feu / feu des âmes, champignons, champignons géants carmin/biscornus
//! (`HugeFungusFeature`), végétation de nylium, lianes pleureuses/tordues, colonnes de basalte
//! et deltas de lave (deltas de basalte).
use super::ore::{run_ore, NETHER_ORES};
use super::vegetation::{can_survive, random_patch, Patch, Placer};
use super::{GenRegion, TreeWorld};
use crate::biome::id::*;
use crate::blocks::{b, is_air, name, st, stp};
use crate::rng::JavaRandom;
use voxel_core::{BlockPos, BlockStateId};

/// Sols libres de la colonne (air au-dessus d'un bloc non-air), de haut en bas (COUNT_MULTILAYER).
fn floors(w: &GenRegion, x: i32, z: i32) -> Vec<i32> {
    let mut out = Vec::new();
    let mut y = 126;
    while y > 1 {
        if is_air(w.get_block(BlockPos::new(x, y, z))) && !is_air(w.get_block(BlockPos::new(x, y - 1, z))) {
            out.push(y);
        }
        y -= 1;
    }
    out
}

fn multilayer(
    w: &mut GenRegion,
    r: &mut JavaRandom,
    origin: BlockPos,
    count: i32,
    f: &mut dyn FnMut(&mut GenRegion, &mut JavaRandom, BlockPos),
) {
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        for y in floors(w, x, z) {
            f(w, r, BlockPos::new(x, y, z));
        }
    }
}

/// `GlowstoneFeature` : grappe suspendue sous un plafond.
fn glowstone(w: &mut GenRegion, r: &mut JavaRandom, pos: BlockPos) {
    let c = b();
    if !is_air(w.get_block(pos)) {
        return;
    }
    let above = w.get_block(pos.up());
    if !(above == c.netherrack || above == c.basalt || above == c.blackstone || name(above) == "basalt") {
        return;
    }
    w.set_block(pos, c.glowstone);
    for _ in 0..1500 {
        let p = pos.offset(
            r.next_int_bounded(8) - r.next_int_bounded(8),
            -r.next_int_bounded(12),
            r.next_int_bounded(8) - r.next_int_bounded(8),
        );
        if is_air(w.get_block(p)) {
            let mut j = 0;
            for (dx, dy, dz) in [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)] {
                if w.get_block(p.offset(dx, dy, dz)) == c.glowstone {
                    j += 1;
                }
                if j > 1 {
                    break;
                }
            }
            if j == 1 {
                w.set_block(p, c.glowstone);
            }
        }
    }
}

/// `HugeFungusFeature` (non planté) : tige, chapeau, shroomlights, lianes pleureuses.
pub fn huge_fungus(w: &mut dyn TreeWorld, r: &mut JavaRandom, pos: BlockPos, warped: bool, planted: bool) -> bool {
    let (base, stem, hat) = if warped {
        ("warped_nylium", stp("warped_stem", &[("axis", "y")]), st("warped_wart_block"))
    } else {
        ("crimson_nylium", stp("crimson_stem", &[("axis", "y")]), st("nether_wart_block"))
    };
    if name(w.get_block(pos.down())) != base {
        return false;
    }
    let mut i = 4 + r.next_int_bounded(10);
    if r.next_int_bounded(12) == 0 {
        i *= 2;
    }
    if !planted && pos.y + i + 1 >= 128 {
        return false;
    }
    let big = !planted && r.next_float() < 0.06;
    w.set_block(pos, 0);
    let replaceable = |s: BlockStateId, plant: bool| {
        let n = name(s);
        is_air(s)
            || n == "water"
            || n == "lava"
            || matches!(n, "crimson_roots" | "warped_roots" | "nether_sprouts")
            || (plant && matches!(n, "crimson_fungus" | "warped_fungus"))
    };
    let j: i32 = if big { 1 } else { 0 };
    for k in -j..=j {
        for l in -j..=j {
            let corner = big && k.abs() == j && l.abs() == j;
            for m in 0..i {
                let p = pos.offset(k, m, l);
                if replaceable(w.get_block(p), true) && (!corner || r.next_float() < 0.1) {
                    w.set_block(p, stem);
                }
            }
        }
    }
    let wart = !warped;
    let shroom = st("shroomlight");
    let jh = (r.next_int_bounded(1 + i / 3) + 5).min(i);
    let k = i - jh;
    for l in k..=i {
        let mut m = if l < i - r.next_int_bounded(3) { 2 } else { 1 };
        if jh > 8 && l < k + 4 {
            m = 3;
        }
        if big {
            m += 1;
        }
        for n in -m..=m {
            for o in -m..=m {
                let bl3 = n == -m || n == m;
                let bl4 = o == -m || o == m;
                let bl5 = !bl3 && !bl4 && l != i;
                let bl6 = bl3 && bl4;
                let bl7 = l < k + 3;
                let p = pos.offset(n, l, o);
                if !replaceable(w.get_block(p), false) {
                    continue;
                }
                if bl7 {
                    if !bl5 {
                        if w.get_block(p.down()) == hat {
                            w.set_block(p, hat);
                        } else if r.next_float() < 0.15 {
                            w.set_block(p, hat);
                            if wart && r.next_int_bounded(11) == 0 {
                                {
                                    let len = 1 + r.next_int_bounded(3);
                                    weeping(w, r, p.down(), len);
                                }
                            }
                        }
                    }
                } else {
                    let (dc, hc, vc) = if bl5 {
                        (0.1, 0.2, if wart { 0.1 } else { 0.0 })
                    } else if bl6 {
                        (0.01, 0.7, if wart { 0.083 } else { 0.0 })
                    } else {
                        (5.0e-4, 0.98, if wart { 0.07 } else { 0.0 })
                    };
                    if r.next_float() < dc {
                        w.set_block(p, shroom);
                    } else if r.next_float() < hc {
                        w.set_block(p, hat);
                        if r.next_float() < vc {
                            {
                                let len = 1 + r.next_int_bounded(3);
                                weeping(w, r, p.down(), len);
                            }
                        }
                    }
                }
            }
        }
    }
    true
}

/// Colonne de lianes pleureuses descendant depuis `pos`.
fn weeping(w: &mut dyn TreeWorld, r: &mut JavaRandom, pos: BlockPos, len: i32) {
    let plant = st("weeping_vines_plant");
    let mut last = None;
    for k in 0..len {
        let p = pos.offset(0, -k, 0);
        if !is_air(w.get_block(p)) {
            break;
        }
        w.set_block(p, plant);
        last = Some(p);
    }
    if let Some(p) = last {
        let age = (17 + r.next_int_bounded(4)).to_string();
        w.set_block(p, stp("weeping_vines", &[("age", &age)]));
    }
}

fn twisting(w: &mut dyn TreeWorld, r: &mut JavaRandom, pos: BlockPos, len: i32) {
    let plant = st("twisting_vines_plant");
    let mut last = None;
    for k in 0..len {
        let p = pos.offset(0, k, 0);
        if !is_air(w.get_block(p)) {
            break;
        }
        w.set_block(p, plant);
        last = Some(p);
    }
    if let Some(p) = last {
        let age = (17 + r.next_int_bounded(4)).to_string();
        w.set_block(p, stp("twisting_vines", &[("age", &age)]));
    }
}

/// `NetherForestVegetationFeature` : 64 essais ±8 / ±4 sur nylium.
fn nylium_vegetation(w: &mut GenRegion, r: &mut JavaRandom, pos: BlockPos, pick: &dyn Fn(&mut JavaRandom) -> BlockStateId) {
    if !name(w.get_block(pos.down())).ends_with("_nylium") {
        return;
    }
    for _ in 0..64 {
        let p = pos.offset(
            r.next_int_bounded(8) - r.next_int_bounded(8),
            r.next_int_bounded(4) - r.next_int_bounded(4),
            r.next_int_bounded(8) - r.next_int_bounded(8),
        );
        let s = pick(r);
        if p.y > 0 && is_air(w.get_block(p)) && can_survive(w, s, p) {
            w.set_block(p, s);
        }
    }
}

fn basalt_column(w: &mut GenRegion, r: &mut JavaRandom, pos: BlockPos, reach: i32, height: i32) {
    let c = b();
    for _ in 0..(reach * reach).max(1) {
        let dx = r.next_int_bounded(reach * 2 + 1) - reach;
        let dz = r.next_int_bounded(reach * 2 + 1) - reach;
        let p = pos.offset(dx, 0, dz);
        if !is_air(w.get_block(p)) || is_air(w.get_block(p.down())) {
            continue;
        }
        let h = 1 + r.next_int_bounded(height);
        for k in 0..h {
            let q = p.offset(0, k, 0);
            if !is_air(w.get_block(q)) {
                break;
            }
            w.set_block(q, c.basalt);
        }
    }
}

/// `DeltaFeature` : flaque de lave bordée de magma.
fn delta(w: &mut GenRegion, r: &mut JavaRandom, pos: BlockPos) {
    let c = b();
    let rx = 3 + r.next_int_bounded(5);
    let rz = 3 + r.next_int_bounded(5);
    let base = pos.down();
    for dx in -rx..=rx {
        for dz in -rz..=rz {
            if dx * dx * rz * rz + dz * dz * rx * rx > rx * rx * rz * rz {
                continue;
            }
            let p = base.offset(dx, 0, dz);
            if !is_air(w.get_block(p.up())) {
                continue;
            }
            let neighbors_solid = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|&(a, bz)| !is_air(w.get_block(p.offset(a, 0, bz))));
            let edge = dx * dx * rz * rz + dz * dz * rx * rx > (rx - 1).max(1) * (rx - 1).max(1) * (rz - 1).max(1) * (rz - 1).max(1);
            let cur = w.get_block(p);
            if cur == c.basalt || cur == c.blackstone || cur == c.netherrack || cur == c.magma_block {
                if edge || !neighbors_solid {
                    w.set_block(p, c.magma_block);
                } else {
                    w.set_block(p, c.lava);
                }
            }
        }
    }
}

pub fn decorate(w: &mut GenRegion, seed: i64) {
    let d = w.center;
    let origin = BlockPos::new(d.x * 16, 0, d.z * 16);
    let mut r = JavaRandom::new(0);
    let dseed = r.set_decoration_seed(seed, origin.x, origin.z);
    let bio = w.terrain[4].noise_biome(d.x * 4 + 2, d.z * 4 + 2).unwrap_or(NETHER_WASTES);
    let c = b();
    let mut idx = 0;
    let mut f = |r: &mut JavaRandom, step: i32| {
        r.set_feature_seed(dseed, idx, step);
        idx += 1;
    };
    // SURFACE_STRUCTURES (4) : deltas et colonnes de basalte.
    if bio == BASALT_DELTAS {
        f(&mut r, 4);
        for _ in 0..40 {
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let fl = floors(w, x, z);
            if let Some(&y) = fl.iter().find(|&&y| (30..=40).contains(&y)) {
                delta(w, &mut r, BlockPos::new(x, y, z));
                break;
            }
        }
        f(&mut r, 4);
        multilayer(w, &mut r, origin, 4, &mut |w, r, p| basalt_column(w, r, p, 1, 4));
        f(&mut r, 4);
        multilayer(w, &mut r, origin, 2, &mut |w, r, p| basalt_column(w, r, p, 2, 10));
    }
    if bio == SOUL_SAND_VALLEY {
        f(&mut r, 4);
        multilayer(w, &mut r, origin, 2, &mut |w, r, p| basalt_column(w, r, p, 0, 12));
    }
    // UNDERGROUND_DECORATION (7) : feu, glowstone, champignons, minerais.
    f(&mut r, 7);
    let fire = if bio == SOUL_SAND_VALLEY { st("soul_fire") } else { stp("fire", &[("age", "0")]) };
    let t = r.next_int_bounded(10) + 1;
    let n = r.next_int_bounded(t) + 1;
    for _ in 0..n {
        let x = origin.x + r.next_int_bounded(16);
        let y = r.next_int_bounded(120) + 4;
        let z = origin.z + r.next_int_bounded(16);
        let base = if bio == SOUL_SAND_VALLEY { "soul_soil" } else { "netherrack" };
        let cfg = Patch::new(64).no_projection();
        let fs = fire;
        let p = BlockPos::new(x, y, z);
        for _ in 0..cfg.tries {
            let q = p.offset(
                r.next_int_bounded(8) - r.next_int_bounded(8),
                r.next_int_bounded(4) - r.next_int_bounded(4),
                r.next_int_bounded(8) - r.next_int_bounded(8),
            );
            if (1..127).contains(&q.y) && is_air(w.get_block(q)) && name(w.get_block(q.down())) == base {
                w.set_block(q, fs);
            }
        }
    }
    for extra in [true, false] {
        f(&mut r, 7);
        let n = if extra {
            let t = r.next_int_bounded(10) + 1;
            r.next_int_bounded(t)
        } else {
            10
        };
        for _ in 0..n {
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let y = if extra { r.next_int_bounded(120) + 4 } else { r.next_int_bounded(128) };
            glowstone(w, &mut r, BlockPos::new(x, y, z));
        }
    }
    for (m, chance) in [("brown_mushroom", 2), ("red_mushroom", 2)] {
        f(&mut r, 7);
        if r.next_int_bounded(chance) == 0 {
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let y = r.next_int_bounded(128);
            let s = st(m);
            let cfg = Patch::new(64).no_projection();
            random_patch(w, &mut r, BlockPos::new(x, y, z), &|_, _| s, &cfg, Placer::Simple);
        }
    }
    for spec in NETHER_ORES.iter() {
        f(&mut r, 7);
        run_ore(w, &mut r, origin, spec);
    }
    // VEGETAL_DECORATION (8).
    match bio {
        CRIMSON_FOREST | WARPED_FOREST => {
            let warped = bio == WARPED_FOREST;
            f(&mut r, 8);
            multilayer(w, &mut r, origin, 8, &mut |w, r, p| {
                huge_fungus(w, r, p, warped, false);
            });
            f(&mut r, 8);
            let pick: &dyn Fn(&mut JavaRandom) -> BlockStateId = if warped {
                &|r: &mut JavaRandom| {
                    let v = r.next_int_bounded(100);
                    st(if v < 85 {
                        "warped_roots"
                    } else if v < 86 {
                        "crimson_roots"
                    } else if v < 99 {
                        "warped_fungus"
                    } else {
                        "crimson_fungus"
                    })
                }
            } else {
                &|r: &mut JavaRandom| {
                    let v = r.next_int_bounded(99);
                    st(if v < 87 {
                        "crimson_roots"
                    } else if v < 98 {
                        "crimson_fungus"
                    } else {
                        "warped_fungus"
                    })
                }
            };
            multilayer(w, &mut r, origin, 6, &mut |w, r, p| nylium_vegetation(w, r, p, pick));
            if warped {
                f(&mut r, 8);
                let sp = st("nether_sprouts");
                multilayer(w, &mut r, origin, 4, &mut |w, r, p| nylium_vegetation(w, r, p, &|_| sp));
                f(&mut r, 8);
                for _ in 0..10 {
                    let x = origin.x + r.next_int_bounded(16);
                    let z = origin.z + r.next_int_bounded(16);
                    let y = r.next_int_bounded(128);
                    let p = BlockPos::new(x, y, z);
                    let below = name(w.get_block(p.down()));
                    if is_air(w.get_block(p)) && (below == "warped_nylium" || below == "warped_wart_block") {
                        let len = 1 + r.next_int_bounded(8);
                        twisting(w, &mut r, p, len);
                    }
                }
            } else {
                f(&mut r, 8);
                for _ in 0..10 {
                    let x = origin.x + r.next_int_bounded(16);
                    let z = origin.z + r.next_int_bounded(16);
                    let y = r.next_int_bounded(128);
                    let p = BlockPos::new(x, y, z);
                    let above = w.get_block(p.up());
                    if is_air(w.get_block(p)) && (above == c.netherrack || above == c.nether_wart_block) {
                        let len = 1 + r.next_int_bounded(8);
                        weeping(w, &mut r, p, len);
                    }
                }
            }
        }
        _ => {}
    }
}
