//! Phases du dragon (`PhaseManager` / `PhaseType` 1.16.5) : vol d'attente, mitraillage avec boules de
//! feu, approche et atterrissage sur le portail, perchage (balayage, attaque, souffle), décollage,
//! charge et mort. Chaque phase garde son état entre deux activations (objets uniques par type).
use super::crystal;
use super::dragon::{Ctx, DPath};
use crate::mob::PlayerInfo;
use glam::DVec3;
use voxel_core::{BlockGetter, BlockPos, GameMode};
use voxel_net::EntityId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhaseType {
    HoldingPattern,
    StrafePlayer,
    LandingApproach,
    Landing,
    Takeoff,
    SittingFlaming,
    SittingScanning,
    SittingAttacking,
    ChargingPlayer,
    Dying,
    Hover,
}

impl PhaseType {
    pub const ALL: [PhaseType; 11] = [
        PhaseType::HoldingPattern,
        PhaseType::StrafePlayer,
        PhaseType::LandingApproach,
        PhaseType::Landing,
        PhaseType::Takeoff,
        PhaseType::SittingFlaming,
        PhaseType::SittingScanning,
        PhaseType::SittingAttacking,
        PhaseType::ChargingPlayer,
        PhaseType::Dying,
        PhaseType::Hover,
    ];
    /// `PhaseType.getId`.
    pub fn id(self) -> i32 {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0) as i32
    }
    pub fn from_id(id: i32) -> Option<PhaseType> {
        usize::try_from(id).ok().and_then(|i| Self::ALL.get(i).copied())
    }
    /// `IPhase.getIsStationary` : phases perchées (`SittingPhase`) et vol stationnaire.
    pub fn stationary(self) -> bool {
        matches!(self, PhaseType::SittingFlaming | PhaseType::SittingScanning | PhaseType::SittingAttacking | PhaseType::Hover)
    }
    /// `IPhase.getMaxRiseOrFall`.
    pub fn max_rise_or_fall(self) -> f32 {
        match self {
            PhaseType::Landing => 1.5,
            PhaseType::ChargingPlayer | PhaseType::Dying => 3.0,
            PhaseType::Hover => 1.0,
            _ => 0.6,
        }
    }
}

/// État de toutes les phases (une instance par type, comme `PhaseManager.phases`).
#[derive(Clone, Debug, Default)]
pub struct Phases {
    pub holding_path: Option<DPath>,
    pub holding_target: Option<DVec3>,
    pub holding_clockwise: bool,
    pub strafe_charge: i32,
    pub strafe_path: Option<DPath>,
    pub strafe_target: Option<DVec3>,
    pub strafe_attack: Option<EntityId>,
    pub strafe_clockwise: bool,
    pub approach_path: Option<DPath>,
    pub approach_target: Option<DVec3>,
    pub landing_target: Option<DVec3>,
    pub takeoff_first: bool,
    pub takeoff_path: Option<DPath>,
    pub takeoff_target: Option<DVec3>,
    pub flame_ticks: i32,
    pub flame_count: i32,
    pub flame_cloud: Option<EntityId>,
    pub scanning_time: i32,
    pub attacking_ticks: i32,
    pub charge_target: Option<DVec3>,
    pub charge_time: i32,
    pub dying_target: Option<DVec3>,
    pub dying_time: i32,
    pub hover_target: Option<DVec3>,
}

/// `PhaseManager.setPhase` : retire le nuage de la phase quittée puis `initPhase`.
pub fn set_phase(c: &mut Ctx, p: PhaseType) {
    if c.d.phase == p && c.d.phase_set {
        return;
    }
    // `removeAreaEffect` (seule `SittingFlamingPhase` en a un).
    if c.d.phase == PhaseType::SittingFlaming {
        if let Some(id) = c.d.ph.flame_cloud.take() {
            c.removed_clouds.push(id);
        }
    }
    c.d.phase = p;
    c.d.phase_set = true;
    init_phase(c, p);
}

fn init_phase(c: &mut Ctx, p: PhaseType) {
    let ph = &mut c.d.ph;
    match p {
        PhaseType::HoldingPattern => {
            ph.holding_path = None;
            ph.holding_target = None;
        }
        PhaseType::StrafePlayer => {
            ph.strafe_charge = 0;
            ph.strafe_target = None;
            ph.strafe_path = None;
            ph.strafe_attack = None;
        }
        PhaseType::LandingApproach => {
            ph.approach_path = None;
            ph.approach_target = None;
        }
        PhaseType::Landing => ph.landing_target = None,
        PhaseType::Takeoff => {
            ph.takeoff_first = true;
            ph.takeoff_path = None;
            ph.takeoff_target = None;
        }
        PhaseType::SittingFlaming => {
            ph.flame_ticks = 0;
            ph.flame_count += 1;
        }
        PhaseType::SittingScanning => ph.scanning_time = 0,
        PhaseType::SittingAttacking => ph.attacking_ticks = 0,
        PhaseType::ChargingPlayer => {
            ph.charge_target = None;
            ph.charge_time = 0;
        }
        PhaseType::Dying => {
            ph.dying_target = None;
            ph.dying_time = 0;
        }
        PhaseType::Hover => ph.hover_target = None,
    }
}

/// `IPhase.getTargetLocation`.
pub fn target_location(c: &Ctx) -> Option<DVec3> {
    let ph = &c.d.ph;
    match c.d.phase {
        PhaseType::HoldingPattern => ph.holding_target,
        PhaseType::StrafePlayer => ph.strafe_target,
        PhaseType::LandingApproach => ph.approach_target,
        PhaseType::Landing => ph.landing_target,
        PhaseType::Takeoff => ph.takeoff_target,
        PhaseType::ChargingPlayer => ph.charge_target,
        PhaseType::Dying => ph.dying_target,
        PhaseType::Hover => ph.hover_target,
        _ => None,
    }
}

/// `IPhase.getYawFactor` (`Phase` ; `LandingPhase` inverse le rapport).
pub fn yaw_factor(c: &Ctx) -> f32 {
    let v = c.e.vel;
    let f = ((v.x * v.x + v.z * v.z).sqrt() as f32) + 1.0;
    let f1 = f.min(40.0);
    if c.d.phase == PhaseType::Landing {
        f1 / f
    } else {
        0.7 / f1 / f
    }
}

/// `IPhase.func_221113_a` : les phases perchées enflamment les flèches et annulent leurs dégâts.
pub fn modify_damage(p: PhaseType, arrow: bool, amount: f32) -> f32 {
    if p.stationary() && p != PhaseType::Hover && arrow {
        0.0
    } else {
        amount
    }
}

/// `IPhase.serverTick`.
pub fn server_tick(c: &mut Ctx) {
    match c.d.phase {
        PhaseType::HoldingPattern => holding_tick(c),
        PhaseType::StrafePlayer => strafe_tick(c),
        PhaseType::LandingApproach => approach_tick(c),
        PhaseType::Landing => landing_tick(c),
        PhaseType::Takeoff => takeoff_tick(c),
        PhaseType::SittingFlaming => flaming_tick(c),
        PhaseType::SittingScanning => scanning_tick(c),
        PhaseType::SittingAttacking => {
            c.d.ph.attacking_ticks += 1;
            if c.d.ph.attacking_ticks > 40 {
                set_phase(c, PhaseType::SittingFlaming);
            }
        }
        PhaseType::ChargingPlayer => charging_tick(c),
        PhaseType::Dying => dying_tick(c),
        PhaseType::Hover => {
            if c.d.ph.hover_target.is_none() {
                c.d.ph.hover_target = Some(c.e.pos);
            }
        }
    }
}

/// `IPhase.onCrystalDestroyed` : seule l'attente part mitrailler le joueur responsable.
pub fn on_crystal_destroyed(c: &mut Ctx, player: Option<PlayerInfo>) {
    if c.d.phase == PhaseType::HoldingPattern {
        if let Some(p) = player.filter(|p| !p.dead && !disable_damage(p)) {
            strafe_player(c, &p);
        }
    }
}

/// `abilities.disableDamage` (créatif, spectateur).
fn disable_damage(p: &PlayerInfo) -> bool {
    matches!(p.mode, GameMode::Creative | GameMode::Spectator)
}

fn sqdist(a: DVec3, b: DVec3) -> f64 {
    a.distance_squared(b)
}

/// Hauteur du sommet du portail (`getHeight(MOTION_BLOCKING_NO_LEAVES, END_PODIUM_LOCATION)`).
pub fn podium(c: &Ctx) -> BlockPos {
    BlockPos::new(0, c.level.height_at(0, 0), 0)
}

/// `World.getClosestPlayer(EntityPredicate, x, y, z)` sans attaquant : vivant, hors spectateur.
fn closest_player(c: &Ctx, at: DVec3) -> Option<PlayerInfo> {
    c.level
        .players
        .iter()
        .filter(|p| !p.dead && p.mode != GameMode::Spectator)
        .min_by(|a, b| sqdist(a.pos, at).total_cmp(&sqdist(b.pos, at)))
        .cloned()
}

/// `getClosestPlayer(predicate, dragon, ...)` avec attaquant : distance bornée (×0.8 accroupi), cible attaquable.
fn closest_player_from(c: &Ctx, range: f64, extra: impl Fn(&PlayerInfo) -> bool) -> Option<PlayerInfo> {
    let at = c.e.pos;
    c.level
        .players
        .iter()
        .filter(|p| p.targetable() && extra(p))
        .filter(|p| {
            let r = (range * if p.sneaking { 0.8 } else { 1.0 }).max(2.0);
            sqdist(p.pos, at) <= r * r
        })
        // `MobEntity` : la cible doit être visible (`EntitySenses.canSee`).
        .filter(|p| can_see(c, p))
        .min_by(|a, b| sqdist(a.pos, at).total_cmp(&sqdist(b.pos, at)))
        .cloned()
}

/// Prochain point d'un chemin : cible au-dessus du nœud (+0..20 aléatoire).
fn next_node(c: &mut Ctx, path: &mut DPath) -> Option<DVec3> {
    if path.is_finished() {
        return None;
    }
    let v = path.current();
    path.increment();
    let mut d;
    loop {
        d = (v[1] as f32 + c.level.rng.next_f32() * 20.0) as f64;
        if d >= v[1] as f64 {
            break;
        }
    }
    Some(DVec3::new(v[0] as f64, d, v[2] as f64))
}

fn alive_crystals(c: &Ctx) -> i32 {
    c.level.end_fight.as_ref().map(|f| f.alive_crystals).unwrap_or(0)
}

fn has_fight(c: &Ctx) -> bool {
    c.level.end_fight.is_some()
}

/// Indice de nœud cible du cercle extérieur (cristaux) ou intérieur.
fn wrap_ring(j: i32, outer: bool) -> i32 {
    if outer {
        j.rem_euclid(12)
    } else {
        ((j - 12) & 7) + 12
    }
}

fn holding_tick(c: &mut Ctx) {
    let d0 = c.d.ph.holding_target.map(|t| sqdist(t, c.e.pos)).unwrap_or(0.0);
    if !(100.0..=22500.0).contains(&d0) {
        holding_find_new_target(c);
    }
}

fn holding_find_new_target(c: &mut Ctx) {
    if c.d.ph.holding_path.as_ref().map(|p| p.is_finished()).unwrap_or(false) {
        let pod = podium(c);
        let i = alive_crystals(c);
        if c.level.rng.next_int(i + 3) == 0 {
            set_phase(c, PhaseType::LandingApproach);
            return;
        }
        let mut d0 = 64.0;
        let pc = DVec3::new(pod.x as f64 + 0.5, pod.y as f64 + 0.5, pod.z as f64 + 0.5);
        let player = closest_player(c, pc);
        if let Some(p) = &player {
            d0 = sqdist(pc, p.pos) / 512.0;
        }
        if let Some(p) = player {
            if !disable_damage(&p) && (c.level.rng.next_int((d0 as i32).abs() + 2) == 0 || c.level.rng.next_int(i + 2) == 0) {
                strafe_player(c, &p);
                return;
            }
        }
    }
    if c.d.ph.holding_path.as_ref().map(|p| p.is_finished()).unwrap_or(true) {
        let j = c.d.init_path_points(c.level, c.e.pos);
        let mut k = j;
        if c.level.rng.next_int(8) == 0 {
            c.d.ph.holding_clockwise = !c.d.ph.holding_clockwise;
            k = j + 6;
        }
        if c.d.ph.holding_clockwise {
            k += 1;
        } else {
            k -= 1;
        }
        // `getNumAliveCrystals() >= 0` : toujours le cercle extérieur quand le combat existe.
        k = wrap_ring(k, has_fight(c));
        let crystals = alive_crystals(c);
        c.d.ph.holding_path = c.d.find_path(j, k, None, crystals);
        if let Some(p) = &mut c.d.ph.holding_path {
            p.increment();
        }
    }
    if let Some(mut p) = c.d.ph.holding_path.take() {
        if let Some(t) = next_node(c, &mut p) {
            c.d.ph.holding_target = Some(t);
        }
        c.d.ph.holding_path = Some(p);
    }
}

fn strafe_player(c: &mut Ctx, p: &PlayerInfo) {
    set_phase(c, PhaseType::StrafePlayer);
    // `StrafePlayerPhase.setTarget`.
    c.d.ph.strafe_attack = Some(p.id);
    let crystals = alive_crystals(c);
    let i = c.d.init_path_points(c.level, c.e.pos);
    let j = c.d.nearest_node(p.pos, crystals);
    let k = p.pos.x.floor() as i32;
    let l = p.pos.z.floor() as i32;
    let d0 = k as f64 - c.e.pos.x;
    let d1 = l as f64 - c.e.pos.z;
    let d2 = (d0 * d0 + d1 * d1).sqrt();
    let d3 = (0.4f32 as f64 + d2 / 80.0 - 1.0).min(10.0);
    let i1 = (p.pos.y + d3).floor() as i32;
    c.d.ph.strafe_path = c.d.find_path(i, j, Some([k, i1, l]), crystals);
    if let Some(mut path) = c.d.ph.strafe_path.take() {
        path.increment();
        if let Some(t) = next_node(c, &mut path) {
            c.d.ph.strafe_target = Some(t);
        }
        c.d.ph.strafe_path = Some(path);
    }
}

fn player_by_id(c: &Ctx, id: EntityId) -> Option<PlayerInfo> {
    c.level.players.iter().find(|p| p.id == id && !p.dead).cloned()
}

/// `canEntityBeSeen` : rayon des yeux du dragon aux yeux du joueur sans bloc solide.
fn can_see(c: &Ctx, p: &PlayerInfo) -> bool {
    let from = c.e.pos + DVec3::new(0.0, 8.0 * 0.85, 0.0);
    let d = p.eye - from;
    let len = d.length();
    len < 1e-6 || voxel_core::raycast::raycast_collision(c.level, from, d / len, len).is_none()
}

fn strafe_tick(c: &mut Ctx) {
    let Some(t) = c.d.ph.strafe_attack.and_then(|id| player_by_id(c, id)) else {
        set_phase(c, PhaseType::HoldingPattern);
        return;
    };
    if c.d.ph.strafe_path.as_ref().map(|p| p.is_finished()).unwrap_or(false) {
        let d2 = t.pos.x - c.e.pos.x;
        let d3 = t.pos.z - c.e.pos.z;
        let d4 = (d2 * d2 + d3 * d3).sqrt();
        let d5 = (0.4f32 as f64 + d4 / 80.0 - 1.0).min(10.0);
        c.d.ph.strafe_target = Some(DVec3::new(t.pos.x, t.pos.y + d5, t.pos.z));
    }
    let d12 = c.d.ph.strafe_target.map(|x| sqdist(x, c.e.pos)).unwrap_or(0.0);
    if !(100.0..=22500.0).contains(&d12) {
        strafe_find_new_target(c);
    }
    if sqdist(t.pos, c.e.pos) < 4096.0 {
        if can_see(c, &t) {
            c.d.ph.strafe_charge += 1;
            let v1 = DVec3::new(t.pos.x - c.e.pos.x, 0.0, t.pos.z - c.e.pos.z).normalize_or_zero();
            let yr = c.e.yaw.to_radians();
            let v = DVec3::new(yr.sin() as f64, 0.0, -(yr.cos() as f64)).normalize_or_zero();
            let f1 = v.dot(v1) as f32;
            let f = (f1 as f64).clamp(-1.0, 1.0).acos().to_degrees() as f32 + 0.5;
            if c.d.ph.strafe_charge >= 5 && (0.0..10.0).contains(&f) {
                let look = crate::physics::look_vector(c.e.yaw, c.e.pitch);
                let head = c.d.part_pos[0];
                let d6 = head.x - look.x;
                let d7 = head.y + 0.5 * 1.0 + 0.5;
                let d8 = head.z - look.z;
                let accel = DVec3::new(t.pos.x - d6, t.pos.y + 0.9 - d7, t.pos.z - d8);
                // Évènement 1017 : son du tir du dragon.
                c.level.play_sound(c.e.pos, "entity.ender_dragon.shoot", voxel_net::SoundCategory::Hostile, 10.0, 1.0, None);
                crystal::spawn_fireball(c.level, DVec3::new(d6, d7, d8), accel, c.e.id);
                c.d.ph.strafe_charge = 0;
                if let Some(p) = &mut c.d.ph.strafe_path {
                    while !p.is_finished() {
                        p.increment();
                    }
                }
                set_phase(c, PhaseType::HoldingPattern);
            }
        } else if c.d.ph.strafe_charge > 0 {
            c.d.ph.strafe_charge -= 1;
        }
    } else if c.d.ph.strafe_charge > 0 {
        c.d.ph.strafe_charge -= 1;
    }
}

fn strafe_find_new_target(c: &mut Ctx) {
    if c.d.ph.strafe_path.as_ref().map(|p| p.is_finished()).unwrap_or(true) {
        let i = c.d.init_path_points(c.level, c.e.pos);
        let mut j = i;
        if c.level.rng.next_int(8) == 0 {
            c.d.ph.strafe_clockwise = !c.d.ph.strafe_clockwise;
            j = i + 6;
        }
        if c.d.ph.strafe_clockwise {
            j += 1;
        } else {
            j -= 1;
        }
        let crystals = alive_crystals(c);
        j = wrap_ring(j, has_fight(c) && crystals > 0);
        c.d.ph.strafe_path = c.d.find_path(i, j, None, crystals);
        if let Some(p) = &mut c.d.ph.strafe_path {
            p.increment();
        }
    }
    if let Some(mut p) = c.d.ph.strafe_path.take() {
        if let Some(t) = next_node(c, &mut p) {
            c.d.ph.strafe_target = Some(t);
        }
        c.d.ph.strafe_path = Some(p);
    }
}

fn approach_tick(c: &mut Ctx) {
    let d0 = c.d.ph.approach_target.map(|t| sqdist(t, c.e.pos)).unwrap_or(0.0);
    if !(100.0..=22500.0).contains(&d0) {
        approach_find_new_target(c);
    }
}

fn approach_find_new_target(c: &mut Ctx) {
    if c.d.ph.approach_path.as_ref().map(|p| p.is_finished()).unwrap_or(true) {
        let i = c.d.init_path_points(c.level, c.e.pos);
        let pod = podium(c);
        let crystals = alive_crystals(c);
        let at = DVec3::new(pod.x as f64, pod.y as f64, pod.z as f64);
        let j = match closest_player(c, at) {
            Some(p) => {
                let v = DVec3::new(p.pos.x, 0.0, p.pos.z).normalize_or_zero();
                c.d.nearest_node(DVec3::new(-v.x * 40.0, 105.0, -v.z * 40.0), crystals)
            }
            None => c.d.nearest_node(DVec3::new(40.0, pod.y as f64, 0.0), crystals),
        };
        c.d.ph.approach_path = c.d.find_path(i, j, Some([pod.x, pod.y, pod.z]), crystals);
        if let Some(p) = &mut c.d.ph.approach_path {
            p.increment();
        }
    }
    if let Some(mut p) = c.d.ph.approach_path.take() {
        if let Some(t) = next_node(c, &mut p) {
            c.d.ph.approach_target = Some(t);
        }
        let finished = p.is_finished();
        c.d.ph.approach_path = Some(p);
        if finished {
            set_phase(c, PhaseType::Landing);
        }
    }
}

fn landing_tick(c: &mut Ctx) {
    if c.d.ph.landing_target.is_none() {
        let p = podium(c);
        c.d.ph.landing_target = Some(DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5));
    }
    if c.d.ph.landing_target.map(|t| sqdist(t, c.e.pos)).unwrap_or(f64::MAX) < 1.0 {
        // `SittingFlamingPhase.resetFlameCount` puis balayage.
        c.d.ph.flame_count = 0;
        set_phase(c, PhaseType::SittingScanning);
    }
}

fn takeoff_tick(c: &mut Ctx) {
    if !c.d.ph.takeoff_first && c.d.ph.takeoff_path.is_some() {
        let p = podium(c);
        let center = DVec3::new(p.x as f64 + 0.5, p.y as f64 + 0.5, p.z as f64 + 0.5);
        if center.distance_squared(c.e.pos) >= 100.0 {
            set_phase(c, PhaseType::HoldingPattern);
        }
    } else {
        c.d.ph.takeoff_first = false;
        // `findNewTarget`.
        let i = c.d.init_path_points(c.level, c.e.pos);
        let look = c.d.head_look_vec(c.level, c.e);
        let crystals = alive_crystals(c);
        let mut j = c.d.nearest_node(DVec3::new(-look.x * 40.0, 105.0, -look.z * 40.0), crystals);
        j = wrap_ring(j, has_fight(c) && crystals > 0);
        c.d.ph.takeoff_path = c.d.find_path(i, j, None, crystals);
        // `navigateToNextPathNode` : saute le premier nœud.
        if let Some(mut p) = c.d.ph.takeoff_path.take() {
            p.increment();
            if let Some(t) = next_node(c, &mut p) {
                c.d.ph.takeoff_target = Some(t);
            }
            c.d.ph.takeoff_path = Some(p);
        }
    }
}

fn flaming_tick(c: &mut Ctx) {
    c.d.ph.flame_ticks += 1;
    if c.d.ph.flame_ticks >= 200 {
        if c.d.ph.flame_count >= 4 {
            set_phase(c, PhaseType::Takeoff);
        } else {
            set_phase(c, PhaseType::SittingScanning);
        }
    } else if c.d.ph.flame_ticks == 10 {
        let head = c.d.part_pos[0];
        let v = DVec3::new(head.x - c.e.pos.x, 0.0, head.z - c.e.pos.z).normalize_or_zero();
        let d0 = head.x + v.x * 5.0 / 2.0;
        let d1 = head.z + v.z * 5.0 / 2.0;
        let d2 = head.y + 0.5;
        let mut d3 = d2;
        let mut p = BlockPos::from_vec(DVec3::new(d0, d2, d1));
        while c.level.block_state(p).map(|s| voxel_core::registry().is_air(s)).unwrap_or(false) {
            d3 -= 1.0;
            if d3 < 0.0 {
                d3 = d2;
                break;
            }
            p = BlockPos::from_vec(DVec3::new(d0, d3, d1));
        }
        let d3 = (d3.floor() + 1.0).floor();
        let id = crystal::spawn_cloud(c.level, DVec3::new(d0, d3, d1), crystal::CloudKind::Flame, Some(c.e.id));
        c.d.ph.flame_cloud = Some(id);
    }
}

fn scanning_tick(c: &mut Ctx) {
    c.d.ph.scanning_time += 1;
    let dy = c.e.pos.y;
    let near = closest_player_from(c, 20.0, |p| (p.pos.y - dy).abs() <= 10.0);
    if let Some(t) = near {
        if c.d.ph.scanning_time > 25 {
            set_phase(c, PhaseType::SittingAttacking);
        } else {
            let v = DVec3::new(t.pos.x - c.e.pos.x, 0.0, t.pos.z - c.e.pos.z).normalize_or_zero();
            let yr = c.e.yaw.to_radians();
            let v1 = DVec3::new(yr.sin() as f64, 0.0, -(yr.cos() as f64)).normalize_or_zero();
            let f = v1.dot(v) as f32;
            let f1 = (f as f64).clamp(-1.0, 1.0).acos().to_degrees() as f32 + 0.5;
            if !(0.0..=10.0).contains(&f1) {
                let head = c.d.part_pos[0];
                let d0 = t.pos.x - head.x;
                let d1 = t.pos.z - head.z;
                let d2 = super::dragon::wrap_deg(180.0 - d0.atan2(d1).to_degrees() - c.e.yaw as f64).clamp(-100.0, 100.0);
                c.d.yaw_speed *= 0.8;
                let mut f2 = ((d0 * d0 + d1 * d1).sqrt() as f32) + 1.0;
                let f3 = f2;
                if f2 > 40.0 {
                    f2 = 40.0;
                }
                c.d.yaw_speed = (c.d.yaw_speed as f64 + d2 * (0.7 / f2 / f3) as f64) as f32;
                c.e.yaw += c.d.yaw_speed;
            }
        }
    } else if c.d.ph.scanning_time >= 100 {
        let far = closest_player_from(c, 150.0, |_| true);
        set_phase(c, PhaseType::Takeoff);
        if let Some(p) = far {
            set_phase(c, PhaseType::ChargingPlayer);
            c.d.ph.charge_target = Some(p.pos);
        }
    }
}

fn charging_tick(c: &mut Ctx) {
    let Some(t) = c.d.ph.charge_target else {
        set_phase(c, PhaseType::HoldingPattern);
        return;
    };
    // `timeSinceCharge > 0 && timeSinceCharge++ >= 10` : l'incrément a lieu même si le test échoue.
    if c.d.ph.charge_time > 0 {
        let before = c.d.ph.charge_time;
        c.d.ph.charge_time += 1;
        if before >= 10 {
            set_phase(c, PhaseType::HoldingPattern);
            return;
        }
    }
    let d0 = sqdist(t, c.e.pos);
    if !(100.0..=22500.0).contains(&d0) {
        c.d.ph.charge_time += 1;
    }
}

fn dying_tick(c: &mut Ctx) {
    c.d.ph.dying_time += 1;
    if c.d.ph.dying_target.is_none() {
        // `getHeight(MOTION_BLOCKING, END_PODIUM_LOCATION)` centré.
        let h = c.level.height_at(0, 0);
        c.d.ph.dying_target = Some(DVec3::new(0.5, h as f64, 0.5));
    }
    let d0 = c.d.ph.dying_target.map(|t| sqdist(t, c.e.pos)).unwrap_or(0.0);
    c.d.health = if (100.0..=22500.0).contains(&d0) { 1.0 } else { 0.0 };
}
