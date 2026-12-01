//! Pile de `Layer` des biomes de l'Overworld 1.16.5 (`Layers.getDefaultLayer`, biomeSize 4,
//! riverSize 4, non legacy). Chaque couche est évaluée sur une région rectangulaire à partir
//! de la région nécessaire de son parent (équivalent au `LazyArea` vanilla, sans cache).
//! Résolution de sortie : 1 cellule = 4x4 blocs (coordonnées « quart » = bloc >> 2).
use crate::biome::{self, id::*, is_ocean, is_shallow_ocean};
use crate::noise::ImprovedNoise;
use crate::rng::{lcg_next, JavaRandom};
use std::sync::Arc;

fn mix_seed(seed: i64, salt: i64) -> i64 {
    let mut n = lcg_next(salt, salt);
    n = lcg_next(n, salt);
    n = lcg_next(n, salt);
    let mut o = lcg_next(seed, n);
    o = lcg_next(o, n);
    lcg_next(o, n)
}

struct Ctx {
    seed: i64,
    rval: i64,
}

impl Ctx {
    #[inline]
    fn init(&mut self, x: i32, z: i32) {
        let mut l = self.seed;
        l = lcg_next(l, x as i64);
        l = lcg_next(l, z as i64);
        l = lcg_next(l, x as i64);
        l = lcg_next(l, z as i64);
        self.rval = l;
    }
    #[inline]
    fn next(&mut self, bound: i32) -> i32 {
        let i = (self.rval >> 24).rem_euclid(bound as i64) as i32;
        self.rval = lcg_next(self.rval, self.seed);
        i
    }
    #[inline]
    fn pick2(&mut self, a: i32, b: i32) -> i32 {
        if self.next(2) == 0 {
            a
        } else {
            b
        }
    }
    #[inline]
    fn pick4(&mut self, a: i32, b: i32, c: i32, d: i32) -> i32 {
        match self.next(4) {
            0 => a,
            1 => b,
            2 => c,
            _ => d,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Island,
    Ocean,
    Zoom,
    ZoomFuzzy,
    AddIsland,
    RemoveTooMuchOcean,
    AddSnow,
    CoolWarm,
    HeatIce,
    Special,
    AddMushroom,
    DeepOcean,
    RiverInit,
    BiomeInit,
    RareLarge,
    BiomeEdge,
    RegionHills,
    RareSpot,
    Shore,
    Smooth,
    River,
    RiverMixer,
    OceanMixer,
}

struct Layer {
    kind: Kind,
    seed: i64,
    parent: Option<Arc<Layer>>,
    parent2: Option<Arc<Layer>>,
    noise: Option<Arc<ImprovedNoise>>,
}

/// Grille de valeurs (row-major, z puis x).
struct Grid {
    x: i32,
    z: i32,
    w: usize,
    v: Vec<i32>,
}

impl Grid {
    #[inline]
    fn at(&self, x: i32, z: i32) -> i32 {
        self.v[(z - self.z) as usize * self.w + (x - self.x) as usize]
    }
}

impl Layer {
    fn get(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let mut ctx = Ctx { seed: self.seed, rval: 0 };
        let mut out = Vec::with_capacity(w * h);
        let parent = || self.parent.as_ref().expect("couche sans parent");
        match self.kind {
            Kind::Island => {
                for oz in 0..h as i32 {
                    for ox in 0..w as i32 {
                        let (px, pz) = (x + ox, z + oz);
                        ctx.init(px, pz);
                        out.push(if (px == 0 && pz == 0) || ctx.next(10) == 0 { 1 } else { 0 });
                    }
                }
            }
            Kind::Ocean => {
                let n = self.noise.as_ref().expect("bruit océan");
                for oz in 0..h as i32 {
                    for ox in 0..w as i32 {
                        let d = n.noise((x + ox) as f64 / 8.0, (z + oz) as f64 / 8.0, 0.0, 0.0, 0.0);
                        out.push(if d > 0.4 {
                            WARM_OCEAN
                        } else if d > 0.2 {
                            LUKEWARM_OCEAN
                        } else if d < -0.4 {
                            FROZEN_OCEAN
                        } else if d < -0.2 {
                            COLD_OCEAN
                        } else {
                            OCEAN
                        });
                    }
                }
            }
            Kind::Zoom | Kind::ZoomFuzzy => {
                let px0 = x >> 1;
                let pz0 = z >> 1;
                let pw = (((x + w as i32) >> 1) - px0 + 1) as usize;
                let ph = (((z + h as i32) >> 1) - pz0 + 1) as usize;
                let p = Grid { x: px0, z: pz0, w: pw, v: parent().get(px0, pz0, pw, ph) };
                for oz in 0..h as i32 {
                    for ox in 0..w as i32 {
                        let (cx, cz) = (x + ox, z + oz);
                        let a = p.at(cx >> 1, cz >> 1);
                        ctx.init(cx >> 1 << 1, cz >> 1 << 1);
                        let (j, k) = (cx & 1, cz & 1);
                        if j == 0 && k == 0 {
                            out.push(a);
                            continue;
                        }
                        let l = p.at(cx >> 1, (cz + 1) >> 1);
                        let m = ctx.pick2(a, l);
                        if j == 0 && k == 1 {
                            out.push(m);
                            continue;
                        }
                        let n = p.at((cx + 1) >> 1, cz >> 1);
                        let o = ctx.pick2(a, n);
                        if j == 1 && k == 0 {
                            out.push(o);
                            continue;
                        }
                        let q = p.at((cx + 1) >> 1, (cz + 1) >> 1);
                        out.push(if self.kind == Kind::ZoomFuzzy { ctx.pick4(a, n, l, q) } else { mode_or_random(&mut ctx, a, n, l, q) });
                    }
                }
            }
            Kind::AddSnow | Kind::Special | Kind::RiverInit | Kind::BiomeInit | Kind::RareLarge | Kind::RareSpot => {
                let p = parent().get(x, z, w, h);
                for oz in 0..h as i32 {
                    for ox in 0..w as i32 {
                        ctx.init(x + ox, z + oz);
                        let v = p[oz as usize * w + ox as usize];
                        out.push(self.apply_c1(&mut ctx, v));
                    }
                }
            }
            Kind::RiverMixer => {
                let a = parent().get(x, z, w, h);
                let b = self.parent2.as_ref().expect("rivières").get(x, z, w, h);
                for i in 0..w * h {
                    let (bi, ri) = (a[i], b[i]);
                    out.push(if is_ocean(bi) {
                        bi
                    } else if ri == RIVER {
                        if bi == SNOWY_TUNDRA {
                            FROZEN_RIVER
                        } else if bi != MUSHROOM_FIELDS && bi != MUSHROOM_FIELD_SHORE {
                            ri & 255
                        } else {
                            MUSHROOM_FIELD_SHORE
                        }
                    } else {
                        bi
                    });
                }
            }
            Kind::OceanMixer => {
                let a = Grid { x: x - 8, z: z - 8, w: w + 16, v: parent().get(x - 8, z - 8, w + 16, h + 16) };
                let b = self.parent2.as_ref().expect("océans").get(x, z, w, h);
                for oz in 0..h as i32 {
                    for ox in 0..w as i32 {
                        let (cx, cz) = (x + ox, z + oz);
                        let i = a.at(cx, cz);
                        let j = b[oz as usize * w + ox as usize];
                        out.push(ocean_mix(&a, cx, cz, i, j));
                    }
                }
            }
            _ => {
                // Transformations à voisinage (offset 1) : Castle, Bishop, RegionHills.
                let p = Grid { x: x - 1, z: z - 1, w: w + 2, v: parent().get(x - 1, z - 1, w + 2, h + 2) };
                let p2 = if self.kind == Kind::RegionHills { Some(self.parent2.as_ref().expect("collines").get(x, z, w, h)) } else { None };
                for oz in 0..h as i32 {
                    for ox in 0..w as i32 {
                        let (cx, cz) = (x + ox, z + oz);
                        ctx.init(cx, cz);
                        let c = p.at(cx, cz);
                        let v = match self.kind {
                            Kind::AddIsland | Kind::AddMushroom => {
                                let i = p.at(cx - 1, cz + 1);
                                let j = p.at(cx + 1, cz + 1);
                                let k = p.at(cx + 1, cz - 1);
                                let l = p.at(cx - 1, cz - 1);
                                if self.kind == Kind::AddIsland {
                                    add_island(&mut ctx, i, j, k, l, c)
                                } else if is_shallow_ocean(c)
                                    && is_shallow_ocean(l)
                                    && is_shallow_ocean(i)
                                    && is_shallow_ocean(k)
                                    && is_shallow_ocean(j)
                                    && ctx.next(100) == 0
                                {
                                    MUSHROOM_FIELDS
                                } else {
                                    c
                                }
                            }
                            Kind::RegionHills => {
                                let r = p2.as_ref().map(|v| v[oz as usize * w + ox as usize]).unwrap_or(0);
                                region_hills(&mut ctx, &p, cx, cz, c, r)
                            }
                            _ => {
                                let n = p.at(cx, cz - 1);
                                let e = p.at(cx + 1, cz);
                                let s = p.at(cx, cz + 1);
                                let wv = p.at(cx - 1, cz);
                                self.apply_castle(&mut ctx, n, e, s, wv, c)
                            }
                        };
                        out.push(v);
                    }
                }
            }
        }
        out
    }

    fn apply_c1(&self, ctx: &mut Ctx, v: i32) -> i32 {
        match self.kind {
            Kind::AddSnow => {
                if is_shallow_ocean(v) {
                    return v;
                }
                match ctx.next(6) {
                    0 => 4,
                    1 => 3,
                    _ => 1,
                }
            }
            Kind::Special => {
                if !is_shallow_ocean(v) && ctx.next(13) == 0 {
                    v | (((1 + ctx.next(15)) << 8) & 3840)
                } else {
                    v
                }
            }
            Kind::RiverInit => {
                if is_shallow_ocean(v) {
                    v
                } else {
                    ctx.next(299999) + 2
                }
            }
            Kind::BiomeInit => biome_init(ctx, v),
            Kind::RareLarge => {
                if ctx.next(10) == 0 && v == JUNGLE {
                    BAMBOO_JUNGLE
                } else {
                    v
                }
            }
            Kind::RareSpot => {
                if ctx.next(57) == 0 && v == PLAINS {
                    SUNFLOWER_PLAINS
                } else {
                    v
                }
            }
            _ => v,
        }
    }

    fn apply_castle(&self, ctx: &mut Ctx, n: i32, e: i32, s: i32, w: i32, c: i32) -> i32 {
        let so = is_shallow_ocean;
        match self.kind {
            Kind::RemoveTooMuchOcean => {
                if so(c) && so(n) && so(e) && so(w) && so(s) && ctx.next(2) == 0 {
                    1
                } else {
                    c
                }
            }
            Kind::CoolWarm => {
                if c == 1 && [n, e, w, s].iter().any(|&v| v == 3 || v == 4) {
                    2
                } else {
                    c
                }
            }
            Kind::HeatIce => {
                if c == 4 && [n, e, w, s].iter().any(|&v| v == 1 || v == 2) {
                    3
                } else {
                    c
                }
            }
            Kind::DeepOcean => {
                if so(c) {
                    let cnt = [n, e, w, s].iter().filter(|&&v| so(v)).count();
                    if cnt > 3 {
                        return match c {
                            WARM_OCEAN => DEEP_WARM_OCEAN,
                            LUKEWARM_OCEAN => DEEP_LUKEWARM_OCEAN,
                            COLD_OCEAN => DEEP_COLD_OCEAN,
                            FROZEN_OCEAN => DEEP_FROZEN_OCEAN,
                            _ => DEEP_OCEAN,
                        };
                    }
                }
                c
            }
            Kind::BiomeEdge => biome_edge(n, e, s, w, c),
            Kind::Shore => shore(n, e, s, w, c),
            Kind::Smooth => {
                let bl = e == w;
                let bl2 = n == s;
                if bl == bl2 {
                    if bl {
                        ctx.pick2(e, n)
                    } else {
                        c
                    }
                } else if bl {
                    e
                } else {
                    n
                }
            }
            Kind::River => {
                let f = |i: i32| if i >= 2 { 2 + (i & 1) } else { i };
                let i = f(c);
                if i == f(w) && i == f(n) && i == f(e) && i == f(s) {
                    -1
                } else {
                    RIVER
                }
            }
            _ => c,
        }
    }
}

fn mode_or_random(ctx: &mut Ctx, a: i32, b: i32, c: i32, d: i32) -> i32 {
    if b == c && c == d {
        return b;
    }
    if a == b && a == c {
        return a;
    }
    if a == b && a == d {
        return a;
    }
    if a == c && a == d {
        return a;
    }
    if a == b && c != d {
        return a;
    }
    if a == c && b != d {
        return a;
    }
    if a == d && b != c {
        return a;
    }
    if b == c && a != d {
        return b;
    }
    if b == d && a != c {
        return b;
    }
    if c == d && a != b {
        return c;
    }
    ctx.pick4(a, b, c, d)
}

fn add_island(ctx: &mut Ctx, i: i32, j: i32, k: i32, l: i32, m: i32) -> i32 {
    let so = is_shallow_ocean;
    if !so(m) || (so(l) && so(k) && so(i) && so(j)) {
        if !so(m) && (so(l) || so(i) || so(k) || so(j)) && ctx.next(5) == 0 {
            for v in [l, i, k, j] {
                if so(v) {
                    return if m == 4 { 4 } else { v };
                }
            }
        }
        return m;
    }
    let mut n = 1;
    let mut o = 1;
    for v in [l, k, i, j] {
        if !so(v) {
            let hit = ctx.next(n) == 0;
            n += 1;
            if hit {
                o = v;
            }
        }
    }
    if ctx.next(3) == 0 {
        o
    } else if o == 4 {
        4
    } else {
        m
    }
}

fn biome_init(ctx: &mut Ctx, v: i32) -> i32 {
    const WARM: [i32; 6] = [DESERT, DESERT, DESERT, SAVANNA, SAVANNA, PLAINS];
    const MEDIUM: [i32; 6] = [FOREST, DARK_FOREST, MOUNTAINS, PLAINS, BIRCH_FOREST, SWAMP];
    const COLD: [i32; 4] = [FOREST, MOUNTAINS, TAIGA, PLAINS];
    const ICE: [i32; 4] = [SNOWY_TUNDRA, SNOWY_TUNDRA, SNOWY_TUNDRA, SNOWY_TAIGA];
    let special = (v & 3840) >> 8;
    let v = v & !3840;
    if is_ocean(v) || v == MUSHROOM_FIELDS {
        return v;
    }
    match v {
        1 => {
            if special > 0 {
                if ctx.next(3) == 0 {
                    BADLANDS_PLATEAU
                } else {
                    WOODED_BADLANDS_PLATEAU
                }
            } else {
                WARM[ctx.next(6) as usize]
            }
        }
        2 => {
            if special > 0 {
                JUNGLE
            } else {
                MEDIUM[ctx.next(6) as usize]
            }
        }
        3 => {
            if special > 0 {
                GIANT_TREE_TAIGA
            } else {
                COLD[ctx.next(4) as usize]
            }
        }
        4 => ICE[ctx.next(4) as usize],
        _ => MUSHROOM_FIELDS,
    }
}

/// `Layers.isSame`.
fn is_same(a: i32, b: i32) -> bool {
    a == b || biome::category(a) == biome::category(b)
}

fn temp_category(b: i32) -> u8 {
    if biome::category(b) == biome::CAT_OCEAN {
        return 0;
    }
    let t = biome::base_temperature(b);
    if t < 0.2 {
        1
    } else if t < 1.0 {
        2
    } else {
        3
    }
}

fn valid_temperature_edge(a: i32, b: i32) -> bool {
    if is_same(a, b) {
        return true;
    }
    let (ta, tb) = (temp_category(a), temp_category(b));
    ta == tb || ta == 2 || tb == 2
}

fn biome_edge(i: i32, j: i32, k: i32, l: i32, m: i32) -> i32 {
    // checkEdge(mountains -> mountain_edge)
    if is_same(m, MOUNTAINS) {
        return if [i, j, l, k].iter().all(|&v| valid_temperature_edge(v, MOUNTAINS)) { m } else { MOUNTAIN_EDGE };
    }
    for (n, o) in [(WOODED_BADLANDS_PLATEAU, BADLANDS), (BADLANDS_PLATEAU, BADLANDS), (GIANT_TREE_TAIGA, TAIGA)] {
        if m == n {
            return if is_same(i, n) && is_same(j, n) && is_same(l, n) && is_same(k, n) { m } else { o };
        }
    }
    let nb = [i, j, l, k];
    if m == DESERT && nb.contains(&SNOWY_TUNDRA) {
        return WOODED_MOUNTAINS;
    }
    if m == SWAMP {
        if nb.iter().any(|&v| v == DESERT || v == SNOWY_TAIGA || v == SNOWY_TUNDRA) {
            return PLAINS;
        }
        if nb.iter().any(|&v| v == JUNGLE || v == BAMBOO_JUNGLE) {
            return JUNGLE_EDGE;
        }
    }
    m
}

fn region_hills(ctx: &mut Ctx, p: &Grid, x: i32, z: i32, i: i32, j: i32) -> i32 {
    let k = (j - 2) % 29;
    if !is_shallow_ocean(i) && j >= 2 && k == 1 {
        return biome::mutation(i).unwrap_or(i);
    }
    if ctx.next(3) == 0 || k == 0 {
        let mut l = i;
        if i == DESERT {
            l = DESERT_HILLS;
        } else if i == FOREST {
            l = WOODED_HILLS;
        } else if i == BIRCH_FOREST {
            l = BIRCH_FOREST_HILLS;
        } else if i == DARK_FOREST {
            l = PLAINS;
        } else if i == TAIGA {
            l = TAIGA_HILLS;
        } else if i == GIANT_TREE_TAIGA {
            l = GIANT_TREE_TAIGA_HILLS;
        } else if i == SNOWY_TAIGA {
            l = SNOWY_TAIGA_HILLS;
        } else if i == PLAINS {
            l = if ctx.next(3) == 0 { WOODED_HILLS } else { FOREST };
        } else if i == SNOWY_TUNDRA {
            l = SNOWY_MOUNTAINS;
        } else if i == JUNGLE {
            l = JUNGLE_HILLS;
        } else if i == BAMBOO_JUNGLE {
            l = BAMBOO_JUNGLE_HILLS;
        } else if i == OCEAN {
            l = DEEP_OCEAN;
        } else if i == LUKEWARM_OCEAN {
            l = DEEP_LUKEWARM_OCEAN;
        } else if i == COLD_OCEAN {
            l = DEEP_COLD_OCEAN;
        } else if i == FROZEN_OCEAN {
            l = DEEP_FROZEN_OCEAN;
        } else if i == MOUNTAINS {
            l = WOODED_MOUNTAINS;
        } else if i == SAVANNA {
            l = SAVANNA_PLATEAU;
        } else if is_same(i, WOODED_BADLANDS_PLATEAU) {
            l = BADLANDS;
        } else if (i == DEEP_OCEAN || i == DEEP_LUKEWARM_OCEAN || i == DEEP_COLD_OCEAN || i == DEEP_FROZEN_OCEAN) && ctx.next(3) == 0 {
            l = if ctx.next(2) == 0 { PLAINS } else { FOREST };
        }
        if k == 0 && l != i {
            l = biome::mutation(l).unwrap_or(i);
        }
        if l != i {
            let mut m = 0;
            for (dx, dz) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
                if is_same(p.at(x + dx, z + dz), i) {
                    m += 1;
                }
            }
            if m >= 3 {
                return l;
            }
        }
    }
    i
}

fn is_mesa(i: i32) -> bool {
    matches!(
        i,
        BADLANDS
            | WOODED_BADLANDS_PLATEAU
            | BADLANDS_PLATEAU
            | ERODED_BADLANDS
            | MODIFIED_WOODED_BADLANDS_PLATEAU
            | MODIFIED_BADLANDS_PLATEAU
    )
}

fn jungle_compatible(i: i32) -> bool {
    biome::category(i) == biome::CAT_JUNGLE || i == JUNGLE_EDGE || i == FOREST || i == TAIGA || is_ocean(i)
}

fn shore(n: i32, e: i32, s: i32, w: i32, c: i32) -> i32 {
    let nb = [n, e, s, w];
    let any_ocean = nb.iter().any(|&v| is_ocean(v));
    if c == MUSHROOM_FIELDS {
        if nb.iter().any(|&v| is_shallow_ocean(v)) {
            return MUSHROOM_FIELD_SHORE;
        }
    } else if biome::category(c) == biome::CAT_JUNGLE {
        if !nb.iter().all(|&v| jungle_compatible(v)) {
            return JUNGLE_EDGE;
        }
        if any_ocean {
            return BEACH;
        }
    } else if c != MOUNTAINS && c != WOODED_MOUNTAINS && c != MOUNTAIN_EDGE {
        if biome::is_snowy_precipitation(c) {
            if !is_ocean(c) && any_ocean {
                return SNOWY_BEACH;
            }
        } else if c != BADLANDS && c != WOODED_BADLANDS_PLATEAU {
            if !is_ocean(c) && c != RIVER && c != SWAMP && any_ocean {
                return BEACH;
            }
        } else if !any_ocean && !nb.iter().all(|&v| is_mesa(v)) {
            return DESERT;
        }
    } else if !is_ocean(c) && any_ocean {
        return STONE_SHORE;
    }
    c
}

fn ocean_mix(a: &Grid, x: i32, z: i32, i: i32, j: i32) -> i32 {
    if !is_ocean(i) {
        return i;
    }
    let mut m = -8;
    while m <= 8 {
        let mut n = -8;
        while n <= 8 {
            let o = a.at(x + m, z + n);
            if !is_ocean(o) {
                if j == WARM_OCEAN {
                    return LUKEWARM_OCEAN;
                }
                if j == FROZEN_OCEAN {
                    return COLD_OCEAN;
                }
            }
            n += 4;
        }
        m += 4;
    }
    if i == DEEP_OCEAN {
        match j {
            LUKEWARM_OCEAN => return DEEP_LUKEWARM_OCEAN,
            OCEAN => return DEEP_OCEAN,
            COLD_OCEAN => return DEEP_COLD_OCEAN,
            FROZEN_OCEAN => return DEEP_FROZEN_OCEAN,
            _ => {}
        }
    }
    j
}

/// Pile de couches de l'Overworld pour une graine.
#[derive(Clone)]
pub struct BiomeLayers {
    root: Arc<Layer>,
}

impl BiomeLayers {
    pub fn new(seed: i64) -> Self {
        let noise = Arc::new(ImprovedNoise::new(&mut JavaRandom::new(seed)));
        let mk = |kind: Kind, salt: i64, p: Option<Arc<Layer>>| {
            Arc::new(Layer { kind, seed: mix_seed(seed, salt), parent: p, parent2: None, noise: None })
        };
        let mk2 = |kind: Kind, salt: i64, p: Arc<Layer>, p2: Arc<Layer>| {
            Arc::new(Layer { kind, seed: mix_seed(seed, salt), parent: Some(p), parent2: Some(p2), noise: None })
        };
        let zoom_n = |base: i64, mut f: Arc<Layer>, n: i64| {
            for i in 0..n {
                f = mk(Kind::Zoom, base + i, Some(f));
            }
            f
        };
        let mut f = mk(Kind::Island, 1, None);
        f = mk(Kind::ZoomFuzzy, 2000, Some(f));
        f = mk(Kind::AddIsland, 1, Some(f));
        f = mk(Kind::Zoom, 2001, Some(f));
        f = mk(Kind::AddIsland, 2, Some(f));
        f = mk(Kind::AddIsland, 50, Some(f));
        f = mk(Kind::AddIsland, 70, Some(f));
        f = mk(Kind::RemoveTooMuchOcean, 2, Some(f));
        let mut f2 = Arc::new(Layer { kind: Kind::Ocean, seed: mix_seed(seed, 2), parent: None, parent2: None, noise: Some(noise) });
        f2 = zoom_n(2001, f2, 6);
        f = mk(Kind::AddSnow, 2, Some(f));
        f = mk(Kind::AddIsland, 3, Some(f));
        f = mk(Kind::CoolWarm, 2, Some(f));
        f = mk(Kind::HeatIce, 2, Some(f));
        f = mk(Kind::Special, 3, Some(f));
        f = mk(Kind::Zoom, 2002, Some(f));
        f = mk(Kind::Zoom, 2003, Some(f));
        f = mk(Kind::AddIsland, 4, Some(f));
        f = mk(Kind::AddMushroom, 5, Some(f));
        f = mk(Kind::DeepOcean, 4, Some(f));
        let mut f3 = mk(Kind::RiverInit, 100, Some(f.clone()));
        let mut f4 = mk(Kind::BiomeInit, 200, Some(f));
        f4 = mk(Kind::RareLarge, 1001, Some(f4));
        f4 = zoom_n(1000, f4, 2);
        f4 = mk(Kind::BiomeEdge, 1000, Some(f4));
        let f5 = zoom_n(1000, f3.clone(), 2);
        f4 = mk2(Kind::RegionHills, 1000, f4, f5);
        f3 = zoom_n(1000, f3, 2);
        f3 = zoom_n(1000, f3, 4);
        f3 = mk(Kind::River, 1, Some(f3));
        f3 = mk(Kind::Smooth, 1000, Some(f3));
        f4 = mk(Kind::RareSpot, 1001, Some(f4));
        for k in 0..4 {
            f4 = mk(Kind::Zoom, 1000 + k, Some(f4));
            if k == 0 {
                f4 = mk(Kind::AddIsland, 3, Some(f4));
            }
            if k == 1 {
                f4 = mk(Kind::Shore, 1000, Some(f4));
            }
        }
        f4 = mk(Kind::Smooth, 1000, Some(f4));
        f4 = mk2(Kind::RiverMixer, 100, f4, f3);
        f4 = mk2(Kind::OceanMixer, 100, f4, f2);
        Self { root: f4 }
    }

    /// Biomes (IDs vanilla) d'une région en coordonnées quart (bloc >> 2), row-major (z, x).
    pub fn region(&self, qx: i32, qz: i32, w: usize, h: usize) -> Vec<i32> {
        self.root.get(qx, qz, w, h)
    }

    pub fn at(&self, qx: i32, qz: i32) -> i32 {
        self.root.get(qx, qz, 1, 1)[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_region_consistent_and_varied() {
        let l = BiomeLayers::new(12345);
        let big = l.region(-40, -40, 80, 80);
        // Une sous-région doit être identique à la grande région (indépendance du découpage).
        let small = l.region(-3, 5, 7, 6);
        for z in 0..6 {
            for x in 0..7 {
                assert_eq!(small[z * 7 + x], big[(z + 45) * 80 + (x + 37)]);
            }
        }
        let mut distinct: Vec<i32> = big.clone();
        distinct.sort();
        distinct.dedup();
        assert!(distinct.len() >= 3, "biomes trop uniformes : {distinct:?}");
        assert!(big.iter().all(|&b| (0..=255).contains(&b) && voxel_core::registry().biome(b as u8).is_some()), "{distinct:?}");
    }
}
