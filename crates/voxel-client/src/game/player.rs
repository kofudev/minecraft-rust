//! Joueur local : prédiction du mouvement (`voxel_game::physics`), casse/utilisation
//! (`ClientPlayerInteractionManager` vanilla), cible visée, bruits de pas, air, animations.
use super::mining::{self, DigContext};
use super::session::{Session, SessionEvent};
use glam::{DVec3, Vec3};
use voxel_core::raycast::{raycast, BlockHit};
use voxel_core::{registry, Aabb, BlockGetter, BlockPos, Direction, GameMode, Hand, ItemStack};
use voxel_game::physics::{self, Abilities, MoveInput, PlayerBody};
use voxel_net::{DigAction, EntityId, SoundCategory, C2S};

/// État des commandes pour un tick (rempli par l'application depuis les raccourcis).
#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
    /// Boutons maintenus.
    pub attack: bool,
    pub use_item: bool,
    /// Appuis survenus depuis le tick précédent.
    pub attack_presses: u8,
    pub use_presses: u8,
    pub pick_presses: u8,
}

/// Cible sous le réticule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Block(BlockHit),
    Entity(EntityId, DVec3),
}

#[derive(Clone, Copy, Debug)]
struct Digging {
    pos: BlockPos,
    face: Direction,
    progress: f32,
}

pub struct LocalPlayer {
    pub body: PlayerBody,
    pub prev_pos: DVec3,
    pub abilities: Abilities,
    /// Orientation courante (mise à jour à chaque frame par la souris).
    pub yaw: f32,
    pub pitch: f32,
    pub target: Option<Target>,
    digging: Option<Digging>,
    pub dig_cooldown: u8,
    pub use_cooldown: u8,
    /// Clic droit maintenu sur un objet « utilisé » (arc, bouclier...) : ticks écoulés depuis le début.
    pub use_active: bool,
    pub use_ticks: u32,
    /// Balancement du bras : ticks écoulés (None = immobile).
    swing_ticks: Option<u8>,
    prev_swing: f32,
    swing: f32,
    /// Ticks depuis la dernière attaque (indicateur d'attaque).
    pub attack_ticks: u32,
    pub horizontal_speed: f32,
    pub prev_horizontal_speed: f32,
    pub stride: f32,
    pub prev_stride: f32,
    distance_walked: f32,
    next_step: f32,
    pub air: i32,
    pub hurt_time: u8,
    camera_y: f64,
    prev_camera_y: f64,
    fly_timer: u8,
    sprint_timer: u8,
    prev_controls: Controls,
    sprint_intent: bool,
    sent_state: (bool, bool, bool),
    /// Œil dans l'eau / la lave (brouillard et bulles).
    pub eye_in_water: bool,
    pub eye_in_lava: bool,
}

pub const MAX_AIR: i32 = 300;

impl LocalPlayer {
    pub fn new(pos: DVec3) -> Self {
        LocalPlayer {
            body: PlayerBody::new(pos),
            prev_pos: pos,
            abilities: Abilities::default(),
            yaw: 0.0,
            pitch: 0.0,
            target: None,
            digging: None,
            dig_cooldown: 0,
            use_cooldown: 0,
            use_active: false,
            use_ticks: 0,
            swing_ticks: None,
            prev_swing: 0.0,
            swing: 0.0,
            attack_ticks: 100,
            horizontal_speed: 0.0,
            prev_horizontal_speed: 0.0,
            stride: 0.0,
            prev_stride: 0.0,
            distance_walked: 0.0,
            next_step: 1.0,
            air: MAX_AIR,
            hurt_time: 0,
            camera_y: PlayerBody::EYE_HEIGHT,
            prev_camera_y: PlayerBody::EYE_HEIGHT,
            fly_timer: 0,
            sprint_timer: 0,
            prev_controls: Controls::default(),
            sprint_intent: false,
            sent_state: (false, false, false),
            eye_in_water: false,
            eye_in_lava: false,
        }
    }

    pub fn teleport(&mut self, pos: DVec3, yaw: f32, pitch: f32) {
        self.body.pos = pos;
        self.body.vel = DVec3::ZERO;
        self.prev_pos = pos;
        self.yaw = yaw;
        self.pitch = pitch.clamp(-90.0, 90.0);
        self.body.yaw = yaw;
        self.body.pitch = self.pitch;
        self.body.fall_distance = 0.0;
    }

    pub fn set_mode(&mut self, mode: GameMode) {
        self.abilities.may_fly = matches!(mode, GameMode::Creative | GameMode::Spectator);
        if !self.abilities.may_fly {
            self.abilities.flying = false;
        }
        if mode == GameMode::Spectator {
            self.abilities.flying = true;
        }
        self.digging = None;
    }

    pub fn reset_after_respawn(&mut self) {
        self.air = MAX_AIR;
        self.digging = None;
        self.body.vel = DVec3::ZERO;
        self.body.fall_distance = 0.0;
    }

    pub fn on_block_changed(&mut self, pos: BlockPos) {
        if self.digging.map(|d| d.pos == pos).unwrap_or(false) {
            // Le bloc a changé sous la pioche (cassé par le serveur ou un autre joueur).
        }
    }

    pub fn swing(&mut self) {
        if self.swing_ticks.map(|t| t >= 3).unwrap_or(true) {
            self.swing_ticks = Some(0);
        }
    }

    /// Progression du balancement interpolée (`getHandSwingProgress`).
    pub fn swing_progress(&self, partial: f32) -> f32 {
        let mut d = self.swing - self.prev_swing;
        if d < 0.0 {
            d += 1.0;
        }
        self.prev_swing + d * partial
    }

    /// Progression de recharge de l'attaque (indicateur 1.9+), vitesse selon l'objet tenu.
    pub fn attack_cooldown(&self, held: &ItemStack, partial: f32) -> f32 {
        let ticks = 20.0 / attack_speed(held.name());
        ((self.attack_ticks as f32 + partial) / ticks).clamp(0.0, 1.0)
    }

    /// Position de l'œil interpolée (hauteur de caméra lissée comme `Camera.updateEyeHeight`).
    pub fn eye(&self, partial: f32) -> DVec3 {
        let p = self.prev_pos.lerp(self.body.pos, partial as f64);
        let cy = self.prev_camera_y + (self.camera_y - self.prev_camera_y) * partial as f64;
        p + DVec3::new(0.0, cy, 0.0)
    }

    /// Étape de casse affichée (0..9) pour le rendu.
    pub fn breaking(&self) -> Option<(BlockPos, u8)> {
        self.digging.filter(|d| d.progress > 0.0).map(|d| (d.pos, ((d.progress * 10.0) as i32 - 1).clamp(0, 9) as u8))
    }

    pub fn reach(mode: GameMode) -> f64 {
        if mode == GameMode::Creative {
            5.0
        } else {
            4.5
        }
    }

    /// Met à jour la cible (bloc via les contours du modèle, ou entité) depuis l'œil.
    pub fn update_target(
        &mut self,
        s_world: &super::world::ClientWorld,
        assets: &voxel_assets::Assets,
        mode: GameMode,
        partial: f32,
        local_id: EntityId,
    ) {
        let eye = self.eye(partial);
        let dir = physics::look_vector(self.yaw, self.pitch);
        let reach = Self::reach(mode);
        let block = raycast(s_world, eye, dir, reach, &mut |_, st, out| {
            out.extend_from_slice(assets.block_models.outline(st));
        });
        let block_dist = block.map(|b| b.distance).unwrap_or(reach);
        // Entités : portée 3 en survie, 6 en créatif (`GameRenderer.updateTargetedEntity`).
        let ent_reach = if mode == GameMode::Creative { 6.0f64.min(block_dist) } else { 3.0f64.min(block_dist) };
        let to = eye + dir * ent_reach;
        let mut best: Option<(f64, EntityId, DVec3)> = None;
        for e in s_world.entities.values() {
            if e.id == local_id
                || e.death_ticks > 0
                || matches!(e.kind, voxel_net::EntityKind::Item { .. } | voxel_net::EntityKind::ExperienceOrb { .. })
            {
                continue;
            }
            let (w, h) = entity_size(&e.kind);
            let bb = Aabb::for_entity(e.render_pos(partial), w, h).inflate(0.1, 0.1, 0.1);
            if let Some((t, _)) = bb.clip_segment(eye, to) {
                let d = t * ent_reach;
                if best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, e.id, eye + dir * d));
                }
            }
        }
        self.target = match (best, block) {
            (Some((_, id, p)), _) => Some(Target::Entity(id, p)),
            (None, Some(b)) => Some(Target::Block(b)),
            _ => None,
        };
    }

    pub fn target_block(&self) -> Option<BlockHit> {
        match self.target {
            Some(Target::Block(b)) => Some(b),
            _ => None,
        }
    }
}

/// L'objet tenu est « utilisé » en continu clic droit maintenu (ralentit le joueur ×0.2) :
/// nourriture mangeable, potions, lait, arcs, arbalètes, tridents, boucliers.
pub fn using_item_kind(held: &ItemStack, food: u8, mode: GameMode) -> bool {
    if held.is_empty() {
        return false;
    }
    let n = held.name();
    if n == "crossbow" {
        return voxel_game::ranged::charged_count(held) == 0; // chargée : un clic tire, pas d'utilisation continue
    }
    if matches!(n, "bow" | "trident" | "shield" | "potion" | "milk_bucket" | "honey_bottle") {
        return true;
    }
    if registry().food(held.item).is_some() {
        let always = matches!(n, "golden_apple" | "enchanted_golden_apple" | "chorus_fruit" | "suspicious_stew");
        return always || food < 20 || mode == GameMode::Creative;
    }
    false
}

/// Vitesse d'attaque vanilla (attribut `generic.attack_speed`) selon l'objet.
pub fn attack_speed(item: &str) -> f32 {
    fn mat(n: &str) -> &str {
        n.split('_').next().unwrap_or("")
    }
    if item.ends_with("_sword") {
        1.6
    } else if item.ends_with("_shovel") {
        1.0
    } else if item.ends_with("_pickaxe") {
        1.2
    } else if item.ends_with("_axe") {
        match mat(item) {
            "wooden" | "stone" => 0.8,
            "iron" => 0.9,
            _ => 1.0,
        }
    } else if item.ends_with("_hoe") {
        match mat(item) {
            "wooden" | "golden" => 1.0,
            "stone" => 2.0,
            "iron" => 3.0,
            _ => 4.0,
        }
    } else if item == "trident" {
        1.1
    } else {
        4.0
    }
}

/// Dimensions (largeur, hauteur) d'une entité pour la visée.
pub fn entity_size(kind: &voxel_net::EntityKind) -> (f64, f64) {
    match kind {
        voxel_net::EntityKind::Player { .. } => (0.6, 1.8),
        voxel_net::EntityKind::Typed { type_name } => {
            registry().entity_by_name(type_name).map(|d| (d.width as f64, d.height as f64)).unwrap_or((0.6, 1.8))
        }
        voxel_net::EntityKind::Item { .. } => (0.25, 0.25),
        voxel_net::EntityKind::FallingBlock { .. } => (0.98, 0.98),
        voxel_net::EntityKind::ExperienceOrb { .. } => (0.5, 0.5),
    }
}

/// Fluide à l'œil (`isSubmergedIn`) : bloc d'eau/lave dont la surface dépasse l'œil.
fn eye_fluid(world: &super::world::ClientWorld, eye: DVec3) -> (bool, bool) {
    let p = BlockPos::from_vec(eye);
    let Some(st) = world.block_state(p) else { return (false, false) };
    let r = registry();
    let water = r.has_flag(st, voxel_core::registry::flags::WATER) || r.prop_bool(st, "waterlogged") == Some(true);
    let lava = r.has_flag(st, voxel_core::registry::flags::LAVA);
    if !water && !lava {
        return (false, false);
    }
    let level = r.prop_int(st, "level").unwrap_or(0);
    let height = if level == 0 || level >= 8 { 8.0 / 9.0 } else { (8 - level) as f64 / 9.0 };
    let under = eye.y < p.y as f64 + height + 0.11111111;
    (water && under, lava && under)
}

impl Session {
    /// Tick du joueur local (20 Hz) : entrées -> physique -> réseau -> actions.
    pub fn tick_local(&mut self, c: &Controls, paused: bool) {
        let status_bars = self.has_status_bars();
        let fx = |name: &str| voxel_game::potion::effect_id(name).and_then(|id| self.effects.get(&id)).map(|e| e.0);
        let jump_boost = fx("jump_boost").map(|a| 0.1 * (a as f32 + 1.0)).unwrap_or(0.0);
        let breathing = fx("water_breathing").is_some() || fx("conduit_power").is_some();
        let using_item = self.using_stack().is_some();
        let p = &mut self.player;
        p.prev_pos = p.body.pos;
        p.prev_camera_y = p.camera_y;
        p.prev_horizontal_speed = p.horizontal_speed;
        p.prev_stride = p.stride;
        p.prev_swing = p.swing;
        p.attack_ticks = p.attack_ticks.saturating_add(1);
        p.hurt_time = p.hurt_time.saturating_sub(1);
        if let Some(t) = p.swing_ticks {
            let t = t + 1;
            if t >= 6 {
                p.swing_ticks = None;
                p.swing = 0.0;
            } else {
                p.swing_ticks = Some(t);
                p.swing = t as f32 / 6.0;
            }
        }
        if !self.has_position || self.dead.is_some() || !self.world.is_loaded(BlockPos::from_vec(p.body.pos).chunk()) {
            return;
        }
        let c = if paused { Controls::default() } else { *c };
        let prev = p.prev_controls;
        p.prev_controls = c;
        p.fly_timer = p.fly_timer.saturating_sub(1);
        p.sprint_timer = p.sprint_timer.saturating_sub(1);
        // Double saut : vol créatif (abilityResyncCountdown = 7).
        if c.jump && !prev.jump && p.abilities.may_fly && self.game_mode != GameMode::Spectator {
            if p.fly_timer == 0 {
                p.fly_timer = 7;
            } else {
                p.abilities.flying = !p.abilities.flying;
                p.fly_timer = 0;
            }
        }
        // Sprint : touche maintenue, ou double appui avant (ticksLeftToDoubleTapSprint = 7).
        let can_sprint = self.food > 6 || p.abilities.may_fly;
        if c.forward && !prev.forward && !c.back {
            if p.sprint_timer > 0 && can_sprint {
                p.sprint_intent = true;
            } else {
                p.sprint_timer = 7;
            }
        }
        if c.sprint && c.forward && can_sprint {
            p.sprint_intent = true;
        }
        if !c.forward || p.body.horizontal_collision || !can_sprint || c.sneak {
            p.sprint_intent = false;
        }
        let input = MoveInput {
            forward: c.forward as i32 as f32 - c.back as i32 as f32,
            strafe: c.left as i32 as f32 - c.right as i32 as f32,
            jump: c.jump,
            sneak: c.sneak,
            sprint: p.sprint_intent,
        };
        p.body.yaw = p.yaw;
        p.body.pitch = p.pitch;
        p.body.using_item = c.use_item && using_item;
        p.body.jump_boost = jump_boost;
        let world = &self.world;
        physics::tick_player(world, &mut p.body, &input, &mut p.abilities);
        if !p.body.sprinting {
            p.sprint_intent = p.sprint_intent && c.forward;
        }
        // Caméra lissée, vitesse de marche, foulée (bobbing).
        p.camera_y += (p.body.eye_height() - p.camera_y) * 0.5;
        let d = p.body.pos - p.prev_pos;
        let hd = (d.x * d.x + d.z * d.z).sqrt() as f32;
        p.horizontal_speed += hd * 0.6;
        let g = if p.body.on_ground { (p.body.vel.x * p.body.vel.x + p.body.vel.z * p.body.vel.z).sqrt().min(0.1) as f32 } else { 0.0 };
        p.stride += (g - p.stride) * 0.4;
        // Fluides à l'œil et air (Entity.baseTick).
        let eye = p.body.eye_pos();
        let (w, l) = eye_fluid(world, eye);
        p.eye_in_water = w;
        p.eye_in_lava = l;
        if w && !breathing && status_bars {
            p.air = (p.air - 1).max(-20);
        } else {
            p.air = (p.air + 4).min(MAX_AIR);
        }
        // Bruits de pas (Entity.move / playStepSound).
        let mut step_sound = None;
        if p.body.on_ground && !p.body.sneaking && hd > 0.0 {
            p.distance_walked += hd * 0.6;
            if p.distance_walked > p.next_step {
                p.next_step = p.distance_walked.floor() + 1.0;
                let below = BlockPos::from_vec(p.body.pos - DVec3::new(0.0, 0.2, 0.0));
                let mut st = world.get(below);
                let above = world.get(below.offset(0, 1, 0));
                if registry().block_of(above).name == "snow" {
                    st = above;
                }
                if !registry().is_air(st) && !registry().has_flag(st, voxel_core::registry::flags::FLUID) {
                    let g = voxel_game::block_info::info(st).sound;
                    step_sound = Some((g.step.to_string(), g.volume * 0.15, g.pitch));
                }
            }
        }
        let pos = p.body.pos;
        let msg_move = C2S::Move { pos, yaw: p.yaw, pitch: p.pitch, on_ground: p.body.on_ground };
        let state = (p.body.sneaking, p.body.sprinting, p.abilities.flying);
        let state_changed = state != p.sent_state;
        p.sent_state = state;
        if let Some((name, volume, pitch)) = step_sound {
            self.events.push(SessionEvent::Sound { name, pos, volume, pitch, category: SoundCategory::Players });
        }
        if state_changed {
            self.send(C2S::PlayerState { sneaking: state.0, sprinting: state.1, flying: state.2 });
        }
        self.send(msg_move);
        if paused || self.game_mode == GameMode::Spectator {
            return;
        }
        self.tick_actions(&c);
    }

    /// Clics : attaque, casse continue, utilisation (répétée toutes les 4 ticks), choix de bloc.
    fn tick_actions(&mut self, c: &Controls) {
        if self.player.use_cooldown > 0 {
            self.player.use_cooldown -= 1;
        }
        for _ in 0..c.attack_presses.min(4) {
            self.do_attack();
        }
        for _ in 0..c.use_presses.min(4) {
            self.do_use();
        }
        if c.pick_presses > 0 {
            self.do_pick();
        }
        // Casse continue (handleBlockBreaking).
        match (c.attack, self.player.target_block()) {
            (true, Some(hit)) if c.attack_presses == 0 => self.continue_digging(hit.pos, hit.face),
            (true, Some(_)) => {}
            _ => self.cancel_digging(),
        }
        if c.use_item && c.use_presses == 0 && self.player.use_cooldown == 0 {
            self.do_use();
        }
        // Utilisation continue : durée de charge locale (FOV, animation), `ReleaseUseItem` au relâchement.
        let using = c.use_item && self.using_stack().is_some();
        if using {
            self.player.use_ticks = if self.player.use_active { self.player.use_ticks + 1 } else { 0 };
        } else if self.player.use_active {
            self.send(C2S::ReleaseUseItem);
            self.player.use_ticks = 0;
        }
        self.player.use_active = using;
    }

    /// Objet utilisé en continu (clic droit maintenu) : main principale, ou bouclier de la main secondaire
    /// si la main principale n'a aucun usage (vanilla : la main secondaire sert en repli).
    pub fn using_stack(&self) -> Option<ItemStack> {
        let main = self.held();
        if using_item_kind(main, self.food, self.game_mode) {
            return Some(main.clone());
        }
        let off = self.offhand();
        let busy = !main.is_empty() && voxel_game::ranged::has_other_use(main.name());
        (!busy && off.name() == "shield" && !off.is_empty()).then(|| off.clone())
    }

    fn dig_context(&self) -> DigContext {
        DigContext {
            on_ground: self.player.body.on_ground || self.player.abilities.flying && false,
            submerged: self.player.eye_in_water
                && self.held().enchantment_level("aqua_affinity") == 0
                && self.inventory[5].enchantment_level("aqua_affinity") == 0,
            haste: self.effect("haste").or(self.effect("conduit_power")),
            fatigue: self.effect("mining_fatigue"),
        }
    }

    fn do_attack(&mut self) {
        self.player.swing();
        self.send(C2S::SwingArm { hand: Hand::Main });
        match self.player.target {
            Some(Target::Entity(id, _)) => {
                self.send(C2S::AttackEntity { id });
                self.player.attack_ticks = 0;
            }
            Some(Target::Block(hit)) => self.start_digging(hit.pos, hit.face),
            None => self.player.attack_ticks = 0,
        }
    }

    fn start_digging(&mut self, pos: BlockPos, face: Direction) {
        if self.game_mode == GameMode::Adventure {
            return;
        }
        if self.is_creative() {
            if self.player.dig_cooldown > 0 {
                return;
            }
            self.send(C2S::Dig { action: DigAction::Start, pos, face });
            self.predict_break(pos);
            self.player.dig_cooldown = 5;
            return;
        }
        if let Some(d) = self.player.digging {
            if d.pos == pos {
                return;
            }
            self.send(C2S::Dig { action: DigAction::Abort, pos: d.pos, face: d.face });
        }
        let state = self.world.get(pos);
        let delta = mining::break_delta(state, self.held(), self.dig_context());
        self.send(C2S::Dig { action: DigAction::Start, pos, face });
        if delta >= 1.0 {
            self.send(C2S::Dig { action: DigAction::Finish, pos, face });
            self.predict_break(pos);
            self.player.digging = None;
        } else {
            self.player.digging = Some(Digging { pos, face, progress: 0.0 });
        }
    }

    fn continue_digging(&mut self, pos: BlockPos, face: Direction) {
        if self.player.dig_cooldown > 0 {
            self.player.dig_cooldown -= 1;
            return;
        }
        if self.is_creative() {
            self.player.dig_cooldown = 5;
            self.player.swing();
            self.send(C2S::SwingArm { hand: Hand::Main });
            self.send(C2S::Dig { action: DigAction::Start, pos, face });
            self.predict_break(pos);
            return;
        }
        match self.player.digging {
            Some(d) if d.pos == pos => {
                let state = self.world.get(pos);
                if registry().is_air(state) {
                    self.player.digging = None;
                    return;
                }
                let delta = mining::break_delta(state, self.held(), self.dig_context());
                let progress = d.progress + delta;
                self.player.swing();
                self.events.push(SessionEvent::BlockHit { pos, face, state });
                if self.ticks & 3 == 0 {
                    let g = voxel_game::block_info::info(state).sound;
                    self.events.push(SessionEvent::Sound {
                        name: g.hit.into(),
                        pos: pos.center(),
                        volume: (g.volume + 1.0) / 8.0,
                        pitch: g.pitch * 0.5,
                        category: SoundCategory::Blocks,
                    });
                }
                if progress >= 1.0 {
                    self.send(C2S::Dig { action: DigAction::Finish, pos, face });
                    self.predict_break(pos);
                    self.player.digging = None;
                    self.player.dig_cooldown = 5;
                } else {
                    self.player.digging = Some(Digging { pos, face, progress });
                }
            }
            _ => self.start_digging(pos, face),
        }
    }

    fn cancel_digging(&mut self) {
        if let Some(d) = self.player.digging.take() {
            self.send(C2S::Dig { action: DigAction::Abort, pos: d.pos, face: d.face });
        }
    }

    /// Prédiction locale de la casse (le serveur corrige par BlockUpdate si refusé).
    fn predict_break(&mut self, pos: BlockPos) {
        if self.is_creative() && self.held().name().ends_with("_sword") {
            return; // les épées ne cassent pas en créatif
        }
        self.world.set_block(pos, voxel_core::registry::AIR);
    }

    fn do_use(&mut self) {
        self.player.use_cooldown = 4;
        // Arc, arbalète, bouclier, projectiles : l'objet prime sur l'interaction avec une entité visée.
        let ranged = matches!(
            self.held().name(),
            "bow" | "crossbow" | "shield" | "snowball" | "egg" | "ender_pearl" | "splash_potion" | "experience_bottle"
        ) || (self.held().is_empty() && self.offhand().name() == "shield");
        if ranged && matches!(self.player.target, Some(Target::Entity(..)) | None) {
            self.send(C2S::UseItem { hand: Hand::Main });
            return;
        }
        match self.player.target {
            Some(Target::Entity(id, _)) => {
                self.send(C2S::InteractEntity { id, hand: Hand::Main });
                self.player.swing();
            }
            Some(Target::Block(hit)) => {
                let cursor = (hit.point - hit.pos.as_dvec3()).as_vec3();
                let eye = self.player.body.eye_pos();
                let inside = BlockPos::from_vec(eye) == hit.pos;
                self.send(C2S::UseItemOn {
                    pos: hit.pos,
                    face: hit.face,
                    cursor: Vec3::new(cursor.x, cursor.y, cursor.z),
                    hand: Hand::Main,
                    inside,
                });
                if registry().item_to_block(self.held().item).is_some() {
                    self.player.swing();
                    self.send(C2S::SwingArm { hand: Hand::Main });
                }
            }
            None => {
                if !self.held().is_empty() {
                    self.send(C2S::UseItem { hand: Hand::Main });
                }
            }
        }
    }

    /// Choix du bloc (clic molette) : `PickBlock`, résolu par le serveur (survie : sélection
    /// si l'objet est dans l'inventaire ; créatif : fourni), protocole v2.
    fn do_pick(&mut self) {
        if let Some(hit) = self.player.target_block() {
            self.send(C2S::PickBlock { pos: hit.pos });
        }
    }

    pub fn select_hotbar(&mut self, slot: u8) {
        let slot = slot % 9;
        if slot != self.selected {
            self.selected = slot;
            self.send(C2S::SelectHotbar { slot });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attack_speeds_follow_vanilla_attributes() {
        assert_eq!(attack_speed("diamond_sword"), 1.6);
        assert_eq!(attack_speed("wooden_axe"), 0.8);
        assert_eq!(attack_speed("iron_axe"), 0.9);
        assert_eq!(attack_speed("iron_hoe"), 3.0);
        assert_eq!(attack_speed("stone"), 4.0);
        let p = LocalPlayer::new(DVec3::ZERO);
        // Main nue : 5 ticks pour recharger complètement.
        assert!((p.attack_cooldown(&ItemStack::EMPTY, 0.0) - 1.0).abs() < 1e-6);
        let mut p2 = LocalPlayer::new(DVec3::ZERO);
        p2.attack_ticks = 2;
        assert!((p2.attack_cooldown(&ItemStack::EMPTY, 0.5) - 0.5).abs() < 1e-6);
    }
}
