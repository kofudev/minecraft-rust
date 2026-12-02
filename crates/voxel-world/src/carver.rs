//! Carvers 1.16.5 : `CaveWorldCarver` (tunnels ramifiés + salles), `CanyonWorldCarver` (ravins),
//! `NetherWorldCarver`. Le chunk courant reçoit les entailles de tous les chunks de départ dans
//! un rayon de 8 (`applyCarving`), avec `setLargeFeatureSeed(seed + index, x, z)` : le résultat
//! est indépendant de l'ordre de génération.
use crate::blocks::{b, is_water, name};
use crate::rng::{floor, mth_cos, mth_sin, JavaRandom};
use voxel_core::chunk::Chunk;
use voxel_core::BlockStateId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CarverKind {
    Cave { probability: f32 },
    Canyon { probability: f32 },
    NetherCave,
}

pub struct CarveCtx<'a> {
    pub chunk: &'a mut Chunk,
    pub cx: i32,
    pub cz: i32,
    pub sea_level: i32,
    /// Matériau « top » du biome au bloc (herbe sous une grotte qui perce la surface).
    pub top_at: &'a dyn Fn(i32, i32, i32) -> BlockStateId,
    mask: Vec<u64>,
    rs: [f32; 256],
}

impl<'a> CarveCtx<'a> {
    pub fn new(chunk: &'a mut Chunk, cx: i32, cz: i32, sea_level: i32, top_at: &'a dyn Fn(i32, i32, i32) -> BlockStateId) -> Self {
        Self { chunk, cx, cz, sea_level, top_at, mask: vec![0; 65536 / 64], rs: [0.0; 256] }
    }
}

/// Applique les carvers listés (dans l'ordre, index = position dans la liste).
pub fn apply_carvers(ctx: &mut CarveCtx, seed: i64, carvers: &[CarverKind]) {
    let mut r = JavaRandom::new(0);
    let (j, k) = (ctx.cx, ctx.cz);
    for l in j - 8..=j + 8 {
        for m in k - 8..=k + 8 {
            for (n, kind) in carvers.iter().enumerate() {
                r.set_large_feature_seed(seed.wrapping_add(n as i64), l, m);
                let p = match kind {
                    CarverKind::Cave { probability } | CarverKind::Canyon { probability } => *probability,
                    CarverKind::NetherCave => 0.2,
                };
                if r.next_float() <= p {
                    match kind {
                        CarverKind::Canyon { .. } => carve_canyon(ctx, &mut r, l, m),
                        _ => carve_cave(ctx, &mut r, l, m, *kind == CarverKind::NetherCave),
                    }
                }
            }
        }
    }
}

fn gen_height(nether: bool) -> i32 {
    if nether {
        128
    } else {
        256
    }
}

fn carve_cave(ctx: &mut CarveCtx, r: &mut JavaRandom, chunk_x: i32, chunk_z: i32, nether: bool) {
    let i = (4 * 2 - 1) * 16;
    let bound = if nether { 10 } else { 15 };
    let a = r.next_int_bounded(bound);
    let a2 = r.next_int_bounded(a + 1);
    let j = r.next_int_bounded(a2 + 1);
    let y_scale = if nether { 5.0 } else { 1.0 };
    for _ in 0..j {
        let d = (chunk_x * 16 + r.next_int_bounded(16)) as f64;
        let e = if nether {
            r.next_int_bounded(gen_height(true)) as f64
        } else {
            let t = r.next_int_bounded(120);
            r.next_int_bounded(t + 8) as f64
        };
        let f = (chunk_z * 16 + r.next_int_bounded(16)) as f64;
        let mut l = 1;
        if r.next_int_bounded(4) == 0 {
            let h = 1.0 + r.next_float() * 6.0;
            let s = r.next_long();
            // genRoom : rayon 1.5 + sin(pi/2) * h.
            let rad = 1.5 + mth_sin(std::f32::consts::FRAC_PI_2) as f64 * h as f64;
            carve_sphere(ctx, s, d + 1.0, e, f, rad, rad * 0.5, Shape::Cave, nether);
            l += r.next_int_bounded(4);
        }
        for _ in 0..l {
            let yaw = r.next_float() * std::f32::consts::PI * 2.0;
            let pitch = (r.next_float() - 0.5) / 4.0;
            let thick = if nether {
                (r.next_float() * 2.0 + r.next_float()) * 2.0
            } else {
                let mut t = r.next_float() * 2.0 + r.next_float();
                if r.next_int_bounded(10) == 0 {
                    t *= r.next_float() * r.next_float() * 3.0 + 1.0;
                }
                t
            };
            let q = i - r.next_int_bounded(i / 4);
            let s = r.next_long();
            gen_tunnel(ctx, s, d, e, f, thick, yaw, pitch, 0, q, y_scale, nether);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn gen_tunnel(
    ctx: &mut CarveCtx,
    seed: i64,
    mut x: f64,
    mut y: f64,
    mut z: f64,
    thick: f32,
    mut yaw: f32,
    mut pitch: f32,
    branch: i32,
    count: i32,
    y_scale: f64,
    nether: bool,
) {
    let mut r = JavaRandom::new(seed);
    let i = r.next_int_bounded(count / 2) + count / 4;
    let steep = r.next_int_bounded(6) == 0;
    let mut f = 0f32;
    let mut g = 0f32;
    for j in branch..count {
        let d = 1.5 + mth_sin(std::f32::consts::PI * j as f32 / count as f32) as f64 * thick as f64;
        let e = d * y_scale;
        let h = mth_cos(pitch);
        x += (mth_cos(yaw) * h) as f64;
        y += mth_sin(pitch) as f64;
        z += (mth_sin(yaw) * h) as f64;
        pitch *= if steep { 0.92 } else { 0.7 };
        pitch += g * 0.1;
        yaw += f * 0.1;
        g *= 0.9;
        f *= 0.75;
        g += (r.next_float() - r.next_float()) * r.next_float() * 2.0;
        f += (r.next_float() - r.next_float()) * r.next_float() * 4.0;
        if j == i && thick > 1.0 {
            let s1 = r.next_long();
            let t1 = r.next_float() * 0.5 + 0.5;
            gen_tunnel(ctx, s1, x, y, z, t1, yaw - std::f32::consts::FRAC_PI_2, pitch / 3.0, j, count, 1.0, nether);
            let s2 = r.next_long();
            let t2 = r.next_float() * 0.5 + 0.5;
            gen_tunnel(ctx, s2, x, y, z, t2, yaw + std::f32::consts::FRAC_PI_2, pitch / 3.0, j, count, 1.0, nether);
            return;
        }
        if r.next_int_bounded(4) != 0 {
            if !can_reach(ctx, x, z, j, count, thick) {
                return;
            }
            carve_sphere(ctx, seed, x, y, z, d, e, Shape::Cave, nether);
        }
    }
}

fn can_reach(ctx: &CarveCtx, x: f64, z: f64, branch: i32, count: i32, thick: f32) -> bool {
    let d = (ctx.cx * 16 + 8) as f64;
    let e = (ctx.cz * 16 + 8) as f64;
    let f = x - d;
    let g = z - e;
    let h = (count - branch) as f64;
    let i = (thick + 2.0 + 16.0) as f64;
    f * f + g * g - h * h <= i * i
}

fn carve_canyon(ctx: &mut CarveCtx, r: &mut JavaRandom, chunk_x: i32, chunk_z: i32) {
    let i = (4 * 2 - 1) * 16;
    let d = (chunk_x * 16 + r.next_int_bounded(16)) as f64;
    let t = r.next_int_bounded(40);
    let e = (r.next_int_bounded(t + 8) + 20) as f64;
    let f = (chunk_z * 16 + r.next_int_bounded(16)) as f64;
    let yaw = r.next_float() * std::f32::consts::PI * 2.0;
    let pitch = (r.next_float() - 0.5) * 2.0 / 8.0;
    let thick = (r.next_float() * 2.0 + r.next_float()) * 2.0;
    let l = i - r.next_int_bounded(i / 4);
    let s = r.next_long();
    gen_canyon(ctx, s, d, e, f, thick, yaw, pitch, 0, l, 3.0);
}

#[allow(clippy::too_many_arguments)]
fn gen_canyon(
    ctx: &mut CarveCtx,
    seed: i64,
    mut x: f64,
    mut y: f64,
    mut z: f64,
    thick: f32,
    mut yaw: f32,
    mut pitch: f32,
    branch: i32,
    count: i32,
    y_scale: f64,
) {
    let mut r = JavaRandom::new(seed);
    let mut f = 1.0f32;
    for (i, slot) in ctx.rs.iter_mut().enumerate().take(256) {
        if i == 0 || r.next_int_bounded(3) == 0 {
            f = 1.0 + r.next_float() * r.next_float();
        }
        *slot = f * f;
    }
    let mut g = 0f32;
    let mut h = 0f32;
    for j in branch..count {
        let mut d = 1.5 + mth_sin(j as f32 * std::f32::consts::PI / count as f32) as f64 * thick as f64;
        let mut e = d * y_scale;
        d *= r.next_float() as f64 * 0.25 + 0.75;
        e *= r.next_float() as f64 * 0.25 + 0.75;
        let k = mth_cos(pitch);
        let l = mth_sin(pitch);
        x += (mth_cos(yaw) * k) as f64;
        y += l as f64;
        z += (mth_sin(yaw) * k) as f64;
        pitch *= 0.7;
        pitch += h * 0.05;
        yaw += g * 0.05;
        h *= 0.8;
        g *= 0.5;
        h += (r.next_float() - r.next_float()) * r.next_float() * 2.0;
        g += (r.next_float() - r.next_float()) * r.next_float() * 4.0;
        if r.next_int_bounded(4) != 0 {
            if !can_reach(ctx, x, z, j, count, thick) {
                return;
            }
            carve_sphere(ctx, seed, x, y, z, d, e, Shape::Canyon, false);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Cave,
    Canyon,
}

#[allow(clippy::too_many_arguments)]
fn carve_sphere(ctx: &mut CarveCtx, _seed: i64, x: f64, y: f64, z: f64, hr: f64, vr: f64, shape: Shape, nether: bool) {
    let d = (ctx.cx * 16 + 8) as f64;
    let e = (ctx.cz * 16 + 8) as f64;
    if x < d - 16.0 - hr * 2.0 || z < e - 16.0 - hr * 2.0 || x > d + 16.0 + hr * 2.0 || z > e + 16.0 + hr * 2.0 {
        return;
    }
    let bx = ctx.cx * 16;
    let bz = ctx.cz * 16;
    let k = (floor(x - hr) - bx - 1).max(0);
    let l = (floor(x + hr) - bx + 1).min(16);
    let m = (floor(y - vr) - 1).max(1);
    let n = (floor(y + vr) + 1).min(gen_height(nether) - 8);
    let o = (floor(z - hr) - bz - 1).max(0);
    let p = (floor(z + hr) - bz + 1).min(16);
    if !nether && has_water(ctx, k, l, m, n, o, p) {
        return;
    }
    for q in k..l {
        let rx = q + bx;
        let f = (rx as f64 + 0.5 - x) / hr;
        for s in o..p {
            let t = s + bz;
            let g = (t as f64 + 0.5 - z) / hr;
            if f * f + g * g >= 1.0 {
                continue;
            }
            let mut grass = false;
            let mut u = n;
            while u > m {
                let h = (u as f64 - 0.5 - y) / vr;
                let skip = match shape {
                    Shape::Cave => h <= -0.7 || f * f + h * h + g * g >= 1.0,
                    Shape::Canyon => (f * f + g * g) * ctx.rs[(u - 1).clamp(0, 255) as usize] as f64 + h * h / 6.0 >= 1.0,
                };
                if !skip {
                    carve_block(ctx, rx, t, q as usize, u, s as usize, &mut grass, nether);
                }
                u -= 1;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn has_water(ctx: &CarveCtx, min_x: i32, max_x: i32, min_y: i32, max_y: i32, min_z: i32, max_z: i32) -> bool {
    for x in min_x..max_x {
        for z in min_z..max_z {
            let mut y = min_y - 1;
            while y <= max_y + 1 {
                if is_water(ctx.chunk.get(x as usize, y, z as usize)) {
                    return true;
                }
                let edge = x == min_x || x == max_x - 1 || z == min_z || z == max_z - 1;
                if y != max_y + 1 && !edge {
                    y = max_y;
                }
                y += 1;
            }
        }
    }
    false
}

fn replaceable_overworld(s: BlockStateId) -> bool {
    let n = name(s);
    matches!(
        n,
        "stone"
            | "granite"
            | "diorite"
            | "andesite"
            | "dirt"
            | "coarse_dirt"
            | "podzol"
            | "grass_block"
            | "terracotta"
            | "sandstone"
            | "red_sandstone"
            | "mycelium"
            | "snow"
            | "packed_ice"
    ) || n.ends_with("_terracotta")
}

fn replaceable_nether(s: BlockStateId) -> bool {
    matches!(
        name(s),
        "stone"
            | "granite"
            | "diorite"
            | "andesite"
            | "dirt"
            | "coarse_dirt"
            | "podzol"
            | "grass_block"
            | "netherrack"
            | "soul_sand"
            | "soul_soil"
            | "crimson_nylium"
            | "warped_nylium"
            | "nether_wart_block"
            | "warped_wart_block"
            | "basalt"
            | "blackstone"
    )
}

#[allow(clippy::too_many_arguments)]
fn carve_block(ctx: &mut CarveCtx, wx: i32, wz: i32, lx: usize, y: i32, lz: usize, grass: &mut bool, nether: bool) {
    if !(0..256).contains(&y) {
        return;
    }
    let i = lx | (lz << 4) | ((y as usize) << 8);
    if ctx.mask[i >> 6] & (1 << (i & 63)) != 0 {
        return;
    }
    ctx.mask[i >> 6] |= 1 << (i & 63);
    let c = b();
    let s = ctx.chunk.get(lx, y, lz);
    if nether {
        if replaceable_nether(s) {
            ctx.chunk.set_raw(lx, y, lz, if y <= 31 { c.lava } else { c.cave_air });
        }
        return;
    }
    let above = ctx.chunk.get(lx, y + 1, lz);
    if s == c.grass_block || s == c.mycelium {
        *grass = true;
    }
    let ok = replaceable_overworld(s) || ((s == c.sand || s == c.gravel) && !is_water(above));
    if !ok {
        return;
    }
    if y < 11 {
        ctx.chunk.set_raw(lx, y, lz, c.lava);
        return;
    }
    ctx.chunk.set_raw(lx, y, lz, c.cave_air);
    if *grass && ctx.chunk.get(lx, y - 1, lz) == c.dirt {
        let top = (ctx.top_at)(wx, y, wz);
        ctx.chunk.set_raw(lx, y - 1, lz, top);
    }
}
