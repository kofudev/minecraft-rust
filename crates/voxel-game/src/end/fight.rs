//! Gestionnaire du combat contre le dragon (`DragonFightManager` 1.16.5) : recherche « héritée » au
//! premier chargement (portail de sortie inactif généré), création du dragon, comptage des cristaux,
//! barre de boss des joueurs à moins de 192 blocs de (0, 128, 0), mort du dragon (portail actif,
//! œuf au premier dragon, passerelle à 96 blocs parmi 20 positions mélangées par la graine).
//! L'état est sauvegardé dans `DIM1/dragon_fight.json` par le serveur (`FightSave`).
use super::crystal::spawn_crystal;
use super::dragon::{spawn_dragon, MAX_HEALTH};
use super::phase::PhaseType;
use super::EndEntity;
use crate::entity::{Entity, EntityData};
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::mob::PlayerEffect;
use glam::{DVec3, Vec3};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use voxel_core::BlockGetter;
use voxel_core::{registry, Aabb, BlockPos, ChunkPos};
use voxel_net::{EntityId, ParticleKind, SoundCategory, S2C};
use voxel_world::features::end::{spikes, Spike};
use voxel_world::JavaRandom;

/// Identifiant de la barre de boss du combat.
pub const BOSS_BAR_ID: u32 = 1;
/// Version du format `dragon_fight.json`.
pub const FIGHT_FORMAT_VERSION: u32 = 1;

/// Données d'une passerelle (`EndGatewayTileEntity` : sortie, téléportation exacte, recharge).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct GatewayData {
    pub exit: Option<[i32; 3]>,
    pub exact: bool,
    #[serde(skip)]
    pub cooldown: i32,
}

/// Sauvegarde du combat (champs vanilla `DragonKilled`, `PreviouslyKilled`, `Dragon`,
/// `ExitPortalLocation`, `Gateways`) et données propres (piliers peuplés, passerelles).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FightSave {
    pub version: u32,
    pub dragon_killed: bool,
    pub previously_killed: bool,
    pub dragon: Option<u64>,
    pub exit_portal: Option<[i32; 3]>,
    pub gateways: Vec<i32>,
    /// Piliers dont le cristal a été placé (bit i = pilier i).
    pub spikes_populated: u16,
    pub gateway_data: Vec<([i32; 3], GatewayData)>,
}

#[derive(Clone, Debug)]
pub struct DragonFight {
    pub seed: i64,
    pub dragon_killed: bool,
    pub previously_killed: bool,
    pub dragon_uuid: Option<u64>,
    pub exit_portal: Option<BlockPos>,
    pub gateways: Vec<i32>,
    pub scan_legacy: bool,
    ticks_since_dragon_seen: i32,
    ticks_since_crystals_scanned: i32,
    ticks_since_player_scan: i32,
    pub alive_crystals: i32,
    pub bar_visible: bool,
    pub bar_progress: f32,
    pub bar_players: Vec<EntityId>,
    bar_sent: Option<(f32, bool)>,
    pub spikes_populated: u16,
    pub gateway_data: BTreeMap<BlockPos, GatewayData>,
    pub spikes: Vec<Spike>,
}

fn p3(p: BlockPos) -> [i32; 3] {
    [p.x, p.y, p.z]
}

fn bp(a: [i32; 3]) -> BlockPos {
    BlockPos::new(a[0].clamp(-30_000_000, 30_000_000), a[1].clamp(-64, 320), a[2].clamp(-30_000_000, 30_000_000))
}

/// `Collections.shuffle(list, new Random(seed))`.
pub fn shuffled_gateways(seed: i64) -> Vec<i32> {
    let mut v: Vec<i32> = (0..20).collect();
    let mut r = JavaRandom::new(seed);
    for i in (1..v.len()).rev() {
        let j = r.next_int_bounded(i as i32 + 1) as usize;
        v.swap(i, j);
    }
    v
}

/// Position d'une passerelle d'indice `i` (`spawnNewGateway`).
pub fn gateway_pos(i: i32) -> BlockPos {
    let a = 2.0 * (-std::f64::consts::PI + 0.15707963267948966 * i as f64);
    BlockPos::new((96.0 * a.cos()).floor() as i32, 75, (96.0 * a.sin()).floor() as i32)
}

impl DragonFight {
    /// Combat neuf (pas de sauvegarde, `DragonKilled` absent) : tué/déjà tué jusqu'à la recherche héritée.
    pub fn new(seed: i64) -> DragonFight {
        DragonFight {
            seed,
            dragon_killed: true,
            previously_killed: true,
            dragon_uuid: None,
            exit_portal: None,
            gateways: shuffled_gateways(seed),
            scan_legacy: true,
            ticks_since_dragon_seen: 0,
            ticks_since_crystals_scanned: 0,
            ticks_since_player_scan: 0,
            alive_crystals: 0,
            bar_visible: false,
            bar_progress: 1.0,
            bar_players: Vec::new(),
            bar_sent: None,
            spikes_populated: 0,
            gateway_data: BTreeMap::new(),
            spikes: spikes(seed),
        }
    }

    /// Combat sauvegardé. Comme en 1.16.5 (`scanForLegacyFight = true` à chaque chargement, l'indicateur
    /// `NeedsStateScanning` n'existe qu'à partir de 1.17), la recherche héritée a lieu à chaque
    /// démarrage : un dragon vivant sans portail actif est retiré puis recréé.
    pub fn from_save(seed: i64, s: &FightSave) -> DragonFight {
        let mut f = DragonFight::new(seed);
        f.dragon_killed = s.dragon_killed;
        f.previously_killed = s.previously_killed;
        f.dragon_uuid = s.dragon;
        f.exit_portal = s.exit_portal.map(bp);
        let valid = s.gateways.len() <= 20 && s.gateways.iter().all(|g| (0..20).contains(g));
        f.gateways = if valid { s.gateways.clone() } else { shuffled_gateways(seed) };
        f.spikes_populated = s.spikes_populated & 0x3FF;
        f.gateway_data = s.gateway_data.iter().take(4096).map(|(p, d)| (bp(*p), d.clone())).collect();
        f
    }

    pub fn to_save(&self) -> FightSave {
        FightSave {
            version: FIGHT_FORMAT_VERSION,
            dragon_killed: self.dragon_killed,
            previously_killed: self.previously_killed,
            dragon: self.dragon_uuid,
            exit_portal: self.exit_portal.map(p3),
            gateways: self.gateways.clone(),
            spikes_populated: self.spikes_populated,
            gateway_data: self.gateway_data.iter().map(|(p, d)| (p3(*p), d.clone())).collect(),
        }
    }

    /// Le serveur doit garder chargés les chunks -8..8 autour de l'origine (ticket `DRAGON`).
    pub fn wants_origin(&self) -> bool {
        !self.bar_players.is_empty()
    }

    /// Chunks retenus par le ticket du combat.
    pub fn origin_chunks() -> Vec<ChunkPos> {
        (-8..=8).flat_map(|x| (-8..=8).map(move |z| ChunkPos::new(x, z))).collect()
    }

    fn origin_ticking(level: &Level) -> bool {
        Self::origin_chunks().iter().all(|c| level.chunks.contains_key(c))
    }

    /// `DragonFightManager.tick`.
    pub fn tick(&mut self, level: &mut Level) {
        self.bar_visible = !self.dragon_killed;
        self.ticks_since_player_scan += 1;
        if self.ticks_since_player_scan >= 20 {
            self.update_players(level);
            self.ticks_since_player_scan = 0;
        }
        if !self.bar_players.is_empty() {
            let ticking = Self::origin_ticking(level);
            self.populate_spikes(level);
            if self.scan_legacy && ticking {
                self.scan_legacy_fight(level);
                self.scan_legacy = false;
            }
            if !self.dragon_killed {
                let lost = match self.dragon_uuid {
                    None => true,
                    Some(_) => {
                        self.ticks_since_dragon_seen += 1;
                        self.ticks_since_dragon_seen >= 1200
                    }
                };
                if lost && ticking {
                    self.find_or_create_dragon(level);
                    self.ticks_since_dragon_seen = 0;
                }
                self.ticks_since_crystals_scanned += 1;
                if self.ticks_since_crystals_scanned >= 100 && ticking {
                    let map = std::mem::take(&mut level.entities.map);
                    self.find_alive_crystals(&map);
                    level.entities.map = map;
                }
            }
        }
        for g in self.gateway_data.values_mut() {
            g.cooldown = (g.cooldown - 1).max(0);
        }
        self.send_bar(level);
    }

    /// `updatePlayers` : joueurs vivants à moins de 192 blocs de (0, 128, 0).
    fn update_players(&mut self, level: &mut Level) {
        let center = DVec3::new(0.0, 128.0, 0.0);
        let now: Vec<EntityId> =
            level.players.iter().filter(|p| !p.dead && p.pos.distance_squared(center) < 192.0 * 192.0).map(|p| p.id).collect();
        let present: Vec<EntityId> = level.players.iter().map(|p| p.id).collect();
        for id in &now {
            if !self.bar_players.contains(id) {
                level.player_effects.push(PlayerEffect::Message { target: *id, msg: self.bar_msg(false) });
            }
        }
        for id in &self.bar_players {
            // Joueurs partis dans une autre dimension : le client efface ses barres au changement.
            if !now.contains(id) && present.contains(id) {
                level.player_effects.push(PlayerEffect::Message { target: *id, msg: self.bar_msg(true) });
            }
        }
        self.bar_players = now;
    }

    fn bar_msg(&self, remove: bool) -> S2C {
        S2C::BossBar {
            id: BOSS_BAR_ID,
            name: "Dragon de l'Ender".into(),
            progress: self.bar_progress.clamp(0.0, 1.0),
            // Rose, barre pleine ; assombrit le ciel non, musique du boss et brouillard (`setCreateFog`).
            color: 0,
            overlay: 0,
            flags: 2 | 4,
            remove: remove || !self.bar_visible,
        }
    }

    fn send_bar(&mut self, level: &mut Level) {
        let state = (self.bar_progress, self.bar_visible);
        if self.bar_sent == Some(state) {
            return;
        }
        self.bar_sent = Some(state);
        for id in &self.bar_players {
            level.player_effects.push(PlayerEffect::Message { target: *id, msg: self.bar_msg(false) });
        }
    }

    /// `dragonUpdate` : progression de la barre, dragon vu.
    pub fn dragon_update(&mut self, uuid: u64, fraction: f32) {
        if self.dragon_uuid == Some(uuid) {
            self.bar_progress = fraction;
            self.ticks_since_dragon_seen = 0;
        }
    }

    /// Place le cristal (et le feu) de chaque pilier dont le chunk vient d'être chargé
    /// (`EndSpikeFeature.placeSpike` : cristal en (x+0.5, h+1, z+0.5), bedrock dessous).
    fn populate_spikes(&mut self, level: &mut Level) {
        for (i, s) in self.spikes.clone().iter().enumerate() {
            if self.spikes_populated & (1 << i) != 0 {
                continue;
            }
            let top = BlockPos::new(s.x, s.height, s.z);
            if !level.is_loaded(top) {
                continue;
            }
            self.spikes_populated |= 1 << i;
            if registry().block_of(level.get(top)).name != "bedrock" {
                continue;
            }
            let bb = spike_box(s);
            let exists =
                level.entities.map.values().any(|e| matches!(&e.data, EntityData::End(EndEntity::Crystal(_))) && e.aabb().intersects(&bb));
            if !exists {
                spawn_crystal(level, DVec3::new(s.x as f64 + 0.5, (s.height + 1) as f64, s.z as f64 + 0.5), true);
            }
        }
    }

    /// `findAliveCrystals` : cristaux au-dessus des piliers.
    pub fn find_alive_crystals(&mut self, map: &FxHashMap<EntityId, Entity>) {
        self.ticks_since_crystals_scanned = 0;
        self.alive_crystals = count_crystals(&self.spikes, map);
    }

    pub fn find_or_create_dragon(&mut self, level: &mut Level) {
        let found = first_dragon(level);
        match found {
            Some(uuid) => self.dragon_uuid = Some(uuid),
            None => {
                // `createNewDragon` : (0, 128, 0), phase HOLDING_PATTERN.
                let yaw = level.rng.next_f32() * 360.0;
                let id = spawn_dragon(level, DVec3::new(0.0, 128.0, 0.0), yaw, PhaseType::HoldingPattern);
                self.dragon_uuid = level.entities.map.get(&id).and_then(|e| match &e.data {
                    EntityData::End(EndEntity::Dragon(d)) => Some(d.uuid),
                    _ => None,
                });
            }
        }
    }

    /// `scanForLegacyFight` : portail actif ⇒ dragon déjà tué ; sinon portail inactif généré.
    fn scan_legacy_fight(&mut self, level: &mut Level) {
        let exists = exit_portal_exists(level);
        if exists {
            self.previously_killed = true;
        } else {
            self.previously_killed = false;
            if self.find_exit_portal(level).is_none() {
                self.generate_portal(level, false);
            }
        }
        match first_dragon(level) {
            None => self.dragon_killed = true,
            Some(uuid) => {
                self.dragon_uuid = Some(uuid);
                self.dragon_killed = false;
                if !exists {
                    // « But we didn't have a portal, let's remove it. »
                    for e in level.entities.map.values_mut() {
                        if matches!(&e.data, EntityData::End(EndEntity::Dragon(_))) {
                            e.removed = true;
                        }
                    }
                    self.dragon_uuid = None;
                }
            }
        }
        if !self.previously_killed && self.dragon_killed {
            self.dragon_killed = false;
        }
    }

    /// `findExitPortal` (forme du socle : colonne de bedrock et anneau au rayon 3 autour de (0, 0)).
    fn find_exit_portal(&mut self, level: &Level) -> Option<BlockPos> {
        let top = level.height_at(0, 0);
        let bedrock = |p: BlockPos| registry().block_of(level.get(p)).name == "bedrock";
        for y in (1..=top).rev() {
            let p = BlockPos::new(0, y, 0);
            // Anneau du socle (`withinDistance` centré : x ∈ [-3, 2]).
            let ring = [(2, 0), (-3, 0), (0, 2), (0, -3)].iter().all(|(dx, dz)| bedrock(BlockPos::new(*dx, y, *dz)));
            if ring && (0..4).all(|k| bedrock(p.offset(0, k, 0))) && bedrock(p.down()) {
                if self.exit_portal.is_none() {
                    self.exit_portal = Some(p);
                }
                return Some(p);
            }
        }
        None
    }

    /// `generatePortal` : socle (`EndPodiumFeature`) actif ou non au-dessus du sol de l'origine.
    pub fn generate_portal(&mut self, level: &mut Level, active: bool) {
        if self.exit_portal.is_none() {
            let mut p = BlockPos::new(0, level.height_at(0, 0) - 1, 0);
            while registry().block_of(level.get(p)).name == "bedrock" && p.y > 0 {
                p = p.down();
            }
            self.exit_portal = Some(p);
        }
        if let Some(p) = self.exit_portal {
            place_podium(level, p, active);
        }
    }

    /// `processDragonDeath` : portail actif, passerelle, œuf (premier dragon).
    pub fn process_dragon_death(&mut self, level: &mut Level, uuid: u64) {
        if self.dragon_uuid != Some(uuid) {
            return;
        }
        self.bar_progress = 0.0;
        self.bar_visible = false;
        self.generate_portal(level, true);
        self.spawn_new_gateway(level);
        if !self.previously_killed {
            let egg = BlockPos::new(0, level.height_at(0, 0), 0);
            level.set_block(egg, registry().default_state("dragon_egg"), UPDATE_NEIGHBORS);
        }
        self.previously_killed = true;
        self.dragon_killed = true;
    }

    /// `spawnNewGateway` : prochaine des 20 positions sur le cercle de 96 blocs, à y = 75.
    pub fn spawn_new_gateway(&mut self, level: &mut Level) {
        let Some(i) = self.gateways.pop() else { return };
        let pos = gateway_pos(i);
        // Évènement 3000 : explosion et son d'apparition.
        level.play_sound(pos.center(), "block.end_gateway.spawn", SoundCategory::Blocks, 10.0, 0.8, None);
        level.broadcast(
            pos.chunk(),
            None,
            S2C::Particles { kind: ParticleKind::LargeSmoke, pos: pos.center(), spread: Vec3::splat(1.0), speed: 0.0, count: 16 },
        );
        place_gateway(level, pos);
        self.gateway_data.insert(pos, GatewayData { exit: None, exact: false, cooldown: 0 });
    }
}

fn spike_box(s: &Spike) -> Aabb {
    Aabb::from_coords((s.x - s.radius) as f64, 0.0, (s.z - s.radius) as f64, (s.x + s.radius) as f64, 256.0, (s.z + s.radius) as f64)
}

/// Cristaux vivants dans les boîtes des piliers (`getTopBoundingBox`).
pub fn count_crystals(spikes: &[Spike], map: &FxHashMap<EntityId, Entity>) -> i32 {
    let crystals: Vec<Aabb> =
        map.values().filter(|e| !e.removed && matches!(&e.data, EntityData::End(EndEntity::Crystal(_)))).map(|e| e.aabb()).collect();
    spikes.iter().map(|s| crystals.iter().filter(|c| c.intersects(&spike_box(s))).count() as i32).sum()
}

fn first_dragon(level: &Level) -> Option<u64> {
    let mut ds: Vec<(EntityId, u64)> = level
        .entities
        .map
        .iter()
        .filter(|(_, e)| !e.removed)
        .filter_map(|(id, e)| match &e.data {
            EntityData::End(EndEntity::Dragon(d)) => Some((*id, d.uuid)),
            _ => None,
        })
        .collect();
    ds.sort_unstable();
    ds.first().map(|d| d.1)
}

/// Un bloc `end_portal` existe autour de l'origine (portail de sortie déjà activé).
fn exit_portal_exists(level: &Level) -> bool {
    let portal = registry().block_id_of(registry().default_state("end_portal"));
    for cx in -1..=0 {
        for cz in -1..=0 {
            let Some(c) = level.chunks.get(&ChunkPos::new(cx, cz)) else { continue };
            for y in 0..256 {
                for z in 0..16 {
                    for x in 0..16 {
                        let p = BlockPos::new(cx * 16 + x, y, cz * 16 + z);
                        if registry().block_id_of(c.get_at(p)) == portal {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// `Vector3i.withinDistance` : distance au carré du centre du bloc à `pos` (entier).
fn within(b: BlockPos, pos: BlockPos, d: f64) -> bool {
    let dx = b.x as f64 + 0.5 - pos.x as f64;
    let dy = b.y as f64 + 0.5 - pos.y as f64;
    let dz = b.z as f64 + 0.5 - pos.z as f64;
    dx * dx + dy * dy + dz * dz < d * d
}

/// `EndPodiumFeature.generate`.
pub fn place_podium(level: &mut Level, pos: BlockPos, active: bool) {
    let r = registry();
    let bedrock = r.default_state("bedrock");
    let end_stone = r.default_state("end_stone");
    let portal = r.default_state("end_portal");
    for y in pos.y - 1..=pos.y + 32 {
        for z in pos.z - 4..=pos.z + 4 {
            for x in pos.x - 4..=pos.x + 4 {
                let b = BlockPos::new(x, y, z);
                let inner = within(b, pos, 2.5);
                if !(inner || within(b, pos, 3.5)) {
                    continue;
                }
                let s = if b.y < pos.y {
                    if inner {
                        bedrock
                    } else {
                        end_stone
                    }
                } else if b.y > pos.y {
                    voxel_core::registry::AIR
                } else if !inner {
                    bedrock
                } else if active {
                    portal
                } else {
                    voxel_core::registry::AIR
                };
                level.set_block(b, s, UPDATE_NEIGHBORS);
            }
        }
    }
    for i in 0..4 {
        level.set_block(pos.offset(0, i, 0), bedrock, UPDATE_NEIGHBORS);
    }
    let up2 = pos.offset(0, 2, 0);
    for (dx, dz, f) in [(0, -1, "north"), (0, 1, "south"), (-1, 0, "west"), (1, 0, "east")] {
        let s = r.state_with("wall_torch", &[("facing", f)]).unwrap_or(0);
        level.set_block(up2.offset(dx, 0, dz), s, UPDATE_NEIGHBORS);
    }
}

/// `EndGatewayFeature` : bloc de passerelle entouré de bedrock (croix verticale).
pub fn place_gateway(level: &mut Level, pos: BlockPos) {
    let r = registry();
    let bedrock = r.default_state("bedrock");
    let gateway = r.default_state("end_gateway");
    for y in pos.y - 2..=pos.y + 2 {
        for z in pos.z - 1..=pos.z + 1 {
            for x in pos.x - 1..=pos.x + 1 {
                let b = BlockPos::new(x, y, z);
                let (fx, fy, fz) = (x == pos.x, y == pos.y, z == pos.z);
                let f3 = (y - pos.y).abs() == 2;
                let s = if fx && fy && fz {
                    gateway
                } else if fy {
                    voxel_core::registry::AIR
                } else if (f3 && fx && fz) || ((fx || fz) && !f3) {
                    bedrock
                } else {
                    voxel_core::registry::AIR
                };
                level.set_block(b, s, UPDATE_NEIGHBORS);
            }
        }
    }
}

/// Santé maximale du dragon (réexport pour la barre de boss).
pub const DRAGON_MAX_HEALTH: f32 = MAX_HEALTH;
