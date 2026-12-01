//! Combat joueur → entité (cooldown d'attaque 1.9+, critiques, recul), `PlayerEntity.attackTargetEntityWithCurrentItem`.
use glam::DVec3;
use voxel_core::GameMode;
use voxel_game::entity::EntityData;
use voxel_game::items;
use voxel_game::player::PlayerState;
use voxel_game::Level;
use voxel_net::{EntityEvent, EntityId, SoundCategory, S2C};

/// Force d'attaque (`getCooledAttackStrength(0.5)`).
pub fn attack_strength(p: &PlayerState) -> f32 {
    let (_, speed) = items::attack_stats(p.inv.held());
    let period = 20.0 / speed;
    ((p.attack_ticks as f32 + 0.5) / period).clamp(0.0, 1.0)
}

/// Attaque de l'entité `id` par le joueur.
pub fn attack(level: &mut Level, p: &mut PlayerState, id: EntityId) {
    if p.dead || p.mode == GameMode::Spectator || id == p.id {
        return;
    }
    let eye = p.eye();
    let strength = attack_strength(p);
    let held = p.inv.held().clone();
    let (base, _) = items::attack_stats(&held);
    let crit = strength > 0.9 && p.body.fall_distance > 0.0 && !p.body.on_ground && !p.body.in_water && !p.body.sprinting;
    let knock_bonus = if p.body.sprinting && strength > 0.9 { 1.0 } else { 0.0 };
    let yaw = p.body.yaw.to_radians();
    let Some(e) = level.entities.map.get_mut(&id) else { return };
    if e.pos.distance_squared(eye) > 36.0 {
        return;
    }
    let EntityData::Mob(m) = &mut e.data else { return };
    let mut dmg = base * (0.2 + strength * strength * 0.8);
    if crit {
        dmg *= 1.5;
    }
    if m.hurt_time > 10 {
        return;
    }
    m.health -= dmg;
    m.hurt_time = 20;
    m.last_attacker = Some(p.id);
    // Recul (`LivingEntity.applyKnockback` 0.4 + bonus sprint 0.5).
    let k = 0.4 + knock_bonus * 0.5;
    let (sx, cz) = (yaw.sin() as f64, yaw.cos() as f64);
    let h = DVec3::new(-sx, 0.0, cz).normalize_or_zero() * k;
    e.vel = DVec3::new(e.vel.x / 2.0 + h.x, if e.on_ground { (e.vel.y / 2.0 + k).min(0.4) } else { e.vel.y }, e.vel.z / 2.0 + h.z);
    e.moved = true;
    let pos = e.pos;
    let dead = m.health <= 0.0;
    let chunk = e.chunk();
    if dead {
        e.removed = true;
    }
    level.broadcast(chunk, None, S2C::EntityEvent { id, event: if dead { EntityEvent::Death } else { EntityEvent::Hurt } });
    level.broadcast(chunk, None, S2C::EntityVelocity { id, vel: level_vel(level, id) });
    let snd = if crit {
        level.broadcast(chunk, None, S2C::EntityEvent { id, event: EntityEvent::CriticalHit });
        "entity.player.attack.crit"
    } else if knock_bonus > 0.0 {
        "entity.player.attack.knockback"
    } else if strength > 0.9 {
        "entity.player.attack.strong"
    } else {
        "entity.player.attack.weak"
    };
    level.play_sound(pos, snd, SoundCategory::Players, 1.0, 1.0, None);
    p.attack_ticks = 0;
    p.add_exhaustion(0.1);
    if held.is_damageable() && p.mode != GameMode::Creative {
        let wear = if matches!(items::tool_of(held.item), Some((items::ToolKind::Sword, _))) { 1 } else { 2 };
        let h = p.inv.held_mut();
        h.damage = h.damage.saturating_add(wear);
        if h.damage >= h.max_damage() {
            *h = voxel_core::ItemStack::EMPTY;
            level.play_sound(p.body.pos, "entity.item.break", SoundCategory::Players, 0.8, 0.8, None);
        }
        p.send_inventory();
    }
}

fn level_vel(level: &Level, id: EntityId) -> DVec3 {
    level.entities.map.get(&id).map(|e| e.vel).unwrap_or(DVec3::ZERO)
}

