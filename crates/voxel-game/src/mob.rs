//! Mobs (`LivingEntity`/`MobEntity` 1.16.5) : attributs, dégâts (invulnérabilité 10 ticks, armure,
//! recul), environnement (feu, lave, noyade, chute, vide, soleil), déplacement (`LivingEntity.travel`),
//! mort (animation 20 ticks, butin, XP), sons, métadonnées. L'IA est dans `crate::ai`.
use crate::ai::Brain;
use crate::entity::{Entities, Entity, EntityData};
use crate::level::Level;
use crate::physics::{fluid_at, fluid_flow, fluid_height, move_aabb, FluidKind, STEP_HEIGHT};
use crate::player::{DamageCause, PlayerState};
use glam::DVec3;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use voxel_core::{registry, Aabb, BlockGetter, BlockPos, BlockStateId, Difficulty, GameMode, ItemId, ItemStack};
use voxel_net::{EntityEvent, EntityId, EntityMeta, ParticleKind, SoundCategory, S2C};

/// Bits de `EntityMeta::flags`.
pub const FLAG_IGNITED: u32 = 1;
pub const FLAG_SHEARED: u32 = 2;
/// Enderman en colère (cri) / zombie bras levés / squelette qui vise.
pub const FLAG_AGGRESSIVE: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MobKind {
    Pig,
    Cow,
    Sheep,
    Chicken,
    Zombie,
    Skeleton,
    Creeper,
    Spider,
    Enderman,
}

/// Attributs vanilla (`func_234215_eI_`/`registerAttributes`).
#[derive(Clone, Copy, Debug)]
pub struct Attrs {
    pub max_health: f32,
    pub speed: f64,
    pub damage: f32,
    pub follow_range: f64,
    pub armor: f32,
}

impl MobKind {
    pub const ALL: [MobKind; 9] = [
        MobKind::Pig,
        MobKind::Cow,
        MobKind::Sheep,
        MobKind::Chicken,
        MobKind::Zombie,
        MobKind::Skeleton,
        MobKind::Creeper,
        MobKind::Spider,
        MobKind::Enderman,
    ];
    pub fn type_name(self) -> &'static str {
        match self {
            MobKind::Pig => "pig",
            MobKind::Cow => "cow",
            MobKind::Sheep => "sheep",
            MobKind::Chicken => "chicken",
            MobKind::Zombie => "zombie",
            MobKind::Skeleton => "skeleton",
            MobKind::Creeper => "creeper",
            MobKind::Spider => "spider",
            MobKind::Enderman => "enderman",
        }
    }
    pub fn from_name(n: &str) -> Option<MobKind> {
        Self::ALL.into_iter().find(|k| k.type_name() == n.strip_prefix("minecraft:").unwrap_or(n))
    }
    /// Catégorie MONSTER (sinon CREATURE).
    pub fn hostile(self) -> bool {
        matches!(self, MobKind::Zombie | MobKind::Skeleton | MobKind::Creeper | MobKind::Spider | MobKind::Enderman)
    }
    /// `CreatureAttribute.UNDEAD` : respire sous l'eau, brûle au soleil.
    pub fn undead(self) -> bool {
        matches!(self, MobKind::Zombie | MobKind::Skeleton)
    }
    pub fn attrs(self) -> Attrs {
        let a = |max_health, speed, damage, follow_range, armor| Attrs { max_health, speed, damage, follow_range, armor };
        match self {
            MobKind::Pig => a(10.0, 0.25, 0.0, 16.0, 0.0),
            MobKind::Cow => a(10.0, 0.2, 0.0, 16.0, 0.0),
            MobKind::Sheep => a(8.0, 0.23, 0.0, 16.0, 0.0),
            MobKind::Chicken => a(4.0, 0.25, 0.0, 16.0, 0.0),
            MobKind::Zombie => a(20.0, 0.23, 3.0, 35.0, 2.0),
            MobKind::Skeleton => a(20.0, 0.25, 2.0, 16.0, 0.0),
            MobKind::Creeper => a(20.0, 0.25, 2.0, 16.0, 0.0),
            MobKind::Spider => a(16.0, 0.3, 2.0, 16.0, 0.0),
            MobKind::Enderman => a(40.0, 0.3, 7.0, 64.0, 0.0),
        }
    }
    fn sound_category(self) -> SoundCategory {
        if self.hostile() {
            SoundCategory::Hostile
        } else {
            SoundCategory::Neutral
        }
    }
    /// `getSoundVolume` (vache 0.4).
    fn volume(self) -> f32 {
        if self == MobKind::Cow {
            0.4
        } else {
            1.0
        }
    }
    fn ambient_sound(self, m: &Mob) -> Option<&'static str> {
        Some(match self {
            MobKind::Pig => "entity.pig.ambient",
            MobKind::Cow => "entity.cow.ambient",
            MobKind::Sheep => "entity.sheep.ambient",
            MobKind::Chicken => "entity.chicken.ambient",
            MobKind::Zombie => "entity.zombie.ambient",
            MobKind::Skeleton => "entity.skeleton.ambient",
            MobKind::Creeper => return None,
            MobKind::Spider => "entity.spider.ambient",
            MobKind::Enderman if m.angry => "entity.enderman.scream",
            MobKind::Enderman => "entity.enderman.ambient",
        })
    }
    /// `getTalkInterval` : 120 pour les animaux, 80 sinon.
    fn talk_interval(self) -> i32 {
        if self.hostile() {
            80
        } else {
            120
        }
    }
    fn step_sound(self) -> Option<&'static str> {
        Some(match self {
            MobKind::Pig => "entity.pig.step",
            MobKind::Cow => "entity.cow.step",
            MobKind::Sheep => "entity.sheep.step",
            MobKind::Chicken => "entity.chicken.step",
            MobKind::Zombie => "entity.zombie.step",
            MobKind::Skeleton => "entity.skeleton.step",
            MobKind::Spider => "entity.spider.step",
            MobKind::Creeper | MobKind::Enderman => return None,
        })
    }
}

/// Couleurs de teinture (ordre `DyeColor`).
pub const DYE_COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

#[derive(Clone, Debug)]
pub struct Mob {
    pub kind: MobKind,
    pub health: f32,
    pub max_health: f32,
    /// Animation de dégâts (10 ticks).
    pub hurt_time: u32,
    /// `hurtResistantTime` (20 → fenêtre d'invulnérabilité de 10 ticks).
    pub hurt_resistant: u32,
    pub last_damage: f32,
    /// Animation de mort (0 = vivant).
    pub death_time: u32,
    /// Dernier attaquant (`revengeTarget`) et tick de l'attaque.
    pub last_attacker: Option<EntityId>,
    pub revenge_tick: u32,
    /// Frappé par un joueur depuis moins de 100 ticks (XP et butin « tué par un joueur »).
    pub recently_hit: u32,
    pub attacking_player: Option<EntityId>,
    pub looting: u8,
    pub fire_ticks: i32,
    pub air: i32,
    /// Cible d'attaque (joueur).
    pub target: Option<EntityId>,
    pub idle_time: u32,
    pub persistent: bool,
    pub custom_name: Option<String>,
    /// Âge (`growingAge`) : < 0 = bébé.
    pub age: i32,
    /// Couleur du mouton (index `DYE_COLORS`).
    pub color: u8,
    pub sheared: bool,
    pub egg_timer: i32,
    /// Creeper : `timeSinceIgnited`, état (-1/1), allumé au briquet.
    pub swell: i32,
    pub swell_dir: i32,
    /// Zombie : peut casser les portes (difficile).
    pub can_break_doors: bool,
    /// Enderman : bloc porté, en colère, dernier regard.
    pub carried: Option<BlockStateId>,
    pub angry: bool,
    pub last_stare: u32,
    pub ambient_timer: i32,
    walk_dist: f32,
    next_step: f32,
    // Contrôles de mouvement (`moveForward`, `moveStrafing`, `isJumping`).
    pub move_forward: f32,
    pub move_strafe: f32,
    pub jumping: bool,
    jump_ticks: u32,
    pub horizontal_collision: bool,
    /// Squelette : ticks d'arc bandé (0 = pas en train de viser).
    pub bow_use: u32,
    pub aggressive: bool,
    pub brain: Brain,
    sent_meta: Option<EntityMeta>,
}

impl Mob {
    pub fn new(kind: MobKind) -> Mob {
        let a = kind.attrs();
        Mob {
            kind,
            health: a.max_health,
            max_health: a.max_health,
            hurt_time: 0,
            hurt_resistant: 0,
            last_damage: 0.0,
            death_time: 0,
            last_attacker: None,
            revenge_tick: 0,
            recently_hit: 0,
            attacking_player: None,
            looting: 0,
            fire_ticks: -1,
            air: 300,
            target: None,
            idle_time: 0,
            persistent: false,
            custom_name: None,
            age: 0,
            color: 0,
            sheared: false,
            egg_timer: 6000,
            swell: 0,
            swell_dir: -1,
            can_break_doors: false,
            carried: None,
            angry: false,
            last_stare: 0,
            ambient_timer: 0,
            walk_dist: 0.0,
            next_step: 1.0,
            move_forward: 0.0,
            move_strafe: 0.0,
            jumping: false,
            jump_ticks: 0,
            horizontal_collision: false,
            bow_use: 0,
            aggressive: false,
            brain: Brain::default(),
            sent_meta: None,
        }
    }
    pub fn is_baby(&self) -> bool {
        self.age < 0
    }
    pub fn is_dead(&self) -> bool {
        self.health <= 0.0 || self.death_time > 0
    }
    pub fn size(&self) -> (f64, f64) {
        let r = voxel_core::registry();
        let (w, h) = r.entity_by_name(self.kind.type_name()).map(|e| (e.width as f64, e.height as f64)).unwrap_or((0.6, 1.8));
        if self.is_baby() {
            (w * 0.5, h * 0.5)
        } else {
            (w, h)
        }
    }
    pub fn aabb(&self, pos: DVec3) -> Aabb {
        let (w, h) = self.size();
        Aabb::for_entity(pos, w, h)
    }
    /// Hauteur des yeux (`getStandingEyeHeight` ≈ 0.85 × hauteur ; valeurs vanilla spécifiques).
    pub fn eye_height(&self) -> f64 {
        let (_, h) = self.size();
        match self.kind {
            MobKind::Enderman => 2.55,
            MobKind::Spider => 0.65,
            MobKind::Zombie | MobKind::Skeleton if self.is_baby() => 0.93,
            MobKind::Zombie => 1.74,
            MobKind::Skeleton => 1.74,
            _ => h * 0.85,
        }
    }
    /// Vitesse de base (bébé zombie : +50 %).
    pub fn speed(&self) -> f64 {
        let s = self.kind.attrs().speed;
        if self.kind == MobKind::Zombie && self.is_baby() {
            s * 1.5
        } else {
            s
        }
    }
    pub fn meta(&self) -> EntityMeta {
        let mut flags = 0;
        if self.swell_dir > 0 && self.kind == MobKind::Creeper {
            flags |= FLAG_IGNITED;
        }
        if self.sheared {
            flags |= FLAG_SHEARED;
        }
        if self.aggressive || self.angry {
            flags |= FLAG_AGGRESSIVE;
        }
        let variant = match self.kind {
            MobKind::Sheep => self.color as u32,
            MobKind::Enderman => self.carried.unwrap_or(0) as u32,
            _ => 0,
        };
        EntityMeta {
            on_fire: self.fire_ticks > 0,
            baby: self.is_baby(),
            health: self.health.max(0.0),
            max_health: self.max_health,
            variant,
            custom_name: self.custom_name.clone(),
            pose: if self.death_time > 0 { 3 } else { 0 },
            flags,
            ..Default::default()
        }
    }
    /// Équipement visible (squelette : arc).
    pub fn equipment(&self) -> Vec<(u8, ItemStack)> {
        if self.kind == MobKind::Skeleton {
            vec![(0, ItemStack::of("bow", 1))]
        } else {
            Vec::new()
        }
    }
    pub fn can_despawn(&self) -> bool {
        // `AnimalEntity.canDespawn` = false ; nommé = persistant.
        self.kind.hostile() && !self.persistent && self.custom_name.is_none()
    }
}

// ------------------------------------------------------------------ joueurs vus par les mobs

/// Vue d'un joueur pour l'IA (remplie par le serveur avant le tick du niveau).
#[derive(Clone, Debug)]
pub struct PlayerInfo {
    pub id: EntityId,
    pub pos: DVec3,
    pub eye: DVec3,
    pub look: DVec3,
    pub mode: GameMode,
    pub dead: bool,
    pub sneaking: bool,
    pub main_hand: ItemId,
    pub off_hand: ItemId,
    pub head: ItemId,
}

impl PlayerInfo {
    pub fn of(p: &PlayerState) -> PlayerInfo {
        PlayerInfo {
            id: p.id,
            pos: p.body.pos,
            eye: p.eye(),
            look: crate::physics::look_vector(p.body.yaw, p.body.pitch),
            mode: p.mode,
            dead: p.dead,
            sneaking: p.body.sneaking,
            main_hand: p.inv.held().item,
            off_hand: p.inv.offhand.item,
            head: p.inv.armor.get(3).map(|s| s.item).unwrap_or(0),
        }
    }
    /// `EntityPredicates.CAN_AI_TARGET` : ni créatif ni spectateur, vivant.
    pub fn targetable(&self) -> bool {
        !self.dead && matches!(self.mode, GameMode::Survival | GameMode::Adventure)
    }
    pub fn aabb(&self) -> Aabb {
        Aabb::for_entity(self.pos, 0.6, 1.8)
    }
}

/// Effet à appliquer à un joueur (les joueurs vivent hors du `Level`).
#[derive(Clone, Debug)]
pub enum PlayerEffect {
    Hurt {
        target: EntityId,
        amount: f32,
        cause: DamageCause,
        /// Position de l'attaquant (recul `applyKnockback(0.4)`).
        from: Option<DVec3>,
        /// Dégâts ajustés à la difficulté (`isDifficultyScaled`).
        scaled: bool,
        fire_ticks: i32,
    },
    Message {
        target: EntityId,
        msg: S2C,
    },
}

impl PlayerEffect {
    fn target(&self) -> EntityId {
        match self {
            PlayerEffect::Hurt { target, .. } | PlayerEffect::Message { target, .. } => *target,
        }
    }
}

/// Applique au joueur les effets produits par le tick du niveau (dégâts de mobs, flèches, explosions).
pub fn apply_player_effects(level: &mut Level, p: &mut PlayerState) {
    if level.player_effects.is_empty() {
        return;
    }
    let all = std::mem::take(&mut level.player_effects);
    let (mine, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|e| e.target() == p.id);
    level.player_effects = rest;
    for eff in mine {
        match eff {
            PlayerEffect::Message { msg, .. } => p.out.push(msg),
            PlayerEffect::Hurt { amount, cause, from, scaled, fire_ticks, .. } => {
                let mut amount = amount;
                if scaled {
                    // `PlayerEntity.attackEntityFrom` : ajustement à la difficulté.
                    amount = match level.difficulty {
                        Difficulty::Peaceful => 0.0,
                        Difficulty::Easy => (amount / 2.0 + 1.0).min(amount),
                        Difficulty::Normal => amount,
                        Difficulty::Hard => amount * 1.5,
                    };
                }
                if amount <= 0.0 {
                    continue;
                }
                let hurt_before = p.hurt_resistant;
                if p.damage(level, amount, cause) {
                    if fire_ticks > 0 && p.mode.takes_damage() {
                        p.fire_ticks = p.fire_ticks.max(fire_ticks);
                    }
                    if let (Some(f), true) = (from, hurt_before <= 10) {
                        let v = knockback(p.body.vel, p.body.on_ground, 0.4, f.x - p.body.pos.x, f.z - p.body.pos.z);
                        p.body.vel = v;
                        p.out.push(S2C::EntityVelocity { id: p.id, vel: v });
                    }
                }
            }
        }
    }
}

/// `LivingEntity.applyKnockback(strength, ratioX, ratioZ)`.
pub fn knockback(vel: DVec3, on_ground: bool, strength: f64, rx: f64, rz: f64) -> DVec3 {
    let (mut rx, mut rz) = (rx, rz);
    if rx * rx + rz * rz < 1.0e-4 {
        rx = 0.01;
        rz = 0.0;
    }
    let k = DVec3::new(rx, 0.0, rz).normalize() * strength;
    DVec3::new(vel.x / 2.0 - k.x, if on_ground { (vel.y / 2.0 + strength).min(0.4) } else { vel.y }, vel.z / 2.0 - k.z)
}

// ------------------------------------------------------------------ création

/// Crée un mob avec l'initialisation vanilla (`onInitialSpawn`) : couleur de mouton, bébés, portes.
pub fn new_mob(level: &mut Level, kind: MobKind, group_index: u32) -> Mob {
    let mut m = Mob::new(kind);
    let rng = &mut level.rng;
    m.egg_timer = rng.next_int(6000) + 6000;
    match kind {
        MobKind::Sheep => {
            // `SheepEntity.getRandomSheepColor`.
            let i = rng.next_int(100);
            m.color = if i < 5 {
                15
            } else if i < 10 {
                7
            } else if i < 15 {
                8
            } else if i < 18 {
                12
            } else if rng.next_int(500) == 0 {
                6
            } else {
                0
            };
        }
        MobKind::Zombie => {
            // `func_241399_a_` : 5 % de bébés ; portes : `getClampedAdditionalDifficulty * 0.1` (approximé par 0.1 en difficile).
            if rng.next_f32() < 0.05 {
                m.age = -1;
            }
            m.can_break_doors = level.difficulty == Difficulty::Hard && rng.next_f32() < 0.1;
        }
        _ => {}
    }
    // `AgeableEntity.onInitialSpawn` : 5 % de petits dans un groupe (sauf le premier).
    if !kind.hostile() && group_index > 0 && rng.next_f32() <= 0.05 {
        m.age = -24000;
    }
    m
}

/// Fait apparaître un mob ; renvoie son identifiant.
pub fn spawn_mob(level: &mut Level, kind: MobKind, pos: DVec3, yaw: f32) -> EntityId {
    let m = new_mob(level, kind, 0);
    spawn_with(level, m, pos, yaw)
}

pub fn spawn_with(level: &mut Level, m: Mob, pos: DVec3, yaw: f32) -> EntityId {
    let mut e = Entities::new_entity(pos, DVec3::ZERO, EntityData::Mob(Box::new(m)));
    e.yaw = yaw;
    e.head_yaw = yaw;
    level.entities.insert(e)
}

// ------------------------------------------------------------------ dégâts

/// Source de dégâts d'un mob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Src {
    Player { id: EntityId, pos: DVec3, looting: u8 },
    Mob { id: EntityId, pos: DVec3 },
    Arrow { shooter: Option<EntityId>, from: Option<DVec3>, by_player: bool },
    Explosion { from: Option<DVec3> },
    Fall,
    InFire,
    OnFire,
    Lava,
    Drown,
    Void,
    Cactus,
    Generic,
}

impl Src {
    fn bypasses_armor(self) -> bool {
        matches!(self, Src::Fall | Src::Drown | Src::Void | Src::OnFire)
    }
    fn attacker_pos(self) -> Option<DVec3> {
        match self {
            Src::Player { pos, .. } | Src::Mob { pos, .. } => Some(pos),
            Src::Arrow { from, .. } | Src::Explosion { from } => from,
            _ => None,
        }
    }
    fn attacker(self) -> Option<EntityId> {
        match self {
            Src::Player { id, .. } | Src::Mob { id, .. } => Some(id),
            Src::Arrow { shooter, .. } => shooter,
            _ => None,
        }
    }
    fn player(self) -> Option<EntityId> {
        match self {
            Src::Player { id, .. } => Some(id),
            Src::Arrow { shooter: Some(id), by_player: true, .. } => Some(id),
            _ => None,
        }
    }
}

/// `CombatRules.getDamageAfterAbsorb`.
pub fn after_armor(amount: f32, armor: f32, toughness: f32) -> f32 {
    let f = 2.0 + toughness / 4.0;
    let g = (armor - amount / f).clamp(armor * 0.2, 20.0);
    amount * (1.0 - g / 25.0)
}

fn sound_pitch(level: &mut Level, m: &Mob) -> f32 {
    let r = (level.rng.next_f32() - level.rng.next_f32()) * 0.2;
    if m.is_baby() {
        r + 1.5
    } else {
        r + 1.0
    }
}

fn play(level: &mut Level, e: &Entity, m: &Mob, name: &str) {
    let p = sound_pitch(level, m);
    level.play_sound(e.pos, name, m.kind.sound_category(), m.kind.volume(), p, None);
}

/// Dégâts infligés à une entité mob de la carte (hors tick). Renvoie vrai si appliqués.
pub fn hurt_entity(level: &mut Level, e: &mut Entity, amount: f32, src: Src) -> bool {
    let EntityData::Mob(mut m) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else { return false };
    let r = hurt(level, e, &mut m, amount, src);
    e.data = EntityData::Mob(m);
    r
}

/// `LivingEntity.attackEntityFrom` (version mob).
pub fn hurt(level: &mut Level, e: &mut Entity, m: &mut Mob, amount: f32, src: Src) -> bool {
    if m.is_dead() || amount <= 0.0 || e.removed {
        return false;
    }
    // Enderman : esquive les projectiles par téléportation (`EndermanEntity.attackEntityFrom`).
    if m.kind == MobKind::Enderman && matches!(src, Src::Arrow { .. }) {
        for _ in 0..64 {
            if crate::ai::teleport_randomly(level, e, m) {
                break;
            }
        }
        return false;
    }
    m.idle_time = 0;
    let mut amount = amount;
    let full;
    if m.hurt_resistant > 10 {
        if amount <= m.last_damage {
            return false;
        }
        let d = amount - m.last_damage;
        m.last_damage = amount;
        amount = d;
        full = false;
    } else {
        m.last_damage = amount;
        m.hurt_resistant = 20;
        m.hurt_time = 10;
        full = true;
    }
    if !src.bypasses_armor() {
        amount = after_armor(amount, m.kind.attrs().armor, 0.0);
    }
    m.health = (m.health - amount).max(0.0);
    if let Some(pid) = src.player() {
        m.recently_hit = 100;
        m.attacking_player = Some(pid);
        if let Src::Player { looting, .. } = src {
            m.looting = looting;
        }
    }
    if let Some(a) = src.attacker() {
        m.last_attacker = Some(a);
        m.revenge_tick = e.ticks;
    }
    let chunk = e.chunk();
    if full {
        if m.health > 0.0 {
            level.broadcast(chunk, None, S2C::EntityEvent { id: e.id, event: EntityEvent::Hurt });
        }
        if let Some(a) = src.attacker_pos() {
            e.vel = knockback(e.vel, e.on_ground, 0.4, a.x - e.pos.x, a.z - e.pos.z);
            level.broadcast(chunk, None, S2C::EntityVelocity { id: e.id, vel: e.vel });
        }
    }
    if m.health <= 0.0 {
        die(level, e, m);
    } else if full {
        let s = match m.kind {
            MobKind::Pig => "entity.pig.hurt",
            MobKind::Cow => "entity.cow.hurt",
            MobKind::Sheep => "entity.sheep.hurt",
            MobKind::Chicken => "entity.chicken.hurt",
            MobKind::Zombie => "entity.zombie.hurt",
            MobKind::Skeleton => "entity.skeleton.hurt",
            MobKind::Creeper => "entity.creeper.hurt",
            MobKind::Spider => "entity.spider.hurt",
            MobKind::Enderman => "entity.enderman.hurt",
        };
        play(level, e, m, s);
    }
    // Enderman : téléportation après des dégâts sans attaquant vivant (eau) 9 fois sur 10.
    if m.kind == MobKind::Enderman && m.health > 0.0 && src.attacker().is_none() && level.rng.next_int(10) != 0 {
        crate::ai::teleport_randomly(level, e, m);
    }
    true
}

/// `LivingEntity.onDeath` : son, butin (immédiat), début de l'animation de mort.
fn die(level: &mut Level, e: &mut Entity, m: &mut Mob) {
    m.death_time = 1;
    m.health = 0.0;
    m.target = None;
    m.brain.nav.stop();
    level.broadcast(e.chunk(), None, S2C::EntityEvent { id: e.id, event: EntityEvent::Death });
    let s = match m.kind {
        MobKind::Pig => "entity.pig.death",
        MobKind::Cow => "entity.cow.death",
        MobKind::Sheep => "entity.sheep.death",
        MobKind::Chicken => "entity.chicken.death",
        MobKind::Zombie => "entity.zombie.death",
        MobKind::Skeleton => "entity.skeleton.death",
        MobKind::Creeper => "entity.creeper.death",
        MobKind::Spider => "entity.spider.death",
        MobKind::Enderman => "entity.enderman.death",
    };
    play(level, e, m, s);
    if !level.rules.do_entity_drops {
        return;
    }
    // `canDropLoot` : pas de butin pour les petits animaux.
    if m.kind.hostile() || !m.is_baby() {
        let by_player = m.recently_hit > 0;
        let items = mob_loot(level, m, by_player);
        for it in items {
            drop_item(level, e.pos, it);
        }
    }
    if let Some(b) = m.carried.take() {
        let item = registry().block_to_item(registry().block_id_of(b));
        if item != 0 {
            drop_item(level, e.pos, ItemStack::new(item, 1));
        }
    }
}

/// `Entity.entityDropItem(stack, 0)`.
pub fn drop_item(level: &mut Level, pos: DVec3, stack: ItemStack) {
    if stack.is_empty() {
        return;
    }
    let vel = DVec3::new(level.rng.next_f64() * 0.2 - 0.1, 0.2, level.rng.next_f64() * 0.2 - 0.1);
    level.entities.spawn_item(pos, vel, stack, 10);
}

/// Tables de butin vanilla 1.16.5 (`loot_tables/entities/*.json`) avec Looting.
pub fn mob_loot(level: &mut Level, m: &Mob, killed_by_player: bool) -> Vec<ItemStack> {
    let looting = if killed_by_player { m.looting as i32 } else { 0 };
    let on_fire = m.fire_ticks > 0;
    let rng = &mut level.rng;
    let mut out = Vec::new();
    // `SetCount(uniform min..max)` + `LootingEnchantBonus(0..1)`.
    let roll = |out: &mut Vec<ItemStack>, name: &str, min: i32, max: i32, rng: &mut crate::rng::Rng| {
        let mut n = min + rng.next_int(max - min + 1);
        if looting > 0 {
            n += (rng.next_f32() * looting as f32).round() as i32;
        }
        if n > 0 {
            out.push(ItemStack::of(name, n.min(64) as u8));
        }
    };
    let cooked = |raw: &'static str, cooked: &'static str| if on_fire { cooked } else { raw };
    match m.kind {
        MobKind::Pig => roll(&mut out, cooked("porkchop", "cooked_porkchop"), 1, 3, rng),
        MobKind::Cow => {
            roll(&mut out, "leather", 0, 2, rng);
            roll(&mut out, cooked("beef", "cooked_beef"), 1, 3, rng);
        }
        MobKind::Sheep => {
            if !m.sheared {
                out.push(ItemStack::of(&format!("{}_wool", DYE_COLORS[(m.color & 15) as usize]), 1));
            }
            roll(&mut out, cooked("mutton", "cooked_mutton"), 1, 2, rng);
        }
        MobKind::Chicken => {
            roll(&mut out, "feather", 0, 2, rng);
            roll(&mut out, cooked("chicken", "cooked_chicken"), 1, 1, rng);
        }
        MobKind::Zombie => {
            roll(&mut out, "rotten_flesh", 0, 2, rng);
            // `RandomChanceWithLooting(0.025, 0.01)` + tué par un joueur.
            if killed_by_player && rng.next_f32() < 0.025 + looting as f32 * 0.01 {
                let n = match rng.next_int(3) {
                    0 => "iron_ingot",
                    1 => "carrot",
                    _ => cooked("potato", "baked_potato"),
                };
                out.push(ItemStack::of(n, 1));
            }
        }
        MobKind::Skeleton => {
            roll(&mut out, "arrow", 0, 2, rng);
            roll(&mut out, "bone", 0, 2, rng);
        }
        MobKind::Creeper => roll(&mut out, "gunpowder", 0, 2, rng),
        MobKind::Spider => {
            roll(&mut out, "string", 0, 2, rng);
            if killed_by_player {
                roll(&mut out, "spider_eye", -1, 1, rng);
            }
        }
        MobKind::Enderman => roll(&mut out, "ender_pearl", 0, 1, rng),
    }
    out.retain(|s| !s.is_empty());
    out
}

/// XP à la mort (`getExperiencePoints`) : 5 pour les monstres (12 bébé zombie), 1-3 animaux.
pub fn xp_value(level: &mut Level, m: &Mob) -> u32 {
    if m.kind.hostile() {
        if m.kind == MobKind::Zombie && m.is_baby() {
            12
        } else {
            5
        }
    } else if m.is_baby() {
        0
    } else {
        1 + level.rng.next_int(3) as u32
    }
}

// ------------------------------------------------------------------ interaction joueur

/// `C2S::InteractEntity` : cisailles sur un mouton (`SheepEntity.func_230263_a_`). Renvoie vrai si consommé.
pub fn interact(level: &mut Level, p: &mut PlayerState, id: EntityId) -> bool {
    if p.dead || p.mode == GameMode::Spectator {
        return false;
    }
    let Some(mut e) = level.entities.map.remove(&id) else { return false };
    let mut done = false;
    if e.pos.distance_squared(p.eye()) <= 36.0 {
        if let EntityData::Mob(m) = &mut e.data {
            let held = p.inv.held().clone();
            if m.kind == MobKind::Sheep && held.name() == "shears" && !m.sheared && !m.is_baby() && !m.is_dead() {
                m.sheared = true;
                level.play_sound(e.pos, "entity.sheep.shear", SoundCategory::Players, 1.0, 1.0, None);
                let n = 1 + level.rng.next_int(3);
                let wool = format!("{}_wool", DYE_COLORS[(m.color & 15) as usize]);
                for _ in 0..n {
                    let pos = e.pos + DVec3::new(0.0, 1.0, 0.0);
                    let r = &mut level.rng;
                    let vel = DVec3::new((r.next_f64() - r.next_f64()) * 0.1, r.next_f64() * 0.05, (r.next_f64() - r.next_f64()) * 0.1);
                    level.entities.spawn_item(pos, vel, ItemStack::of(&wool, 1), 10);
                }
                if p.mode != GameMode::Creative {
                    let h = p.inv.held_mut();
                    h.damage = h.damage.saturating_add(1);
                    if h.damage >= h.max_damage() {
                        *h = ItemStack::EMPTY;
                        level.play_sound(p.body.pos, "entity.item.break", SoundCategory::Players, 0.8, 0.8, None);
                    }
                    p.send_inventory();
                }
                done = true;
            }
        }
    }
    level.entities.map.insert(id, e);
    done
}

// ------------------------------------------------------------------ environnement

fn chunk_column_loaded(level: &Level, pos: DVec3) -> bool {
    level.chunks.contains_key(&voxel_core::ChunkPos::from_world(pos))
}

/// Hauteur de fluide au-dessus des pieds dans la boîte (`func_233571_b_`), 0 si aucun.
pub fn fluid_depth(level: &Level, bb: &Aabb, kind: FluidKind) -> (f64, DVec3) {
    let bb = bb.inflate(-0.001, -0.001, -0.001);
    let mut h: f64 = 0.0;
    let mut flow = DVec3::ZERO;
    let mut n = 0;
    for x in bb.min.x.floor() as i32..bb.max.x.ceil() as i32 {
        for y in bb.min.y.floor() as i32..bb.max.y.ceil() as i32 {
            for z in bb.min.z.floor() as i32..bb.max.z.ceil() as i32 {
                let p = BlockPos::new(x, y, z);
                if let Some(f) = fluid_at(level, p) {
                    if f.kind != kind {
                        continue;
                    }
                    let top = y as f64 + fluid_height(level, p, &f) as f64;
                    if top >= bb.min.y {
                        h = h.max(top - bb.min.y);
                        let fl = fluid_flow(level, p, &f);
                        if fl.length_squared() > 0.0 {
                            flow += fl;
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    if n > 0 {
        flow /= n as f64;
    }
    (h, flow)
}

/// Bloc exposé à la pluie (`isRainingAt`).
pub fn raining_at(level: &Level, pos: BlockPos) -> bool {
    if !level.raining || !level.dimension.has_skylight() {
        return false;
    }
    let Some(c) = level.chunks.get(&pos.chunk()) else { return false };
    let (lx, _, lz) = pos.local();
    if pos.y < c.height(lx, lz) {
        return false;
    }
    let b = c.biome(lx, pos.y.clamp(0, 255), lz);
    registry().biome(b).map(|d| d.precipitation == "rain" && d.temperature >= 0.15).unwrap_or(false)
}

/// Ciel visible (lumière du ciel = 15).
pub fn can_see_sky(level: &Level, pos: BlockPos) -> bool {
    if pos.y > 255 {
        return true;
    }
    let Some(c) = level.chunks.get(&pos.chunk()) else { return false };
    let (x, y, z) = pos.local();
    level.dimension.has_skylight() && y >= 0 && c.sky_light(x, y, z) >= 15
}

/// `World.getBrightness` (table d'éclairage de l'Overworld, ambiance 0).
pub fn brightness(level: &Level, pos: BlockPos) -> f32 {
    let dark = crate::blocks::sky_darken(level.day_time, level.raining);
    let l = level.light_at(pos, dark) as f32 / 15.0;
    l / (3.0 * (1.0 - l) + 1.0)
}

/// `World.isDaytime` : assombrissement < 4.
pub fn is_daytime(level: &Level) -> bool {
    level.dimension.has_skylight() && crate::blocks::sky_darken(level.day_time, level.raining) < 4
}

fn set_fire(m: &mut Mob, seconds: i32) {
    m.fire_ticks = m.fire_ticks.max(seconds * 20);
}

/// Tick d'un mob (entité sortie de la carte ; `others` = autres entités).
pub fn tick_mob(level: &mut Level, e: &mut Entity, others: &mut FxHashMap<EntityId, Entity>) {
    let EntityData::Mob(mut m) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else { return };
    tick_inner(level, e, &mut m, others);
    e.data = EntityData::Mob(m);
}

fn tick_inner(level: &mut Level, e: &mut Entity, m: &mut Mob, others: &mut FxHashMap<EntityId, Entity>) {
    m.hurt_time = m.hurt_time.saturating_sub(1);
    m.hurt_resistant = m.hurt_resistant.saturating_sub(1);
    if m.death_time > 0 {
        // `onDeathUpdate` : 20 ticks puis retrait et XP.
        m.death_time += 1;
        m.move_forward = 0.0;
        m.move_strafe = 0.0;
        m.jumping = false;
        travel(level, e, m);
        if m.death_time >= 20 {
            e.removed = true;
            if m.recently_hit > 0 && level.rules.do_entity_drops {
                let xp = xp_value(level, m);
                if xp > 0 {
                    level.entities.spawn_xp(e.pos, xp);
                }
            }
            level.broadcast(
                e.chunk(),
                None,
                S2C::Particles {
                    kind: ParticleKind::Poof,
                    pos: e.pos + DVec3::new(0.0, 0.5, 0.0),
                    spread: glam::Vec3::splat(0.3),
                    speed: 0.02,
                    count: 20,
                },
            );
        }
        sync_meta(level, e, m);
        return;
    }
    m.recently_hit = m.recently_hit.saturating_sub(1);
    if m.last_attacker.is_some() && e.ticks.saturating_sub(m.revenge_tick) > 100 {
        m.last_attacker = None;
    }
    if m.age < 0 {
        m.age += 1;
    } else if m.age > 0 {
        m.age -= 1;
    }
    crate::spawn::check_despawn(level, e, m);
    if e.removed {
        return;
    }
    base_tick(level, e, m);
    if m.is_dead() || e.removed {
        sync_meta(level, e, m);
        return;
    }
    // Comportements propres (`livingTick`).
    match m.kind {
        MobKind::Chicken if !m.is_baby() => {
            m.egg_timer -= 1;
            if m.egg_timer <= 0 {
                let p = (level.rng.next_f32() - level.rng.next_f32()) * 0.2 + 1.0;
                level.play_sound(e.pos, "entity.chicken.egg", SoundCategory::Neutral, 1.0, p, None);
                drop_item(level, e.pos, ItemStack::of("egg", 1));
                m.egg_timer = level.rng.next_int(6000) + 6000;
            }
        }
        // `isInDaylight` → `setFire(8)`.
        MobKind::Zombie | MobKind::Skeleton if is_daytime(level) => {
            let bp = BlockPos::new(e.pos.x.floor() as i32, (e.pos.y + m.eye_height()).floor() as i32, e.pos.z.floor() as i32);
            let f = brightness(level, bp);
            if f > 0.5 && level.rng.next_f32() * 30.0 < (f - 0.4) * 2.0 && can_see_sky(level, bp) {
                set_fire(m, 8);
            }
        }
        _ => {}
    }
    if m.kind.hostile() {
        // `MonsterEntity.idle` : le jour vieillit plus vite.
        let bp = BlockPos::from_vec(e.pos + DVec3::new(0.0, m.eye_height(), 0.0));
        if brightness(level, bp) > 0.5 {
            m.idle_time += 2;
        }
    }
    // IA (`updateEntityActionState`).
    m.jump_ticks = m.jump_ticks.saturating_sub(1);
    m.idle_time += 1;
    crate::ai::tick_brain(level, e, m, others);
    if e.removed {
        return;
    }
    if m.kind == MobKind::Creeper {
        tick_creeper(level, e, m, others);
        if e.removed {
            return;
        }
    }
    // Saut (`livingTick`).
    let bb = m.aabb(e.pos);
    let (wh, _) = fluid_depth(level, &bb, FluidKind::Water);
    let (lh, _) = fluid_depth(level, &bb, FluidKind::Lava);
    let fluid_jump = if m.eye_height() < 0.4 { 0.0 } else { 0.4 };
    if m.jumping {
        let in_water = wh > 0.0;
        // `handleFluidJump` (lave ou eau) sinon saut au sol.
        if (lh > 0.0 && (!e.on_ground || lh > fluid_jump)) || (in_water && !(e.on_ground && wh <= fluid_jump)) {
            e.vel.y += 0.04;
        } else if (e.on_ground || (in_water && wh <= fluid_jump)) && m.jump_ticks == 0 {
            e.vel.y = crate::physics::JUMP_POWER * jump_factor(level, e);
            m.jump_ticks = 10;
        }
    } else {
        m.jump_ticks = 0;
    }
    m.move_forward *= 0.98;
    m.move_strafe *= 0.98;
    travel(level, e, m);
    push_others(e, m, others);
    // Son d'ambiance (`MobEntity.baseTick`).
    if level.rng.next_int(1000) < m.ambient_timer {
        m.ambient_timer = -m.kind.talk_interval();
        if let Some(s) = m.kind.ambient_sound(m) {
            play(level, e, m, s);
        }
    } else {
        m.ambient_timer += 1;
    }
    sync_meta(level, e, m);
}

fn jump_factor(level: &Level, e: &Entity) -> f64 {
    let a = crate::block_info::info(level.get(BlockPos::from_vec(e.pos))).jump_factor;
    let b = crate::block_info::info(level.get(BlockPos::from_vec(e.pos - DVec3::new(0.0, 0.5000001, 0.0)))).jump_factor;
    (if a as f64 == 1.0 { b } else { a }) as f64
}

fn sync_meta(level: &mut Level, e: &Entity, m: &mut Mob) {
    let meta = m.meta();
    if m.sent_meta.as_ref() != Some(&meta) {
        if m.sent_meta.is_some() {
            level.broadcast(e.chunk(), None, S2C::EntityMeta { id: e.id, meta: meta.clone() });
        }
        m.sent_meta = Some(meta);
    }
}

/// `Entity.baseTick` + `LivingEntity.baseTick` : vide, lave, feu, noyade, pluie (enderman).
fn base_tick(level: &mut Level, e: &mut Entity, m: &mut Mob) {
    if e.pos.y < -64.0 {
        hurt(level, e, m, 4.0, Src::Void);
        if e.pos.y < -128.0 {
            e.removed = true;
        }
        return;
    }
    let bb = m.aabb(e.pos);
    let (lava, _) = fluid_depth(level, &bb, FluidKind::Lava);
    let (water, _) = fluid_depth(level, &bb, FluidKind::Water);
    let mut in_fire = false;
    let mut cactus = false;
    let ib = bb.inflate(-0.001, -0.001, -0.001);
    for x in ib.min.x.floor() as i32..=ib.max.x.floor() as i32 {
        for y in ib.min.y.floor() as i32..=ib.max.y.floor() as i32 {
            for z in ib.min.z.floor() as i32..=ib.max.z.floor() as i32 {
                if crate::block_info::info(level.get(BlockPos::new(x, y, z))).kind == crate::block_info::Kind::Fire {
                    in_fire = true;
                }
            }
        }
    }
    let cb = bb.inflate(0.01, 0.0, 0.01);
    for x in cb.min.x.floor() as i32..=cb.max.x.floor() as i32 {
        for y in cb.min.y.floor() as i32..=cb.max.y.floor() as i32 {
            for z in cb.min.z.floor() as i32..=cb.max.z.floor() as i32 {
                if crate::block_info::info(level.get(BlockPos::new(x, y, z))).kind == crate::block_info::Kind::Cactus {
                    cactus = true;
                }
            }
        }
    }
    let wet_rain =
        raining_at(level, BlockPos::from_vec(e.pos)) || raining_at(level, BlockPos::from_vec(e.pos + DVec3::new(0.0, bb.size().y, 0.0)));
    let wet = water > 0.0 || wet_rain;
    if lava > 0.0 {
        // `setOnFireFromLava`.
        set_fire(m, 15);
        hurt(level, e, m, 4.0, Src::Lava);
        e.fall_distance *= 0.5;
    } else if in_fire {
        if m.fire_ticks <= 0 {
            set_fire(m, 8);
        } else {
            m.fire_ticks += 1;
        }
        hurt(level, e, m, 1.0, Src::InFire);
    }
    if cactus {
        hurt(level, e, m, 1.0, Src::Cactus);
    }
    if wet && m.fire_ticks > 0 {
        m.fire_ticks = 0;
        level.play_sound(e.pos, "entity.generic.extinguish_fire", m.kind.sound_category(), 0.7, 1.6, None);
    }
    if m.fire_ticks > 0 {
        if m.fire_ticks % 20 == 0 && lava <= 0.0 {
            hurt(level, e, m, 1.0, Src::OnFire);
        }
        m.fire_ticks -= 1;
    } else if m.fire_ticks == 0 {
        m.fire_ticks = -1;
    }
    // Noyade (les morts-vivants respirent sous l'eau).
    let eye = e.pos + DVec3::new(0.0, m.eye_height(), 0.0);
    let eb = BlockPos::from_vec(eye);
    let eyes_in_water = fluid_at(level, eb)
        .map(|f| f.kind == FluidKind::Water && eye.y < eb.y as f64 + fluid_height(level, eb, &f) as f64)
        .unwrap_or(false);
    if eyes_in_water && !m.kind.undead() {
        m.air -= 1;
        if m.air <= -20 {
            m.air = 0;
            level.broadcast(
                e.chunk(),
                None,
                S2C::Particles { kind: ParticleKind::Bubble, pos: eye, spread: glam::Vec3::splat(0.3), speed: 0.0, count: 8 },
            );
            hurt(level, e, m, 2.0, Src::Drown);
        }
    } else if m.air < 300 {
        m.air = (m.air + 4).min(300);
    }
    // Enderman : sensible à l'eau (`isWaterSensitive`).
    if m.kind == MobKind::Enderman && wet && m.health > 0.0 {
        hurt(level, e, m, 1.0, Src::Drown);
    }
}

/// `CreeperEntity.tick` : gonflement et explosion.
fn tick_creeper(level: &mut Level, e: &mut Entity, m: &mut Mob, others: &mut FxHashMap<EntityId, Entity>) {
    if m.swell_dir > 0 && m.swell == 0 {
        level.play_sound(e.pos, "entity.creeper.primed", SoundCategory::Hostile, 1.0, 0.5, None);
    }
    m.swell = (m.swell + m.swell_dir).max(0);
    if m.swell >= 30 {
        m.swell = 30;
        let mode_destroy = level.rules.mob_griefing;
        let pos = e.pos;
        e.removed = true;
        m.health = 0.0;
        let mode = if mode_destroy { crate::explosion::Mode::Destroy } else { crate::explosion::Mode::None };
        crate::explosion::explode(level, others, Some(e.id), pos, 3.0, mode);
    }
}

/// `LivingEntity.travel` (eau, lave, sol) + chute + sons de pas.
fn travel(level: &mut Level, e: &mut Entity, m: &mut Mob) {
    let bb = m.aabb(e.pos);
    let (wh, flow) = fluid_depth(level, &bb, FluidKind::Water);
    let (lh, _) = fluid_depth(level, &bb, FluidKind::Lava);
    let input = DVec3::new(m.move_strafe as f64, 0.0, m.move_forward as f64);
    let falling = e.vel.y <= 0.0;
    let climbing = m.kind == MobKind::Spider && m.horizontal_collision;
    if wh > 0.0 {
        // Courant (`handleFluidAcceleration` 0.014).
        if flow.length_squared() > 0.0 {
            e.vel += flow.normalize() * 0.014;
        }
        let y0 = e.pos.y;
        move_relative(e, 0.02, input);
        let o = do_move(level, e, m);
        let mut v = e.vel;
        if o.horizontal_collision && climbing {
            v.y = 0.2;
        }
        v = DVec3::new(v.x * 0.8, v.y * 0.8, v.z * 0.8);
        v.y = fluid_gravity(v.y, falling);
        if o.horizontal_collision && offset_free(level, m, e.pos, DVec3::new(v.x, v.y + 0.6 - e.pos.y + y0, v.z)) {
            v.y = 0.3;
        }
        e.vel = v;
        e.fall_distance = 0.0;
    } else if lh > 0.0 {
        let y0 = e.pos.y;
        move_relative(e, 0.02, input);
        let o = do_move(level, e, m);
        if lh <= 0.4 {
            e.vel *= DVec3::new(0.5, 0.8, 0.5);
            e.vel.y = fluid_gravity(e.vel.y, falling);
        } else {
            e.vel *= 0.5;
        }
        e.vel.y -= 0.02;
        if o.horizontal_collision && offset_free(level, m, e.pos, DVec3::new(e.vel.x, e.vel.y + 0.6 - e.pos.y + y0, e.vel.z)) {
            e.vel.y = 0.3;
        }
    } else {
        let below = BlockPos::from_vec(e.pos - DVec3::new(0.0, 0.5000001, 0.0));
        let slip = crate::block_info::info(level.get(below)).slipperiness as f64;
        let f4 = if e.on_ground { slip * 0.91 } else { 0.91 };
        let factor = if e.on_ground { m.speed() * m.brain.mv.speed_mul * (0.21600002 / (slip * slip * slip)) } else { 0.02 };
        move_relative(e, factor, input);
        if climbing {
            // `handleOnClimbable` : chute limitée à 0.15.
            e.vel.x = e.vel.x.clamp(-0.15, 0.15);
            e.vel.z = e.vel.z.clamp(-0.15, 0.15);
            e.vel.y = e.vel.y.max(-0.15);
            e.fall_distance = 0.0;
        }
        let o = do_move(level, e, m);
        let mut v = e.vel;
        if (o.horizontal_collision || m.jumping) && climbing {
            v.y = 0.2;
        }
        v.y -= crate::physics::GRAVITY;
        // Poule : chute ralentie.
        if m.kind == MobKind::Chicken && !e.on_ground && v.y < 0.0 {
            v.y *= 0.6;
        }
        e.vel = DVec3::new(v.x * f4, v.y * 0.98, v.z * f4);
    }
}

/// `func_233626_a_` : gravité dans un fluide.
fn fluid_gravity(y: f64, falling: bool) -> f64 {
    if falling && (y - 0.005).abs() >= 0.003 && (y - 0.08 / 16.0).abs() < 0.003 {
        -0.003
    } else {
        y - 0.08 / 16.0
    }
}

fn offset_free(level: &Level, m: &Mob, pos: DVec3, d: DVec3) -> bool {
    let bb = m.aabb(pos).offset(d);
    crate::physics::no_collision(level, &bb) && fluid_depth(level, &bb, FluidKind::Lava).0 <= 0.0 && {
        let (w, _) = fluid_depth(level, &bb, FluidKind::Water);
        w <= 0.0
    }
}

/// `Entity.moveRelative`.
fn move_relative(e: &mut Entity, factor: f64, input: DVec3) {
    let d = input.length_squared();
    if d < 1.0e-7 {
        return;
    }
    let v = if d > 1.0 { input.normalize() } else { input } * factor;
    let (s, c) = (e.yaw.to_radians().sin() as f64, e.yaw.to_radians().cos() as f64);
    e.vel += DVec3::new(v.x * c - v.z * s, v.y, v.z * c + v.x * s);
}

/// `Entity.move` : collisions, chute, sons de pas.
fn do_move(level: &mut Level, e: &mut Entity, m: &mut Mob) -> crate::physics::MoveOutcome {
    let o = move_aabb(level, &m.aabb(e.pos), e.vel, STEP_HEIGHT, e.on_ground);
    let was_on_ground = e.on_ground;
    e.pos += o.moved;
    e.on_ground = o.on_ground;
    m.horizontal_collision = o.horizontal_collision;
    if o.collided_x {
        e.vel.x = 0.0;
    }
    if o.collided_z {
        e.vel.z = 0.0;
    }
    if o.vertical_collision {
        e.vel.y = 0.0;
    }
    // `updateFallState` / `onLivingFall`.
    if e.on_ground {
        if e.fall_distance > 0.0 && m.kind != MobKind::Chicken {
            let mult = crate::physics::landing_multiplier(level, e.pos, false);
            let dmg = ((e.fall_distance - 3.0) * mult).ceil();
            if dmg > 0.0 {
                let s = if dmg > 4.0 { "entity.generic.big_fall" } else { "entity.generic.small_fall" };
                level.play_sound(e.pos, s, m.kind.sound_category(), 1.0, 1.0, None);
                hurt(level, e, m, dmg, Src::Fall);
            }
        }
        e.fall_distance = 0.0;
    } else if o.moved.y < 0.0 {
        e.fall_distance -= o.moved.y as f32;
    }
    // Pas (`playStepSound` tous les blocs parcourus × 0.6).
    if was_on_ground && e.on_ground {
        let h = (o.moved.x * o.moved.x + o.moved.z * o.moved.z).sqrt() as f32;
        m.walk_dist += h * 0.6;
        if m.walk_dist > m.next_step {
            m.next_step = m.walk_dist.floor() + 1.0;
            let below = BlockPos::from_vec(e.pos - DVec3::new(0.0, 0.2, 0.0));
            let st = level.get(below);
            if !registry().is_air(st) {
                match m.kind.step_sound() {
                    Some(s) => level.play_sound(e.pos, s, m.kind.sound_category(), 0.15, 1.0, None),
                    None => {
                        let g = crate::block_info::info(st).sound;
                        level.play_sound(e.pos, g.step, m.kind.sound_category(), g.volume * 0.15, g.pitch, None);
                    }
                }
            }
        }
    }
    o
}

/// `applyEntityCollision` entre mobs (poussée 0.05).
fn push_others(e: &mut Entity, m: &Mob, others: &mut FxHashMap<EntityId, Entity>) {
    let bb = m.aabb(e.pos);
    for o in others.values_mut() {
        if o.removed || !matches!(&o.data, EntityData::Mob(om) if !om.is_dead()) {
            continue;
        }
        if !o.aabb().intersects(&bb) {
            continue;
        }
        let mut dx = o.pos.x - e.pos.x;
        let mut dz = o.pos.z - e.pos.z;
        let mut d = dx.abs().max(dz.abs());
        if d >= 0.01 {
            d = d.sqrt();
            dx /= d;
            dz /= d;
            let f = (1.0 / d).min(1.0);
            dx *= f * 0.05;
            dz *= f * 0.05;
            e.vel.x -= dx;
            e.vel.z -= dz;
            o.vel.x += dx;
            o.vel.z += dz;
        }
    }
}

/// Le mob est-il dans un chunk chargé (sinon il reste figé).
pub fn loaded(level: &Level, e: &Entity) -> bool {
    chunk_column_loaded(level, e.pos)
}

/// Mob retiré du monde : rien à libérer.
pub fn on_mob_removed(_level: &mut Level, _e: &Entity, _m: &Mob) {}
