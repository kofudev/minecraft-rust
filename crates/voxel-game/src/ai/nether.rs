//! Comportements propres aux mobs du Nether 1.16.5 (+ slimes, boules de feu) : troc et zombification
//! du piglin, hoglin (répulsifs, zombification), strider (froid), ghast (vol, boule de feu explosive
//! renvoyable), blaze (vol stationnaire, salves de 3), slimes et cubes de magma (sauts, divisions).
use super::{can_see, current_target, eye, face, player, rng_f32, rng_int, Ctx};
use crate::entity::{Entity, EntityData};
use crate::level::Level;
use crate::mob::{self, Mob, MobKind, PlayerEffect, PlayerInfo, Src};
use crate::player::DamageCause;
use glam::DVec3;
use rustc_hash::FxHashMap;
use voxel_core::{registry, BlockGetter, BlockPos, Dimension, ItemStack};
use voxel_net::{EntityId, ParticleKind, SoundCategory, S2C};

/// Durée d'admiration d'un lingot (`PiglinTasks` : mémoire ADMIRING_ITEM 120 ticks = 6 s).
pub const ADMIRE_TICKS: i32 = 120;
/// Ticks hors du Nether avant zombification (`timeInOverworld > 300` = 15 s).
pub const CONVERSION_TICKS: i32 = 300;

// ------------------------------------------------------------------ dispatch

/// Comportement par type après les objectifs (appelé par `mob::tick_inner`).
pub fn tick_kind(level: &mut Level, e: &mut Entity, m: &mut Mob, others: &mut FxHashMap<EntityId, Entity>) {
    let mut c = Ctx { level, e, m, others };
    match c.m.kind {
        MobKind::Piglin => tick_piglin(&mut c),
        MobKind::Hoglin => tick_hoglin(&mut c),
        MobKind::ZombifiedPiglin => tick_anger(&mut c),
        MobKind::Strider => tick_strider(&mut c),
        MobKind::Ghast => tick_ghast(&mut c),
        MobKind::Blaze => tick_blaze(&mut c),
        MobKind::Slime | MobKind::MagmaCube => tick_slime(&mut c),
        _ => super::extra::tick_kind(&mut c),
    }
}

// ------------------------------------------------------------------ piglin

/// Table `gameplay/piglin_bartering.json` 1.16.5 (poids total 459) : (objet, poids, min, max).
pub const BARTER: [(&str, i32, i32, i32); 18] = [
    ("enchanted_book", 5, 1, 1),
    ("iron_boots", 8, 1, 1),
    ("potion", 8, 1, 1),
    ("splash_potion", 8, 1, 1),
    ("water_bottle", 10, 1, 1),
    ("iron_nugget", 10, 10, 36),
    ("ender_pearl", 10, 2, 4),
    ("string", 20, 3, 9),
    ("quartz", 20, 5, 12),
    ("obsidian", 40, 1, 1),
    ("crying_obsidian", 40, 1, 3),
    ("fire_charge", 40, 1, 1),
    ("leather", 40, 2, 4),
    ("soul_sand", 40, 2, 8),
    ("nether_brick", 40, 2, 8),
    ("spectral_arrow", 40, 6, 12),
    ("gravel", 40, 8, 16),
    ("blackstone", 40, 8, 16),
];

/// Un tirage de troc. Livre/bottes : Agilité des âmes niveau 1-3 ; potions : résistance au feu ;
/// `water_bottle` = potion d'eau.
pub fn barter_loot(rng: &mut crate::rng::Rng) -> ItemStack {
    let total: i32 = BARTER.iter().map(|b| b.1).sum();
    let mut r = rng.next_int(total);
    let (name, _, min, max) = *BARTER
        .iter()
        .find(|b| {
            r -= b.1;
            r < 0
        })
        .unwrap_or(&BARTER[17]);
    let n = (min + rng.next_int(max - min + 1)) as u8;
    let soul_speed = |stack: ItemStack, stored: bool, rng: &mut crate::rng::Rng| {
        let Some(id) = registry().enchantment_by_name("soul_speed").map(|e| e.id) else { return stack };
        let list = vec![voxel_core::Enchantment { id, level: 1 + rng.next_int(3) as u8 }];
        let tag = if stored {
            voxel_core::ItemTag { stored_enchantments: list, ..Default::default() }
        } else {
            voxel_core::ItemTag { enchantments: list, ..Default::default() }
        };
        ItemStack { tag: Some(Box::new(tag)), ..stack }
    };
    match name {
        "enchanted_book" => soul_speed(ItemStack::of("enchanted_book", 1), true, rng),
        "iron_boots" => soul_speed(ItemStack::of("iron_boots", 1), false, rng),
        "potion" | "splash_potion" => crate::potion::make_potion(name, "fire_resistance"),
        "water_bottle" => crate::potion::make_potion("potion", "water"),
        _ => ItemStack::of(name, n),
    }
}

fn nether(level: &Level) -> bool {
    level.dimension == Dimension::Nether
}

/// Remplace le mob par `kind` (`MobEntity.func_233656_b_`) : nouvelle entité, nom et équipement conservés.
fn convert(c: &mut Ctx, kind: MobKind, sound: &str) {
    let mut n = Mob::new(kind);
    n.custom_name = c.m.custom_name.clone();
    n.persistent = c.m.persistent;
    n.age = c.m.age;
    n.main_hand = std::mem::take(&mut c.m.main_hand);
    let off = std::mem::take(&mut c.m.off_hand);
    mob::drop_item(c.level, c.e.pos, off);
    c.level.play_sound(c.e.pos, sound, SoundCategory::Hostile, 1.0, 1.0, None);
    mob::spawn_with(c.level, n, c.e.pos, c.e.yaw);
    c.e.removed = true;
}

fn tick_conversion(c: &mut Ctx, into: MobKind, sound: &str) -> bool {
    if nether(c.level) {
        c.m.conversion = 0;
        return false;
    }
    c.m.conversion += 1;
    if c.m.conversion > CONVERSION_TICKS {
        convert(c, into, sound);
        return true;
    }
    false
}

fn tick_piglin(c: &mut Ctx) {
    if tick_conversion(c, MobKind::ZombifiedPiglin, "entity.piglin.converted_to_zombified") {
        return;
    }
    if !c.m.off_hand.is_empty() {
        // Admiration : immobile, aucune cible ; à la fin, troc si l'objet est la monnaie.
        c.m.target = None;
        c.m.brain.nav.stop();
        c.m.timer -= 1;
        if c.m.timer <= 0 {
            finish_admiring(c, true);
        }
        return;
    }
    if c.m.is_baby() || c.m.target.is_some() || !c.e.ticks.is_multiple_of(4) {
        return;
    }
    // Lingot d'or au sol à moins de 9 blocs : y aller et le ramasser (bb agrandie de 1, 0, 1).
    let me = c.e.pos;
    let bb = c.m.aabb(me).inflate(1.0, 0.0, 1.0);
    let mut best: Option<(f64, EntityId, DVec3)> = None;
    for (id, o) in c.others.iter() {
        if let EntityData::Item { stack, pickup_delay, .. } = &o.data {
            if o.removed || *pickup_delay > 0 || stack.name() != "gold_ingot" {
                continue;
            }
            let d = o.pos.distance_squared(me);
            if d < 81.0 && best.map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, *id, o.pos));
            }
        }
    }
    let Some((_, id, pos)) = best else { return };
    let touching = c.others.get(&id).map(|o| o.aabb().intersects(&bb)).unwrap_or(false);
    if touching {
        if let Some(o) = c.others.get_mut(&id) {
            if let EntityData::Item { stack, .. } = &mut o.data {
                let one = stack.split(1);
                if stack.is_empty() {
                    o.removed = true;
                }
                c.level.entities.collected.push((id, c.e.id, 1));
                start_admiring(c, one);
            }
        }
    } else if c.m.brain.nav.is_done() {
        super::move_to(c, pos, 1.0);
    }
}

/// Le piglin prend l'objet en main secondaire et l'admire 6 s.
pub fn start_admiring(c: &mut Ctx, item: ItemStack) {
    c.m.off_hand = item;
    c.m.timer = ADMIRE_TICKS;
    c.m.target = None;
    c.m.brain.nav.stop();
    c.level.play_sound(c.e.pos, "entity.piglin.admiring_item", SoundCategory::Hostile, 1.0, 1.0, None);
}

/// `PiglinTasks.func_234445_a_` : fin d'admiration ; `barter` = faux si interrompu (dégâts).
pub fn finish_admiring(c: &mut Ctx, barter: bool) {
    let item = std::mem::take(&mut c.m.off_hand);
    c.m.timer = 0;
    if item.is_empty() {
        return;
    }
    if !(barter && item.name() == "gold_ingot" && !c.m.is_baby()) {
        mob::drop_item(c.level, c.e.pos, item);
        return;
    }
    c.level.play_sound(c.e.pos, "entity.piglin.celebrate", SoundCategory::Hostile, 1.0, 1.0, None);
    let loot = barter_loot(&mut c.level.rng);
    // `BrainUtil.spawnItemNearEntity` : lancé vers le joueur le plus proche (vitesse 0.3).
    let me = c.e.pos;
    let near = c
        .level
        .players
        .iter()
        .filter(|p| !p.dead && p.pos.distance_squared(me) < 256.0)
        .min_by(|a, b| a.pos.distance_squared(me).total_cmp(&b.pos.distance_squared(me)))
        .map(|p| p.pos + DVec3::new(0.0, 1.0, 0.0));
    let from = me + DVec3::new(0.0, c.m.eye_height() - 0.3, 0.0);
    let vel = near.map(|t| (t - me).normalize_or_zero() * 0.3).unwrap_or(DVec3::ZERO);
    c.level.entities.spawn_item(from, vel, loot, 10);
}

/// `RangedCrossbowAttackGoal` : carreau à 1.6 de vitesse, imprécision 14 − 4 × difficulté.
pub fn piglin_shoot(level: &mut Level, e: &Entity, m: &Mob, t: &PlayerInfo) {
    let start = e.pos + DVec3::new(0.0, m.eye_height() - 0.1, 0.0);
    let diff = match level.difficulty {
        voxel_core::Difficulty::Peaceful => 0.0,
        voxel_core::Difficulty::Easy => 1.0,
        voxel_core::Difficulty::Normal => 2.0,
        voxel_core::Difficulty::Hard => 3.0,
    };
    let d = DVec3::new(t.pos.x - start.x, t.pos.y + 1.8 / 3.0 - start.y, t.pos.z - start.z);
    let h = (d.x * d.x + d.z * d.z).sqrt();
    let vel = crate::projectile::shoot_vel(level, DVec3::new(d.x, d.y + h * 0.2, d.z), 1.6, 14.0 - diff * 4.0);
    let pitch = 1.0 / (level.rng.next_f32() * 0.5 + 1.8);
    level.play_sound(e.pos, "item.crossbow.shoot", SoundCategory::Hostile, 1.0, pitch, None);
    crate::projectile::spawn_arrow(
        level,
        start,
        vel,
        crate::projectile::Arrow {
            shooter: Some(e.id),
            origin: e.pos,
            damage: 2.0,
            pickup: crate::projectile::Pickup::Disallowed,
            ..Default::default()
        },
    );
}

/// Piglin zombifié : colère (`IAngerable.func_241359_a_`) ; elle ne décroît que sans cible.
fn tick_anger(c: &mut Ctx) {
    if let Some(t) = c.m.target {
        if c.m.anger_target != Some(t) || c.m.anger <= 0 {
            c.m.anger_target = Some(t);
            c.m.anger = 400 + rng_int(c, 380);
            c.level.play_sound(c.e.pos, "entity.zombified_piglin.angry", SoundCategory::Hostile, 2.0, 1.8, None);
        }
    } else if c.m.anger > 0 {
        c.m.anger -= 1;
        if c.m.anger == 0 {
            c.m.anger_target = None;
        }
    }
}

// ------------------------------------------------------------------ hoglin

/// Blocs répulsifs (`#hoglin_repellents`).
fn repellent(level: &Level, p: BlockPos) -> bool {
    matches!(registry().block_of(level.get(p)).name.as_str(), "warped_fungus" | "potted_warped_fungus" | "nether_portal" | "respawn_anchor")
}

fn tick_hoglin(c: &mut Ctx) {
    if tick_conversion(c, MobKind::Zoglin, "entity.hoglin.converted_to_zombified") {
        return;
    }
    // Capteur toutes les 20 ticks : répulsif le plus proche (8 horizontal, 4 vertical).
    if (c.e.ticks + c.e.id).is_multiple_of(20) {
        let bp = BlockPos::from_vec(c.e.pos);
        let mut best: Option<(i32, BlockPos)> = None;
        for dy in -4..=4 {
            for dx in -8..=8 {
                for dz in -8..=8 {
                    let p = BlockPos::new(bp.x + dx, bp.y + dy, bp.z + dz);
                    let d = dx * dx + dy * dy + dz * dz;
                    if best.map(|b| d < b.0).unwrap_or(true) && repellent(c.level, p) {
                        best = Some((d, p));
                    }
                }
            }
        }
        c.m.fly_target = best.map(|b| b.1.center());
    }
    let Some(r) = c.m.fly_target else { return };
    // `RunAwayTask` (vitesse 1.0, 8 blocs) et oubli de la cible.
    c.m.target = None;
    if c.m.brain.nav.is_done() {
        let away = DVec3::new(c.e.pos.x - r.x, 0.0, c.e.pos.z - r.z).normalize_or(DVec3::X);
        let dest = c.e.pos + away * 8.0;
        super::move_to(c, dest, 1.0);
    }
}

// ------------------------------------------------------------------ strider

fn tick_strider(c: &mut Ctx) {
    let r = registry();
    let lava = |p: BlockPos| r.block_of(c.level.get(p)).name == "lava";
    let bp = BlockPos::from_vec(c.e.pos);
    let in_lava = crate::mob::fluid_depth(c.level, &c.m.aabb(c.e.pos), crate::physics::FluidKind::Lava).0 > 0.0;
    // `StriderEntity.tick` : chaud sur/dans la lave (`#strider_warm_blocks`), sinon frissonne.
    c.m.cold = !(lava(bp) || lava(bp.down()) || in_lava);
    // Déplacement direct bloqué contre un mur pendant 2 s : abandon.
    if c.m.brain.nav.direct.is_some() && c.m.horizontal_collision {
        c.m.timer += 1;
        if c.m.timer > 40 {
            c.m.brain.nav.stop();
            c.m.timer = 0;
        }
    } else {
        c.m.timer = 0;
    }
}

// ------------------------------------------------------------------ ghast

/// Volume libre le long du trajet (`GhastEntity.MoveHelper.func_220673_a_`).
fn path_free(level: &Level, m: &Mob, pos: DVec3, dir: DVec3, steps: i32) -> bool {
    let mut bb = m.aabb(pos);
    for _ in 1..steps.max(1) {
        bb = bb.offset(dir);
        if !crate::physics::no_collision(level, &bb) {
            return false;
        }
    }
    true
}

fn tick_ghast(c: &mut Ctx) {
    // RandomFlyGoal : nouvelle destination à ±16 si atteinte (< 1) ou trop loin (> 60).
    let need = match c.m.fly_target {
        None => true,
        Some(t) => {
            let d = t.distance_squared(c.e.pos);
            !(1.0..=3600.0).contains(&d)
        }
    };
    if need {
        let r = &mut c.level.rng;
        let o = DVec3::new(r.next_f64() * 2.0 - 1.0, r.next_f64() * 2.0 - 1.0, r.next_f64() * 2.0 - 1.0) * 16.0;
        c.m.fly_target = Some(c.e.pos + o);
    }
    // MoveHelper : correction de cap toutes les 2-6 ticks, poussée 0.1.
    if c.m.bow_use == 0 {
        c.m.bow_use = 2 + rng_int(c, 5) as u32;
        if let Some(t) = c.m.fly_target {
            let v = t - c.e.pos;
            let d = v.length();
            if d > 1e-6 {
                let n = v / d;
                if path_free(c.level, c.m, c.e.pos, n, d.ceil() as i32) {
                    c.e.vel += n * 0.1;
                } else {
                    c.m.fly_target = None;
                }
            }
        }
    } else {
        c.m.bow_use -= 1;
    }
    // LookAroundGoal + FireballAttackGoal.
    let target = current_target(c).filter(|t| t.pos.distance_squared(c.e.pos) < 4096.0);
    match &target {
        Some(t) => {
            let d = t.pos - c.e.pos;
            c.e.yaw = (d.z.atan2(d.x).to_degrees() as f32) - 90.0;
        }
        None => c.e.yaw = -(c.e.vel.x.atan2(c.e.vel.z).to_degrees() as f32),
    }
    c.e.head_yaw = c.e.yaw;
    let sees = target.as_ref().map(|t| can_see(c.level, eye(c), t.eye)).unwrap_or(false);
    if let (Some(t), true) = (target, sees) {
        c.m.timer += 1;
        let p = (c.level.rng.next_f32() - c.level.rng.next_f32()) * 0.2 + 1.0;
        if c.m.timer == 10 {
            c.level.play_sound(c.e.pos, "entity.ghast.warn", SoundCategory::Hostile, 10.0, p, None);
        }
        if c.m.timer == 20 {
            let look = crate::physics::look_vector(c.e.yaw, 0.0);
            let (_, h) = c.m.size();
            let origin = DVec3::new(c.e.pos.x + look.x * 4.0, c.e.pos.y + h * 0.5 + 0.5, c.e.pos.z + look.z * 4.0);
            let dir = DVec3::new(t.pos.x - origin.x, t.pos.y + 0.9 - (0.5 + c.e.pos.y + h * 0.5), t.pos.z - origin.z);
            c.level.play_sound(c.e.pos, "entity.ghast.shoot", SoundCategory::Hostile, 10.0, p, None);
            shoot_fireball(c.level, MobKind::Fireball, origin, dir, Some(c.e.id), false);
            c.m.timer = -40;
        }
    } else if c.m.timer > 0 {
        c.m.timer -= 1;
    }
}

// ------------------------------------------------------------------ boules de feu

/// Crée une boule de feu (`DamagingProjectileEntity(type, shooter, ax, ay, az)` : accélération = dir/|dir| × 0.1).
pub fn shoot_fireball(level: &mut Level, kind: MobKind, pos: DVec3, dir: DVec3, shooter: Option<EntityId>, by_player: bool) -> EntityId {
    let mut m = Mob::new(kind);
    m.accel = dir.normalize_or_zero() * 0.1;
    m.shooter = shooter;
    m.shooter_player = by_player;
    m.persistent = true;
    let mut e = crate::entity::Entities::new_entity(pos, DVec3::ZERO, EntityData::Mob(Box::new(m)));
    e.yaw = -(dir.x.atan2(dir.z).to_degrees() as f32);
    level.entities.insert(e)
}

/// `DamagingProjectileEntity.attackEntityFrom` : frappée, la boule repart dans la direction du regard.
pub fn deflect_fireball(level: &mut Level, e: &mut Entity, m: &mut Mob, src: Src) -> bool {
    let Some(pid) = (match src {
        Src::Player { id, .. } => Some(id),
        Src::Arrow { shooter: Some(id), by_player: true, .. } => Some(id),
        _ => None,
    }) else {
        return false;
    };
    let Some(p) = player(level, pid) else { return false };
    let look = p.look.normalize_or_zero();
    e.vel = look;
    m.accel = look * 0.1;
    m.shooter = Some(pid);
    m.shooter_player = true;
    m.cold = true; // a quitté son tireur
    e.moved = true;
    level.broadcast(e.chunk(), None, S2C::EntityVelocity { id: e.id, vel: e.vel });
    true
}

enum FbHit {
    Mob(EntityId),
    Player(PlayerInfo),
}

/// Tick d'une boule de feu (`DamagingProjectileEntity.tick`).
pub fn tick_fireball(level: &mut Level, e: &mut Entity, m: &mut Mob, others: &mut FxHashMap<EntityId, Entity>) {
    // Tireur mob mort ou absent : retirée ; accélération nulle (rechargée) : retirée.
    let shooter_ok = match m.shooter {
        Some(id) if !m.shooter_player => matches!(others.get(&id).map(|o| &o.data), Some(EntityData::Mob(sm)) if !sm.is_dead()),
        _ => true,
    };
    if !shooter_ok || m.accel == DVec3::ZERO || !(-64.0..512.0).contains(&e.pos.y) {
        e.removed = true;
        return;
    }
    let small = m.kind == MobKind::SmallFireball;
    let bb = m.aabb(e.pos);
    // `leftOwner` : la boule peut toucher son tireur une fois sortie de sa boîte.
    if !m.cold {
        let owner_bb = m
            .shooter
            .and_then(|id| others.get(&id).map(|o| o.aabb()).or_else(|| level.players.iter().find(|p| p.id == id).map(|p| p.aabb())));
        if owner_bb.map(|b| !b.inflate(1.0, 1.0, 1.0).intersects(&bb)).unwrap_or(true) {
            m.cold = true;
        }
    }
    let from = e.pos + DVec3::new(0.0, bb.size().y * 0.5, 0.0);
    let v = e.vel;
    let len = v.length();
    let mut to = from + v;
    let block = if len > 1e-9 { voxel_core::raycast::raycast_collision(level, from, v / len, len) } else { None };
    if let Some(h) = &block {
        to = h.point;
    }
    let skip = |id: EntityId| !m.cold && Some(id) == m.shooter;
    let mut best: Option<(f64, FbHit)> = None;
    for (id, o) in others.iter() {
        let EntityData::Mob(om) = &o.data else { continue };
        if o.removed || om.is_dead() || om.kind.is_projectile() || skip(*id) {
            continue;
        }
        if let Some((t, _)) = o.aabb().inflate(0.3, 0.3, 0.3).clip_segment(from, to) {
            if best.as_ref().map(|b| t < b.0).unwrap_or(true) {
                best = Some((t, FbHit::Mob(*id)));
            }
        }
    }
    for p in &level.players {
        if p.dead || p.mode == voxel_core::GameMode::Spectator || skip(p.id) {
            continue;
        }
        if let Some((t, _)) = p.aabb().inflate(0.3, 0.3, 0.3).clip_segment(from, to) {
            if best.as_ref().map(|b| t < b.0).unwrap_or(true) {
                best = Some((t, FbHit::Player(p.clone())));
            }
        }
    }
    let src = Src::Fireball { shooter: m.shooter, from: Some(e.pos), by_player: m.shooter_player };
    if let Some((_, hit)) = best {
        // `FireballEntity.onEntityHit` (6) / `SmallFireballEntity.onEntityHit` (feu 5 s puis 5).
        let dmg = if small { 5.0 } else { 6.0 };
        match hit {
            FbHit::Mob(id) => {
                if let Some(o) = others.get_mut(&id) {
                    if let EntityData::Mob(om) = &mut o.data {
                        if small && om.kind.fire_immune() {
                            // Aucun effet sur les mobs insensibles au feu.
                        } else {
                            if small {
                                mob::set_fire(om, 5);
                            }
                            mob::hurt_entity(level, o, dmg, src);
                        }
                    }
                }
            }
            FbHit::Player(p) => {
                if p.mode != voxel_core::GameMode::Creative {
                    level.player_effects.push(PlayerEffect::Hurt {
                        target: p.id,
                        amount: dmg,
                        cause: DamageCause::Mob,
                        from: Some(e.pos),
                        scaled: !m.shooter_player,
                        fire_ticks: if small { 100 } else { 0 },
                    });
                }
            }
        }
        impact(level, e, m, others, None);
        return;
    }
    if let Some(h) = block {
        let place = h.point - v.normalize_or_zero() * 0.05;
        impact(level, e, m, others, Some(BlockPos::from_vec(place)));
        return;
    }
    let in_water =
        crate::physics::fluid_at(level, BlockPos::from_vec(e.pos)).map(|f| f.kind == crate::physics::FluidKind::Water).unwrap_or(false);
    let f = if in_water { 0.8 } else { 0.95 };
    e.pos += v;
    e.vel = (v + m.accel) * f;
    e.yaw = -(e.vel.x.atan2(e.vel.z).to_degrees() as f32);
}

fn fire_state(level: &Level, p: BlockPos) -> voxel_core::BlockStateId {
    let below = registry().block_of(level.get(p.down())).name.as_str();
    registry().default_state(if matches!(below, "soul_sand" | "soul_soil") { "soul_fire" } else { "fire" })
}

/// Explosion (puissance 1, feu si `mobGriefing`) ou mise à feu du bloc (petite boule), puis retrait.
fn impact(level: &mut Level, e: &mut Entity, m: &Mob, others: &mut FxHashMap<EntityId, Entity>, block: Option<BlockPos>) {
    e.removed = true;
    let griefing = level.rules.mob_griefing || m.shooter_player;
    if m.kind == MobKind::SmallFireball {
        if let Some(p) = block {
            if griefing && registry().is_air(level.get(p)) && level.is_loaded(p) {
                let s = fire_state(level, p);
                level.set_block(p, s, crate::level::UPDATE_NEIGHBORS);
            }
        }
        return;
    }
    let mode = if level.rules.mob_griefing { crate::explosion::Mode::Destroy } else { crate::explosion::Mode::None };
    let pos = e.pos;
    crate::explosion::explode(level, others, None, pos, 1.0, mode);
    if level.rules.mob_griefing {
        // `Explosion.doExplosionB(causesFire)` : 1/3 des blocs d'air sur sol opaque prennent feu.
        let c = BlockPos::from_vec(pos);
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    let p = BlockPos::new(c.x + dx, c.y + dy, c.z + dz);
                    if dx * dx + dy * dy + dz * dz > 4 || level.rng.next_int(3) != 0 {
                        continue;
                    }
                    let below = level.get(p.down());
                    if registry().is_air(level.get(p)) && registry().is_opaque(below) && level.is_loaded(p) {
                        let s = fire_state(level, p);
                        level.set_block(p, s, crate::level::UPDATE_NEIGHBORS);
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ blaze

fn tick_blaze(c: &mut Ctx) {
    // `updateAITasks` : hauteur visée aléatoire (accel.y = heightOffset), remontée vers la cible.
    c.m.conversion -= 1;
    if c.m.conversion <= 0 {
        c.m.conversion = 100;
        c.m.accel.y = 0.5 + c.level.rng.gaussian() * 3.0;
    }
    if let Some(t) = current_target(c) {
        if t.eye.y > eye(c).y + c.m.accel.y {
            c.e.vel.y += (0.3 - c.e.vel.y) * 0.3;
        }
    }
    if rng_int(c, 24) == 0 {
        let v = 1.0 + rng_f32(c);
        let p = rng_f32(c) * 0.7 + 0.3;
        c.level.play_sound(c.e.pos, "entity.blaze.burn", SoundCategory::Hostile, v, p, None);
    }
}

/// `BlazeEntity.FireballAttackGoal.tick` : corps à corps < 2 blocs, sinon salve (charge 60, 3 tirs à 6 ticks, pause 100).
pub fn blaze_attack_tick(c: &mut Ctx, see_time: &mut i32) {
    c.m.timer -= 1;
    let Some(t) = current_target(c) else { return };
    let sees = can_see(c.level, eye(c), t.eye);
    if sees {
        *see_time = 0;
    } else {
        *see_time += 1;
    }
    let d0 = c.e.pos.distance_squared(t.pos);
    let follow = c.m.kind.attrs().follow_range;
    if d0 < 4.0 {
        if !sees {
            return;
        }
        if c.m.timer <= 0 {
            c.m.timer = 20;
            super::attack_player(c, &t);
        }
        c.m.brain.mv.set_move_to(t.pos, 1.0);
    } else if d0 < follow * follow && sees {
        let (_, h) = c.m.size();
        let d1 = t.pos.x - c.e.pos.x;
        let d2 = t.pos.y + 0.9 - (c.e.pos.y + h * 0.5);
        let d3 = t.pos.z - c.e.pos.z;
        if c.m.timer <= 0 {
            c.m.attack_step += 1;
            if c.m.attack_step == 1 {
                c.m.timer = 60;
            } else if c.m.attack_step <= 4 {
                c.m.timer = 6;
            } else {
                c.m.timer = 100;
                c.m.attack_step = 0;
            }
            if c.m.attack_step > 1 {
                let f = d0.sqrt().sqrt() * 0.5;
                let p = (rng_f32(c) - rng_f32(c)) * 0.2 + 1.0;
                c.level.play_sound(c.e.pos, "entity.blaze.shoot", SoundCategory::Hostile, 1.0, p, None);
                let g1 = c.level.rng.gaussian() * f;
                let g2 = c.level.rng.gaussian() * f;
                let origin = DVec3::new(c.e.pos.x, c.e.pos.y + h * 0.5 + 0.5, c.e.pos.z);
                shoot_fireball(c.level, MobKind::SmallFireball, origin, DVec3::new(d1 + g1, d2, d3 + g2), Some(c.e.id), false);
            }
        }
        c.m.brain.look.set(t.eye, 10.0, 10.0);
    } else if *see_time < 5 {
        c.m.brain.mv.set_move_to(t.pos, 1.0);
    }
}

// ------------------------------------------------------------------ slimes

fn tick_slime(c: &mut Ctx) {
    let size = c.m.slime_size();
    let magma = c.m.kind == MobKind::MagmaCube;
    let base = if magma { "magma_cube" } else { "slime" };
    let small = if size == 1 && !magma { "_small" } else { "" };
    // Atterrissage (`SlimeEntity.tick`) : particules et bruit d'écrasement.
    let was = c.m.cold;
    c.m.cold = c.e.on_ground;
    if c.e.on_ground && !was {
        let s = if magma { "entity.magma_cube.squish".to_string() } else { format!("entity.slime.squish{small}") };
        let p = ((rng_f32(c) - rng_f32(c)) * 0.2 + 1.0) / 0.8;
        c.level.play_sound(c.e.pos, &s, SoundCategory::Hostile, 0.4 * size as f32, p, None);
        let kind =
            if magma { ParticleKind::Flame } else { ParticleKind::Item(registry().item_by_name("slime_ball").map(|i| i.id).unwrap_or(0)) };
        let sz = size as f32 * 0.5;
        c.level.broadcast(
            c.e.chunk(),
            None,
            S2C::Particles { kind, pos: c.e.pos, spread: glam::Vec3::new(sz, 0.0, sz), speed: 0.0, count: size as u16 * 8 },
        );
    }
    // Orientation : vers la cible (AttackGoal, 10°/tick) ou au hasard toutes les 40-100 ticks (FaceRandomGoal).
    let target = current_target(c);
    let yaw = if let Some(t) = &target {
        face(c, t.pos, 10.0);
        c.e.yaw
    } else {
        c.m.attack_step -= 1;
        if c.m.attack_step <= 0 {
            c.m.attack_step = 40 + rng_int(c, 60);
            c.m.accel.x = rng_int(c, 360) as f64;
        }
        c.m.accel.x as f32
    };
    c.e.yaw = super::rotate_towards(c.e.yaw, yaw, 90.0);
    c.e.head_yaw = c.e.yaw;
    // Flotte dans les fluides (FloatGoal / `handleFluidJump` du cube de magma).
    let bb = c.m.aabb(c.e.pos);
    let lava = crate::mob::fluid_depth(c.level, &bb, crate::physics::FluidKind::Lava).0;
    let water = crate::mob::fluid_depth(c.level, &bb, crate::physics::FluidKind::Water).0;
    if (lava > 0.0 || water > 0.0) && rng_f32(c) < 0.8 {
        c.e.vel.y = if magma && lava > 0.0 { 0.22 + size as f64 * 0.05 } else { c.e.vel.y + 0.04 };
    }
    // SlimeMoveHelper : saut tous les 10-29 ticks (×4 cube de magma, ÷3 en chasse).
    c.m.brain.mv.speed_mul = 1.0;
    let speed = c.m.speed() as f32;
    if c.e.on_ground {
        c.m.timer -= 1;
        if c.m.timer <= 0 {
            let mut d = rng_int(c, 20) + 10;
            if magma {
                d *= 4;
            }
            if target.is_some() {
                d /= 3;
            }
            c.m.timer = d;
            c.e.vel.y = 0.42 + if magma { size as f64 * 0.1 } else { 0.0 };
            c.m.move_forward = speed;
            let s = if magma { "entity.magma_cube.jump".to_string() } else { format!("entity.slime.jump{small}") };
            let p = ((rng_f32(c) - rng_f32(c)) * 0.2 + 1.0) * if size == 1 { 1.4 } else { 0.8 };
            c.level.play_sound(c.e.pos, &s, SoundCategory::Hostile, 0.4 * size as f32, p, None);
        } else {
            c.m.move_forward = 0.0;
        }
    } else {
        c.m.move_forward = speed;
    }
    // `onCollideWithPlayer` → `dealDamage` (pas de dégâts pour le petit slime).
    if c.m.bow_use > 0 {
        c.m.bow_use -= 1;
    } else if magma || size > 1 {
        let reach = 0.6 * size as f64;
        let me_bb = c.m.aabb(c.e.pos);
        let ey = eye(c);
        let hit = c.level.players.iter().find(|p| {
            p.targetable() && p.aabb().inflate(1.0, 0.5, 1.0).intersects(&me_bb) && p.pos.distance_squared(c.e.pos) < reach * reach
        });
        if let Some(p) = hit.cloned() {
            if can_see(c.level, ey, p.eye) {
                c.m.bow_use = 10;
                let dmg = c.m.attack_damage();
                c.level.player_effects.push(PlayerEffect::Hurt {
                    target: p.id,
                    amount: dmg,
                    cause: DamageCause::Mob,
                    from: Some(c.e.pos),
                    scaled: true,
                    fire_ticks: 0,
                });
                let pitch = (rng_f32(c) - rng_f32(c)) * 0.2 + 1.0;
                c.level.play_sound(c.e.pos, "entity.slime.attack", SoundCategory::Hostile, 1.0, pitch, None);
            }
        }
    }
    let _ = base;
}

/// `SlimeEntity.remove` : un slime mort de taille > 1 se divise en 2-4 slimes de taille / 2.
pub fn split_slime(level: &mut Level, e: &mut Entity, m: &mut Mob) {
    let i = m.slime_size() as i32;
    if i <= 1 || m.health > 0.0 {
        return;
    }
    let j = (i / 2) as u8;
    let k = 2 + level.rng.next_int(3);
    for l in 0..k {
        let f = ((l % 2) as f64 - 0.5) * i as f64 / 4.0;
        let f1 = ((l / 2) as f64 - 0.5) * i as f64 / 4.0;
        let mut n = Mob::new(m.kind);
        n.set_slime_size(j);
        n.persistent = m.persistent;
        n.custom_name = m.custom_name.clone();
        let yaw = level.rng.next_f32() * 360.0;
        mob::spawn_with(level, n, e.pos + DVec3::new(f, 0.5, f1), yaw);
    }
}
