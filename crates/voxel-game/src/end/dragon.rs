//! Dragon de l'Ender (`EnderDragonEntity` 1.16.5) : vol sans collision vers la cible de la phase,
//! tampon circulaire de 64 positions (cou, queue), 8 parties (tête, cou, corps, 3 queues, 2 ailes)
//! avec dégâts ×¼ hors tête, soin par le cristal le plus proche, destruction des blocs traversés
//! (sauf `dragon_immune`), chemin A* sur 24 nœuds, mort en 200 ticks (XP 12000 / 500).
use super::phase::{self, PhaseType, Phases};
use super::{EndEntity, PART_SIZES};
use crate::entity::{Entities, Entity, EntityData};
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::mob::{PlayerEffect, PlayerInfo, Src};
use crate::player::DamageCause;
use glam::{DVec3, Vec3};
use rustc_hash::FxHashMap;
use voxel_core::BlockGetter;
use voxel_core::{registry, Aabb, BlockPos, GameMode};
use voxel_net::{EntityEvent, EntityId, EntityMeta, ParticleKind, SoundCategory, S2C};

pub const MAX_HEALTH: f32 = 200.0;

/// `MathHelper.wrapDegrees` (double).
pub fn wrap_deg(a: f64) -> f64 {
    let mut d = a % 360.0;
    if d >= 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    d
}

fn wrap_degf(a: f32) -> f32 {
    wrap_deg(a as f64) as f32
}

/// Chemin du dragon (`Path` sur les nœuds `PathPoint`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DPath {
    pub points: Vec<[i32; 3]>,
    pub index: usize,
}

impl DPath {
    pub fn is_finished(&self) -> bool {
        self.index >= self.points.len()
    }
    pub fn current(&self) -> [i32; 3] {
        self.points[self.index.min(self.points.len().saturating_sub(1))]
    }
    pub fn increment(&mut self) {
        self.index += 1;
    }
}

/// Voisinage des 24 nœuds (`EnderDragonEntity.neighbors`, masques de bits).
pub const NEIGHBORS: [u32; 24] = [
    6146, 8197, 8202, 16404, 32808, 32848, 65696, 131392, 131712, 263424, 526848, 525313, 1581057, 3166214, 2138120, 6373424, 4358208,
    12910976, 9044480, 9706496, 15216640, 13688832, 11763712, 8257536,
];

#[derive(Clone, Debug)]
pub struct Dragon {
    /// Identifiant persistant (UUID vanilla) reconnu par le gestionnaire du combat.
    pub uuid: u64,
    pub health: f32,
    pub phase: PhaseType,
    pub(crate) phase_set: bool,
    pub ph: Phases,
    pub ring: Box<[[f64; 2]; 64]>,
    pub ring_index: i32,
    /// Identifiants des parties (tête, cou, corps, queue ×3, aile droite, aile gauche).
    pub parts: [EntityId; 8],
    pub part_pos: [DVec3; 8],
    pub anim_time: f32,
    pub prev_anim_time: f32,
    /// `field_226525_bB_` : vitesse de rotation.
    pub yaw_speed: f32,
    pub slowed: bool,
    pub death_ticks: i32,
    pub sitting_damage: i32,
    pub closest_crystal: Option<EntityId>,
    pub nodes: Option<Box<[[i32; 3]; 24]>>,
    pub hurt_time: i32,
    pub hurt_resistant: i32,
    pub last_damage: f32,
    pub sent_meta: Option<EntityMeta>,
}

/// Contexte d'un tick / d'un coup porté au dragon.
pub struct Ctx<'a> {
    pub level: &'a mut Level,
    pub e: &'a mut Entity,
    pub d: &'a mut Dragon,
    /// Nuages de souffle à retirer (`removeAreaEffect`).
    pub removed_clouds: Vec<EntityId>,
}

/// `getMovementOffsets(offset, partialTicks)` sur un tampon circulaire (partagé avec le rendu).
pub fn movement_offsets(ring: &[[f64; 2]; 64], ring_index: i32, offset: i32, partial: f32, dead: bool) -> [f64; 2] {
    let pt = if dead { 0.0 } else { partial };
    let pt = 1.0 - pt as f64;
    let i = ((ring_index - offset) & 63) as usize;
    let j = ((ring_index - offset - 1) & 63) as usize;
    let d0 = ring[i][0];
    let d1 = wrap_deg(ring[j][0] - d0);
    let y0 = ring[i][1];
    [d0 + d1 * pt, y0 + (ring[j][1] - y0) * pt]
}

/// `getHeadPartYOffset` (partagé avec le rendu). `podium_dist` : distance au sommet du portail.
pub fn head_part_y_offset(phase: PhaseType, podium_dist: f32, i: i32, a: [f64; 2], b: [f64; 2]) -> f32 {
    if phase == PhaseType::Landing || phase == PhaseType::Takeoff {
        let f = (podium_dist / 4.0).max(1.0);
        i as f32 / f
    } else if phase.stationary() {
        i as f32
    } else if i == 6 {
        0.0
    } else {
        (b[1] - a[1]) as f32
    }
}

impl Dragon {
    pub fn new(parts: [EntityId; 8], uuid: u64) -> Dragon {
        Dragon {
            uuid,
            health: MAX_HEALTH,
            phase: PhaseType::Hover,
            phase_set: false,
            ph: Phases::default(),
            ring: Box::new([[0.0; 2]; 64]),
            ring_index: -1,
            parts,
            part_pos: [DVec3::ZERO; 8],
            anim_time: 0.0,
            prev_anim_time: 0.0,
            yaw_speed: 0.0,
            slowed: false,
            death_ticks: 0,
            sitting_damage: 0,
            closest_crystal: None,
            nodes: None,
            hurt_time: 0,
            hurt_resistant: 0,
            last_damage: 0.0,
            sent_meta: None,
        }
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    pub fn offsets(&self, offset: i32) -> [f64; 2] {
        movement_offsets(&self.ring, self.ring_index, offset, 1.0, self.is_dead())
    }

    pub fn meta(&self) -> EntityMeta {
        EntityMeta {
            health: self.health,
            max_health: MAX_HEALTH,
            variant: self.phase.id() as u32,
            flags: self.closest_crystal.unwrap_or(0),
            pose: if self.is_dead() { 3 } else { 0 },
            ..Default::default()
        }
    }

    /// `initPathPoints` : nœuds (cercles de 60, 40, 20 blocs) puis nœud le plus proche.
    #[allow(clippy::approx_constant)] // constantes flottantes vanilla (0.3926991 = π/8 arrondi)
    pub fn init_path_points(&mut self, level: &Level, pos: DVec3) -> i32 {
        if self.nodes.is_none() {
            let mut n = [[0i32; 3]; 24];
            for (i, node) in n.iter_mut().enumerate() {
                let mut j = 5;
                let (l, i1);
                if i < 12 {
                    let a = 2.0 * (-std::f32::consts::PI + 0.2617994 * i as f32);
                    l = (60.0 * a.cos()).floor() as i32;
                    i1 = (60.0 * a.sin()).floor() as i32;
                } else if i < 20 {
                    let a = 2.0 * (-std::f32::consts::PI + 0.3926991 * (i - 12) as f32);
                    l = (40.0 * a.cos()).floor() as i32;
                    i1 = (40.0 * a.sin()).floor() as i32;
                    j += 10;
                } else {
                    let a = 2.0 * (-std::f32::consts::PI + std::f32::consts::FRAC_PI_4 * (i - 20) as f32);
                    l = (20.0 * a.cos()).floor() as i32;
                    i1 = (20.0 * a.sin()).floor() as i32;
                }
                // Niveau de la mer de l'End : 0.
                let j1 = 10.max(level.height_at(l, i1) + j);
                *node = [l, j1, i1];
            }
            self.nodes = Some(Box::new(n));
        }
        let crystals = level.end_fight.as_ref().map(|f| f.alive_crystals).unwrap_or(0);
        self.nearest_node(pos, crystals)
    }

    /// `getNearestPpIdx`.
    pub fn nearest_node(&self, pos: DVec3, crystals: i32) -> i32 {
        let Some(n) = &self.nodes else { return 0 };
        let p = [pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32];
        let mut f = 10000.0f32;
        let mut best = 0;
        let start = if crystals == 0 { 12 } else { 0 };
        for (k, q) in n.iter().enumerate().skip(start) {
            let d = sq(q, &p);
            if d < f {
                f = d;
                best = k as i32;
            }
        }
        best
    }

    /// `findPath` : A* sur les nœuds voisins (cercle extérieur exclu sans cristaux).
    pub fn find_path(&self, start: i32, finish: i32, and_then: Option<[i32; 3]>, crystals: i32) -> Option<DPath> {
        let n = self.nodes.as_ref()?;
        let (s, f) = (start.clamp(0, 23) as usize, finish.clamp(0, 23) as usize);
        let mut total = [0f32; 24];
        let mut target = [0f32; 24];
        let mut prev: [Option<usize>; 24] = [None; 24];
        let mut visited = [false; 24];
        let mut in_heap = [false; 24];
        target[s] = dist(&n[s], &n[f]);
        in_heap[s] = true;
        let mut closest = s;
        let first = if crystals == 0 { 12 } else { 0 };
        while let Some(cur) = (0..24).filter(|&i| in_heap[i]).min_by(|&a, &b| target[a].total_cmp(&target[b])) {
            in_heap[cur] = false;
            if cur == f {
                return Some(make_path(n, &prev, f, and_then));
            }
            if dist(&n[cur], &n[f]) < dist(&n[closest], &n[f]) {
                closest = cur;
            }
            visited[cur] = true;
            for i1 in first..24 {
                if NEIGHBORS[cur] & (1 << i1) == 0 || visited[i1] {
                    continue;
                }
                let t = total[cur] + dist(&n[cur], &n[i1]);
                if !in_heap[i1] || t < total[i1] {
                    prev[i1] = Some(cur);
                    total[i1] = t;
                    target[i1] = t + dist(&n[i1], &n[f]);
                    in_heap[i1] = true;
                }
            }
        }
        if closest == s {
            return None;
        }
        Some(make_path(n, &prev, closest, and_then))
    }

    /// `getHeadLookVec(1.0)`.
    pub fn head_look_vec(&self, level: &Level, e: &Entity) -> DVec3 {
        if self.phase == PhaseType::Landing || self.phase == PhaseType::Takeoff {
            let f = (podium_dist(level, e.pos) / 4.0).max(1.0);
            let f1 = 6.0 / f;
            crate::physics::look_vector(e.yaw, -f1 * 1.5 * 5.0)
        } else if self.phase.stationary() {
            crate::physics::look_vector(e.yaw, -45.0)
        } else {
            crate::physics::look_vector(e.yaw, e.pitch)
        }
    }
}

/// Distance (centrée) du dragon au sommet du portail de sortie.
pub fn podium_dist(level: &Level, pos: DVec3) -> f32 {
    let h = level.height_at(0, 0);
    (DVec3::new(0.5, h as f64 + 0.5, 0.5).distance_squared(pos) as f32).sqrt()
}

fn sq(a: &[i32; 3], b: &[i32; 3]) -> f32 {
    let f = (b[0] - a[0]) as f32;
    let g = (b[1] - a[1]) as f32;
    let h = (b[2] - a[2]) as f32;
    f * f + g * g + h * h
}

fn dist(a: &[i32; 3], b: &[i32; 3]) -> f32 {
    sq(a, b).sqrt()
}

fn make_path(n: &[[i32; 3]; 24], prev: &[Option<usize>; 24], end: usize, and_then: Option<[i32; 3]>) -> DPath {
    let mut pts = vec![n[end]];
    let mut cur = end;
    let mut guard = 0;
    while let Some(p) = prev[cur] {
        pts.push(n[p]);
        cur = p;
        guard += 1;
        if guard > 24 {
            break;
        }
    }
    pts.reverse();
    if let Some(a) = and_then {
        pts.push(a);
    }
    DPath { points: pts, index: 0 }
}

/// Crée le dragon et ses 8 parties (`createNewDragon` : phase HOVER puis `phase`).
pub fn spawn_dragon(level: &mut Level, pos: DVec3, yaw: f32, phase_type: PhaseType) -> EntityId {
    let mut parts = [0; 8];
    for (i, p) in parts.iter_mut().enumerate() {
        let pe = Entities::new_entity(pos, DVec3::ZERO, EntityData::End(EndEntity::Part { owner: 0, index: i as u8 }));
        *p = pe.id;
        level.entities.insert(pe);
    }
    let uuid = level.rng.next_u64() | 1;
    let mut d = Dragon::new(parts, uuid);
    d.part_pos = [pos; 8];
    let mut e = Entities::new_entity(pos, DVec3::ZERO, EntityData::XpOrb { value: 0, age: 0 });
    e.yaw = yaw;
    e.head_yaw = yaw;
    let id = e.id;
    {
        let mut c = Ctx { level, e: &mut e, d: &mut d, removed_clouds: Vec::new() };
        phase::set_phase(&mut c, PhaseType::Hover);
        phase::set_phase(&mut c, phase_type);
    }
    for p in parts {
        if let Some(pe) = level.entities.map.get_mut(&p) {
            pe.data = EntityData::End(EndEntity::Part { owner: id, index: pe_index(&pe.data) });
        }
    }
    e.data = EntityData::End(EndEntity::Dragon(Box::new(d)));
    level.entities.insert(e)
}

fn pe_index(d: &EntityData) -> u8 {
    match d {
        EntityData::End(EndEntity::Part { index, .. }) => *index,
        _ => 0,
    }
}

/// Blocs que le dragon ne détruit pas (tag `dragon_immune` 1.16.5).
pub fn dragon_immune(name: &str) -> bool {
    matches!(
        name,
        "barrier"
            | "bedrock"
            | "end_portal"
            | "end_portal_frame"
            | "end_gateway"
            | "command_block"
            | "repeating_command_block"
            | "chain_command_block"
            | "structure_block"
            | "jigsaw"
            | "moving_piston"
            | "obsidian"
            | "crying_obsidian"
            | "end_stone"
            | "iron_bars"
            | "respawn_anchor"
    )
}

/// `destroyBlocksInAABB` : vrai si un bloc non détruit a été traversé (ralentissement).
fn destroy_blocks(level: &mut Level, bb: &Aabb) -> bool {
    let (i, j, k) = (bb.min.x.floor() as i32, bb.min.y.floor() as i32, bb.min.z.floor() as i32);
    let (l, i1, j1) = (bb.max.x.floor() as i32, bb.max.y.floor() as i32, bb.max.z.floor() as i32);
    let mut blocked = false;
    let mut destroyed = false;
    let r = registry();
    for x in i..=l {
        for y in j..=i1 {
            for z in k..=j1 {
                let p = BlockPos::new(x, y, z);
                if !p.in_height() || !level.is_loaded(p) {
                    continue;
                }
                let s = level.get(p);
                if r.is_air(s) || crate::block_info::info(s).kind == crate::block_info::Kind::Fire {
                    continue;
                }
                if level.rules.mob_griefing && !dragon_immune(r.block_of(s).name.as_str()) {
                    let after = crate::blocks::state_after_removal(level, p, s);
                    destroyed = level.set_block(p, after, UPDATE_NEIGHBORS) || destroyed;
                } else {
                    blocked = true;
                }
            }
        }
    }
    if destroyed {
        // Évènement 2008 : explosion sur un bloc aléatoire de la zone.
        let p = BlockPos::new(i + level.rng.next_int(l - i + 1), j + level.rng.next_int(i1 - j + 1), k + level.rng.next_int(j1 - k + 1));
        level.broadcast(
            p.chunk(),
            None,
            S2C::Particles { kind: ParticleKind::Explosion, pos: p.center(), spread: Vec3::ZERO, speed: 0.0, count: 1 },
        );
    }
    blocked
}

fn part_bb(d: &Dragon, i: usize) -> Aabb {
    let (w, h) = PART_SIZES[i];
    Aabb::for_entity(d.part_pos[i], w, h)
}

/// Joueurs vivants ciblables (`EntityPredicates.CAN_AI_TARGET`) dans `bb`.
fn players_in(level: &Level, bb: &Aabb) -> Vec<PlayerInfo> {
    level.players.iter().filter(|p| p.targetable() && p.aabb().intersects(bb)).cloned().collect()
}

fn mobs_in(others: &FxHashMap<EntityId, Entity>, bb: &Aabb) -> Vec<EntityId> {
    let mut v: Vec<EntityId> = others
        .iter()
        .filter(|(_, o)| !o.removed && matches!(&o.data, EntityData::Mob(m) if !m.is_dead() && !m.kind.is_projectile()))
        .filter(|(_, o)| o.aabb().intersects(bb))
        .map(|(id, _)| *id)
        .collect();
    v.sort_unstable();
    v
}

/// `collideWithEntities` : les ailes repoussent (et blessent de 5 hors perchage).
fn collide_with(level: &mut Level, e: &Entity, d: &Dragon, others: &mut FxHashMap<EntityId, Entity>, bb: &Aabb) {
    let body = part_bb(d, 2).center();
    let push = |x: f64, z: f64| {
        let d2 = x - body.x;
        let d3 = z - body.z;
        let d4 = (d2 * d2 + d3 * d3).max(0.1);
        DVec3::new(d2 / d4 * 4.0, 0.2f32 as f64, d3 / d4 * 4.0)
    };
    let hurt = !d.phase.stationary();
    for p in players_in(level, bb) {
        level.player_effects.push(PlayerEffect::Push { target: p.id, vel: push(p.pos.x, p.pos.z) });
        if hurt {
            level.player_effects.push(PlayerEffect::Hurt {
                target: p.id,
                amount: 5.0,
                cause: DamageCause::Mob,
                from: Some(e.pos),
                scaled: true,
                fire_ticks: 0,
            });
        }
    }
    for id in mobs_in(others, bb) {
        let Some(o) = others.get_mut(&id) else { continue };
        o.vel += push(o.pos.x, o.pos.z);
        o.moved = true;
        if hurt {
            crate::mob::hurt_entity(level, o, 5.0, Src::Mob { id: e.id, pos: e.pos });
        }
    }
}

/// `attackEntitiesInList` : la tête et le cou infligent 10.
fn attack_in(level: &mut Level, e: &Entity, others: &mut FxHashMap<EntityId, Entity>, bb: &Aabb) {
    for p in players_in(level, bb) {
        level.player_effects.push(PlayerEffect::Hurt {
            target: p.id,
            amount: 10.0,
            cause: DamageCause::Mob,
            from: Some(e.pos),
            scaled: true,
            fire_ticks: 0,
        });
    }
    for id in mobs_in(others, bb) {
        if let Some(o) = others.get_mut(&id) {
            crate::mob::hurt_entity(level, o, 10.0, Src::Mob { id: e.id, pos: e.pos });
        }
    }
}

/// `updateDragonEnderCrystal` : soin de 1 PV tous les 10 ticks par le cristal le plus proche (32 blocs).
fn update_crystal(level: &mut Level, e: &Entity, d: &mut Dragon, others: &FxHashMap<EntityId, Entity>) {
    if let Some(cid) = d.closest_crystal {
        let alive = others.get(&cid).map(|o| !o.removed && matches!(&o.data, EntityData::End(EndEntity::Crystal(_)))).unwrap_or(false);
        if !alive {
            d.closest_crystal = None;
        } else if e.ticks.is_multiple_of(10) && d.health < MAX_HEALTH {
            d.health += 1.0;
        }
    }
    if level.rng.next_int(10) == 0 {
        let area = e.aabb().inflate(32.0, 32.0, 32.0);
        let mut best: Option<(f64, EntityId)> = None;
        let mut ids: Vec<(&EntityId, &Entity)> = others.iter().collect();
        ids.sort_unstable_by_key(|(id, _)| **id);
        for (id, o) in ids {
            if o.removed || !matches!(&o.data, EntityData::End(EndEntity::Crystal(_))) || !o.aabb().intersects(&area) {
                continue;
            }
            let d1 = o.pos.distance_squared(e.pos);
            if best.map(|b| d1 < b.0).unwrap_or(true) {
                best = Some((d1, *id));
            }
        }
        d.closest_crystal = best.map(|b| b.1);
    }
}

fn dragon_update(level: &mut Level, d: &Dragon) {
    if let Some(f) = level.end_fight.as_mut() {
        f.dragon_update(d.uuid, d.health / MAX_HEALTH);
    }
}

/// Son « global » (évènement 1028 diffusé) : joué à 2 blocs du joueur dans la direction du dragon.
fn broadcast_sound(level: &mut Level, pos: DVec3, name: &str, volume: f32) {
    let players: Vec<(EntityId, DVec3)> = level.players.iter().map(|p| (p.id, p.pos)).collect();
    for (id, p) in players {
        let dir = (pos - p).normalize_or_zero();
        let at = p + dir * 2.0;
        level.player_effects.push(PlayerEffect::Message {
            target: id,
            msg: S2C::Sound { name: name.to_string(), pos: at, volume, pitch: 1.0, category: SoundCategory::Hostile },
        });
    }
}

/// `onDeathUpdate` : montée lente, rotation, XP par paquets, puis portail/œuf/passerelle.
fn on_death_update(level: &mut Level, e: &mut Entity, d: &mut Dragon) {
    dragon_update(level, d);
    d.death_ticks += 1;
    let loot = level.rules.do_entity_drops;
    let first = level.end_fight.as_ref().map(|f| !f.previously_killed).unwrap_or(false);
    let i: i32 = if first { 12000 } else { 500 };
    if d.death_ticks > 150 && d.death_ticks % 5 == 0 && loot {
        level.entities.spawn_xp(e.pos, (i as f32 * 0.08).floor() as u32);
    }
    if d.death_ticks == 1 {
        broadcast_sound(level, e.pos, "entity.ender_dragon.death", 1.0);
    }
    e.pos.y += 0.1f32 as f64;
    e.yaw += 20.0;
    if d.death_ticks == 200 {
        if loot {
            level.entities.spawn_xp(e.pos, (i as f32 * 0.2).floor() as u32);
        }
        if let Some(mut f) = level.end_fight.take() {
            f.process_dragon_death(level, d.uuid);
            level.end_fight = Some(f);
        }
        e.removed = true;
    }
}

/// Tick du dragon (`LivingEntity.baseTick` + `EnderDragonEntity.livingTick`).
pub fn tick(level: &mut Level, e: &mut Entity, d: &mut Dragon, others: &mut FxHashMap<EntityId, Entity>) {
    if !d.phase_set {
        let mut c = Ctx { level, e, d, removed_clouds: Vec::new() };
        let p = c.d.phase;
        phase::set_phase(&mut c, p);
    }
    d.hurt_time = (d.hurt_time - 1).max(0);
    d.hurt_resistant = (d.hurt_resistant - 1).max(0);
    if d.is_dead() {
        on_death_update(level, e, d);
    }
    d.prev_anim_time = d.anim_time;
    if !d.is_dead() {
        update_crystal(level, e, d, others);
        let v = e.vel;
        let mut f9 = 0.2 / ((v.x * v.x + v.z * v.z).sqrt() as f32 * 10.0 + 1.0);
        f9 *= 2f64.powf(v.y) as f32;
        if d.phase.stationary() {
            d.anim_time += 0.1;
        } else if d.slowed {
            d.anim_time += f9 * 0.5;
        } else {
            d.anim_time += f9;
        }
        e.yaw = wrap_degf(e.yaw);
        if d.ring_index < 0 {
            for r in d.ring.iter_mut() {
                *r = [e.yaw as f64, e.pos.y];
            }
        }
        d.ring_index += 1;
        if d.ring_index == 64 {
            d.ring_index = 0;
        }
        d.ring[d.ring_index as usize] = [e.yaw as f64, e.pos.y];
        let removed = {
            let mut c = Ctx { level, e, d, removed_clouds: Vec::new() };
            let before = c.d.phase;
            phase::server_tick(&mut c);
            if c.d.phase != before {
                phase::server_tick(&mut c);
            }
            if let Some(t) = phase::target_location(&c) {
                fly_towards(&mut c, t);
            }
            c.removed_clouds
        };
        remove_clouds(others, &removed);
        place_parts(level, e, d, others);
        dragon_update(level, d);
    }
    sync_parts(level, e, d, others);
    let meta = d.meta();
    if d.sent_meta.as_ref() != Some(&meta) {
        if d.sent_meta.is_some() {
            level.broadcast(e.chunk(), None, S2C::EntityMeta { id: e.id, meta: meta.clone() });
        }
        d.sent_meta = Some(meta);
    }
}

fn remove_clouds(others: &mut FxHashMap<EntityId, Entity>, ids: &[EntityId]) {
    for id in ids {
        if let Some(o) = others.get_mut(id) {
            o.removed = true;
        }
    }
}

/// Vol vers la cible de la phase (`livingTick`, branche serveur).
fn fly_towards(c: &mut Ctx, t: DVec3) {
    let e = &mut *c.e;
    let d8 = t.x - e.pos.x;
    let mut d9 = t.y - e.pos.y;
    let d10 = t.z - e.pos.z;
    let d3 = d8 * d8 + d9 * d9 + d10 * d10;
    let f5 = c.d.phase.max_rise_or_fall() as f64;
    let d4 = (d8 * d8 + d10 * d10).sqrt();
    if d4 > 0.0 {
        d9 = (d9 / d4).clamp(-f5, f5);
    }
    e.vel.y += d9 * 0.01;
    e.yaw = wrap_degf(e.yaw);
    let d5 = wrap_deg(180.0 - d8.atan2(d10).to_degrees() - e.yaw as f64).clamp(-50.0, 50.0);
    let v1 = (t - e.pos).normalize_or_zero();
    let yr = e.yaw.to_radians();
    let v2 = DVec3::new(yr.sin() as f64, e.vel.y, -(yr.cos() as f64)).normalize_or_zero();
    let f6 = ((v2.dot(v1) as f32 + 0.5) / 1.5).max(0.0);
    let yf = phase::yaw_factor(c);
    let e = &mut *c.e;
    c.d.yaw_speed *= 0.8;
    c.d.yaw_speed = (c.d.yaw_speed as f64 + d5 * yf as f64) as f32;
    e.yaw += c.d.yaw_speed * 0.1;
    let f7 = (2.0 / (d3 + 1.0)) as f32;
    let speed = 0.06 * (f6 * f7 + (1.0 - f7));
    // `moveRelative(speed, (0, 0, -1))`.
    let r = e.yaw.to_radians();
    e.vel += DVec3::new((speed * r.sin()) as f64, 0.0, -(speed * r.cos()) as f64);
    // `noClip` : aucun obstacle.
    if c.d.slowed {
        e.pos += e.vel * 0.8f32 as f64;
    } else {
        e.pos += e.vel;
    }
    let v3 = e.vel.normalize_or_zero();
    let d6 = 0.8 + 0.15 * (v3.dot(v2) + 1.0) / 2.0;
    e.vel *= DVec3::new(d6, 0.91f32 as f64, d6);
}

/// Placement des parties, contacts et destruction des blocs.
fn place_parts(level: &mut Level, e: &Entity, d: &mut Dragon, others: &mut FxHashMap<EntityId, Entity>) {
    let a5 = d.offsets(5);
    let f12 = ((a5[1] - d.offsets(10)[1]) as f32 * 10.0).to_radians();
    let f13 = f12.cos();
    let f1 = f12.sin();
    let f14 = e.yaw.to_radians();
    let f2 = f14.sin();
    let f15 = f14.cos();
    let at = |x: f32, y: f64, z: f32| e.pos + DVec3::new(x as f64, y, z as f64);
    d.part_pos[2] = at(f2 * 0.5, 0.0, -f15 * 0.5);
    d.part_pos[6] = at(f15 * 4.5, 2.0, f2 * 4.5);
    d.part_pos[7] = at(f15 * -4.5, 2.0, f2 * -4.5);
    if d.hurt_time == 0 {
        for w in [6, 7] {
            let bb = part_bb(d, w).inflate(4.0, 2.0, 4.0).offset(DVec3::new(0.0, -2.0, 0.0));
            collide_with(level, e, d, others, &bb);
        }
        for h in [0, 1] {
            let bb = part_bb(d, h).inflate(1.0, 1.0, 1.0);
            attack_in(level, e, others, &bb);
        }
    }
    let ya = f14 - d.yaw_speed * 0.01;
    let f3 = ya.sin();
    let f16 = ya.cos();
    let f4 = if d.phase.stationary() { -1.0 } else { (a5[1] - d.offsets(0)[1]) as f32 };
    d.part_pos[0] = at(f3 * 6.5 * f13, (f4 + f1 * 6.5) as f64, -f16 * 6.5 * f13);
    d.part_pos[1] = at(f3 * 5.5 * f13, (f4 + f1 * 5.5) as f64, -f16 * 5.5 * f13);
    for k in 0..3 {
        let a1 = d.offsets(12 + k * 2);
        let f17 = f14 + (wrap_deg(a1[0] - a5[0]) as f32).to_radians();
        let f18 = f17.sin();
        let f19 = f17.cos();
        let f21 = (k + 1) as f32 * 2.0;
        d.part_pos[3 + k as usize] =
            at(-(f2 * 1.5 + f18 * f21) * f13, a1[1] - a5[1] - ((f21 + 1.5) * f1) as f64 + 1.5, (f15 * 1.5 + f19 * f21) * f13);
    }
    let (b0, b1, b2) = (part_bb(d, 0), part_bb(d, 1), part_bb(d, 2));
    let s0 = destroy_blocks(level, &b0);
    let s1 = destroy_blocks(level, &b1);
    let s2 = destroy_blocks(level, &b2);
    d.slowed = s0 | s1 | s2;
}

/// Recopie les positions dans les entités-parties (recréées si absentes).
fn sync_parts(level: &mut Level, e: &Entity, d: &mut Dragon, others: &mut FxHashMap<EntityId, Entity>) {
    for i in 0..8 {
        let pid = d.parts[i];
        match others.get_mut(&pid) {
            Some(pe) if matches!(&pe.data, EntityData::End(EndEntity::Part { owner, .. }) if *owner == e.id) => {
                if pe.pos != d.part_pos[i] {
                    pe.pos = d.part_pos[i];
                    pe.moved = true;
                }
                pe.yaw = e.yaw;
            }
            _ => {
                if level.entities.map.contains_key(&pid) {
                    continue;
                }
                let mut pe =
                    Entities::new_entity(d.part_pos[i], DVec3::ZERO, EntityData::End(EndEntity::Part { owner: e.id, index: i as u8 }));
                d.parts[i] = pe.id;
                pe.yaw = e.yaw;
                level.entities.insert(pe);
            }
        }
    }
}

fn is_player_src(src: &Src) -> bool {
    matches!(src, Src::Player { .. } | Src::Arrow { by_player: true, .. } | Src::Fireball { by_player: true, .. })
}

/// `attackEntityPartFrom` : coup porté à une partie (`index`) du dragon `owner`.
pub fn hurt_part(level: &mut Level, map: &mut FxHashMap<EntityId, Entity>, owner: EntityId, index: u8, amount: f32, src: Src) -> bool {
    let Some(mut e) = map.remove(&owner) else { return false };
    let EntityData::End(EndEntity::Dragon(mut d)) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else {
        map.insert(owner, e);
        return false;
    };
    let r = hurt_dragon(level, &mut e, &mut d, index, amount, src, map);
    e.data = EntityData::End(EndEntity::Dragon(d));
    map.insert(owner, e);
    r
}

fn hurt_dragon(
    level: &mut Level,
    e: &mut Entity,
    d: &mut Dragon,
    index: u8,
    amount: f32,
    src: Src,
    map: &mut FxHashMap<EntityId, Entity>,
) -> bool {
    if d.phase == PhaseType::Dying {
        return false;
    }
    let arrow = matches!(src, Src::Arrow { .. });
    let mut damage = phase::modify_damage(d.phase, arrow, amount);
    if index != 0 {
        damage = damage / 4.0 + damage.min(1.0);
    }
    if damage < 0.01 {
        return false;
    }
    if is_player_src(&src) || matches!(src, Src::Explosion { .. }) {
        let f = d.health;
        attack_dragon_from(level, e, d, damage, src);
        let mut c = Ctx { level, e, d, removed_clouds: Vec::new() };
        if c.d.is_dead() && !c.d.phase.stationary() {
            c.d.health = 1.0;
            phase::set_phase(&mut c, PhaseType::Dying);
        }
        if c.d.phase.stationary() {
            c.d.sitting_damage = (c.d.sitting_damage as f32 + (f - c.d.health)) as i32;
            if c.d.sitting_damage as f32 > 0.25 * MAX_HEALTH {
                c.d.sitting_damage = 0;
                phase::set_phase(&mut c, PhaseType::Takeoff);
            }
        }
        let removed = c.removed_clouds;
        remove_clouds(map, &removed);
        dragon_update(level, d);
    }
    true
}

/// `LivingEntity.attackEntityFrom` appliqué au dragon (armure nulle, insensible au feu).
fn attack_dragon_from(level: &mut Level, e: &mut Entity, d: &mut Dragon, amount: f32, src: Src) {
    if d.is_dead() || matches!(src, Src::InFire | Src::OnFire | Src::Lava) {
        return;
    }
    let mut amount = amount;
    let full;
    if d.hurt_resistant > 10 {
        if amount <= d.last_damage {
            return;
        }
        let a = amount - d.last_damage;
        d.last_damage = amount;
        amount = a;
        full = false;
    } else {
        d.last_damage = amount;
        d.hurt_resistant = 20;
        d.hurt_time = 10;
        full = true;
    }
    d.health = (d.health - amount).max(0.0);
    let chunk = e.chunk();
    if full {
        level.broadcast(chunk, None, S2C::EntityEvent { id: e.id, event: EntityEvent::Hurt });
        let from = match src {
            Src::Player { pos, .. } | Src::Mob { pos, .. } => Some(pos),
            Src::Arrow { from, .. } => from,
            _ => None,
        };
        if let Some(a) = from {
            e.vel = crate::mob::knockback(e.vel, false, 0.4, a.x - e.pos.x, a.z - e.pos.z);
        }
    }
    let pitch = (level.rng.next_f32() - level.rng.next_f32()) * 0.2 + 1.0;
    if d.is_dead() {
        if full {
            level.play_sound(e.pos, "entity.ender_dragon.death", SoundCategory::Hostile, 5.0, pitch, None);
        }
    } else if full {
        level.play_sound(e.pos, "entity.ender_dragon.hurt", SoundCategory::Hostile, 5.0, pitch, None);
    }
}

/// `onCrystalDestroyed` côté dragon : 10 dégâts d'explosion à la tête si c'était son cristal de soin,
/// puis réaction de la phase (mitraillage du joueur responsable).
pub fn on_crystal_destroyed(
    level: &mut Level,
    map: &mut FxHashMap<EntityId, Entity>,
    crystal: EntityId,
    pos: DVec3,
    player: Option<EntityId>,
) {
    let dragon_id = map.iter().find(|(_, o)| matches!(&o.data, EntityData::End(EndEntity::Dragon(_))) && !o.removed).map(|(id, _)| *id);
    let Some(did) = dragon_id else { return };
    let pinfo = match player {
        Some(id) => level.players.iter().find(|p| p.id == id).cloned(),
        None => level
            .players
            .iter()
            .filter(|p| !p.dead && p.mode != GameMode::Spectator)
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
            .cloned(),
    };
    let healing =
        matches!(map.get(&did).map(|o| &o.data), Some(EntityData::End(EndEntity::Dragon(d))) if d.closest_crystal == Some(crystal));
    if healing {
        hurt_part(level, map, did, 0, 10.0, Src::Explosion { from: Some(pos) });
    }
    let Some(mut e) = map.remove(&did) else { return };
    if let EntityData::End(EndEntity::Dragon(mut d)) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) {
        let removed = {
            let mut c = Ctx { level, e: &mut e, d: &mut d, removed_clouds: Vec::new() };
            phase::on_crystal_destroyed(&mut c, pinfo);
            c.removed_clouds
        };
        e.data = EntityData::End(EndEntity::Dragon(d));
        remove_clouds(map, &removed);
    }
    map.insert(did, e);
}
