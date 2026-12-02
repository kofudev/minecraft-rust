//! Projectiles lancés (`ThrowableEntity` 1.16.5) : boule de neige, œuf, perle d'ender, potion jetable.
//! Physique vanilla : gravité 0.03, traînée 0.99 (0.8 dans l'eau), boîte 0.25, vitesse de lancer 1.5.
use crate::entity::{Entities, Entity, EntityData};
use crate::level::Level;
use crate::mob::{self, MobKind, PlayerEffect, Src};
use crate::player::PlayerState;
use crate::projectile::shoot_vel;
use glam::DVec3;
use rustc_hash::FxHashMap;
use voxel_core::{BlockPos, GameMode, ItemStack};
use voxel_net::{EntityEvent, EntityId, SoundCategory, S2C};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThrownKind {
    Snowball,
    Egg,
    EnderPearl,
    /// `PotionEntity` (potion jetable) : gravité 0.05, éclaboussure de rayon 4 à l'impact.
    SplashPotion,
    /// `ExperienceBottleEntity` (fiole d'expérience) : gravité 0.07, 3 à 11 points d'XP à l'impact.
    ExpBottle,
}

impl ThrownKind {
    pub fn type_name(self) -> &'static str {
        match self {
            ThrownKind::Snowball => "snowball",
            ThrownKind::Egg => "egg",
            ThrownKind::EnderPearl => "ender_pearl",
            ThrownKind::SplashPotion => "potion",
            ThrownKind::ExpBottle => "experience_bottle",
        }
    }
    pub fn from_item(name: &str) -> Option<ThrownKind> {
        match name {
            "snowball" => Some(ThrownKind::Snowball),
            "egg" => Some(ThrownKind::Egg),
            "ender_pearl" => Some(ThrownKind::EnderPearl),
            "splash_potion" => Some(ThrownKind::SplashPotion),
            "experience_bottle" => Some(ThrownKind::ExpBottle),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Thrown {
    pub kind: ThrownKind,
    pub owner: Option<EntityId>,
    pub ticks_in_air: u32,
    /// Potion transportée (`minecraft:...`) pour `SplashPotion`.
    pub potion: Option<String>,
}

/// Crée un projectile lancé ; renvoie son identifiant.
pub fn spawn_thrown(level: &mut Level, pos: DVec3, vel: DVec3, kind: ThrownKind, owner: Option<EntityId>) -> EntityId {
    let e = Entities::new_entity(pos, vel, EntityData::Thrown(Box::new(Thrown { kind, owner, ticks_in_air: 0, potion: None })));
    level.entities.insert(e)
}

/// `ProjectileItem.onItemRightClick` : lance l'objet tenu (boule de neige, œuf, perle). Renvoie vrai si lancé.
pub fn throw_item(p: &mut PlayerState, level: &mut Level, hand: voxel_core::Hand) -> bool {
    let name = p.inv.hand(hand).name().to_string();
    let Some(kind) = ThrownKind::from_item(&name) else { return false };
    if p.mode == GameMode::Spectator {
        return true;
    }
    if kind == ThrownKind::EnderPearl && p.ranged.pearl_cooldown > 0 {
        return true; // recharge de 20 ticks (`CooldownTracker`)
    }
    let pitch = 0.4 / (level.rng.next_f32() * 0.4 + 0.8);
    let snd = match kind {
        ThrownKind::Snowball => "entity.snowball.throw",
        ThrownKind::Egg => "entity.egg.throw",
        ThrownKind::EnderPearl => "entity.ender_pearl.throw",
        ThrownKind::SplashPotion => "entity.splash_potion.throw",
        ThrownKind::ExpBottle => "entity.experience_bottle.throw",
    };
    level.play_sound(p.body.pos, snd, SoundCategory::Neutral, 0.5, pitch, None);
    let eye = p.eye() - DVec3::new(0.0, 0.1f32 as f64, 0.0);
    let mut vel = if kind == ThrownKind::ExpBottle {
        // `ExperienceBottleItem` : visée relevée de 20°, vitesse 0.7.
        shoot_vel(level, crate::physics::look_vector(p.body.yaw, p.body.pitch - 20.0), 0.7, 1.0)
    } else if kind == ThrownKind::SplashPotion {
        // `SplashPotionItem` : visée relevée de 20°, vitesse 0.5.
        let dir = crate::physics::look_vector(p.body.yaw, p.body.pitch - 20.0);
        shoot_vel(level, dir, 0.5, 1.0)
    } else {
        shoot_vel(level, p.body.look_dir(), 1.5, 1.0)
    };
    vel += DVec3::new(p.body.vel.x, if p.body.on_ground { 0.0 } else { p.body.vel.y }, p.body.vel.z);
    let potion = crate::potion::potion_of(p.inv.hand(hand)).map(str::to_string);
    let id = spawn_thrown(level, eye, vel, kind, Some(p.id));
    if let Some(EntityData::Thrown(t)) = level.entities.map.get_mut(&id).map(|e| &mut e.data) {
        t.potion = potion;
    }
    if kind == ThrownKind::EnderPearl {
        p.ranged.pearl_cooldown = 20;
    }
    if p.mode != GameMode::Creative {
        p.inv.hand_mut(hand).shrink(1);
        p.send_hand_pub(hand);
    }
    true
}

pub fn tick_thrown(level: &mut Level, e: &mut Entity, others: &mut FxHashMap<EntityId, Entity>) {
    let EntityData::Thrown(mut t) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else { return };
    tick_inner(level, e, &mut t, others);
    e.data = EntityData::Thrown(t);
}

fn tick_inner(level: &mut Level, e: &mut Entity, t: &mut Thrown, others: &mut FxHashMap<EntityId, Entity>) {
    t.ticks_in_air += 1;
    let from = e.pos;
    let v = e.vel;
    let len = v.length();
    let mut to = from + v;
    let block = if len > 1e-9 { voxel_core::raycast::raycast_collision(level, from, v / len, len) } else { None };
    if let Some(h) = block {
        to = h.point;
    }
    // Entité mob la plus proche sur le segment (boîte agrandie de 0.3) ; le lanceur est ignoré les 5 premiers ticks.
    let mut best: Option<(f64, EntityId)> = None;
    for (id, o) in others.iter() {
        if o.removed || (Some(*id) == t.owner && t.ticks_in_air < 5) {
            continue;
        }
        let EntityData::Mob(m) = &o.data else { continue };
        if m.is_dead() {
            continue;
        }
        if let Some((d, _)) = o.aabb().inflate(0.3, 0.3, 0.3).clip_segment(from, to) {
            if best.map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, *id));
            }
        }
    }
    if let Some((_, id)) = best {
        if !matches!(t.kind, ThrownKind::SplashPotion | ThrownKind::ExpBottle) {
            on_entity_hit(level, e, t, others, id);
        }
        impact(level, e, t);
        e.removed = true;
        return;
    }
    if block.is_some() {
        impact(level, e, t);
        e.removed = true;
        return;
    }
    let in_water =
        crate::physics::fluid_at(level, BlockPos::from_vec(e.pos)).map(|f| f.kind == crate::physics::FluidKind::Water).unwrap_or(false);
    e.pos = to;
    e.vel = v * if in_water { 0.8 } else { 0.99 };
    e.vel.y -= match t.kind {
        ThrownKind::SplashPotion => 0.05,
        ThrownKind::ExpBottle => 0.07,
        _ => 0.03,
    };
    if e.pos.y < -64.0 {
        e.removed = true;
    }
}

/// `onEntityHit` : boule de neige 3 dégâts aux blazes (0 sinon), œuf 0 ; recul 0.4 et animation de coup.
fn on_entity_hit(level: &mut Level, e: &Entity, t: &Thrown, others: &mut FxHashMap<EntityId, Entity>, id: EntityId) {
    let Some(o) = others.get_mut(&id) else { return };
    let EntityData::Mob(m) = &o.data else { return };
    let blaze = m.kind.type_name() == "blaze";
    let owner_pos = t.owner.and_then(|oid| level.players.iter().find(|p| p.id == oid).map(|p| p.pos)).unwrap_or(e.pos - e.vel);
    let amount = if t.kind == ThrownKind::Snowball && blaze { 3.0 } else { 0.0 };
    if amount > 0.0 {
        let src = match t.owner {
            Some(oid) if level.players.iter().any(|p| p.id == oid) => Src::Player { id: oid, pos: owner_pos, looting: 0 },
            _ => Src::Generic,
        };
        mob::hurt_entity(level, o, amount, src);
    } else {
        // Dégâts nuls : le coup « touche » quand même (clignotement rouge + recul).
        let chunk = o.chunk();
        level.broadcast(chunk, None, S2C::EntityEvent { id, event: EntityEvent::Hurt });
        o.vel = mob::knockback(o.vel, o.on_ground, 0.4, owner_pos.x - o.pos.x, owner_pos.z - o.pos.z);
        level.broadcast(chunk, None, S2C::EntityVelocity { id, vel: o.vel });
    }
}

/// `onImpact` (bloc ou entité) : œuf → poussins, perle → téléportation du lanceur.
fn impact(level: &mut Level, e: &Entity, t: &Thrown) {
    match t.kind {
        ThrownKind::Snowball => {}
        ThrownKind::SplashPotion => splash(level, e.pos, t.potion.as_deref()),
        ThrownKind::ExpBottle => {
            // `ExperienceBottleEntity.onImpact` : bris de verre + 3 + rand(5) + rand(5) points d'XP.
            splash(level, e.pos, None);
            let xp = 3 + level.rng.next_int(5) + level.rng.next_int(5);
            level.entities.spawn_xp(e.pos, xp as u32);
        }
        ThrownKind::Egg => {
            // `EggEntity.onImpact` : 1/8 de chance d'un poussin, 1/32 de 4 poussins.
            if level.rng.next_int(8) == 0 {
                let n = if level.rng.next_int(32) == 0 { 4 } else { 1 };
                for _ in 0..n {
                    let id = mob::spawn_mob(level, MobKind::Chicken, e.pos, e.yaw);
                    if let Some(c) = level.entities.map.get_mut(&id) {
                        if let EntityData::Mob(m) = &mut c.data {
                            m.age = -24000; // poussin
                        }
                    }
                }
            }
        }
        ThrownKind::EnderPearl => {
            // Pas d'endermite (5 %) : absent de cette version. Téléportation + 5 dégâts de chute.
            if let Some(owner) = t.owner {
                level.player_effects.push(PlayerEffect::Teleport { target: owner, pos: e.pos, fall_damage: 5.0 });
            }
        }
    }
}

/// `PotionEntity.applySplash` : chaque joueur à moins de 4 blocs reçoit les effets, réduits avec la distance
/// (facteur `1 - d / 4`) ; effets instantanés proportionnels, effets durables si la durée réduite dépasse 1 s.
/// Limites : les mobs ne reçoivent pas d'effets (pas d'effets de statut côté mobs) ; pas de potions persistantes.
fn splash(level: &mut Level, pos: DVec3, potion: Option<&str>) {
    let p = 0.9 + level.rng.next_f32() * 0.1;
    level.play_sound(pos, "entity.splash_potion.break", SoundCategory::Neutral, 1.0, p, None);
    let chunk = BlockPos::from_vec(pos).chunk();
    level.broadcast(
        chunk,
        None,
        S2C::Particles { kind: voxel_net::ParticleKind::Splash, pos, spread: glam::Vec3::splat(0.5), speed: 0.1, count: 20 },
    );
    let effects = potion.map(crate::potion::potion_effects).unwrap_or_default();
    if effects.is_empty() {
        return;
    }
    let targets: Vec<(EntityId, f64)> = level
        .players
        .iter()
        .filter(|pl| !pl.dead)
        .filter_map(|pl| {
            let d2 = (pl.pos + DVec3::new(0.0, 0.9, 0.0)).distance_squared(pos);
            (d2 < 16.0).then(|| (pl.id, 1.0 - d2.sqrt() / 4.0))
        })
        .collect();
    for (id, f) in targets {
        for &(name, duration, amp) in &effects {
            match name {
                "instant_health" => level
                    .player_effects
                    .push(PlayerEffect::Heal { target: id, amount: (f * (4i32 << amp.min(10)) as f64 + 0.5).floor() as f32 }),
                "instant_damage" => level.player_effects.push(PlayerEffect::Hurt {
                    target: id,
                    amount: (f * (6i32 << amp.min(10)) as f64 + 0.5).floor() as f32,
                    cause: crate::player::DamageCause::Magic,
                    from: None,
                    scaled: false,
                    fire_ticks: 0,
                }),
                _ => {
                    let d = (f * duration as f64 + 0.5) as i32;
                    if d > 20 {
                        level.player_effects.push(PlayerEffect::Effect { target: id, name, duration: d, amp });
                    }
                }
            }
        }
    }
}

/// Pile d'objet correspondant (pour les tests).
pub fn item_for(kind: ThrownKind) -> ItemStack {
    ItemStack::of(kind.type_name(), 1)
}
