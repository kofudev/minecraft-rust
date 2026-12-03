//! Session de jeu côté client : traite tous les messages `S2C`, tient le miroir du monde,
//! les fenêtres d'inventaire, le tchat, la santé, et expose des évènements à l'application.
use super::player::LocalPlayer;
use super::world::{ClientEntity, ClientWorld};
use crossbeam_channel::{Receiver, Sender, TryRecvError};
use glam::DVec3;
use std::collections::{BTreeMap, VecDeque};
use voxel_core::{BlockPos, Chunk, Difficulty, Dimension, GameMode, ItemStack};
use voxel_net::{ChatKind, EntityEvent, EntityId, LoginInfo, ParticleKind, SoundCategory, WindowKind, C2S, S2C};

/// Canaux vers le serveur (intégré en mémoire ou TCP).
pub struct Link {
    pub tx: Sender<C2S>,
    pub rx: Receiver<S2C>,
    /// Objet à garder vivant pendant la session (extrémité du serveur, socket...).
    pub keep: Option<Box<dyn std::any::Any + Send>>,
}

/// Fenêtre de conteneur ouverte par le serveur.
#[derive(Clone, Debug)]
pub struct Window {
    pub id: u8,
    pub kind: WindowKind,
    pub title: String,
    pub slots: Vec<ItemStack>,
    pub props: [i16; 16],
}

/// Ligne du tchat (texte avec codes §, tick d'arrivée).
#[derive(Clone, Debug)]
pub struct ChatLine {
    pub text: String,
    pub tick: u64,
}

/// Évènements remontés à l'application (écrans, audio, rendu).
#[derive(Clone, Debug)]
pub enum SessionEvent {
    OpenWindow(u8),
    CloseWindow(u8),
    Death(String),
    Disconnected(String),
    Sound {
        name: String,
        pos: DVec3,
        volume: f32,
        pitch: f32,
        category: SoundCategory,
    },
    Particles {
        kind: ParticleKind,
        pos: DVec3,
        spread: glam::Vec3,
        speed: f32,
        count: u16,
    },
    SignEditor(BlockPos),
    Respawned,
    Explosion(DVec3, f32),
    /// Particules de frappe pendant le minage local (`ParticleManager.addBlockHitEffects` vanilla).
    BlockHit {
        pos: BlockPos,
        face: voxel_core::Direction,
        state: voxel_core::BlockStateId,
    },
}

/// Barre de boss affichée (`ClientBossInfo`) : progression interpolée vers la valeur reçue.
#[derive(Clone, Debug, PartialEq)]
pub struct BossBar {
    pub id: u32,
    pub name: String,
    pub progress: f32,
    pub shown: f32,
    pub color: u8,
    pub overlay: u8,
    pub flags: u8,
}

#[derive(Clone, Debug, Default)]
pub struct TitleState {
    pub title: String,
    pub subtitle: String,
    /// Ticks restants (fondu 10 / maintien 70 / fondu 20, comme vanilla par défaut).
    pub remaining: i32,
}

pub const CHAT_MAX: usize = 100;
/// Nombre de slots de la fenêtre 0 (inventaire joueur vanilla).
pub const PLAYER_SLOTS: usize = 46;

pub struct Session {
    pub link: Link,
    pub world: ClientWorld,
    pub login: Option<LoginInfo>,
    pub entity_id: EntityId,
    pub game_mode: GameMode,
    pub hardcore: bool,
    pub difficulty: Difficulty,
    pub player: LocalPlayer,
    pub health: f32,
    pub food: u8,
    pub saturation: f32,
    pub xp_progress: f32,
    pub xp_level: u32,
    pub xp_total: u32,
    /// Fenêtre 0 : inventaire joueur (46 slots vanilla).
    pub inventory: Vec<ItemStack>,
    pub carried: ItemStack,
    pub selected: u8,
    pub window: Option<Window>,
    pub chat: VecDeque<ChatLine>,
    pub sent_history: Vec<String>,
    /// Défilement du tchat ouvert (lignes).
    pub chat_scroll: i32,
    /// Dernier identifiant de complétion demandé et dernière réponse du serveur (id, début, suggestions).
    pub tab_id: u32,
    pub tab_result: Option<(u32, u16, Vec<String>)>,
    pub action_bar: Option<(String, i32)>,
    pub title: Option<TitleState>,
    /// Barres de boss (ordre d'arrivée).
    pub boss_bars: Vec<BossBar>,
    pub players: BTreeMap<EntityId, (String, GameMode)>,
    /// Latence des joueurs (ms) pour la liste Tab.
    pub pings: BTreeMap<EntityId, u32>,
    /// Effets actifs : id -> (amplificateur, durée restante en ticks).
    pub effects: BTreeMap<u16, (u8, i32)>,
    pub dead: Option<String>,
    pub disconnected: Option<String>,
    pub events: Vec<SessionEvent>,
    pub ticks: u64,
    /// Une position initiale a été reçue (Login ou PlayerPosition).
    pub has_position: bool,
    pub username: String,
    /// Partie solo (serveur intégré).
    pub singleplayer: bool,
    pub seed: i64,
    /// Messages reçus depuis la dernière seconde (statistiques F3).
    pub received: u64,
}

impl Session {
    pub fn new(link: Link, username: &str, singleplayer: bool) -> Self {
        Session {
            link,
            world: ClientWorld::new(Dimension::Overworld),
            login: None,
            entity_id: 0,
            game_mode: GameMode::Survival,
            hardcore: false,
            difficulty: Difficulty::Normal,
            player: LocalPlayer::new(DVec3::new(0.5, 80.0, 0.5)),
            health: 20.0,
            food: 20,
            saturation: 5.0,
            xp_progress: 0.0,
            xp_level: 0,
            xp_total: 0,
            inventory: vec![ItemStack::EMPTY; PLAYER_SLOTS],
            carried: ItemStack::EMPTY,
            selected: 0,
            window: None,
            chat: VecDeque::new(),
            sent_history: Vec::new(),
            chat_scroll: 0,
            tab_id: 0,
            tab_result: None,
            action_bar: None,
            title: None,
            boss_bars: Vec::new(),
            players: BTreeMap::new(),
            pings: BTreeMap::new(),
            effects: BTreeMap::new(),
            dead: None,
            disconnected: None,
            events: Vec::new(),
            ticks: 0,
            has_position: false,
            username: username.to_string(),
            singleplayer,
            seed: 0,
            received: 0,
        }
    }

    pub fn send(&mut self, msg: C2S) {
        if self.link.tx.send(msg).is_err() && self.disconnected.is_none() {
            self.lost("Connexion perdue".into());
        }
    }

    fn lost(&mut self, reason: String) {
        self.disconnected = Some(reason.clone());
        self.events.push(SessionEvent::Disconnected(reason));
    }

    /// Objet dans la main principale.
    pub fn held(&self) -> &ItemStack {
        &self.inventory[36 + (self.selected as usize % 9)]
    }
    pub fn offhand(&self) -> &ItemStack {
        &self.inventory[45]
    }
    pub fn is_creative(&self) -> bool {
        self.game_mode == GameMode::Creative
    }
    /// Barres de santé/faim visibles (survie/aventure).
    pub fn has_status_bars(&self) -> bool {
        matches!(self.game_mode, GameMode::Survival | GameMode::Adventure)
    }
    pub fn effect(&self, name: &str) -> Option<u8> {
        // Les noms du registry sont en CamelCase (« NightVision ») : comparaison normalisée.
        let id = voxel_game::potion::effect_id(name)?;
        self.effects.get(&id).map(|e| e.0)
    }
    /// `GameRenderer.getNightVisionBrightness` : 1 (puis clignotement sous 10 s) avec la vision nocturne.
    pub fn night_vision_factor(&self, partial: f32) -> f32 {
        let Some(id) = voxel_game::potion::effect_id("night_vision") else { return 0.0 };
        match self.effects.get(&id) {
            Some(&(_, d)) if d > 200 => 1.0,
            Some(&(_, d)) if d > 0 => 0.7 + ((d as f32 - partial) * std::f32::consts::PI * 0.2).sin() * 0.3,
            _ => 0.0,
        }
    }

    pub fn add_chat(&mut self, text: String) {
        self.chat.push_front(ChatLine { text, tick: self.ticks });
        while self.chat.len() > CHAT_MAX {
            self.chat.pop_back();
        }
    }

    /// Traite tous les messages en attente (borné pour ne pas bloquer une frame).
    pub fn poll(&mut self) {
        for _ in 0..4096 {
            match self.link.rx.try_recv() {
                Ok(m) => {
                    self.received += 1;
                    self.handle(m);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.disconnected.is_none() {
                        self.lost("Connexion perdue : le serveur a fermé la connexion".into());
                    }
                    break;
                }
            }
        }
    }

    pub fn handle(&mut self, msg: S2C) {
        match msg {
            S2C::Login(info) => {
                self.entity_id = info.entity_id;
                self.game_mode = info.game_mode;
                self.hardcore = info.hardcore;
                self.difficulty = info.difficulty;
                self.seed = info.seed;
                if self.world.dimension != info.dimension {
                    self.world.clear();
                    self.world.dimension = info.dimension;
                }
                self.world.world_age = info.world_age;
                self.world.day_time = info.day_time;
                self.player.teleport(info.pos, info.yaw, info.pitch);
                self.player.set_mode(info.game_mode);
                self.has_position = true;
                self.login = Some(info);
            }
            S2C::Disconnect { reason } => self.lost(reason),
            S2C::PlayerSkin { name, png } => self.world.set_skin(&name, &png),
            S2C::KeepAlive { id } => self.send(C2S::KeepAlive { id }),
            S2C::ChunkData { pos, data } => match lz4_flex::decompress_size_prepended(&data) {
                Ok(raw) => match Chunk::decode(pos, &raw) {
                    Ok(c) => self.world.insert_chunk(c),
                    Err(e) => log::warn!("chunk {pos:?} invalide : {e:?}"),
                },
                Err(e) => log::warn!("chunk {pos:?} : décompression : {e}"),
            },
            S2C::UnloadChunk { pos } => self.world.remove_chunk(pos),
            S2C::BlockUpdate { pos, state } => {
                self.world.set_block(pos, state);
                self.player.on_block_changed(pos);
            }
            S2C::MultiBlockUpdate { updates } => {
                for (p, s) in updates {
                    self.world.set_block(p, s);
                }
            }
            S2C::LightUpdate { pos, section, sky, block } => self.world.set_section_light(pos, section, &sky, &block),
            S2C::BlockEntityData { pos, json } => {
                self.world.block_entities.insert(pos, json);
            }
            S2C::PlayerPosition { pos, yaw, pitch, teleport_id } => {
                self.player.teleport(pos, yaw, pitch);
                self.has_position = true;
                self.send(C2S::TeleportAck { id: teleport_id });
            }
            S2C::Health { health, food, saturation } => {
                self.health = health;
                self.food = food;
                self.saturation = saturation;
            }
            S2C::Experience { progress, level, total } => {
                self.xp_progress = progress;
                self.xp_level = level;
                self.xp_total = total;
            }
            S2C::GameModeChanged { mode } => {
                self.game_mode = mode;
                self.player.set_mode(mode);
            }
            S2C::Abilities { flying, may_fly, instabuild: _, invulnerable: _, fly_speed, walk_speed } => {
                let a = &mut self.player.abilities;
                a.flying = flying;
                a.may_fly = may_fly;
                a.fly_speed = fly_speed;
                a.walk_speed = walk_speed;
            }
            S2C::WindowItems { window, slots, carried } => {
                if window == 0 {
                    for (i, s) in slots.into_iter().take(PLAYER_SLOTS).enumerate() {
                        self.inventory[i] = s;
                    }
                } else if let Some(w) = self.window.as_mut().filter(|w| w.id == window) {
                    w.slots = slots;
                }
                self.carried = carried;
            }
            S2C::SetSlot { window, slot, stack } => {
                if window == 0 {
                    if let Some(s) = usize::try_from(slot).ok().and_then(|i| self.inventory.get_mut(i)) {
                        *s = stack;
                    }
                } else if let Some(w) = self.window.as_mut().filter(|w| w.id == window) {
                    if let Ok(i) = usize::try_from(slot) {
                        if i >= w.slots.len() && i < 128 {
                            w.slots.resize(i + 1, ItemStack::EMPTY);
                        }
                        if let Some(s) = w.slots.get_mut(i) {
                            *s = stack;
                        }
                    }
                }
            }
            S2C::SetCarried { stack } => self.carried = stack,
            S2C::OpenWindow { window, kind, title } => {
                let n = super::inventory::layout(kind).map(|l| l.slots.len()).unwrap_or(0);
                self.window = Some(Window { id: window, kind, title, slots: vec![ItemStack::EMPTY; n], props: [0; 16] });
                self.events.push(SessionEvent::OpenWindow(window));
            }
            S2C::WindowProperty { window, property, value } => {
                if let Some(w) = self.window.as_mut().filter(|w| w.id == window) {
                    if let Some(p) = w.props.get_mut(property as usize) {
                        *p = value;
                    }
                }
            }
            S2C::CloseWindow { window } => {
                if self.window.as_ref().map(|w| w.id == window).unwrap_or(false) {
                    self.window = None;
                }
                self.events.push(SessionEvent::CloseWindow(window));
            }
            S2C::HeldSlot { slot } => self.selected = slot.min(8),
            S2C::SpawnEntity(s) => {
                let mut e = ClientEntity::new(s.id, s.kind, s.pos, s.yaw, s.pitch, s.head_yaw, s.meta);
                e.vel = s.vel;
                self.world.entities.insert(s.id, e);
            }
            S2C::EntityMove { id, pos, yaw, pitch, head_yaw, on_ground } => {
                if let Some(e) = self.world.entities.get_mut(&id) {
                    e.target_pos = pos;
                    e.target_yaw = yaw;
                    e.target_pitch = pitch;
                    e.target_head_yaw = head_yaw;
                    e.interp_steps = 3;
                    e.on_ground = on_ground;
                }
            }
            S2C::EntityVelocity { id, vel } => {
                if id == self.entity_id {
                    self.player.body.vel = vel;
                } else if let Some(e) = self.world.entities.get_mut(&id) {
                    e.vel = vel;
                }
            }
            S2C::EntityMeta { id, meta } => {
                if let Some(e) = self.world.entities.get_mut(&id) {
                    e.meta = meta;
                }
            }
            S2C::EntityEquipment { id, slots } => {
                if let Some(e) = self.world.entities.get_mut(&id) {
                    for (i, st) in slots {
                        if let Some(s) = e.equipment.get_mut(i as usize) {
                            *s = st;
                        }
                    }
                }
            }
            S2C::EntityEvent { id, event } => {
                if id == self.entity_id {
                    match event {
                        EntityEvent::Hurt => self.player.hurt_time = 10,
                        EntityEvent::SwingMainHand | EntityEvent::SwingOffHand => self.player.swing(),
                        _ => {}
                    }
                } else if let Some(e) = self.world.entities.get_mut(&id) {
                    match event {
                        EntityEvent::SwingMainHand | EntityEvent::SwingOffHand => e.swing_ticks = 6,
                        EntityEvent::Hurt => e.hurt_ticks = 10,
                        EntityEvent::Special(10) => e.eat_ticks = 40,
                        EntityEvent::Death => {
                            e.hurt_ticks = 10;
                            e.death_ticks = 1;
                        }
                        _ => {}
                    }
                }
            }
            S2C::RemoveEntities { ids } => {
                for id in ids {
                    self.world.entities.remove(&id);
                }
            }
            S2C::CollectItem { item, collector, count: _ } => {
                // Animation de ramassage : l'objet file vers le collecteur puis disparaît.
                let target = if collector == self.entity_id {
                    Some(self.player.body.pos + DVec3::new(0.0, 0.8, 0.0))
                } else {
                    self.world.entities.get(&collector).map(|e| e.pos + DVec3::new(0.0, 0.8, 0.0))
                };
                if let (Some(t), Some(e)) = (target, self.world.entities.get_mut(&item)) {
                    e.target_pos = t;
                    e.interp_steps = 3;
                    e.death_ticks = 1;
                }
            }
            S2C::Time { world_age, day_time } => {
                self.world.world_age = world_age;
                self.world.day_time = day_time;
            }
            S2C::Weather { rain, thunder } => {
                self.world.rain = rain;
                self.world.thunder = thunder;
            }
            S2C::TabCompleteResult { id, start, matches } => self.tab_result = Some((id, start, matches)),
            S2C::Chat { text, kind } => match kind {
                ChatKind::ActionBar => self.action_bar = Some((text, 60)),
                _ => {
                    log::info!("[tchat] {}", crate::gui::text::strip_format(&text));
                    self.add_chat(text);
                }
            },
            S2C::Sound { name, pos, volume, pitch, category } => {
                self.events.push(SessionEvent::Sound { name, pos, volume, pitch, category })
            }
            S2C::Particles { kind, pos, spread, speed, count } => {
                self.events.push(SessionEvent::Particles { kind, pos, spread, speed, count })
            }
            S2C::BlockBreakProgress { breaker, pos, stage } => {
                if stage > 9 {
                    self.world.break_progress.remove(&pos);
                } else {
                    self.world.break_progress.insert(pos, (breaker, stage));
                }
            }
            S2C::BlockEvent { pos, kind, param } => {
                // Passerelle de l'End : recharge de 40 ticks (faisceau violet).
                if kind == 1 && voxel_core::registry().block_of(voxel_core::BlockGetter::get(&self.world, pos)).name == "end_gateway" {
                    let age = self.world.client_ticks;
                    self.world.gateway_beams.entry(pos).or_insert((None, None)).1 = Some(age);
                }
                self.world.block_events.push((pos, kind, param))
            }
            S2C::BossBar { id, name, progress, color, overlay, flags, remove } => {
                if remove {
                    self.boss_bars.retain(|b| b.id != id);
                } else if let Some(b) = self.boss_bars.iter_mut().find(|b| b.id == id) {
                    b.name = name;
                    b.progress = progress.clamp(0.0, 1.0);
                    b.color = color;
                    b.overlay = overlay;
                    b.flags = flags;
                } else {
                    let p = progress.clamp(0.0, 1.0);
                    self.boss_bars.push(BossBar { id, name, progress: p, shown: p, color, overlay, flags });
                }
            }
            S2C::Explosion { pos, power, knockback, destroyed } => {
                for p in destroyed {
                    self.world.set_block(p, voxel_core::registry::AIR);
                }
                self.player.body.vel += knockback;
                self.events.push(SessionEvent::Explosion(pos, power));
            }
            S2C::PlayerListAdd { id, name, mode } => {
                self.players.insert(id, (name, mode));
            }
            S2C::PlayerListRemove { id } => {
                self.players.remove(&id);
                self.pings.remove(&id);
            }
            S2C::PlayerListPing { id, ms } => {
                self.pings.insert(id, ms);
            }
            S2C::Respawn { dimension, mode } => {
                self.world.clear();
                self.boss_bars.clear();
                self.world.dimension = dimension;
                self.game_mode = mode;
                self.player.set_mode(mode);
                self.player.reset_after_respawn();
                self.dead = None;
                self.window = None;
                self.has_position = false;
                self.events.push(SessionEvent::Respawned);
            }
            S2C::Death { message } => {
                self.dead = Some(message.clone());
                self.events.push(SessionEvent::Death(message));
            }
            S2C::Effect { id, amplifier, duration, remove } => {
                if remove {
                    self.effects.remove(&id);
                } else {
                    self.effects.insert(id, (amplifier, duration));
                }
            }
            S2C::Title { title, subtitle } => self.title = Some(TitleState { title, subtitle, remaining: 100 }),
            S2C::OpenSignEditor { pos } => self.events.push(SessionEvent::SignEditor(pos)),
            S2C::Difficulty { difficulty } => self.difficulty = difficulty,
            // Air autoritaire du serveur (protocole v2) ; la simulation locale interpole entre deux envois.
            S2C::Air { air } => self.player.air = (air as i32).clamp(-20, 300),
            // Messages ajoutés au protocole après cette version du client : ignorés proprement.
            #[allow(unreachable_patterns)]
            other => log::debug!("message serveur non géré : {other:?}"),
        }
    }

    /// Tick client (20 Hz) : animations, interpolation des entités, minuteries.
    pub fn tick_world(&mut self) {
        self.ticks += 1;
        let held = self.held().clone();
        self.player.tick_equip(&held);
        if let Some((_, r)) = &mut self.action_bar {
            *r -= 1;
            if *r <= 0 {
                self.action_bar = None;
            }
        }
        if let Some(t) = &mut self.title {
            t.remaining -= 1;
            if t.remaining <= 0 {
                self.title = None;
            }
        }
        for e in self.effects.values_mut() {
            if e.1 > 0 {
                e.1 -= 1;
            }
        }
        // Joueur local répliqué comme entité (rendu à la 3e personne ; ignoré par le rendu en 1re personne).
        {
            let body = &self.player.body;
            let (pos, yaw, pitch, sneaking) = (body.pos, self.player.yaw, self.player.pitch, body.sneaking);
            let held = self.held().clone();
            let e = self.world.entities.entry(self.entity_id).or_insert_with(|| {
                ClientEntity::new(
                    self.entity_id,
                    voxel_net::EntityKind::Player { name: self.username.clone() },
                    pos,
                    yaw,
                    pitch,
                    yaw,
                    voxel_net::EntityMeta { health: 20.0, max_health: 20.0, ..Default::default() },
                )
            });
            e.target_pos = pos;
            e.target_yaw = yaw;
            e.target_pitch = pitch;
            e.target_head_yaw = yaw;
            e.interp_steps = 1;
            e.meta.sneaking = sneaking;
            e.equipment[0] = held;
        }
        let mut dead_items = Vec::new();
        for e in self.world.entities.values_mut() {
            e.prev_pos = e.pos;
            e.prev_yaw = e.yaw;
            e.prev_pitch = e.pitch;
            e.prev_head_yaw = e.head_yaw;
            e.prev_limb_swing_amount = e.limb_swing_amount;
            e.age += 1;
            if e.interp_steps > 0 {
                let k = e.interp_steps as f64;
                e.pos += (e.target_pos - e.pos) / k;
                e.yaw += wrap_degrees(e.target_yaw - e.yaw) / k as f32;
                e.pitch += (e.target_pitch - e.pitch) / k as f32;
                e.head_yaw += wrap_degrees(e.target_head_yaw - e.head_yaw) / k as f32;
                e.interp_steps -= 1;
            }
            let d = e.pos - e.prev_pos;
            let f = ((d.x * d.x + d.z * d.z).sqrt() as f32 * 4.0).min(1.0);
            e.limb_swing_amount += (f - e.limb_swing_amount) * 0.4;
            e.limb_swing += e.limb_swing_amount;
            e.swing_ticks = e.swing_ticks.saturating_sub(1);
            e.eat_ticks = e.eat_ticks.saturating_sub(1);
            e.hurt_ticks = e.hurt_ticks.saturating_sub(1);
            if e.death_ticks > 0 {
                e.death_ticks += 1;
                // Objets ramassés : retirés après l'animation ; mobs morts : 20 ticks (vanilla).
                let limit =
                    if matches!(e.kind, voxel_net::EntityKind::Item { .. } | voxel_net::EntityKind::ExperienceOrb { .. }) { 4 } else { 21 };
                if e.death_ticks >= limit {
                    dead_items.push(e.id);
                }
            }
        }
        for id in dead_items {
            self.world.entities.remove(&id);
        }
        for b in &mut self.boss_bars {
            // `ClientBossInfo.getPercent` : rattrapage progressif.
            b.shown += (b.progress - b.shown) * 0.25;
        }
        self.world.client_ticks += 1;
        self.tick_dragons();
    }

    /// Côté client du dragon : tampon circulaire, battements d'ailes (son), mort (explosions).
    fn tick_dragons(&mut self) {
        use voxel_game::end::phase::PhaseType;
        let mut fx: Vec<SessionEvent> = Vec::new();
        let tick = self.ticks;
        for e in self.world.entities.values_mut() {
            let voxel_net::EntityKind::Typed { type_name } = &e.kind else { continue };
            if type_name != "ender_dragon" {
                continue;
            }
            let d = e.dragon.get_or_insert_with(Default::default);
            let phase = PhaseType::from_id(e.meta.variant as i32).unwrap_or(PhaseType::HoldingPattern);
            let mut h = (e.id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ tick.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) | 1;
            let mut rnd = move || {
                h ^= h << 13;
                h ^= h >> 7;
                h ^= h << 17;
                (h >> 40) as f32 / (1u64 << 24) as f32
            };
            let flap_before = (d.anim_time * std::f32::consts::TAU).cos();
            d.prev_anim_time = d.anim_time;
            if e.meta.health <= 0.0 && e.meta.max_health > 0.0 {
                d.death_ticks += 1;
                // `onDeathUpdate` : gerbes d'explosion de 180 à 200 ticks ; explosions continues.
                let at = e.pos + DVec3::new((rnd() as f64 - 0.5) * 8.0, 2.0 + (rnd() as f64 - 0.5) * 4.0, (rnd() as f64 - 0.5) * 8.0);
                let big = (180..=200).contains(&d.death_ticks);
                fx.push(SessionEvent::Particles {
                    kind: if big { ParticleKind::LargeSmoke } else { ParticleKind::Explosion },
                    pos: at,
                    spread: glam::Vec3::splat(if big { 2.0 } else { 0.5 }),
                    speed: 0.0,
                    count: if big { 8 } else { 1 },
                });
                continue;
            }
            let v = e.pos - e.prev_pos;
            let mut f9 = 0.2 / ((v.x * v.x + v.z * v.z).sqrt() as f32 * 10.0 + 1.0);
            f9 *= 2f64.powf(v.y) as f32;
            d.anim_time += if phase.stationary() { 0.1 } else { f9 };
            if d.ring_index < 0 {
                for r in d.ring.iter_mut() {
                    *r = [e.yaw as f64, e.pos.y];
                }
            }
            d.ring_index = (d.ring_index + 1) & 63;
            d.ring[d.ring_index as usize] = [e.yaw as f64, e.pos.y];
            let flap = (d.anim_time * std::f32::consts::TAU).cos();
            if flap_before <= -0.3 && flap >= -0.3 {
                fx.push(SessionEvent::Sound {
                    name: "entity.ender_dragon.flap".into(),
                    pos: e.pos,
                    volume: 5.0,
                    pitch: 0.8 + rnd() * 0.3,
                    category: SoundCategory::Hostile,
                });
            }
            d.growl_time -= 1;
            if !phase.stationary() && d.growl_time < 0 {
                fx.push(SessionEvent::Sound {
                    name: "entity.ender_dragon.growl".into(),
                    pos: e.pos,
                    volume: 2.5,
                    pitch: 0.8 + rnd() * 0.3,
                    category: SoundCategory::Hostile,
                });
                d.growl_time = 200 + (rnd() * 200.0) as i32;
            }
        }
        self.events.extend(fx);
    }

    /// Ferme proprement la connexion.
    pub fn disconnect(&mut self) {
        let _ = self.link.tx.send(C2S::Disconnect);
    }
}

/// `MathHelper.wrapDegrees`.
pub fn wrap_degrees(d: f32) -> f32 {
    let mut f = d % 360.0;
    if f >= 180.0 {
        f -= 360.0;
    }
    if f < -180.0 {
        f += 360.0;
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_core::ChunkPos;

    fn session() -> (Session, Sender<S2C>, Receiver<C2S>) {
        let (ctx, crx) = crossbeam_channel::unbounded();
        let (stx, srx) = crossbeam_channel::unbounded();
        (Session::new(Link { tx: ctx, rx: srx, keep: None }, "Test", true), stx, crx)
    }

    #[test]
    fn handles_chunks_keepalive_and_teleport() {
        let (mut s, tx, rx) = session();
        let mut c = Chunk::new(ChunkPos::new(-1, 2));
        c.set_at(BlockPos::new(-5, 64, 40), 1);
        tx.send(S2C::ChunkData { pos: c.pos, data: lz4_flex::compress_prepend_size(&c.encode()) }).unwrap();
        tx.send(S2C::KeepAlive { id: 77 }).unwrap();
        tx.send(S2C::PlayerPosition { pos: DVec3::new(1.5, 70.0, -3.5), yaw: 90.0, pitch: 10.0, teleport_id: 5 }).unwrap();
        tx.send(S2C::ChunkData { pos: ChunkPos::new(0, 0), data: vec![1, 2, 3] }).unwrap(); // corrompu : ignoré
        s.poll();
        use voxel_core::BlockGetter;
        assert_eq!(s.world.block_state(BlockPos::new(-5, 64, 40)), Some(1));
        assert!(!s.world.is_loaded(ChunkPos::new(0, 0)));
        assert_eq!(rx.try_recv().unwrap(), C2S::KeepAlive { id: 77 });
        assert_eq!(rx.try_recv().unwrap(), C2S::TeleportAck { id: 5 });
        assert_eq!(s.player.body.pos, DVec3::new(1.5, 70.0, -3.5));
        assert!(s.has_position);
    }

    #[test]
    fn inventory_chat_and_entity_interpolation() {
        let (mut s, tx, _rx) = session();
        tx.send(S2C::SetSlot { window: 0, slot: 36, stack: ItemStack::of("stone", 12) }).unwrap();
        tx.send(S2C::SetSlot { window: 0, slot: 999, stack: ItemStack::of("stone", 1) }).unwrap(); // hors bornes : ignoré
        for i in 0..150 {
            tx.send(S2C::Chat { text: format!("m{i}"), kind: ChatKind::Chat }).unwrap();
        }
        let spawn = voxel_net::EntitySpawn {
            id: 9,
            kind: voxel_net::EntityKind::Typed { type_name: "pig".into() },
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            meta: Default::default(),
        };
        tx.send(S2C::SpawnEntity(spawn)).unwrap();
        tx.send(S2C::EntityMove { id: 9, pos: DVec3::new(3.0, 0.0, 0.0), yaw: 90.0, pitch: 0.0, head_yaw: 90.0, on_ground: true }).unwrap();
        s.poll();
        assert_eq!(s.held().count, 12);
        assert_eq!(s.chat.len(), CHAT_MAX);
        assert_eq!(s.chat.front().unwrap().text, "m149");
        // Interpolation sur 3 ticks vers la cible.
        s.tick_world();
        assert!((s.world.entities[&9].pos.x - 1.0).abs() < 1e-9);
        s.tick_world();
        s.tick_world();
        assert!((s.world.entities[&9].pos.x - 3.0).abs() < 1e-9);
        assert!((s.world.entities[&9].yaw - 90.0).abs() < 1e-3);
    }

    #[test]
    fn disconnect_is_reported() {
        let (mut s, tx, _rx) = session();
        drop(tx);
        s.poll();
        assert!(s.disconnected.is_some());
        assert!(matches!(s.events.last(), Some(SessionEvent::Disconnected(_))));
        assert_eq!(wrap_degrees(270.0), -90.0);
    }
}
