//! Cristal de l'End (`EnderCrystalEntity`), boule de feu du dragon (`DragonFireballEntity`) et nuage
//! d'effet (`AreaEffectCloudEntity`, souffle du dragon : dégâts instantanés).
use super::EndEntity;
use crate::entity::{Entities, Entity, EntityData};
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::mob::{PlayerEffect, Src};
use crate::player::DamageCause;
use glam::{DVec3, Vec3};
use rustc_hash::FxHashMap;
use voxel_core::BlockGetter;
use voxel_core::{registry, Aabb, BlockPos, GameMode};
use voxel_net::{EntityId, EntityMeta, ParticleKind, SoundCategory, S2C};

#[derive(Clone, Debug)]
pub struct Crystal {
    /// Socle de bedrock dessiné (`ShowBottom`).
    pub show_bottom: bool,
    /// Cible du rayon (réapparition du dragon), aucune hors de ce cas.
    pub beam_target: Option<BlockPos>,
    pub inner_rotation: i32,
}

/// Crée un cristal (`EntityType.END_CRYSTAL`).
pub fn spawn_crystal(level: &mut Level, pos: DVec3, show_bottom: bool) -> EntityId {
    let mut e = Entities::new_entity(
        pos,
        DVec3::ZERO,
        EntityData::End(EndEntity::Crystal(Crystal { show_bottom, beam_target: None, inner_rotation: level.rng.next_int(100000) })),
    );
    e.yaw = level.rng.next_f32() * 360.0;
    level.entities.insert(e)
}

/// `EnderCrystalEntity.tick` : dans l'End (combat présent), entretient un feu à sa position.
pub fn tick_crystal(level: &mut Level, e: &mut Entity, c: &mut Crystal) {
    c.inner_rotation += 1;
    if level.end_fight.is_some() {
        let p = BlockPos::from_vec(e.pos);
        if level.is_loaded(p) && registry().is_air(level.get(p)) {
            let fire = crate::fire::fire_state_for(level, p);
            level.set_block(p, fire, UPDATE_NEIGHBORS);
        }
    }
}

/// Joueur responsable d'un coup (source directe ou tireur).
pub fn src_player(src: &Src) -> Option<EntityId> {
    match *src {
        Src::Player { id, .. } => Some(id),
        Src::Arrow { shooter: Some(id), by_player: true, .. } | Src::Fireball { shooter: Some(id), by_player: true, .. } => Some(id),
        _ => None,
    }
}

/// `EnderCrystalEntity.attackEntityFrom` : retiré, explose (puissance 6, sauf s'il est détruit par
/// une explosion) et prévient le combat.
pub fn hurt_crystal(level: &mut Level, map: &mut FxHashMap<EntityId, Entity>, id: EntityId, src: Src) -> bool {
    // Ignore les coups du dragon lui-même.
    if let Src::Mob { id: att, .. } = src {
        if matches!(map.get(&att).map(|o| &o.data), Some(EntityData::End(EndEntity::Dragon(_)))) {
            return false;
        }
    }
    let Some(e) = map.get_mut(&id) else { return false };
    if e.removed {
        return true;
    }
    e.removed = true;
    let pos = e.pos;
    if !matches!(src, Src::Explosion { .. }) {
        crate::explosion::explode(level, map, Some(id), pos, 6.0, crate::explosion::Mode::Destroy);
    }
    if let Some(mut f) = level.end_fight.take() {
        f.find_alive_crystals(map);
        level.end_fight = Some(f);
        super::dragon::on_crystal_destroyed(level, map, id, pos, src_player(&src));
    }
    true
}

// ------------------------------------------------------------------ boule de feu du dragon

#[derive(Clone, Debug)]
pub struct DragonFireball {
    pub accel: DVec3,
    pub shooter: Option<EntityId>,
}

/// `DragonFireballEntity` tirée par `shooter` (accélération 0.1 dans la direction donnée).
pub fn spawn_fireball(level: &mut Level, pos: DVec3, dir: DVec3, shooter: EntityId) -> EntityId {
    let len = dir.length();
    let accel = if len != 0.0 { dir / len * 0.1 } else { DVec3::ZERO };
    let mut e =
        Entities::new_entity(pos, DVec3::ZERO, EntityData::End(EndEntity::Fireball(DragonFireball { accel, shooter: Some(shooter) })));
    e.yaw = -(dir.x.atan2(dir.z).to_degrees() as f32);
    level.entities.insert(e)
}

/// Le tireur et ses parties ne déclenchent pas l'impact (`isEntityEqual`).
fn is_own(shooter: Option<EntityId>, o: &Entity, oid: EntityId) -> bool {
    let Some(s) = shooter else { return false };
    oid == s || matches!(&o.data, EntityData::End(EndEntity::Part { owner, .. }) if *owner == s)
}

/// `DamagingProjectileEntity.tick` + `DragonFireballEntity.onImpact`.
pub fn tick_fireball(level: &mut Level, e: &mut Entity, f: &mut DragonFireball, others: &mut FxHashMap<EntityId, Entity>) {
    let shooter_gone = f.shooter.map(|s| others.get(&s).map(|o| o.removed).unwrap_or(true)).unwrap_or(false);
    if shooter_gone || !level.is_loaded(BlockPos::from_vec(e.pos)) || !(-64.0..512.0).contains(&e.pos.y) {
        e.removed = true;
        return;
    }
    let from = e.pos + DVec3::new(0.0, 0.5, 0.0);
    let v = e.vel;
    let len = v.length();
    let mut to = from + v;
    let block = if len > 1e-9 { voxel_core::raycast::raycast_collision(level, from, v / len, len) } else { None };
    if let Some(h) = &block {
        to = h.point;
    }
    let mut hit = false;
    for (oid, o) in others.iter() {
        if o.removed || is_own(f.shooter, o, *oid) {
            continue;
        }
        let collidable = match &o.data {
            EntityData::Mob(m) => !m.is_dead() && !m.kind.is_projectile(),
            EntityData::End(EndEntity::Part { .. } | EndEntity::Crystal(_)) => true,
            _ => false,
        };
        if collidable && o.aabb().inflate(0.3, 0.3, 0.3).clip_segment(from, to).is_some() {
            hit = true;
            break;
        }
    }
    if !hit {
        hit = level
            .players
            .iter()
            .any(|p| !p.dead && p.mode != GameMode::Spectator && p.aabb().inflate(0.3, 0.3, 0.3).clip_segment(from, to).is_some());
    }
    if hit || block.is_some() {
        impact(level, e, f, others);
        return;
    }
    let in_water =
        crate::physics::fluid_at(level, BlockPos::from_vec(e.pos)).map(|f| f.kind == crate::physics::FluidKind::Water).unwrap_or(false);
    let k = if in_water { 0.8 } else { 0.95 };
    e.pos += v;
    e.vel = (v + f.accel) * k;
    e.yaw = -(e.vel.x.atan2(e.vel.z).to_degrees() as f32);
    if e.ticks.is_multiple_of(2) {
        level.broadcast(
            e.chunk(),
            None,
            S2C::Particles { kind: breath(), pos: e.pos + DVec3::new(0.0, 0.5, 0.0), spread: Vec3::ZERO, speed: 0.0, count: 1 },
        );
    }
}

/// Particule du souffle du dragon (`DRAGON_BREATH`, rendue en poussière magenta).
pub fn breath() -> ParticleKind {
    ParticleKind::Dust { r: 0.8, g: 0.2, b: 0.85 }
}

/// Impact : nuage de souffle (rayon 3 → 7 en 600 ticks, dégâts instantanés II), centré sur une
/// créature à moins de 4 blocs s'il y en a une ; évènement 2006.
fn impact(level: &mut Level, e: &mut Entity, f: &DragonFireball, others: &FxHashMap<EntityId, Entity>) {
    e.removed = true;
    let bb = Aabb::for_entity(e.pos, 1.0, 1.0).inflate(4.0, 2.0, 4.0);
    let mut at = e.pos;
    let near_player =
        level.players.iter().find(|p| !p.dead && p.aabb().intersects(&bb) && p.pos.distance_squared(e.pos) < 16.0).map(|p| p.pos);
    let near_mob = || {
        let mut v: Vec<(&EntityId, &Entity)> = others
            .iter()
            .filter(|(_, o)| matches!(&o.data, EntityData::Mob(m) if !m.is_dead() && !m.kind.is_projectile()))
            .filter(|(_, o)| !o.removed && o.aabb().intersects(&bb) && o.pos.distance_squared(e.pos) < 16.0)
            .collect();
        v.sort_unstable_by_key(|(id, _)| **id);
        v.first().map(|(_, o)| o.pos)
    };
    if let Some(p) = near_player.or_else(near_mob) {
        at = p;
    }
    let id = spawn_cloud(level, at, CloudKind::Fireball, f.shooter);
    let _ = id;
    let pitch = level.rng.next_f32() * 0.1 + 0.9;
    level.play_sound(e.pos, "entity.dragon_fireball.explode", SoundCategory::Hostile, 1.0, pitch, None);
    level.broadcast(
        e.chunk(),
        None,
        S2C::Particles { kind: breath(), pos: e.pos, spread: Vec3::new(1.5, 0.5, 1.5), speed: 0.0, count: 200 },
    );
}

// ------------------------------------------------------------------ nuage d'effet

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudKind {
    /// Souffle au sol (`SittingFlamingPhase`) : rayon 5, 200 ticks, dégâts instantanés I.
    Flame,
    /// Impact de boule de feu : rayon 3 → 7, 600 ticks, dégâts instantanés II.
    Fireball,
}

#[derive(Clone, Debug)]
pub struct Cloud {
    pub radius: f32,
    pub radius_per_tick: f32,
    pub duration: i32,
    pub wait_time: i32,
    pub reapplication: u32,
    pub amplifier: u8,
    pub owner: Option<EntityId>,
    /// Créatures déjà touchées -> tick à partir duquel elles peuvent l'être de nouveau.
    pub applied: FxHashMap<EntityId, u32>,
    pub color: u32,
    pub sent: Option<EntityMeta>,
}

impl Cloud {
    pub fn meta(&self) -> EntityMeta {
        EntityMeta { health: (self.radius * 10.0).round() / 10.0, variant: self.color, ..Default::default() }
    }
}

/// Crée un nuage de souffle du dragon.
pub fn spawn_cloud(level: &mut Level, pos: DVec3, kind: CloudKind, owner: Option<EntityId>) -> EntityId {
    let (radius, duration, rpt, amp) = match kind {
        CloudKind::Flame => (5.0, 200, 0.0, 0),
        CloudKind::Fireball => (3.0, 600, (7.0 - 3.0) / 600.0, 1),
    };
    let c = Cloud {
        radius,
        radius_per_tick: rpt,
        duration,
        wait_time: 20,
        reapplication: 20,
        amplifier: amp,
        owner,
        applied: FxHashMap::default(),
        // Couleur des particules DRAGON_BREATH (dessin original).
        color: 0xB040D0,
        sent: None,
    };
    let e = Entities::new_entity(pos, DVec3::ZERO, EntityData::End(EndEntity::Cloud(Box::new(c))));
    level.entities.insert(e)
}

/// `AreaEffectCloudEntity.tick` (serveur).
pub fn tick_cloud(level: &mut Level, e: &mut Entity, c: &mut Cloud, others: &mut FxHashMap<EntityId, Entity>) {
    let t = e.ticks;
    let meta_sync = |level: &mut Level, e: &Entity, c: &mut Cloud, waiting: bool| {
        let mut m = c.meta();
        m.flags = waiting as u32;
        if c.sent.as_ref() != Some(&m) {
            if c.sent.is_some() {
                level.broadcast(e.chunk(), None, S2C::EntityMeta { id: e.id, meta: m.clone() });
            }
            c.sent = Some(m);
        }
    };
    if t as i32 >= c.wait_time + c.duration {
        e.removed = true;
        return;
    }
    let waiting = (t as i32) < c.wait_time;
    if t.is_multiple_of(4) || waiting {
        // Particules (côté client en vanilla) : quelques points dans le disque.
        let r = c.radius;
        let n = if waiting { 1 } else { (r * r * 0.6).ceil() as u16 };
        level.broadcast(
            e.chunk(),
            None,
            S2C::Particles {
                kind: breath(),
                pos: e.pos + DVec3::new(0.0, 0.1, 0.0),
                spread: Vec3::new(r * 0.6, 0.05, r * 0.6),
                speed: 0.0,
                count: n,
            },
        );
    }
    meta_sync(level, e, c, waiting);
    if waiting {
        return;
    }
    if c.radius_per_tick != 0.0 {
        c.radius += c.radius_per_tick;
        if c.radius < 0.5 {
            e.removed = true;
            return;
        }
    }
    if !t.is_multiple_of(5) {
        return;
    }
    c.applied.retain(|_, until| t < *until);
    let r2 = (c.radius * c.radius) as f64;
    let bb = Aabb::for_entity(e.pos, c.radius as f64 * 2.0, 0.5);
    let owner_pos = c.owner.and_then(|o| others.get(&o).map(|x| x.pos));
    let j = (0.5 * (6u32 << c.amplifier) as f64 + 0.5) as i32;
    let heal = (0.5 * (4u32 << c.amplifier) as f64 + 0.5) as f32;
    let players: Vec<_> = level.players.iter().filter(|p| !p.dead && p.aabb().intersects(&bb)).cloned().collect();
    for p in players {
        if c.applied.contains_key(&p.id) {
            continue;
        }
        let (dx, dz) = (p.pos.x - e.pos.x, p.pos.z - e.pos.z);
        if dx * dx + dz * dz > r2 {
            continue;
        }
        c.applied.insert(p.id, t + c.reapplication);
        if p.mode == GameMode::Survival || p.mode == GameMode::Adventure {
            level.player_effects.push(PlayerEffect::Hurt {
                target: p.id,
                amount: j as f32,
                cause: DamageCause::Magic,
                from: owner_pos,
                scaled: false,
                fire_ticks: 0,
            });
        }
    }
    let mut ids: Vec<EntityId> = others
        .iter()
        .filter(|(_, o)| !o.removed && matches!(&o.data, EntityData::Mob(m) if !m.is_dead() && !m.kind.is_projectile()))
        .filter(|(_, o)| o.aabb().intersects(&bb))
        .map(|(id, _)| *id)
        .collect();
    ids.sort_unstable();
    for id in ids {
        if c.applied.contains_key(&id) {
            continue;
        }
        let Some(o) = others.get_mut(&id) else { continue };
        let (dx, dz) = (o.pos.x - e.pos.x, o.pos.z - e.pos.z);
        if dx * dx + dz * dz > r2 {
            continue;
        }
        c.applied.insert(id, t + c.reapplication);
        let undead = matches!(&o.data, EntityData::Mob(m) if m.kind.undead());
        if undead {
            if let EntityData::Mob(m) = &mut o.data {
                m.health = (m.health + heal).min(m.max_health);
            }
        } else {
            crate::mob::hurt_entity(level, o, j as f32, Src::Generic);
        }
    }
}
