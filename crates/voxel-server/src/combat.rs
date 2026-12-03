//! Combat joueur → entité (cooldown d'attaque 1.9+, critiques, recul), `PlayerEntity.attackTargetEntityWithCurrentItem`.
use voxel_core::GameMode;
use voxel_game::entity::EntityData;
use voxel_game::items;
use voxel_game::mob;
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
    // Force (+3 par niveau) et faiblesse (-4 par niveau) : modificateurs additifs de dégâts d'attaque.
    let base = (base + p.effect_amp("strength").map(|a| 3.0 * (a as f32 + 1.0)).unwrap_or(0.0)
        - p.effect_amp("weakness").map(|a| 4.0 * (a as f32 + 1.0)).unwrap_or(0.0))
    .max(0.0);
    let crit = strength > 0.9 && p.body.fall_distance > 0.0 && !p.body.on_ground && !p.body.in_water && !p.body.sprinting;
    let knock_bonus = if p.body.sprinting && strength > 0.9 { 1.0 } else { 0.0 };
    let yaw = p.body.yaw.to_radians();
    // Parties du dragon et cristaux de l'End : entités non vivantes (pas de bonus d'enchantement ni de
    // recul) ; l'usure de l'arme ne vaut que pour les parties (la cible devient le dragon).
    if let Some(e) = level.entities.map.get(&id).filter(|e| voxel_game::end::is_attackable(e)) {
        if e.pos.distance_squared(eye) > 36.0 && e.aabb().center().distance_squared(eye) > 36.0 {
            return;
        }
        let part = matches!(&e.data, EntityData::End(voxel_game::end::EndEntity::Part { .. }));
        let pos = e.pos;
        let mut dmg = base * (0.2 + strength * strength * 0.8);
        if crit {
            dmg *= 1.5;
        }
        let applied = voxel_game::end::player_attack(level, id, dmg, p.id, p.body.pos);
        p.attack_ticks = 0;
        if !applied {
            level.play_sound(pos, "entity.player.attack.nodamage", SoundCategory::Players, 1.0, 1.0, None);
            return;
        }
        let snd = if crit {
            "entity.player.attack.crit"
        } else if knock_bonus > 0.0 {
            "entity.player.attack.knockback"
        } else if strength > 0.9 {
            "entity.player.attack.strong"
        } else {
            "entity.player.attack.weak"
        };
        level.play_sound(pos, snd, SoundCategory::Players, 1.0, 1.0, None);
        p.add_exhaustion(0.1);
        if part && held.is_damageable() && p.mode != GameMode::Creative {
            let wear = if matches!(items::tool_of(held.item), Some((items::ToolKind::Sword, _))) { 1 } else { 2 };
            let h = p.inv.held_mut();
            let wear = voxel_game::enchanting::damage_after_unbreaking(h, wear, &mut level.rng);
            h.damage = h.damage.saturating_add(wear);
            if h.damage >= h.max_damage() {
                *h = voxel_core::ItemStack::EMPTY;
                level.play_sound(p.body.pos, "entity.item.break", SoundCategory::Players, 0.8, 0.8, None);
            }
            p.send_inventory();
        }
        return;
    }
    let Some(mut e) = level.entities.map.remove(&id) else { return };
    if e.pos.distance_squared(eye) > 36.0 || !matches!(&e.data, EntityData::Mob(m) if !m.is_dead()) {
        level.entities.map.insert(id, e);
        return;
    }
    // Enchantements (`EnchantmentHelper.getModifierForCreature`), aura de feu, butin.
    let (undead, arthropod) = match &e.data {
        EntityData::Mob(m) => (m.kind.undead(), m.kind.arthropod()),
        _ => (false, false),
    };
    let mut bonus = 0.0;
    let sharp = held.enchantment_level("sharpness");
    if sharp > 0 {
        bonus += 0.5 * sharp as f32 + 0.5;
    }
    if undead {
        bonus += 2.5 * held.enchantment_level("smite") as f32;
    }
    if arthropod {
        bonus += 2.5 * held.enchantment_level("bane_of_arthropods") as f32;
    }
    let mut dmg = base * (0.2 + strength * strength * 0.8);
    if crit {
        dmg *= 1.5;
    }
    dmg += bonus * strength;
    let fire = held.enchantment_level("fire_aspect");
    if fire > 0 {
        if let EntityData::Mob(m) = &mut e.data {
            m.fire_ticks = m.fire_ticks.max(fire as i32 * 4 * 20);
        }
    }
    let looting = held.enchantment_level("looting");
    let applied = mob::hurt_entity(level, &mut e, dmg, mob::Src::Player { id: p.id, pos: p.body.pos, looting });
    let kb = knock_bonus as u8 + held.enchantment_level("knockback");
    if applied && kb > 0 {
        // Recul supplémentaire dans la direction du regard (`applyKnockback(i × 0.5, sin, -cos)`).
        e.vel = mob::knockback(e.vel, e.on_ground, kb as f64 * 0.5, yaw.sin() as f64, -(yaw.cos() as f64));
        let chunk = e.chunk();
        level.broadcast(chunk, None, S2C::EntityVelocity { id, vel: e.vel });
    }
    e.moved = true;
    let pos = e.pos;
    let chunk = e.chunk();
    level.entities.map.insert(id, e);
    if !applied {
        level.play_sound(pos, "entity.player.attack.nodamage", SoundCategory::Players, 1.0, 1.0, None);
        p.attack_ticks = 0;
        return;
    }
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
        let wear = voxel_game::enchanting::damage_after_unbreaking(h, wear, &mut level.rng);
        h.damage = h.damage.saturating_add(wear);
        if h.damage >= h.max_damage() {
            *h = voxel_core::ItemStack::EMPTY;
            level.play_sound(p.body.pos, "entity.item.break", SoundCategory::Players, 0.8, 0.8, None);
        }
        p.send_inventory();
    }
}
