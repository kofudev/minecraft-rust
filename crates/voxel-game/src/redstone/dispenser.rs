//! Distributeur / dropper (`DispenserBlock`, `DropperBlock`) : éjection d'un objet (comportement par
//! défaut `DefaultDispenseItemBehavior`). Les comportements spéciaux du distributeur (flèches, seaux,
//! feu, TNT, oeufs...) ne sont pas implémentés : l'objet est éjecté comme un dropper.
use super::{p, pb, with, withb, Rk};
use crate::entity::Entities;
use crate::level::Level;
use glam::{DVec3, Vec3};
use voxel_core::{registry, BlockEntity, BlockPos, BlockStateId, Direction, ItemStack};
use voxel_net::{ParticleKind, SoundCategory, S2C};

fn facing(s: BlockStateId) -> Direction {
    Direction::from_name(p(s, "facing")).unwrap_or(Direction::North)
}

/// `DispenserBlock.neighborChanged`.
pub fn neighbor_changed(level: &mut Level, pos: BlockPos, s: BlockStateId) {
    let powered = super::is_block_powered(level, pos) || super::is_block_powered(level, pos.up());
    let triggered = pb(s, "triggered");
    if powered && !triggered {
        level.schedule_tick(pos, 4);
        level.set_block(pos, withb(s, "triggered", true), 0);
    } else if !powered && triggered {
        level.set_block(pos, withb(s, "triggered", false), 0);
    }
}

/// Tick : éjection.
pub fn tick(level: &mut Level, pos: BlockPos, s: BlockStateId) {
    let slot = {
        let Some(BlockEntity::Container { items, .. }) = level.block_entity(pos) else { return click_fail(level, pos) };
        let n: Vec<usize> = items.iter().enumerate().filter(|(_, i)| !i.is_empty()).map(|(k, _)| k).collect();
        n
    };
    if slot.is_empty() {
        return click_fail(level, pos);
    }
    // getDispenseSlot : choix uniforme parmi les emplacements non vides.
    let mut chosen = slot[0];
    for (j, k) in slot.iter().enumerate() {
        if level.rng.next_int(j as i32 + 1) == 0 {
            chosen = *k;
        }
    }
    let dir = facing(s);
    let is_dropper = super::rk(s) == Rk::Dropper;
    let mut one = {
        let Some(BlockEntity::Container { items, .. }) = level.block_entity(pos) else { return };
        let mut st = items[chosen].clone();
        st.split(1)
    };
    if is_dropper {
        // Conteneur en face : insertion, sinon éjection.
        if let Some(rest) = insert_into(level, pos.relative(dir), &mut one) {
            if !rest {
                remove_one(level, pos, chosen);
                return;
            }
            return; // plein : l'objet reste dans le dropper
        }
    }
    remove_one(level, pos, chosen);
    eject(level, pos, dir, one);
}

fn remove_one(level: &mut Level, pos: BlockPos, slot: usize) {
    if let Some(BlockEntity::Container { items, .. }) = level.block_entity_mut(pos) {
        items[slot].shrink(1);
    }
}

fn click_fail(level: &mut Level, pos: BlockPos) {
    level.play_sound(pos.center(), "block.dispenser.fail", SoundCategory::Blocks, 1.0, 1.2, None);
}

/// Insère `one` dans un conteneur en `pos`. `None` : pas de conteneur ; `Some(true)` plein ; `Some(false)` inséré.
fn insert_into(level: &mut Level, pos: BlockPos, one: &mut ItemStack) -> Option<bool> {
    let be = level.block_entity_mut(pos)?;
    let BlockEntity::Container { items, .. } = be else { return None };
    for it in items.iter_mut() {
        if !it.is_empty() && it.can_stack_with(one) && it.count < it.max_stack() {
            it.count += 1;
            return Some(false);
        }
    }
    for it in items.iter_mut() {
        if it.is_empty() {
            *it = one.clone();
            return Some(false);
        }
    }
    Some(true)
}

/// `DefaultDispenseItemBehavior.doDispense` (vitesse 6) + son 1000 + particules 2000.
fn eject(level: &mut Level, pos: BlockPos, dir: Direction, stack: ItemStack) {
    let (ox, oy, oz) = dir.offset();
    let c = pos.center();
    let x = c.x + 0.7 * ox as f64;
    let mut y = c.y + 0.7 * oy as f64;
    let z = c.z + 0.7 * oz as f64;
    y -= if dir.axis() == voxel_core::Axis::Y { 0.125 } else { 0.15625 };
    let d3 = level.rng.next_f64() * 0.1 + 0.2;
    let speed = 6.0;
    let vel = DVec3::new(
        level.rng.gaussian() * 0.0075 * speed + ox as f64 * d3,
        level.rng.gaussian() * 0.0075 * speed + 0.2,
        level.rng.gaussian() * 0.0075 * speed + oz as f64 * d3,
    );
    level.entities.spawn_item(DVec3::new(x, y, z), vel, stack, 10);
    level.play_sound(pos.center(), "block.dispenser.dispense", SoundCategory::Blocks, 1.0, 1.0, None);
    level.broadcast(
        pos.chunk(),
        None,
        S2C::Particles { kind: ParticleKind::Smoke, pos: DVec3::new(x, y + 0.2, z), spread: Vec3::splat(0.1), speed: 0.01, count: 10 },
    );
    let _ = (with, registry, Entities::default);
}
