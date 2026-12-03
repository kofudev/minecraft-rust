//! Armes à distance et bouclier du joueur (1.16.5) : arc (`BowItem`), arbalète (`CrossbowItem`),
//! bouclier (`ShieldItem`), lancers (via `throwable.rs`). Serveur autoritaire : le client envoie
//! `UseItem` (début) et `ReleaseUseItem` (relâchement), la durée de charge est comptée ici.
//!
//! L'état « arbalète chargée » est stocké dans `ItemTag::charged_projectiles` (nombre de
//! flèches chargées, équivalent de `ChargedProjectiles`). Voir `charged_count`.
use crate::entity::EntityData;
use crate::level::Level;
use crate::mob;
use crate::player::{DamageCause, PlayerState};
use crate::projectile::{shoot_vel, spawn_arrow, Arrow, Pickup};
use glam::{DQuat, DVec3};
use voxel_core::{GameMode, Hand, ItemStack, ItemTag};
use voxel_net::{EntityId, SoundCategory};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawKind {
    Bow,
    Crossbow,
}

/// Charge en cours (arc / arbalète).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draw {
    pub kind: DrawKind,
    pub hand: Hand,
    pub item: u16,
    pub ticks: u32,
}

#[derive(Clone, Debug, Default)]
pub struct RangedState {
    pub draw: Option<Draw>,
    /// Bouclier levé : main et ticks écoulés (actif à partir de 5).
    pub shield: Option<(Hand, u32)>,
    /// Bouclier désactivé (hache) : ticks restants.
    pub shield_cooldown: u32,
    /// Recharge de la perle d'ender.
    pub pearl_cooldown: u32,
}

impl RangedState {
    pub fn reset(&mut self) {
        self.draw = None;
        self.shield = None;
    }
}

// ------------------------------------------------------------------ fonctions pures

/// `BowItem.getArrowVelocity` : puissance selon la durée de charge (20 ticks = 1.0).
pub fn bow_power(ticks: u32) -> f32 {
    let f = ticks as f32 / 20.0;
    ((f * f + f * 2.0) / 3.0).min(1.0)
}

/// `CrossbowItem.getChargeTime` : 25 ticks, -5 par niveau de charge rapide.
pub fn crossbow_charge_time(stack: &ItemStack) -> u32 {
    (25 - 5 * stack.enchantment_level("quick_charge") as i32).max(0) as u32
}

/// Nombre de flèches chargées dans l'arbalète (0 = non chargée), `ItemTag::charged_projectiles`.
pub fn charged_count(stack: &ItemStack) -> u8 {
    stack.tag.as_ref().map(|t| t.charged_projectiles).unwrap_or(0)
}

pub fn set_charged(stack: &mut ItemStack, n: u8) {
    match &mut stack.tag {
        Some(t) => t.charged_projectiles = n,
        None if n > 0 => stack.tag = Some(Box::new(ItemTag { charged_projectiles: n, ..Default::default() })),
        None => {}
    }
}

/// `LivingEntity.canBlockDamageSource` : la source doit être devant (produit scalaire avec le regard < 0).
pub fn shield_faces(look: DVec3, player_pos: DVec3, source: DVec3) -> bool {
    let d = (player_pos - source).normalize_or_zero();
    DVec3::new(d.x, 0.0, d.z).dot(look) < 0.0
}

/// Le joueur bloque-t-il actuellement (bouclier levé depuis ≥ 5 ticks) ?
pub fn is_blocking(p: &PlayerState) -> bool {
    matches!(p.ranged.shield, Some((_, t)) if t >= 5) && p.ranged.shield_cooldown == 0
}

// ------------------------------------------------------------------ utilisation

fn is_ranged_item(n: &str) -> bool {
    matches!(n, "bow" | "crossbow" | "shield" | "snowball" | "egg" | "ender_pearl" | "splash_potion" | "experience_bottle")
}

/// Objets de la main principale qui ont déjà un usage prioritaire sur le bouclier de la main secondaire.
pub fn has_other_use(n: &str) -> bool {
    is_ranged_item(n)
        || matches!(n, "potion" | "milk_bucket" | "glass_bottle" | "bucket" | "honey_bottle")
        || voxel_core::registry().item_by_name(n).map(|i| voxel_core::registry().food(i.id).is_some()).unwrap_or(false)
}

/// Début d'utilisation (`C2S::UseItem`). Renvoie vrai si l'action a été traitée ici.
pub fn use_item(p: &mut PlayerState, level: &mut Level, hand: Hand) -> bool {
    let mut hand = hand;
    let mut name = p.inv.hand(hand).name().to_string();
    if !is_ranged_item(&name) {
        // Vanilla : si la main principale ne fait rien, la main secondaire est utilisée (bouclier).
        let main_busy = hand == Hand::Main && !p.inv.hand(Hand::Main).is_empty() && has_other_use(&name);
        if hand == Hand::Main && !main_busy && p.inv.offhand.name() == "shield" {
            hand = Hand::Off;
            name = "shield".to_string();
        } else {
            return false;
        }
    }
    if p.mode == GameMode::Spectator {
        return true;
    }
    match name.as_str() {
        "bow" => {
            if p.ranged.draw.is_none() && (p.creative() || find_ammo(p).is_some()) {
                let item = p.inv.hand(hand).item;
                p.ranged.draw = Some(Draw { kind: DrawKind::Bow, hand, item, ticks: 0 });
            }
            true
        }
        "crossbow" => {
            if p.ranged.draw.is_some() {
                return true;
            }
            let n = charged_count(p.inv.hand(hand));
            if n > 0 {
                fire_crossbow(p, level, hand, n);
            } else if p.creative() || find_ammo(p).is_some() {
                let item = p.inv.hand(hand).item;
                p.ranged.draw = Some(Draw { kind: DrawKind::Crossbow, hand, item, ticks: 0 });
                level.play_sound(p.body.pos, "item.crossbow.loading_start", SoundCategory::Players, 0.5, 1.0, None);
            }
            true
        }
        "shield" => {
            if p.ranged.shield.is_none() && p.ranged.shield_cooldown == 0 {
                p.ranged.shield = Some((hand, 0));
            }
            true
        }
        _ => crate::throwable::throw_item(p, level, hand),
    }
}

/// Relâchement du clic droit (`C2S::ReleaseUseItem`).
pub fn release(p: &mut PlayerState, level: &mut Level) {
    p.ranged.shield = None;
    let Some(d) = p.ranged.draw.take() else { return };
    let cur = p.inv.hand(d.hand);
    if cur.item != d.item || cur.is_empty() {
        return;
    }
    match d.kind {
        DrawKind::Bow => fire_bow(p, level, d.hand, d.ticks),
        DrawKind::Crossbow => load_crossbow(p, level, d.hand, d.ticks),
    }
}

/// Tick joueur : durée de charge, recharges, abandon si l'objet tenu change.
pub fn tick_player(p: &mut PlayerState, _level: &mut Level) {
    p.ranged.shield_cooldown = p.ranged.shield_cooldown.saturating_sub(1);
    p.ranged.pearl_cooldown = p.ranged.pearl_cooldown.saturating_sub(1);
    if let Some(mut d) = p.ranged.draw {
        let cur = p.inv.hand(d.hand);
        if cur.item != d.item || cur.is_empty() {
            p.ranged.draw = None;
        } else {
            d.ticks += 1;
            p.ranged.draw = Some(d);
        }
    }
    if let Some((h, t)) = p.ranged.shield {
        if p.inv.hand(h).name() != "shield" {
            p.ranged.shield = None;
        } else {
            p.ranged.shield = Some((h, t + 1));
        }
    }
}

// ------------------------------------------------------------------ munitions et tirs

/// Slot de la première flèche : main secondaire (40) puis inventaire 0..36.
fn find_ammo(p: &PlayerState) -> Option<usize> {
    if p.inv.offhand.name() == "arrow" && !p.inv.offhand.is_empty() {
        return Some(40);
    }
    (0..36).find(|&i| !p.inv.main[i].is_empty() && p.inv.main[i].name() == "arrow")
}

fn consume_ammo(p: &mut PlayerState) {
    if let Some(i) = find_ammo(p) {
        let s = p.inv.get_mut(i);
        s.shrink(1);
        if s.count == 0 {
            *s = ItemStack::EMPTY;
        }
    }
}

/// Use d'un point d'usure (`damageItem(1)`), casse l'arme si épuisée.
fn wear(p: &mut PlayerState, level: &mut Level, hand: Hand, n: u16) {
    if p.creative() {
        return;
    }
    let st = p.inv.hand(hand).clone();
    let n = crate::enchanting::damage_after_unbreaking(&st, n, &mut level.rng);
    let h = p.inv.hand_mut(hand);
    h.damage = h.damage.saturating_add(n);
    if h.damage >= h.max_damage() {
        *h = ItemStack::EMPTY;
        level.play_sound(p.body.pos, "entity.item.break", SoundCategory::Players, 0.8, 0.8, None);
    }
}

/// Crée une flèche de joueur et la lance (`AbstractArrowEntity.shoot` + vitesse du tireur).
#[allow(clippy::too_many_arguments)]
fn shoot_arrow(
    p: &PlayerState,
    level: &mut Level,
    dir: DVec3,
    speed: f64,
    crit: bool,
    weapon: &ItemStack,
    pickup: Pickup,
    pierce: u8,
) -> EntityId {
    let mut vel = shoot_vel(level, dir, speed, 1.0);
    vel += DVec3::new(p.body.vel.x, if p.body.on_ground { 0.0 } else { p.body.vel.y }, p.body.vel.z);
    let pos = p.eye() - DVec3::new(0.0, 0.1f32 as f64, 0.0);
    let power = weapon.enchantment_level("power") as f64;
    let damage = 2.0 + if power > 0.0 { power * 0.5 + 0.5 } else { 0.0 };
    spawn_arrow(
        level,
        pos,
        vel,
        Arrow {
            shooter: Some(p.id),
            origin: p.body.pos,
            by_player: true,
            damage,
            crit,
            pickup,
            pierce,
            knockback: weapon.enchantment_level("punch"),
            fire: weapon.enchantment_level("flame") > 0,
            ..Default::default()
        },
    )
}

fn fire_bow(p: &mut PlayerState, level: &mut Level, hand: Hand, ticks: u32) {
    let power = bow_power(ticks);
    if power < 0.1 {
        return;
    }
    let bow = p.inv.hand(hand).clone();
    let creative = p.creative();
    let infinite = bow.enchantment_level("infinity") > 0;
    if find_ammo(p).is_none() && !creative && !infinite {
        return;
    }
    // Infinité et créatif : flèche non ramassable en survie (`CREATIVE_ONLY`).
    let free = creative || infinite;
    let pickup = if free { Pickup::CreativeOnly } else { Pickup::Allowed };
    let dir = p.body.look_dir();
    shoot_arrow(p, level, dir, power as f64 * 3.0, power >= 1.0, &bow, pickup, 0);
    let pitch = 1.0 / (level.rng.next_f32() * 0.4 + 1.2) + power * 0.5;
    level.play_sound(p.body.pos, "entity.arrow.shoot", SoundCategory::Players, 1.0, pitch, None);
    if !free {
        consume_ammo(p);
    }
    wear(p, level, hand, 1);
    p.send_inventory();
}

fn load_crossbow(p: &mut PlayerState, level: &mut Level, hand: Hand, ticks: u32) {
    let cb = p.inv.hand(hand).clone();
    if ticks < crossbow_charge_time(&cb) || charged_count(&cb) > 0 {
        return;
    }
    let creative = p.creative();
    if !creative && find_ammo(p).is_none() {
        return;
    }
    if !creative {
        consume_ammo(p); // une seule flèche consommée, même en tir multiple
    }
    let n = if cb.enchantment_level("multishot") > 0 { 3 } else { 1 };
    set_charged(p.inv.hand_mut(hand), n);
    level.play_sound(p.body.pos, "item.crossbow.loading_end", SoundCategory::Players, 1.0, 1.0, None);
    p.send_inventory();
}

fn fire_crossbow(p: &mut PlayerState, level: &mut Level, hand: Hand, n: u8) {
    let cb = p.inv.hand(hand).clone();
    let creative = p.creative();
    let pierce = cb.enchantment_level("piercing");
    let look = p.body.look_dir();
    let up = crate::physics::look_vector(p.body.yaw, p.body.pitch - 90.0);
    for i in 0..n {
        // Tir multiple : flèches décalées de ±10° autour du vecteur « haut » du joueur.
        let angle = match i {
            0 => 0.0,
            1 => -10.0f64,
            _ => 10.0,
        };
        let dir = if angle == 0.0 { look } else { DQuat::from_axis_angle(up.normalize_or_zero(), angle.to_radians()) * look };
        let pickup = if creative || i > 0 { Pickup::CreativeOnly } else { Pickup::Allowed };
        shoot_arrow(p, level, dir, 3.15, true, &cb, pickup, pierce);
    }
    set_charged(p.inv.hand_mut(hand), 0);
    let pitch = 1.0 / (level.rng.next_f32() * 0.5 + 1.8) + 0.45;
    level.play_sound(p.body.pos, "item.crossbow.shoot", SoundCategory::Players, 1.0, pitch, None);
    wear(p, level, hand, 1);
    p.send_inventory();
}

// ------------------------------------------------------------------ ramassage des flèches

/// Ramassage d'une flèche plantée par un joueur. Renvoie vrai si la flèche est prise.
pub fn try_pickup_arrow(p: &mut PlayerState, a: &Arrow) -> bool {
    if a.in_ground.is_none() || p.dead {
        return false;
    }
    let ok = match a.pickup {
        Pickup::Allowed => true,
        Pickup::CreativeOnly => p.creative(),
        Pickup::Disallowed => false,
    };
    if !ok {
        return false;
    }
    if !p.creative() && !p.inv.add(ItemStack::of("arrow", 1)).is_empty() {
        return false;
    }
    true
}

// ------------------------------------------------------------------ bouclier

/// Interception d'un coup par le bouclier (`PlayerEntity.attackEntityFrom` → `canBlockDamageSource`).
/// Renvoie vrai si le coup est entièrement bloqué.
pub fn shield_intercept(level: &mut Level, p: &mut PlayerState, amount: f32, cause: DamageCause, from: Option<DVec3>) -> bool {
    if !is_blocking(p) || !matches!(cause, DamageCause::Mob | DamageCause::Player | DamageCause::Explosion) {
        return false;
    }
    let Some(from) = from else { return false };
    if !shield_faces(p.body.look_dir(), p.body.pos, from) {
        return false;
    }
    let Some((hand, _)) = p.ranged.shield else { return false };
    let pitch = 0.8 + level.rng.next_f32() * 0.4;
    level.play_sound(p.body.pos, "item.shield.block", SoundCategory::Players, 1.0, pitch, None);
    // Usure : seulement si les dégâts bloqués sont ≥ 3 (`1 + floor(amount)`).
    if amount >= 3.0 {
        let n = 1 + amount.floor() as u16;
        let h = p.inv.hand_mut(hand);
        h.damage = h.damage.saturating_add(n);
        if h.damage >= h.max_damage() {
            *h = ItemStack::EMPTY;
            let bp = 0.8 + level.rng.next_f32() * 0.4;
            level.play_sound(p.body.pos, "item.shield.break", SoundCategory::Players, 0.8, bp, None);
            p.ranged.shield = None;
        }
        p.send_inventory();
    }
    // Attaquant de mêlée (mob à la position source) : recul 0.5 ; hache → bouclier désactivé 100 ticks.
    if cause == DamageCause::Mob {
        let target = level
            .entities
            .map
            .iter()
            .find(|(_, e)| matches!(e.data, EntityData::Mob(_)) && e.pos.distance_squared(from) < 1.0e-6)
            .map(|(id, _)| *id);
        if let Some(id) = target {
            let pp = p.body.pos;
            let mut axe = false;
            if let Some(e) = level.entities.map.get_mut(&id) {
                if let EntityData::Mob(m) = &e.data {
                    axe = m.equipment().iter().any(|(slot, s)| *slot == 0 && s.name().ends_with("_axe"));
                }
                e.vel = mob::knockback(e.vel, e.on_ground, 0.5, pp.x - e.pos.x, pp.z - e.pos.z);
                let (chunk, v) = (e.chunk(), e.vel);
                level.broadcast(chunk, None, voxel_net::S2C::EntityVelocity { id, vel: v });
            }
            if axe {
                disable_shield(p, level);
            }
        }
    }
    true
}

/// Désactive le bouclier 100 ticks (coup de hache).
pub fn disable_shield(p: &mut PlayerState, level: &mut Level) {
    p.ranged.shield_cooldown = 100;
    p.ranged.shield = None;
    let pitch = 0.8 + level.rng.next_f32() * 0.4;
    level.play_sound(p.body.pos, "item.shield.break", SoundCategory::Players, 0.8, pitch, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::tick_entities;
    use crate::mob::MobKind;
    use crate::player::PlayerSave;
    use voxel_core::{registry, Chunk, ChunkPos, Dimension};

    fn level() -> Level {
        let mut l = Level::new(Dimension::Overworld, 3);
        let stone = registry().default_state("stone");
        for cx in -3..=3 {
            for cz in -3..=3 {
                let mut c = Chunk::new(ChunkPos::new(cx, cz));
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..64 {
                            c.set(x, y, z, stone);
                        }
                    }
                }
                c.status = voxel_core::chunk::ChunkStatus::Full;
                l.chunks.insert(c.pos, Box::new(c));
            }
        }
        l.rules.do_mob_spawning = false;
        l
    }

    fn player(mode: GameMode) -> PlayerState {
        // Identifiant hors de la plage des entités (compteur global partant de 1) : évite une collision tireur/cible.
        let mut p = PlayerState::new(1_000_000, "Steve", PlayerSave { pos: [0.5, 64.0, 0.5], game_mode: mode, ..Default::default() });
        p.body.on_ground = true;
        p
    }

    fn give(p: &mut PlayerState, name: &str, n: u8) {
        p.inv.add(ItemStack::of(name, n));
    }

    fn hold(p: &mut PlayerState, st: ItemStack) {
        p.inv.main[0] = st;
        p.inv.selected = 0;
    }

    fn arrows(l: &Level) -> Vec<crate::projectile::Arrow> {
        l.entities.map.values().filter_map(|e| if let EntityData::Arrow(a) = &e.data { Some((**a).clone()) } else { None }).collect()
    }

    fn tick_n(p: &mut PlayerState, l: &mut Level, n: u32) {
        for _ in 0..n {
            p.tick(l);
        }
    }

    #[test]
    fn bow_power_by_duration() {
        assert!((bow_power(20) - 1.0).abs() < 1e-6);
        assert_eq!(bow_power(40), 1.0);
        assert!((bow_power(10) - (0.25 + 1.0) / 3.0).abs() < 1e-6);
        assert!(bow_power(1) < 0.1, "trop court : pas de tir");
        assert!(bow_power(3) >= 0.1);
    }

    #[test]
    fn full_draw_shoots_crit_arrow_with_vanilla_speed_and_consumes_ammo() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        hold(&mut p, ItemStack::of("bow", 1));
        give(&mut p, "arrow", 3);
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 20);
        p.handle_release_use(&mut l);
        let a = arrows(&l);
        assert_eq!(a.len(), 1);
        assert!(a[0].crit && a[0].by_player);
        assert_eq!(a[0].damage, 2.0);
        assert_eq!(a[0].pickup, Pickup::Allowed);
        let e = l.entities.map.values().next().unwrap();
        // vitesse 3.0 ± bruit gaussien (imprécision 1.0)
        assert!((e.vel.length() - 3.0).abs() < 0.2, "{}", e.vel.length());
        assert_eq!(p.inv.main.iter().filter(|s| s.name() == "arrow").map(|s| s.count as u32).sum::<u32>(), 2);
        assert_eq!(p.inv.main[0].damage, 1, "usure de l'arc");
    }

    #[test]
    fn short_draw_does_nothing_and_no_arrows_means_no_draw() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        hold(&mut p, ItemStack::of("bow", 1));
        p.handle_use_item(&mut l, Hand::Main);
        assert!(p.ranged.draw.is_none(), "pas de flèche en survie");
        give(&mut p, "arrow", 1);
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 1);
        p.handle_release_use(&mut l);
        assert!(arrows(&l).is_empty());
    }

    #[test]
    fn arrow_damage_vs_zombie_charged() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.body.yaw = 0.0;
        p.body.pitch = 0.0;
        hold(&mut p, ItemStack::of("bow", 1));
        give(&mut p, "arrow", 1);
        // Zombie à 6 blocs devant (z+), à hauteur d'œil du tir.
        let z = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(0.5, 64.0, 7.0), 0.0);
        let hp0 = if let EntityData::Mob(m) = &l.entities.map[&z].data { m.health } else { 0.0 };
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 25);
        p.handle_release_use(&mut l);
        for _ in 0..30 {
            tick_entities(&mut l);
        }
        let hp1 = match l.entities.map.get(&z).map(|e| &e.data) {
            Some(EntityData::Mob(m)) => m.health,
            _ => 0.0,
        };
        // Flèche pleine puissance : ≥ 2 × ~3 = 6 dégâts (moins l'armure du zombie : 2 pts d'armure ≈ -8 %), critique en plus.
        assert!(hp0 - hp1 >= 5.0, "dégâts {}", hp0 - hp1);
    }

    #[test]
    fn infinity_does_not_consume_and_arrow_not_pickable() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        let mut bow = ItemStack::of("bow", 1);
        bow.tag = Some(Box::new(ItemTag {
            enchantments: vec![voxel_core::Enchantment {
                id: voxel_core::registry().enchantment_by_name("infinity").map(|e| e.id).unwrap_or(0),
                level: 1,
            }],
            ..Default::default()
        }));
        if bow.enchantment_level("infinity") == 0 {
            return; // registre sans enchantement « infinity » : impossible
        }
        hold(&mut p, bow);
        give(&mut p, "arrow", 1);
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 20);
        p.handle_release_use(&mut l);
        assert_eq!(arrows(&l)[0].pickup, Pickup::CreativeOnly);
        assert_eq!(p.inv.main.iter().filter(|s| s.name() == "arrow").count(), 1, "flèche conservée");
        let a = arrows(&l)[0].clone();
        let mut planted = a;
        planted.in_ground = Some((voxel_core::BlockPos::new(0, 0, 0), 1));
        assert!(!try_pickup_arrow(&mut p, &planted));
        planted.pickup = Pickup::Allowed;
        assert!(try_pickup_arrow(&mut p, &planted));
    }

    #[test]
    fn power_punch_flame_apply() {
        let mut l = level();
        let mut p = player(GameMode::Creative);
        let mut bow = ItemStack::of("bow", 1);
        let r = voxel_core::registry();
        let mk = |n: &str, lvl| r.enchantment_by_name(n).map(|e| e.id).map(|id| voxel_core::Enchantment { id, level: lvl });
        bow.tag = Some(Box::new(ItemTag {
            enchantments: [mk("power", 2), mk("punch", 1), mk("flame", 1)].into_iter().flatten().collect(),
            ..Default::default()
        }));
        hold(&mut p, bow);
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 20);
        p.handle_release_use(&mut l);
        let a = &arrows(&l)[0];
        assert!((a.damage - (2.0 + 2.0 * 0.5 + 0.5)).abs() < 1e-9);
        assert_eq!(a.knockback, 1);
        assert!(a.fire);
    }

    #[test]
    fn crossbow_load_fire_and_multishot() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        hold(&mut p, ItemStack::of("crossbow", 1));
        give(&mut p, "arrow", 2);
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 10);
        p.handle_release_use(&mut l);
        assert_eq!(charged_count(&p.inv.main[0]), 0, "relâché trop tôt");
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 25);
        p.handle_release_use(&mut l);
        assert_eq!(charged_count(&p.inv.main[0]), 1);
        assert_eq!(p.inv.main.iter().filter(|s| s.name() == "arrow").map(|s| s.count as u32).sum::<u32>(), 1);
        p.handle_use_item(&mut l, Hand::Main);
        let a = arrows(&l);
        assert_eq!(a.len(), 1);
        assert!(a[0].crit);
        let e = l.entities.map.values().next().unwrap();
        assert!((e.vel.length() - 3.15).abs() < 0.2);
        assert_eq!(charged_count(&p.inv.main[0]), 0);
        // Tir multiple : 3 flèches pour une consommée.
        let mut cb = ItemStack::of("crossbow", 1);
        set_charged(&mut cb, 3);
        assert_eq!(charged_count(&cb), 3);
        let mut l2 = level();
        let mut p2 = player(GameMode::Survival);
        hold(&mut p2, cb);
        p2.handle_use_item(&mut l2, Hand::Main);
        let a = arrows(&l2);
        assert_eq!(a.len(), 3);
        assert_eq!(a.iter().filter(|x| x.pickup == Pickup::Allowed).count(), 1);
    }

    #[test]
    fn crossbow_quick_charge_time() {
        let mut cb = ItemStack::of("crossbow", 1);
        assert_eq!(crossbow_charge_time(&cb), 25);
        if let Some(id) = voxel_core::registry().enchantment_by_name("quick_charge").map(|e| e.id) {
            cb.tag = Some(Box::new(ItemTag { enchantments: vec![voxel_core::Enchantment { id, level: 3 }], ..Default::default() }));
            assert_eq!(crossbow_charge_time(&cb), 10);
        }
    }

    #[test]
    fn shield_blocks_front_not_back() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.body.yaw = 0.0; // regarde vers +z
        p.body.pitch = 0.0;
        hold(&mut p, ItemStack::of("shield", 1));
        p.handle_use_item(&mut l, Hand::Main);
        assert!(!is_blocking(&p), "pas actif avant 5 ticks");
        tick_n(&mut p, &mut l, 5);
        assert!(is_blocking(&p));
        let front = DVec3::new(0.5, 64.0, 5.0);
        let back = DVec3::new(0.5, 64.0, -5.0);
        assert!(shield_intercept(&mut l, &mut p, 4.0, DamageCause::Mob, Some(front)));
        assert!(!shield_intercept(&mut l, &mut p, 4.0, DamageCause::Mob, Some(back)));
        assert!(!shield_intercept(&mut l, &mut p, 4.0, DamageCause::Fall, Some(front)), "chute non bloquée");
        assert_eq!(p.inv.main[0].damage, 5, "usure 1 + floor(4)");
    }

    #[test]
    fn axe_disables_shield_for_100_ticks() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.body.yaw = 0.0;
        hold(&mut p, ItemStack::of("shield", 1));
        p.handle_use_item(&mut l, Hand::Main);
        tick_n(&mut p, &mut l, 6);
        disable_shield(&mut p, &mut l);
        assert!(!is_blocking(&p));
        p.handle_use_item(&mut l, Hand::Main);
        assert!(p.ranged.shield.is_none(), "recharge en cours");
        tick_n(&mut p, &mut l, 100);
        p.handle_use_item(&mut l, Hand::Main);
        assert!(p.ranged.shield.is_some());
    }

    #[test]
    fn offhand_shield_used_when_main_hand_empty() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.inv.offhand = ItemStack::of("shield", 1);
        p.handle_use_item(&mut l, Hand::Main);
        assert!(matches!(p.ranged.shield, Some((Hand::Off, _))));
    }

    #[test]
    fn ender_pearl_teleports_owner_with_fall_damage_and_cooldown() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.body.pitch = 0.0;
        p.body.yaw = 0.0;
        hold(&mut p, ItemStack::of("ender_pearl", 2));
        p.handle_use_item(&mut l, Hand::Main);
        assert_eq!(p.inv.main[0].count, 1);
        p.handle_use_item(&mut l, Hand::Main);
        assert_eq!(p.inv.main[0].count, 1, "recharge de 20 ticks");
        // Vol jusqu'au mur de pierre : la perle explose à l'impact (sol y<64).
        l.players = vec![mob::PlayerInfo::of(&p)];
        for _ in 0..80 {
            tick_entities(&mut l);
            mob::apply_player_effects(&mut l, &mut p);
        }
        let pos = p.body.pos;
        assert!(pos.distance(DVec3::new(0.5, 64.0, 0.5)) > 1.0, "téléporté : {pos:?}");
        assert!(p.health <= 15.0 + 1e-3, "5 dégâts de chute : {}", p.health);
    }

    #[test]
    fn splash_potion_is_thrown_and_applies_effects_by_distance() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.body.pitch = 90.0; // lancée vers le sol, à ses pieds
        p.body.yaw = 0.0;
        hold(&mut p, crate::potion::make_potion("splash_potion", "poison"));
        p.inv.main[0].count = 2;
        p.handle_use_item(&mut l, Hand::Main);
        assert_eq!(p.inv.main[0].count, 1, "potion consommée");
        assert!(
            l.entities.map.values().any(|e| matches!(&e.data, EntityData::Thrown(t) if t.potion.as_deref() == Some("poison"))),
            "entité potion créée"
        );
        l.players = vec![mob::PlayerInfo::of(&p)];
        for _ in 0..60 {
            tick_entities(&mut l);
            mob::apply_player_effects(&mut l, &mut p);
        }
        let poison = p.effects.iter().find(|e| crate::potion::effect_name(e.id) == "poison").map(|e| e.duration);
        let d = poison.expect("empoisonné par l'éclaboussure");
        assert!(d > 450 && d < 900, "durée réduite par la distance : {d}");
        // Soin : un joueur blessé hors de portée (8 blocs) ne reçoit rien.
        let mut far = player(GameMode::Survival);
        far.body.pos = DVec3::new(8.5, 64.0, 0.5);
        far.health = 10.0;
        let id = crate::throwable::spawn_thrown(
            &mut l,
            DVec3::new(0.5, 66.0, 0.5),
            DVec3::new(0.0, -0.5, 0.0),
            crate::throwable::ThrownKind::SplashPotion,
            None,
        );
        if let Some(EntityData::Thrown(t)) = l.entities.map.get_mut(&id).map(|e| &mut e.data) {
            t.potion = Some("healing".into());
        }
        l.players = vec![mob::PlayerInfo::of(&far)];
        for _ in 0..20 {
            tick_entities(&mut l);
            mob::apply_player_effects(&mut l, &mut far);
        }
        assert_eq!(far.health, 10.0, "hors de portée");
    }

    #[test]
    fn experience_bottle_is_thrown_and_drops_orbs() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.body.pitch = 90.0;
        p.body.yaw = 0.0;
        hold(&mut p, ItemStack::of("experience_bottle", 2));
        p.handle_use_item(&mut l, Hand::Main);
        assert_eq!(p.inv.main[0].count, 1, "fiole consommée");
        let mut xp = 0;
        for _ in 0..60 {
            tick_entities(&mut l);
            xp =
                l.entities.map.values().filter_map(|e| if let EntityData::XpOrb { value, .. } = e.data { Some(value) } else { None }).sum();
            if xp > 0 {
                break;
            }
        }
        assert!((3..=11).contains(&xp), "3 à 11 points d'XP : {xp}");
    }

    #[test]
    fn right_click_equips_armor_into_an_empty_slot() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        hold(&mut p, ItemStack::of("iron_chestplate", 1));
        p.handle_use_item(&mut l, Hand::Main);
        assert_eq!(p.inv.armor[2].name(), "iron_chestplate", "plastron équipé");
        assert!(p.inv.main[0].is_empty(), "retiré de la main");
        // Emplacement déjà occupé : rien ne change.
        hold(&mut p, ItemStack::of("diamond_chestplate", 1));
        p.handle_use_item(&mut l, Hand::Main);
        assert_eq!(p.inv.armor[2].name(), "iron_chestplate");
        assert_eq!(p.inv.main[0].name(), "diamond_chestplate");
        // En visant un bloc (UseItemOn) : même effet, sans poser de bloc.
        hold(&mut p, ItemStack::of("golden_boots", 1));
        let below = voxel_core::BlockPos::from_vec(p.body.pos).down();
        p.handle_use_item_on(&mut l, below, voxel_core::Direction::Up, glam::Vec3::new(0.5, 1.0, 0.5), Hand::Main, &[]);
        assert_eq!(p.inv.armor[0].name(), "golden_boots");
    }

    #[test]
    fn spawn_egg_spawns_its_mob_on_the_clicked_face() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        hold(&mut p, ItemStack::of("zombie_spawn_egg", 1));
        let below = voxel_core::BlockPos::from_vec(p.body.pos).down();
        p.handle_use_item_on(&mut l, below, voxel_core::Direction::Up, glam::Vec3::new(0.5, 1.0, 0.5), Hand::Main, &[]);
        assert!(l.entities.map.values().any(|e| matches!(&e.data, EntityData::Mob(m) if m.kind == mob::MobKind::Zombie)), "zombie apparu");
        assert!(p.inv.main[0].is_empty(), "œuf consommé hors créatif");
    }

    #[test]
    fn egg_spawns_baby_chickens_by_vanilla_odds() {
        let mut l = level();
        let mut chicks = 0;
        for i in 0..400 {
            let id = crate::throwable::spawn_thrown(
                &mut l,
                DVec3::new(0.5, 65.0 + (i % 3) as f64 * 0.0, 0.5),
                DVec3::new(0.0, -1.0, 0.0),
                crate::throwable::ThrownKind::Egg,
                None,
            );
            let _ = id;
            tick_entities(&mut l);
            tick_entities(&mut l);
        }
        for e in l.entities.map.values() {
            if let EntityData::Mob(m) = &e.data {
                if m.kind == MobKind::Chicken {
                    assert!(m.age < 0, "poussin");
                    chicks += 1;
                }
            }
        }
        // Espérance : 400 × (1/8 × (31/32 × 1 + 1/32 × 4)) ≈ 53 ; large tolérance.
        assert!((20..=120).contains(&chicks), "{chicks}");
    }

    #[test]
    fn snowball_knocks_back_without_damage_except_blaze() {
        let mut l = level();
        let z = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(0.5, 64.0, 4.0), 0.0);
        crate::throwable::spawn_thrown(
            &mut l,
            DVec3::new(0.5, 64.8, 0.5),
            DVec3::new(0.0, 0.0, 1.5),
            crate::throwable::ThrownKind::Snowball,
            None,
        );
        let hp0 = if let EntityData::Mob(m) = &l.entities.map[&z].data { m.health } else { 0.0 };
        for _ in 0..4 {
            tick_entities(&mut l);
        }
        let EntityData::Mob(m) = &l.entities.map[&z].data else { panic!() };
        assert_eq!(m.health, hp0, "0 dégât au zombie");
        assert!(l.entities.map[&z].vel.z.abs() > 0.0 || l.entities.map[&z].vel.length() > 0.0, "recul");
    }
}
