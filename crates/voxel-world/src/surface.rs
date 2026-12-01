//! Surface builders 1.16.5 : DEFAULT (herbe/terre, sable+grès, gravier sous l'eau, glace),
//! montagnes, savane fracturée, taïga géante (podzol), marais, badlands (bandes de terracotta,
//! plateaux boisés, cheminées érodées), océan gelé (icebergs de surface), Nether (désert,
//! forêts carmin/biscornues, vallée des âmes, deltas de basalte).
use crate::biome::{self, Surface};
use crate::blocks::{b, is_air, st};
use crate::noise::{PerlinNoise, PerlinSimplexNoise};
use crate::rng::JavaRandom;
use voxel_core::chunk::Chunk;
use voxel_core::BlockStateId;

/// Bruits des surface builders, dérivés de la graine du monde (`initNoise(seed)`).
pub struct Surfaces {
    clay_bands: [BlockStateId; 64],
    clay_band_offset: PerlinSimplexNoise,
    pillar: PerlinSimplexNoise,
    pillar_roof: PerlinSimplexNoise,
    iceberg: PerlinSimplexNoise,
    iceberg_roof: PerlinSimplexNoise,
    nether_deco: PerlinNoise,
    nether_forest: PerlinNoise,
    capped: [PerlinNoise; 3],
    pub sea_level: i32,
}

impl Surfaces {
    pub fn new(seed: i64, sea_level: i32) -> Self {
        let c = b();
        // BadlandsSurfaceBuilder.generateBands
        let mut bands = [c.terracotta; 64];
        let mut r = JavaRandom::new(seed);
        let clay_band_offset = PerlinSimplexNoise::new(&mut r, &[0]);
        let mut i = 0;
        while i < 64 {
            i += r.next_int_bounded(5) + 1;
            if i < 64 {
                bands[i as usize] = c.orange_terracotta;
            }
            i += 1;
        }
        for (state, extra) in [(c.yellow_terracotta, 1), (c.brown_terracotta, 2), (c.red_terracotta, 1)] {
            let n = r.next_int_bounded(4) + 2;
            for _ in 0..n {
                let k = r.next_int_bounded(3) + extra;
                let l = r.next_int_bounded(64);
                let mut m = 0;
                while l + m < 64 && m < k {
                    bands[(l + m) as usize] = state;
                    m += 1;
                }
            }
        }
        let l = r.next_int_bounded(3) + 3;
        let mut m = 0;
        for _ in 0..l {
            m += r.next_int_bounded(16) + 4;
            if m < 64 {
                bands[m as usize] = c.white_terracotta;
                if m > 1 && r.next_bool() {
                    bands[(m - 1) as usize] = c.light_gray_terracotta;
                }
                if m < 63 && r.next_bool() {
                    bands[(m + 1) as usize] = c.light_gray_terracotta;
                }
            }
        }
        let mut r = JavaRandom::new(seed);
        let pillar = PerlinSimplexNoise::new(&mut r, &[-3, -2, -1, 0]);
        let pillar_roof = PerlinSimplexNoise::new(&mut r, &[0]);
        let mut r = JavaRandom::new(seed);
        let iceberg = PerlinSimplexNoise::new(&mut r, &[-3, -2, -1, 0]);
        let iceberg_roof = PerlinSimplexNoise::new(&mut r, &[0]);
        let nether_deco = PerlinNoise::from_range(&mut JavaRandom::new(seed), -3, 0);
        let nether_forest = PerlinNoise::from_range(&mut JavaRandom::new(seed), 0, 0);
        let mut r = JavaRandom::new(seed.wrapping_add(17));
        let capped =
            [PerlinNoise::from_range(&mut r, -4, 0), PerlinNoise::from_range(&mut r, -4, 0), PerlinNoise::from_range(&mut r, -4, 0)];
        Self {
            clay_bands: bands,
            clay_band_offset,
            pillar,
            pillar_roof,
            iceberg,
            iceberg_roof,
            nether_deco,
            nether_forest,
            capped,
            sea_level,
        }
    }

    fn band(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        let i = (self.clay_band_offset.get_value(x as f64 / 512.0, z as f64 / 512.0, false) * 2.0).round() as i32;
        self.clay_bands[(y + i + 64).rem_euclid(64) as usize]
    }

    /// Applique le surface builder du biome `bio` à la colonne (x, z monde), depuis `height` vers le bas.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &self,
        c: &mut Chunk,
        r: &mut JavaRandom,
        bio: i32,
        x: i32,
        z: i32,
        height: i32,
        noise: f64,
        def: BlockStateId,
        fluid: BlockStateId,
    ) {
        let k = b();
        match biome::surface(bio) {
            Surface::Default(t, u, w) => self.default(c, r, bio, x, z, height, noise, def, fluid, st(t), st(u), st(w)),
            Surface::Mountain => {
                if noise > 1.0 {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.stone, k.stone, k.gravel)
                } else {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.grass_block, k.dirt, k.gravel)
                }
            }
            Surface::GravellyMountain => {
                if !(-1.0..=2.0).contains(&noise) {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.gravel, k.gravel, k.gravel)
                } else if noise > 1.0 {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.stone, k.stone, k.gravel)
                } else {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.grass_block, k.dirt, k.gravel)
                }
            }
            Surface::ShatteredSavanna => {
                if noise > 1.75 {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.stone, k.stone, k.gravel)
                } else if noise > -0.5 {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.coarse_dirt, k.dirt, k.gravel)
                } else {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.grass_block, k.dirt, k.gravel)
                }
            }
            Surface::GiantTreeTaiga => {
                if noise > 1.75 {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.coarse_dirt, k.dirt, k.gravel)
                } else if noise > -0.95 {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.podzol, k.dirt, k.gravel)
                } else {
                    self.default(c, r, bio, x, z, height, noise, def, fluid, k.grass_block, k.dirt, k.gravel)
                }
            }
            Surface::Swamp => {
                let d = biome::biome_info_noise(x as f64 * 0.25, z as f64 * 0.25);
                if d > 0.0 {
                    let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
                    let mut m = height;
                    while m >= 0 {
                        let s = c.get(lx, m, lz);
                        if !is_air(s) {
                            if m == 62 && s != fluid {
                                c.set_raw(lx, m, lz, fluid);
                            }
                            break;
                        }
                        m -= 1;
                    }
                }
                self.default(c, r, bio, x, z, height, noise, def, fluid, k.grass_block, k.dirt, k.gravel)
            }
            Surface::Badlands | Surface::WoodedBadlands | Surface::ErodedBadlands => {
                self.badlands(c, r, bio, x, z, height, noise, def, fluid)
            }
            Surface::FrozenOcean => self.frozen_ocean(c, r, bio, x, z, height, noise, def, fluid),
            Surface::Nether => self.nether(c, r, x, z, noise, def, fluid),
            Surface::NetherForest(t, u, w) => self.nether_forest(c, r, x, z, noise, def, fluid, st(t), st(u), st(w)),
            Surface::SoulSandValley => self.capped(c, r, x, z, noise, def, fluid, [k.soul_sand, k.soul_soil], k.gravel),
            Surface::BasaltDeltas => self.capped(c, r, x, z, noise, def, fluid, [k.basalt, k.blackstone], k.gravel),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn default(
        &self,
        c: &mut Chunk,
        r: &mut JavaRandom,
        bio: i32,
        x: i32,
        z: i32,
        height: i32,
        noise: f64,
        def: BlockStateId,
        fluid: BlockStateId,
        top0: BlockStateId,
        under0: BlockStateId,
        underwater: BlockStateId,
    ) {
        let k = b();
        let sea = self.sea_level;
        let mut top = top0;
        let mut under = under0;
        let mut i = -1;
        let j = (noise / 3.0 + 3.0 + r.next_double() * 0.25) as i32;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let mut m = height;
        while m >= 0 {
            let s = c.get(lx, m, lz);
            if is_air(s) {
                i = -1;
            } else if s == def {
                if i == -1 {
                    if j <= 0 {
                        top = 0;
                        under = def;
                    } else if m >= sea - 4 && m <= sea + 1 {
                        top = top0;
                        under = under0;
                    }
                    if m < sea && is_air(top) {
                        top = if biome::is_cold_at(bio, x, m, z) { k.ice } else { fluid };
                    }
                    i = j;
                    if m >= sea - 1 {
                        c.set_raw(lx, m, lz, top);
                    } else if m < sea - 7 - j {
                        top = 0;
                        under = def;
                        c.set_raw(lx, m, lz, underwater);
                    } else {
                        c.set_raw(lx, m, lz, under);
                    }
                } else if i > 0 {
                    i -= 1;
                    c.set_raw(lx, m, lz, under);
                    if i == 0 && under == k.sand && j > 1 {
                        i = r.next_int_bounded(4) + (m - 63).max(0);
                        under = k.sandstone;
                    }
                }
            }
            m -= 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn badlands(
        &self,
        c: &mut Chunk,
        r: &mut JavaRandom,
        bio: i32,
        x: i32,
        z: i32,
        height: i32,
        noise: f64,
        def: BlockStateId,
        _fluid: BlockStateId,
    ) {
        let k = b();
        let sea = self.sea_level;
        let kind = biome::surface(bio);
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let mut e = 0.0;
        let mut start = height;
        if kind == Surface::ErodedBadlands {
            let f = noise.abs().min(self.pillar.get_value(x as f64 * 0.25, z as f64 * 0.25, false) * 15.0);
            if f > 0.0 {
                let h = self.pillar_roof.get_value(x as f64 * 0.001953125, z as f64 * 0.001953125, false).abs();
                e = f * f * 2.5;
                let j = (h * 50.0).ceil() + 14.0;
                if e > j {
                    e = j;
                }
                e += 64.0;
            }
            start = height.max(e as i32 + 1);
        }
        let top = k.red_sand;
        let under0 = k.white_terracotta;
        let mut under = under0;
        let m = (noise / 3.0 + 3.0 + r.next_double() * 0.25) as i32;
        let bl = (noise / 3.0 * std::f64::consts::PI).cos() > 0.0;
        let mut n = -1;
        let mut bl2 = false;
        let mut o = 0;
        let mut p = start;
        while p >= 0 {
            if kind == Surface::ErodedBadlands || o < 15 {
                if kind == Surface::ErodedBadlands && is_air(c.get(lx, p, lz)) && p < e as i32 {
                    c.set_raw(lx, p, lz, def);
                }
                let s = c.get(lx, p, lz);
                if is_air(s) {
                    n = -1;
                } else if s == def {
                    if n == -1 {
                        bl2 = false;
                        if m <= 0 {
                            under = def;
                        } else if p >= sea - 4 && p <= sea + 1 {
                            under = under0;
                        }
                        n = m + (p - sea).max(0);
                        if p >= sea - 1 {
                            if kind == Surface::WoodedBadlands && p > 86 + m * 2 {
                                c.set_raw(lx, p, lz, if bl { k.coarse_dirt } else { k.grass_block });
                            } else if p > sea + 3 + m {
                                let band = if (64..=127).contains(&p) {
                                    if bl {
                                        k.terracotta
                                    } else {
                                        self.band(x, p, z)
                                    }
                                } else {
                                    k.orange_terracotta
                                };
                                c.set_raw(lx, p, lz, band);
                            } else {
                                c.set_raw(lx, p, lz, top);
                                bl2 = true;
                            }
                        } else {
                            let u = if crate::blocks::name(under).ends_with("terracotta") { k.orange_terracotta } else { under };
                            c.set_raw(lx, p, lz, u);
                        }
                    } else if n > 0 {
                        n -= 1;
                        c.set_raw(lx, p, lz, if bl2 { k.orange_terracotta } else { self.band(x, p, z) });
                    }
                    o += 1;
                }
            }
            p -= 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn frozen_ocean(
        &self,
        c: &mut Chunk,
        r: &mut JavaRandom,
        bio: i32,
        x: i32,
        z: i32,
        height: i32,
        noise: f64,
        def: BlockStateId,
        fluid: BlockStateId,
    ) {
        let k = b();
        let sea = self.sea_level;
        let mut d = 0.0;
        let mut e = 0.0;
        let f = biome::temperature_at(bio, x, 63, z);
        let g = noise.abs().min(self.iceberg.get_value(x as f64 * 0.1, z as f64 * 0.1, false) * 15.0);
        if g > 1.8 {
            let j = self.iceberg_roof.get_value(x as f64 * 0.09765625, z as f64 * 0.09765625, false).abs();
            d = g * g * 1.2;
            let kk = (j * 40.0).ceil() + 14.0;
            if d > kk {
                d = kk;
            }
            if f > 0.1 {
                d -= 2.0;
            }
            if d > 2.0 {
                e = sea as f64 - d - 7.0;
                d += sea as f64;
            } else {
                d = 0.0;
            }
        }
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let (top0, under0) = (k.grass_block, k.dirt);
        let (mut top, mut under) = (top0, under0);
        let n = (noise / 3.0 + 3.0 + r.next_double() * 0.25) as i32;
        let mut o = 0;
        let mut p = -1;
        let rr = 2 + r.next_int_bounded(4);
        let s = sea + 18 + r.next_int_bounded(10);
        let mut t = height.max(d as i32 + 1);
        while t >= 0 {
            let cur = c.get(lx, t, lz);
            // Deux branches identiques comme vanilla : le tirage aléatoire diffère.
            #[allow(clippy::if_same_then_else)]
            if is_air(cur) && t < d as i32 && r.next_double() > 0.01 {
                c.set_raw(lx, t, lz, k.packed_ice);
            } else if crate::blocks::is_water(cur) && t > e as i32 && t < sea && e != 0.0 && r.next_double() > 0.15 {
                c.set_raw(lx, t, lz, k.packed_ice);
            }
            let bs = c.get(lx, t, lz);
            if is_air(bs) {
                p = -1;
            } else if bs == def {
                if p == -1 {
                    if n <= 0 {
                        top = 0;
                        under = def;
                    } else if t >= sea - 4 && t <= sea + 1 {
                        top = top0;
                        under = under0;
                    }
                    if t < sea && is_air(top) {
                        top = if biome::is_cold_at(bio, x, t, z) { k.ice } else { fluid };
                    }
                    p = n;
                    if t >= sea - 1 {
                        c.set_raw(lx, t, lz, top);
                    } else if t < sea - 7 - n {
                        top = 0;
                        under = def;
                        c.set_raw(lx, t, lz, k.gravel);
                    } else {
                        c.set_raw(lx, t, lz, under);
                    }
                } else if p > 0 {
                    p -= 1;
                    c.set_raw(lx, t, lz, under);
                }
            } else if bs == k.packed_ice && o <= rr && t > s {
                c.set_raw(lx, t, lz, k.snow_block);
                o += 1;
            }
            t -= 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn nether(&self, c: &mut Chunk, r: &mut JavaRandom, x: i32, z: i32, noise: f64, def: BlockStateId, fluid: BlockStateId) {
        let k = b();
        let i = self.sea_level;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let bl = self.nether_deco.get_value(x as f64 * 0.03125, z as f64 * 0.03125, 0.0) + r.next_double() * 0.2 > 0.0;
        let bl2 = self.nether_deco.get_value(x as f64 * 0.03125, 109.0, z as f64 * 0.03125) + r.next_double() * 0.2 > 0.0;
        let m = (noise / 3.0 + 3.0 + r.next_double() * 0.25) as i32;
        let mut n = -1;
        let mut top = def;
        let mut under = def;
        for o in (0..128).rev() {
            let s = c.get(lx, o, lz);
            if is_air(s) {
                n = -1;
            } else if s == def {
                if n == -1 {
                    let mut bl3 = false;
                    if m <= 0 {
                        bl3 = true;
                        under = def;
                    } else if o >= i - 4 && o <= i + 1 {
                        top = def;
                        under = def;
                        if bl2 {
                            top = k.gravel;
                            under = def;
                        }
                        if bl {
                            top = k.soul_sand;
                            under = k.soul_sand;
                        }
                    }
                    if o < i && bl3 {
                        top = fluid;
                    }
                    n = m;
                    c.set_raw(lx, o, lz, if o >= i - 1 { top } else { under });
                } else if n > 0 {
                    n -= 1;
                    c.set_raw(lx, o, lz, under);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn nether_forest(
        &self,
        c: &mut Chunk,
        r: &mut JavaRandom,
        x: i32,
        z: i32,
        noise: f64,
        def: BlockStateId,
        fluid: BlockStateId,
        top0: BlockStateId,
        under0: BlockStateId,
        alt: BlockStateId,
    ) {
        let sea = self.sea_level;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let d = self.nether_forest.get_value(x as f64 * 0.1, sea as f64, z as f64 * 0.1);
        let bl = d > 0.15 + r.next_double() * 0.35;
        let e = self.nether_forest.get_value(x as f64 * 0.1, 109.0, z as f64 * 0.1);
        let bl2 = e > 0.25 + r.next_double() * 0.9;
        let n = (noise / 3.0 + 3.0 + r.next_double() * 0.25) as i32;
        let mut o = -1;
        let mut under = under0;
        for p in (0..128).rev() {
            let mut top = top0;
            let s = c.get(lx, p, lz);
            if is_air(s) {
                o = -1;
            } else if s == def {
                if o == -1 {
                    let mut bl3 = false;
                    if n <= 0 {
                        bl3 = true;
                        under = under0;
                    }
                    if bl {
                        top = under0;
                    } else if bl2 {
                        top = alt;
                    }
                    if p < sea && bl3 {
                        top = fluid;
                    }
                    o = n;
                    c.set_raw(lx, p, lz, if p >= sea - 1 { top } else { under });
                } else if o > 0 {
                    o -= 1;
                    c.set_raw(lx, p, lz, under);
                }
            }
        }
    }

    /// `NetherCappedSurfaceBuilder` (vallée des âmes, deltas de basalte) : sols et plafonds.
    #[allow(clippy::too_many_arguments)]
    fn capped(
        &self,
        c: &mut Chunk,
        r: &mut JavaRandom,
        x: i32,
        z: i32,
        noise: f64,
        def: BlockStateId,
        fluid: BlockStateId,
        states: [BlockStateId; 2],
        patch: BlockStateId,
    ) {
        let i = self.sea_level + 1;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let l = (noise / 3.0 + 3.0 + r.next_double() * 0.25) as i32;
        let m = (noise / 3.0 + 3.0 + r.next_double() * 0.25) as i32;
        let bl = self.capped[2].get_value(x as f64 * 0.03, 109.0, z as f64 * 0.03) * 75.0 + r.next_double() > 0.0;
        let pick = |n0: &PerlinNoise, n1: &PerlinNoise| {
            if n0.get_value(x as f64, i as f64, z as f64) >= n1.get_value(x as f64, i as f64 + 7.0, z as f64) {
                states[0]
            } else {
                states[1]
            }
        };
        let ceil = pick(&self.capped[1], &self.capped[0]);
        let floor = pick(&self.capped[0], &self.capped[1]);
        let mut above = c.get(lx, 127, lz);
        for n in (0..127).rev() {
            let cur = c.get(lx, n, lz);
            if above == def && (is_air(cur) || cur == fluid) {
                for y in n + 1..n + 1 + l {
                    if c.get(lx, y, lz) != def {
                        break;
                    }
                    c.set_raw(lx, y, lz, ceil);
                }
            }
            if (is_air(above) || above == fluid) && cur == def {
                let mut y = n;
                let mut o = 0;
                while o < m && c.get(lx, y, lz) == def {
                    c.set_raw(lx, y, lz, if bl && n >= i - 4 && n <= i + 1 { patch } else { floor });
                    y -= 1;
                    o += 1;
                }
            }
            above = cur;
        }
    }
}
