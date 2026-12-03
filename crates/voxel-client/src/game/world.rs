//! Monde côté client (miroir des données envoyées par le serveur).
//!
//! CONTRAT render <-> gameplay : le rendu lit `ClientWorld` (chunks, entités, temps)
//! et consomme `take_render_events()` pour savoir quelles sections remailler.
use glam::DVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use voxel_core::chunk::section_index;
use voxel_core::{registry, BlockGetter, BlockPos, BlockStateId, Chunk, ChunkPos, Dimension, ItemStack, SectionPos};
use voxel_net::{EntityId, EntityKind, EntityMeta};

/// Évènement destiné au moteur de rendu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderEvent {
    ChunkLoaded(ChunkPos),
    ChunkUnloaded(ChunkPos),
    /// Section à remailler (blocs ou lumière modifiés).
    SectionDirty(SectionPos),
    /// Tout remailler (changement d'options graphiques, de pack...).
    All,
}

/// Entité répliquée, avec interpolation (positions des 2 derniers ticks serveur).
#[derive(Clone, Debug)]
pub struct ClientEntity {
    pub id: EntityId,
    pub kind: EntityKind,
    pub pos: DVec3,
    pub prev_pos: DVec3,
    /// Cible réseau vers laquelle on interpole (3 ticks comme vanilla).
    pub target_pos: DVec3,
    pub vel: DVec3,
    pub yaw: f32,
    pub prev_yaw: f32,
    pub pitch: f32,
    pub prev_pitch: f32,
    pub head_yaw: f32,
    pub prev_head_yaw: f32,
    pub on_ground: bool,
    pub meta: EntityMeta,
    /// Équipement visible (0 main, 1 secondaire, 2 pieds, 3 jambes, 4 torse, 5 tête).
    pub equipment: [ItemStack; 6],
    /// Ticks d'animation : balancement de bras, dégâts (rouge), mort.
    pub swing_ticks: u8,
    /// Ticks restants de l'animation « mange de l'herbe » (mouton, `Special(10)`).
    pub eat_ticks: u8,
    pub hurt_ticks: u8,
    pub death_ticks: u16,
    /// Phase de marche (animation des membres), comme limbSwing vanilla.
    pub limb_swing: f32,
    pub limb_swing_amount: f32,
    pub prev_limb_swing_amount: f32,
    pub age: u32,
    /// Interpolation réseau en cours (ticks restants, `bodyTrackingIncrements` vanilla).
    pub interp_steps: u8,
    pub target_yaw: f32,
    pub target_pitch: f32,
    pub target_head_yaw: f32,
    /// État d'animation propre au dragon de l'Ender (tampon de positions, battements d'ailes).
    pub dragon: Option<Box<DragonAnim>>,
}

/// Côté client du dragon (`EnderDragonEntity.livingTick` sur le client) : tampon circulaire de
/// (lacet, y) des 64 derniers ticks, phase d'animation des ailes, ticks de mort.
#[derive(Clone, Debug)]
pub struct DragonAnim {
    pub ring: [[f64; 2]; 64],
    pub ring_index: i32,
    pub anim_time: f32,
    pub prev_anim_time: f32,
    pub death_ticks: i32,
    pub growl_time: i32,
}

impl Default for DragonAnim {
    fn default() -> Self {
        DragonAnim { ring: [[0.0; 2]; 64], ring_index: -1, anim_time: 0.0, prev_anim_time: 0.0, death_ticks: 0, growl_time: 100 }
    }
}

impl ClientEntity {
    pub fn new(id: EntityId, kind: EntityKind, pos: DVec3, yaw: f32, pitch: f32, head_yaw: f32, meta: EntityMeta) -> Self {
        Self {
            id,
            kind,
            pos,
            prev_pos: pos,
            target_pos: pos,
            vel: DVec3::ZERO,
            yaw,
            prev_yaw: yaw,
            pitch,
            prev_pitch: pitch,
            head_yaw,
            prev_head_yaw: head_yaw,
            on_ground: true,
            meta,
            equipment: Default::default(),
            swing_ticks: 0,
            eat_ticks: 0,
            hurt_ticks: 0,
            death_ticks: 0,
            limb_swing: 0.0,
            limb_swing_amount: 0.0,
            prev_limb_swing_amount: 0.0,
            age: 0,
            interp_steps: 0,
            target_yaw: yaw,
            target_pitch: pitch,
            target_head_yaw: head_yaw,
            dragon: None,
        }
    }
    /// Position interpolée pour le rendu (`partial` ∈ [0,1]).
    pub fn render_pos(&self, partial: f32) -> DVec3 {
        self.prev_pos.lerp(self.pos, partial as f64)
    }
}

pub struct ClientWorld {
    pub dimension: Dimension,
    /// Chunks partagés en lecture avec les threads de maillage (copie à l'écriture).
    pub chunks: FxHashMap<ChunkPos, Arc<Chunk>>,
    pub entities: FxHashMap<EntityId, ClientEntity>,
    pub world_age: u64,
    pub day_time: u64,
    pub rain: f32,
    pub thunder: f32,
    /// Progression de casse des autres joueurs : (pos -> stage 0..9).
    pub break_progress: FxHashMap<BlockPos, (EntityId, u8)>,
    /// Entités de bloc (JSON de `voxel_core::BlockEntity`) reçues du serveur.
    pub block_entities: FxHashMap<BlockPos, String>,
    /// Skins des joueurs (pseudo en minuscules -> image 64x64) et noms à envoyer au GPU.
    pub skins: FxHashMap<String, image::RgbaImage>,
    pub skins_new: Vec<String>,
    /// Pseudo (minuscules) du joueur local, pour la main en première personne.
    pub local_name: Option<String>,
    /// Évènements de bloc (coffre qui s'ouvre...) à consommer par le rendu : (pos, type, paramètre).
    pub block_events: Vec<(BlockPos, u8, u8)>,
    /// Faisceaux des passerelles de l'End : (âge du monde à l'apparition, à la recharge) par position
    /// (`EndGatewayTileEntity.isSpawning` 200 ticks, `isCoolingDown` 40 ticks).
    pub gateway_beams: FxHashMap<BlockPos, (Option<u64>, Option<u64>)>,
    /// Ticks client écoulés (horloge des faisceaux, avancée par `Session::tick_world`).
    pub client_ticks: u64,
    events: Vec<RenderEvent>,
    dirty: FxHashSet<SectionPos>,
}

impl ClientWorld {
    pub fn new(dimension: Dimension) -> Self {
        Self {
            dimension,
            chunks: FxHashMap::default(),
            entities: FxHashMap::default(),
            world_age: 0,
            day_time: 0,
            rain: 0.0,
            thunder: 0.0,
            break_progress: FxHashMap::default(),
            block_entities: FxHashMap::default(),
            skins: FxHashMap::default(),
            skins_new: Vec::new(),
            local_name: None,
            block_events: Vec::new(),
            gateway_beams: FxHashMap::default(),
            client_ticks: 0,
            events: Vec::new(),
            dirty: FxHashSet::default(),
        }
    }

    /// Événements accumulés depuis le dernier appel (sections sales dédupliquées).
    pub fn take_render_events(&mut self) -> Vec<RenderEvent> {
        let mut ev = std::mem::take(&mut self.events);
        ev.extend(self.dirty.drain().map(RenderEvent::SectionDirty));
        ev
    }

    pub fn insert_chunk(&mut self, chunk: Chunk) {
        let pos = chunk.pos;
        self.chunks.insert(pos, Arc::new(chunk));
        self.events.push(RenderEvent::ChunkLoaded(pos));
        // Les voisins doivent remailler leurs bords (faces cachées, AO, lumière lisse).
        for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let n = pos.offset(dx, dz);
            if self.chunks.contains_key(&n) {
                for sy in 0..16 {
                    self.dirty.insert(SectionPos::new(n.x, sy, n.z));
                }
            }
        }
    }

    pub fn remove_chunk(&mut self, pos: ChunkPos) {
        if self.chunks.remove(&pos).is_some() {
            self.events.push(RenderEvent::ChunkUnloaded(pos));
        }
    }

    /// Ajoute la skin `png` (PNG 64x64) du joueur `name` ; ignorée si illisible ou mal dimensionnée.
    pub fn set_skin(&mut self, name: &str, png: &[u8]) {
        match image::load_from_memory(png).map(|i| i.to_rgba8()) {
            Ok(img) if img.dimensions() == (64, 64) => {
                let key = name.to_ascii_lowercase();
                self.skins.insert(key.clone(), img);
                self.skins_new.push(key);
            }
            _ => log::warn!("skin de {name} illisible (PNG 64x64 attendu)"),
        }
    }

    pub fn clear(&mut self) {
        for pos in self.chunks.keys().copied().collect::<Vec<_>>() {
            self.remove_chunk(pos);
        }
        self.entities.clear();
        self.break_progress.clear();
        self.block_entities.clear();
        self.block_events.clear();
        self.gateway_beams.clear();
    }

    /// Marque la section contenant `pos` et ses voisines touchées comme sales.
    fn mark_dirty_around(&mut self, pos: BlockPos) {
        let (lx, y, lz) = pos.local();
        let s = pos.section();
        self.dirty.insert(s);
        let ly = y.rem_euclid(16);
        if lx == 0 {
            self.dirty.insert(SectionPos::new(s.x - 1, s.y, s.z));
        }
        if lx == 15 {
            self.dirty.insert(SectionPos::new(s.x + 1, s.y, s.z));
        }
        if lz == 0 {
            self.dirty.insert(SectionPos::new(s.x, s.y, s.z - 1));
        }
        if lz == 15 {
            self.dirty.insert(SectionPos::new(s.x, s.y, s.z + 1));
        }
        if ly == 0 && s.y > 0 {
            self.dirty.insert(SectionPos::new(s.x, s.y - 1, s.z));
        }
        if ly == 15 && s.y < 15 {
            self.dirty.insert(SectionPos::new(s.x, s.y + 1, s.z));
        }
    }

    /// Applique un changement de bloc venu du serveur (ou une prédiction locale).
    pub fn set_block(&mut self, pos: BlockPos, state: BlockStateId) {
        let Some(c) = self.chunks.get_mut(&pos.chunk()) else { return };
        let old = c.get_at(pos);
        if old == state {
            return;
        }
        Arc::make_mut(c).set_at(pos, state);
        self.mark_dirty_around(pos);
        // Passerelle qui apparaît en jeu : faisceau d'apparition (200 ticks).
        if registry().block_of(state).name == "end_gateway" {
            self.gateway_beams.insert(pos, (Some(self.client_ticks), None));
        } else if registry().block_of(old).name == "end_gateway" {
            self.gateway_beams.remove(&pos);
        }
    }

    /// Remplace la lumière d'une section (nibbles 2048 octets chacun).
    pub fn set_section_light(&mut self, pos: ChunkPos, section: u8, sky: &[u8], block: &[u8]) {
        let Some(c) = self.chunks.get_mut(&pos) else { return };
        let si = section as usize;
        if si >= 16 || sky.len() != 2048 || block.len() != 2048 {
            return;
        }
        let c = Arc::make_mut(c);
        c.sky_light[si] = voxel_core::NibbleArray::from_bytes(sky);
        c.sky_light[si].compact();
        c.block_light[si] = voxel_core::NibbleArray::from_bytes(block);
        c.block_light[si].compact();
        // La lumière lisse dépend des voisins : la section et ses 6 voisines.
        let s = SectionPos::new(pos.x, section as i32, pos.z);
        self.dirty.insert(s);
        for d in voxel_core::Direction::ALL {
            let n = s.relative(d);
            if (0..16).contains(&n.y) {
                self.dirty.insert(n);
            }
        }
    }

    pub fn sky_light(&self, pos: BlockPos) -> u8 {
        match self.chunks.get(&pos.chunk()) {
            Some(c) => {
                let (x, y, z) = pos.local();
                c.sky_light(x, y, z)
            }
            None => 15,
        }
    }
    pub fn block_light(&self, pos: BlockPos) -> u8 {
        match self.chunks.get(&pos.chunk()) {
            Some(c) => {
                let (x, y, z) = pos.local();
                c.block_light(x, y, z)
            }
            None => 0,
        }
    }
    pub fn is_loaded(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&pos)
    }
    pub fn biome_at(&self, pos: BlockPos) -> u8 {
        self.chunks
            .get(&pos.chunk())
            .map(|c| {
                let (x, y, z) = pos.local();
                c.biome(x, y, z)
            })
            .unwrap_or(1)
    }
}

impl BlockGetter for ClientWorld {
    fn block_state(&self, pos: BlockPos) -> Option<BlockStateId> {
        if !pos.in_height() {
            return Some(voxel_core::registry::AIR);
        }
        self.chunks.get(&pos.chunk()).map(|c| c.get_at(pos))
    }
}

// Utilisé par les tests et l'outil de rendu hors-ligne.
#[allow(dead_code)]
pub fn section_has_blocks(c: &Chunk, sy: usize) -> bool {
    c.sections[sy].as_ref().map(|s| !s.is_empty()).unwrap_or(false) && section_index(0, 0, 0) == 0
}
