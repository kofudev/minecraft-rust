//! État et actions autoritaires d'un joueur (validation des messages client).
//!
//! Chaque action reçoit le `Level` de la dimension du joueur ; les messages destinés au joueur
//! sont empilés dans `PlayerState::out`, ceux destinés aux autres dans `Level::events`.
use crate::block_info::{info, Kind};
use crate::blocks::{self, Interaction, PlaceCtx};
use crate::inventory::{self, DragState, PlayerInventory, Window, WindowType};
use crate::items::{self, DigContext};
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::physics::{self, Abilities, FluidKind, PlayerBody};
use crate::{loot, smelting};
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use voxel_core::block_entity::FurnaceKind;
use voxel_core::registry::AIR;
use voxel_core::{
    registry, Aabb, BlockEntity, BlockGetter, BlockPos, BlockStateId, Difficulty, Dimension, Direction, GameMode, Hand, ItemStack,
};
use voxel_net::{ChatKind, ClickMode, DigAction, EntityEvent, EntityId, SoundCategory, WindowKind, S2C};

/// Portée de casse (distance² œil → centre du bloc, vanilla 36).
pub const DIG_RANGE_SQ: f64 = 36.0;
/// Portée d'utilisation sur un bloc (distance² vanilla 64).
pub const USE_RANGE_SQ: f64 = 64.0;

#[derive(Clone, Debug, PartialEq)]
pub struct DigState {
    pub pos: BlockPos,
    pub start_tick: u64,
    pub state: BlockStateId,
    /// Le client a annoncé la fin avant que la durée minimale soit atteinte (casse différée).
    pub pending_finish: bool,
    pub last_stage: u8,
}

/// Source d'une fenêtre ouverte.
#[derive(Clone, Debug, PartialEq)]
pub enum WindowSource {
    /// Établi : grille 3x3 propre au joueur (rendue à la fermeture).
    CraftingTable { pos: BlockPos, grid: Vec<ItemStack> },
    /// Coffre(s) / baril / four : entités de bloc (1 ou 2 positions).
    Blocks(Vec<BlockPos>),
    /// Table d'enchantement / enclume : slots propres au joueur (rendus à la fermeture).
    Workstation { pos: BlockPos, items: Vec<ItemStack> },
}

impl WindowSource {
    /// Objets rendus au joueur à la fermeture (grille, slots d'enclume / de table d'enchantement).
    pub fn returned_items(self) -> Vec<ItemStack> {
        match self {
            WindowSource::CraftingTable { grid, .. } => grid,
            // Le slot de résultat de l'enclume (3e) n'est qu'un aperçu.
            WindowSource::Workstation { mut items, .. } => {
                items.truncate(2);
                items
            }
            WindowSource::Blocks(_) => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenWindow {
    pub id: u8,
    pub ty: WindowType,
    pub source: WindowSource,
    pub last_props: [i16; 10],
    /// Texte du champ de renommage de l'enclume (`C2S::RenameItem`).
    pub rename: String,
}

/// Utilisation d'objet en cours (manger, boire).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Using {
    pub hand: Hand,
    pub ticks_left: u32,
    pub item: u16,
}

/// Données persistées d'un joueur (`playerdata/<nom>.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerSave {
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub dimension: Dimension,
    pub game_mode: GameMode,
    pub flying: bool,
    pub inventory: PlayerInventory,
    pub health: f32,
    pub food: u8,
    pub saturation: f32,
    pub exhaustion: f32,
    pub air: i32,
    pub fire_ticks: i32,
    pub fall_distance: f32,
    pub xp_level: u32,
    pub xp_progress: f32,
    pub xp_total: u32,
    pub spawn: Option<[i32; 3]>,
    pub dead: bool,
}

impl Default for PlayerSave {
    fn default() -> Self {
        Self {
            pos: [0.5, 64.0, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            dimension: Dimension::Overworld,
            game_mode: GameMode::Survival,
            flying: false,
            inventory: PlayerInventory::new(),
            health: 20.0,
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            air: 300,
            fire_ticks: 0,
            fall_distance: 0.0,
            xp_level: 0,
            xp_progress: 0.0,
            xp_total: 0,
            spawn: None,
            dead: false,
        }
    }
}

pub struct PlayerState {
    pub id: EntityId,
    pub name: String,
    pub body: PlayerBody,
    pub abilities: Abilities,
    pub mode: GameMode,
    pub dimension: Dimension,
    pub inv: PlayerInventory,
    pub drag: DragState,
    pub window: Option<OpenWindow>,
    next_window: u8,
    /// Effets de potion actifs (`workstation.rs`).
    pub effects: Vec<crate::potion::ActiveEffect>,
    /// `xpSeed` : graine des offres d'enchantement.
    pub xp_seed: i32,
    pub health: f32,
    pub food: u8,
    pub saturation: f32,
    pub exhaustion: f32,
    food_timer: u32,
    pub air: i32,
    pub fire_ticks: i32,
    pub xp_level: u32,
    pub xp_progress: f32,
    pub xp_total: u32,
    pub spawn: Option<BlockPos>,
    pub dig: Option<DigState>,
    /// Casse terminée trop tôt côté client, effectuée à 100 % (`receivedFinishDiggingPacket`).
    pub delayed_dig: Option<DigState>,
    pub dead: bool,
    /// Ticks d'invulnérabilité restants (`hurtResistantTime`).
    pub hurt_resistant: u32,
    last_damage: f32,
    pub using: Option<Using>,
    /// Arc / arbalète / bouclier / recharges (`ranged.rs`).
    pub ranged: crate::ranged::RangedState,
    pub teleport_pending: Option<u32>,
    /// État des portails (temps passé, recharge, transfert demandé).
    pub portal: crate::portal::PortalState,
    /// Crédit de messages `Move` : +1 par tick serveur (plafond 5), -1 par `Move` (anti-accélération par rafale).
    pub move_credit: f32,
    next_teleport: u32,
    /// Dernière position au sol validée (anti-vol).
    last_ground: DVec3,
    floating_ticks: u32,
    pub sleeping: Option<BlockPos>,
    pub sleep_ticks: u32,
    /// Ticks depuis la dernière attaque (`ticksSinceLastSwing`).
    pub attack_ticks: u32,
    /// Messages pour ce joueur.
    pub out: Vec<S2C>,
    /// Messages de chat à diffuser à tous (mort...).
    pub chat_out: Vec<String>,
    pub ticks: u64,
    sent_health: (f32, u8, f32),
    sent_xp: (u32, f32),
    /// Dernière réserve d'air envoyée (`S2C::Air`).
    sent_air: i32,
    pub last_cause: &'static str,
}

/// Cause de dégâts (messages de mort vanilla).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageCause {
    Fall,
    Drown,
    Lava,
    InFire,
    OnFire,
    Starve,
    Void,
    Cactus,
    Mob,
    Player,
    Explosion,
    Kill,
    Generic,
    /// Magie (potion de dégâts, poison) : ignore l'armure.
    Magic,
}

impl DamageCause {
    fn bypasses_armor(self) -> bool {
        matches!(
            self,
            DamageCause::Fall
                | DamageCause::Drown
                | DamageCause::Starve
                | DamageCause::Void
                | DamageCause::OnFire
                | DamageCause::Kill
                | DamageCause::Magic
        )
    }
    fn death_message(self, name: &str) -> String {
        match self {
            DamageCause::Fall => format!("{name} a fait une chute mortelle"),
            DamageCause::Drown => format!("{name} s'est noyé"),
            DamageCause::Lava => format!("{name} a voulu nager dans la lave"),
            DamageCause::InFire => format!("{name} a péri dans les flammes"),
            DamageCause::OnFire => format!("{name} a brûlé vif"),
            DamageCause::Starve => format!("{name} est mort de faim"),
            DamageCause::Void => format!("{name} est tombé hors du monde"),
            DamageCause::Cactus => format!("{name} s'est piqué à mort"),
            DamageCause::Explosion => format!("{name} a explosé"),
            DamageCause::Kill => format!("{name} a été tué"),
            DamageCause::Magic => format!("{name} a été tué par la magie"),
            _ => format!("{name} est mort"),
        }
    }
}

fn abilities_for(mode: GameMode) -> Abilities {
    Abilities {
        may_fly: matches!(mode, GameMode::Creative | GameMode::Spectator),
        flying: mode == GameMode::Spectator,
        ..Default::default()
    }
}

/// Capacité de la barre d'XP (`xpBarCap`).
pub fn xp_bar_cap(level: u32) -> u32 {
    if level >= 30 {
        112 + (level - 30) * 9
    } else if level >= 15 {
        37 + (level - 15) * 5
    } else {
        7 + level * 2
    }
}

impl PlayerState {
    pub fn new(id: EntityId, name: &str, save: PlayerSave) -> Self {
        let mut inv = save.inventory;
        inv.sanitize();
        let mut body = PlayerBody::new(DVec3::from_array(save.pos));
        if !body.pos.is_finite() {
            body.pos = DVec3::new(0.5, 64.0, 0.5);
        }
        body.yaw = if save.yaw.is_finite() { save.yaw } else { 0.0 };
        body.pitch = if save.pitch.is_finite() { save.pitch.clamp(-90.0, 90.0) } else { 0.0 };
        body.fall_distance = save.fall_distance.max(0.0);
        body.no_clip = save.game_mode == GameMode::Spectator;
        let mut abilities = abilities_for(save.game_mode);
        abilities.flying = abilities.may_fly && save.flying;
        Self {
            id,
            name: name.to_string(),
            body,
            abilities,
            mode: save.game_mode,
            dimension: save.dimension,
            inv,
            drag: DragState::default(),
            window: None,
            next_window: 0,
            effects: Vec::new(),
            xp_seed: crate::rng::Rng::from_time().next_u32() as i32,
            health: save.health.clamp(0.0, 20.0),
            food: save.food.min(20),
            saturation: save.saturation.clamp(0.0, 20.0),
            exhaustion: save.exhaustion.clamp(0.0, 40.0),
            food_timer: 0,
            air: save.air.clamp(-20, 300),
            fire_ticks: save.fire_ticks.max(-20),
            xp_level: save.xp_level,
            xp_progress: save.xp_progress.clamp(0.0, 1.0),
            xp_total: save.xp_total,
            spawn: save.spawn.map(|a| BlockPos::new(a[0], a[1], a[2])),
            dig: None,
            delayed_dig: None,
            dead: save.dead || save.health <= 0.0,
            hurt_resistant: 0,
            last_damage: 0.0,
            using: None,
            ranged: Default::default(),
            teleport_pending: None,
            portal: Default::default(),
            move_credit: 5.0,
            next_teleport: 1,
            last_ground: body.pos,
            floating_ticks: 0,
            sleeping: None,
            sleep_ticks: 0,
            attack_ticks: 100,
            out: Vec::new(),
            chat_out: Vec::new(),
            ticks: 0,
            sent_health: (-1.0, 255, -1.0),
            sent_xp: (u32::MAX, -1.0),
            sent_air: i32::MIN,
            last_cause: "",
        }
    }

    pub fn to_save(&self) -> PlayerSave {
        PlayerSave {
            pos: self.body.pos.to_array(),
            yaw: self.body.yaw,
            pitch: self.body.pitch,
            dimension: self.dimension,
            game_mode: self.mode,
            flying: self.abilities.flying,
            inventory: self.inv.clone(),
            health: self.health,
            food: self.food,
            saturation: self.saturation,
            exhaustion: self.exhaustion,
            air: self.air,
            fire_ticks: self.fire_ticks,
            fall_distance: self.body.fall_distance,
            xp_level: self.xp_level,
            xp_progress: self.xp_progress,
            xp_total: self.xp_total,
            spawn: self.spawn.map(|p| [p.x, p.y, p.z]),
            dead: self.dead,
        }
    }

    pub fn creative(&self) -> bool {
        self.mode == GameMode::Creative
    }
    pub fn eye(&self) -> DVec3 {
        self.body.eye_pos()
    }
    pub fn aabb(&self) -> Aabb {
        self.body.aabb()
    }

    // ------------------------------------------------------------ synchronisation

    /// Messages d'état initiaux (après Login / réapparition).
    pub fn send_full_state(&mut self) {
        self.send_abilities();
        self.out.push(S2C::HeldSlot { slot: self.inv.selected });
        self.send_inventory();
        self.sent_health = (-1.0, 255, -1.0);
        self.sent_xp = (u32::MAX, -1.0);
        self.sent_air = i32::MIN;
        self.sync_stats();
    }
    pub fn send_abilities(&mut self) {
        self.out.push(S2C::Abilities {
            flying: self.abilities.flying,
            may_fly: self.abilities.may_fly,
            instabuild: self.creative(),
            invulnerable: matches!(self.mode, GameMode::Creative | GameMode::Spectator),
            fly_speed: self.abilities.fly_speed,
            walk_speed: self.abilities.walk_speed,
        });
    }
    pub fn send_inventory(&mut self) {
        self.out.push(S2C::WindowItems { window: 0, slots: self.inv.window_slots(), carried: self.inv.carried.clone() });
    }
    /// Envoie santé / XP si modifiées.
    pub fn sync_stats(&mut self) {
        let h = (self.health, self.food, self.saturation);
        if h != self.sent_health {
            self.sent_health = h;
            self.out.push(S2C::Health { health: self.health, food: self.food, saturation: self.saturation });
        }
        let x = (self.xp_level, self.xp_progress);
        if x != self.sent_xp {
            self.sent_xp = x;
            self.out.push(S2C::Experience { progress: self.xp_progress, level: self.xp_level, total: self.xp_total });
        }
        if self.air != self.sent_air {
            self.sent_air = self.air;
            self.out.push(S2C::Air { air: self.air.clamp(-20, 300) as i16 });
        }
    }

    /// Téléportation / correction de position (attend l'accusé du client).
    pub fn teleport(&mut self, pos: DVec3) {
        self.body.pos = pos;
        self.body.vel = DVec3::ZERO;
        self.body.fall_distance = 0.0;
        self.last_ground = pos;
        let id = self.next_teleport;
        self.next_teleport = self.next_teleport.wrapping_add(1).max(1);
        self.teleport_pending = Some(id);
        self.out.push(S2C::PlayerPosition { pos, yaw: self.body.yaw, pitch: self.body.pitch, teleport_id: id });
    }
    pub fn teleport_ack(&mut self, id: u32) {
        if self.teleport_pending == Some(id) {
            self.teleport_pending = None;
        }
    }

    pub fn set_game_mode(&mut self, mode: GameMode) {
        self.mode = mode;
        let flying = self.abilities.flying;
        self.abilities = abilities_for(mode);
        self.abilities.flying = self.abilities.may_fly && (flying || mode == GameMode::Spectator);
        self.body.no_clip = mode == GameMode::Spectator;
        self.out.push(S2C::GameModeChanged { mode });
        self.send_abilities();
    }

    fn resync_block(&mut self, level: &Level, pos: BlockPos) {
        if level.is_loaded(pos) {
            self.out.push(S2C::BlockUpdate { pos, state: level.get(pos) });
        }
    }

    // ------------------------------------------------------------ mouvement

    /// `C2S::PlayerState` : accroupi / sprint / vol (le vol n'est accepté que si autorisé).
    pub fn handle_player_state(&mut self, sneaking: bool, sprinting: bool, flying: bool) {
        self.body.sneaking = sneaking && !self.abilities.flying;
        self.body.sprinting = sprinting && (self.food > 6 || self.abilities.may_fly);
        if flying && !self.abilities.may_fly {
            self.send_abilities();
        } else {
            self.abilities.flying = flying && self.abilities.may_fly;
        }
    }

    /// `C2S::Move` validé (vitesse, collisions comme `processPlayerMovement`).
    pub fn handle_move(&mut self, level: &mut Level, pos: DVec3, yaw: f32, pitch: f32, on_ground: bool) {
        if yaw.is_finite() {
            self.body.yaw = yaw.rem_euclid(360.0);
        }
        if pitch.is_finite() {
            self.body.pitch = pitch.clamp(-90.0, 90.0);
        }
        if self.dead || self.teleport_pending.is_some() || self.sleeping.is_some() {
            return;
        }
        if !pos.is_finite() || pos.x.abs() > 3.0e7 || pos.z.abs() > 3.0e7 || pos.y.abs() > 1.0e4 {
            let p = self.body.pos;
            self.teleport(p);
            return;
        }
        let old = self.body.pos;
        // Un client légitime envoie un `Move` par tick : au-delà du crédit (rafale > 5 ticks), refus.
        self.move_credit -= 1.0;
        if self.move_credit < 0.0 && self.mode != GameMode::Spectator {
            self.move_credit = 0.0;
            log::warn!("{} envoie trop de mouvements", self.name);
            self.teleport(old);
            return;
        }
        let delta = pos - old;
        if !level.is_loaded(BlockPos::from_vec(pos)) {
            self.teleport(old);
            return;
        }
        let spectator = self.mode == GameMode::Spectator;
        let h = (delta.x * delta.x + delta.z * delta.z).sqrt();
        let impulse = self.body.vel.length();
        let (max_h, max_up) = if self.abilities.flying { (3.0, 1.5) } else { (1.6, 1.3) };
        let too_fast = h > max_h + impulse || delta.y > max_up + impulse.max(0.0) || delta.y < -12.0;
        if too_fast && !spectator {
            log::warn!("{} s'est déplacé trop vite ({h:.2} b/tick)", self.name);
            self.teleport(old);
            return;
        }
        if !spectator {
            // Re-simulation des collisions (« moved wrongly » si écart > 0.25 bloc).
            let aabb = self.body.aabb();
            let moved = physics::collide(level, &aabb, delta, physics::STEP_HEIGHT, self.body.on_ground || on_ground);
            let new_box = Aabb::for_entity(pos, PlayerBody::WIDTH, self.body.height()).inflate(-1.0e-5, -1.0e-5, -1.0e-5);
            let entered_block =
                !physics::no_collision(level, &new_box) && physics::no_collision(level, &aabb.inflate(-1.0e-5, -1.0e-5, -1.0e-5));
            if (moved - delta).length_squared() > 0.0625 || entered_block {
                log::debug!("{} : déplacement incorrect corrigé", self.name);
                self.teleport(old);
                return;
            }
        }
        self.body.pos = pos;
        // Sol vérifié côté serveur.
        let feet = Aabb::for_entity(pos, PlayerBody::WIDTH, 0.1).offset(DVec3::new(0.0, -0.06, 0.0)).inflate(-1.0e-3, 0.0, -1.0e-3);
        let ground = on_ground && !physics::no_collision(level, &feet);
        let was_ground = self.body.on_ground;
        self.body.on_ground = ground;
        let in_water = physics::fluid_at(level, BlockPos::from_vec(pos)).map(|f| f.kind == FluidKind::Water).unwrap_or(false);
        let climbing = physics::is_on_ladder(level, pos);
        // Épuisement (sprint 0.1/m au sol, saut 0.05 / 0.2 en sprint).
        if !self.abilities.flying {
            if ground && self.body.sprinting {
                self.add_exhaustion(0.1 * h as f32);
            } else if in_water {
                self.add_exhaustion(0.01 * delta.length() as f32);
            }
            if was_ground && !ground && delta.y > 0.0 && !climbing && !in_water {
                self.add_exhaustion(if self.body.sprinting { 0.2 } else { 0.05 });
            }
        }
        // Chute.
        if self.abilities.flying || in_water || climbing || spectator {
            self.body.fall_distance = 0.0;
        } else if ground {
            if self.body.fall_distance > 0.0 {
                let mult = physics::landing_multiplier(level, pos, self.body.sneaking);
                let boost = self.effect_amp("jump_boost").map(|a| a as f32 + 1.0).unwrap_or(0.0);
                let dmg =
                    if self.effect_amp("slow_falling").is_some() { 0.0 } else { ((self.body.fall_distance - 3.0 - boost) * mult).ceil() };
                if dmg > 0.0 {
                    self.damage(level, dmg, DamageCause::Fall);
                    let snd = if dmg > 4.0 { "entity.player.big_fall" } else { "entity.player.small_fall" };
                    level.play_sound(pos, snd, SoundCategory::Players, 1.0, 1.0, None);
                }
            }
            self.body.fall_distance = 0.0;
        } else if delta.y < 0.0 {
            self.body.fall_distance -= delta.y as f32;
        }
        // Anti-vol : plus de 80 ticks en l'air sans tomber en survie.
        if ground || in_water || climbing || self.abilities.may_fly || delta.y < -0.03 {
            self.floating_ticks = 0;
            if ground {
                self.last_ground = pos;
            }
        } else {
            self.floating_ticks += 1;
            if self.floating_ticks > 80 {
                log::warn!("{} flotte depuis 80 ticks : correction", self.name);
                self.floating_ticks = 0;
                let g = self.last_ground;
                self.teleport(g);
            }
        }
    }

    // ------------------------------------------------------------ casse

    fn dig_context(&self, level: &Level) -> DigContext {
        let eye = self.eye();
        let eye_block = BlockPos::from_vec(eye);
        let in_water = physics::fluid_at(level, eye_block)
            .map(|f| f.kind == FluidKind::Water && eye.y < eye_block.y as f64 + physics::fluid_height(level, eye_block, &f) as f64)
            .unwrap_or(false);
        // `EffectUtils.getMiningSpeedup` : max(Célérité, Puissance de conduit) ; niveau = amplificateur + 1.
        let haste = match (self.effect_amp("haste"), self.effect_amp("conduit_power")) {
            (None, None) => 0,
            (a, b) => a.unwrap_or(0).max(b.unwrap_or(0)).saturating_add(1),
        };
        DigContext {
            on_ground: self.body.on_ground,
            in_water,
            aqua_affinity: self.inv.armor[3].enchantment_level("aqua_affinity") > 0,
            haste,
            mining_fatigue: self.effect_amp("mining_fatigue").map(|a| a.saturating_add(1)).unwrap_or(0),
        }
    }

    fn in_reach(&self, pos: BlockPos, range_sq: f64) -> bool {
        let e = self.body.pos + DVec3::new(0.0, 1.5, 0.0);
        e.distance_squared(pos.center()) <= range_sq
    }

    /// Progression cumulée d'une casse commencée au tick `start` (`func_229859_a_` : dureté relative
    /// courante x (ticks écoulés + 1)).
    fn dig_progress(&self, level: &Level, pos: BlockPos, start: u64) -> f32 {
        let ctx = self.dig_context(level);
        let p = items::break_progress_per_tick(self.inv.held(), level.get(pos), &ctx);
        p * (level.time.saturating_sub(start) as f32 + 1.0)
    }

    /// `C2S::Dig` (`PlayerInteractionManager.func_225416_a` 1.16.5).
    pub fn handle_dig(&mut self, level: &mut Level, action: DigAction, pos: BlockPos, _face: Direction) {
        if self.dead || self.mode == GameMode::Spectator {
            return;
        }
        match action {
            DigAction::Abort => {
                if let Some(d) = self.dig.take() {
                    level.broadcast(d.pos.chunk(), Some(self.id), S2C::BlockBreakProgress { breaker: self.id, pos: d.pos, stage: 255 });
                }
            }
            DigAction::Start => {
                if !level.is_loaded(pos) || !self.in_reach(pos, DIG_RANGE_SQ) || self.mode == GameMode::Adventure {
                    self.resync_block(level, pos);
                    return;
                }
                // Autre bloc encore en cours : abandonné et rétabli chez le client
                // (« abort destroying since another started »).
                if let Some(d) = self.dig.take() {
                    level.broadcast(d.pos.chunk(), Some(self.id), S2C::BlockBreakProgress { breaker: self.id, pos: d.pos, stage: 255 });
                    if d.pos != pos {
                        self.resync_block(level, d.pos);
                    }
                }
                let state = level.get(pos);
                if registry().is_air(state) {
                    return;
                }
                if self.creative() {
                    if matches!(items::tool_of(self.inv.held().item), Some((items::ToolKind::Sword, _))) {
                        self.resync_block(level, pos);
                        return;
                    }
                    self.break_block(level, pos);
                    return;
                }
                let ctx = self.dig_context(level);
                let p = items::break_progress_per_tick(self.inv.held(), state, &ctx);
                if p >= 1.0 {
                    self.break_block(level, pos);
                } else if p > 0.0 {
                    let stage = ((p * 10.0) as i32).clamp(0, 9) as u8;
                    self.dig = Some(DigState { pos, start_tick: level.time, state, pending_finish: false, last_stage: stage });
                    level.broadcast(pos.chunk(), Some(self.id), S2C::BlockBreakProgress { breaker: self.id, pos, stage });
                }
            }
            DigAction::Finish => {
                let d = match self.dig.take() {
                    Some(d) if d.pos == pos => d,
                    other => {
                        self.dig = other;
                        self.resync_block(level, pos);
                        return;
                    }
                };
                level.broadcast(d.pos.chunk(), Some(self.id), S2C::BlockBreakProgress { breaker: self.id, pos, stage: 255 });
                if registry().is_air(level.get(pos)) || !self.in_reach(pos, DIG_RANGE_SQ + 1.0) {
                    self.resync_block(level, pos);
                    return;
                }
                // Tolérance vanilla : 70 % de la durée suffit, sinon casse différée à 100 %.
                if self.dig_progress(level, pos, d.start_tick) >= 0.7 {
                    self.break_block(level, pos);
                } else if self.delayed_dig.is_none() {
                    self.delayed_dig = Some(DigState { pending_finish: true, ..d });
                } else {
                    self.resync_block(level, pos);
                }
            }
        }
    }

    /// Progression de casse visible par les autres et casse différée (`PlayerInteractionManager.tick`).
    fn tick_digging(&mut self, level: &mut Level) {
        // Casse annoncée trop tôt par le client : effectuée dès que la durée réelle est atteinte, même si
        // le joueur a commencé un autre bloc entre-temps (sinon bloc fantôme chez le client).
        if let Some(d) = self.delayed_dig.clone() {
            if registry().is_air(level.get(d.pos)) {
                self.delayed_dig = None;
            } else if self.dig_progress(level, d.pos, d.start_tick) >= 1.0 {
                self.delayed_dig = None;
                self.break_block(level, d.pos);
            }
        }
        let Some(d) = self.dig.clone() else { return };
        if registry().is_air(level.get(d.pos)) {
            self.dig = None;
            level.broadcast(d.pos.chunk(), Some(self.id), S2C::BlockBreakProgress { breaker: self.id, pos: d.pos, stage: 255 });
            return;
        }
        let progress = self.dig_progress(level, d.pos, d.start_tick);
        let stage = ((progress * 10.0) as i32).clamp(0, 9) as u8;
        if stage != d.last_stage {
            if let Some(dd) = self.dig.as_mut() {
                dd.last_stage = stage;
            }
            level.broadcast(d.pos.chunk(), Some(self.id), S2C::BlockBreakProgress { breaker: self.id, pos: d.pos, stage });
        }
    }

    /// Casse effective (outil usé, objets, XP, effets).
    pub fn break_block(&mut self, level: &mut Level, pos: BlockPos) {
        let state = level.get(pos);
        if registry().is_air(state) {
            return;
        }
        // Casse annulée par la garde (plugins) : bloc rétabli chez le client.
        if !level.guard_allows(self, pos, state, false) {
            level.broadcast(pos.chunk(), None, S2C::BlockBreakProgress { breaker: self.id, pos, stage: 255 });
            self.resync_block(level, pos);
            return;
        }
        let r = registry();
        let tool = self.inv.held().clone();
        if info(state).kind == Kind::Fire {
            // `AbstractFireBlock.onBlockHarvested` : événement 1009 (son d'extinction), sans particules de casse.
            let pitch = 2.6 + (level.rng.next_f32() - level.rng.next_f32()) * 0.8;
            level.play_sound(pos.center(), "block.fire.extinguish", SoundCategory::Blocks, 0.5, pitch, None);
        } else {
            // Événement 2001 diffusé aux autres : le client qui casse joue déjà son et particules (prédiction).
            level.break_effects(pos, state, Some(self.id));
        }
        level.broadcast(pos.chunk(), Some(self.id), S2C::BlockBreakProgress { breaker: self.id, pos, stage: 255 });
        let mut new_state = AIR;
        if !self.creative() {
            self.add_exhaustion(0.005);
            if level.rules.do_tile_drops {
                let drops = loot::block_drops(state, &tool, &mut level.rng);
                level.spawn_drops(pos, drops);
                let xp = loot::block_xp(state, &tool, &mut level.rng);
                if xp > 0 {
                    level.entities.spawn_xp(pos.center(), xp);
                }
                level.drop_container_contents(pos);
            }
            new_state = blocks::state_after_removal(level, pos, state);
            // Usure de l'outil (épée : 2 ; bloc instantané : 0).
            if r.block_of(state).hardness > 0.0 && tool.is_damageable() {
                let wear = if matches!(items::tool_of(tool.item), Some((items::ToolKind::Sword, _))) { 2 } else { 1 };
                self.damage_held(level, wear);
            }
        } else if r.prop(state, "waterlogged") == Some("true") {
            new_state = r.default_state("water");
        }
        // Créatif : casser le haut d'une porte/plante retire le bas sans objet (géré par la mise à jour).
        level.set_block(pos, new_state, UPDATE_NEIGHBORS);
    }

    /// Use l'objet tenu de `n` points (Unbreaking non modélisé).
    fn damage_held(&mut self, level: &mut Level, n: u16) {
        if self.creative() {
            return;
        }
        let held = self.inv.held_mut();
        if !held.is_damageable() {
            return;
        }
        let n = crate::enchanting::damage_after_unbreaking(held, n, &mut level.rng);
        held.damage = held.damage.saturating_add(n);
        if held.damage >= held.max_damage() {
            *held = ItemStack::EMPTY;
            level.play_sound(self.body.pos, "entity.item.break", SoundCategory::Players, 0.8, 0.8, None);
        }
        let slot = 36 + self.inv.selected as i16;
        let st = self.inv.held().clone();
        self.out.push(S2C::SetSlot { window: 0, slot, stack: st });
    }

    // ------------------------------------------------------------ utilisation / placement

    /// `C2S::UseItemOn` : interaction avec le bloc puis utilisation de l'objet (placement...).
    /// `blockers` : boîtes des entités qui empêchent la pose (joueurs, mobs).
    pub fn handle_use_item_on(&mut self, level: &mut Level, pos: BlockPos, face: Direction, cursor: Vec3, hand: Hand, blockers: &[Aabb]) {
        if self.dead {
            return;
        }
        let target = pos.relative(face);
        if !level.is_loaded(pos) || !pos.in_height() || !self.in_reach(pos, USE_RANGE_SQ) {
            self.resync_block(level, pos);
            self.resync_block(level, target);
            self.send_inventory();
            return;
        }
        let state = level.get(pos);
        let has_item = !self.inv.held().is_empty() || !self.inv.offhand.is_empty();
        if self.mode != GameMode::Spectator && !(self.body.sneaking && has_item) && hand == Hand::Main {
            match blocks::use_block(level, pos, state, Direction::from_yaw(self.body.yaw)) {
                Interaction::Pass => {}
                Interaction::Consumed => return,
                Interaction::Open { ty, title, positions } => {
                    self.open_window(level, ty, title, positions);
                    return;
                }
                Interaction::Sleep(foot) => {
                    self.try_sleep(level, foot);
                    return;
                }
            }
        }
        if self.mode == GameMode::Spectator || self.mode == GameMode::Adventure {
            return;
        }
        let stack = self.inv.hand(hand).clone();
        if stack.is_empty() {
            return;
        }
        let c = DVec3::new(cursor.x.clamp(0.0, 1.0) as f64, cursor.y.clamp(0.0, 1.0) as f64, cursor.z.clamp(0.0, 1.0) as f64);
        let ok = match stack.name() {
            "water_bucket" | "lava_bucket" => self.place_fluid(level, pos, face, hand, &stack),
            // Objets « à utiliser » visant un bloc : comme le client vanilla, on enchaîne avec `UseItem`.
            "glass_bottle" | "potion" | "milk_bucket" => {
                self.handle_use_item(level, hand);
                true
            }
            "bow" | "crossbow" | "shield" | "snowball" | "egg" | "ender_pearl" | "splash_potion" | "experience_bottle" => {
                self.handle_use_item(level, hand);
                true
            }
            // Armure / élytres visant un bloc : comme le client vanilla, on enchaîne avec `UseItem` (équipement).
            _ if crate::items::armor_slot_of(stack.item).is_some() && registry().item_to_block(stack.item).is_none() => {
                self.handle_use_item(level, hand);
                true
            }
            "bone_meal" => self.use_bone_meal(level, pos, hand),
            n if n.ends_with("_spawn_egg") => self.use_spawn_egg(level, pos, face, hand, n),
            "flint_and_steel" => self.ignite(level, pos, face),
            "ender_eye" => self.use_ender_eye(level, pos, hand),
            n if n.ends_with("_hoe") => self.till(level, pos, face),
            _ => self.place_block(level, pos, face, c, hand, &stack, blockers),
        };
        if !ok {
            self.resync_block(level, pos);
            self.resync_block(level, target);
            self.send_inventory();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_block(
        &mut self,
        level: &mut Level,
        clicked: BlockPos,
        face: Direction,
        cursor: DVec3,
        hand: Hand,
        stack: &ItemStack,
        blockers: &[Aabb],
    ) -> bool {
        let r = registry();
        let Some(block) = r.item_to_block(stack.item) else { return false };
        let mut ctx = PlaceCtx {
            clicked,
            face,
            cursor,
            pos: clicked,
            replace_clicked: false,
            yaw: self.body.yaw,
            pitch: self.body.pitch,
            sneaking: self.body.sneaking,
            item: stack.item,
        };
        let clicked_state = level.get(clicked);
        if blocks::can_be_replaced(clicked_state, block, &ctx, true) {
            ctx.replace_clicked = true;
        } else {
            ctx.pos = clicked.relative(face);
            if !level.is_loaded(ctx.pos) || !ctx.pos.in_height() || !blocks::can_be_replaced(level.get(ctx.pos), block, &ctx, false) {
                return false;
            }
        }
        if !self.in_reach(ctx.pos, USE_RANGE_SQ) {
            return false;
        }
        let Some(state) = blocks::placement_state(level, block, &ctx) else { return false };
        // Pas d'entité dans le bloc posé.
        let base = ctx.pos.as_dvec3();
        for b in r.collision_shape(state) {
            let bb = b.offset(base);
            if blockers.iter().any(|e| e.intersects(&bb))
                || level.entities.map.values().any(|e| matches!(e.data, crate::entity::EntityData::Mob(_)) && e.aabb().intersects(&bb))
            {
                return false;
            }
        }
        // Pose annulée par la garde (plugins) : l'appelant resynchronise blocs et inventaire.
        if !level.guard_allows(self, ctx.pos, state, true) {
            return false;
        }
        if !level.set_block(ctx.pos, state, UPDATE_NEIGHBORS) {
            return false;
        }
        blocks::on_placed(level, ctx.pos, state);
        let s = info(state).sound;
        level.play_sound(ctx.pos.center(), s.place, SoundCategory::Blocks, (s.volume + 1.0) / 2.0, s.pitch * 0.8, None);
        if !self.creative() {
            self.inv.hand_mut(hand).shrink(1);
            self.send_hand(hand);
        }
        true
    }

    pub fn send_hand_pub(&mut self, hand: Hand) {
        self.send_hand(hand);
    }

    fn send_hand(&mut self, hand: Hand) {
        let (slot, st) = match hand {
            Hand::Main => (36 + self.inv.selected as i16, self.inv.held().clone()),
            Hand::Off => (45, self.inv.offhand.clone()),
        };
        self.out.push(S2C::SetSlot { window: 0, slot, stack: st });
    }

    /// `SpawnEggItem.onItemUse` : fait apparaître la créature sur la face visée (orientation aléatoire),
    /// consomme l'œuf hors créatif. Faux si le type n'existe pas dans ce jeu ou si la place est occupée.
    fn use_spawn_egg(&mut self, level: &mut Level, pos: BlockPos, face: Direction, hand: Hand, name: &str) -> bool {
        let Some(kind) = name.strip_suffix("_spawn_egg").and_then(crate::mob::MobKind::from_name) else { return false };
        let clicked = level.get(pos);
        let target = if info(clicked).replaceable { pos } else { pos.relative(face) };
        let ts = level.get(target);
        if !level.is_loaded(target) || !(info(ts).replaceable || registry().is_air(ts)) {
            return false;
        }
        let yaw = level.rng.next_f32() * 360.0;
        crate::mob::spawn_mob(level, kind, DVec3::new(target.x as f64 + 0.5, target.y as f64, target.z as f64 + 0.5), yaw);
        if self.mode != GameMode::Creative {
            self.inv.hand_mut(hand).shrink(1);
            self.send_hand_pub(hand);
        }
        true
    }

    fn place_fluid(&mut self, level: &mut Level, pos: BlockPos, face: Direction, hand: Hand, stack: &ItemStack) -> bool {
        let r = registry();
        let water = stack.name() == "water_bucket";
        let clicked = level.get(pos);
        // Bloc immergeable cliqué (eau seulement) sinon bloc adjacent.
        if water && r.prop(clicked, "waterlogged") == Some("false") {
            level.set_block(pos, r.set_prop(clicked, "waterlogged", "true"), UPDATE_NEIGHBORS);
        } else {
            let target = if info(clicked).replaceable { pos } else { pos.relative(face) };
            let ts = level.get(target);
            if !level.is_loaded(target) || !(info(ts).replaceable || registry().is_air(ts)) {
                return false;
            }
            if water && level.dimension == Dimension::Nether {
                level.play_sound(target.center(), "block.fire.extinguish", SoundCategory::Blocks, 0.5, 2.6, None);
            } else {
                if !r.is_air(ts) && !r.has_flag(ts, voxel_core::registry::flags::FLUID) {
                    level.destroy_block(target, true, None);
                }
                let fluid = r.default_state(if water { "water" } else { "lava" });
                level.set_block(target, fluid, UPDATE_NEIGHBORS);
            }
        }
        let snd = if water { "item.bucket.empty" } else { "item.bucket.empty_lava" };
        level.play_sound(pos.center(), snd, SoundCategory::Blocks, 1.0, 1.0, None);
        if !self.creative() {
            *self.inv.hand_mut(hand) = ItemStack::of("bucket", 1);
            self.send_hand(hand);
        }
        true
    }

    /// Poudre d'os (`BoneMealItem.onItemUse`) : croissance via `growth::bone_meal`.
    fn use_bone_meal(&mut self, level: &mut Level, pos: BlockPos, hand: Hand) -> bool {
        let state = level.get(pos);
        if !crate::growth::bone_meal(level, pos, state) {
            return false;
        }
        if !self.creative() {
            self.inv.hand_mut(hand).shrink(1);
            self.send_hand(hand);
        }
        true
    }

    /// `EnderEyeItem` : œil dans un cadre de portail de l'End (consommé même en créatif, comme vanilla).
    fn use_ender_eye(&mut self, level: &mut Level, pos: BlockPos, hand: Hand) -> bool {
        if !crate::portal::use_ender_eye(level, pos) {
            return false;
        }
        self.inv.hand_mut(hand).shrink(1);
        self.send_hand(hand);
        true
    }

    fn ignite(&mut self, level: &mut Level, pos: BlockPos, face: Direction) -> bool {
        let r = registry();
        // `TNTBlock.onBlockActivated` : briquet sur la TNT → amorçage.
        if r.block_of(level.get(pos)).name == "tnt" {
            crate::explosion::prime_tnt(level, pos, crate::explosion::TNT_FUSE, true);
            self.damage_held(level, 1);
            return true;
        }
        // `FlintAndSteelItem.onItemUse` : `AbstractFireBlock.getFireForPlacement` (feu orienté, feu des âmes).
        let target = pos.relative(face);
        if !blocks::can_light_fire(level, target) {
            return false;
        }
        let fire = blocks::fire_state_for(level, target);
        level.set_block(target, fire, UPDATE_NEIGHBORS);
        let pitch = level.rng.next_f32() * 0.4 + 0.8;
        level.play_sound(target.center(), "item.flintandsteel.use", SoundCategory::Blocks, 1.0, pitch, None);
        self.damage_held(level, 1);
        true
    }

    fn till(&mut self, level: &mut Level, pos: BlockPos, face: Direction) -> bool {
        let r = registry();
        let s = level.get(pos);
        let n = r.block_of(s).name.as_str();
        if face == Direction::Down || !r.is_air(level.get(pos.up())) {
            return false;
        }
        let new = match n {
            "grass_block" | "grass_path" | "dirt" => r.default_state("farmland"),
            "coarse_dirt" => r.default_state("dirt"),
            _ => return false,
        };
        level.set_block(pos, new, UPDATE_NEIGHBORS);
        level.play_sound(pos.center(), "item.hoe.till", SoundCategory::Blocks, 1.0, 1.0, None);
        self.damage_held(level, 1);
        true
    }

    /// `C2S::UseItem` (clic droit dans le vide) : manger, seau vide sur une source.
    pub fn handle_use_item(&mut self, level: &mut Level, hand: Hand) {
        if self.dead || self.mode == GameMode::Spectator {
            return;
        }
        let stack = self.inv.hand(hand).clone();
        if crate::ranged::use_item(self, level, hand) {
            return;
        }
        if stack.is_empty() {
            return;
        }
        // `ArmorItem` / `ElytraItem.onItemRightClick` : s'équipe si l'emplacement est vide (la citrouille
        // et les têtes sont des blocs : elles se posent, elles ne s'équipent pas au clic).
        if let Some(slot) = crate::items::armor_slot_of(stack.item).filter(|_| registry().item_to_block(stack.item).is_none()) {
            if self.inv.armor[slot].is_empty() {
                self.inv.armor[slot] = stack.clone();
                *self.inv.hand_mut(hand) = ItemStack::EMPTY;
                let n = stack.name();
                let sound = match n.split('_').next().unwrap_or("") {
                    _ if n == "elytra" => "item.armor.equip_elytra",
                    "leather" => "item.armor.equip_leather",
                    "chainmail" => "item.armor.equip_chain",
                    "iron" => "item.armor.equip_iron",
                    "golden" => "item.armor.equip_gold",
                    "diamond" => "item.armor.equip_diamond",
                    "netherite" => "item.armor.equip_netherite",
                    "turtle" => "item.armor.equip_turtle",
                    _ => "item.armor.equip_generic",
                };
                level.play_sound(self.body.pos, sound, SoundCategory::Players, 1.0, 1.0, None);
                self.send_inventory();
            }
            return;
        }
        if matches!(stack.name(), "potion" | "milk_bucket") {
            self.using = Some(Using { hand, ticks_left: 32, item: stack.item });
            return;
        }
        if stack.name() == "glass_bottle" {
            self.fill_glass_bottle(level, hand);
            return;
        }
        if let Some(food) = registry().food(stack.item) {
            let always = matches!(stack.name(), "golden_apple" | "enchanted_golden_apple" | "chorus_fruit" | "suspicious_stew");
            if self.food < 20 || always || self.creative() {
                let _ = food;
                let ticks = if stack.name() == "dried_kelp" { 16 } else { 32 };
                self.using = Some(Using { hand, ticks_left: ticks, item: stack.item });
            }
            return;
        }
        if stack.name() == "bucket" {
            self.fill_bucket(level, hand);
        }
    }

    pub fn handle_release_use(&mut self, level: &mut Level) {
        self.using = None;
        crate::ranged::release(self, level);
    }

    fn fill_bucket(&mut self, level: &mut Level, hand: Hand) {
        let eye = self.eye();
        let dir = self.body.look_dir();
        let hit = voxel_core::raycast::raycast(level, eye, dir, 5.0, &mut |p, s, out| {
            if physics::fluid_at(level, p).map(|f| f.source).unwrap_or(false) && registry().prop(s, "level").is_some() {
                out.push(Aabb::UNIT);
            } else {
                out.extend_from_slice(registry().collision_shape(s));
            }
        });
        let Some(h) = hit else { return };
        let Some(f) = physics::fluid_at(level, h.pos) else { return };
        if !f.source {
            return;
        }
        // Source d'eau/lave ou bloc immergé (`IBucketPickupHandler`).
        if crate::fluid::pickup_fluid(level, h.pos).is_none() {
            return;
        }
        let (item, snd) =
            if f.kind == FluidKind::Water { ("water_bucket", "item.bucket.fill") } else { ("lava_bucket", "item.bucket.fill_lava") };
        level.play_sound(h.pos.center(), snd, SoundCategory::Blocks, 1.0, 1.0, None);
        if self.creative() {
            let left = self.inv.add(ItemStack::of(item, 1));
            let _ = left;
        } else {
            let st = self.inv.hand_mut(hand);
            if st.count == 1 {
                *st = ItemStack::of(item, 1);
            } else {
                st.shrink(1);
                let left = self.inv.add(ItemStack::of(item, 1));
                if !left.is_empty() {
                    self.drop_stack(level, left, false);
                }
            }
        }
        self.send_inventory();
    }

    fn tick_using(&mut self, level: &mut Level) {
        let Some(mut u) = self.using else { return };
        let cur = self.inv.hand(u.hand).clone();
        if cur.item != u.item || cur.is_empty() {
            self.using = None;
            return;
        }
        u.ticks_left = u.ticks_left.saturating_sub(1);
        let elapsed = 32 - u.ticks_left.min(32);
        if elapsed > 7 && u.ticks_left % 4 == 0 {
            let pitch = 0.9 + level.rng.next_f32() * 0.2;
            let snd = if matches!(cur.name(), "potion" | "milk_bucket") { "entity.generic.drink" } else { "entity.generic.eat" };
            level.play_sound(self.body.pos, snd, SoundCategory::Players, 0.5, pitch, None);
            level.broadcast(ChunkPosOf::of(self.body.pos), None, S2C::EntityEvent { id: self.id, event: EntityEvent::EatingParticles });
        }
        if u.ticks_left == 0 && matches!(cur.name(), "potion" | "milk_bucket") {
            self.using = None;
            self.finish_drink(level, &cur, u.hand);
            return;
        }
        if u.ticks_left == 0 {
            self.using = None;
            if let Some(f) = registry().food(u.item) {
                self.food = (self.food as u32 + f.food_points as u32).min(20) as u8;
                self.saturation = (self.saturation + f.saturation).min(self.food as f32);
            }
            let pitch = level.rng.next_f32() * 0.1 + 0.9;
            level.play_sound(self.body.pos, "entity.player.burp", SoundCategory::Players, 0.5, pitch, None);
            if cur.name() == "chorus_fruit" {
                // `ChorusFruitItem.onItemUseFinish` : 16 essais à ±8 blocs.
                let from = self.body.pos;
                if let Some(to) = crate::end::gateway::chorus_teleport(level, from, 0.6, 1.8) {
                    level.play_sound(from, "item.chorus_fruit.teleport", SoundCategory::Players, 1.0, 1.0, None);
                    self.teleport(to);
                    self.body.fall_distance = 0.0;
                    level.play_sound(to, "item.chorus_fruit.teleport", SoundCategory::Players, 1.0, 1.0, None);
                }
            }
            if !self.creative() {
                let name = cur.name().to_string();
                let st = self.inv.hand_mut(u.hand);
                st.shrink(1);
                if name.ends_with("_stew") || name == "beetroot_soup" {
                    *st = ItemStack::of("bowl", 1);
                } else if name == "honey_bottle" {
                    *st = ItemStack::of("glass_bottle", 1);
                }
                self.send_hand(u.hand);
            }
        } else {
            self.using = Some(u);
        }
    }

    // ------------------------------------------------------------ inventaire

    pub fn handle_select(&mut self, slot: u8) {
        if slot < 9 {
            // Vanilla ne coupe pas la casse au changement d'objet : le client la recommence (Abort + Start)
            // et la progression serveur est recalculée avec l'objet tenu.
            self.inv.selected = slot;
            self.using = None;
        } else {
            self.out.push(S2C::HeldSlot { slot: self.inv.selected });
        }
    }

    /// `C2S::PickBlock` (molette) : comme `Minecraft.pickBlock` + `CPickItemPacket` vanilla 1.16.
    /// Survie : sélectionne l'objet s'il est en barre rapide, sinon l'échange depuis l'inventaire
    /// principal vers un slot de barre rapide adapté. Créatif : fournit 1 objet si absent.
    pub fn handle_pick_block(&mut self, level: &Level, pos: BlockPos) {
        if self.dead || self.mode == GameMode::Spectator || pos.center().distance(self.eye()) > 8.0 {
            return;
        }
        let Some(state) = level.block_state(pos) else { return };
        let reg = voxel_core::registry();
        if reg.is_air(state) {
            return;
        }
        let item = reg.block_to_item(reg.block_id_of(state));
        if item == 0 {
            return;
        }
        let creative = self.creative();
        let cur = self.inv.selected as usize;
        let main = &mut self.inv.main;
        if let Some(hb) = (0..9).find(|&i| main[i].item == item && !main[i].is_empty()) {
            self.inv.selected = hb as u8;
        } else if let Some(src) = (9..main.len()).find(|&i| main[i].item == item && !main[i].is_empty()) {
            // getSuitableHotbarSlot : slot courant s'il est vide, sinon le premier vide, sinon le courant.
            let hb = if main[cur].is_empty() { cur } else { (0..9).find(|&i| main[i].is_empty()).unwrap_or(cur) };
            main.swap(src, hb);
            self.inv.selected = hb as u8;
        } else if creative {
            let hb = if main[cur].is_empty() { cur } else { (0..9).find(|&i| main[i].is_empty()).unwrap_or(cur) };
            main[hb] = ItemStack::new(item, 1);
            self.inv.selected = hb as u8;
        } else {
            return;
        }
        self.dig = None;
        self.using = None;
        self.out.push(S2C::HeldSlot { slot: self.inv.selected });
        self.send_inventory();
    }

    pub fn handle_swap_hands(&mut self) {
        if self.mode == GameMode::Spectator {
            return;
        }
        let i = self.inv.selected as usize;
        std::mem::swap(&mut self.inv.main[i], &mut self.inv.offhand);
        self.send_hand(Hand::Main);
        self.send_hand(Hand::Off);
    }

    /// Jette un objet devant le joueur (`dropItem(stack, false, true)`).
    pub fn drop_stack(&mut self, level: &mut Level, stack: ItemStack, from_window: bool) {
        if stack.is_empty() {
            return;
        }
        let rng = &mut level.rng;
        let pos = self.eye() - DVec3::new(0.0, 0.3, 0.0);
        let (ys, yc) = (self.body.yaw.to_radians().sin() as f64, self.body.yaw.to_radians().cos() as f64);
        let (ps, pc) = (self.body.pitch.to_radians().sin() as f64, self.body.pitch.to_radians().cos() as f64);
        let a = rng.next_f64() * std::f64::consts::TAU;
        let b = 0.02 * rng.next_f64();
        let vel = DVec3::new(
            -ys * pc * 0.3 + a.cos() * b,
            -ps * 0.3 + 0.1 + (rng.next_f64() - rng.next_f64()) * 0.1,
            yc * pc * 0.3 + a.sin() * b,
        );
        let _ = from_window;
        level.entities.spawn_item(pos, vel, stack, 40);
    }

    /// `C2S::DropHeld`.
    pub fn handle_drop_held(&mut self, level: &mut Level, whole: bool) {
        if self.dead || self.mode == GameMode::Spectator {
            return;
        }
        let held = self.inv.held_mut();
        if held.is_empty() {
            return;
        }
        let n = if whole { held.count } else { 1 };
        let st = held.split(n);
        self.send_hand(Hand::Main);
        self.drop_stack(level, st, false);
    }

    /// `C2S::CreativeSetSlot` (créatif uniquement, slot 1..=45 de la fenêtre 0, -1 = jeter).
    pub fn handle_creative_set(&mut self, level: &mut Level, slot: i16, stack: ItemStack) {
        if !self.creative() {
            self.send_inventory();
            return;
        }
        let mut st = stack;
        let valid_item = st.is_empty() || registry().item(st.item).is_some();
        if !valid_item || st.count > st.max_stack().max(1) || st.damage > st.max_damage() {
            self.send_inventory();
            return;
        }
        if let Some(t) = &mut st.tag {
            // Bornes sûres en UTF-8 (pas de `truncate` au milieu d'un caractère) et champs validés.
            if let Some(n) = &mut t.display_name {
                *n = n.chars().filter(|c| !c.is_control()).take(64).collect();
            }
            if let Some(p) = &mut t.potion {
                *p = p.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.')).take(64).collect();
            }
            t.repair_cost = t.repair_cost.min(1 << 16);
            let reg = voxel_core::registry();
            for list in [&mut t.enchantments, &mut t.stored_enchantments] {
                list.retain(|e| reg.enchantment(e.id).is_some());
                list.truncate(32);
                for e in list.iter_mut() {
                    e.level = e.level.clamp(1, 10);
                }
            }
            t.enchantments.truncate(16);
            t.stored_enchantments.truncate(16);
        }
        if slot == -1 {
            self.drop_stack(level, st, false);
            return;
        }
        if !(1..=45).contains(&slot) {
            self.send_inventory();
            return;
        }
        let lay = inventory::layout(WindowType::Player);
        match lay[slot as usize].storage {
            inventory::Storage::Inv(k) => *self.inv.get_mut(k) = if st.is_empty() { ItemStack::EMPTY } else { st },
            _ => self.send_inventory(),
        }
    }

    fn open_window(&mut self, level: &mut Level, ty: WindowType, title: String, positions: Vec<BlockPos>) {
        self.close_window(level);
        self.next_window = self.next_window % 100 + 1;
        let id = self.next_window;
        let source = match ty {
            WindowType::Crafting => WindowSource::CraftingTable { pos: positions[0], grid: vec![ItemStack::EMPTY; 9] },
            WindowType::Enchanting | WindowType::Anvil => {
                WindowSource::Workstation { pos: positions[0], items: vec![ItemStack::EMPTY; ty.ext_size()] }
            }
            _ => WindowSource::Blocks(positions.clone()),
        };
        let kind = match ty {
            WindowType::Crafting => WindowKind::CraftingTable,
            WindowType::Chest { rows } => WindowKind::Chest { rows },
            WindowType::Furnace => match level.block_entity(positions[0]) {
                Some(BlockEntity::Furnace { kind: FurnaceKind::Smoker, .. }) => WindowKind::Smoker,
                Some(BlockEntity::Furnace { kind: FurnaceKind::BlastFurnace, .. }) => WindowKind::BlastFurnace,
                _ => WindowKind::Furnace,
            },
            WindowType::Player => WindowKind::PlayerInventory,
            WindowType::Enchanting => WindowKind::EnchantingTable,
            WindowType::Anvil => WindowKind::Anvil,
            WindowType::Brewing => WindowKind::BrewingStand,
        };
        if let WindowType::Chest { .. } = ty {
            let snd = if registry().block_of(level.get(positions[0])).name == "barrel" { "block.barrel.open" } else { "block.chest.open" };
            let pitch = level.rng.next_f32() * 0.1 + 0.9;
            level.play_sound(positions[0].center(), snd, SoundCategory::Blocks, 0.5, pitch, None);
        }
        self.window = Some(OpenWindow { id, ty, source, last_props: [i16::MIN; 10], rename: String::new() });
        self.out.push(S2C::OpenWindow { window: id, kind, title });
        self.send_window(level);
    }

    /// Contenu du conteneur externe de la fenêtre ouverte.
    fn load_ext(&self, level: &Level) -> Option<Vec<ItemStack>> {
        let w = self.window.as_ref()?;
        match &w.source {
            WindowSource::CraftingTable { grid, .. } => Some(grid.clone()),
            WindowSource::Workstation { items, .. } => Some(items.clone()),
            WindowSource::Blocks(ps) => {
                let mut v = Vec::new();
                for p in ps {
                    match level.block_entity(*p)? {
                        BlockEntity::Container { items, .. } => {
                            let mut it = items.clone();
                            it.resize(27, ItemStack::EMPTY);
                            v.extend(it);
                        }
                        BlockEntity::Furnace { items, .. } => v.extend(items.iter().cloned()),
                        BlockEntity::Brewing { items, .. } => v.extend(items.iter().cloned()),
                        _ => return None,
                    }
                }
                (v.len() == w.ty.ext_size()).then_some(v)
            }
        }
    }

    fn store_ext(&mut self, level: &mut Level, ext: Vec<ItemStack>) {
        let Some(w) = self.window.as_mut() else { return };
        match &mut w.source {
            WindowSource::CraftingTable { grid, .. } => *grid = ext,
            WindowSource::Workstation { items, .. } => *items = ext,
            WindowSource::Blocks(ps) => {
                let mut off = 0;
                for p in ps.clone() {
                    match level.block_entity_mut(p) {
                        Some(BlockEntity::Container { items, .. }) => {
                            let n = items.len().min(27);
                            items[..n].clone_from_slice(&ext[off..off + n]);
                            off += 27;
                        }
                        Some(BlockEntity::Furnace { items, cook_time, cook_total, kind, .. }) => {
                            if items[0].item != ext[0].item {
                                *cook_time = 0;
                                *cook_total = smelting::cook_time((*kind).into());
                            }
                            items.clone_from_slice(&ext[off..off + 3]);
                            off += 3;
                        }
                        Some(BlockEntity::Brewing { items, brew_time, .. }) => {
                            if items[3].item != ext[off + 3].item {
                                *brew_time = 0; // changement d'ingrédient : la préparation recommence
                            }
                            items.clone_from_slice(&ext[off..off + 5]);
                            off += 5;
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Envoie le contenu complet de la fenêtre ouverte (ou de l'inventaire).
    pub fn send_window(&mut self, level: &Level) {
        let Some(w) = self.window.clone() else {
            self.send_inventory();
            return;
        };
        let Some(mut ext) = self.load_ext(level) else {
            self.force_close(level);
            return;
        };
        let mut inv = self.inv.clone();
        let win = Window::new(w.ty, &mut inv, &mut ext, self.creative());
        let slots = win.slots();
        self.out.push(S2C::WindowItems { window: w.id, slots, carried: self.inv.carried.clone() });
    }

    fn force_close(&mut self, level: &Level) {
        if let Some(w) = self.window.take() {
            self.out.push(S2C::CloseWindow { window: w.id });
            for s in w.source.returned_items() {
                let left = self.inv.add(s);
                let _ = left;
            }
            let _ = level;
            self.send_inventory();
        }
    }

    /// `C2S::ClickSlot`.
    pub fn handle_click(&mut self, level: &mut Level, window: u8, slot: i16, button: u8, mode: ClickMode) {
        if self.dead || self.mode == GameMode::Spectator {
            self.send_window(level);
            return;
        }
        let creative = self.creative();
        let result = if window == 0 {
            if self.window.is_some() {
                // Clic sur l'inventaire alors qu'une autre fenêtre est ouverte : refus.
                Err(inventory::InvalidClick)
            } else {
                inventory::click_player_window(&mut self.inv, creative, slot, button, mode, &mut self.drag)
            }
        } else {
            match self.window.clone() {
                Some(w) if w.id == window => match self.load_ext(level) {
                    Some(mut ext) => {
                        let mut drag = std::mem::take(&mut self.drag);
                        // Enclume : retrait du résultat refusé si les niveaux manquent (`canTakeStack`).
                        let anvil_pre = (w.ty == WindowType::Anvil).then(|| crate::anvil::compute(&ext[0], &ext[1], creative, &w.rename));
                        let refused = (slot == 2 || mode == ClickMode::PickupAll)
                            && anvil_pre.as_ref().is_some_and(|r| !crate::anvil::can_take(r, self.xp_level, creative));
                        let res = if refused {
                            Err(inventory::InvalidClick)
                        } else {
                            let mut win = Window::new(w.ty, &mut self.inv, &mut ext, creative);
                            win.click(slot, button, mode, &mut drag)
                        };
                        self.drag = drag;
                        if let Ok(o) = &res {
                            self.after_workstation_click(level, &w, &mut ext, anvil_pre, o.anvil_taken);
                            self.store_ext(level, ext);
                        }
                        res
                    }
                    None => Err(inventory::InvalidClick),
                },
                _ => Err(inventory::InvalidClick),
            }
        };
        match result {
            Ok(out) => {
                for d in out.drops {
                    self.drop_stack(level, d, true);
                }
                if out.smelted_taken > 0 {
                    self.take_furnace_xp(level);
                }
                if out.crafted > 0 {
                    self.add_exhaustion(0.0);
                }
            }
            Err(_) => log::debug!("{} : clic invalide (fenêtre {window}, slot {slot})", self.name),
        }
        // Resynchronisation complète après chaque transaction.
        self.send_window(level);
    }

    fn take_furnace_xp(&mut self, level: &mut Level) {
        let Some(WindowSource::Blocks(ps)) = self.window.as_ref().map(|w| w.source.clone()) else { return };
        if let Some(BlockEntity::Furnace { xp, .. }) = level.block_entity_mut(ps[0]) {
            let total = *xp;
            *xp = 0.0;
            let mut n = total.floor() as u32;
            if level.rng.next_f32() < total.fract() {
                n += 1;
            }
            if n > 0 {
                level.entities.spawn_xp(self.body.pos, n);
            }
        }
    }

    /// `C2S::CloseWindow` : grilles rendues, curseur jeté.
    pub fn close_window(&mut self, level: &mut Level) {
        let mut give = Vec::new();
        if let Some(w) = self.window.take() {
            if matches!(w.ty, WindowType::Chest { .. }) {
                if let WindowSource::Blocks(ps) = &w.source {
                    let pitch = level.rng.next_f32() * 0.1 + 0.9;
                    level.play_sound(ps[0].center(), "block.chest.close", SoundCategory::Blocks, 0.5, pitch, None);
                }
            }
            give.extend(w.source.returned_items());
        } else {
            give.extend(self.inv.craft.iter_mut().map(std::mem::take));
        }
        let carried = std::mem::take(&mut self.inv.carried);
        for s in give {
            let left = self.inv.add(s);
            self.drop_stack(level, left, true);
        }
        self.drop_stack(level, carried, true);
        self.drag = DragState::default();
        self.send_inventory();
    }

    fn tick_window(&mut self, level: &mut Level) {
        let Some(w) = self.window.clone() else { return };
        let pos = match &w.source {
            WindowSource::CraftingTable { pos, .. } | WindowSource::Workstation { pos, .. } => *pos,
            WindowSource::Blocks(ps) => ps[0],
        };
        let block_ok = match &w.source {
            WindowSource::CraftingTable { .. } => info(level.get(pos)).kind == Kind::CraftingTable,
            WindowSource::Workstation { .. } => crate::workstation::block_matches(level.get(pos), w.ty),
            WindowSource::Blocks(ps) => ps.iter().all(|p| level.block_entity(*p).is_some()),
        };
        if !block_ok || self.body.pos.distance_squared(pos.center()) > 64.0 {
            self.out.push(S2C::CloseWindow { window: w.id });
            self.close_window(level);
            return;
        }
        if let WindowSource::Blocks(ps) = &w.source {
            if ps.iter().any(|p| level.be_dirty.contains(p)) {
                self.send_window(level);
            }
            if w.ty == WindowType::Brewing {
                self.sync_window_props(level);
            }
            if w.ty == WindowType::Furnace {
                if let Some(be) = level.block_entity(ps[0]) {
                    let props = smelting::window_properties(be);
                    for (i, (&now, &before)) in props.iter().zip(w.last_props.iter()).enumerate() {
                        if now != before {
                            self.out.push(S2C::WindowProperty { window: w.id, property: i as u16, value: now });
                        }
                    }
                    if let Some(ww) = self.window.as_mut() {
                        ww.last_props[..4].copy_from_slice(&props);
                    }
                }
            }
        }
        if matches!(w.source, WindowSource::Workstation { .. }) {
            self.sync_window_props(level);
        }
    }

    // ------------------------------------------------------------ survie

    pub fn add_exhaustion(&mut self, v: f32) {
        if matches!(self.mode, GameMode::Survival | GameMode::Adventure) {
            self.exhaustion = (self.exhaustion + v).min(40.0);
        }
    }

    /// Dégâts (`attackEntityFrom` simplifié : invulnérabilité 10 ticks, armure). Renvoie vrai si appliqués.
    pub fn damage(&mut self, level: &mut Level, amount: f32, cause: DamageCause) -> bool {
        if self.dead || amount <= 0.0 {
            return false;
        }
        if !self.mode.takes_damage() && !matches!(cause, DamageCause::Void | DamageCause::Kill) {
            return false;
        }
        if matches!(cause, DamageCause::Lava | DamageCause::InFire | DamageCause::OnFire) && self.effect_amp("fire_resistance").is_some() {
            return false;
        }
        let mut amount = amount;
        if self.hurt_resistant > 10 {
            if amount <= self.last_damage {
                return false;
            }
            let diff = amount - self.last_damage;
            self.last_damage = amount;
            amount = diff;
        } else {
            self.last_damage = amount;
            self.hurt_resistant = 20;
        }
        if !cause.bypasses_armor() {
            let (armor, tough) = self.inv.armor.iter().map(|s| items::armor_points(s.item)).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            let f = 2.0 + tough / 4.0;
            let g = (armor - amount / f).clamp(armor * 0.2, 20.0);
            amount *= 1.0 - g / 25.0;
        }
        // Protection magique des enchantements d'armure (`getDamageAfterMagicAbsorb`, EPF ≤ 20).
        if !matches!(cause, DamageCause::Void | DamageCause::Kill | DamageCause::Starve) {
            let epf = crate::enchanting::protection_epf(
                self.inv.armor.iter(),
                matches!(cause, DamageCause::Lava | DamageCause::InFire | DamageCause::OnFire),
                cause == DamageCause::Fall,
                cause == DamageCause::Explosion,
                false,
            );
            amount = crate::enchanting::after_magic_absorb(amount, epf);
        }
        self.add_exhaustion(0.1);
        self.health = (self.health - amount).max(0.0);
        let hurt_snd = match cause {
            DamageCause::Drown => "entity.player.hurt_drown",
            DamageCause::OnFire | DamageCause::InFire | DamageCause::Lava => "entity.player.hurt_on_fire",
            _ => "entity.player.hurt",
        };
        level.play_sound(self.body.pos, hurt_snd, SoundCategory::Players, 1.0, 1.0, None);
        level.broadcast(ChunkPosOf::of(self.body.pos), None, S2C::EntityEvent { id: self.id, event: EntityEvent::Hurt });
        if self.health <= 0.0 {
            self.die(level, cause);
        }
        true
    }

    pub fn die(&mut self, level: &mut Level, cause: DamageCause) {
        if self.dead {
            return;
        }
        self.dead = true;
        self.health = 0.0;
        self.ranged.reset();
        self.clear_effects();
        self.dig = None;
        self.delayed_dig = None;
        self.using = None;
        self.close_window(level);
        let msg = cause.death_message(&self.name);
        level.play_sound(self.body.pos, "entity.player.death", SoundCategory::Players, 1.0, 1.0, None);
        level.broadcast(ChunkPosOf::of(self.body.pos), None, S2C::EntityEvent { id: self.id, event: EntityEvent::Death });
        if !level.rules.keep_inventory {
            for s in self.inv.drain_all() {
                let p = self.body.pos + DVec3::new(0.0, 1.0, 0.0);
                let a = level.rng.next_f64() * std::f64::consts::TAU;
                let f = level.rng.next_f64() * 0.5;
                level.entities.spawn_item(p, DVec3::new(-a.sin() * f, 0.2, a.cos() * f), s, 40);
            }
            let xp = (self.xp_level * 7).min(100);
            if xp > 0 {
                level.entities.spawn_xp(self.body.pos, xp);
            }
            self.xp_level = 0;
            self.xp_progress = 0.0;
            self.xp_total = 0;
        }
        self.out.push(S2C::Death { message: msg.clone() });
        self.chat_out.push(msg);
        self.sync_stats();
    }

    /// Arrivée dans une autre dimension (portail / commande) : le client vide son monde, puis reçoit
    /// la position (le serveur renvoie ensuite les chunks de la nouvelle dimension).
    pub fn change_dimension(&mut self, dim: Dimension, pos: DVec3, yaw: f32) {
        self.dimension = dim;
        self.body.yaw = yaw;
        self.dig = None;
        self.delayed_dig = None;
        self.portal.counter = 0;
        self.portal.cooldown = crate::portal::PLAYER_COOLDOWN;
        self.portal.request = None;
        self.out.push(S2C::Respawn { dimension: dim, mode: self.mode });
        self.teleport(pos);
        self.send_full_state();
    }

    /// Réapparition (`C2S::Respawn`) au point donné.
    pub fn respawn(&mut self, spawn_pos: DVec3) {
        self.dead = false;
        self.health = 20.0;
        self.food = 20;
        self.saturation = 5.0;
        self.exhaustion = 0.0;
        self.air = 300;
        self.fire_ticks = 0;
        self.hurt_resistant = 0;
        self.body = PlayerBody::new(spawn_pos);
        self.body.no_clip = self.mode == GameMode::Spectator;
        self.abilities = abilities_for(self.mode);
        self.out.push(S2C::Respawn { dimension: self.dimension, mode: self.mode });
        self.teleport(spawn_pos);
        self.send_full_state();
    }

    pub fn add_xp(&mut self, n: u32) {
        self.xp_total = self.xp_total.saturating_add(n);
        self.xp_progress += n as f32 / xp_bar_cap(self.xp_level) as f32;
        while self.xp_progress >= 1.0 {
            self.xp_progress = (self.xp_progress - 1.0) * xp_bar_cap(self.xp_level) as f32;
            self.xp_level += 1;
            self.xp_progress /= xp_bar_cap(self.xp_level) as f32;
        }
    }

    fn try_sleep(&mut self, level: &mut Level, foot: BlockPos) {
        let t = level.day_time % 24000;
        let night = (12541..=23458).contains(&t);
        if level.dimension != Dimension::Overworld {
            self.out.push(S2C::Chat { text: "You can't sleep here".into(), kind: ChatKind::ActionBar });
            return;
        }
        // Le point de réapparition est défini même de jour (1.16).
        self.spawn = Some(foot);
        if !night {
            self.out.push(S2C::Chat { text: "You can only sleep at night".into(), kind: ChatKind::ActionBar });
            return;
        }
        if self.body.pos.distance_squared(foot.center()) > 9.0 {
            self.out.push(S2C::Chat { text: "You may not rest now; the bed is too far away".into(), kind: ChatKind::ActionBar });
            return;
        }
        self.sleeping = Some(foot);
        self.sleep_ticks = 0;
        self.body.pos = DVec3::new(foot.x as f64 + 0.5, foot.y as f64 + 0.5625, foot.z as f64 + 0.5);
        self.out.push(S2C::Chat { text: "Respawn point set".into(), kind: ChatKind::System });
    }

    pub fn wake_up(&mut self) {
        if self.sleeping.take().is_some() {
            self.sleep_ticks = 0;
            let p = self.body.pos + DVec3::new(0.0, 0.5, 0.0);
            self.teleport(p);
        }
    }

    /// Tick serveur du joueur (faim, régénération, noyade, lave, vide, casse, fenêtre).
    pub fn tick(&mut self, level: &mut Level) {
        self.ticks += 1;
        self.move_credit = (self.move_credit + 1.0).min(5.0);
        self.attack_ticks = self.attack_ticks.saturating_add(1);
        if self.hurt_resistant > 0 {
            self.hurt_resistant -= 1;
        }
        if self.sleeping.is_some() {
            self.sleep_ticks += 1;
        }
        if !self.dead {
            self.tick_digging(level);
            self.tick_using(level);
            crate::ranged::tick_player(self, level);
            self.tick_effects(level);
            self.tick_window(level);
            self.tick_environment(level);
            self.tick_food(level);
            crate::portal::tick_player(self, level);
        }
        self.sync_stats();
    }

    fn tick_environment(&mut self, level: &mut Level) {
        let pos = self.body.pos;
        // Vide.
        if pos.y < -64.0 {
            self.damage(level, 4.0, DamageCause::Void);
        }
        // Noyade.
        let eye = self.eye();
        let eb = BlockPos::from_vec(eye);
        let eyes_in_water = physics::fluid_at(level, eb)
            .map(|f| f.kind == FluidKind::Water && eye.y < eb.y as f64 + physics::fluid_height(level, eb, &f) as f64)
            .unwrap_or(false);
        if eyes_in_water && self.mode.takes_damage() && self.effect_amp("water_breathing").is_none() {
            // `decreaseAirSupply` : la respiration évite parfois la perte d'air.
            let resp = self.inv.armor[3].enchantment_level("respiration") as i32;
            if !(resp > 0 && level.rng.next_int(resp + 1) > 0) {
                self.air -= 1;
            }
            if self.air <= -20 {
                self.air = 0;
                self.damage(level, 2.0, DamageCause::Drown);
            }
        } else if self.air < 300 {
            self.air = (self.air + 4).min(300);
        }
        // Lave / feu / cactus (blocs touchés).
        let bb = self.aabb().inflate(-0.001, -0.001, -0.001);
        let mut lava = false;
        // Dégâts du feu touché : 1 (feu), 2 (feu des âmes) — `AbstractFireBlock.fireDamage`.
        let mut fire = 0.0f32;
        let mut water = false;
        let mut cactus = false;
        for x in bb.min.x.floor() as i32..=bb.max.x.floor() as i32 {
            for y in bb.min.y.floor() as i32..=bb.max.y.floor() as i32 {
                for z in bb.min.z.floor() as i32..=bb.max.z.floor() as i32 {
                    let p = BlockPos::new(x, y, z);
                    let s = level.get(p);
                    match info(s).kind {
                        Kind::Lava => lava = true,
                        Kind::Fire => fire = fire.max(if registry().block_of(s).name == "soul_fire" { 2.0 } else { 1.0 }),
                        _ => {}
                    }
                    if registry().has_flag(s, voxel_core::registry::flags::WATER) {
                        water = true;
                    }
                }
            }
        }
        let cb = self.aabb().inflate(0.01, 0.0, 0.01);
        for x in cb.min.x.floor() as i32..=cb.max.x.floor() as i32 {
            for y in cb.min.y.floor() as i32..=cb.max.y.floor() as i32 {
                for z in cb.min.z.floor() as i32..=cb.max.z.floor() as i32 {
                    if info(level.get(BlockPos::new(x, y, z))).kind == Kind::Cactus {
                        cactus = true;
                    }
                }
            }
        }
        if lava {
            self.fire_ticks = self.fire_ticks.max(300);
            self.damage(level, 4.0, DamageCause::Lava);
        } else if fire > 0.0 {
            self.fire_ticks = self.fire_ticks.max(160);
            self.damage(level, fire, DamageCause::InFire);
        }
        if cactus {
            self.damage(level, 1.0, DamageCause::Cactus);
        }
        // `isInWaterRainOrBubbleColumn` : l'eau ou la pluie éteignent le joueur.
        let head = BlockPos::from_vec(self.body.pos + DVec3::new(0.0, self.aabb().size().y, 0.0));
        let rain = crate::mob::raining_at(level, BlockPos::from_vec(self.body.pos)) || crate::mob::raining_at(level, head);
        if (water || rain) && self.fire_ticks > 0 {
            self.fire_ticks = 0;
        }
        if self.fire_ticks > 0 {
            if self.fire_ticks % 20 == 0 && !lava && fire == 0.0 {
                self.damage(level, 1.0, DamageCause::OnFire);
            }
            self.fire_ticks -= 1;
        }
    }

    /// `FoodStats.tick` 1.16.5 (+ régénération en paisible).
    fn tick_food(&mut self, level: &mut Level) {
        if !self.mode.takes_damage() {
            return;
        }
        let diff = level.difficulty;
        let natural = level.rules.natural_regeneration;
        if diff == Difficulty::Peaceful && natural {
            if self.health < 20.0 && self.ticks.is_multiple_of(20) {
                self.health = (self.health + 1.0).min(20.0);
            }
            if self.food < 20 && self.ticks.is_multiple_of(10) {
                self.food += 1;
            }
        }
        if self.exhaustion > 4.0 {
            self.exhaustion -= 4.0;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if diff != Difficulty::Peaceful {
                self.food = self.food.saturating_sub(1);
            }
        }
        let should_heal = self.health > 0.0 && self.health < 20.0;
        if natural && self.saturation > 0.0 && should_heal && self.food >= 20 {
            self.food_timer += 1;
            if self.food_timer >= 10 {
                let f = self.saturation.min(6.0);
                self.health = (self.health + f / 6.0).min(20.0);
                self.add_exhaustion(f);
                self.food_timer = 0;
            }
        } else if natural && self.food >= 18 && should_heal {
            self.food_timer += 1;
            if self.food_timer >= 80 {
                self.health = (self.health + 1.0).min(20.0);
                self.add_exhaustion(6.0);
                self.food_timer = 0;
            }
        } else if self.food == 0 {
            self.food_timer += 1;
            if self.food_timer >= 80 {
                if self.health > 10.0 || diff == Difficulty::Hard || (self.health > 1.0 && diff == Difficulty::Normal) {
                    self.damage(level, 1.0, DamageCause::Starve);
                }
                self.food_timer = 0;
            }
        } else {
            self.food_timer = 0;
        }
    }

    /// Ramasse les objets et orbes proches (`onCollideWithPlayer`).
    pub fn pickup(&mut self, level: &mut Level) {
        if self.dead || self.mode == GameMode::Spectator {
            return;
        }
        let area = self.aabb().inflate(1.0, 0.5, 1.0);
        let mut ids: Vec<EntityId> =
            level.entities.map.iter().filter(|(_, e)| !e.removed && e.aabb().intersects(&area)).map(|(id, _)| *id).collect();
        ids.sort_unstable();
        let mut changed = false;
        for id in ids {
            let Some(e) = level.entities.map.get_mut(&id) else { continue };
            match &mut e.data {
                crate::entity::EntityData::Item { stack, pickup_delay, .. } => {
                    if *pickup_delay != 0 {
                        continue;
                    }
                    let before = stack.count;
                    let left = self.inv.add(stack.clone());
                    let taken = before - left.count;
                    if taken == 0 {
                        continue;
                    }
                    changed = true;
                    level.entities.collected.push((id, self.id, taken));
                    if left.is_empty() {
                        e.removed = true;
                    } else {
                        *stack = left;
                        e.moved = true;
                    }
                    let pitch = ((level.rng.next_f32() - level.rng.next_f32()) * 0.7 + 1.0) * 2.0;
                    level.play_sound(self.body.pos, "entity.item.pickup", SoundCategory::Players, 0.2, pitch, None);
                }
                crate::entity::EntityData::Arrow(a) => {
                    if crate::ranged::try_pickup_arrow(self, a) {
                        e.removed = true;
                        changed = true;
                        level.entities.collected.push((id, self.id, 1));
                        let pitch = ((level.rng.next_f32() - level.rng.next_f32()) * 0.7 + 1.0) * 2.0;
                        level.play_sound(self.body.pos, "entity.item.pickup", SoundCategory::Players, 0.2, pitch, None);
                    }
                }
                crate::entity::EntityData::XpOrb { value, .. } => {
                    let v = *value as u32;
                    e.removed = true;
                    level.entities.collected.push((id, self.id, 1));
                    self.add_xp(v);
                    let pitch = (level.rng.next_f32() - level.rng.next_f32()) * 0.35 + 0.9;
                    level.play_sound(self.body.pos, "entity.experience_orb.pickup", SoundCategory::Players, 0.1, pitch, None);
                }
                _ => {}
            }
        }
        // Les entités ramassées sont retirées au prochain tick ; on retire tout de suite les vides.
        let gone: Vec<EntityId> = level.entities.map.iter().filter(|(_, e)| e.removed).map(|(id, _)| *id).collect();
        for id in gone {
            level.entities.remove(id);
        }
        if changed {
            if self.window.is_some() {
                self.send_window(level);
            } else {
                self.send_inventory();
            }
        }
    }
}

/// Raccourci : chunk d'une position monde.
struct ChunkPosOf;
impl ChunkPosOf {
    fn of(p: DVec3) -> voxel_core::ChunkPos {
        voxel_core::ChunkPos::from_world(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_core::{Chunk, ChunkPos};

    fn level() -> Level {
        let mut l = Level::new(Dimension::Overworld, 1);
        for cx in -2..=2 {
            for cz in -2..=2 {
                let mut c = Chunk::new(ChunkPos::new(cx, cz));
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..64 {
                            c.set(x, y, z, 1);
                        }
                    }
                }
                c.status = voxel_core::chunk::ChunkStatus::Full;
                l.chunks.insert(c.pos, Box::new(c));
            }
        }
        l
    }

    fn player(mode: GameMode) -> PlayerState {
        let mut p = PlayerState::new(1, "Steve", PlayerSave { pos: [0.5, 64.0, 0.5], game_mode: mode, ..Default::default() });
        p.body.on_ground = true;
        p
    }

    #[test]
    fn survival_break_requires_time_and_drops_with_tool() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        let pos = BlockPos::new(1, 63, 0);
        // Pierre à la main : 150 ticks, aucun objet.
        p.handle_dig(&mut l, DigAction::Start, pos, Direction::Up);
        for _ in 0..10 {
            l.time += 1;
            p.tick(&mut l);
        }
        p.handle_dig(&mut l, DigAction::Finish, pos, Direction::Up);
        assert_eq!(l.get(pos), 1, "fin trop tôt : refusée (casse différée)");
        // Pioche en pierre : 1.5*1.5/4 s = 12 ticks.
        p.handle_dig(&mut l, DigAction::Abort, pos, Direction::Up);
        p.inv.main[0] = ItemStack::of("stone_pickaxe", 1);
        p.handle_dig(&mut l, DigAction::Start, pos, Direction::Up);
        for _ in 0..12 {
            l.time += 1;
            p.tick(&mut l);
        }
        p.handle_dig(&mut l, DigAction::Finish, pos, Direction::Up);
        assert!(registry().is_air(l.get(pos)));
        assert_eq!(p.inv.main[0].damage, 1, "outil usé");
        let drop = l.entities.map.values().find_map(|e| match &e.data {
            crate::entity::EntityData::Item { stack, .. } => Some(stack.clone()),
            _ => None,
        });
        assert_eq!(drop.unwrap().name(), "cobblestone");
        // Ramassage après le délai de 10 ticks (le joueur descend dans le trou).
        p.body.pos = DVec3::new(1.5, 63.0, 0.5);
        let ticking = [ChunkPos::new(0, 0)].into_iter().collect();
        for _ in 0..30 {
            l.tick(&ticking);
            p.pickup(&mut l);
        }
        assert_eq!(p.inv.count(registry().item_id("cobblestone")), 1);
    }

    /// Bug reproduit : le client annonce la fin un peu trop tôt (casse différée), puis commence le bloc
    /// suivant. L'ancien serveur oubliait la casse différée : le premier bloc restait chez le serveur
    /// alors que le client l'avait déjà retiré (bloc fantôme).
    #[test]
    fn delayed_break_survives_starting_the_next_block() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.inv.main[0] = ItemStack::of("stone_pickaxe", 1);
        let a = BlockPos::new(1, 63, 0);
        let b = BlockPos::new(1, 63, 1);
        // 4/1.5/30 par tick -> 12 ticks ; le client finit 2 ticks trop tôt (latence).
        p.handle_dig(&mut l, DigAction::Start, a, Direction::Up);
        for _ in 0..6 {
            l.time += 1;
            p.tick(&mut l);
        }
        p.handle_dig(&mut l, DigAction::Finish, a, Direction::Up);
        assert_eq!(l.get(a), 1, "moins de 70 % : casse différée");
        p.handle_dig(&mut l, DigAction::Start, b, Direction::Up);
        for _ in 0..8 {
            l.time += 1;
            p.tick(&mut l);
        }
        assert!(registry().is_air(l.get(a)), "la casse différée aboutit malgré le bloc suivant");
        assert_eq!(p.dig.as_ref().map(|d| d.pos), Some(b), "le bloc suivant est toujours en cours");
    }

    #[test]
    fn haste_and_mining_fatigue_change_server_break_time() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.inv.main[0] = ItemStack::of("stone_pickaxe", 1);
        let pos = BlockPos::new(1, 63, 0);
        // Célérité II : x1.4 -> 4*1.4/1.5/30 = 0.1244/tick, 8 ticks suffisent (12 sans effet).
        p.effects.push(crate::potion::ActiveEffect { id: crate::potion::effect_id("haste").unwrap(), amp: 1, duration: 600 });
        p.handle_dig(&mut l, DigAction::Start, pos, Direction::Up);
        for _ in 0..7 {
            l.time += 1;
            p.tick(&mut l);
        }
        p.handle_dig(&mut l, DigAction::Finish, pos, Direction::Up);
        assert!(registry().is_air(l.get(pos)), "Célérité prise en compte par le serveur");
        // Fatigue I : x0.3 -> 0.0267/tick : 12 ticks ne suffisent plus.
        p.effects.clear();
        p.effects.push(crate::potion::ActiveEffect { id: crate::potion::effect_id("mining_fatigue").unwrap(), amp: 0, duration: 600 });
        let pos2 = BlockPos::new(2, 63, 0);
        p.handle_dig(&mut l, DigAction::Start, pos2, Direction::Up);
        for _ in 0..11 {
            l.time += 1;
            p.tick(&mut l);
        }
        p.handle_dig(&mut l, DigAction::Finish, pos2, Direction::Up);
        assert_eq!(l.get(pos2), 1, "Fatigue de minage prise en compte");
    }

    #[test]
    fn wooden_slab_breaks_by_hand_with_drop_and_fire_is_punched_out() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        let pos = BlockPos::new(1, 64, 0);
        l.set_block(pos, registry().default_state("jungle_slab"), 0);
        // Dalle en bois : 2 de dureté, aucun outil requis -> 2*1.5 = 3 s = 60 ticks, objet lâché.
        p.handle_dig(&mut l, DigAction::Start, pos, Direction::Up);
        for _ in 0..59 {
            l.time += 1;
            p.tick(&mut l);
        }
        p.handle_dig(&mut l, DigAction::Finish, pos, Direction::Up);
        assert!(registry().is_air(l.get(pos)));
        let drop = l.entities.map.values().find_map(|e| match &e.data {
            crate::entity::EntityData::Item { stack, .. } => Some(stack.clone()),
            _ => None,
        });
        assert_eq!(drop.map(|s| s.name().to_string()).as_deref(), Some("jungle_slab"));
        // Feu : dureté 0, éteint d'un coup, son d'extinction et aucun objet.
        let f = BlockPos::new(2, 64, 0);
        l.set_block(f, registry().default_state("fire"), UPDATE_NEIGHBORS);
        l.events.clear();
        p.handle_dig(&mut l, DigAction::Start, f, Direction::Up);
        assert!(registry().is_air(l.get(f)));
        assert!(l.events.iter().any(|e| matches!(&e.msg, S2C::Sound { name, .. } if name == "block.fire.extinguish")));
    }

    #[test]
    fn out_of_range_and_creative() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        let far = BlockPos::new(9, 63, 0);
        p.handle_dig(&mut l, DigAction::Start, far, Direction::Up);
        assert!(p.dig.is_none(), "hors de portée refusé");
        assert!(p.out.iter().any(|m| matches!(m, S2C::BlockUpdate { pos, .. } if *pos == far)));
        p.inv.main[0] = ItemStack::of("dirt", 5);
        p.handle_use_item_on(&mut l, BlockPos::new(12, 63, 0), Direction::Up, Vec3::new(0.5, 1.0, 0.5), Hand::Main, &[p.aabb()]);
        assert!(registry().is_air(l.get(BlockPos::new(12, 64, 0))));
        assert_eq!(p.inv.main[0].count, 5);
        // Placement valide, mais pas dans le joueur.
        p.handle_use_item_on(&mut l, BlockPos::new(2, 63, 0), Direction::Up, Vec3::new(0.5, 1.0, 0.5), Hand::Main, &[p.aabb()]);
        assert_eq!(registry().block_of(l.get(BlockPos::new(2, 64, 0))).name, "dirt");
        assert_eq!(p.inv.main[0].count, 4);
        p.handle_use_item_on(&mut l, BlockPos::new(0, 63, 0), Direction::Up, Vec3::new(0.5, 1.0, 0.5), Hand::Main, &[p.aabb()]);
        assert!(registry().is_air(l.get(BlockPos::new(0, 64, 0))), "pas de bloc dans le joueur");
        // Créatif : casse instantanée sans objet, pas de consommation.
        let mut c = player(GameMode::Creative);
        c.handle_dig(&mut l, DigAction::Start, BlockPos::new(1, 63, 1), Direction::Up);
        assert!(registry().is_air(l.get(BlockPos::new(1, 63, 1))));
    }

    #[test]
    fn move_validation_rejects_teleport_and_noclip() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.handle_move(&mut l, DVec3::new(0.7, 64.0, 0.5), 0.0, 0.0, true);
        assert!(p.teleport_pending.is_none());
        p.handle_move(&mut l, DVec3::new(20.0, 64.0, 0.5), 0.0, 0.0, true);
        let id = p.teleport_pending.expect("trop rapide : corrigé");
        assert!((p.body.pos.x - 0.7).abs() < 1e-9);
        p.teleport_ack(id);
        // Dans un mur : refusé.
        l.set_block(BlockPos::new(1, 64, 0), 1, 0);
        l.set_block(BlockPos::new(1, 65, 0), 1, 0);
        p.handle_move(&mut l, DVec3::new(1.5, 64.0, 0.5), 0.0, 0.0, true);
        assert!(p.teleport_pending.is_some());
    }

    #[test]
    fn move_burst_is_rate_limited() {
        // Rafale de `Move` sans tick serveur (audit sécurité H5) : au-delà du crédit de 5, correction.
        let mut l = level();
        let mut p = player(GameMode::Creative);
        let start = p.body.pos;
        for i in 1..=5 {
            p.handle_move(&mut l, start + DVec3::new(0.2 * i as f64, 0.0, 0.0), 0.0, 0.0, true);
            assert!(p.teleport_pending.is_none(), "mouvement {i} légitime accepté");
        }
        p.handle_move(&mut l, start + DVec3::new(1.2, 0.0, 0.0), 0.0, 0.0, true);
        assert!(p.teleport_pending.is_some(), "6e mouvement sans tick refusé");
    }

    #[test]
    fn fall_damage_and_food() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.body.on_ground = false;
        let mut y = 74.0;
        p.body.pos.y = y;
        while y > 64.0 {
            y = (y - 0.9f64).max(64.0);
            p.move_credit = 1.0; // un tick serveur s'écoule entre deux `Move`
            p.handle_move(&mut l, DVec3::new(0.5, y, 0.5), 0.0, 0.0, y <= 64.0);
        }
        assert!((p.health - 13.0).abs() < 1e-3, "chute de 10 blocs = 7 dégâts : {}", p.health);
        // Régénération rapide : saturation > 0 et faim 20 -> soin toutes les 10 ticks.
        p.food = 20;
        p.saturation = 5.0;
        let h = p.health;
        for _ in 0..10 {
            p.tick(&mut l);
        }
        assert!(p.health > h);
        // Manger : 32 ticks.
        p.food = 10;
        p.inv.main[0] = ItemStack::of("bread", 2);
        p.handle_use_item(&mut l, Hand::Main);
        for _ in 0..32 {
            p.tick(&mut l);
        }
        assert_eq!(p.food, 15);
        assert_eq!(p.inv.main[0].count, 1);
    }

    #[test]
    fn crafting_table_window_and_chest_persistence() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        let r = registry();
        l.set_block(BlockPos::new(1, 64, 0), r.default_state("chest"), UPDATE_NEIGHBORS);
        p.inv.main[0] = ItemStack::of("diamond", 3);
        p.handle_use_item_on(&mut l, BlockPos::new(1, 64, 0), Direction::Up, Vec3::new(0.5, 1.0, 0.5), Hand::Main, &[]);
        let id = p.window.as_ref().expect("coffre ouvert").id;
        // Shift-clic depuis la barre (slot 27 + 27 = 54) vers le coffre.
        p.handle_click(&mut l, id, 54, 0, ClickMode::QuickMove);
        match l.block_entity(BlockPos::new(1, 64, 0)) {
            Some(BlockEntity::Container { items, .. }) => assert_eq!(items[0].count, 3),
            other => panic!("{other:?}"),
        }
        assert!(p.inv.main[0].is_empty());
        p.close_window(&mut l);
        // Casser le coffre lâche son contenu.
        p.mode = GameMode::Creative;
        l.destroy_block(BlockPos::new(1, 64, 0), true, None);
        let n: u32 = l
            .entities
            .map
            .values()
            .filter_map(|e| match &e.data {
                crate::entity::EntityData::Item { stack, .. } if stack.name() == "diamond" => Some(stack.count as u32),
                _ => None,
            })
            .sum();
        assert_eq!(n, 3);
    }

    fn open_at(p: &mut PlayerState, l: &mut Level, block: &str) -> u8 {
        let pos = BlockPos::new(1, 64, 0);
        l.set_block(pos, registry().default_state(block), UPDATE_NEIGHBORS);
        p.handle_use_item_on(l, pos, Direction::Up, Vec3::new(0.5, 1.0, 0.5), Hand::Main, &[]);
        p.window.as_ref().expect("fenêtre ouverte").id
    }

    #[test]
    fn enchanting_table_enchants_item_and_book() {
        let mut l = level();
        let shelf = registry().default_state("bookshelf");
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx.abs() == 2 || dz.abs() == 2 {
                    for dy in 0..=1 {
                        l.set_block(BlockPos::new(1 + dx, 64 + dy, dz), shelf, 0);
                    }
                }
            }
        }
        let mut p = player(GameMode::Survival);
        p.xp_level = 30;
        p.xp_seed = 4242;
        p.inv.main[0] = ItemStack::of("diamond_pickaxe", 1);
        p.inv.main[1] = ItemStack::of("lapis_lazuli", 5);
        let id = open_at(&mut p, &mut l, "enchanting_table");
        assert_eq!(p.window.as_ref().unwrap().ty, WindowType::Enchanting);
        p.handle_click(&mut l, id, 29, 0, ClickMode::QuickMove);
        p.handle_click(&mut l, id, 30, 0, ClickMode::QuickMove);
        p.out.clear();
        p.tick(&mut l);
        let props: Vec<_> = p
            .out
            .iter()
            .filter_map(|m| if let S2C::WindowProperty { property, value, .. } = m { Some((*property, *value)) } else { None })
            .collect();
        assert_eq!(props.len(), 10, "propriétés 0..9 envoyées : {props:?}");
        let cost = |i: u16| props.iter().find(|x| x.0 == i).unwrap().1;
        assert!(cost(0) > 0 && cost(0) <= 10 && cost(1) > 0 && cost(2) == 30, "15 bibliothèques : {props:?}");
        let seed = p.xp_seed;
        p.handle_window_button(&mut l, id, 0);
        assert_eq!(p.xp_level, 29, "1 niveau pour la 1re offre");
        assert_ne!(p.xp_seed, seed, "nouvelle graine après enchantement");
        match &p.window.as_ref().unwrap().source {
            WindowSource::Workstation { items, .. } => {
                assert!(!items[0].enchantments().is_empty());
                assert_eq!(items[1].count, 4, "1 lapis consommé");
            }
            _ => panic!(),
        }
        // Livre : devient un livre enchanté avec enchantements stockés.
        p.close_window(&mut l);
        assert!(p.inv.main.iter().any(|s| s.name() == "diamond_pickaxe" && !s.enchantments().is_empty()));
        p.inv.main.iter_mut().for_each(|s| *s = ItemStack::EMPTY);
        p.inv.main[0] = ItemStack::of("book", 1);
        p.inv.main[1] = ItemStack::of("lapis_lazuli", 3);
        p.xp_level = 30;
        let id = open_at(&mut p, &mut l, "enchanting_table");
        p.handle_click(&mut l, id, 29, 0, ClickMode::QuickMove);
        p.handle_click(&mut l, id, 30, 0, ClickMode::QuickMove);
        p.handle_window_button(&mut l, id, 2);
        let WindowSource::Workstation { items, .. } = &p.window.as_ref().unwrap().source else { panic!() };
        assert_eq!(items[0].name(), "enchanted_book");
        assert!(!items[0].tag.as_ref().unwrap().stored_enchantments.is_empty());
        assert_eq!(p.xp_level, 27);
        // Sans assez de lapis : refus.
        p.close_window(&mut l);
    }

    #[test]
    fn anvil_repairs_and_charges_levels() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        let mut pick = ItemStack::of("iron_pickaxe", 1);
        pick.damage = 200;
        p.inv.main[0] = pick;
        p.inv.main[1] = ItemStack::of("iron_ingot", 4);
        p.xp_level = 3;
        let id = open_at(&mut p, &mut l, "anvil");
        p.handle_click(&mut l, id, 30, 0, ClickMode::QuickMove);
        p.handle_click(&mut l, id, 31, 0, ClickMode::QuickMove);
        let WindowSource::Workstation { items, .. } = &p.window.as_ref().unwrap().source else { panic!() };
        assert_eq!(items[2].name(), "iron_pickaxe", "aperçu du résultat");
        // 3 niveaux < coût 4 : retrait refusé.
        p.handle_click(&mut l, id, 2, 0, ClickMode::Pickup);
        assert!(p.inv.carried.is_empty());
        p.xp_level = 10;
        p.handle_click(&mut l, id, 2, 0, ClickMode::Pickup);
        assert_eq!(p.inv.carried.name(), "iron_pickaxe");
        assert_eq!(p.inv.carried.damage, 0);
        assert_eq!(p.xp_level, 6);
        let WindowSource::Workstation { items, .. } = &p.window.as_ref().unwrap().source else { panic!() };
        assert!(items[0].is_empty() && items[1].is_empty() && items[2].is_empty());
    }

    #[test]
    fn anvil_rename_costs_a_level_and_clearing_removes_the_name() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.inv.main[0] = ItemStack::of("iron_sword", 1);
        p.xp_level = 5;
        let id = open_at(&mut p, &mut l, "anvil");
        p.handle_click(&mut l, id, 30, 0, ClickMode::QuickMove);
        p.rename_item(&l, "Excalibur");
        let WindowSource::Workstation { items, .. } = &p.window.as_ref().unwrap().source else { panic!() };
        assert_eq!(items[2].tag.as_ref().and_then(|t| t.display_name.clone()).as_deref(), Some("Excalibur"));
        p.rename_item(&l, &"x".repeat(40));
        assert_eq!(p.window.as_ref().unwrap().rename, "Excalibur", "nom trop long ignoré");
        p.handle_click(&mut l, id, 2, 0, ClickMode::Pickup);
        assert_eq!(p.inv.carried.display_name(), "Excalibur");
        assert_eq!(p.xp_level, 4, "renommage : 1 niveau");
        // Retrait du nom : nom vide, +1 niveau.
        let named = std::mem::take(&mut p.inv.carried);
        p.inv.main[1] = named;
        p.handle_click(&mut l, id, 31, 0, ClickMode::QuickMove);
        p.rename_item(&l, "");
        let WindowSource::Workstation { items, .. } = &p.window.as_ref().unwrap().source else { panic!() };
        assert_eq!(items[2].tag.as_ref().and_then(|t| t.display_name.clone()), None);
        p.handle_click(&mut l, id, 2, 0, ClickMode::Pickup);
        assert_eq!(p.xp_level, 3);
    }

    #[test]
    fn brewing_stand_window_and_potions_effects() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.inv.main[0] = crate::potion::make_potion("potion", "water");
        p.inv.main[1] = ItemStack::of("nether_wart", 1);
        p.inv.main[2] = ItemStack::of("blaze_powder", 2);
        let id = open_at(&mut p, &mut l, "brewing_stand");
        for slot in [32, 33, 34] {
            p.handle_click(&mut l, id, slot, 0, ClickMode::QuickMove);
        }
        let pos = BlockPos::new(1, 64, 0);
        let Some(BlockEntity::Brewing { items, .. }) = l.block_entity(pos) else { panic!() };
        assert_eq!(items[0].name(), "potion");
        assert_eq!(items[3].name(), "nether_wart");
        assert_eq!(items[4].count, 2);
        let mut chunks = rustc_hash::FxHashSet::default();
        chunks.insert(pos.chunk());
        for _ in 0..402 {
            l.tick(&chunks);
        }
        let Some(BlockEntity::Brewing { items, .. }) = l.block_entity(pos) else { panic!() };
        assert_eq!(crate::potion::potion_of(&items[0]), Some("awkward"));
        // Sucre : vitesse en 400 ticks.
        let Some(BlockEntity::Brewing { items, .. }) = l.block_entity_mut(pos) else { panic!() };
        items[3] = ItemStack::of("sugar", 1);
        for _ in 0..402 {
            l.tick(&chunks);
        }
        let Some(BlockEntity::Brewing { items, .. }) = l.block_entity(pos) else { panic!() };
        assert_eq!(crate::potion::potion_of(&items[0]), Some("swiftness"));
        let brewed = items[0].clone();
        // Boire : vitesse (+20 %), la bouteille revient vide, le lait retire l'effet.
        p.close_window(&mut l);
        p.inv.main[0] = brewed;
        p.inv.selected = 0;
        p.handle_use_item(&mut l, Hand::Main);
        for _ in 0..33 {
            p.tick(&mut l);
        }
        assert_eq!(p.inv.main[0].name(), "glass_bottle");
        assert_eq!(p.effect_amp("speed"), Some(0));
        assert!((p.abilities.walk_speed - 0.12).abs() < 1e-6);
        assert!(p.out.iter().any(|m| matches!(m, S2C::Effect { remove: false, duration: 3600, .. })));
        p.inv.main[0] = ItemStack::of("milk_bucket", 1);
        p.handle_use_item(&mut l, Hand::Main);
        for _ in 0..33 {
            p.tick(&mut l);
        }
        assert!(p.effects.is_empty());
        assert!((p.abilities.walk_speed - 0.1).abs() < 1e-6);
        assert_eq!(p.inv.main[0].name(), "bucket");
    }

    #[test]
    fn potion_effects_heal_poison_regen_and_protection() {
        let mut l = level();
        let mut p = player(GameMode::Survival);
        p.health = 10.0;
        p.add_effect("regeneration", 100, 0);
        for _ in 0..50 {
            p.tick(&mut l);
        }
        assert!(p.health > 10.5, "régénération : {}", p.health);
        p.effects.clear();
        p.health = 10.0;
        p.add_effect("poison", 100, 0);
        for _ in 0..100 {
            p.tick(&mut l);
            p.hurt_resistant = 0;
        }
        assert!(p.health < 10.0 && p.health >= 1.0, "le poison ne tue pas : {}", p.health);
        // Résistance au feu et protection.
        p.health = 20.0;
        p.effects.clear();
        p.add_effect("fire_resistance", 100, 0);
        assert!(!p.damage(&mut l, 4.0, DamageCause::Lava));
        p.effects.clear();
        p.hurt_resistant = 0;
        let mut boots = ItemStack::of("diamond_boots", 1);
        let mut tag = voxel_core::item::ItemTag::default();
        tag.enchantments.push(voxel_core::item::Enchantment { id: registry().enchantment_by_name("protection").unwrap().id, level: 4 });
        boots.tag = Some(Box::new(tag));
        p.inv.armor[0] = boots;
        assert!(p.damage(&mut l, 10.0, DamageCause::Generic));
        // armure : diamant bottes 3 → 10 × (1 - max(3 - 10/2, 0.6)/25) = 9.76 ; EPF 4 → ×0.84.
        assert!((p.health - (20.0 - 9.76 * 0.84)).abs() < 0.05, "{}", p.health);
    }
}
