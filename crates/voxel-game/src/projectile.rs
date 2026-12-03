//! Flèches (`AbstractArrowEntity` 1.16.5) : tir du squelette, physique (traînée 0.99/0.6 dans l'eau,
//! gravité 0.05), collisions blocs (plantée 1200 ticks) et entités (dégâts `ceil(|v| × dégâts)`).
use crate::entity::{Entities, Entity, EntityData};
use crate::level::Level;
use crate::mob::{Mob, PlayerEffect, PlayerInfo, Src};
use crate::player::DamageCause;
use glam::DVec3;
use rustc_hash::FxHashMap;
use voxel_core::{Aabb, BlockGetter, BlockPos, BlockStateId, Difficulty, GameMode};
use voxel_net::{EntityId, SoundCategory};

#[derive(Clone, Debug)]
pub struct Arrow {
    pub shooter: Option<EntityId>,
    /// Position du tireur au tir (recul).
    pub origin: DVec3,
    pub by_player: bool,
    pub damage: f64,
    pub in_ground: Option<(BlockPos, BlockStateId)>,
    pub ticks_in_ground: u32,
    pub ticks_in_air: u32,
    pub crit: bool,
    /// Qui peut ramasser la flèche plantée (`PickupStatus`).
    pub pickup: Pickup,
    /// Niveau de perforation (`getPierceLevel`) ; la flèche s'arrête après `pierce + 1` entités touchées.
    pub pierce: u8,
    pub pierced: Vec<EntityId>,
    /// Enchantement frappe (`knockbackStrength`).
    pub knockback: u8,
    /// Flèche enflammée (flamme) : met le mob touché en feu 100 ticks.
    pub fire: bool,
}

/// `AbstractArrowEntity.PickupStatus`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pickup {
    Disallowed,
    #[default]
    Allowed,
    CreativeOnly,
}

impl Default for Arrow {
    fn default() -> Self {
        Arrow {
            shooter: None,
            origin: DVec3::ZERO,
            by_player: false,
            damage: 2.0,
            in_ground: None,
            ticks_in_ground: 0,
            ticks_in_air: 0,
            crit: false,
            pickup: Pickup::Allowed,
            pierce: 0,
            pierced: Vec::new(),
            knockback: 0,
            fire: false,
        }
    }
}

fn difficulty_id(d: Difficulty) -> f64 {
    match d {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => 1.0,
        Difficulty::Normal => 2.0,
        Difficulty::Hard => 3.0,
    }
}

/// `ProjectileEntity.shoot` : direction normalisée + bruit gaussien, vitesse.
pub fn shoot_vel(level: &mut Level, dir: DVec3, velocity: f64, inaccuracy: f64) -> DVec3 {
    let r = &mut level.rng;
    let n = dir.normalize_or_zero();
    let k = 0.0075f32 as f64 * inaccuracy;
    DVec3::new(n.x + r.gaussian() * k, n.y + r.gaussian() * k, n.z + r.gaussian() * k) * velocity
}

/// Crée une flèche ; renvoie son identifiant.
pub fn spawn_arrow(level: &mut Level, pos: DVec3, vel: DVec3, arrow: Arrow) -> EntityId {
    let mut e = Entities::new_entity(pos, vel, EntityData::Arrow(Box::new(arrow)));
    let h = (vel.x * vel.x + vel.z * vel.z).sqrt();
    e.yaw = vel.x.atan2(vel.z).to_degrees() as f32;
    e.pitch = vel.y.atan2(h).to_degrees() as f32;
    level.entities.insert(e)
}

/// `AbstractSkeletonEntity.attackEntityWithRangedAttack` (arc bandé 20 ticks : facteur 1.0).
pub fn skeleton_shoot(level: &mut Level, e: &Entity, m: &Mob, t: &PlayerInfo) {
    let start = e.pos + DVec3::new(0.0, m.eye_height() - 0.1, 0.0);
    let diff = difficulty_id(level.difficulty);
    let damage = 2.0 + level.rng.gaussian() * 0.25 + diff * 0.11f32 as f64;
    let dx = t.pos.x - e.pos.x;
    let dy = t.pos.y + 1.8 / 3.0 - start.y;
    let dz = t.pos.z - e.pos.z;
    let d3 = (dx * dx + dz * dz).sqrt();
    let vel = shoot_vel(level, DVec3::new(dx, dy + d3 * 0.2f32 as f64, dz), 1.6, 14.0 - diff * 4.0);
    let pitch = 1.0 / (level.rng.next_f32() * 0.4 + 0.8);
    level.play_sound(e.pos, "entity.skeleton.shoot", SoundCategory::Hostile, 1.0, pitch, None);
    spawn_arrow(
        level,
        start,
        vel,
        Arrow {
            shooter: Some(e.id),
            origin: e.pos,
            by_player: false,
            damage,
            in_ground: None,
            ticks_in_ground: 0,
            ticks_in_air: 0,
            crit: false,
            ..Default::default()
        },
    );
}

enum Hit {
    Mob(EntityId),
    Player(PlayerInfo),
}

/// Tick d'une flèche (entité sortie de la carte).
pub fn tick_arrow(level: &mut Level, e: &mut Entity, others: &mut FxHashMap<EntityId, Entity>) {
    let EntityData::Arrow(mut a) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else { return };
    tick_inner(level, e, &mut a, others);
    e.data = EntityData::Arrow(a);
}

fn hit_sound(level: &mut Level, pos: DVec3) {
    let p = 1.2 / (level.rng.next_f32() * 0.2 + 0.9);
    level.play_sound(pos, "entity.arrow.hit", SoundCategory::Neutral, 1.0, p, None);
}

fn tick_inner(level: &mut Level, e: &mut Entity, a: &mut Arrow, others: &mut FxHashMap<EntityId, Entity>) {
    if let Some((bp, st)) = a.in_ground {
        if level.get(bp) != st && level.is_loaded(bp) {
            // Bloc retiré : la flèche retombe (`func_234594_z_`).
            a.in_ground = None;
            let r = &mut level.rng;
            e.vel = DVec3::new(r.next_f64() * 0.2, r.next_f64() * 0.2, r.next_f64() * 0.2);
            a.ticks_in_ground = 0;
        } else {
            a.ticks_in_ground += 1;
            if a.ticks_in_ground >= 1200 {
                e.removed = true;
            }
            return;
        }
    }
    a.ticks_in_air += 1;
    let from = e.pos;
    let v = e.vel;
    let len = v.length();
    let mut to = from + v;
    let block = if len > 1e-9 { voxel_core::raycast::raycast_collision(level, from, v / len, len) } else { None };
    if let Some(h) = block {
        to = h.point;
    }
    // Entités sur le segment (boîtes agrandies de 0.3), le tireur est ignoré les 5 premiers ticks.
    let mut best: Option<(f64, Hit)> = None;
    for (id, o) in others.iter() {
        if o.removed || (Some(*id) == a.shooter && a.ticks_in_air < 5) || a.pierced.contains(id) {
            continue;
        }
        let target = match &o.data {
            EntityData::Mob(m) => !m.is_dead(),
            // Parties du dragon et cristaux de l'End.
            EntityData::End(_) => crate::end::is_attackable(o),
            _ => false,
        };
        if !target {
            continue;
        }
        if let Some((t, _)) = o.aabb().inflate(0.3, 0.3, 0.3).clip_segment(from, to) {
            if best.as_ref().map(|b| t < b.0).unwrap_or(true) {
                best = Some((t, Hit::Mob(*id)));
            }
        }
    }
    for p in &level.players {
        if p.dead || p.mode == GameMode::Spectator || (Some(p.id) == a.shooter && a.ticks_in_air < 5) {
            continue;
        }
        if let Some((t, _)) = p.aabb().inflate(0.3, 0.3, 0.3).clip_segment(from, to) {
            if best.as_ref().map(|b| t < b.0).unwrap_or(true) {
                best = Some((t, Hit::Player(p.clone())));
            }
        }
    }
    if let Some((_, hit)) = best {
        let dmg = (len * a.damage).clamp(0.0, 2.147483647e9).ceil() as i32;
        let dmg = if a.crit { dmg + level.rng.next_int(dmg / 2 + 2) } else { dmg };
        let hit_id = match &hit {
            Hit::Mob(id) => *id,
            Hit::Player(p) => p.id,
        };
        let applied = match hit {
            Hit::Mob(id) if others.get(&id).map(crate::end::is_attackable).unwrap_or(false) => crate::end::hurt(
                level,
                others,
                id,
                dmg as f32,
                Src::Arrow { shooter: a.shooter, from: Some(a.origin), by_player: a.by_player },
            ),
            Hit::Mob(id) => match others.get_mut(&id) {
                Some(o) => {
                    if a.fire {
                        if let EntityData::Mob(m) = &mut o.data {
                            if m.kind != crate::mob::MobKind::Enderman {
                                m.fire_ticks = m.fire_ticks.max(100); // `setFire(5)`
                            }
                        }
                    }
                    let ok = crate::mob::hurt_entity(
                        level,
                        o,
                        dmg as f32,
                        Src::Arrow { shooter: a.shooter, from: Some(a.origin), by_player: a.by_player },
                    );
                    if ok && a.knockback > 0 {
                        // Frappe : `motion.mul(1,0,1).normalize() × niveau × 0.6`, +0.1 en Y.
                        let h = DVec3::new(e.vel.x, 0.0, e.vel.z).normalize_or_zero() * (a.knockback as f64 * 0.6);
                        o.vel += DVec3::new(h.x, 0.1, h.z);
                        let chunk = o.chunk();
                        level.broadcast(chunk, None, voxel_net::S2C::EntityVelocity { id, vel: o.vel });
                    }
                    ok
                }
                None => false,
            },
            Hit::Player(p) => {
                if p.mode == GameMode::Creative {
                    false
                } else {
                    level.player_effects.push(PlayerEffect::Hurt {
                        target: p.id,
                        amount: dmg as f32,
                        cause: DamageCause::Mob,
                        from: Some(a.origin),
                        scaled: !a.by_player,
                        fire_ticks: if a.fire { 100 } else { 0 },
                    });
                    true
                }
            }
        };
        if applied {
            hit_sound(level, e.pos);
            a.pierced.push(hit_id);
            if a.pierced.len() > a.pierce as usize {
                e.removed = true;
                return;
            }
            // Perforation : la flèche continue sa route.
        } else {
            e.vel *= -0.1;
            e.yaw += 180.0;
            if e.vel.length_squared() < 1.0e-7 {
                e.removed = true;
            }
            return;
        }
    }
    if let Some(h) = block {
        // `func_230299_a_` : plantée juste avant le point d'impact.
        let d = (h.point - from).normalize_or_zero();
        e.pos = h.point - d * 0.05f32 as f64;
        e.vel = DVec3::ZERO;
        a.in_ground = Some((h.pos, h.state));
        a.crit = false;
        hit_sound(level, e.pos);
        return;
    }
    let hlen = (v.x * v.x + v.z * v.z).sqrt();
    e.yaw = v.x.atan2(v.z).to_degrees() as f32;
    e.pitch = v.y.atan2(hlen).to_degrees() as f32;
    let in_water =
        crate::physics::fluid_at(level, BlockPos::from_vec(e.pos)).map(|f| f.kind == crate::physics::FluidKind::Water).unwrap_or(false);
    let drag = if in_water { 0.6 } else { 0.99 };
    e.pos = to;
    e.vel = v * drag;
    e.vel.y -= 0.05f32 as f64;
    if e.pos.y < -64.0 {
        e.removed = true;
    }
}

/// Boîte d'une flèche (0.5 × 0.5).
pub fn arrow_aabb(pos: DVec3) -> Aabb {
    Aabb::for_entity(pos, 0.5, 0.5)
}
