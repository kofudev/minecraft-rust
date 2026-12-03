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
    Item {
        stack: ItemStack,
        pickup_delay: i16,
        age: i32,
    },
    FallingBlock {
        state: BlockStateId,
        time: u32,
    },
    XpOrb {
        value: u16,
        age: i32,
    },
    Mob(Box<crate::mob::Mob>),
    Arrow(Box<crate::projectile::Arrow>),
    /// Projectile lancé (boule de neige, œuf, perle d'ender, flotteur), `throwable.rs`.
    Thrown(Box<crate::throwable::Thrown>),
    /// TNT amorcée (`TNTEntity`), mèche en ticks.
    Tnt {
        fuse: i32,
    },
    /// Entités de l'End (dragon et parties, cristaux, boules de feu du dragon, nuages), `crate::end`.
    End(crate::end::EndEntity),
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
    /// Ticks restants pendant lesquels un mouvement récent doit être diffusé aux joueurs éloignés.
    pub move_ticks: u8,
}

impl Entity {
    pub fn size(&self) -> (f64, f64) {
        match &self.data {
            EntityData::Item { .. } => (0.25, 0.25),
            EntityData::FallingBlock { .. } => (0.98, 0.98),
            EntityData::XpOrb { .. } => (0.5, 0.5),
            EntityData::Mob(m) => m.size(),
            EntityData::Arrow(_) => (0.5, 0.5),
            EntityData::Thrown(_) => (0.25, 0.25),
            EntityData::Tnt { .. } => (0.98, 0.98),
            EntityData::End(x) => x.size(),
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
            EntityData::Arrow(_) => (EntityKind::Typed { type_name: "arrow".to_string() }, EntityMeta::default()),
            EntityData::Thrown(t) => (EntityKind::Typed { type_name: t.kind.type_name().to_string() }, EntityMeta::default()),
            // Mèche restante dans `variant`.
            EntityData::Tnt { fuse } => {
                (EntityKind::Typed { type_name: "tnt".to_string() }, EntityMeta { variant: (*fuse).max(0) as u32, ..Default::default() })
            }
            EntityData::End(x) => x.spawn_kind(),
        };
        EntitySpawn { id: self.id, kind, pos: self.pos, vel: self.vel, yaw: self.yaw, pitch: self.pitch, head_yaw: self.head_yaw, meta }
    }
    /// Équipement visible à envoyer après l'apparition (vide si aucun).
    pub fn equipment(&self) -> Vec<(u8, ItemStack)> {
        match &self.data {
            EntityData::Mob(m) => m.equipment(),
            _ => Vec::new(),
        }
    }
    /// Portée de suivi réseau (`trackingRange` vanilla, en blocs).
    pub fn tracking_range(&self) -> f64 {
        match &self.data {
            EntityData::Mob(m) if m.kind.hostile() => 128.0,
            EntityData::Mob(_) => 160.0,
            EntityData::Arrow(_) | EntityData::Thrown(_) => 64.0,
            EntityData::Item { .. } | EntityData::XpOrb { .. } => 96.0,
            EntityData::FallingBlock { .. } | EntityData::Tnt { .. } => 160.0,
            EntityData::End(x) => x.tracking_range(),
        }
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
            move_ticks: 0,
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

/// Tick de toutes les entités du niveau. Chaque entité est sortie de la carte pendant son tick
/// (les autres restent accessibles : collisions de mobs, flèches, explosions).
pub fn tick_entities(level: &mut Level) {
    let mut map = std::mem::take(&mut level.entities.map);
    let mut ids: Vec<EntityId> = map.keys().copied().collect();
    ids.sort_unstable();
    for id in &ids {
        let Some(mut e) = map.remove(id) else { continue };
        if e.removed || !level.chunks.contains_key(&e.chunk()) {
            map.insert(*id, e); // chunk non chargé : figé
            continue;
        }
        e.ticks += 1;
        let before = (e.pos, e.yaw, e.pitch, e.head_yaw);
        match &e.data {
            EntityData::Item { .. } => tick_item(level, &mut e),
            EntityData::FallingBlock { .. } => tick_falling(level, &mut e),
            EntityData::XpOrb { .. } => tick_orb(level, &mut e),
            EntityData::Mob(_) => crate::mob::tick_mob(level, &mut e, &mut map),
            EntityData::Arrow(_) => crate::projectile::tick_arrow(level, &mut e, &mut map),
            EntityData::Thrown(_) => crate::throwable::tick_thrown(level, &mut e, &mut map),
            EntityData::Tnt { .. } => crate::explosion::tick_tnt(level, &mut e, &mut map),
            EntityData::End(_) => crate::end::tick(level, &mut e, &mut map),
        }
        if (e.pos - before.0).length_squared() > 1e-8 || e.yaw != before.1 || e.pitch != before.2 || e.head_yaw != before.3 {
            e.moved = true;
        }
        if e.moved {
            e.move_ticks = 3;
        }
        if e.pos.y < -64.0 && !matches!(e.data, EntityData::Mob(_) | EntityData::End(crate::end::EndEntity::Dragon(_))) {
            e.removed = true;
        }
        map.insert(*id, e);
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
            // `AnvilBlock.onEndFalling` : événement 1031.
            if crate::anvil::is_anvil(registry().block_of(state).name.as_str()) {
                let pitch = level.rng.next_f32() * 0.1 + 0.9;
                level.play_sound(bp.center(), "block.anvil.land", voxel_net::SoundCategory::Blocks, 0.3, pitch, None);
            }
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

// ------------------------------------------------------------------ persistance

/// Version du format interne des entités de chunk.
pub const ENTITY_FORMAT_VERSION: u32 = 1;
/// Borne de sûreté sur le nombre d'entités chargées par chunk.
const MAX_SAVED_PER_CHUNK: usize = 1024;

/// Entité sauvegardée (JSON versionné, champs optionnels pour la compatibilité).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SavedEntity {
    pub kind: String,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub fall_distance: f32,
    pub item: Option<ItemStack>,
    pub pickup_delay: i16,
    pub age: i32,
    pub xp: u16,
    pub mob: Option<SavedMob>,
    pub arrow: Option<SavedArrow>,
    /// Dragon de l'Ender, cristal de l'End.
    pub end: Option<crate::end::SavedEnd>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SavedMob {
    pub health: f32,
    pub age: i32,
    pub color: u8,
    pub sheared: bool,
    pub persistent: bool,
    pub custom_name: Option<String>,
    pub fire_ticks: i32,
    pub air: i32,
    pub egg_timer: i32,
    pub can_break_doors: bool,
    pub carried: Option<BlockStateId>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SavedArrow {
    pub damage: f64,
    pub in_ground: Option<(BlockPos, BlockStateId)>,
    pub ticks_in_ground: u32,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ChunkEntities {
    pub version: u32,
    pub entities: Vec<SavedEntity>,
}

fn save_one(e: &Entity) -> Option<SavedEntity> {
    if e.removed {
        return None;
    }
    let mut s = SavedEntity {
        pos: e.pos.to_array(),
        vel: e.vel.to_array(),
        yaw: e.yaw,
        pitch: e.pitch,
        fall_distance: e.fall_distance,
        ..Default::default()
    };
    match &e.data {
        EntityData::Item { stack, pickup_delay, age } => {
            s.kind = "item".into();
            s.item = Some(stack.clone());
            s.pickup_delay = *pickup_delay;
            s.age = *age;
        }
        EntityData::XpOrb { value, age } => {
            s.kind = "experience_orb".into();
            s.xp = *value;
            s.age = *age;
        }
        EntityData::Mob(m) => {
            if m.is_dead() {
                return None;
            }
            s.kind = m.kind.type_name().into();
            s.mob = Some(SavedMob {
                health: m.health,
                age: m.age,
                color: m.color,
                sheared: m.sheared,
                persistent: m.persistent,
                custom_name: m.custom_name.clone(),
                fire_ticks: m.fire_ticks,
                air: m.air,
                egg_timer: m.egg_timer,
                can_break_doors: m.can_break_doors,
                carried: m.carried,
            });
        }
        EntityData::Arrow(a) => {
            s.kind = "arrow".into();
            s.arrow = Some(SavedArrow { damage: a.damage, in_ground: a.in_ground, ticks_in_ground: a.ticks_in_ground });
        }
        EntityData::Tnt { fuse } => {
            s.kind = "tnt".into();
            s.age = *fuse;
        }
        EntityData::End(x) => {
            let (kind, data) = crate::end::save(x)?;
            s.kind = kind;
            s.end = Some(data);
        }
        // Projectiles lancés : éphémères, non sauvegardés.
        EntityData::FallingBlock { .. } | EntityData::Thrown(_) => return None,
    }
    Some(s)
}

/// Entités sérialisées par chunk (JSON `ChunkEntities`), pour les chunks donnés.
pub fn save_chunk_entities(level: &Level, chunks: &rustc_hash::FxHashSet<ChunkPos>) -> FxHashMap<ChunkPos, Vec<u8>> {
    let mut by: FxHashMap<ChunkPos, Vec<SavedEntity>> = FxHashMap::default();
    let mut ids: Vec<&EntityId> = level.entities.map.keys().collect();
    ids.sort_unstable();
    for id in ids {
        let e = &level.entities.map[id];
        let c = e.chunk();
        if !chunks.contains(&c) {
            continue;
        }
        if let Some(s) = save_one(e) {
            by.entry(c).or_default().push(s);
        }
    }
    by.into_iter()
        .map(|(c, v)| (c, serde_json::to_vec(&ChunkEntities { version: ENTITY_FORMAT_VERSION, entities: v }).unwrap_or_default()))
        .collect()
}

fn finite(v: [f64; 3]) -> bool {
    v.iter().all(|x| x.is_finite() && x.abs() < 3.0e7)
}

/// Recharge les entités d'un chunk (données externes : tout est validé, rien ne panique).
/// Renvoie le nombre d'entités créées.
pub fn load_chunk_entities(level: &mut Level, data: &[u8]) -> usize {
    let Ok(ce) = serde_json::from_slice::<ChunkEntities>(data) else {
        log::error!("entités de chunk illisibles : ignorées");
        return 0;
    };
    if ce.version > ENTITY_FORMAT_VERSION {
        log::error!("format d'entités {} plus récent : ignoré", ce.version);
        return 0;
    }
    let mut n = 0;
    for s in ce.entities.into_iter().take(MAX_SAVED_PER_CHUNK) {
        if !finite(s.pos) || !finite(s.vel) {
            continue;
        }
        let pos = DVec3::from_array(s.pos);
        let vel = DVec3::from_array(s.vel).clamp(DVec3::splat(-10.0), DVec3::splat(10.0));
        let data = match s.kind.as_str() {
            "item" => match s.item {
                Some(st) if !st.is_empty() && registry().item(st.item).is_some() && st.count <= st.max_stack().max(1) => {
                    EntityData::Item { stack: st, pickup_delay: s.pickup_delay, age: s.age.clamp(-32768, ITEM_LIFETIME) }
                }
                _ => continue,
            },
            "tnt" => EntityData::Tnt { fuse: s.age.clamp(0, 32767) },
            "experience_orb" => EntityData::XpOrb { value: s.xp.max(1), age: s.age.clamp(0, 6000) },
            "arrow" => {
                let a = s.arrow.unwrap_or_default();
                EntityData::Arrow(Box::new(crate::projectile::Arrow {
                    shooter: None,
                    origin: pos,
                    by_player: false,
                    damage: if a.damage.is_finite() { a.damage.clamp(0.0, 100.0) } else { 2.0 },
                    in_ground: a.in_ground.filter(|(_, st)| (*st as usize) < registry().state_count()),
                    ticks_in_ground: a.ticks_in_ground.min(1200),
                    ticks_in_air: 0,
                    crit: false,
                    ..Default::default()
                }))
            }
            "end_crystal" | "ender_dragon" => {
                let yaw = if s.yaw.is_finite() { s.yaw } else { 0.0 };
                if crate::end::load(level, &s.kind, s.end, pos, yaw).is_some() {
                    n += 1;
                }
                continue;
            }
            name => {
                let Some(kind) = crate::mob::MobKind::from_name(name) else { continue };
                let sm = s.mob.unwrap_or_default();
                let mut m = crate::mob::Mob::new(kind);
                if sm.health.is_finite() && sm.health > 0.0 {
                    m.health = sm.health.min(m.max_health);
                }
                m.age = sm.age;
                m.color = sm.color & 15;
                m.sheared = sm.sheared;
                m.persistent = sm.persistent;
                m.custom_name = sm.custom_name.map(|mut n| {
                    n.truncate(64);
                    n
                });
                m.fire_ticks = sm.fire_ticks.clamp(-1, 32767);
                m.air = sm.air.clamp(-20, 300);
                if sm.egg_timer > 0 {
                    m.egg_timer = sm.egg_timer;
                }
                m.can_break_doors = sm.can_break_doors;
                m.carried = sm.carried.filter(|b| (*b as usize) < registry().state_count() && *b != 0);
                EntityData::Mob(Box::new(m))
            }
        };
        let mut e = Entities::new_entity(pos, vel, data);
        e.yaw = if s.yaw.is_finite() { s.yaw } else { 0.0 };
        e.pitch = if s.pitch.is_finite() { s.pitch.clamp(-90.0, 90.0) } else { 0.0 };
        e.head_yaw = e.yaw;
        e.fall_distance = if s.fall_distance.is_finite() { s.fall_distance.clamp(0.0, 1024.0) } else { 0.0 };
        level.entities.insert(e);
        n += 1;
    }
    n
}
