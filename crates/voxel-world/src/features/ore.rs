//! Filons (`OreFeature`, 1.16.5) et distributions vanilla (range/squared/count, depth_average).
use super::{height, Heightmap, TreeWorld};
use crate::blocks::{b, is_air, is_base_stone, is_nether_stone, st};
use crate::rng::{floor, mth_sin, JavaRandom};
use voxel_core::{BlockPos, BlockStateId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// stone, granite, diorite, andesite.
    NaturalStone,
    Netherrack,
    /// netherrack, basalt, blackstone.
    NetherStone,
}

impl Target {
    fn test(self, s: BlockStateId) -> bool {
        match self {
            Target::NaturalStone => is_base_stone(s),
            Target::Netherrack => s == b().netherrack,
            Target::NetherStone => is_nether_stone(s),
        }
    }
}

/// `OreFeature.place` ; `no_surface` : variante `NO_SURFACE_ORE` (débris antiques).
pub fn place_ore(
    w: &mut dyn TreeWorld,
    r: &mut JavaRandom,
    pos: BlockPos,
    size: i32,
    state: BlockStateId,
    target: Target,
    no_surface: bool,
) -> bool {
    if no_surface {
        return place_no_surface(w, r, pos, size, state, target);
    }
    let f = r.next_float() * std::f32::consts::PI;
    let g = size as f32 / 8.0;
    let i = ((size as f32 / 16.0 * 2.0 + 1.0) / 2.0).ceil() as i32;
    let d = pos.x as f64 + (f as f64).sin() * g as f64;
    let e = pos.x as f64 - (f as f64).sin() * g as f64;
    let h = pos.z as f64 + (f as f64).cos() * g as f64;
    let j = pos.z as f64 - (f as f64).cos() * g as f64;
    let l = (pos.y + r.next_int_bounded(3) - 2) as f64;
    let m = (pos.y + r.next_int_bounded(3) - 2) as f64;
    let gc = g.ceil() as i32;
    let n = pos.x - gc - i;
    let o = pos.y - 2 - i;
    let p = pos.z - gc - i;
    let q = 2 * (gc + i);
    let rr = 2 * (2 + i);
    for s in n..=n + q {
        for t in p..=p + q {
            if o <= height(w, Heightmap::OceanFloor, s, t) {
                return do_place(w, r, size, state, target, [d, e, h, j, l, m], n, o, p, q, rr);
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn do_place(
    w: &mut dyn TreeWorld,
    r: &mut JavaRandom,
    size: i32,
    state: BlockStateId,
    target: Target,
    c: [f64; 6],
    j: i32,
    k: i32,
    l: i32,
    m: i32,
    n: i32,
) -> bool {
    let [d, e, f, g, h, i] = c;
    let mut placed = 0;
    let (mu, nu) = (m as usize + 1, n as usize + 1);
    let mut bits = vec![false; mu * nu * mu + mu * nu + mu + 1];
    let sz = size as usize;
    let mut ds = vec![0f64; sz * 4];
    for p in 0..sz {
        let q = p as f32 / size as f32;
        let rr = d + q as f64 * (e - d);
        let s = h + q as f64 * (i - h);
        let t = f + q as f64 * (g - f);
        let u = r.next_double() * size as f64 / 16.0;
        let v = (((mth_sin(std::f32::consts::PI * q) + 1.0) as f64) * u + 1.0) / 2.0;
        ds[p * 4] = rr;
        ds[p * 4 + 1] = s;
        ds[p * 4 + 2] = t;
        ds[p * 4 + 3] = v;
    }
    for p in 0..sz.saturating_sub(1) {
        if ds[p * 4 + 3] > 0.0 {
            for q in p + 1..sz {
                if ds[q * 4 + 3] > 0.0 {
                    let a = ds[p * 4] - ds[q * 4];
                    let bb = ds[p * 4 + 1] - ds[q * 4 + 1];
                    let cc = ds[p * 4 + 2] - ds[q * 4 + 2];
                    let dd = ds[p * 4 + 3] - ds[q * 4 + 3];
                    if dd * dd > a * a + bb * bb + cc * cc {
                        if dd > 0.0 {
                            ds[q * 4 + 3] = -1.0;
                        } else {
                            ds[p * 4 + 3] = -1.0;
                        }
                    }
                }
            }
        }
    }
    for q in 0..sz {
        let u = ds[q * 4 + 3];
        if u < 0.0 {
            continue;
        }
        let (v, x, y) = (ds[q * 4], ds[q * 4 + 1], ds[q * 4 + 2]);
        let z0 = floor(v - u).max(j);
        let aa = floor(x - u).max(k);
        let ab = floor(y - u).max(l);
        let ac = floor(v + u).max(z0);
        let ad = floor(x + u).max(aa);
        let ae = floor(y + u).max(ab);
        for af in z0..=ac {
            let ag = (af as f64 + 0.5 - v) / u;
            if ag * ag >= 1.0 {
                continue;
            }
            for ah in aa..=ad {
                let ai = (ah as f64 + 0.5 - x) / u;
                if ag * ag + ai * ai >= 1.0 {
                    continue;
                }
                for aj in ab..=ae {
                    let ak = (aj as f64 + 0.5 - y) / u;
                    if ag * ag + ai * ai + ak * ak < 1.0 {
                        let al = (af - j) as usize + (ah - k) as usize * mu + (aj - l) as usize * mu * nu;
                        if al < bits.len() && !bits[al] {
                            bits[al] = true;
                            let p = BlockPos::new(af, ah, aj);
                            if (0..256).contains(&ah) && target.test(w.get_block(p)) {
                                w.set_block(p, state);
                                placed += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    placed > 0
}

/// `NoSurfaceOreFeature` : blocs isolés autour du point, jamais exposés à l'air.
fn place_no_surface(w: &mut dyn TreeWorld, r: &mut JavaRandom, pos: BlockPos, size: i32, state: BlockStateId, target: Target) -> bool {
    let i = r.next_int_bounded(size + 1);
    for _ in 0..i {
        let s = size.min(r.next_int_bounded(size + 1) + 1);
        let dx = r.next_int_bounded(s) - r.next_int_bounded(s);
        let dy = r.next_int_bounded(s) - r.next_int_bounded(s);
        let dz = r.next_int_bounded(s) - r.next_int_bounded(s);
        let p = pos.offset(dx, dy, dz);
        if target.test(w.get_block(p)) {
            let exposed = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
                .iter()
                .any(|&(a, b, c)| is_air(w.get_block(p.offset(a, b, c))));
            if !exposed {
                w.set_block(p, state);
            }
        }
    }
    true
}

/// Distribution verticale des filons.
#[derive(Clone, Copy)]
pub enum Range {
    /// y = nextInt(max - top) + bottom.
    Uniform { bottom: i32, top: i32, max: i32 },
    /// y = nextInt(spread) + nextInt(spread) - spread + baseline.
    DepthAverage { baseline: i32, spread: i32 },
}

/// Filon décoré : `.range(..).squared().count(n)` vanilla.
pub struct OreSpec {
    pub state: &'static str,
    pub size: i32,
    pub count: i32,
    pub range: Range,
    pub target: Target,
    pub no_surface: bool,
}

pub fn run_ore(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, spec: &OreSpec) {
    let state = st(spec.state);
    for _ in 0..spec.count {
        let x = r.next_int_bounded(16) + origin.x;
        let z = r.next_int_bounded(16) + origin.z;
        let y = match spec.range {
            Range::Uniform { bottom, top, max } => r.next_int_bounded(max - top) + bottom,
            Range::DepthAverage { baseline, spread } => r.next_int_bounded(spread) + r.next_int_bounded(spread) - spread + baseline,
        };
        place_ore(w, r, BlockPos::new(x, y, z), spec.size, state, spec.target, spec.no_surface);
    }
}

const fn u(max: i32) -> Range {
    Range::Uniform { bottom: 0, top: 0, max }
}

/// `addDefaultUndergroundVariety` (terre, gravier, granite, diorite, andésite).
pub const UNDERGROUND_VARIETY: [OreSpec; 5] = [
    OreSpec { state: "dirt", size: 33, count: 10, range: u(256), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "gravel", size: 33, count: 8, range: u(256), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "granite", size: 33, count: 10, range: u(80), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "diorite", size: 33, count: 10, range: u(80), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "andesite", size: 33, count: 10, range: u(80), target: Target::NaturalStone, no_surface: false },
];

/// `addDefaultOres` (charbon, fer, or, redstone, diamant, lapis).
pub const DEFAULT_ORES: [OreSpec; 6] = [
    OreSpec { state: "coal_ore", size: 17, count: 20, range: u(128), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "iron_ore", size: 9, count: 20, range: u(64), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "gold_ore", size: 9, count: 2, range: u(32), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "redstone_ore", size: 8, count: 8, range: u(16), target: Target::NaturalStone, no_surface: false },
    OreSpec { state: "diamond_ore", size: 8, count: 1, range: u(16), target: Target::NaturalStone, no_surface: false },
    OreSpec {
        state: "lapis_ore",
        size: 7,
        count: 1,
        range: Range::DepthAverage { baseline: 16, spread: 16 },
        target: Target::NaturalStone,
        no_surface: false,
    },
];

/// `addExtraGold` (badlands) : or entre y=32 et y=79.
pub const BADLANDS_GOLD: OreSpec = OreSpec {
    state: "gold_ore",
    size: 9,
    count: 20,
    range: Range::Uniform { bottom: 32, top: 32, max: 80 },
    target: Target::NaturalStone,
    no_surface: false,
};

/// Pierre infestée (montagnes).
pub const INFESTED: OreSpec =
    OreSpec { state: "infested_stone", size: 9, count: 7, range: u(64), target: Target::NaturalStone, no_surface: false };

/// `EmeraldOreFeature` + décorateur `EMERALD_ORE` : 3 à 8 blocs isolés entre y=4 et y=31.
pub fn emeralds(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos) {
    let n = 3 + r.next_int_bounded(6);
    let em = st("emerald_ore");
    for _ in 0..n {
        let x = r.next_int_bounded(16) + origin.x;
        let y = r.next_int_bounded(28) + 4;
        let z = r.next_int_bounded(16) + origin.z;
        let p = BlockPos::new(x, y, z);
        if w.get_block(p) == b().stone {
            w.set_block(p, em);
        }
    }
}

/// Minerais du Nether 1.16.5 (quartz, or, magma, gravier, blackstone, débris antiques).
pub const NETHER_ORES: [OreSpec; 7] = [
    OreSpec {
        state: "nether_quartz_ore",
        size: 14,
        count: 16,
        range: Range::Uniform { bottom: 10, top: 20, max: 128 },
        target: Target::Netherrack,
        no_surface: false,
    },
    OreSpec {
        state: "nether_gold_ore",
        size: 10,
        count: 10,
        range: Range::Uniform { bottom: 10, top: 20, max: 128 },
        target: Target::Netherrack,
        no_surface: false,
    },
    OreSpec {
        state: "magma_block",
        size: 33,
        count: 4,
        range: Range::Uniform { bottom: 27, top: 0, max: 10 },
        target: Target::Netherrack,
        no_surface: false,
    },
    OreSpec {
        state: "gravel",
        size: 33,
        count: 2,
        range: Range::Uniform { bottom: 5, top: 0, max: 37 },
        target: Target::Netherrack,
        no_surface: false,
    },
    OreSpec {
        state: "blackstone",
        size: 33,
        count: 2,
        range: Range::Uniform { bottom: 5, top: 10, max: 37 },
        target: Target::Netherrack,
        no_surface: false,
    },
    OreSpec {
        state: "ancient_debris",
        size: 3,
        count: 1,
        range: Range::DepthAverage { baseline: 16, spread: 8 },
        target: Target::NetherStone,
        no_surface: true,
    },
    OreSpec {
        state: "ancient_debris",
        size: 2,
        count: 1,
        range: Range::Uniform { bottom: 8, top: 16, max: 128 },
        target: Target::NetherStone,
        no_surface: true,
    },
];
