//! Particules (ParticleManager 1.16.5 : casse/frappe de bloc, fumée, éclaboussures, critique, flamme,
//! bulles, cœurs) et précipitations (`WorldRenderer.renderRainSnow`). Simulées à 20 Hz côté client,
//! dessinées en billboards par le pipeline d'entités.
use super::blockinfo::BlockTables;
use super::camera::Camera;
use super::entity::{ev, Batch, ATLAS};
use super::env::JavaRandom;
use crate::game::world::ClientWorld;
use glam::{DVec3, Vec3};
use voxel_assets::AtlasSprite;
use voxel_core::{registry, Aabb, BlockGetter, BlockPos, BlockStateId, Direction};

/// Types de particules exposés au gameplay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleKind {
    Smoke,
    LargeSmoke,
    Splash,
    Bubble,
    Crit,
    Flame,
    Heart,
}

#[derive(Clone, Debug)]
enum Sprite {
    /// Sous-région d'un sprite de bloc (DiggingParticle) : u0, v0, u1, v1.
    Terrain([f32; 4]),
    /// Texture `particle/...` ; animée par l'âge si plusieurs noms.
    Tex(Vec<String>, bool),
}

#[derive(Clone, Debug)]
struct Particle {
    pos: DVec3,
    prev: DVec3,
    vel: DVec3,
    age: u32,
    max_age: u32,
    gravity: f64,
    scale: f32,
    color: [f32; 4],
    sprite: Sprite,
    on_ground: bool,
    collide: bool,
    full_bright: bool,
    /// Disparaît hors de l'eau (bulles).
    water_only: bool,
}

pub struct Particles {
    list: Vec<Particle>,
    rng: JavaRandom,
    /// Limite vanilla : 16384 particules par feuille.
    pub max: usize,
}

impl ParticleKind {
    /// Nom vanilla (`minecraft:smoke`, `splash`, `crit`...) → type, None si non pris en charge.
    pub fn from_name(name: &str) -> Option<ParticleKind> {
        Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
            "smoke" => ParticleKind::Smoke,
            "large_smoke" | "campfire_cosy_smoke" => ParticleKind::LargeSmoke,
            "splash" | "rain" | "fishing" => ParticleKind::Splash,
            "bubble" | "bubble_pop" | "bubble_column_up" => ParticleKind::Bubble,
            "crit" | "enchanted_hit" => ParticleKind::Crit,
            "flame" | "lava" | "soul_fire_flame" => ParticleKind::Flame,
            "heart" | "happy_villager" => ParticleKind::Heart,
            _ => return None,
        })
    }
}

impl Default for Particles {
    fn default() -> Self {
        Particles { list: Vec::new(), rng: JavaRandom::new(0x5EED), max: 16384 }
    }
}

impl Particles {
    fn rand(&mut self) -> f64 {
        self.rng.next_double()
    }
    fn randf(&mut self) -> f32 {
        self.rng.next_float()
    }

    /// Constructeur `Particle(world, x, y, z, vx, vy, vz)` : vitesse aléatoire normalisée.
    fn base(&mut self, pos: DVec3, v: DVec3, sprite: Sprite) -> Particle {
        let mut vel = v + DVec3::new(self.rand() * 2.0 - 1.0, self.rand() * 2.0 - 1.0, self.rand() * 2.0 - 1.0) * 0.4;
        let f = (self.rand() + self.rand() + 1.0) * 0.15;
        let l = vel.length().max(1e-6);
        vel = vel / l * f * 0.4;
        vel.y += 0.1;
        let max_age = (4.0 / (self.randf() * 0.9 + 0.1)) as u32;
        let scale = 0.1 * (self.randf() * 0.5 + 0.5) * 2.0;
        Particle {
            pos,
            prev: pos,
            vel,
            age: 0,
            max_age,
            gravity: 0.0,
            scale,
            color: [1.0; 4],
            sprite,
            on_ground: false,
            collide: true,
            full_bright: false,
            water_only: false,
        }
    }

    fn push(&mut self, p: Particle) {
        if self.list.len() >= self.max {
            self.list.remove(0);
        }
        self.list.push(p);
    }

    fn digging(&mut self, pos: DVec3, v: DVec3, sprite: &AtlasSprite, tint: [f32; 3]) -> Particle {
        let (uc, vc) = (self.randf() * 3.0, self.randf() * 3.0);
        let (u0, u1) = (sprite.uv((uc + 1.0) / 4.0 * 16.0, 0.0)[0], sprite.uv(uc / 4.0 * 16.0, 0.0)[0]);
        let (v0, v1) = (sprite.uv(0.0, vc / 4.0 * 16.0)[1], sprite.uv(0.0, (vc + 1.0) / 4.0 * 16.0)[1]);
        let mut p = self.base(pos, v, Sprite::Terrain([u0, v0, u1, v1]));
        p.gravity = 1.0;
        p.color = [0.6 * tint[0], 0.6 * tint[1], 0.6 * tint[2], 1.0];
        p.scale /= 2.0;
        p
    }

    /// `ParticleManager.addBlockDestroyEffects` : 4x4x4 particules par boîte de forme.
    pub fn block_break(&mut self, tables: &BlockTables, outline: &[Aabb], pos: BlockPos, state: BlockStateId) {
        if registry().is_air(state) {
            return;
        }
        let model = tables.model(state, pos);
        let sprite = model.particle.clone();
        let tint = tint_rgb(tables, state);
        let boxes: Vec<Aabb> = if outline.is_empty() { vec![Aabb::UNIT] } else { outline.to_vec() };
        for b in boxes {
            let (d1, d2, d3) = ((b.max.x - b.min.x).min(1.0), (b.max.y - b.min.y).min(1.0), (b.max.z - b.min.z).min(1.0));
            let (i, j, k) = (((d1 / 0.25).ceil() as i32).max(2), ((d2 / 0.25).ceil() as i32).max(2), ((d3 / 0.25).ceil() as i32).max(2));
            for l in 0..i {
                for i1 in 0..j {
                    for j1 in 0..k {
                        let d4 = (l as f64 + 0.5) / i as f64;
                        let d5 = (i1 as f64 + 0.5) / j as f64;
                        let d6 = (j1 as f64 + 0.5) / k as f64;
                        let p = pos.as_dvec3() + DVec3::new(d4 * d1 + b.min.x, d5 * d2 + b.min.y, d6 * d3 + b.min.z);
                        let part = self.digging(p, DVec3::new(d4 - 0.5, d5 - 0.5, d6 - 0.5), &sprite, tint);
                        self.push(part);
                    }
                }
            }
        }
    }

    /// `ParticleManager.addBlockHitEffects` (une particule sur la face frappée).
    pub fn block_hit(&mut self, tables: &BlockTables, outline: &[Aabb], pos: BlockPos, face: Direction, state: BlockStateId) {
        if registry().is_air(state) {
            return;
        }
        let b = outline.first().copied().unwrap_or(Aabb::UNIT);
        let f = 0.1;
        let o = pos.as_dvec3();
        let mut p = DVec3::new(
            o.x + self.rand() * (b.max.x - b.min.x - 0.2) + 0.1 + b.min.x,
            o.y + self.rand() * (b.max.y - b.min.y - 0.2) + 0.1 + b.min.y,
            o.z + self.rand() * (b.max.z - b.min.z - 0.2) + 0.1 + b.min.z,
        );
        match face {
            Direction::Down => p.y = o.y + b.min.y - f,
            Direction::Up => p.y = o.y + b.max.y + f,
            Direction::North => p.z = o.z + b.min.z - f,
            Direction::South => p.z = o.z + b.max.z + f,
            Direction::West => p.x = o.x + b.min.x - f,
            Direction::East => p.x = o.x + b.max.x + f,
        }
        let sprite = tables.model(state, pos).particle.clone();
        let tint = tint_rgb(tables, state);
        let mut part = self.digging(p, DVec3::ZERO, &sprite, tint);
        // multiplyVelocity(0.2), multipleParticleScaleBy(0.6)
        part.vel *= 0.2;
        part.scale *= 0.6;
        self.push(part);
    }

    pub fn spawn(&mut self, kind: ParticleKind, pos: DVec3, vel: DVec3) {
        let names = |base: &str, n: usize, rev: bool| -> Vec<String> {
            let mut v: Vec<String> = (0..n).map(|i| format!("particle/{base}_{i}")).collect();
            if rev {
                v.reverse();
            }
            v
        };
        let p = match kind {
            ParticleKind::Smoke | ParticleKind::LargeSmoke => {
                // SmokeParticle / RisingParticle.
                let scale_mul = if kind == ParticleKind::LargeSmoke { 2.5 } else { 1.0 };
                let mut p = self.base(pos, DVec3::ZERO, Sprite::Tex(names("generic", 8, true), true));
                p.vel = p.vel * 0.1 + vel;
                let c = self.randf() * 0.3;
                p.color = [c, c, c, 1.0];
                p.scale *= 0.75 * scale_mul;
                p.max_age = ((8.0 / (self.randf() * 0.8 + 0.2)) * scale_mul) as u32;
                p.gravity = -0.1;
                p.collide = true;
                p
            }
            ParticleKind::Splash => {
                let i = (self.randf() * 4.0) as usize % 4;
                let mut p = self.base(pos, DVec3::ZERO, Sprite::Tex(vec![format!("particle/splash_{i}")], false));
                p.vel = DVec3::new(p.vel.x * 0.3, self.rand() * 0.2 + 0.1, p.vel.z * 0.3) + DVec3::new(vel.x, 0.0, vel.z);
                p.gravity = 0.06 / 0.04; // RainParticle : motionY -= 0.06
                p.max_age = (8.0 / (self.randf() * 0.8 + 0.2)) as u32;
                p.scale *= 0.6;
                p
            }
            ParticleKind::Bubble => {
                let mut p = self.base(pos, vel, Sprite::Tex(vec!["particle/bubble".into()], false));
                p.vel = vel * 0.2 + DVec3::new(self.rand() * 2.0 - 1.0, self.rand() * 2.0 - 1.0, self.rand() * 2.0 - 1.0) * 0.02;
                p.scale *= self.randf() * 0.6 + 0.2;
                p.max_age = (8.0 / (self.randf() * 0.8 + 0.2)) as u32;
                p.gravity = -0.002 / 0.04;
                p.water_only = true;
                p
            }
            ParticleKind::Crit => {
                let mut p = self.base(pos, DVec3::ZERO, Sprite::Tex(vec!["particle/critical_hit".into()], false));
                p.vel = p.vel * 0.1 + vel * 0.4;
                let c = self.randf() * 0.3 + 0.6;
                p.color = [c, c, c, 1.0];
                p.scale *= 0.75;
                p.max_age = ((6.0 / (self.randf() * 0.8 + 0.6)) as u32).max(1);
                p.gravity = 0.5;
                p
            }
            ParticleKind::Flame => {
                let mut p = self.base(pos, vel, Sprite::Tex(vec!["particle/flame".into()], false));
                p.vel = p.vel * 0.01 + vel;
                p.max_age = (8.0 / (self.randf() * 0.8 + 0.2)) as u32 + 4;
                p.full_bright = true;
                p.collide = false;
                p
            }
            ParticleKind::Heart => {
                let mut p = self.base(pos, DVec3::ZERO, Sprite::Tex(vec!["particle/heart".into()], false));
                p.vel = DVec3::new(p.vel.x * 0.01, p.vel.y * 0.01 + 0.1, p.vel.z * 0.01);
                p.scale *= 1.5;
                p.max_age = 16;
                p.collide = false;
                p
            }
        };
        self.push(p);
    }

    pub fn count(&self) -> usize {
        self.list.len()
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    /// Un tick (Particle.tick + move avec collisions).
    pub fn tick(&mut self, world: &ClientWorld) {
        let reg = registry();
        self.list.retain_mut(|p| {
            p.prev = p.pos;
            p.age += 1;
            if p.age >= p.max_age {
                return false;
            }
            if p.water_only && reg.block_of(world.get(BlockPos::from_vec(p.pos))).name != "water" {
                return false;
            }
            p.vel.y -= 0.04 * p.gravity;
            let mut d = p.vel;
            if p.collide {
                let half = 0.1;
                let bb = Aabb::new(p.pos - DVec3::new(half, 0.0, half), p.pos + DVec3::new(half, 0.2, half));
                let mut boxes = Vec::new();
                world.collect_collisions(&bb.expand_towards(d), &mut boxes);
                let mut b = bb;
                let mut dy = d.y;
                for o in &boxes {
                    dy = o.clip_axis(&b, voxel_core::Axis::Y, dy);
                }
                b = b.offset(DVec3::new(0.0, dy, 0.0));
                let mut dx = d.x;
                for o in &boxes {
                    dx = o.clip_axis(&b, voxel_core::Axis::X, dx);
                }
                b = b.offset(DVec3::new(dx, 0.0, 0.0));
                let mut dz = d.z;
                for o in &boxes {
                    dz = o.clip_axis(&b, voxel_core::Axis::Z, dz);
                }
                p.on_ground = d.y != dy && d.y < 0.0;
                if dx != d.x {
                    p.vel.x = 0.0;
                }
                if dz != d.z {
                    p.vel.z = 0.0;
                }
                d = DVec3::new(dx, dy, dz);
            }
            p.pos += d;
            p.vel *= 0.98;
            if p.on_ground {
                p.vel.x *= 0.7;
                p.vel.z *= 0.7;
            }
            true
        });
    }

    /// Billboards face caméra (getScale × ±1 sur les axes droite/haut de la caméra).
    pub fn build(&self, batch: &mut Batch, world: &ClientWorld, cam: &Camera, pt: f32, has_tex: impl Fn(&str) -> bool) {
        let (r, u) = (cam.right, cam.up);
        for p in &self.list {
            let pos = p.prev.lerp(p.pos, pt as f64);
            let rel = (pos - cam.eye).as_vec3();
            if rel.length_squared() > 128.0 * 128.0 {
                continue;
            }
            let bp = BlockPos::from_vec(pos);
            let light =
                if p.full_bright { [240, world.sky_light(bp) * 16] } else { [world.block_light(bp) * 16, world.sky_light(bp) * 16] };
            let s = p.scale;
            let (tex, uv) = match &p.sprite {
                Sprite::Terrain(uv) => (ATLAS.to_string(), *uv),
                Sprite::Tex(names, by_age) => {
                    let i = if *by_age && names.len() > 1 { (p.age as usize * (names.len() - 1)) / p.max_age.max(1) as usize } else { 0 };
                    let n = &names[i.min(names.len() - 1)];
                    if !has_tex(n) {
                        continue;
                    }
                    (n.clone(), [0.0, 0.0, 1.0, 1.0])
                }
            };
            let c = p.color;
            let corner = |a: f32, b: f32| rel + r * (a * s) + u * (b * s);
            batch.quad(
                false,
                &tex,
                [
                    ev(corner(-1.0, -1.0), [uv[2], uv[3]], c, Vec3::ZERO, light, false),
                    ev(corner(-1.0, 1.0), [uv[2], uv[1]], c, Vec3::ZERO, light, false),
                    ev(corner(1.0, 1.0), [uv[0], uv[1]], c, Vec3::ZERO, light, false),
                    ev(corner(1.0, -1.0), [uv[0], uv[3]], c, Vec3::ZERO, light, false),
                ],
            );
        }
    }
}

fn tint_rgb(tables: &BlockTables, state: BlockStateId) -> [f32; 3] {
    use super::blockinfo::Tint;
    // DiggingParticle : pas de teinte pour le bloc d'herbe ; sinon couleur par défaut du bloc.
    if registry().block_of(state).name == "grass_block" {
        return [1.0; 3];
    }
    let c = match tables.state(state).tint {
        Tint::None => 0xFFFFFF,
        Tint::Grass => 0x91BD59,
        Tint::Foliage => 0x77AB2F,
        Tint::Water => 0x3F76E4,
        Tint::Constant(c) => c,
    };
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

/// `WorldRenderer.renderRainSnow` 1.16.5 (rayon 10 en Fancy, 5 en Fast).
pub fn build_weather(batch: &mut Batch, world: &ClientWorld, cam: &Camera, ticks: u64, pt: f32, rain: f32, fancy: bool) {
    if rain <= 0.0 {
        return;
    }
    let reg = registry();
    let eye = cam.eye;
    let (i, j, k) = (eye.x.floor() as i32, eye.y.floor() as i32, eye.z.floor() as i32);
    let l = if fancy { 10 } else { 5 };
    let f1 = ticks as f32 + pt;
    for j1 in k - l..=k + l {
        for k1 in i - l..=i + l {
            // rainSizeX/Z : orientation perpendiculaire à la direction de la caméra.
            let (fx, fz) = ((k1 - i) as f32, (j1 - k) as f32);
            let len = (fx * fx + fz * fz).sqrt();
            let (d0, d1) = if len > 0.0 { (-fz / len * 0.5, fx / len * 0.5) } else { (0.0, 0.5) };
            let bp = BlockPos::new(k1, 0, j1);
            let Some(biome) = reg.biome(world.biome_at(bp)) else { continue };
            if biome.precipitation == "none" {
                continue;
            }
            let Some(chunk) = world.chunks.get(&bp.chunk()) else { continue };
            let (lx, _, lz) = bp.local();
            let i2 = chunk.height(lx, lz);
            let (mut j2, mut k2) = (j - l, j + l);
            if j2 < i2 {
                j2 = i2;
            }
            if k2 < i2 {
                k2 = i2;
            }
            let l2 = i2.max(j);
            if j2 == k2 {
                continue;
            }
            let seed = (k1.wrapping_mul(k1).wrapping_mul(3121).wrapping_add(k1.wrapping_mul(45238971))
                ^ j1.wrapping_mul(j1).wrapping_mul(418711).wrapping_add(j1.wrapping_mul(13761))) as i64;
            let mut rnd = JavaRandom::new(seed);
            // Biome.getTemperature(pos) : refroidissement au-dessus de y = 64.
            let temp = biome.temperature - if j2 > 64 { (j2 - 64) as f32 * 0.05 / 30.0 } else { 0.0 };
            let lp = BlockPos::new(k1, l2, j1);
            let (sky, block) = (world.sky_light(lp) as u32 * 16, world.block_light(lp) as u32 * 16);
            let dx = (k1 as f64 + 0.5 - eye.x) as f32;
            let dz = (j1 as f64 + 0.5 - eye.z) as f32;
            let dist = (dx * dx + dz * dz).sqrt() / l as f32;
            let x0 = (k1 as f64 - eye.x) as f32 + 0.5;
            let z0 = (j1 as f64 - eye.z) as f32 + 0.5;
            let (ytop, ybot) = ((k2 as f64 - eye.y) as f32, (j2 as f64 - eye.y) as f32);
            let p = |sx: f32, y: f32| Vec3::new(x0 + sx * d0, y, z0 + sx * d1);
            if temp >= 0.15 {
                let i3 = (ticks as i64).wrapping_add(seed) & 31;
                let f3 = -((i3 as f32 + pt) / 32.0) * (3.0 + rnd.next_float());
                let a = ((1.0 - dist * dist) * 0.5 + 0.5) * rain;
                let c = [1.0, 1.0, 1.0, a];
                let lt = [block as u8, sky as u8];
                batch.quad(
                    true,
                    "environment/rain",
                    [
                        ev(p(-1.0, ytop), [0.0, j2 as f32 * 0.25 + f3], c, Vec3::ZERO, lt, false),
                        ev(p(1.0, ytop), [1.0, j2 as f32 * 0.25 + f3], c, Vec3::ZERO, lt, false),
                        ev(p(1.0, ybot), [1.0, k2 as f32 * 0.25 + f3], c, Vec3::ZERO, lt, false),
                        ev(p(-1.0, ybot), [0.0, k2 as f32 * 0.25 + f3], c, Vec3::ZERO, lt, false),
                    ],
                );
            } else {
                let f6 = -(((ticks & 511) as f32 + pt) / 512.0);
                let f7 = (rnd.next_double() + f1 as f64 * 0.01 * rnd.next_gaussian() as f32 as f64) as f32;
                let f8 = (rnd.next_double() + (f1 * rnd.next_gaussian() as f32) as f64 * 0.001) as f32;
                let a = ((1.0 - dist * dist) * 0.3 + 0.5) * rain;
                let c = [1.0, 1.0, 1.0, a];
                // Lumière éclaircie : (l * 3 + 240) / 4.
                let lt = [((block * 3 + 240) / 4).min(240) as u8, ((sky * 3 + 240) / 4).min(240) as u8];
                batch.quad(
                    true,
                    "environment/snow",
                    [
                        ev(p(-1.0, ytop), [f7, j2 as f32 * 0.25 + f6 + f8], c, Vec3::ZERO, lt, false),
                        ev(p(1.0, ytop), [1.0 + f7, j2 as f32 * 0.25 + f6 + f8], c, Vec3::ZERO, lt, false),
                        ev(p(1.0, ybot), [1.0 + f7, k2 as f32 * 0.25 + f6 + f8], c, Vec3::ZERO, lt, false),
                        ev(p(-1.0, ybot), [f7, k2 as f32 * 0.25 + f6 + f8], c, Vec3::ZERO, lt, false),
                    ],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_break_spawns_64_particles_that_fall_and_expire() {
        let tables = BlockTables::new(&crate::render::mesher::tests::test_context_models());
        let mut ps = Particles::default();
        ps.block_break(&tables, &[], BlockPos::new(0, 70, 0), registry().default_state("stone"));
        assert_eq!(ps.count(), 64);
        let w = ClientWorld::new(voxel_core::Dimension::Overworld);
        let y0: f64 = ps.list.iter().map(|p| p.pos.y).sum();
        for _ in 0..10 {
            ps.tick(&w);
        }
        let y1: f64 = ps.list.iter().map(|p| p.pos.y).sum();
        assert!(ps.count() < 64, "certaines particules expirent");
        assert!(y1 / ps.count().max(1) as f64 <= y0 / 64.0 + 0.5);
        for _ in 0..60 {
            ps.tick(&w);
        }
        assert_eq!(ps.count(), 0);
    }
}
