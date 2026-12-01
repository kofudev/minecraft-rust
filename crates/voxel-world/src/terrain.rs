//! `NoiseChunkGenerator` 1.16.5 : colonnes de densité (min/max limit + main noise, depth/scale
//! des biomes pondérés 5x5, slides haut/bas, densité aléatoire), interpolation trilinéaire des
//! cellules (4x8x4 Overworld/Nether, 8x4x8 End), blocs de base, bedrock. Sources de biomes.
use crate::biome::{self, id};
use crate::layers::BiomeLayers;
use crate::noise::{wrap, NormalNoise, PerlinNoise, PerlinSimplexNoise, SimplexNoise};
use crate::rng::{clamped_lerp, lcg_next, lerp, JavaRandom};
use voxel_core::chunk::Chunk;
use voxel_core::{registry, BlockStateId, ChunkPos};

/// `NoiseSettings` + `NoiseGeneratorSettings` (valeurs vanilla 1.16.5).
#[derive(Clone, Debug)]
pub struct Settings {
    pub height: i32,
    pub xz_scale: f64,
    pub y_scale: f64,
    pub xz_factor: f64,
    pub y_factor: f64,
    pub top: (f64, f64, f64),
    pub bottom: (f64, f64, f64),
    pub size_h: i32,
    pub size_v: i32,
    pub density_factor: f64,
    pub density_offset: f64,
    pub simplex_surface: bool,
    pub random_density_offset: bool,
    pub island_noise: bool,
    pub default_block: &'static str,
    pub default_fluid: &'static str,
    pub sea_level: i32,
    /// Position du plancher de bedrock (`bedrock_floor_position`), négatif = absent.
    pub bedrock_floor: i32,
    /// Position du plafond de bedrock (`bedrock_roof_position`), négatif = absent.
    pub bedrock_roof: i32,
}

impl Settings {
    pub fn overworld() -> Self {
        Self {
            height: 256,
            xz_scale: 1.0,
            y_scale: 1.0,
            xz_factor: 80.0,
            y_factor: 160.0,
            top: (-10.0, 3.0, 0.0),
            bottom: (-30.0, 0.0, 0.0),
            size_h: 1,
            size_v: 2,
            density_factor: 1.0,
            density_offset: -0.46875,
            simplex_surface: true,
            random_density_offset: true,
            island_noise: false,
            default_block: "stone",
            default_fluid: "water",
            sea_level: 63,
            bedrock_floor: 0,
            bedrock_roof: -10,
        }
    }
    pub fn nether() -> Self {
        Self {
            height: 128,
            xz_scale: 1.0,
            y_scale: 3.0,
            xz_factor: 80.0,
            y_factor: 60.0,
            top: (120.0, 3.0, 0.0),
            bottom: (320.0, 4.0, -1.0),
            size_h: 1,
            size_v: 2,
            density_factor: 0.0,
            density_offset: 0.019921875,
            simplex_surface: false,
            random_density_offset: false,
            island_noise: false,
            default_block: "netherrack",
            default_fluid: "lava",
            sea_level: 32,
            bedrock_floor: 0,
            bedrock_roof: 0,
        }
    }
    pub fn end() -> Self {
        Self {
            height: 128,
            xz_scale: 2.0,
            y_scale: 1.0,
            xz_factor: 80.0,
            y_factor: 160.0,
            top: (-3000.0, 64.0, -46.0),
            bottom: (-30.0, 7.0, 1.0),
            size_h: 2,
            size_v: 1,
            density_factor: 0.0,
            density_offset: 0.0,
            simplex_surface: true,
            random_density_offset: false,
            island_noise: true,
            default_block: "end_stone",
            default_fluid: "air",
            sea_level: 0,
            bedrock_floor: -10,
            bedrock_roof: -10,
        }
    }
}

pub enum SurfaceNoise {
    Simplex(PerlinSimplexNoise),
    Perlin(PerlinNoise),
}

impl SurfaceNoise {
    /// `getSurfaceNoiseValue(x * 0.0625, z * 0.0625, 0.0625, lx * 0.0625) * 15`.
    pub fn depth_at(&self, x: i32, z: i32, lx: i32) -> f64 {
        let (a, b) = (x as f64 * 0.0625, z as f64 * 0.0625);
        match self {
            SurfaceNoise::Simplex(n) => n.surface_value(a, b) * 15.0,
            SurfaceNoise::Perlin(n) => n.surface_value(a, b, 0.0625, lx as f64 * 0.0625) * 15.0,
        }
    }
}

/// Source de biomes « bruit » (cellules 4x4, y ignoré : biomes en colonnes).
pub enum BiomeSource {
    Overworld(Box<BiomeLayers>),
    Nether(Box<NetherBiomes>),
    End(Box<EndBiomes>),
}

impl BiomeSource {
    /// Région (row-major z puis x) de biomes en coordonnées quart.
    pub fn region(&self, qx: i32, qz: i32, w: usize, h: usize) -> Vec<i32> {
        match self {
            BiomeSource::Overworld(l) => l.region(qx, qz, w, h),
            BiomeSource::Nether(n) => {
                let mut v = Vec::with_capacity(w * h);
                for z in 0..h as i32 {
                    for x in 0..w as i32 {
                        v.push(n.biome(qx + x, qz + z));
                    }
                }
                v
            }
            BiomeSource::End(e) => {
                let mut v = Vec::with_capacity(w * h);
                let mut cache: Option<((i32, i32), i32)> = None;
                for z in 0..h as i32 {
                    for x in 0..w as i32 {
                        let key = ((qx + x) >> 2, (qz + z) >> 2);
                        let b = match cache {
                            Some((k, b)) if k == key => b,
                            _ => {
                                let b = e.biome_for_chunk(key.0, key.1);
                                cache = Some((key, b));
                                b
                            }
                        };
                        v.push(b);
                    }
                }
                v
            }
        }
    }
    pub fn at(&self, qx: i32, qz: i32) -> i32 {
        self.region(qx, qz, 1, 1)[0]
    }
}

/// `MultiNoiseBiomeSource` préréglage NETHER (1.16.5).
pub struct NetherBiomes {
    temperature: NormalNoise,
    humidity: NormalNoise,
    altitude: NormalNoise,
    weirdness: NormalNoise,
}

impl NetherBiomes {
    pub fn new(seed: i64) -> Self {
        let amps = [1.0, 1.0];
        Self {
            temperature: NormalNoise::new(&mut JavaRandom::new(seed), -7, &amps),
            humidity: NormalNoise::new(&mut JavaRandom::new(seed.wrapping_add(1)), -7, &amps),
            altitude: NormalNoise::new(&mut JavaRandom::new(seed.wrapping_add(2)), -7, &amps),
            weirdness: NormalNoise::new(&mut JavaRandom::new(seed.wrapping_add(3)), -7, &amps),
        }
    }
    pub fn biome(&self, qx: i32, qz: i32) -> i32 {
        let (x, z) = (qx as f64, qz as f64);
        let t = self.temperature.get_value(x, 0.0, z) as f32;
        let h = self.humidity.get_value(x, 0.0, z) as f32;
        let a = self.altitude.get_value(x, 0.0, z) as f32;
        let w = self.weirdness.get_value(x, 0.0, z) as f32;
        const P: [(f32, f32, f32, f32, f32, i32); 5] = [
            (0.0, 0.0, 0.0, 0.0, 0.0, id::NETHER_WASTES),
            (0.0, -0.5, 0.0, 0.0, 0.0, id::SOUL_SAND_VALLEY),
            (0.4, 0.0, 0.0, 0.0, 0.0, id::CRIMSON_FOREST),
            (0.0, 0.5, 0.0, 0.0, 0.375, id::WARPED_FOREST),
            (-0.5, 0.0, 0.0, 0.0, 0.175, id::BASALT_DELTAS),
        ];
        let mut best = (f32::INFINITY, id::NETHER_WASTES);
        for (pt, ph, pa, pw, po, b) in P {
            let d = (t - pt) * (t - pt) + (h - ph) * (h - ph) + (a - pa) * (a - pa) + (w - pw) * (w - pw) + po * po;
            if d < best.0 {
                best = (d, b);
            }
        }
        best.1
    }
}

/// `TheEndBiomeSource`.
pub struct EndBiomes {
    pub island: SimplexNoise,
}

impl EndBiomes {
    pub fn new(seed: i64) -> Self {
        let mut r = JavaRandom::new(seed);
        r.consume(17292);
        Self { island: SimplexNoise::new(&mut r) }
    }
    pub fn biome_for_chunk(&self, i: i32, j: i32) -> i32 {
        if (i as i64) * (i as i64) + (j as i64) * (j as i64) <= 4096 {
            return id::THE_END;
        }
        let f = end_height_value(&self.island, i.wrapping_mul(2).wrapping_add(1), j.wrapping_mul(2).wrapping_add(1));
        if f > 40.0 {
            id::END_HIGHLANDS
        } else if f >= 0.0 {
            id::END_MIDLANDS
        } else if f < -20.0 {
            id::SMALL_END_ISLANDS
        } else {
            id::END_BARRENS
        }
    }
}

/// `TheEndBiomeSource.getHeightValue`.
pub fn end_height_value(noise: &SimplexNoise, x: i32, z: i32) -> f32 {
    let i = x / 2;
    let j = z / 2;
    let k = x % 2;
    let l = z % 2;
    let mut f = 100.0 - ((x as f32) * (x as f32) + (z as f32) * (z as f32)).sqrt() * 8.0;
    f = f.clamp(-100.0, 80.0);
    for m in -12..=12i64 {
        for n in -12..=12i64 {
            let o = i as i64 + m;
            let p = j as i64 + n;
            if o * o + p * p > 4096 && noise.get_value(o as f64, p as f64) < -0.9 {
                let g = ((o as f32).abs() * 3439.0 + (p as f32).abs() * 147.0) % 13.0 + 9.0;
                let h = (k as i64 - m * 2) as f32;
                let q = (l as i64 - n * 2) as f32;
                let r = (100.0 - (h * h + q * q).sqrt() * g).clamp(-100.0, 80.0);
                f = f.max(r);
            }
        }
    }
    f
}

/// Générateur de densité (`NoiseChunkGenerator`).
pub struct NoiseGen {
    pub s: Settings,
    min_limit: PerlinNoise,
    max_limit: PerlinNoise,
    main: PerlinNoise,
    pub surface: SurfaceNoise,
    depth: PerlinNoise,
    island: Option<SimplexNoise>,
    weights: [f32; 25],
    pub default_block: BlockStateId,
    pub default_fluid: BlockStateId,
}

impl NoiseGen {
    pub fn new(seed: i64, s: Settings) -> Self {
        let mut r = JavaRandom::new(seed);
        let min_limit = PerlinNoise::from_range(&mut r, -15, 0);
        let max_limit = PerlinNoise::from_range(&mut r, -15, 0);
        let main = PerlinNoise::from_range(&mut r, -7, 0);
        let surface = if s.simplex_surface {
            SurfaceNoise::Simplex(PerlinSimplexNoise::new(&mut r, &[-3, -2, -1, 0]))
        } else {
            SurfaceNoise::Perlin(PerlinNoise::from_range(&mut r, -3, 0))
        };
        r.consume(2620);
        let depth = PerlinNoise::from_range(&mut r, -15, 0);
        let island = if s.island_noise {
            let mut r2 = JavaRandom::new(seed);
            r2.consume(17292);
            Some(SimplexNoise::new(&mut r2))
        } else {
            None
        };
        let mut weights = [0f32; 25];
        for i in -2..=2i32 {
            for j in -2..=2i32 {
                weights[(i + 2 + (j + 2) * 5) as usize] = 10.0 / ((i * i + j * j) as f32 + 0.2).sqrt();
            }
        }
        let reg = registry();
        let default_block = reg.default_state(s.default_block);
        let default_fluid = reg.default_state(s.default_fluid);
        Self { s, min_limit, max_limit, main, surface, depth, island, weights, default_block, default_fluid }
    }

    #[inline]
    pub fn cell_w(&self) -> i32 {
        self.s.size_h * 4
    }
    #[inline]
    pub fn cell_h(&self) -> i32 {
        self.s.size_v * 4
    }
    #[inline]
    fn count_y(&self) -> i32 {
        self.s.height / self.cell_h()
    }

    #[allow(clippy::too_many_arguments)]
    fn sample_and_clamp(&self, x: i32, y: i32, z: i32, xz_scale: f64, y_scale: f64, xz_factor: f64, y_factor: f64) -> f64 {
        let (mut d, mut e, mut f) = (0.0, 0.0, 0.0);
        let mut g = 1.0;
        let (x, y, z) = (x as f64, y as f64, z as f64);
        for i in 0..16 {
            let h = wrap(x * xz_scale * g);
            let j = wrap(y * y_scale * g);
            let k = wrap(z * xz_scale * g);
            let l = y_scale * g;
            if let Some(n) = self.min_limit.octave(i) {
                d += n.noise(h, j, k, l, y * l) / g;
            }
            if let Some(n) = self.max_limit.octave(i) {
                e += n.noise(h, j, k, l, y * l) / g;
            }
            if i < 8 {
                if let Some(n) = self.main.octave(i) {
                    f += n.noise(wrap(x * xz_factor * g), wrap(y * y_factor * g), wrap(z * xz_factor * g), y_factor * g, y * y_factor * g)
                        / g;
                }
            }
            g /= 2.0;
        }
        clamped_lerp(d / 512.0, e / 512.0, (f / 10.0 + 1.0) / 2.0)
    }

    fn random_density(&self, x: i32, z: i32) -> f64 {
        let d = self.depth.get_value_full(x as f64 * 200.0, 10.0, z as f64 * 200.0, 1.0, 0.0, true);
        let e = if d < 0.0 { -d * 0.3 } else { d };
        let f = e * 24.575625 - 2.0;
        if f < 0.0 {
            f * 0.009486607142857142
        } else {
            f.min(1.0) * 0.006640625
        }
    }

    /// `fillNoiseColumn` pour la cellule (x, z) ; `biome_at(qx, qz)` fournit les biomes bruit.
    pub fn fill_column(&self, out: &mut [f64], x: i32, z: i32, biome_at: &dyn Fn(i32, i32) -> i32) {
        let s = &self.s;
        let (d, e) = if let Some(isl) = &self.island {
            let d = end_height_value(isl, x, z) as f64 - 8.0;
            (d, if d > 0.0 { 0.25 } else { 1.0 })
        } else {
            let (mut g, mut h, mut i) = (0f32, 0f32, 0f32);
            let l = biome::depth_scale(biome_at(x, z)).0;
            for m in -2..=2 {
                for n in -2..=2 {
                    let (o, p) = biome::depth_scale(biome_at(x + m, z + n));
                    let sw = if o > l { 0.5 } else { 1.0 };
                    let t = sw * self.weights[(m + 2 + (n + 2) * 5) as usize] / (o + 2.0);
                    g += p * t;
                    h += o * t;
                    i += t;
                }
            }
            let u = h / i;
            let v = g / i;
            let w = (u * 0.5 - 0.125) as f64;
            let y = (v * 0.9 + 0.1) as f64;
            (w * 0.265625, 96.0 / y)
        };
        let xz = 684.412 * s.xz_scale;
        let ys = 684.412 * s.y_scale;
        let xzf = xz / s.xz_factor;
        let yf = ys / s.y_factor;
        let ai = if s.random_density_offset { self.random_density(x, z) } else { 0.0 };
        let cy = self.count_y();
        for al in 0..=cy {
            let mut am = self.sample_and_clamp(x, al, z, xz, ys, xzf, yf);
            let an = 1.0 - al as f64 * 2.0 / cy as f64 + ai;
            let ao = an * s.density_factor + s.density_offset;
            let ap = (ao + d) * e;
            if ap > 0.0 {
                am += ap * 4.0;
            } else {
                am += ap;
            }
            if s.top.1 > 0.0 {
                let aq = ((cy - al) as f64 - s.top.2) / s.top.1;
                am = clamped_lerp(s.top.0, am, aq);
            }
            if s.bottom.1 > 0.0 {
                let aq = (al as f64 - s.bottom.2) / s.bottom.1;
                am = clamped_lerp(s.bottom.0, am, aq);
            }
            out[al as usize] = am;
        }
    }

    /// Remplit les blocs de base (pierre/fluide/air) d'un chunk par interpolation des cellules.
    pub fn fill_chunk(&self, chunk: &mut Chunk, pos: ChunkPos, biome_at: &dyn Fn(i32, i32) -> i32) {
        let cw = self.cell_w();
        let ch = self.cell_h();
        let ncx = 16 / cw;
        let ncy = self.count_y();
        let n = (ncy + 1) as usize;
        let cx0 = pos.x * ncx;
        let cz0 = pos.z * ncx;
        // Colonnes (ncx+1)^2.
        let side = (ncx + 1) as usize;
        let mut cols = vec![0f64; side * side * n];
        for i in 0..side {
            for j in 0..side {
                let off = (i * side + j) * n;
                self.fill_column(&mut cols[off..off + n], cx0 + i as i32, cz0 + j as i32, biome_at);
            }
        }
        let col = |i: usize, j: usize, y: usize| cols[(i * side + j) * n + y];
        let sea = self.s.sea_level;
        for o in 0..ncx as usize {
            for p in 0..ncx as usize {
                for q in (0..ncy as usize).rev() {
                    let d = col(o, p, q);
                    let e = col(o, p + 1, q);
                    let f = col(o + 1, p, q);
                    let g = col(o + 1, p + 1, q);
                    let h = col(o, p, q + 1);
                    let r = col(o, p + 1, q + 1);
                    let s = col(o + 1, p, q + 1);
                    let t = col(o + 1, p + 1, q + 1);
                    for u in (0..ch).rev() {
                        let v = q as i32 * ch + u;
                        let yv = u as f64 / ch as f64;
                        let z0 = lerp(yv, d, h);
                        let aa = lerp(yv, f, s);
                        let ab = lerp(yv, e, r);
                        let ac = lerp(yv, g, t);
                        for ad in 0..cw {
                            let lx = o as i32 * cw + ad;
                            let ag = ad as f64 / cw as f64;
                            let ah = lerp(ag, z0, aa);
                            let ai = lerp(ag, ab, ac);
                            for aj in 0..cw {
                                let lz = p as i32 * cw + aj;
                                let am = aj as f64 / cw as f64;
                                let an = lerp(am, ah, ai);
                                let mut ao = (an / 200.0).clamp(-1.0, 1.0);
                                ao = ao / 2.0 - ao * ao * ao / 24.0;
                                let st = if ao > 0.0 {
                                    self.default_block
                                } else if v < sea {
                                    self.default_fluid
                                } else {
                                    0
                                };
                                if st != 0 {
                                    chunk.set_raw(lx as usize, v, lz as usize, st);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// `setBedrock` (même `Random` que la surface, appelé après celle-ci).
    pub fn place_bedrock(&self, chunk: &mut Chunk, r: &mut JavaRandom) {
        let bedrock = registry().default_state("bedrock");
        let h = self.s.height;
        let k = self.s.bedrock_floor;
        let l = h - 1 - self.s.bedrock_roof;
        let roof = self.s.bedrock_roof >= 0 && l + 4 >= 0 && l < h;
        let floor = self.s.bedrock_floor >= 0 && k + 4 >= 0 && k < h;
        if !(roof || floor) {
            return;
        }
        // betweenClosed itère x puis z (x le plus rapide).
        for z in 0..16usize {
            for x in 0..16usize {
                if roof {
                    for o in 0..5 {
                        if o <= r.next_int_bounded(5) {
                            chunk.set_raw(x, l - o, z, bedrock);
                        }
                    }
                }
                if floor {
                    for o in (0..5).rev() {
                        if o <= r.next_int_bounded(5) {
                            chunk.set_raw(x, k + o, z, bedrock);
                        }
                    }
                }
            }
        }
    }
}

/// `FuzzyOffsetBiomeZoomer` : biome d'un bloc à partir des biomes bruit (y fixé à 0 pour les
/// biomes en colonnes, comme `FuzzyOffsetConstantColumnBiomeZoomer`).
pub fn fuzzy_biome(zoom_seed: i64, x: i32, y: i32, z: i32, noise_biome: &dyn Fn(i32, i32, i32) -> i32) -> i32 {
    let i = x - 2;
    let j = y - 2;
    let k = z - 2;
    let (l, m, n) = (i >> 2, j >> 2, k >> 2);
    let d = (i & 3) as f64 / 4.0;
    let e = (j & 3) as f64 / 4.0;
    let f = (k & 3) as f64 / 4.0;
    let mut best = 0;
    let mut bd = f64::INFINITY;
    for o in 0..8 {
        let bl = o & 4 == 0;
        let bl2 = o & 2 == 0;
        let bl3 = o & 1 == 0;
        let p = if bl { l } else { l + 1 };
        let q = if bl2 { m } else { m + 1 };
        let r = if bl3 { n } else { n + 1 };
        let g = if bl { d } else { d - 1.0 };
        let h = if bl2 { e } else { e - 1.0 };
        let s = if bl3 { f } else { f - 1.0 };
        let dist = fiddled_distance(zoom_seed, p, q, r, g, h, s);
        if dist < bd {
            bd = dist;
            best = o;
        }
    }
    let t = if best & 4 == 0 { l } else { l + 1 };
    let u = if best & 2 == 0 { m } else { m + 1 };
    let v = if best & 1 == 0 { n } else { n + 1 };
    noise_biome(t, u, v)
}

fn fiddle(l: i64) -> f64 {
    let d = ((l >> 24).rem_euclid(1024)) as f64 / 1024.0;
    (d - 0.5) * 0.9
}

fn fiddled_distance(l: i64, i: i32, j: i32, k: i32, d: f64, e: f64, f: f64) -> f64 {
    let mut m = lcg_next(l, i as i64);
    m = lcg_next(m, j as i64);
    m = lcg_next(m, k as i64);
    m = lcg_next(m, i as i64);
    m = lcg_next(m, j as i64);
    m = lcg_next(m, k as i64);
    let g = fiddle(m);
    m = lcg_next(m, l);
    let h = fiddle(m);
    m = lcg_next(m, l);
    let n = fiddle(m);
    (f + n) * (f + n) + (e + h) * (e + h) + (d + g) * (d + g)
}
