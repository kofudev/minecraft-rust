//! Monde serveur d'une dimension : chunks chargés, modifications suivies (diffusion aux clients),
//! lumière (`voxel_world::light`), entités de bloc, ticks programmés et aléatoires, entités.
use crate::block_info::{info, Kind};
use crate::entity::Entities;
use crate::rng::Rng;
use crate::{blocks, loot};
use glam::{DVec3, Vec3};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxel_core::block_entity::{ContainerKind, FurnaceKind};
use voxel_core::chunk::ChunkStatus;
use voxel_core::{
    registry, BlockEntity, BlockGetter, BlockId, BlockPos, BlockStateId, Chunk, ChunkPos, Difficulty, Dimension, ItemStack, SectionPos,
};
use voxel_net::{EntityId, ParticleKind, SoundCategory, S2C};
use voxel_world::LightWorld;

/// Drapeau : notifier les voisins (mises à jour de forme, blocs détachés...).
pub const UPDATE_NEIGHBORS: u8 = 1;

/// Borne de la file de ticks programmés (fluides/redstone) : au-delà, les nouveaux ticks sont ignorés.
pub const MAX_SCHEDULED: usize = 1_000_000;

/// Message à diffuser aux joueurs qui voient `chunk`.
#[derive(Clone, Debug, PartialEq)]
pub struct Broadcast {
    pub chunk: ChunkPos,
    /// Joueur à exclure (souvent l'auteur de l'action, qui l'a déjà prédit).
    pub exclude: Option<EntityId>,
    pub msg: S2C,
}

/// Règles de jeu simples (`/gamerule`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameRules {
    pub do_daylight_cycle: bool,
    pub do_fire_tick: bool,
    pub do_mob_spawning: bool,
    pub keep_inventory: bool,
    pub natural_regeneration: bool,
    pub mob_griefing: bool,
    pub do_tile_drops: bool,
    pub do_entity_drops: bool,
    pub random_tick_speed: u32,
}

impl Default for GameRules {
    fn default() -> Self {
        Self {
            do_daylight_cycle: true,
            do_fire_tick: true,
            do_mob_spawning: true,
            keep_inventory: false,
            natural_regeneration: true,
            mob_griefing: true,
            do_tile_drops: true,
            do_entity_drops: true,
            random_tick_speed: 3,
        }
    }
}

pub struct Level {
    pub dimension: Dimension,
    pub chunks: FxHashMap<ChunkPos, Box<Chunk>>,
    pub entities: Entities,
    /// Messages à diffuser (sons, particules, évènements...).
    pub events: Vec<Broadcast>,
    changed: Vec<BlockPos>,
    /// Sections dont la lumière a changé.
    pub light_dirty: FxHashSet<SectionPos>,
    /// Entités de bloc modifiées (fenêtres ouvertes à rafraîchir).
    pub be_dirty: FxHashSet<BlockPos>,
    scheduled: BTreeMap<(u64, u64), (BlockPos, BlockId)>,
    scheduled_set: FxHashSet<(BlockPos, BlockId)>,
    sched_seq: u64,
    /// Âge du monde (ticks).
    pub time: u64,
    /// Heure du jour (0..24000 modulo).
    pub day_time: u64,
    pub rng: Rng,
    pub rules: GameRules,
    pub difficulty: Difficulty,
    pub raining: bool,
    depth: u32,
    /// Objets d'XP à faire apparaître (position, valeur).
    pub xp_drops: Vec<(DVec3, u32)>,
    /// Positions des joueurs présents (mise à jour par le serveur avant `tick`).
    pub player_positions: Vec<(EntityId, DVec3)>,
    /// État redstone (torches grillées, évènements de pistons...).
    pub redstone: crate::redstone::RedstoneState,
    /// Joueurs vus par l'IA des mobs (rempli par le serveur avant `tick`).
    pub players: Vec<crate::mob::PlayerInfo>,
    /// Effets à appliquer aux joueurs après le tick (`mob::apply_player_effects`).
    pub player_effects: Vec<crate::mob::PlayerEffect>,
    /// État des mobs (apparition, budget de navigation).
    pub mobs: crate::spawn::MobWorldState,
    /// Index des blocs portail du Nether (POI).
    pub portals: crate::portal::PortalIndex,
    /// Garde externe (plugins serveur) consultée avant qu'un joueur casse ou pose un bloc.
    pub block_guard: Option<Box<dyn BlockGuard>>,
    /// Combat contre le dragon (End uniquement, `DragonFightManager`).
    pub end_fight: Option<Box<crate::end::fight::DragonFight>>,
}

/// Décision externe sur la casse / la pose d'un bloc par un joueur (événements annulables des plugins).
pub trait BlockGuard: Send {
    /// `place` : pose de `state` en `pos` (sinon casse de `state`). Faux : action annulée.
    fn allow(&mut self, level: &mut Level, player: &crate::player::PlayerState, pos: BlockPos, state: BlockStateId, place: bool) -> bool;
}

impl Level {
    /// Consulte la garde (vrai si aucune). La garde est retirée pendant l'appel (pas de réentrance).
    pub fn guard_allows(&mut self, player: &crate::player::PlayerState, pos: BlockPos, state: BlockStateId, place: bool) -> bool {
        let Some(mut g) = self.block_guard.take() else { return true };
        let ok = g.allow(self, player, pos, state, place);
        if self.block_guard.is_none() {
            self.block_guard = Some(g);
        }
        ok
    }
}

impl Level {
    pub fn new(dimension: Dimension, seed: i64) -> Self {
        Self {
            dimension,
            chunks: FxHashMap::default(),
            entities: Entities::default(),
            events: Vec::new(),
            changed: Vec::new(),
            light_dirty: FxHashSet::default(),
            be_dirty: FxHashSet::default(),
            scheduled: BTreeMap::new(),
            scheduled_set: FxHashSet::default(),
            sched_seq: 0,
            time: 0,
            day_time: 0,
            rng: Rng::new(seed as u64 ^ dimension as u64),
            rules: GameRules::default(),
            difficulty: Difficulty::Normal,
            raining: false,
            depth: 0,
            xp_drops: Vec::new(),
            player_positions: Vec::new(),
            redstone: Default::default(),
            players: Vec::new(),
            player_effects: Vec::new(),
            mobs: crate::spawn::MobWorldState::default(),
            portals: Default::default(),
            block_guard: None,
            end_fight: (dimension == Dimension::End).then(|| Box::new(crate::end::fight::DragonFight::new(seed))),
        }
    }

    #[inline]
    pub fn is_loaded(&self, pos: BlockPos) -> bool {
        self.chunks.contains_key(&pos.chunk())
    }

    /// Place un état. Renvoie vrai si le bloc a changé.
    pub fn set_block(&mut self, pos: BlockPos, state: BlockStateId, flags: u8) -> bool {
        if !pos.in_height() || (state as usize) >= registry().state_count() {
            return false;
        }
        let Some(chunk) = self.chunks.get_mut(&pos.chunk()) else { return false };
        let old = chunk.set_at(pos, state);
        if old == state {
            return false;
        }
        let r = registry();
        let (ob, nb) = (r.block_id_of(old), r.block_id_of(state));
        if ob != nb {
            if chunk.block_entities.remove(&pos).is_some() {
                self.be_dirty.insert(pos);
            }
            if let Some(be) = default_block_entity(state) {
                chunk.block_entities.insert(pos, be);
                self.be_dirty.insert(pos);
            }
        }
        self.changed.push(pos);
        let secs = voxel_world::light::update_block(self, pos);
        self.light_dirty.extend(secs);
        if flags & UPDATE_NEIGHBORS != 0 {
            self.update_neighbors(pos, state);
        }
        // Fluides (onBlockAdded) et redstone (onBlockAdded / onReplaced / observateurs).
        crate::fluid::on_block_set(self, pos, old, state);
        crate::redstone::on_block_set(self, pos, old, state);
        crate::portal::on_block_set(self, pos, old, state);
        crate::fire::on_block_set(self, pos, old, state);
        true
    }

    /// Notifie les 6 voisins (`updatePostPlacement` + `neighborChanged`).
    pub fn update_neighbors(&mut self, pos: BlockPos, state: BlockStateId) {
        if self.depth > 512 {
            return;
        }
        self.depth += 1;
        for dir in voxel_core::Direction::ALL {
            let np = pos.relative(dir);
            if !np.in_height() || !self.is_loaded(np) {
                continue;
            }
            let ns = self.get(np);
            if registry().is_air(ns) {
                continue;
            }
            let new = blocks::update_shape(self, ns, np, dir.opposite(), state, pos);
            if new != ns {
                if registry().is_air(new) {
                    self.destroy_block(np, true, None);
                } else {
                    self.set_block(np, new, UPDATE_NEIGHBORS);
                }
            }
            let cur = self.get(np);
            blocks::neighbor_changed(self, np, cur, pos);
        }
        self.depth -= 1;
    }

    /// Détruit un bloc (`World.destroyBlock`) : particules, son, objets (sans outil sauf `tool`).
    pub fn destroy_block(&mut self, pos: BlockPos, drops: bool, tool: Option<&ItemStack>) {
        let state = self.get(pos);
        if registry().is_air(state) {
            return;
        }
        // `World.destroyBlock` : pas d'événement 2001 (son/particules de casse) pour le feu.
        if info(state).kind != Kind::Fire {
            self.break_effects(pos, state, None);
        }
        if drops && self.rules.do_tile_drops {
            let empty = ItemStack::EMPTY;
            let t = tool.unwrap_or(&empty);
            let items = loot::block_drops(state, t, &mut self.rng);
            self.spawn_drops(pos, items);
            self.drop_container_contents(pos);
        }
        let fluid = blocks::state_after_removal(self, pos, state);
        self.set_block(pos, fluid, UPDATE_NEIGHBORS);
    }

    /// Fait apparaître des objets au centre du bloc (`Block.spawnAsEntity`).
    pub fn spawn_drops(&mut self, pos: BlockPos, items: Vec<ItemStack>) {
        for it in items {
            if it.is_empty() {
                continue;
            }
            let d = 0.25;
            let p = DVec3::new(
                pos.x as f64 + 0.5 + (self.rng.next_f64() - 0.5) * 2.0 * d,
                pos.y as f64 + 0.5 + (self.rng.next_f64() - 0.5) * 2.0 * d - 0.125,
                pos.z as f64 + 0.5 + (self.rng.next_f64() - 0.5) * 2.0 * d,
            );
            let vel = DVec3::new(self.rng.next_f64() * 0.2 - 0.1, 0.2, self.rng.next_f64() * 0.2 - 0.1);
            self.entities.spawn_item(p, vel, it, 10);
        }
    }

    /// Vide un conteneur détruit (coffre, four...).
    pub fn drop_container_contents(&mut self, pos: BlockPos) {
        let items: Vec<ItemStack> = match self.block_entity(pos) {
            Some(BlockEntity::Container { items, .. }) => items.clone(),
            Some(BlockEntity::Furnace { items, .. }) => items.to_vec(),
            Some(BlockEntity::Brewing { items, .. }) => items.to_vec(),
            _ => return,
        };
        for it in items {
            if it.is_empty() {
                continue;
            }
            // InventoryHelper.dropInventoryItems : piles fractionnées de 10 à 30.
            let mut it = it;
            while !it.is_empty() {
                let n = (self.rng.range(10, 30) as u8).min(it.count);
                let part = it.split(n);
                let p = pos.center();
                let vel = DVec3::new(self.rng.gaussian() * 0.05, self.rng.gaussian() * 0.05 + 0.2, self.rng.gaussian() * 0.05);
                self.entities.spawn_item(p, vel, part, 10);
            }
        }
    }

    /// Son de casse + particules (évènement 2001 vanilla).
    pub fn break_effects(&mut self, pos: BlockPos, state: BlockStateId, exclude: Option<EntityId>) {
        let s = info(state).sound;
        self.play_sound(pos.center(), s.break_sound, SoundCategory::Blocks, (s.volume + 1.0) / 2.0, s.pitch * 0.8, exclude);
        self.events.push(Broadcast {
            chunk: pos.chunk(),
            exclude,
            msg: S2C::Particles { kind: ParticleKind::Block(state), pos: pos.center(), spread: Vec3::splat(0.25), speed: 0.0, count: 32 },
        });
    }

    pub fn play_sound(&mut self, pos: DVec3, name: &str, category: SoundCategory, volume: f32, pitch: f32, exclude: Option<EntityId>) {
        self.events.push(Broadcast {
            chunk: ChunkPos::from_world(pos),
            exclude,
            msg: S2C::Sound { name: name.to_string(), pos, volume, pitch, category },
        });
    }

    pub fn broadcast(&mut self, chunk: ChunkPos, exclude: Option<EntityId>, msg: S2C) {
        self.events.push(Broadcast { chunk, exclude, msg });
    }

    /// Modifications de blocs depuis le dernier appel, groupées par chunk.
    pub fn take_block_changes(&mut self) -> Vec<(ChunkPos, Vec<(BlockPos, BlockStateId)>)> {
        if self.changed.is_empty() {
            return Vec::new();
        }
        let mut seen = FxHashSet::default();
        let mut by_chunk: FxHashMap<ChunkPos, Vec<(BlockPos, BlockStateId)>> = FxHashMap::default();
        let changed = std::mem::take(&mut self.changed);
        for p in changed.into_iter().rev() {
            if seen.insert(p) {
                let s = self.get(p);
                by_chunk.entry(p.chunk()).or_default().push((p, s));
            }
        }
        let mut v: Vec<_> = by_chunk.into_iter().collect();
        v.sort_by_key(|(c, _)| *c);
        v
    }

    // ---------------------------------------------------------------- entités de bloc

    pub fn block_entity(&self, pos: BlockPos) -> Option<&BlockEntity> {
        self.chunks.get(&pos.chunk())?.block_entities.get(&pos)
    }
    /// Accès mutable (marque le chunk modifié et l'entité à resynchroniser).
    pub fn block_entity_mut(&mut self, pos: BlockPos) -> Option<&mut BlockEntity> {
        let c = self.chunks.get_mut(&pos.chunk())?;
        let be = c.block_entities.get_mut(&pos)?;
        c.dirty = true;
        self.be_dirty.insert(pos);
        Some(be)
    }
    pub fn set_block_entity(&mut self, pos: BlockPos, be: BlockEntity) {
        if let Some(c) = self.chunks.get_mut(&pos.chunk()) {
            c.block_entities.insert(pos, be);
            c.dirty = true;
            self.be_dirty.insert(pos);
        }
    }

    // ---------------------------------------------------------------- ticks programmés

    /// Nombre de ticks programmés en attente.
    pub fn pending_ticks(&self) -> usize {
        self.scheduled_set.len()
    }

    pub fn schedule_tick(&mut self, pos: BlockPos, delay: u32) {
        let block = registry().block_id_of(self.get(pos));
        if self.scheduled_set.len() >= MAX_SCHEDULED {
            return;
        }
        if self.scheduled_set.insert((pos, block)) {
            self.sched_seq += 1;
            self.scheduled.insert((self.time + delay.max(1) as u64, self.sched_seq), (pos, block));
        }
    }

    /// Avance d'un tick : ticks programmés, ticks aléatoires des chunks `ticking`, fours, entités.
    pub fn tick(&mut self, ticking: &FxHashSet<ChunkPos>) {
        self.time += 1;
        if self.rules.do_daylight_cycle {
            self.day_time += 1;
        }
        // Ticks programmés arrivés à échéance (bornés à 65536/tick comme vanilla).
        let mut due = Vec::new();
        while let Some((&(t, seq), _)) = self.scheduled.iter().next() {
            if t > self.time || due.len() >= 65536 {
                break;
            }
            let (pos, block) = self.scheduled.remove(&(t, seq)).unwrap();
            self.scheduled_set.remove(&(pos, block));
            due.push((pos, block));
        }
        for (pos, block) in due {
            if !self.is_loaded(pos) {
                continue;
            }
            let s = self.get(pos);
            if registry().block_id_of(s) == block {
                blocks::scheduled_tick(self, pos, s);
            }
        }
        // Ticks aléatoires (randomTickSpeed par section).
        let speed = self.rules.random_tick_speed.min(4096);
        if speed > 0 {
            let mut cps: Vec<ChunkPos> = ticking.iter().copied().filter(|c| self.chunks.contains_key(c)).collect();
            cps.sort();
            for cp in cps {
                for sy in 0..16 {
                    let empty = self.chunks.get(&cp).map(|c| c.sections[sy].is_none()).unwrap_or(true);
                    if empty {
                        continue;
                    }
                    for _ in 0..speed {
                        let r = self.rng.next_u32();
                        let p = cp.block((r & 15) as i32, sy as i32 * 16 + ((r >> 8) & 15) as i32, ((r >> 4) & 15) as i32);
                        let s = self.get(p);
                        if info(s).random_ticks || crate::fluid::random_ticks(s) {
                            blocks::random_tick(self, p, s);
                        }
                    }
                }
            }
        }
        // Fours.
        let furnaces: Vec<BlockPos> = ticking
            .iter()
            .filter_map(|c| self.chunks.get(c))
            .flat_map(|c| c.block_entities.iter().filter(|(_, be)| matches!(be, BlockEntity::Furnace { .. })).map(|(p, _)| *p))
            .collect();
        for p in furnaces {
            let Some(c) = self.chunks.get_mut(&p.chunk()) else { continue };
            let Some(be) = c.block_entities.get_mut(&p) else { continue };
            let r = crate::smelting::tick_furnace(be);
            if r.changed || r.lit_changed.is_some() {
                c.dirty = true;
                self.be_dirty.insert(p);
            }
            if let Some(lit) = r.lit_changed {
                let s = self.get(p);
                let ns = registry().set_prop(s, "lit", if lit { "true" } else { "false" });
                self.set_block(p, ns, 0);
            }
        }
        // Alambics.
        let stands: Vec<BlockPos> = ticking
            .iter()
            .filter_map(|c| self.chunks.get(c))
            .flat_map(|c| c.block_entities.iter().filter(|(_, be)| matches!(be, BlockEntity::Brewing { .. })).map(|(p, _)| *p))
            .collect();
        for p in stands {
            let Some(c) = self.chunks.get_mut(&p.chunk()) else { continue };
            let Some(be) = c.block_entities.get_mut(&p) else { continue };
            let before = crate::brewing::bottles(be);
            let r = crate::brewing::tick_brewing(be);
            let after = crate::brewing::bottles(be);
            if r.changed {
                c.dirty = true;
            }
            if r.items_changed {
                self.be_dirty.insert(p);
            }
            if r.finished {
                self.play_sound(p.center(), "block.brewing_stand.brew", SoundCategory::Blocks, 1.0, 1.0, None);
            }
            if before != after {
                let mut s = self.get(p);
                for (i, on) in after.iter().enumerate() {
                    s = registry().set_prop(s, &format!("has_bottle_{i}"), if *on { "true" } else { "false" });
                }
                self.set_block(p, s, 0);
            }
        }
        crate::spawn::tick(self, ticking);
        crate::redstone::tick(self);
        if let Some(mut f) = self.end_fight.take() {
            f.tick(self);
            self.end_fight = Some(f);
        }
        crate::entity::tick_entities(self);
    }

    /// Hauteur du terrain (premier bloc « motion blocking » + 1).
    pub fn height_at(&self, x: i32, z: i32) -> i32 {
        let p = BlockPos::new(x, 0, z);
        match self.chunks.get(&p.chunk()) {
            Some(c) => {
                let (lx, _, lz) = p.local();
                c.height(lx, lz)
            }
            None => 0,
        }
    }

    /// Lumière combinée (max ciel - assombrissement, bloc).
    pub fn light_at(&self, pos: BlockPos, sky_darken: u8) -> u8 {
        let Some(c) = self.chunks.get(&pos.chunk()) else { return 0 };
        let (x, y, z) = pos.local();
        let sky = if self.dimension.has_skylight() { c.sky_light(x, y, z).saturating_sub(sky_darken) } else { 0 };
        sky.max(c.block_light(x, y, z))
    }

    /// Insère un chunk chargé/généré et calcule sa lumière ; renvoie les sections modifiées.
    pub fn insert_chunk(&mut self, mut chunk: Box<Chunk>) -> Vec<SectionPos> {
        let pos = chunk.pos;
        let fresh = chunk.status != ChunkStatus::Full;
        if fresh {
            chunk.dirty = true;
        }
        self.chunks.insert(pos, chunk);
        let secs = if fresh { voxel_world::light::light_new_chunk(self, pos) } else { Vec::new() };
        if let Some(c) = self.chunks.get_mut(&pos) {
            c.status = ChunkStatus::Full;
        }
        secs
    }
}

/// Entité de bloc par défaut pour un état (coffre, four, baril...).
pub fn default_block_entity(state: BlockStateId) -> Option<BlockEntity> {
    let b = registry().block_of(state);
    let n = b.name.as_str();
    let container = |kind, size: usize| Some(BlockEntity::Container { kind, items: vec![ItemStack::EMPTY; size], custom_name: None });
    match n {
        "chest" => container(ContainerKind::Chest, 27),
        "trapped_chest" => container(ContainerKind::TrappedChest, 27),
        "barrel" => container(ContainerKind::Barrel, 27),
        "dispenser" => container(ContainerKind::Dispenser, 9),
        "dropper" => container(ContainerKind::Dropper, 9),
        "furnace" => Some(crate::smelting::new_furnace(FurnaceKind::Furnace)),
        "smoker" => Some(crate::smelting::new_furnace(FurnaceKind::Smoker)),
        "blast_furnace" => Some(crate::smelting::new_furnace(FurnaceKind::BlastFurnace)),
        "brewing_stand" => Some(crate::brewing::new_brewing()),
        _ if info(state).kind == Kind::Sign || info(state).kind == Kind::WallSign => {
            Some(BlockEntity::Sign { lines: Default::default(), color: "black".into() })
        }
        _ if info(state).kind == Kind::Bed => Some(BlockEntity::Bed { color: n.trim_end_matches("_bed").to_string() }),
        _ => None,
    }
}

impl BlockGetter for Level {
    #[inline]
    fn block_state(&self, pos: BlockPos) -> Option<BlockStateId> {
        if !pos.in_height() {
            return Some(voxel_core::registry::AIR);
        }
        self.chunks.get(&pos.chunk()).map(|c| c.get_at(pos))
    }
}

impl LightWorld for Level {
    fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos).map(|b| &**b)
    }
    fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        self.chunks.get_mut(&pos).map(|b| &mut **b)
    }
    fn has_skylight(&self) -> bool {
        self.dimension.has_skylight()
    }
}
