//! Explosions (`Explosion.doExplosionA/B` 1.16.5) : 1352 rayons, résistance des blocs (+0.3)×0.3 par
//! pas de 0.3, dégâts `((d²+d)/2 × 7 × 2P + 1)` pondérés par l'exposition, recul, objets lâchés avec
//! probabilité 1/puissance (`survives_explosion`), contenu des conteneurs.
use crate::entity::{Entity, EntityData};
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::mob::{PlayerEffect, Src};
use crate::physics::fluid_at;
use crate::player::DamageCause;
use glam::{DVec3, Vec3};
use rustc_hash::{FxHashMap, FxHashSet};
use voxel_core::{registry, Aabb, BlockGetter, BlockPos, ItemStack};
use voxel_net::{EntityId, ParticleKind, SoundCategory, S2C};

fn resistance(level: &Level, p: BlockPos) -> Option<f32> {
    let s = level.block_state(p)?;
    let r = registry();
    let fluid = fluid_at(level, p).map(|_| 100.0f32);
    if r.is_air(s) && fluid.is_none() {
        return None;
    }
    let b = r.block_of(s).resistance;
    Some(b.max(fluid.unwrap_or(0.0)))
}

/// Blocs touchés (`doExplosionA`, partie blocs).
pub fn affected_blocks(level: &mut Level, pos: DVec3, power: f32) -> Vec<BlockPos> {
    let mut set: FxHashSet<BlockPos> = FxHashSet::default();
    for j in 0..16 {
        for k in 0..16 {
            for l in 0..16 {
                if !(j == 0 || j == 15 || k == 0 || k == 15 || l == 0 || l == 15) {
                    continue;
                }
                let mut d = DVec3::new(
                    (j as f32 / 15.0 * 2.0 - 1.0) as f64,
                    (k as f32 / 15.0 * 2.0 - 1.0) as f64,
                    (l as f32 / 15.0 * 2.0 - 1.0) as f64,
                );
                d /= d.length();
                let mut f = power * (0.7 + level.rng.next_f32() * 0.6);
                let mut p = pos;
                while f > 0.0 {
                    let bp = BlockPos::from_vec(p);
                    if !bp.in_height() && bp.y > 255 {
                        break;
                    }
                    match level.block_state(bp) {
                        None => break,
                        Some(_) => {
                            if let Some(r) = resistance(level, bp) {
                                f -= (r + 0.3) * 0.3;
                            }
                            if f > 0.0 && bp.in_height() && !registry().is_air(level.get(bp)) {
                                set.insert(bp);
                            }
                        }
                    }
                    p += d * 0.3f32 as f64;
                    f -= 0.22500001;
                }
            }
        }
    }
    let mut v: Vec<BlockPos> = set.into_iter().collect();
    v.sort();
    v
}

/// `getBlockDensity` : fraction des points de la boîte qui voient le centre.
pub fn exposure(level: &Level, center: DVec3, bb: &Aabb) -> f32 {
    let d0 = 1.0 / ((bb.max.x - bb.min.x) * 2.0 + 1.0);
    let d1 = 1.0 / ((bb.max.y - bb.min.y) * 2.0 + 1.0);
    let d2 = 1.0 / ((bb.max.z - bb.min.z) * 2.0 + 1.0);
    let d3 = (1.0 - (1.0 / d0).floor() * d0) / 2.0;
    let d4 = (1.0 - (1.0 / d2).floor() * d2) / 2.0;
    let (mut i, mut j) = (0u32, 0u32);
    let mut f = 0.0f32;
    while f <= 1.0 {
        let mut f1 = 0.0f32;
        while f1 <= 1.0 {
            let mut f2 = 0.0f32;
            while f2 <= 1.0 {
                let p = DVec3::new(
                    bb.min.x + (bb.max.x - bb.min.x) * f as f64 + d3,
                    bb.min.y + (bb.max.y - bb.min.y) * f1 as f64,
                    bb.min.z + (bb.max.z - bb.min.z) * f2 as f64 + d4,
                );
                let d = center - p;
                let len = d.length();
                if len < 1e-9 || voxel_core::raycast::raycast_collision(level, p, d / len, len - 1.0e-4).is_none() {
                    i += 1;
                }
                j += 1;
                f2 = (f2 as f64 + d2) as f32;
            }
            f1 = (f1 as f64 + d1) as f32;
        }
        f = (f as f64 + d0) as f32;
    }
    if j == 0 {
        0.0
    } else {
        i as f32 / j as f32
    }
}

/// `Explosion.Mode` : NONE (aucun bloc), BREAK (tous les objets lâchés, TNT), DESTROY (objets avec
/// probabilité 1/puissance, creeper).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    None,
    Break,
    Destroy,
}

/// Explosion complète. `others` : entités (hors exploseur).
pub fn explode(
    level: &mut Level,
    others: &mut FxHashMap<EntityId, Entity>,
    exploder: Option<EntityId>,
    pos: DVec3,
    power: f32,
    mode: Mode,
) {
    let destroy = mode != Mode::None;
    let blocks = affected_blocks(level, pos, power);
    let f2 = power as f64 * 2.0;
    let area =
        Aabb::from_coords(pos.x - f2 - 1.0, pos.y - f2 - 1.0, pos.z - f2 - 1.0, pos.x + f2 + 1.0, pos.y + f2 + 1.0, pos.z + f2 + 1.0);
    let damage_for = |dist_norm: f64, density: f64| -> (f32, f64) {
        let d10 = (1.0 - dist_norm) * density;
        ((((d10 * d10 + d10) / 2.0 * 7.0 * f2 + 1.0) as i32) as f32, d10)
    };
    // Entités du niveau.
    let mut ids: Vec<EntityId> =
        others.iter().filter(|(id, e)| Some(**id) != exploder && !e.removed && e.aabb().intersects(&area)).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    // Entités de l'End touchées (cristaux, parties du dragon) : traitées après la boucle (elles
    // modifient d'autres entités de la carte).
    let mut end_hits: Vec<(EntityId, f32)> = Vec::new();
    for id in ids {
        let Some(e) = others.get_mut(&id) else { continue };
        let dn = e.pos.distance(pos) / f2;
        if dn > 1.0 {
            continue;
        }
        let eye = match &e.data {
            EntityData::Mob(m) => e.pos.y + m.eye_height(),
            _ => e.pos.y + e.size().1 * 0.85,
        };
        let mut d = DVec3::new(e.pos.x - pos.x, eye - pos.y, e.pos.z - pos.z);
        let l = d.length();
        if l == 0.0 {
            continue;
        }
        d /= l;
        let density = exposure(level, pos, &e.aabb()) as f64;
        let (dmg, d10) = damage_for(dn, density);
        match &mut e.data {
            EntityData::Mob(_) => {
                crate::mob::hurt_entity(level, e, dmg, Src::Explosion { from: Some(pos) });
            }
            // `ItemEntity.health` = 5.
            EntityData::Item { .. } | EntityData::XpOrb { .. } if dmg >= 5.0 => e.removed = true,
            EntityData::End(_) => {
                if crate::end::is_attackable(e) {
                    end_hits.push((id, dmg));
                }
                continue;
            }
            _ => {}
        }
        e.vel += d * d10;
        e.moved = true;
    }
    for (id, dmg) in end_hits {
        crate::end::hurt(level, others, id, dmg, Src::Explosion { from: Some(pos) });
    }
    // Joueurs.
    let mut knock: FxHashMap<EntityId, DVec3> = FxHashMap::default();
    let players = level.players.clone();
    for p in &players {
        if p.dead || p.mode == voxel_core::GameMode::Spectator {
            continue;
        }
        let dn = p.pos.distance(pos) / f2;
        if dn > 1.0 {
            continue;
        }
        let mut d = DVec3::new(p.pos.x - pos.x, p.eye.y - pos.y, p.pos.z - pos.z);
        let l = d.length();
        if l == 0.0 {
            continue;
        }
        d /= l;
        let density = exposure(level, pos, &p.aabb()) as f64;
        let (dmg, d10) = damage_for(dn, density);
        level.player_effects.push(PlayerEffect::Hurt {
            target: p.id,
            amount: dmg,
            cause: DamageCause::Explosion,
            from: Some(pos),
            scaled: true,
            fire_ticks: 0,
        });
        knock.insert(p.id, d * d10);
    }
    // Effets (`doExplosionB`).
    let pitch = (1.0 + (level.rng.next_f32() - level.rng.next_f32()) * 0.2) * 0.7;
    level.play_sound(pos, "entity.generic.explode", SoundCategory::Blocks, 4.0, pitch, None);
    let destroyed = if destroy { blocks } else { Vec::new() };
    for p in &players {
        if p.pos.distance_squared(pos) < 4096.0 {
            let msg =
                S2C::Explosion { pos, power, knockback: knock.get(&p.id).copied().unwrap_or(DVec3::ZERO), destroyed: destroyed.clone() };
            level.player_effects.push(PlayerEffect::Message { target: p.id, msg });
        }
    }
    level.broadcast(
        voxel_core::ChunkPos::from_world(pos),
        None,
        S2C::Particles {
            kind: if power >= 2.0 && destroy { ParticleKind::LargeSmoke } else { ParticleKind::Explosion },
            pos,
            spread: Vec3::splat(power),
            speed: 0.0,
            count: 16,
        },
    );
    if !destroy {
        return;
    }
    let mut order = destroyed;
    // `Collections.shuffle(affectedBlockPositions, rand)`.
    for i in (1..order.len()).rev() {
        let j = level.rng.next_int(i as i32 + 1) as usize;
        order.swap(i, j);
    }
    let mut drops: Vec<(BlockPos, ItemStack)> = Vec::new();
    let explosion_tool = ItemStack::of("netherite_pickaxe", 1);
    for bp in order {
        let s = level.get(bp);
        if registry().is_air(s) {
            continue;
        }
        // `TNTBlock.onExplosionDestroy` : amorçage avec mèche courte.
        if registry().block_of(s).name == "tnt" {
            let fuse = level.rng.next_int(20) + 10;
            prime_tnt(level, bp, fuse, false);
            continue;
        }
        if level.rules.do_tile_drops {
            // Les tables de butin n'exigent pas l'outil (seul le joueur en a besoin) : outil neutre
            // capable de récolter tout bloc, sans enchantement (`TOOL = EMPTY` vanilla + `survives_explosion`).
            let items = crate::loot::block_drops(s, &explosion_tool, &mut level.rng);
            for it in items {
                if mode == Mode::Break || level.rng.next_f32() <= 1.0 / power {
                    // `handleExplosionDrops` : fusion par position.
                    if let Some((_, st)) =
                        drops.iter_mut().find(|(p, st)| *p == bp && st.can_stack_with(&it) && st.count as u32 + it.count as u32 <= 64)
                    {
                        st.count += it.count;
                    } else {
                        drops.push((bp, it));
                    }
                }
            }
            level.drop_container_contents(bp);
        }
        level.set_block(bp, voxel_core::registry::AIR, UPDATE_NEIGHBORS);
    }
    for (bp, it) in drops {
        level.spawn_drops(bp, vec![it]);
    }
}

// ------------------------------------------------------------------ TNT

/// Mèche par défaut (`TNTEntity.fuse` = 80 ticks).
pub const TNT_FUSE: i32 = 80;

/// `TNTBlock.explode` : retire le bloc et crée une TNT amorcée.
pub fn prime_tnt(level: &mut Level, pos: BlockPos, fuse: i32, sound: bool) -> EntityId {
    level.set_block(pos, voxel_core::registry::AIR, UPDATE_NEIGHBORS);
    let a = level.rng.next_f64() * std::f64::consts::TAU;
    let vel = DVec3::new(-a.sin() * 0.02, 0.2f32 as f64, -a.cos() * 0.02);
    let e = crate::entity::Entities::new_entity(
        DVec3::new(pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5),
        vel,
        EntityData::Tnt { fuse },
    );
    if sound {
        level.play_sound(e.pos, "entity.tnt.primed", SoundCategory::Blocks, 1.0, 1.0, None);
    }
    level.entities.insert(e)
}

/// Bloc TNT alimenté par la redstone (`onBlockAdded`/`neighborChanged`) : amorçage.
pub fn tnt_redstone_check(level: &mut Level, pos: BlockPos, state: voxel_core::BlockStateId) {
    if registry().block_of(state).name == "tnt" && crate::redstone::is_block_powered(level, pos) {
        prime_tnt(level, pos, TNT_FUSE, true);
    }
}

/// `TNTEntity.tick` : gravité 0.04, frottement 0.98 (0.7 au sol, rebond -0.5), explosion de puissance 4.
pub fn tick_tnt(level: &mut Level, e: &mut Entity, others: &mut FxHashMap<EntityId, Entity>) {
    let EntityData::Tnt { fuse } = &mut e.data else { return };
    *fuse -= 1;
    let f = *fuse;
    e.vel.y -= 0.04;
    let o = crate::physics::move_aabb(level, &e.aabb(), e.vel, 0.0, e.on_ground);
    e.pos += o.moved;
    e.on_ground = o.on_ground;
    if o.collided_x {
        e.vel.x = 0.0;
    }
    if o.collided_z {
        e.vel.z = 0.0;
    }
    if o.vertical_collision && !o.on_ground {
        e.vel.y = 0.0;
    }
    e.vel *= 0.98;
    if e.on_ground {
        e.vel *= DVec3::new(0.7, -0.5, 0.7);
    }
    if f <= 0 {
        e.removed = true;
        let p = e.pos + DVec3::new(0.0, 0.98 * 0.0625, 0.0);
        explode(level, others, Some(e.id), p, 4.0, Mode::Break);
    } else if f % 5 == 0 {
        level.broadcast(
            e.chunk(),
            None,
            S2C::Particles { kind: ParticleKind::Smoke, pos: e.pos + DVec3::new(0.0, 0.5, 0.0), spread: Vec3::ZERO, speed: 0.0, count: 1 },
        );
    }
}
