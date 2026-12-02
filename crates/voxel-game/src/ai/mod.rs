//! IA par objectifs (`GoalSelector` 1.16.5) : sélecteurs d'objectifs et de cibles avec drapeaux
//! d'exclusion MOVE/LOOK/JUMP/TARGET et priorités, contrôles de mouvement/regard/saut, objectifs
//! vanilla des mobs implémentés. La navigation est dans `nav`.
pub mod extra;
pub mod nav;
pub mod nether;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_nether;

use crate::entity::{Entity, EntityData};
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::mob::{brightness, can_see_sky, is_daytime, Mob, MobKind, PlayerEffect, PlayerInfo};
use crate::player::DamageCause;
use glam::DVec3;
use nav::{NavParams, Navigator, Node};
use rustc_hash::FxHashMap;
use voxel_core::{registry, BlockGetter, BlockPos, Difficulty};
use voxel_net::{EntityEvent, EntityId, ParticleKind, SoundCategory, S2C};

pub const MOVE: u8 = 1;
pub const LOOK: u8 = 2;
pub const JUMP: u8 = 4;
pub const TARGET: u8 = 8;

/// `MovementController`.
#[derive(Clone, Debug, Default)]
pub struct MoveControl {
    op: u8, // 0 attente, 1 déplacement, 2 saut, 3 pas de côté
    target: DVec3,
    speed: f64,
    /// Multiplicateur de vitesse courant (`getAIMoveSpeed` = attribut × multiplicateur).
    pub speed_mul: f64,
    strafe: (f32, f32),
}

impl MoveControl {
    pub fn set_move_to(&mut self, p: DVec3, speed: f64) {
        self.target = p;
        self.speed = speed;
        if self.op != 2 {
            self.op = 1;
        }
    }
    pub fn strafe(&mut self, forward: f32, side: f32) {
        self.op = 3;
        self.strafe = (forward, side);
        self.speed = 0.25;
    }
}

/// `LookController`.
#[derive(Clone, Debug, Default)]
pub struct LookControl {
    looking: bool,
    target: DVec3,
    yaw_speed: f32,
    pitch_speed: f32,
}

impl LookControl {
    pub fn set(&mut self, p: DVec3, yaw_speed: f32, pitch_speed: f32) {
        self.looking = true;
        self.target = p;
        self.yaw_speed = yaw_speed;
        self.pitch_speed = pitch_speed;
    }
}

#[derive(Clone, Debug)]
pub enum G {
    Swim,
    Panic {
        speed: f64,
    },
    Tempt {
        speed: f64,
        items: &'static [&'static str],
        delay: u32,
        player: Option<EntityId>,
    },
    Walk {
        speed: f64,
        prob: f32,
    },
    LookAt {
        range: f64,
        time: i32,
        at: Option<EntityId>,
    },
    LookRandom {
        dx: f64,
        dz: f64,
        time: i32,
    },
    EatGrass {
        timer: i32,
    },
    Melee {
        speed: f64,
        long_memory: bool,
        delay: i32,
        cooldown: i32,
        last_check: u64,
        last_target: DVec3,
    },
    Bow {
        see_time: i32,
        attack_time: i32,
        strafe_time: i32,
        cw: bool,
        back: bool,
    },
    Swell,
    Leap,
    RestrictSun,
    FleeSun,
    BreakDoor {
        door: Option<BlockPos>,
        time: i32,
        stage: i32,
    },
    Stare,
    TakeBlock,
    PlaceBlock,
    HurtBy {
        last_tick: u32,
        unseen: i32,
    },
    Nearest {
        found: Option<EntityId>,
        unseen: i32,
    },
    FindPlayer {
        pending: Option<EntityId>,
        aggro: i32,
        teleport_time: i32,
        unseen: i32,
    },
    /// Salve de boules de feu du blaze (`BlazeEntity.FireballAttackGoal`).
    BlazeAttack {
        see_time: i32,
    },
    /// Attaque à distance de la sorcière (`RangedAttackGoal(1.0, 60, 10)`).
    WitchAttack {
        see_time: i32,
    },
    /// Loup : attaque de la cible mob (`MeleeAttackGoal` sur `mob_target`).
    MobMelee {
        cooldown: i32,
        delay: i32,
    },
    /// Loup apprivoisé : suit son maître (`FollowOwnerGoal(1.0, 10, 2)`).
    FollowOwner {
        recalc: i32,
    },
    /// Loup assis (`SitGoal`).
    Sit,
}

#[derive(Clone, Debug)]
pub struct Goal {
    pub prio: u8,
    pub flags: u8,
    pub running: bool,
    pub g: G,
}

#[derive(Clone, Debug, Default)]
pub struct Brain {
    pub goals: Vec<Goal>,
    pub targets: Vec<Goal>,
    pub nav: Navigator,
    pub mv: MoveControl,
    pub look: LookControl,
    pub jump: bool,
    init: bool,
}

pub struct Ctx<'a> {
    pub level: &'a mut Level,
    pub e: &'a mut Entity,
    pub m: &'a mut Mob,
    pub others: &'a mut FxHashMap<EntityId, Entity>,
}

fn goal(prio: u8, flags: u8, g: G) -> Goal {
    Goal { prio, flags, running: false, g }
}

const PIG_FOOD: &[&str] = &["carrot", "potato", "beetroot", "carrot_on_a_stick"];
const WHEAT: &[&str] = &["wheat"];
const SEEDS: &[&str] = &["wheat_seeds", "melon_seeds", "pumpkin_seeds", "beetroot_seeds"];
const STRIDER_FOOD: &[&str] = &["warped_fungus", "warped_fungus_on_a_stick"];

/// Objectifs vanilla par type (`registerGoals`).
fn build(m: &Mob) -> (Vec<Goal>, Vec<Goal>) {
    use G::*;
    let melee = |speed, long_memory| Melee { speed, long_memory, delay: 0, cooldown: 0, last_check: 0, last_target: DVec3::ZERO };
    let look = |range| LookAt { range, time: 0, at: None };
    let lr = || LookRandom { dx: 0.0, dz: 0.0, time: 0 };
    let walk = |speed| Walk { speed, prob: 0.001 };
    let hurt_by = || HurtBy { last_tick: u32::MAX, unseen: 0 };
    let nearest = || Nearest { found: None, unseen: 0 };
    let animal = |panic: f64, tempt_p: u8, tempt: f64, items, walk_p: u8, extra: Option<Goal>| {
        let mut v = vec![
            goal(0, JUMP, Swim),
            goal(1, MOVE, Panic { speed: panic }),
            goal(tempt_p, MOVE | LOOK, Tempt { speed: tempt, items, delay: 0, player: None }),
            goal(walk_p, MOVE, walk(1.0)),
            goal(walk_p + 1, LOOK, look(6.0)),
            goal(walk_p + 2, MOVE | LOOK, lr()),
        ];
        v.extend(extra);
        v
    };
    match m.kind {
        MobKind::Pig => (animal(1.25, 4, 1.2, PIG_FOOD, 6, None), vec![]),
        MobKind::Cow => (animal(2.0, 3, 1.25, WHEAT, 5, None), vec![]),
        MobKind::Sheep => (animal(1.25, 3, 1.1, WHEAT, 6, Some(goal(5, MOVE | LOOK | JUMP, EatGrass { timer: 0 }))), vec![]),
        MobKind::Chicken => (animal(1.4, 3, 1.0, SEEDS, 5, None), vec![]),
        MobKind::Zombie | MobKind::Husk | MobKind::Drowned => (
            vec![
                goal(1, 0, BreakDoor { door: None, time: 0, stage: -1 }),
                goal(2, MOVE | LOOK, melee(1.0, false)),
                goal(7, MOVE, walk(1.0)),
                goal(8, LOOK, look(8.0)),
                goal(8, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Skeleton | MobKind::Stray => (
            vec![
                goal(2, 0, RestrictSun),
                goal(3, MOVE, FleeSun),
                goal(4, MOVE | LOOK, Bow { see_time: 0, attack_time: -1, strafe_time: -1, cw: false, back: false }),
                goal(5, MOVE, walk(1.0)),
                goal(6, LOOK, look(8.0)),
                goal(6, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Creeper => (
            vec![
                goal(1, JUMP, Swim),
                goal(2, MOVE, Swell),
                goal(4, MOVE | LOOK, melee(1.0, false)),
                goal(5, MOVE, walk(0.8)),
                goal(6, LOOK, look(8.0)),
                goal(6, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, nearest()), goal(2, TARGET, hurt_by())],
        ),
        MobKind::Spider | MobKind::CaveSpider => (
            vec![
                goal(1, JUMP, Swim),
                goal(3, JUMP | MOVE, Leap),
                goal(4, MOVE | LOOK, melee(1.0, true)),
                goal(5, MOVE, walk(0.8)),
                goal(6, LOOK, look(8.0)),
                goal(6, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Enderman => (
            vec![
                goal(0, JUMP, Swim),
                goal(1, JUMP | MOVE, Stare),
                goal(2, MOVE | LOOK, melee(1.0, false)),
                goal(7, MOVE, Walk { speed: 1.0, prob: 0.0 }),
                goal(8, LOOK, look(8.0)),
                goal(8, MOVE | LOOK, lr()),
                goal(10, 0, PlaceBlock),
                goal(11, 0, TakeBlock),
            ],
            vec![goal(1, TARGET, FindPlayer { pending: None, aggro: 0, teleport_time: 0, unseen: 0 }), goal(2, TARGET, hurt_by())],
        ),
        MobKind::Piglin => (
            vec![
                goal(0, JUMP, Swim),
                goal(2, MOVE | LOOK, melee(1.0, true)),
                goal(3, MOVE | LOOK, Bow { see_time: 0, attack_time: -1, strafe_time: -1, cw: false, back: false }),
                goal(7, MOVE, Walk { speed: 0.6, prob: 0.001 }),
                goal(8, LOOK, look(8.0)),
                goal(8, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::ZombifiedPiglin => (
            vec![goal(2, MOVE | LOOK, melee(1.0, false)), goal(7, MOVE, walk(1.0)), goal(8, LOOK, look(8.0)), goal(8, MOVE | LOOK, lr())],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Hoglin | MobKind::Zoglin => (
            vec![
                goal(2, MOVE | LOOK, melee(1.0, true)),
                goal(7, MOVE, Walk { speed: 0.4, prob: 0.001 }),
                goal(8, LOOK, look(8.0)),
                goal(8, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Strider => (
            vec![
                goal(1, MOVE, Panic { speed: 1.65 }),
                goal(3, MOVE | LOOK, Tempt { speed: 1.4, items: STRIDER_FOOD, delay: 0, player: None }),
                goal(5, MOVE, walk(1.0)),
                goal(6, LOOK, look(8.0)),
                goal(7, MOVE | LOOK, lr()),
            ],
            vec![],
        ),
        MobKind::Ghast | MobKind::Slime | MobKind::MagmaCube => (vec![], vec![goal(1, TARGET, nearest())]),
        MobKind::Blaze => (
            vec![
                goal(4, MOVE | LOOK, BlazeAttack { see_time: 0 }),
                goal(7, MOVE, Walk { speed: 1.0, prob: 0.0 }),
                goal(8, LOOK, look(8.0)),
                goal(8, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::WitherSkeleton => (
            vec![goal(4, MOVE | LOOK, melee(1.2, false)), goal(5, MOVE, walk(1.0)), goal(6, LOOK, look(8.0)), goal(6, MOVE | LOOK, lr())],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Witch => (
            vec![
                goal(1, JUMP, Swim),
                goal(2, MOVE | LOOK, WitchAttack { see_time: 0 }),
                goal(2, MOVE, walk(1.0)),
                goal(3, LOOK, look(8.0)),
                goal(3, MOVE | LOOK, lr()),
            ],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Silverfish => (
            vec![goal(1, JUMP, Swim), goal(4, MOVE | LOOK, melee(1.0, false)), goal(5, MOVE, walk(1.0))],
            vec![goal(1, TARGET, hurt_by()), goal(2, TARGET, nearest())],
        ),
        MobKind::Wolf => (
            vec![
                goal(1, JUMP, Swim),
                goal(2, JUMP | MOVE, Sit),
                goal(4, JUMP | MOVE, Leap),
                goal(5, MOVE | LOOK, melee(1.0, true)),
                goal(5, MOVE | LOOK, MobMelee { cooldown: 0, delay: 0 }),
                goal(6, MOVE | LOOK, FollowOwner { recalc: 0 }),
                goal(8, MOVE, walk(1.0)),
                goal(10, LOOK, look(8.0)),
                goal(10, MOVE | LOOK, lr()),
            ],
            vec![goal(3, TARGET, hurt_by())],
        ),
        MobKind::Bat | MobKind::Squid | MobKind::Fireball | MobKind::SmallFireball => (vec![], vec![]),
    }
}

// ------------------------------------------------------------------ outils

pub fn player(level: &Level, id: EntityId) -> Option<PlayerInfo> {
    level.players.iter().find(|p| p.id == id).cloned()
}

fn eye(c: &Ctx) -> DVec3 {
    c.e.pos + DVec3::new(0.0, c.m.eye_height(), 0.0)
}

/// `EntitySenses.canSee` : rayon de collision des yeux aux yeux.
pub fn can_see(level: &Level, from: DVec3, to: DVec3) -> bool {
    let d = to - from;
    let len = d.length();
    if len < 1e-6 {
        return true;
    }
    if len > 128.0 {
        return false;
    }
    // Fin exclue (`AxisAlignedBB.rayTrace` : t < 1).
    voxel_core::raycast::raycast_collision(level, from, d / len, len - 1.0e-4).is_none()
}

fn params(m: &Mob) -> NavParams {
    let (w, h) = m.size();
    // `getMaxFallHeight` : 3 sans cible, plus selon la santé avec cible.
    let max_fall =
        if m.target.is_none() { 3 } else { (m.health - m.max_health * 0.33) as i32 - 4 }.max(0) + if m.target.is_none() { 0 } else { 3 };
    NavParams {
        w: (w + 1.0).floor() as i32,
        h: (h + 1.0).floor() as i32,
        max_fall: max_fall.max(3),
        break_doors: m.can_break_doors,
        fire_blocked: !m.kind.hostile() && !m.kind.fire_immune(),
    }
}

fn anchor(m: &Mob, pos: DVec3) -> (i32, i32) {
    let w = params(m).w as f64;
    ((pos.x - w / 2.0 + 0.5).floor() as i32, (pos.z - w / 2.0 + 0.5).floor() as i32)
}

fn start_node(c: &Ctx) -> BlockPos {
    let p = params(c.m);
    let (x, z) = anchor(c.m, c.e.pos);
    let mut y = (c.e.pos.y + 1.0e-3).floor() as i32;
    if !c.e.on_ground {
        for _ in 0..24 {
            match nav::node_at(c.level, &p, x, y, z) {
                Node::Open if y > 0 => y -= 1,
                _ => break,
            }
        }
    }
    BlockPos::new(x, y, z)
}

/// `PathNavigator.tryMoveToXYZ`.
pub fn move_to(c: &mut Ctx, dest: DVec3, speed: f64) -> bool {
    let tb = BlockPos::from_vec(dest);
    if c.m.kind == MobKind::Strider {
        // Le strider marche sur la lave : déplacement direct (le pathfinding terrestre bloque la lave).
        c.m.brain.nav.stop();
        c.m.brain.nav.direct = Some(dest);
        c.m.brain.nav.speed = speed;
        return true;
    }
    if c.m.brain.nav.dest == Some(tb) && !c.m.brain.nav.is_done() {
        c.m.brain.nav.speed = speed;
        return true;
    }
    let p = params(c.m);
    let start = start_node(c);
    let range = c.m.kind.attrs().follow_range;
    let mut budget = c.level.mobs.nav_budget;
    let path = nav::find_path(c.level, &p, start, tb, range, &mut budget);
    c.level.mobs.nav_budget = budget;
    match path {
        Some(mut path) => {
            if c.m.brain.nav.avoid_sun && !can_see_sky(c.level, BlockPos::from_vec(c.e.pos + DVec3::new(0.0, 0.5, 0.0))) {
                // `removeSunnyPath`.
                if let Some(i) = path.iter().position(|n| can_see_sky(c.level, *n)) {
                    path.truncate(i);
                }
            }
            if path.is_empty() {
                return false;
            }
            c.m.brain.nav.set_path(path, tb, speed, c.e.pos);
            true
        }
        None => false,
    }
}

/// `tryMoveToEntityLiving` (araignée : déplacement direct sans chemin).
fn move_to_player(c: &mut Ctx, t: &PlayerInfo, speed: f64) -> bool {
    let spider = matches!(c.m.kind, MobKind::Spider | MobKind::CaveSpider);
    if move_to(c, t.pos, speed) {
        if spider {
            // `ClimberPathNavigator` : après le chemin, droit vers la cible (escalade des murs).
            c.m.brain.nav.direct = Some(t.pos);
        }
        return true;
    }
    if spider {
        c.m.brain.nav.stop();
        c.m.brain.nav.direct = Some(t.pos);
        c.m.brain.nav.speed = speed;
        return true;
    }
    false
}

fn look_at_player(c: &mut Ctx, t: &PlayerInfo, ys: f32, ps: f32) {
    c.m.brain.look.set(t.eye, ys, ps);
}

/// `MobEntity.faceEntity`.
fn face(c: &mut Ctx, p: DVec3, max_yaw: f32) {
    let d = p - c.e.pos;
    let yaw = (d.z.atan2(d.x).to_degrees() as f32) - 90.0;
    c.e.yaw = rotate_towards(c.e.yaw, yaw, max_yaw);
}

fn wrap(a: f32) -> f32 {
    let mut a = a % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    a
}

fn rotate_towards(from: f32, to: f32, max: f32) -> f32 {
    from + wrap(to - from).clamp(-max, max)
}

fn rng_f32(c: &mut Ctx) -> f32 {
    c.level.rng.next_f32()
}

fn rng_int(c: &mut Ctx, n: i32) -> i32 {
    c.level.rng.next_int(n)
}

/// `getBlockPathWeight`.
fn path_weight(level: &Level, m: &Mob, p: BlockPos) -> f32 {
    if m.kind == MobKind::Strider {
        // `StriderEntity.getBlockPathWeight` : la lave attire (10), le reste est neutre.
        let lava = |q: BlockPos| registry().block_of(level.get(q)).name == "lava";
        return if lava(p) || lava(p.down()) { 10.0 } else { 0.0 };
    }
    if m.kind.hostile() {
        0.5 - brightness(level, p)
    } else if registry().block_of(level.get(p.down())).name == "grass_block" {
        10.0
    } else {
        brightness(level, p) - 0.5
    }
}

/// `RandomPositionGenerator.findRandomTargetBlock` (10 essais, meilleur poids).
fn random_pos(c: &mut Ctx, xz: i32, y: i32, land_only: bool) -> Option<DVec3> {
    let mut best: Option<(f32, BlockPos)> = None;
    let p = params(c.m);
    for _ in 0..10 {
        let dx = rng_int(c, 2 * xz + 1) - xz;
        let dy = rng_int(c, 2 * y + 1) - y;
        let dz = rng_int(c, 2 * xz + 1) - xz;
        let bp = BlockPos::new(c.e.pos.x.floor() as i32 + dx, c.e.pos.y.floor() as i32 + dy, c.e.pos.z.floor() as i32 + dz);
        if !(0..=255).contains(&bp.y) || !c.level.is_loaded(bp) {
            continue;
        }
        let t = nav::node_at(c.level, &NavParams { w: 1, h: 1, ..p }, bp.x, bp.y, bp.z);
        let strider_ok = c.m.kind == MobKind::Strider
            && registry().is_air(c.level.get(bp))
            && registry().block_of(c.level.get(bp.down())).name == "lava";
        let ok = strider_ok
            || match t {
                Node::Walkable | Node::Open => true,
                Node::Water => !land_only,
                _ => false,
            };
        if ok {
            let w = path_weight(c.level, c.m, bp);
            if best.map(|b| w > b.0).unwrap_or(true) {
                best = Some((w, bp));
            }
        }
    }
    best.map(|(_, b)| DVec3::new(b.x as f64 + 0.5, b.y as f64, b.z as f64 + 0.5))
}

/// Joueur ciblable le plus proche dans la portée (`getClosestPlayer` + prédicats de cible).
fn nearest_player(c: &Ctx, range: f64, sight: bool, pred: &dyn Fn(&Ctx, &PlayerInfo) -> bool) -> Option<PlayerInfo> {
    let me = c.e.pos;
    let ey = eye(c);
    c.level
        .players
        .iter()
        .filter(|p| p.targetable())
        .filter(|p| {
            let r = if p.sneaking { range * 0.8 } else { range };
            (p.pos.y - me.y).abs() <= 4.0 + r && p.pos.distance_squared(me) <= r * r
        })
        .filter(|p| pred(c, p))
        .filter(|p| !sight || can_see(c.level, ey, p.eye))
        .min_by(|a, b| a.pos.distance_squared(me).total_cmp(&b.pos.distance_squared(me)))
        .cloned()
}

fn current_target(c: &Ctx) -> Option<PlayerInfo> {
    c.m.target.and_then(|id| player(c.level, id)).filter(|p| p.targetable())
}

/// `TargetGoal.shouldContinueExecuting`.
fn target_continue(c: &mut Ctx, unseen: &mut i32) -> bool {
    let Some(t) = current_target(c) else { return false };
    let r = c.m.kind.attrs().follow_range;
    if t.pos.distance_squared(c.e.pos) > r * r {
        return false;
    }
    if can_see(c.level, eye(c), t.eye) {
        *unseen = 0;
    } else {
        *unseen += 1;
        if *unseen > 60 {
            return false;
        }
    }
    true
}

/// Le joueur regarde-t-il l'enderman (`shouldAttackPlayer`) ?
pub fn stared_at(level: &Level, e: &Entity, m: &Mob, p: &PlayerInfo) -> bool {
    if registry().item(p.head).map(|d| d.name == "carved_pumpkin").unwrap_or(false) {
        return false;
    }
    let me_eye = e.pos + DVec3::new(0.0, m.eye_height(), 0.0);
    let v = me_eye - p.eye;
    let d = v.length();
    if d < 1e-6 {
        return false;
    }
    let dot = p.look.normalize_or_zero().dot(v / d);
    dot > 1.0 - 0.025 / d && can_see(level, p.eye, me_eye)
}

/// Difficulté régionale approchée sans temps d'habitation : 0 / 0.75 / 1.5 / 2.25.
fn regional(level: &Level) -> f32 {
    match level.difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => 0.75,
        Difficulty::Normal => 1.5,
        Difficulty::Hard => 2.25,
    }
}

/// `MobEntity.attackEntityAsMob` contre un joueur (+ effets propres : wither, poison, faim, projection).
fn attack_player(c: &mut Ctx, t: &PlayerInfo) {
    let chunk = c.e.chunk();
    c.level.broadcast(chunk, None, S2C::EntityEvent { id: c.e.id, event: EntityEvent::SwingMainHand });
    let mut dmg = c.m.attack_damage();
    let mut fire_ticks = 0;
    let f = regional(c.level);
    if matches!(c.m.kind, MobKind::Zombie | MobKind::Husk | MobKind::Drowned) && c.m.fire_ticks > 0 && rng_f32(c) < f * 0.3 {
        fire_ticks = 2 * (f as i32) * 20;
    }
    if matches!(c.m.kind, MobKind::Hoglin | MobKind::Zoglin) && !c.m.is_baby() {
        // `HoglinTasks.func_234403_a_` : dégâts f/2 + rand(f), puis projection vers le haut.
        let base = dmg as i32;
        dmg = dmg / 2.0 + rng_int(c, base.max(1)) as f32;
        let d = DVec3::new(t.pos.x - c.e.pos.x, 0.0, t.pos.z - c.e.pos.z).normalize_or_zero();
        let k = 1.0 * (rng_f32(c) as f64 * 0.5 + 0.2);
        let up = 1.0 * rng_f32(c) as f64 * 0.5;
        c.level.player_effects.push(PlayerEffect::Push { target: t.id, vel: DVec3::new(d.x * k, up, d.z * k) });
    }
    c.level.player_effects.push(PlayerEffect::Hurt {
        target: t.id,
        amount: dmg,
        cause: DamageCause::Mob,
        from: Some(c.e.pos),
        scaled: true,
        fire_ticks,
    });
    let effect = match c.m.kind {
        // `WitherSkeletonEntity.attackEntityAsMob` : wither 10 s.
        MobKind::WitherSkeleton => Some(("wither", 200)),
        // `CaveSpiderEntity` : poison 7 s (normal) / 15 s (difficile).
        MobKind::CaveSpider => match c.level.difficulty {
            Difficulty::Normal => Some(("poison", 140)),
            Difficulty::Hard => Some(("poison", 300)),
            _ => None,
        },
        // `HuskEntity` : faim 140 × ⌊difficulté régionale⌋ ticks.
        MobKind::Husk if c.m.main_hand.is_empty() && f as i32 > 0 => Some(("hunger", 140 * f as i32)),
        _ => None,
    };
    if let Some((name, duration)) = effect {
        c.level.player_effects.push(PlayerEffect::Effect { target: t.id, name, duration, amp: 0 });
    }
}

// ------------------------------------------------------------------ objectifs

impl Goal {
    fn can_use(&mut self, c: &mut Ctx) -> bool {
        match &mut self.g {
            G::Swim => swim_needed(c),
            G::Panic { .. } => c.m.last_attacker.is_some() || c.m.fire_ticks > 0,
            G::Tempt { items, delay, player: pl, .. } => {
                if *delay > 0 {
                    *delay -= 1;
                    return false;
                }
                let items: &[&str] = items;
                let me = c.e.pos;
                let found = c
                    .level
                    .players
                    .iter()
                    .filter(|p| !p.dead && p.mode != voxel_core::GameMode::Spectator && p.pos.distance_squared(me) <= 100.0)
                    .filter(|p| {
                        let r = registry();
                        [p.main_hand, p.off_hand].iter().any(|i| r.item(*i).map(|d| items.contains(&d.name.as_str())).unwrap_or(false))
                    })
                    .min_by(|a, b| a.pos.distance_squared(me).total_cmp(&b.pos.distance_squared(me)))
                    .map(|p| p.id);
                *pl = found;
                found.is_some()
            }
            G::Walk { prob, .. } => {
                if c.m.idle_time >= 100 || rng_int(c, 120) != 0 {
                    return false;
                }
                let prob = *prob;
                let in_water = crate::mob::fluid_depth(c.level, &c.m.aabb(c.e.pos), crate::physics::FluidKind::Water).0 > 0.0;
                let p = if in_water {
                    random_pos(c, 15, 7, true).or_else(|| random_pos(c, 10, 7, false))
                } else if rng_f32(c) >= prob {
                    random_pos(c, 10, 7, true)
                } else {
                    random_pos(c, 10, 7, false)
                };
                match p {
                    Some(p) => {
                        c.m.brain.mv.target = p;
                        true
                    }
                    None => false,
                }
            }
            G::LookAt { range, at, .. } => {
                if rng_f32(c) >= 0.02 {
                    return false;
                }
                let r = *range;
                *at = c.m.target.or_else(|| {
                    let me = c.e.pos;
                    c.level
                        .players
                        .iter()
                        .filter(|p| !p.dead && p.mode != voxel_core::GameMode::Spectator && p.pos.distance_squared(me) <= r * r)
                        .min_by(|a, b| a.pos.distance_squared(me).total_cmp(&b.pos.distance_squared(me)))
                        .map(|p| p.id)
                });
                at.is_some()
            }
            G::LookRandom { .. } => rng_f32(c) < 0.02,
            G::EatGrass { .. } => {
                if rng_int(c, if c.m.is_baby() { 50 } else { 1000 }) != 0 {
                    return false;
                }
                let bp = BlockPos::from_vec(c.e.pos);
                let r = registry();
                r.block_of(c.level.get(bp)).name == "grass" || r.block_of(c.level.get(bp.down())).name == "grass_block"
            }
            G::Melee { speed, last_check, .. } => {
                if c.level.time.saturating_sub(*last_check) < 20 || ranged(c.m) || c.m.sitting {
                    return false;
                }
                *last_check = c.level.time;
                let Some(t) = current_target(c) else { return false };
                let speed = *speed;
                if move_to_player(c, &t, speed) {
                    return true;
                }
                reach_sq(c) >= c.e.pos.distance_squared(t.pos)
            }
            G::Bow { .. } => current_target(c).is_some() && ranged(c.m),
            G::Swell => c.m.swell_dir > 0 || current_target(c).map(|t| t.pos.distance_squared(c.e.pos) < 9.0).unwrap_or(false),
            G::Leap => {
                let Some(t) = current_target(c) else { return false };
                let d = c.e.pos.distance_squared(t.pos);
                (4.0..=16.0).contains(&d) && c.e.on_ground && rng_int(c, 5) == 0
            }
            G::RestrictSun => is_daytime(c.level),
            G::FleeSun => {
                if c.m.target.is_some() || !is_daytime(c.level) || c.m.fire_ticks <= 0 || !can_see_sky(c.level, BlockPos::from_vec(c.e.pos))
                {
                    return false;
                }
                // `findPossibleShelter`.
                for _ in 0..10 {
                    let bp = BlockPos::from_vec(c.e.pos);
                    let p = BlockPos::new(bp.x + rng_int(c, 20) - 10, bp.y + rng_int(c, 6) - 3, bp.z + rng_int(c, 20) - 10);
                    if c.level.is_loaded(p) && !can_see_sky(c.level, p) && path_weight(c.level, c.m, p) < 0.0 {
                        c.m.brain.mv.target = DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5);
                        return true;
                    }
                }
                false
            }
            G::BreakDoor { door, .. } => {
                if !c.m.can_break_doors
                    || c.level.difficulty != Difficulty::Hard
                    || !c.level.rules.mob_griefing
                    || !c.m.horizontal_collision
                {
                    return false;
                }
                *door = find_door(c);
                door.is_some()
            }
            G::Stare => {
                current_target(c).map(|t| t.pos.distance_squared(c.e.pos) <= 256.0 && stared_at(c.level, c.e, c.m, &t)).unwrap_or(false)
            }
            G::TakeBlock => c.m.carried.is_none() && c.level.rules.mob_griefing && rng_int(c, 20) == 0,
            G::PlaceBlock => c.m.carried.is_some() && c.level.rules.mob_griefing && rng_int(c, 2000) == 0,
            G::HurtBy { last_tick, .. } => {
                c.m.revenge_tick != *last_tick
                    && c.m.last_attacker != c.m.owner
                    && c.m.last_attacker.and_then(|id| player(c.level, id)).map(|p| p.targetable()).unwrap_or(false)
            }
            G::Nearest { found, .. } => {
                if rng_int(c, 10) != 0 {
                    return false;
                }
                let spider = matches!(c.m.kind, MobKind::Spider | MobKind::CaveSpider);
                if spider && brightness(c.level, BlockPos::from_vec(eye(c))) >= 0.5 {
                    return false;
                }
                let r = c.m.kind.attrs().follow_range;
                *found = nearest_player(c, r, true, &target_ok).map(|p| p.id);
                found.is_some()
            }
            G::FindPlayer { pending, .. } => {
                let r = c.m.kind.attrs().follow_range;
                *pending = nearest_player(c, r, false, &|c, p| stared_at(c.level, c.e, c.m, p)).map(|p| p.id);
                pending.is_some()
            }
            G::BlazeAttack { .. } | G::WitchAttack { .. } => current_target(c).is_some(),
            G::MobMelee { .. } => !c.m.sitting && extra::mob_target_pos(c).is_some(),
            G::FollowOwner { .. } => {
                let Some(o) = c.m.owner.and_then(|id| player(c.level, id)) else { return false };
                !c.m.sitting && o.mode != voxel_core::GameMode::Spectator && o.pos.distance_squared(c.e.pos) >= 100.0
            }
            G::Sit => c.m.owner.is_some() && c.m.sitting,
        }
    }

    fn can_continue(&mut self, c: &mut Ctx) -> bool {
        match &mut self.g {
            G::Panic { .. } | G::Walk { .. } | G::FleeSun => !c.m.brain.nav.is_done(),
            G::Tempt { .. } => self.can_use(c),
            G::LookAt { range, time, at } => {
                let Some(p) = at.and_then(|id| player(c.level, id)) else { return false };
                !p.dead && p.pos.distance_squared(c.e.pos) <= *range * *range && *time > 0
            }
            G::LookRandom { time, .. } => *time >= 0,
            G::EatGrass { timer } => *timer > 0,
            G::Melee { long_memory, .. } => {
                let Some(_t) = current_target(c) else { return false };
                if c.m.kind == MobKind::Spider && brightness(c.level, BlockPos::from_vec(eye(c))) >= 0.5 && rng_int(c, 100) == 0 {
                    c.m.target = None;
                    return false;
                }
                *long_memory || !c.m.brain.nav.is_done()
            }
            G::Bow { .. } => (current_target(c).is_some() || !c.m.brain.nav.is_done()) && ranged(c.m),
            G::MobMelee { .. } => !c.m.sitting && extra::mob_target_pos(c).is_some(),
            G::FollowOwner { .. } => {
                let Some(o) = c.m.owner.and_then(|id| player(c.level, id)) else { return false };
                !c.m.sitting && !c.m.brain.nav.is_done() && o.pos.distance_squared(c.e.pos) > 4.0
            }
            G::Swell => self.can_use(c),
            G::Leap => !c.e.on_ground,
            G::RestrictSun => is_daytime(c.level),
            G::BreakDoor { door, time, .. } => {
                let Some(d) = *door else { return false };
                *time <= 240
                    && is_closed_wooden_door(c.level, d)
                    && d.center().distance_squared(c.e.pos) < 4.0
                    && c.level.difficulty == Difficulty::Hard
            }
            G::HurtBy { unseen, .. } | G::Nearest { unseen, .. } => target_continue(c, unseen),
            G::FindPlayer { pending, unseen, .. } => {
                if let Some(p) = pending.and_then(|id| player(c.level, id)) {
                    if !stared_at(c.level, c.e, c.m, &p) || !p.targetable() {
                        return false;
                    }
                    face(c, p.pos, 10.0);
                    true
                } else {
                    target_continue(c, unseen)
                }
            }
            _ => self.can_use(c),
        }
    }

    fn start(&mut self, c: &mut Ctx) {
        match &mut self.g {
            G::Panic { speed } => {
                let speed = *speed;
                let t = if c.m.fire_ticks > 0 { find_water(c) } else { None }.or_else(|| random_pos(c, 5, 4, false));
                if let Some(t) = t {
                    move_to(c, t, speed);
                }
            }
            G::Walk { speed, .. } => {
                let (t, s) = (c.m.brain.mv.target, *speed);
                move_to(c, t, s);
            }
            G::FleeSun => {
                let t = c.m.brain.mv.target;
                move_to(c, t, 1.0);
            }
            G::LookAt { time, .. } => *time = 40 + rng_int(c, 40),
            G::LookRandom { dx, dz, time } => {
                let a = std::f64::consts::TAU * c.level.rng.next_f64();
                *dx = a.cos();
                *dz = a.sin();
                *time = 20 + c.level.rng.next_int(20);
            }
            G::EatGrass { timer } => {
                *timer = 40;
                c.level.broadcast(c.e.chunk(), None, S2C::EntityEvent { id: c.e.id, event: EntityEvent::Special(10) });
                c.m.brain.nav.stop();
            }
            G::Melee { delay, cooldown, .. } => {
                *delay = 0;
                *cooldown = 0;
                c.m.aggressive = true;
            }
            G::Bow { .. } => c.m.aggressive = true,
            G::BlazeAttack { .. } => c.m.attack_step = 0,
            G::Sit | G::FollowOwner { .. } => c.m.brain.nav.stop(),
            G::MobMelee { cooldown, delay } => {
                *cooldown = 0;
                *delay = 0;
                c.m.aggressive = true;
            }
            G::Swell | G::Stare => c.m.brain.nav.stop(),
            G::Leap => {
                if let Some(t) = current_target(c) {
                    let v = c.e.vel;
                    let mut d = DVec3::new(t.pos.x - c.e.pos.x, 0.0, t.pos.z - c.e.pos.z);
                    if d.length_squared() > 1.0e-7 {
                        d = d.normalize() * 0.4 + v * 0.2;
                    }
                    c.e.vel = DVec3::new(d.x, 0.4, d.z);
                }
            }
            G::RestrictSun => c.m.brain.nav.avoid_sun = true,
            G::BreakDoor { time, .. } => *time = 0,
            G::HurtBy { last_tick, unseen } => {
                *last_tick = c.m.revenge_tick;
                *unseen = 0;
                c.m.target = c.m.last_attacker;
                set_target_hook(c);
                // `setCallsForHelp` (zombie, piglin zombifié, blaze, loup) / `angerNearbyPiglins`, hoglins.
                use MobKind::*;
                if matches!(c.m.kind, Zombie | ZombifiedPiglin | Piglin | Hoglin | Blaze | Wolf) {
                    alert_others(c);
                }
            }
            G::Nearest { found, unseen } => {
                *unseen = 0;
                c.m.target = *found;
                set_target_hook(c);
            }
            G::FindPlayer { aggro, teleport_time, .. } => {
                *aggro = 5;
                *teleport_time = 0;
                c.level.play_sound(c.e.pos, "entity.enderman.stare", SoundCategory::Hostile, 2.5, 1.0, None);
            }
            _ => {}
        }
    }

    fn stop(&mut self, c: &mut Ctx) {
        match &mut self.g {
            G::Tempt { delay, player, .. } => {
                *player = None;
                *delay = 100;
                c.m.brain.nav.stop();
            }
            G::EatGrass { timer } => *timer = 0,
            G::Melee { .. } | G::MobMelee { .. } => {
                c.m.aggressive = false;
                c.m.brain.nav.stop();
                if current_target(c).is_none() {
                    c.m.target = None;
                }
            }
            G::BlazeAttack { see_time } => {
                c.m.attack_step = 0;
                *see_time = 0;
            }
            G::FollowOwner { .. } => c.m.brain.nav.stop(),
            G::Bow { see_time, attack_time, .. } => {
                c.m.aggressive = false;
                *see_time = 0;
                *attack_time = -1;
                c.m.bow_use = 0;
            }
            G::RestrictSun => c.m.brain.nav.avoid_sun = false,
            G::BreakDoor { door, stage, .. } => {
                if let Some(d) = door.take() {
                    c.level.broadcast(d.chunk(), None, S2C::BlockBreakProgress { breaker: c.e.id, pos: d, stage: 255 });
                }
                *stage = -1;
            }
            G::HurtBy { .. } | G::Nearest { .. } => {
                c.m.target = None;
                set_target_hook(c);
            }
            G::FindPlayer { pending, .. } => {
                *pending = None;
                c.m.target = None;
                set_target_hook(c);
            }
            _ => {}
        }
    }

    fn tick(&mut self, c: &mut Ctx) {
        match &mut self.g {
            G::Swim => {
                if rng_f32(c) < 0.8 {
                    c.m.brain.jump = true;
                }
            }
            G::Tempt { speed, player: pl, .. } => {
                let Some(p) = pl.and_then(|id| player(c.level, id)) else { return };
                c.m.brain.look.set(p.eye, 75.0 + 20.0, 40.0);
                if c.e.pos.distance_squared(p.pos) < 6.25 {
                    c.m.brain.nav.stop();
                } else {
                    let s = *speed;
                    move_to(c, p.pos, s);
                }
            }
            G::LookAt { time, at, .. } => {
                if let Some(p) = at.and_then(|id| player(c.level, id)) {
                    c.m.brain.look.set(p.eye, 10.0, 40.0);
                }
                *time -= 1;
            }
            G::LookRandom { dx, dz, time } => {
                *time -= 1;
                let t = eye(c) + DVec3::new(*dx, 0.0, *dz);
                c.m.brain.look.set(t, 10.0, 40.0);
            }
            G::EatGrass { timer } => {
                *timer = (*timer - 1).max(0);
                if *timer == 4 {
                    eat_grass(c);
                }
            }
            G::Melee { speed, long_memory, delay, cooldown, last_target, .. } => {
                let Some(t) = current_target(c) else { return };
                look_at_player(c, &t, 30.0, 30.0);
                let d0 = c.e.pos.distance_squared(t.pos);
                *delay = (*delay - 1).max(0);
                let sees = can_see(c.level, eye(c), t.eye);
                if (*long_memory || sees)
                    && *delay <= 0
                    && (*last_target == DVec3::ZERO || t.pos.distance_squared(*last_target) >= 1.0 || rng_f32(c) < 0.05)
                {
                    *last_target = t.pos;
                    *delay = 4 + rng_int(c, 7);
                    if d0 > 1024.0 {
                        *delay += 10;
                    } else if d0 > 256.0 {
                        *delay += 5;
                    }
                    let s = *speed;
                    if !move_to_player(c, &t, s) {
                        *delay += 15;
                    }
                }
                *cooldown = (*cooldown - 1).max(0);
                if d0 <= reach_sq(c) && *cooldown <= 0 {
                    *cooldown = 20;
                    attack_player(c, &t);
                }
            }
            G::Bow { see_time, attack_time, strafe_time, cw, back } => {
                let Some(t) = current_target(c) else { return };
                let d0 = c.e.pos.distance_squared(t.pos);
                let sees = can_see(c.level, eye(c), t.eye);
                if sees != (*see_time > 0) {
                    *see_time = 0;
                }
                if sees {
                    *see_time += 1;
                } else {
                    *see_time -= 1;
                }
                let max_d = 15.0 * 15.0;
                if d0 <= max_d && *see_time >= 20 {
                    c.m.brain.nav.stop();
                    *strafe_time += 1;
                } else {
                    move_to(c, t.pos, 1.0);
                    *strafe_time = -1;
                }
                if *strafe_time >= 20 {
                    if rng_f32(c) < 0.3 {
                        *cw = !*cw;
                    }
                    if rng_f32(c) < 0.3 {
                        *back = !*back;
                    }
                    *strafe_time = 0;
                }
                if *strafe_time > -1 {
                    if d0 > max_d * 0.75 {
                        *back = false;
                    } else if d0 < max_d * 0.25 {
                        *back = true;
                    }
                    c.m.brain.mv.strafe(if *back { -0.5 } else { 0.5 }, if *cw { 0.5 } else { -0.5 });
                    face(c, t.pos, 30.0);
                    look_at_player(c, &t, 30.0, 30.0);
                } else {
                    look_at_player(c, &t, 30.0, 30.0);
                }
                if c.m.bow_use > 0 {
                    if !sees && *see_time < -60 {
                        c.m.bow_use = 0;
                    } else if sees {
                        c.m.bow_use += 1;
                        // Arc : 20 ticks ; arbalète du piglin : temps de charge 25 ticks.
                        let charge = if c.m.kind == MobKind::Piglin { 25 } else { 20 };
                        if c.m.bow_use > charge {
                            c.m.bow_use = 0;
                            if c.m.kind == MobKind::Piglin {
                                nether::piglin_shoot(c.level, c.e, c.m, &t);
                            } else {
                                crate::projectile::skeleton_shoot(c.level, c.e, c.m, &t);
                            }
                            *attack_time = if c.level.difficulty == Difficulty::Hard { 20 } else { 40 };
                        }
                    }
                } else {
                    *attack_time -= 1;
                    if *attack_time <= 0 && *see_time >= -60 {
                        c.m.bow_use = 1;
                    }
                }
            }
            G::Swell => {
                let dir = match current_target(c) {
                    None => -1,
                    Some(t) if t.pos.distance_squared(c.e.pos) > 49.0 => -1,
                    Some(t) if !can_see(c.level, eye(c), t.eye) => -1,
                    Some(_) => 1,
                };
                c.m.swell_dir = dir;
            }
            G::BreakDoor { door, time, stage } => {
                let Some(d) = *door else { return };
                if rng_int(c, 20) == 0 {
                    c.level.play_sound(d.center(), "entity.zombie.attack_wooden_door", SoundCategory::Hostile, 2.0, 1.0, None);
                    c.level.broadcast(c.e.chunk(), None, S2C::EntityEvent { id: c.e.id, event: EntityEvent::SwingMainHand });
                }
                *time += 1;
                let i = (*time as f32 / 240.0 * 10.0) as i32;
                if i != *stage {
                    c.level.broadcast(d.chunk(), None, S2C::BlockBreakProgress { breaker: c.e.id, pos: d, stage: i.clamp(0, 9) as u8 });
                    *stage = i;
                }
                if *time == 240 {
                    c.level.play_sound(d.center(), "entity.zombie.break_wooden_door", SoundCategory::Hostile, 2.0, 1.0, None);
                    c.level.destroy_block(d, false, None);
                }
            }
            G::Stare => {
                if let Some(t) = current_target(c) {
                    look_at_player(c, &t, 10.0, 40.0);
                }
            }
            G::TakeBlock => take_block(c),
            G::PlaceBlock => place_block(c),
            G::BlazeAttack { see_time } => nether::blaze_attack_tick(c, see_time),
            G::WitchAttack { see_time } => extra::witch_attack_tick(c, see_time),
            G::MobMelee { cooldown, delay } => extra::mob_melee_tick(c, cooldown, delay),
            G::FollowOwner { recalc } => extra::follow_owner_tick(c, recalc),
            G::Sit => {
                c.m.brain.nav.stop();
                c.m.brain.jump = false;
            }
            G::FindPlayer { pending, aggro, teleport_time, .. } => {
                if let Some(pid) = *pending {
                    *aggro -= 1;
                    if *aggro <= 0 {
                        c.m.target = Some(pid);
                        *pending = None;
                        set_target_hook(c);
                    }
                } else if let Some(t) = current_target(c) {
                    if stared_at(c.level, c.e, c.m, &t) {
                        if t.pos.distance_squared(c.e.pos) < 16.0 {
                            teleport_randomly(c.level, c.e, c.m);
                        }
                        *teleport_time = 0;
                    } else if t.pos.distance_squared(c.e.pos) > 256.0 {
                        *teleport_time += 1;
                        if *teleport_time >= 30 && teleport_to_entity(c.level, c.e, c.m, t.pos) {
                            *teleport_time = 0;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Attaque à distance : squelettes à l'arc, piglin à l'arbalète.
fn ranged(m: &Mob) -> bool {
    match m.kind {
        MobKind::Skeleton | MobKind::Stray => true,
        MobKind::Piglin => m.main_hand.name() == "crossbow",
        _ => false,
    }
}

/// Prédicats de `NearestAttackableTargetGoal` propres au type.
fn target_ok(c: &Ctx, p: &PlayerInfo) -> bool {
    match c.m.kind {
        // Les piglins ignorent les porteurs d'or et n'attaquent pas en admirant un objet.
        MobKind::Piglin => !p.gold_armor && c.m.off_hand.is_empty() && !c.m.is_baby(),
        // Piglin zombifié : seulement le joueur contre lequel il est en colère.
        MobKind::ZombifiedPiglin => c.m.anger > 0 && c.m.anger_target == Some(p.id),
        // Ghast, slimes : |Δy| ≤ 4.
        MobKind::Ghast | MobKind::Slime | MobKind::MagmaCube => (p.pos.y - c.e.pos.y).abs() <= 4.0,
        _ => true,
    }
}

fn reach_sq(c: &Ctx) -> f64 {
    let (w, _) = c.m.size();
    if matches!(c.m.kind, MobKind::Spider | MobKind::CaveSpider) {
        4.0 + 0.6
    } else {
        w * 2.0 * w * 2.0 + 0.6
    }
}

fn swim_needed(c: &Ctx) -> bool {
    let bb = c.m.aabb(c.e.pos);
    let (w, _) = crate::mob::fluid_depth(c.level, &bb, crate::physics::FluidKind::Water);
    let (l, _) = crate::mob::fluid_depth(c.level, &bb, crate::physics::FluidKind::Lava);
    let jump_h = if c.m.eye_height() < 0.4 { 0.0 } else { 0.4 };
    w > jump_h || l > 0.0
}

/// `EndermanEntity.setAttackTarget` : cri et bonus de vitesse ; temps de changement de cible.
fn set_target_hook(c: &mut Ctx) {
    if c.m.kind == MobKind::Enderman {
        c.m.angry = c.m.target.is_some();
        c.m.last_stare = c.e.ticks;
    }
}

/// `HurtByTargetGoal.alertOthers` (zombies voisins sans cible).
fn alert_others(c: &mut Ctx) {
    let Some(t) = c.m.target else { return };
    let r = c.m.kind.attrs().follow_range;
    let me = c.e.pos;
    for o in c.others.values_mut() {
        if let EntityData::Mob(om) = &mut o.data {
            if om.kind == c.m.kind
                && om.target.is_none()
                && om.owner.is_none()
                && !om.is_dead()
                && (o.pos.x - me.x).abs() <= r
                && (o.pos.z - me.z).abs() <= r
                && (o.pos.y - me.y).abs() <= 10.0
            {
                om.target = Some(t);
                if om.kind == MobKind::ZombifiedPiglin {
                    om.anger_target = Some(t);
                    om.anger = 400 + c.level.rng.next_int(380);
                }
            }
        }
    }
}

fn find_water(c: &mut Ctx) -> Option<DVec3> {
    let bp = BlockPos::from_vec(c.e.pos);
    let mut best: Option<(i64, BlockPos)> = None;
    for dx in -5..=5 {
        for dy in -4..=4 {
            for dz in -5..=5 {
                let p = BlockPos::new(bp.x + dx, bp.y + dy, bp.z + dz);
                if crate::block_info::info(c.level.get(p)).kind == crate::block_info::Kind::Water {
                    let d = p.dist_sq(bp);
                    if best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, p));
                    }
                }
            }
        }
    }
    best.map(|(_, p)| DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5))
}

fn is_closed_wooden_door(level: &Level, p: BlockPos) -> bool {
    let s = level.get(p);
    matches!(crate::block_info::info(s).kind, crate::block_info::Kind::Door { iron: false }) && registry().prop(s, "open") != Some("true")
}

/// `InteractDoorGoal.shouldExecute` : porte sur les 2 prochains nœuds ou devant le mob.
fn find_door(c: &Ctx) -> Option<BlockPos> {
    let nav = &c.m.brain.nav;
    let end = (nav.idx + 2).min(nav.path.len());
    for n in &nav.path[nav.idx.min(end)..end] {
        for p in [*n, n.up()] {
            if p.center().distance_squared(c.e.pos) <= 2.25 + 1.0 && is_closed_wooden_door(c.level, p) {
                return Some(p);
            }
        }
    }
    let p = BlockPos::from_vec(c.e.pos).up();
    is_closed_wooden_door(c.level, p).then_some(p)
}

/// `EatGrassGoal.tick` à 4 ticks de la fin.
fn eat_grass(c: &mut Ctx) {
    let bp = BlockPos::from_vec(c.e.pos);
    let r = registry();
    let griefing = c.level.rules.mob_griefing;
    if r.block_of(c.level.get(bp)).name == "grass" {
        if griefing {
            c.level.destroy_block(bp, false, None);
        }
    } else if r.block_of(c.level.get(bp.down())).name == "grass_block" {
        if griefing {
            let s = c.level.get(bp.down());
            c.level.break_effects(bp.down(), s, None);
            c.level.set_block(bp.down(), r.default_state("dirt"), 0);
        }
    } else {
        return;
    }
    // `eatGrassBonus`.
    c.m.sheared = false;
    if c.m.is_baby() {
        c.m.age = (c.m.age + 60).min(0);
    }
}

/// Tag `enderman_holdable` 1.16.5.
pub fn enderman_holdable(name: &str) -> bool {
    matches!(
        name,
        "grass_block"
            | "dirt"
            | "coarse_dirt"
            | "podzol"
            | "sand"
            | "red_sand"
            | "gravel"
            | "brown_mushroom"
            | "red_mushroom"
            | "tnt"
            | "cactus"
            | "clay"
            | "pumpkin"
            | "carved_pumpkin"
            | "melon"
            | "mycelium"
            | "crimson_fungus"
            | "crimson_nylium"
            | "crimson_roots"
            | "warped_fungus"
            | "warped_nylium"
            | "warped_roots"
            | "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "red_tulip"
            | "orange_tulip"
            | "white_tulip"
            | "pink_tulip"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "wither_rose"
    )
}

fn take_block(c: &mut Ctx) {
    let r = &mut c.level.rng;
    let x = (c.e.pos.x - 2.0 + r.next_f64() * 4.0).floor() as i32;
    let y = (c.e.pos.y + r.next_f64() * 3.0).floor() as i32;
    let z = (c.e.pos.z - 2.0 + r.next_f64() * 4.0).floor() as i32;
    let bp = BlockPos::new(x, y, z);
    if !c.level.is_loaded(bp) {
        return;
    }
    let s = c.level.get(bp);
    let reg = registry();
    if !enderman_holdable(&reg.block_of(s).name) {
        return;
    }
    let from = DVec3::new(c.e.pos.x.floor() + 0.5, y as f64 + 0.5, c.e.pos.z.floor() + 0.5);
    let to = bp.center();
    let d = to - from;
    let visible = d.length() < 1e-6
        || voxel_core::raycast::raycast_collision(c.level, from, d.normalize(), d.length()).map(|h| h.pos == bp).unwrap_or(true);
    if visible {
        c.level.set_block(bp, voxel_core::registry::AIR, UPDATE_NEIGHBORS);
        c.m.carried = Some(reg.block_of(s).default_state);
    }
}

fn place_block(c: &mut Ctx) {
    let Some(held) = c.m.carried else { return };
    let r = &mut c.level.rng;
    let x = (c.e.pos.x - 1.0 + r.next_f64() * 2.0).floor() as i32;
    let y = (c.e.pos.y + r.next_f64() * 2.0).floor() as i32;
    let z = (c.e.pos.z - 1.0 + r.next_f64() * 2.0).floor() as i32;
    let bp = BlockPos::new(x, y, z);
    if !c.level.is_loaded(bp) || !bp.in_height() {
        return;
    }
    let reg = registry();
    let at = c.level.get(bp);
    let below = c.level.get(bp.down());
    let free = !c.level.players.iter().any(|p| p.aabb().intersects(&voxel_core::Aabb::UNIT.offset(bp.as_dvec3())))
        && !c.others.values().any(|o| o.aabb().intersects(&voxel_core::Aabb::UNIT.offset(bp.as_dvec3())));
    if reg.is_air(at)
        && !reg.is_air(below)
        && reg.block_of(below).name != "bedrock"
        && reg.has_flag(below, voxel_core::registry::flags::FULL_CUBE)
        && crate::blocks::can_survive(c.level, held, bp)
        && free
    {
        c.level.set_block(bp, held, UPDATE_NEIGHBORS);
        c.m.carried = None;
    }
}

// ------------------------------------------------------------------ téléportation (enderman)

/// `LivingEntity.attemptTeleport`.
fn attempt_teleport(level: &mut Level, e: &mut Entity, m: &mut Mob, x: f64, y: f64, z: f64) -> bool {
    let mut bp = BlockPos::new(x.floor() as i32, y.floor() as i32, z.floor() as i32);
    if !level.is_loaded(bp) {
        return false;
    }
    let mut ny = y;
    let mut found = false;
    while !found && bp.y > 0 {
        let below = bp.down();
        if !registry().collision_shape(level.get(below)).is_empty() {
            found = true;
        } else {
            ny -= 1.0;
            bp = below;
        }
    }
    if !found {
        return false;
    }
    let np = DVec3::new(x, ny.floor(), z);
    let bb = m.aabb(np);
    let liquid = crate::mob::fluid_depth(level, &bb, crate::physics::FluidKind::Water).0 > 0.0
        || crate::mob::fluid_depth(level, &bb, crate::physics::FluidKind::Lava).0 > 0.0;
    if !crate::physics::no_collision(level, &bb) || liquid {
        return false;
    }
    let old = e.pos;
    e.pos = np;
    e.vel = DVec3::ZERO;
    e.fall_distance = 0.0;
    m.brain.nav.stop();
    level.play_sound(old, "entity.enderman.teleport", SoundCategory::Hostile, 1.0, 1.0, None);
    level.play_sound(np, "entity.enderman.teleport", SoundCategory::Hostile, 1.0, 1.0, None);
    level.broadcast(
        e.chunk(),
        None,
        S2C::Particles {
            kind: ParticleKind::Portal,
            pos: np + DVec3::new(0.0, 1.0, 0.0),
            spread: glam::Vec3::new(0.5, 1.0, 0.5),
            speed: 0.0,
            count: 64,
        },
    );
    true
}

/// `EndermanEntity.teleportTo` : refuse l'eau comme sol.
fn teleport_to(level: &mut Level, e: &mut Entity, m: &mut Mob, x: f64, y: f64, z: f64) -> bool {
    let mut bp = BlockPos::new(x.floor() as i32, y.floor() as i32, z.floor() as i32);
    while bp.y > 0
        && registry().collision_shape(level.get(bp)).is_empty()
        && !crate::block_info::info(level.get(bp)).kind.eq(&crate::block_info::Kind::Water)
    {
        bp = bp.down();
    }
    let s = level.get(bp);
    let blocks = !registry().collision_shape(s).is_empty();
    let water = registry().has_flag(s, voxel_core::registry::flags::WATER);
    if blocks && !water {
        attempt_teleport(level, e, m, x, y, z)
    } else {
        false
    }
}

/// `EndermanEntity.teleportRandomly`.
pub fn teleport_randomly(level: &mut Level, e: &mut Entity, m: &mut Mob) -> bool {
    if m.is_dead() {
        return false;
    }
    let x = e.pos.x + (level.rng.next_f64() - 0.5) * 64.0;
    let y = e.pos.y + (level.rng.next_int(64) - 32) as f64;
    let z = e.pos.z + (level.rng.next_f64() - 0.5) * 64.0;
    teleport_to(level, e, m, x, y, z)
}

/// `EndermanEntity.teleportToEntity`.
fn teleport_to_entity(level: &mut Level, e: &mut Entity, m: &mut Mob, target: DVec3) -> bool {
    let me = e.pos + DVec3::new(0.0, m.eye_height() * 0.5, 0.0);
    let v = (me - (target + DVec3::new(0.0, 1.62, 0.0))).normalize_or_zero();
    let x = e.pos.x + (level.rng.next_f64() - 0.5) * 8.0 - v.x * 16.0;
    let y = e.pos.y + (level.rng.next_int(16) - 8) as f64 - v.y * 16.0;
    let z = e.pos.z + (level.rng.next_f64() - 0.5) * 8.0 - v.z * 16.0;
    teleport_to(level, e, m, x, y, z)
}

// ------------------------------------------------------------------ sélecteurs + contrôles

fn tick_selector(goals: &mut [Goal], c: &mut Ctx) {
    for g in goals.iter_mut() {
        if g.running && !g.can_continue(c) {
            g.stop(c);
            g.running = false;
        }
    }
    for i in 0..goals.len() {
        if goals[i].running {
            continue;
        }
        let (prio, flags) = (goals[i].prio, goals[i].flags);
        let preemptible = goals.iter().all(|h| !h.running || h.flags & flags == 0 || h.prio > prio);
        if !preemptible || !goals[i].can_use(c) {
            continue;
        }
        for (j, g) in goals.iter_mut().enumerate() {
            if j != i && g.running && g.flags & flags != 0 {
                g.stop(c);
                g.running = false;
            }
        }
        goals[i].start(c);
        goals[i].running = true;
    }
    for g in goals.iter_mut().filter(|g| g.running) {
        g.tick(c);
    }
}

/// `MobEntity.updateEntityActionState` : cibles, objectifs, navigation, contrôles.
pub fn tick_brain(level: &mut Level, e: &mut Entity, m: &mut Mob, others: &mut FxHashMap<EntityId, Entity>) {
    if !m.brain.init {
        let (g, t) = build(m);
        m.brain.goals = g;
        m.brain.targets = t;
        m.brain.init = true;
    }
    let mut targets = std::mem::take(&mut m.brain.targets);
    let mut goals = std::mem::take(&mut m.brain.goals);
    {
        let mut c = Ctx { level, e, m, others };
        // Cible invalide (déconnecté, mort, créatif) : oubliée.
        if c.m.target.is_some() && current_target(&c).is_none() {
            c.m.target = None;
            set_target_hook(&mut c);
        }
        tick_selector(&mut targets, &mut c);
        tick_selector(&mut goals, &mut c);
        let (w, _) = c.m.size();
        let wb = params(c.m).w;
        if let Some(wp) = c.m.brain.nav.tick(c.e.pos, w, wb) {
            let s = c.m.brain.nav.speed;
            c.m.brain.mv.set_move_to(wp, s);
        }
        // Enderman : téléportation au soleil (`updateAITasks`).
        if c.m.kind == MobKind::Enderman && is_daytime(c.level) && c.e.ticks >= c.m.last_stare + 600 {
            let bp = BlockPos::from_vec(eye(&c));
            let f = brightness(c.level, bp);
            if f > 0.5 && can_see_sky(c.level, bp) && rng_f32(&mut c) * 30.0 < (f - 0.4) * 2.0 {
                c.m.target = None;
                set_target_hook(&mut c);
                teleport_randomly(c.level, c.e, c.m);
            }
        }
        tick_move(&mut c);
        tick_look(&mut c);
        c.m.jumping = std::mem::take(&mut c.m.brain.jump);
    }
    m.brain.targets = targets;
    m.brain.goals = goals;
}

/// `MovementController.tick`.
fn tick_move(c: &mut Ctx) {
    let base = c.m.speed();
    let attr = base + if c.m.kind == MobKind::Enderman && c.m.angry { 0.15 } else { 0.0 };
    let (w, _) = c.m.size();
    let mv = &mut c.m.brain.mv;
    match mv.op {
        3 => {
            let f1 = (mv.speed * attr) as f32;
            let (mut fw, mut st) = mv.strafe;
            let len = (fw * fw + st * st).sqrt().max(1.0);
            fw = fw / len * f1;
            st = st / len * f1;
            mv.speed_mul = mv.speed * attr / base.max(1e-6);
            c.m.move_forward = fw;
            c.m.move_strafe = st;
            mv.op = 0;
        }
        1 => {
            mv.op = 0;
            let d = mv.target - c.e.pos;
            if d.length_squared() < 2.5000003e-7 {
                c.m.move_forward = 0.0;
                return;
            }
            let yaw = (d.z.atan2(d.x).to_degrees() as f32) - 90.0;
            c.e.yaw = rotate_towards(c.e.yaw, yaw, 90.0);
            mv.speed_mul = mv.speed * attr / base.max(1e-6);
            c.m.move_forward = (mv.speed * attr) as f32;
            let bp = BlockPos::from_vec(c.e.pos);
            let s = c.level.get(bp);
            let shape_top = registry().collision_shape(s).iter().map(|b| b.max.y).fold(f64::NEG_INFINITY, f64::max);
            let k = crate::block_info::info(s).kind;
            let door_or_fence =
                matches!(k, crate::block_info::Kind::Door { .. } | crate::block_info::Kind::Fence | crate::block_info::Kind::FenceGate);
            if (d.y > crate::physics::STEP_HEIGHT && d.x * d.x + d.z * d.z < w.max(1.0))
                || (shape_top.is_finite() && c.e.pos.y < shape_top + bp.y as f64 && !door_or_fence)
            {
                c.m.brain.jump = true;
                c.m.brain.mv.op = 2;
            }
        }
        2 => {
            mv.speed_mul = mv.speed * attr / base.max(1e-6);
            c.m.move_forward = (mv.speed * attr) as f32;
            if c.e.on_ground {
                mv.op = 0;
            }
        }
        _ => c.m.move_forward = 0.0,
    }
}

/// `LookController.tick`.
fn tick_look(c: &mut Ctx) {
    c.e.pitch = 0.0;
    let eye_h = c.m.eye_height();
    let look = &mut c.m.brain.look;
    if look.looking {
        look.looking = false;
        let d = look.target - (c.e.pos + DVec3::new(0.0, eye_h, 0.0));
        let h = (d.x * d.x + d.z * d.z).sqrt();
        let yaw = (d.z.atan2(d.x).to_degrees() as f32) - 90.0;
        let pitch = -(d.y.atan2(h).to_degrees() as f32);
        c.e.head_yaw = rotate_towards(c.e.head_yaw, yaw, look.yaw_speed);
        c.e.pitch = rotate_towards(0.0, pitch, look.pitch_speed);
    } else {
        c.e.head_yaw = rotate_towards(c.e.head_yaw, c.e.yaw, 10.0);
    }
    // Tête limitée à ±75° du corps (`getHorizontalFaceSpeed`).
    let diff = wrap(c.e.head_yaw - c.e.yaw);
    if diff.abs() > 75.0 {
        c.e.head_yaw = c.e.yaw + diff.signum() * 75.0;
    }
}
