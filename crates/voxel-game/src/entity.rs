//! Entités serveur non-joueurs : objets au sol (`ItemEntity`), blocs qui tombent
//! (`FallingBlockEntity`), orbes d'expérience, mobs (`crate::mob`).
use crate::block_info::{info, Kind};
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::physics::{fluid_at, move_aabb, FluidKind};
use glam::DVec3;
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use voxel_core::{registry, Aabb, BlockGetter, BlockPos, BlockStateId, ChunkPos, ItemStack};
use voxel_net::{EntityId, EntityKind, EntityMeta, EntitySpawn};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// Identifiant d'entité unique (partagé par les joueurs et toutes les dimensions).
pub fn next_entity_id() -> EntityId {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Délai de ramassage « infini » vanilla.
pub const INFINITE_PICKUP_DELAY: i16 = 32767;
/// Durée de vie d'un objet au sol (5 min).
pub const ITEM_LIFETIME: i32 = 6000;

#[derive(Clone, Debug)]
pub enum EntityData {
    Item { stack: ItemStack, pickup_delay: i16, age: i32 },
    FallingBlock { state: BlockStateId, time: u32 },
    XpOrb { value: u16, age: i32 },
    Mob(Box<crate::mob::Mob>),
}

#[derive(Clone, Debug)]
pub struct Entity {
    pub id: EntityId,
    pub data: EntityData,
    pub pos: DVec3,
    pub vel: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
    pub removed: bool,
    pub ticks: u32,
    /// Position/rotation modifiées depuis la dernière diffusion.
    pub moved: bool,
    pub fall_distance: f32,
}

impl Entity {
    pub fn size(&self) -> (f64, f64) {
        match &self.data {
            EntityData::Item { .. } => (0.25, 0.25),
            EntityData::FallingBlock { .. } => (0.98, 0.98),
            EntityData::XpOrb { .. } => (0.5, 0.5),
            EntityData::Mob(m) => m.size(),
        }
    }
    pub fn aabb(&self) -> Aabb {
        let (w, h) = self.size();
        Aabb::for_entity(self.pos, w, h)
    }
    pub fn chunk(&self) -> ChunkPos {
        ChunkPos::from_world(self.pos)
    }
    /// Message d'apparition côté client.
    pub fn spawn_packet(&self) -> EntitySpawn {
        let (kind, meta) = match &self.data {
            EntityData::Item { stack, .. } => (EntityKind::Item { stack: stack.clone() }, EntityMeta::default()),
            EntityData::FallingBlock { state, .. } => (EntityKind::FallingBlock { state: *state }, EntityMeta::default()),
            EntityData::XpOrb { value, .. } => (EntityKind::ExperienceOrb { value: *value }, EntityMeta::default()),
            EntityData::Mob(m) => (EntityKind::Typed { type_name: m.kind.type_name().to_string() }, m.meta()),
        };
        EntitySpawn { id: self.id, kind, pos: self.pos, vel: self.vel, yaw: self.yaw, pitch: self.pitch, head_yaw: self.head_yaw, meta }
    }
}

#[derive(Default)]
pub struct Entities {
    pub map: FxHashMap<EntityId, Entity>,
    /// Identifiants retirés depuis la dernière diffusion.
    pub removed: Vec<EntityId>,
    /// Ramassages à animer (objet, collecteur, quantité).
    pub collected: Vec<(EntityId, EntityId, u8)>,
}

impl Entities {
    pub fn insert(&mut self, e: Entity) -> EntityId {
        let id = e.id;
        self.map.insert(id, e);
        id
    }
    pub fn new_entity(pos: DVec3, vel: DVec3, data: EntityData) -> Entity {
        Entity {
            id: next_entity_id(),
            data,
            pos,
            vel,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            on_ground: false,
            removed: false,
            ticks: 0,
            moved: true,
            fall_distance: 0.0,
        }
    }
    pub fn spawn_item(&mut self, pos: DVec3, vel: DVec3, stack: ItemStack, pickup_delay: i16) -> EntityId {
        let mut e = Self::new_entity(pos, vel, EntityData::Item { stack, pickup_delay, age: 0 });
        e.yaw = (e.id as f32 * 137.5) % 360.0;
        self.insert(e)
    }
    pub fn spawn_xp(&mut self, pos: DVec3, value: u32) {
        // ExperienceOrbEntity.getXPSplit : découpe en orbes de valeurs vanilla.
        let mut v = value;
        while v > 0 {
            let part = xp_split(v);
            v -= part;
            self.insert(Self::new_entity(pos, DVec3::new(0.0, 0.2, 0.0), EntityData::XpOrb { value: part as u16, age: 0 }));
        }
    }
    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        let e = self.map.remove(&id);
        if e.is_some() {
            self.removed.push(id);
        }
        e
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// `ExperienceOrbEntity.getXPSplit`.
pub fn xp_split(v: u32) -> u32 {
    for t in [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3] {
        if v >= t {
            return t;
        }
    }
    1
}

fn in_fluid(level: &Level, aabb: &Aabb, kind: FluidKind) -> bool {
    let bb = aabb.inflate(-0.001, -0.001, -0.001);
    for x in bb.min.x.floor() as i32..bb.max.x.ceil() as i32 {
        for y in bb.min.y.floor() as i32..bb.max.y.ceil() as i32 {
            for z in bb.min.z.floor() as i32..bb.max.z.ceil() as i32 {
                if let Some(f) = fluid_at(level, BlockPos::new(x, y, z)) {
                    if f.kind == kind {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Tick de toutes les entités du niveau.
pub fn tick_entities(level: &mut Level) {
    let mut map = std::mem::take(&mut level.entities.map);
    let mut ids: Vec<EntityId> = map.keys().copied().collect();
    ids.sort_unstable();
    for id in &ids {
        let Some(e) = map.get_mut(id) else { continue };
        if !level.chunks.contains_key(&e.chunk()) {
            continue; // chunk non chargé : figé
        }
        e.ticks += 1;
        let before = (e.pos, e.yaw, e.pitch);
        match &e.data {
            EntityData::Item { .. } => tick_item(level, e),
            EntityData::FallingBlock { .. } => tick_falling(level, e),
            EntityData::XpOrb { .. } => tick_orb(level, e),
            EntityData::Mob(_) => crate::mob::tick_mob(level, e),
        }
        if (e.pos - before.0).length_squared() > 1e-8 || e.yaw != before.1 || e.pitch != before.2 {
            e.moved = true;
        }
        if e.pos.y < -64.0 {
            e.removed = true;
        }
    }
    merge_items(&mut map);
    let dead: Vec<EntityId> = map.iter().filter(|(_, e)| e.removed).map(|(id, _)| *id).collect();
    for id in dead {
        if let Some(e) = map.remove(&id) {
            if let EntityData::Mob(m) = &e.data {
                crate::mob::on_mob_removed(level, &e, m);
            }
        }
        level.entities.removed.push(id);
    }
    // Entités créées pendant le tick.
    let spawned = std::mem::take(&mut level.entities.map);
    map.extend(spawned);
    level.entities.map = map;
}

fn tick_item(level: &mut Level, e: &mut Entity) {
    if let EntityData::Item { pickup_delay, .. } = &mut e.data {
        if *pickup_delay > 0 && *pickup_delay != INFINITE_PICKUP_DELAY {
            *pickup_delay -= 1;
        }
    }
    let aabb = e.aabb();
    if in_fluid(level, &aabb, FluidKind::Water) {
        e.vel = DVec3::new(e.vel.x * 0.99, e.vel.y + if e.vel.y < 0.06 { 5.0e-4 } else { 0.0 }, e.vel.z * 0.99);
    } else if in_fluid(level, &aabb, FluidKind::Lava) {
        e.vel = DVec3::new(e.vel.x * 0.95, e.vel.y + if e.vel.y < 0.06 { 5.0e-4 } else { 0.0 }, e.vel.z * 0.95);
        // Brûle dans la lave (sauf netherite non modélisé).
        e.removed = true;
        level.play_sound(e.pos, "entity.generic.burn", voxel_net::SoundCategory::Neutral, 0.4, 2.0, None);
    } else {
        e.vel.y -= 0.04;
    }
    let hmag = e.vel.x * e.vel.x + e.vel.z * e.vel.z;
    if !e.on_ground || hmag > 1.0e-5 || (e.ticks + e.id).is_multiple_of(4) {
        let o = move_aabb(level, &e.aabb(), e.vel, 0.0, e.on_ground);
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
        let mut f = 0.98;
        if e.on_ground {
            let below = BlockPos::from_vec(e.pos - DVec3::new(0.0, 1.0, 0.0));
            f = info(level.get(below)).slipperiness as f64 * 0.98;
        }
        e.vel = DVec3::new(e.vel.x * f, e.vel.y * 0.98, e.vel.z * f);
        if e.on_ground && e.vel.y < 0.0 {
            e.vel.y *= -0.5;
        }
    }
    if let EntityData::Item { age, .. } = &mut e.data {
        *age += 1;
        if *age >= ITEM_LIFETIME {
            e.removed = true;
        }
    }
}

/// Fusion des objets proches (`ItemEntity.searchForOtherItemsNearby`).
fn merge_items(map: &mut FxHashMap<EntityId, Entity>) {
    let mut cands: Vec<(EntityId, Aabb)> = map
        .iter()
        .filter(|(_, e)| !e.removed)
        .filter_map(|(id, e)| match &e.data {
            EntityData::Item { stack, pickup_delay, .. } => {
                let moving = (e.vel.x * e.vel.x + e.vel.z * e.vel.z) > 1e-5 || !e.on_ground;
                let every = if moving { 2 } else { 40 };
                (*pickup_delay != INFINITE_PICKUP_DELAY && stack.count < stack.max_stack() && e.ticks % every == 0)
                    .then(|| (*id, e.aabb().inflate(0.5, 0.0, 0.5)))
            }
            _ => None,
        })
        .collect();
    cands.sort_by_key(|c| c.0);
    for (id, area) in cands {
        let Some(EntityData::Item { stack: s0, .. }) = map.get(&id).map(|e| e.data.clone()) else { continue };
        if map.get(&id).map(|e| e.removed).unwrap_or(true) {
            continue;
        }
        let mut others: Vec<EntityId> = map
            .iter()
            .filter(|(oid, o)| **oid != id && !o.removed && o.aabb().intersects(&area))
            .filter(|(_, o)| matches!(&o.data, EntityData::Item { stack, pickup_delay, .. } if *pickup_delay != INFINITE_PICKUP_DELAY && stack.can_stack_with(&s0)))
            .map(|(oid, _)| *oid)
            .collect();
        others.sort_unstable();
        for oid in others {
            let (Some(a), Some(b)) = (map.get(&id).cloned(), map.get(&oid).cloned()) else { continue };
            let (EntityData::Item { stack: sa, pickup_delay: da, age: aa }, EntityData::Item { stack: sb, pickup_delay: db, age: ab }) =
                (&a.data, &b.data)
            else {
                continue;
            };
            if sa.count as u32 + sb.count as u32 > sa.max_stack() as u32 || a.removed || b.removed {
                continue;
            }
            // La plus petite pile rejoint la plus grande.
            let (keep, gone) = if sa.count >= sb.count { (id, oid) } else { (oid, id) };
            let total = sa.count + sb.count;
            let delay = (*da).max(*db);
            let age = (*aa).min(*ab);
            if let Some(k) = map.get_mut(&keep) {
                if let EntityData::Item { stack, pickup_delay, age: kage } = &mut k.data {
                    stack.count = total;
                    *pickup_delay = delay;
                    *kage = age;
                }
                k.moved = true;
            }
            if let Some(g) = map.get_mut(&gone) {
                g.removed = true;
            }
            if gone == id {
                break;
            }
        }
    }
}

/// `FallingBlock.canFallThrough`.
pub fn can_fall_through(state: BlockStateId) -> bool {
    let r = registry();
    r.is_air(state) || matches!(info(state).kind, Kind::Fire | Kind::Water | Kind::Lava) || info(state).replaceable
}

fn tick_falling(level: &mut Level, e: &mut Entity) {
    let EntityData::FallingBlock { state, time } = &mut e.data else { return };
    let state = *state;
    *time += 1;
    let t = *time;
    e.vel.y -= 0.04;
    let o = move_aabb(level, &e.aabb(), e.vel, 0.0, e.on_ground);
    e.pos += o.moved;
    e.on_ground = o.on_ground;
    let bp = BlockPos::from_vec(e.pos);
    if !e.on_ground {
        if (t > 100 && (bp.y < 1 || bp.y > 256)) || t > 600 {
            drop_falling_item(level, e, state);
            e.removed = true;
        }
    } else {
        e.vel *= DVec3::new(0.7, -0.5, 0.7);
        e.removed = true;
        let here = level.get(bp);
        let replaceable = can_fall_through(here);
        let below_falls = can_fall_through(level.get(bp.down()));
        if replaceable && !below_falls && crate::blocks::can_survive(level, state, bp) {
            level.set_block(bp, state, UPDATE_NEIGHBORS);
        } else {
            drop_falling_item(level, e, state);
        }
    }
    e.vel *= 0.98;
}

fn drop_falling_item(level: &mut Level, e: &Entity, state: BlockStateId) {
    if !level.rules.do_entity_drops {
        return;
    }
    let item = registry().block_to_item(registry().block_id_of(state));
    if item != 0 {
        level.entities.spawn_item(e.pos, DVec3::ZERO, ItemStack::new(item, 1), 10);
    }
}

fn tick_orb(level: &mut Level, e: &mut Entity) {
    e.vel.y -= 0.03;
    // Attraction vers le joueur le plus proche (8 blocs).
    let target = level
        .player_positions
        .iter()
        .map(|(_, p)| *p)
        .filter(|p| p.distance_squared(e.pos) < 64.0)
        .min_by(|a, b| a.distance_squared(e.pos).total_cmp(&b.distance_squared(e.pos)));
    if let Some(p) = target {
        let v = (p + DVec3::new(0.0, 0.81, 0.0) - e.pos) / 8.0;
        let d = v.length();
        let f = 1.0 - d;
        if f > 0.0 && d > 0.0 {
            e.vel += v.normalize() * f * f * 0.1;
        }
    }
    let o = move_aabb(level, &e.aabb(), e.vel, 0.0, e.on_ground);
    e.pos += o.moved;
    e.on_ground = o.on_ground;
    let mut f = 0.98;
    if e.on_ground {
        f = info(level.get(BlockPos::from_vec(e.pos - DVec3::new(0.0, 1.0, 0.0)))).slipperiness as f64 * 0.98;
    }
    e.vel = DVec3::new(e.vel.x * f, e.vel.y * 0.98, e.vel.z * f);
    if e.on_ground {
        e.vel.y *= -0.9;
    }
    if let EntityData::XpOrb { age, .. } = &mut e.data {
        *age += 1;
        if *age >= 6000 {
            e.removed = true;
        }
    }
}

/// Fait tomber un bloc (sable, gravier) en entité.
pub fn start_falling(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    let e = Entities::new_entity(
        DVec3::new(pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5),
        DVec3::ZERO,
        EntityData::FallingBlock { state, time: 0 },
    );
    level.set_block(pos, voxel_core::registry::AIR, UPDATE_NEIGHBORS);
    level.entities.insert(e);
}
