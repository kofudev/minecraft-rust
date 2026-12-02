//! Comportements des mobs de l'Overworld ajoutés : loup (apprivoisement, suivi, défense du maître),
//! chauve-souris (vol erratique), calmar (nage, encre), noyé (poursuite sous l'eau), sorcière
//! (potions), poisson d'argent (appel des congénères), piglin (lingot donné à la main).
use super::{can_see, current_target, eye, move_to, player, rng_f32, rng_int, Ctx};
use crate::entity::{Entity, EntityData};
use crate::level::Level;
use crate::mob::{self, Mob, MobKind, PlayerEffect, Src};
use crate::physics::FluidKind;
use crate::player::{DamageCause, PlayerState};
use glam::DVec3;
use voxel_core::{registry, BlockGetter, BlockPos, GameMode, ItemStack};
use voxel_net::{EntityEvent, EntityId, ParticleKind, SoundCategory, S2C};

/// Comportement par type (suite de `nether::tick_kind`).
pub fn tick_kind(c: &mut Ctx) {
    match c.m.kind {
        MobKind::Bat => tick_bat(c),
        MobKind::Squid => tick_squid(c),
        MobKind::Wolf => tick_wolf(c),
        MobKind::Drowned => tick_drowned(c),
        MobKind::Witch => tick_witch(c),
        MobKind::Silverfish => tick_silverfish(c),
        _ => {}
    }
}

fn attacker_of(src: Src) -> Option<EntityId> {
    match src {
        Src::Player { id, .. } | Src::Mob { id, .. } => Some(id),
        Src::Arrow { shooter, .. } | Src::Fireball { shooter, .. } => shooter,
        _ => None,
    }
}

fn attacker_pos(src: Src) -> Option<DVec3> {
    match src {
        Src::Player { pos, .. } | Src::Mob { pos, .. } => Some(pos),
        Src::Arrow { from, .. } | Src::Fireball { from, .. } | Src::Explosion { from } => from,
        _ => None,
    }
}

/// Réactions aux dégâts (mob encore vivant).
pub fn on_hurt(level: &mut Level, e: &mut Entity, m: &mut Mob, src: Src) {
    match m.kind {
        // `PiglinTasks.func_234468_a_` : frappé en admirant, il lâche l'objet sans troquer.
        MobKind::Piglin if !m.off_hand.is_empty() => {
            let it = std::mem::take(&mut m.off_hand);
            m.timer = 0;
            mob::drop_item(level, e.pos, it);
        }
        // `SummonSilverfishGoal.notifyHurt` : appel après 20 ticks.
        MobKind::Silverfish if attacker_of(src).is_some() && m.timer == 0 => m.timer = 20,
        // `SquidEntity.squirtInk` + fuite (FleeGoal : vitesse ×3 à l'opposé).
        MobKind::Squid => {
            let p = (level.rng.next_f32() - level.rng.next_f32()) * 0.2 + 1.0;
            level.play_sound(e.pos, "entity.squid.squirt", SoundCategory::Neutral, 0.4, p, None);
            level.broadcast(
                e.chunk(),
                None,
                S2C::Particles { kind: ParticleKind::LargeSmoke, pos: e.pos, spread: glam::Vec3::splat(0.4), speed: 0.1, count: 30 },
            );
            if let Some(a) = attacker_pos(src) {
                m.fly_target = Some((e.pos - a).normalize_or_zero() * 0.6);
                m.timer = 0;
            }
        }
        MobKind::Wolf => m.sitting = false,
        _ => {}
    }
}

/// Interaction joueur (clic droit) sur un mob vivant : loup (os, assis), piglin (lingot d'or).
pub fn interact(level: &mut Level, p: &mut PlayerState, _id: EntityId, pos: DVec3, m: &mut Mob) -> bool {
    let held = p.inv.held().clone();
    let consume = |p: &mut PlayerState| {
        if p.mode != GameMode::Creative {
            p.inv.held_mut().shrink(1);
            p.send_inventory();
        }
    };
    match m.kind {
        MobKind::Wolf => {
            if m.owner == Some(p.id) && held.name() != "bone" {
                // `func_233687_w_` : assis / debout.
                m.sitting = !m.sitting;
                m.target = None;
                m.mob_target = None;
                m.brain.nav.stop();
                return true;
            }
            if m.owner.is_none() && held.name() == "bone" && m.target.is_none() {
                consume(p);
                // `WolfEntity.func_230254_b_` : 1 chance sur 3.
                let ok = level.rng.next_int(3) == 0;
                let chunk = voxel_core::ChunkPos::from_world(pos);
                let kind = if ok { ParticleKind::Heart } else { ParticleKind::Smoke };
                if ok {
                    m.owner = Some(p.id);
                    m.sitting = true;
                    m.persistent = true;
                    m.max_health = 20.0;
                    m.health = 20.0;
                    m.brain.nav.stop();
                }
                level.broadcast(
                    chunk,
                    None,
                    S2C::Particles { kind, pos: pos + DVec3::new(0.0, 0.6, 0.0), spread: glam::Vec3::splat(0.4), speed: 0.02, count: 7 },
                );
                return true;
            }
            false
        }
        MobKind::Piglin => {
            if held.name() != "gold_ingot" || !m.off_hand.is_empty() || m.is_baby() || m.target.is_some() {
                return false;
            }
            consume(p);
            m.off_hand = ItemStack::of("gold_ingot", 1);
            m.timer = super::nether::ADMIRE_TICKS;
            m.brain.nav.stop();
            level.play_sound(pos, "entity.piglin.admiring_item", SoundCategory::Hostile, 1.0, 1.0, None);
            true
        }
        _ => false,
    }
}

// ------------------------------------------------------------------ loup

/// Position de la cible mob vivante (loup).
pub fn mob_target_pos(c: &Ctx) -> Option<DVec3> {
    let id = c.m.mob_target?;
    match c.others.get(&id) {
        Some(o) if !o.removed && matches!(&o.data, EntityData::Mob(om) if !om.is_dead()) => Some(o.pos),
        _ => None,
    }
}

/// `MeleeAttackGoal` contre `mob_target` : recalcul du chemin, coup toutes les 20 ticks à portée.
pub fn mob_melee_tick(c: &mut Ctx, cooldown: &mut i32, delay: &mut i32) {
    let Some(id) = c.m.mob_target else { return };
    let Some((tpos, tw)) = c.others.get(&id).map(|o| (o.pos, o.size().0)) else { return };
    c.m.brain.look.set(tpos + DVec3::new(0.0, 0.5, 0.0), 30.0, 30.0);
    *delay -= 1;
    if *delay <= 0 {
        *delay = 4 + rng_int(c, 7);
        move_to(c, tpos, 1.0);
    }
    *cooldown = (*cooldown - 1).max(0);
    let (w, _) = c.m.size();
    let reach = w * 2.0 * w * 2.0 + tw;
    if c.e.pos.distance_squared(tpos) <= reach && *cooldown == 0 {
        *cooldown = 20;
        c.level.broadcast(c.e.chunk(), None, S2C::EntityEvent { id: c.e.id, event: EntityEvent::SwingMainHand });
        let dmg = c.m.attack_damage();
        let src = Src::Mob { id: c.e.id, pos: c.e.pos };
        if let Some(o) = c.others.get_mut(&id) {
            mob::hurt_entity(c.level, o, dmg, src);
        }
    }
}

/// `FollowOwnerGoal.tick` : chemin vers le maître toutes les 10 ticks, téléportation au-delà de 12 blocs.
pub fn follow_owner_tick(c: &mut Ctx, recalc: &mut i32) {
    let Some(o) = c.m.owner.and_then(|id| player(c.level, id)) else { return };
    c.m.brain.look.set(o.eye, 10.0, 40.0);
    *recalc -= 1;
    if *recalc > 0 {
        return;
    }
    *recalc = 10;
    if o.pos.distance_squared(c.e.pos) >= 144.0 {
        teleport_near(c, o.pos);
    } else {
        move_to(c, o.pos, 1.0);
    }
}

/// `tryToTeleportNearEntity` : 10 essais à ±3 blocs (±1 en hauteur), sol solide et place libre.
fn teleport_near(c: &mut Ctx, target: DVec3) {
    let bp = BlockPos::from_vec(target);
    for _ in 0..10 {
        let dx = rng_int(c, 7) - 3;
        let dy = rng_int(c, 3) - 1;
        let dz = rng_int(c, 7) - 3;
        if dx.abs() < 2 && dz.abs() < 2 {
            continue;
        }
        let p = BlockPos::new(bp.x + dx, bp.y + dy, bp.z + dz);
        let floor = c.level.get(p.down());
        let solid = !registry().collision_shape(floor).is_empty() && registry().block_of(floor).name != "magma_block";
        let dest = DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5);
        let bb = c.m.aabb(dest);
        if solid
            && c.level.is_loaded(p)
            && crate::physics::no_collision(c.level, &bb)
            && mob::fluid_depth(c.level, &bb, FluidKind::Lava).0 <= 0.0
        {
            c.e.pos = dest;
            c.e.vel = DVec3::ZERO;
            c.m.brain.nav.stop();
            return;
        }
    }
}

fn tick_wolf(c: &mut Ctx) {
    if c.m.mob_target.is_some() && mob_target_pos(c).is_none() {
        c.m.mob_target = None;
    }
    let Some(owner) = c.m.owner else { return };
    if c.m.sitting || c.m.mob_target.is_some() {
        return;
    }
    let Some(op) = player(c.level, owner).map(|p| p.pos) else { return };
    // OwnerHurtTargetGoal : mob que le maître vient de frapper ; OwnerHurtByTargetGoal (approché) :
    // mob hostile qui attaque le maître à moins de 16 blocs. Ni creepers, ni ghasts, ni loups du même maître.
    let mut found = None;
    for (id, o) in c.others.iter() {
        let EntityData::Mob(om) = &o.data else { continue };
        if o.removed || om.is_dead() || om.kind.is_projectile() || matches!(om.kind, MobKind::Creeper | MobKind::Ghast) {
            continue;
        }
        if om.kind == MobKind::Wolf && om.owner == Some(owner) {
            continue;
        }
        let hit_by_owner = om.last_attacker == Some(owner) && o.ticks.saturating_sub(om.revenge_tick) <= 2;
        let attacking_owner = om.target == Some(owner) && om.aggressive && o.pos.distance_squared(op) < 256.0;
        if hit_by_owner || attacking_owner {
            found = Some(*id);
            if hit_by_owner {
                break;
            }
        }
    }
    c.m.mob_target = found;
}

// ------------------------------------------------------------------ chauve-souris, calmar, noyé

/// `BatEntity.updateAITasks` (vol erratique ; la suspension au plafond est absente).
fn tick_bat(c: &mut Ctx) {
    let pos = c.e.pos;
    let invalid = match c.m.fly_target {
        Some(t) => !registry().is_air(c.level.get(BlockPos::from_vec(t))) || t.y < 1.0,
        None => true,
    };
    if invalid || rng_int(c, 30) == 0 || c.m.fly_target.map(|t| t.distance_squared(pos) < 4.0).unwrap_or(false) {
        let p = BlockPos::new(
            pos.x.floor() as i32 + rng_int(c, 7) - rng_int(c, 7),
            pos.y.floor() as i32 + rng_int(c, 6) - 2,
            pos.z.floor() as i32 + rng_int(c, 7) - rng_int(c, 7),
        );
        c.m.fly_target = Some(DVec3::new(p.x as f64, p.y as f64, p.z as f64));
    }
    let t = c.m.fly_target.unwrap_or(pos);
    let d = DVec3::new(t.x + 0.5 - pos.x, t.y + 0.1 - pos.y, t.z + 0.5 - pos.z);
    let v = c.e.vel;
    let nv = v + DVec3::new((d.x.signum() * 0.5 - v.x) * 0.1, (d.y.signum() * 0.7 - v.y) * 0.1, (d.z.signum() * 0.5 - v.z) * 0.1);
    c.e.vel = nv;
    let yaw = (nv.z.atan2(nv.x).to_degrees() as f32) - 90.0;
    c.e.yaw += super::wrap(yaw - c.e.yaw);
    c.e.head_yaw = c.e.yaw;
}

/// `SquidEntity.livingTick` + `MoveRandomGoal` : poussées périodiques dans une direction aléatoire.
fn tick_squid(c: &mut Ctx) {
    let in_water = mob::fluid_depth(c.level, &c.m.aabb(c.e.pos), FluidKind::Water).0 > 0.0;
    if !in_water {
        return;
    }
    if c.m.idle_time > 100 {
        c.m.fly_target = Some(DVec3::ZERO);
    } else if rng_int(c, 50) == 0 || c.m.fly_target.is_none() {
        let f = rng_f32(c) as f64 * std::f64::consts::TAU;
        let y = -0.1 + rng_f32(c) as f64 * 0.2;
        c.m.fly_target = Some(DVec3::new(f.cos() * 0.2, y, f.sin() * 0.2));
    }
    // Cycle de nage (~2π / 0.1 rad) : poussée à pleine vitesse puis décroissance 0.9.
    c.m.timer += 1;
    let phase = c.m.timer % 63;
    let speed = if phase < 47 { 1.0 } else { 0.9f64.powi(phase - 46) };
    let v = c.m.fly_target.unwrap_or(DVec3::ZERO) * speed;
    c.e.vel = v;
    if v.length_squared() > 1e-6 {
        c.e.yaw = -(v.x.atan2(v.z).to_degrees() as f32);
    }
}

/// `DrownedEntity.MoveHelper` : dans l'eau, nage directement vers sa cible (y compris verticalement).
fn tick_drowned(c: &mut Ctx) {
    let Some(t) = current_target(c) else { return };
    let in_water = mob::fluid_depth(c.level, &c.m.aabb(c.e.pos), FluidKind::Water).0 > 0.0;
    if !in_water {
        return;
    }
    let d = t.pos - c.e.pos;
    let len = d.length().max(1e-6);
    let f2 = c.m.speed() as f64;
    c.e.vel += DVec3::new(f2 * d.x * 0.005, f2 * (d.y / len) * 0.1, f2 * d.z * 0.005);
}

// ------------------------------------------------------------------ sorcière

/// Potions (`WitchEntity.attackEntityWithRangedAttack`). Le jeu n'a pas d'entité potion jetable :
/// la potion lancée s'applique directement à la cible (coup au but, durée pleine).
pub fn witch_attack_tick(c: &mut Ctx, see_time: &mut i32) {
    let Some(t) = current_target(c) else { return };
    let sees = can_see(c.level, eye(c), t.eye);
    if sees {
        *see_time += 1;
    } else {
        *see_time = 0;
    }
    let d0 = c.e.pos.distance_squared(t.pos);
    if d0 <= 100.0 && *see_time >= 20 {
        c.m.brain.nav.stop();
    } else {
        move_to(c, t.pos, 1.0);
    }
    c.m.brain.look.set(t.eye, 30.0, 30.0);
    if !c.m.main_hand.is_empty() {
        return; // en train de boire
    }
    c.m.bow_use = c.m.bow_use.saturating_sub(1);
    if c.m.bow_use > 0 || !sees || d0 > 100.0 {
        return;
    }
    c.m.bow_use = 60;
    let f = DVec3::new(t.pos.x - c.e.pos.x, 0.0, t.pos.z - c.e.pos.z).length();
    let r = rng_f32(c);
    let (name, duration) = if f >= 8.0 {
        ("slowness", 1800)
    } else if r < 0.5 {
        ("poison", 900)
    } else if f <= 3.0 && rng_f32(c) < 0.25 {
        ("weakness", 1800)
    } else {
        ("instant_damage", 0)
    };
    let p = 0.8 + rng_f32(c) * 0.4;
    c.level.play_sound(c.e.pos, "entity.witch.throw", SoundCategory::Hostile, 1.0, p, None);
    c.level.play_sound(t.pos, "entity.splash_potion.break", SoundCategory::Neutral, 1.0, p, None);
    c.level.broadcast(
        c.e.chunk(),
        None,
        S2C::Particles {
            kind: ParticleKind::Splash,
            pos: t.pos + DVec3::new(0.0, 1.0, 0.0),
            spread: glam::Vec3::splat(0.5),
            speed: 0.1,
            count: 20,
        },
    );
    if name == "instant_damage" {
        c.level.player_effects.push(PlayerEffect::Hurt {
            target: t.id,
            amount: 6.0,
            cause: DamageCause::Magic,
            from: None,
            scaled: true,
            fire_ticks: 0,
        });
    } else {
        c.level.player_effects.push(PlayerEffect::Effect { target: t.id, name, duration, amp: 0 });
    }
}

/// Boisson de soin (`WitchEntity.livingTick` : 5 % si blessée, 32 ticks) ; les autres potions bues sont absentes.
fn tick_witch(c: &mut Ctx) {
    if !c.m.main_hand.is_empty() {
        c.m.attack_step -= 1;
        if c.m.attack_step <= 0 {
            c.m.main_hand = ItemStack::EMPTY;
            c.m.health = (c.m.health + 4.0).min(c.m.max_health);
        }
    } else if c.m.health < c.m.max_health && rng_f32(c) < 0.05 {
        c.m.main_hand = crate::potion::make_potion("potion", "healing");
        c.m.attack_step = 32;
        let p = 0.8 + rng_f32(c) * 0.4;
        c.level.play_sound(c.e.pos, "entity.witch.drink", SoundCategory::Hostile, 1.0, p, None);
    }
}

// ------------------------------------------------------------------ poisson d'argent

/// `SummonSilverfishGoal.tick` : libère les blocs infestés à ±10/±5/±10 (s'arrête au hasard).
fn tick_silverfish(c: &mut Ctx) {
    if c.m.timer <= 0 {
        return;
    }
    c.m.timer -= 1;
    if c.m.timer > 0 {
        return;
    }
    let bp = BlockPos::from_vec(c.e.pos);
    let order = |n: i32| {
        let mut v = vec![0];
        for i in 1..=n {
            v.push(i);
            v.push(-i);
        }
        v
    };
    for dy in order(5) {
        for dx in order(10) {
            for dz in order(10) {
                let p = BlockPos::new(bp.x + dx, bp.y + dy, bp.z + dz);
                let name = registry().block_of(c.level.get(p)).name.clone();
                let Some(base) = name.strip_prefix("infested_") else { continue };
                if c.level.rules.mob_griefing {
                    c.level.destroy_block(p, false, None);
                } else {
                    let s = registry().default_state(base);
                    c.level.set_block(p, s, crate::level::UPDATE_NEIGHBORS);
                }
                // `SilverfishBlock.spawnAdditionalDrops` : un poisson d'argent sort du bloc.
                mob::spawn_mob(c.level, MobKind::Silverfish, DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5), 0.0);
                if rng_int(c, 2) == 0 {
                    return;
                }
            }
        }
    }
}
