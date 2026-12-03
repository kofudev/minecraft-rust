//! Serveur autoritaire : boucle 20 Hz, sessions joueurs, chunks (chargement asynchrone,
//! streaming, déchargement), diffusion des modifications, sauvegarde automatique.
use crate::genpool::GenPool;
use crate::net::{Conn, Listener, PendingLogin, MAX_VIEW_DISTANCE};
use crate::storage::{self, LevelData, RegionStore};
use crate::{ServerError, WorldSettings};
use crossbeam_channel::{unbounded, Receiver, Sender};
use glam::DVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use voxel_core::chunk::NibbleArray;
use voxel_core::{registry, BlockEntity, BlockGetter, BlockPos, ChunkPos, Dimension, GameMode};
use voxel_game::entity::next_entity_id;
use voxel_game::player::{PlayerSave, PlayerState};
use voxel_game::Level;
use voxel_net::{ChatKind, EntityEvent, EntityId, EntityKind, EntityMeta, EntitySpawn, LoginInfo, C2S, S2C};

/// Durée d'un tick (20 Hz).
pub const TICK: Duration = Duration::from_millis(50);
/// Sauvegarde automatique (vanilla : 6000 ticks = 5 min).
pub const AUTOSAVE_TICKS: u64 = 6000;

#[derive(Clone, Debug)]
pub struct ServerOptions {
    pub motd: String,
    pub max_players: usize,
    /// Distance de vue maximale accordée aux clients.
    pub view_distance: u8,
    /// Serveur intégré (solo / LAN) : pas de keepalive pour le joueur local.
    pub integrated: bool,
    /// Joueurs autorisés à utiliser les commandes.
    pub ops: Vec<String>,
    /// Tout le monde peut utiliser les commandes (solo avec triches).
    pub cheats_for_all: bool,
    /// Threads de génération.
    pub gen_threads: usize,
    /// Chunks envoyés au maximum par joueur et par tick.
    pub chunks_per_tick: usize,
    /// Fichier `ops.json` à réécrire après `/op` (serveur dédié).
    pub ops_file: Option<PathBuf>,
    /// Dossier des plugins Rhai (`plugins/*.rhai` + `permissions.json`) ; `None` : aucun.
    pub plugins_dir: Option<PathBuf>,
    /// Dossier des mods de données (`mods/<nom>/data/...`) ; `None` : recettes de mods inchangées.
    pub mods_dir: Option<PathBuf>,
    /// Comptes des joueurs (`accounts.json`) ; `None` : en mémoire seulement.
    pub accounts_file: Option<PathBuf>,
    /// Mot de passe exigé pour se connecter par TCP (serveur dédié).
    pub require_password: bool,
}

impl Default for ServerOptions {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        Self {
            motd: "Un serveur Ferrocube".into(),
            max_players: 20,
            view_distance: 10,
            integrated: false,
            ops: Vec::new(),
            cheats_for_all: false,
            gen_threads: (cores.saturating_sub(1)).clamp(1, 3),
            chunks_per_tick: 10,
            ops_file: None,
            plugins_dir: None,
            mods_dir: None,
            accounts_file: None,
            require_password: false,
        }
    }
}

/// Contrôle partagé avec le thread serveur.
pub struct Control {
    pub stop: AtomicBool,
    pub(crate) logins: Sender<PendingLogin>,
    /// Statut public (liste multijoueur), partagé avec l'écoute TCP.
    pub(crate) status: crate::net::SharedStatus,
    pub console: Sender<String>,
    pub running: AtomicBool,
}

pub(crate) struct Session {
    pub p: PlayerState,
    pub conn: Conn,
    pub view_distance: u8,
    pub sent: FxHashSet<ChunkPos>,
    pub center: Option<(ChunkPos, u8)>,
    pub tracked: FxHashSet<EntityId>,
    pub ka_id: u64,
    pub ka_sent: Instant,
    pub ka_pending: bool,
    /// Latence mesurée au dernier keepalive (ms) et à diffuser dans la liste Tab.
    pub ping_ms: u32,
    pub ping_dirty: bool,
    pub kick: Option<String>,
    pub op: bool,
    /// Tick de la dernière complétion traitée (cadence limitée).
    pub last_tab: u64,
    pub last_broadcast: (DVec3, f32, f32),
    /// État « mort » déjà signalé aux plugins (`on_death`).
    pub plugin_dead: bool,
    /// Skin PNG 64x64 envoyée par le client (vide = skin par défaut).
    pub skin: Vec<u8>,
}

pub(crate) struct World {
    pub level: Level,
    /// Données de chunk encodées (cache partagé entre joueurs).
    cache: FxHashMap<ChunkPos, Arc<Vec<u8>>>,
    /// Chunks à garder chargés (rayon de chargement des joueurs).
    keep: FxHashSet<ChunkPos>,
    pub(crate) wanted_dirty: bool,
    /// Chunks retenus pour un transfert de dimension en cours (chunk -> tick d'expiration).
    pub(crate) tickets: FxHashMap<ChunkPos, u64>,
    /// Chunks dont la version persistée contient des entités (à réécrire même vides).
    ent_chunks: FxHashSet<ChunkPos>,
}

/// Mesures de durée de tick.
#[derive(Default, Clone, Debug)]
pub struct TickStats {
    pub durations_us: Vec<u32>,
}

impl TickStats {
    /// (p50, p95, max) en millisecondes.
    pub fn percentiles(&self) -> (f64, f64, f64) {
        if self.durations_us.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        let mut v = self.durations_us.clone();
        v.sort_unstable();
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize] as f64 / 1000.0;
        (at(0.5), at(0.95), *v.last().unwrap() as f64 / 1000.0)
    }
}

pub struct Server {
    pub(crate) dir: PathBuf,
    pub(crate) meta: LevelData,
    pub(crate) worlds: FxHashMap<Dimension, World>,
    pool: GenPool,
    stores: FxHashMap<Dimension, Arc<RegionStore>>,
    pub(crate) sessions: Vec<Session>,
    pub(crate) transfers: Vec<crate::dimension::Pending>,
    logins: Receiver<PendingLogin>,
    pub(crate) logins_tx: Sender<PendingLogin>,
    console: Receiver<String>,
    console_tx: Sender<String>,
    pub(crate) opts: ServerOptions,
    pub(crate) accounts: Arc<crate::accounts::Accounts>,
    pub(crate) status: crate::net::SharedStatus,
    pub(crate) tick: u64,
    pub(crate) stop_requested: bool,
    pub stats: TickStats,
    pub(crate) listener: Option<Listener>,
    saver: Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)>,
    _lock: std::fs::File,
    /// Sortie console (réponses aux commandes console).
    pub console_out: Vec<String>,
    /// Plugins Rhai (partagés avec les gardes de casse/pose des niveaux).
    pub(crate) plugins: crate::plugins::Plugins,
}

fn spiral() -> &'static [(i32, i32)] {
    static S: OnceLock<Vec<(i32, i32)>> = OnceLock::new();
    S.get_or_init(|| {
        let r = MAX_VIEW_DISTANCE as i32 + 3;
        let mut v: Vec<(i32, i32)> = (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).collect();
        v.sort_by_key(|&(x, z)| (x * x + z * z, x.abs().max(z.abs()), x, z));
        v
    })
}

fn nibble_bytes(n: &NibbleArray) -> Vec<u8> {
    match n.bytes() {
        Some(b) => b.to_vec(),
        None => {
            let v = n.is_uniform().unwrap_or(0);
            vec![v | (v << 4); 2048]
        }
    }
}

impl Server {
    /// Ouvre (ou crée) le monde `dir`.
    pub fn open(dir: &Path, settings: &WorldSettings, opts: ServerOptions) -> Result<Server, ServerError> {
        std::fs::create_dir_all(dir).map_err(|e| ServerError::Io(format!("{}: {e}", dir.display())))?;
        let lock_path = dir.join("session.lock");
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(|e| ServerError::Io(format!("{}: {e}", lock_path.display())))?;
        if lock.try_lock().is_err() {
            return Err(ServerError::WorldInUse(dir.display().to_string()));
        }
        let mut meta = match storage::read_level(dir) {
            Ok(Some(m)) => m,
            Ok(None) => LevelData {
                name: settings.name.clone(),
                seed: settings.seed.unwrap_or_else(|| voxel_game::rng::Rng::from_time().next_u64() as i64),
                game_mode: settings.game_mode,
                difficulty: settings.difficulty,
                hardcore: settings.hardcore,
                allow_cheats: settings.allow_cheats,
                ..Default::default()
            },
            Err(e) => return Err(ServerError::Storage(e.to_string())),
        };
        if meta.format_version > storage::LEVEL_FORMAT_VERSION {
            return Err(ServerError::Storage(format!("format de monde {} plus récent que ce jeu", meta.format_version)));
        }
        let mut gens: FxHashMap<Dimension, Arc<dyn voxel_world::ChunkGenerator>> = FxHashMap::default();
        let mut stores = FxHashMap::default();
        let mut worlds = FxHashMap::default();
        for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            gens.insert(dim, Arc::from(voxel_world::generator_for(dim, meta.seed)));
            stores.insert(dim, Arc::new(RegionStore::new(storage::dimension_dir(dir, dim))));
            let mut level = Level::new(dim, meta.seed);
            level.portals = crate::dimension::load_poi(dir, dim);
            if dim == Dimension::End {
                crate::dimension::load_fight(dir, &mut level, meta.seed);
            }
            level.rules = meta.rules.clone();
            level.difficulty = meta.difficulty;
            level.time = meta.world_age;
            level.day_time = meta.day_time;
            level.raining = meta.raining;
            worlds.insert(
                dim,
                World {
                    level,
                    cache: FxHashMap::default(),
                    keep: FxHashSet::default(),
                    wanted_dirty: true,
                    tickets: FxHashMap::default(),
                    ent_chunks: FxHashSet::default(),
                },
            );
        }
        if !meta.spawn_set {
            let sp = gens[&Dimension::Overworld].find_spawn();
            meta.spawn = [sp.x, sp.y, sp.z];
            meta.spawn_set = true;
        }
        meta.last_played = storage::now_millis();
        storage::write_level(dir, &meta).map_err(|e| ServerError::Storage(e.to_string()))?;
        let pool = GenPool::new(gens, stores.clone(), opts.gen_threads);
        let (logins_tx, logins) = unbounded();
        let (console_tx, console) = unbounded();
        // Écrivain de régions en arrière-plan (aucune E/S bloquante dans le tick).
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let saver_stores: Vec<Arc<RegionStore>> = stores.values().cloned().collect();
        let saver = std::thread::Builder::new()
            .name("region-writer".into())
            .spawn(move || {
                while !st.load(Ordering::Relaxed) {
                    for s in &saver_stores {
                        if s.has_pending() {
                            if let Err(e) = s.flush() {
                                log::error!("sauvegarde des régions : {e}");
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
            .map_err(|e| ServerError::Io(e.to_string()))?;
        log::info!("Monde « {} » ouvert (graine {}, {})", meta.name, meta.seed, dir.display());
        // Mods de données (recettes) puis plugins ; la garde des plugins est installée dans chaque niveau.
        if let Some(d) = &opts.mods_dir {
            crate::mods::load_and_install(d);
        }
        let plugins = crate::plugins::Plugins::new(opts.plugins_dir.clone());
        for line in plugins.lock().reload() {
            log::info!("{line}");
        }
        for w in worlds.values_mut() {
            w.level.block_guard = Some(plugins.guard());
        }
        Ok(Server {
            dir: dir.to_path_buf(),
            meta,
            worlds,
            pool,
            stores,
            sessions: Vec::new(),
            transfers: Vec::new(),
            logins,
            logins_tx,
            console,
            console_tx,
            accounts: Arc::new(crate::accounts::Accounts::load(opts.accounts_file.clone(), opts.require_password)),
            status: Arc::new(std::sync::Mutex::new(voxel_net::status::ServerStatus {
                motd: opts.motd.clone(),
                online: 0,
                max: opts.max_players as u32,
                sample: Vec::new(),
                protocol: voxel_net::PROTOCOL_VERSION,
                version: format!("Ferrocube {} (Java 1.16.5)", env!("CARGO_PKG_VERSION")),
                password: opts.require_password,
            })),
            opts,
            tick: 0,
            stop_requested: false,
            stats: TickStats::default(),
            listener: None,
            saver: Some((stop, saver)),
            _lock: lock,
            console_out: Vec::new(),
            plugins,
        })
    }

    pub fn control(&self) -> Arc<Control> {
        Arc::new(Control {
            stop: AtomicBool::new(false),
            logins: self.logins_tx.clone(),
            status: self.status.clone(),
            console: self.console_tx.clone(),
            running: AtomicBool::new(true),
        })
    }

    pub fn bind(&mut self, addr: std::net::SocketAddr) -> Result<std::net::SocketAddr, ServerError> {
        let l = Listener::bind(addr, self.logins_tx.clone(), self.accounts.clone(), self.status.clone())
            .map_err(|e| ServerError::Io(format!("bind {addr} : {e}")))?;
        let a = l.addr;
        self.listener = Some(l);
        Ok(a)
    }

    /// Connecte un joueur par lien mémoire (solo, tests, mesures). Premier message : `Login`.
    pub fn connect_local(&self, username: &str, view_distance: u8) -> Result<crate::ClientLink, ServerError> {
        if !storage::valid_username(username) {
            return Err(ServerError::InvalidName(username.to_string()));
        }
        let (link, conn) = crate::net::local_pair();
        self.logins_tx
            .send(PendingLogin {
                username: username.to_string(),
                view_distance: view_distance.clamp(2, MAX_VIEW_DISTANCE),
                skin: Vec::new(),
                conn,
            })
            .map_err(|_| ServerError::Crashed)?;
        Ok(link)
    }

    pub fn player_count(&self) -> usize {
        self.sessions.len()
    }
    pub fn world_dir(&self) -> &Path {
        &self.dir
    }
    pub fn level(&self, dim: Dimension) -> Option<&Level> {
        self.worlds.get(&dim).map(|w| &w.level)
    }
    pub fn level_mut(&mut self, dim: Dimension) -> Option<&mut Level> {
        self.worlds.get_mut(&dim).map(|w| &mut w.level)
    }

    /// Boucle principale jusqu'à `control.stop` ou `/stop`, puis sauvegarde.
    pub fn run(mut self, control: Arc<Control>) {
        let mut next = Instant::now();
        while !control.stop.load(Ordering::Relaxed) && !self.stop_requested {
            let now = Instant::now();
            if now < next {
                std::thread::sleep((next - now).min(TICK));
                continue;
            }
            self.tick_once();
            next += TICK;
            let behind = Instant::now().saturating_duration_since(next);
            if behind > TICK * 40 {
                log::warn!("Le serveur ne suit pas : {} ticks sautés", behind.as_millis() / 50);
                next = Instant::now();
            }
        }
        self.shutdown();
        control.running.store(false, Ordering::Relaxed);
    }

    /// Un tick complet (public pour les tests et les mesures).
    pub fn tick_once(&mut self) {
        let t0 = Instant::now();
        self.tick += 1;
        self.accept_logins();
        while let Ok(line) = self.console.try_recv() {
            let out = crate::commands::execute(self, None, &line);
            for l in out {
                log::info!("{l}");
                self.console_out.push(l);
            }
        }
        self.process_messages();
        self.apply_plugin_actions();
        self.process_portals();
        self.tick_end_fight();
        self.tick_time();
        self.manage_chunks();
        // Tick des niveaux habités.
        let dims: Vec<Dimension> = self.worlds.keys().copied().collect();
        for dim in dims {
            let positions: Vec<(EntityId, DVec3)> =
                self.sessions.iter().filter(|s| s.p.dimension == dim && !s.p.dead).map(|s| (s.p.id, s.p.body.pos)).collect();
            if positions.is_empty() {
                continue;
            }
            let ticking: FxHashSet<ChunkPos> = positions
                .iter()
                .flat_map(|(_, p)| {
                    let c = ChunkPos::from_world(*p);
                    (-8..=8).flat_map(move |dx| (-8..=8).map(move |dz| c.offset(dx, dz)))
                })
                .collect();
            let w = self.worlds.get_mut(&dim).unwrap();
            w.level.player_positions = positions;
            w.level.players =
                self.sessions.iter().filter(|s| s.p.dimension == dim).map(|s| voxel_game::mob::PlayerInfo::of(&s.p)).collect();
            w.level.mobs.world_spawn = self.meta.spawn_pos();
            // Graine du monde pour les chunks à slime (`seedSlimeChunk`).
            w.level.mobs.world_seed = self.meta.seed;
            w.level.tick(&ticking);
        }
        // Joueurs.
        for s in self.sessions.iter_mut() {
            let Some(w) = self.worlds.get_mut(&s.p.dimension) else { continue };
            s.p.tick(&mut w.level);
            s.p.pickup(&mut w.level);
            voxel_game::mob::apply_player_effects(&mut w.level, &mut s.p);
        }
        // Événements de plugins du tick (morts, casses différées) puis leurs actions.
        self.detect_plugin_deaths();
        self.apply_plugin_actions();
        self.tick_sleep();
        self.broadcast();
        self.keepalive();
        self.flush_sessions();
        if self.tick.is_multiple_of(AUTOSAVE_TICKS) {
            self.save_all(false);
        }
        let d = t0.elapsed().as_micros().min(u32::MAX as u128) as u32;
        if self.stats.durations_us.len() >= 72000 {
            self.stats.durations_us.drain(..36000);
        }
        self.stats.durations_us.push(d);
    }

    // ---------------------------------------------------------------- connexions

    fn accept_logins(&mut self) {
        while let Ok(pl) = self.logins.try_recv() {
            self.login(pl);
        }
    }

    fn login(&mut self, pl: PendingLogin) {
        let PendingLogin { username, view_distance, skin, conn } = pl;
        // Même nom déjà connecté : sans authentification (LAN), on REFUSE la nouvelle connexion plutôt
        // que d'expulser l'ancienne (sinon n'importe qui peut éjecter un joueur en usurpant son nom).
        if self.sessions.iter().any(|s| s.p.name.eq_ignore_ascii_case(&username)) {
            let _ = conn.send(S2C::Disconnect { reason: "Un joueur portant ce nom est déjà connecté".into() });
            return;
        }
        if self.sessions.len() >= self.opts.max_players {
            let _ = conn.send(S2C::Disconnect { reason: "Le serveur est plein".into() });
            return;
        }
        let save = match storage::read_player(&self.dir, &username) {
            Ok(Some(s)) => s,
            Ok(None) => {
                let sp = self.meta.spawn_pos();
                PlayerSave {
                    pos: [sp.x as f64 + 0.5, sp.y as f64, sp.z as f64 + 0.5],
                    game_mode: self.meta.game_mode,
                    ..Default::default()
                }
            }
            Err(e) => {
                log::error!("données de {username} illisibles ({e}) : nouveau joueur");
                let sp = self.meta.spawn_pos();
                PlayerSave {
                    pos: [sp.x as f64 + 0.5, sp.y as f64, sp.z as f64 + 0.5],
                    game_mode: self.meta.game_mode,
                    ..Default::default()
                }
            }
        };
        let id = next_entity_id();
        let mut p = PlayerState::new(id, &username, save);
        let vd = view_distance.min(self.opts.view_distance).max(2);
        let level = &self.worlds[&p.dimension].level;
        let info = LoginInfo {
            entity_id: id,
            username: username.clone(),
            game_mode: p.mode,
            dimension: p.dimension,
            difficulty: self.meta.difficulty,
            spawn: self.meta.spawn_pos(),
            pos: p.body.pos,
            yaw: p.body.yaw,
            pitch: p.body.pitch,
            world_age: level.time,
            day_time: level.day_time,
            view_distance: vd,
            hardcore: self.meta.hardcore,
            world_name: self.meta.name.clone(),
            seed: if self.opts.integrated { self.meta.seed } else { 0 },
        };
        if !conn.send(S2C::Login(info)) {
            return;
        }
        let _ = conn.send(S2C::Difficulty { difficulty: self.meta.difficulty });
        let _ = conn.send(S2C::Time { world_age: level.time, day_time: level.day_time });
        let rain = if self.meta.raining { 1.0 } else { 0.0 };
        let _ = conn.send(S2C::Weather { rain, thunder: if self.meta.thundering { 1.0 } else { 0.0 } });
        p.send_full_state();
        let pos = p.body.pos;
        p.teleport(pos);
        if p.dead {
            p.out.push(S2C::Death { message: format!("{} est mort", p.name) });
        }
        for other in &self.sessions {
            let _ = conn.send(S2C::PlayerListAdd { id: other.p.id, name: other.p.name.clone(), mode: other.p.mode });
        }
        let _ = conn.send(S2C::PlayerListAdd { id, name: username.clone(), mode: p.mode });
        for other in &self.sessions {
            let _ = other.conn.send(S2C::PlayerListAdd { id, name: username.clone(), mode: p.mode });
        }
        // Skins : celles des joueurs déjà là pour le nouveau, la sienne pour tous (lui compris).
        for other in self.sessions.iter().filter(|o| !o.skin.is_empty()) {
            let _ = conn.send(S2C::PlayerSkin { name: other.p.name.clone(), png: other.skin.clone() });
        }
        if !skin.is_empty() {
            let _ = conn.send(S2C::PlayerSkin { name: username.clone(), png: skin.clone() });
            for other in &self.sessions {
                let _ = other.conn.send(S2C::PlayerSkin { name: username.clone(), png: skin.clone() });
            }
        }
        let op = self.opts.cheats_for_all || self.opts.ops.iter().any(|o| o.eq_ignore_ascii_case(&username));
        let dead = p.dead;
        log::info!("{username} a rejoint la partie ({})", conn.remote.map(|a| a.to_string()).unwrap_or_else(|| "local".into()));
        self.broadcast_chat(&format!("{username} joined the game"), ChatKind::System);
        self.sessions.push(Session {
            p,
            conn,
            view_distance: vd,
            sent: FxHashSet::default(),
            center: None,
            tracked: FxHashSet::default(),
            ka_id: 0,
            ka_sent: Instant::now(),
            ka_pending: false,
            ping_ms: 0,
            ping_dirty: false,
            kick: None,
            op,
            last_tab: 0,
            last_broadcast: (DVec3::NAN, 0.0, 0.0),
            plugin_dead: dead,
            skin,
        });
        if let Some(w) = self.worlds.get_mut(&self.sessions.last().unwrap().p.dimension) {
            w.wanted_dirty = true;
        }
        let info = self.sessions.last().map(|s| crate::plugins::PlayerInfo::of(&s.p, s.op).to_dynamic());
        if let Some(info) = info {
            self.plugin_event("on_join", vec![info], None);
        }
    }

    pub(crate) fn broadcast_chat(&mut self, text: &str, kind: ChatKind) {
        for s in &self.sessions {
            let _ = s.conn.send(S2C::Chat { text: text.to_string(), kind });
        }
    }

    fn remove_kicked(&mut self) {
        let mut i = 0;
        while i < self.sessions.len() {
            let closed = self.sessions[i].kick.is_some();
            if !closed {
                i += 1;
                continue;
            }
            let mut s = self.sessions.remove(i);
            let reason = s.kick.take().unwrap_or_default();
            let _ = s.conn.send(S2C::Disconnect { reason: reason.clone() });
            if let Some(w) = self.worlds.get_mut(&s.p.dimension) {
                if s.p.window.is_some() {
                    s.p.close_window(&mut w.level);
                }
                w.wanted_dirty = true;
            }
            if let Err(e) = storage::write_player(&self.dir, &s.p.name, &s.p.to_save()) {
                log::error!("sauvegarde de {} impossible : {e}", s.p.name);
            }
            log::info!("{} a quitté la partie ({reason})", s.p.name);
            let info = crate::plugins::PlayerInfo::of(&s.p, s.op).to_dynamic();
            let id = s.p.id;
            let name = s.p.name.clone();
            for o in &mut self.sessions {
                let _ = o.conn.send(S2C::PlayerListRemove { id });
                if o.tracked.remove(&id) {
                    let _ = o.conn.send(S2C::RemoveEntities { ids: vec![id] });
                }
            }
            self.broadcast_chat(&format!("{name} left the game"), ChatKind::System);
            self.plugin_event("on_quit", vec![info, reason.into()], None);
        }
    }

    // ---------------------------------------------------------------- messages

    fn process_messages(&mut self) {
        let mut commands: Vec<(usize, String)> = Vec::new();
        let plugin_cmds = self.plugins.lock().command_names();
        let n = self.sessions.len();
        for i in 0..n {
            // Boîtes des joueurs (pose de blocs).
            let blockers: Vec<(Dimension, voxel_core::Aabb)> = self
                .sessions
                .iter()
                .filter(|s| !s.p.dead && s.p.mode != GameMode::Spectator)
                .map(|s| (s.p.dimension, s.p.aabb()))
                .collect();
            let player_names: Vec<String> = self.sessions.iter().map(|s| s.p.name.clone()).collect();
            for _ in 0..512 {
                let msg = match self.sessions[i].conn.rx.try_recv() {
                    Ok(m) => m,
                    Err(crossbeam_channel::TryRecvError::Empty) => break,
                    Err(crossbeam_channel::TryRecvError::Disconnected) => {
                        let r = self.sessions[i].conn.close_reason().unwrap_or_else(|| "Déconnecté".into());
                        self.sessions[i].kick.get_or_insert(r);
                        break;
                    }
                };
                let s = &mut self.sessions[i];
                let dim = s.p.dimension;
                let Some(w) = self.worlds.get_mut(&dim) else { break };
                let level = &mut w.level;
                match msg {
                    C2S::Hello { .. } => {}
                    C2S::KeepAlive { id } => {
                        if id == s.ka_id && s.ka_pending {
                            s.ka_pending = false;
                            s.ping_ms = s.ka_sent.elapsed().as_millis().min(u32::MAX as u128) as u32;
                            s.ping_dirty = true;
                        }
                    }
                    C2S::Move { pos, yaw, pitch, on_ground } => s.p.handle_move(level, pos, yaw, pitch, on_ground),
                    C2S::TeleportAck { id } => s.p.teleport_ack(id),
                    C2S::PlayerState { sneaking, sprinting, flying } => s.p.handle_player_state(sneaking, sprinting, flying),
                    C2S::Dig { pos, .. } | C2S::UseItemOn { pos, .. } | C2S::PickBlock { pos } | C2S::UpdateSign { pos, .. }
                        if !pos.is_sane() =>
                    {
                        log::warn!("{} : position hors limites ignorée", s.p.name);
                    }
                    C2S::Dig { action, pos, face } => s.p.handle_dig(level, action, pos, face),
                    C2S::UseItemOn { pos, face, cursor, hand, inside: _ } => {
                        let boxes: Vec<voxel_core::Aabb> = blockers.iter().filter(|(d, _)| *d == dim).map(|(_, b)| *b).collect();
                        s.p.handle_use_item_on(level, pos, face, cursor, hand, &boxes);
                    }
                    C2S::UseItem { hand } => s.p.handle_use_item(level, hand),
                    C2S::ReleaseUseItem => s.p.handle_release_use(level),
                    C2S::SwingArm { hand } => {
                        let event = if hand == voxel_core::Hand::Main { EntityEvent::SwingMainHand } else { EntityEvent::SwingOffHand };
                        level.broadcast(ChunkPos::from_world(s.p.body.pos), Some(s.p.id), S2C::EntityEvent { id: s.p.id, event });
                    }
                    C2S::AttackEntity { id } => crate::combat::attack(level, &mut s.p, id),
                    C2S::InteractEntity { id, .. } => {
                        voxel_game::mob::interact(level, &mut s.p, id);
                    }
                    C2S::SelectHotbar { slot } => s.p.handle_select(slot),
                    C2S::SwapHands => s.p.handle_swap_hands(),
                    C2S::DropHeld { whole_stack } => s.p.handle_drop_held(level, whole_stack),
                    C2S::ClickSlot { window, slot, button, mode } => s.p.handle_click(level, window, slot, button, mode),
                    C2S::CloseWindow { .. } => s.p.close_window(level),
                    C2S::CreativeSetSlot { slot, stack } => s.p.handle_creative_set(level, slot, stack),
                    C2S::WindowButton { window, button } => s.p.handle_window_button(level, window, button),
                    C2S::UpdateSign { pos, lines } => update_sign(level, &s.p, pos, lines),
                    C2S::Chat { text } => {
                        // Borne AVANT le filtrage : le coût reste O(1 Kio) quel que soit le texte reçu.
                        let t: String = text.chars().take(1024).filter(|c| !c.is_control() && *c != '§').take(256).collect();
                        let t = t.trim().to_string();
                        // Commandes et tchat différés (événements de plugins après la lecture des messages).
                        if !t.is_empty() {
                            commands.push((i, t));
                        }
                    }
                    C2S::Respawn => {
                        if s.p.dead && s.p.dimension != Dimension::Overworld {
                            // Mort hors Overworld : retour en Overworld (traité par `process_portals`).
                            s.p.portal.request = Some(voxel_game::portal::PortalRequest {
                                dest: Dimension::Overworld,
                                kind: voxel_game::portal::PortalKind::Respawn,
                                axis: voxel_core::Axis::X,
                            });
                        } else if s.p.dead {
                            let spawn = respawn_point(level, &s.p, &self.meta);
                            s.p.respawn(spawn);
                        }
                    }
                    C2S::Settings { view_distance } => {
                        s.view_distance = view_distance.clamp(2, self.opts.view_distance.max(2));
                        w.wanted_dirty = true;
                    }
                    C2S::LeaveBed => s.p.wake_up(),
                    C2S::PickBlock { pos } => s.p.handle_pick_block(level, pos),
                    // Complétion : cadence limitée (au plus une requête tous les 2 ticks, les autres sont ignorées).
                    C2S::TabComplete { id, text } => {
                        if self.tick >= s.last_tab + 2 {
                            s.last_tab = self.tick;
                            let (start, matches) = crate::completion::complete_ext(&text, s.op, &player_names, &plugin_cmds);
                            let _ = s.conn.send(S2C::TabCompleteResult { id, start, matches });
                        }
                    }
                    C2S::RenameItem { name } => s.p.rename_item(level, &name),
                    C2S::Disconnect => {
                        s.kick.get_or_insert_with(|| "Déconnecté".into());
                    }
                }
                if self.sessions[i].kick.is_some() {
                    break;
                }
            }
        }
        for (i, text) in commands {
            let Some(s) = self.sessions.get(i) else { continue };
            let (name, info) = (s.p.name.clone(), crate::plugins::PlayerInfo::of(&s.p, s.op).to_dynamic());
            if let Some(cmd) = text.strip_prefix('/') {
                // `on_command` (annulable) puis exécution.
                if self.plugin_event("on_command", vec![info, cmd.to_string().into()], None).cancelled {
                    continue;
                }
                let out = crate::commands::execute(self, Some(i), cmd);
                if let Some(s) = self.sessions.get(i) {
                    for l in out {
                        let _ = s.conn.send(S2C::Chat { text: l, kind: ChatKind::System });
                    }
                }
            } else {
                // `on_chat` (annulable ; un plugin peut remplacer le texte).
                let ev = self.plugin_event("on_chat", vec![info, text.clone().into()], Some(1));
                if ev.cancelled {
                    continue;
                }
                let t: String = ev.text.map(|t| t.chars().filter(|c| *c != '§').take(256).collect()).unwrap_or(text);
                if t.trim().is_empty() {
                    continue;
                }
                let line = format!("<{name}> {t}");
                log::info!("{line}");
                for o in &self.sessions {
                    let _ = o.conn.send(S2C::Chat { text: line.clone(), kind: ChatKind::Chat });
                }
            }
        }
        self.remove_kicked();
    }

    // ---------------------------------------------------------------- temps, météo, sommeil

    fn tick_time(&mut self) {
        let ow = &self.worlds[&Dimension::Overworld].level;
        self.meta.world_age = ow.time;
        self.meta.day_time = ow.day_time;
        // Cycle météo naturel (simplifié de `ServerWorld.tick`).
        if self.meta.rules.do_daylight_cycle {
            let rng_val = (self.tick.wrapping_mul(6364136223846793005) >> 33) as i32;
            // `ServerWorld.tick` 1.16.5 : un minuteur nul est d'abord initialisé (sans changer la météo) ;
            // la météo ne bascule qu'à l'expiration d'un minuteur en cours. Un monde neuf commence donc au sec.
            if self.meta.rain_time <= 0 {
                self.meta.rain_time =
                    if self.meta.raining { 12000 + rng_val.rem_euclid(12000) } else { 12000 + rng_val.rem_euclid(168000) };
            } else {
                self.meta.rain_time -= 1;
                if self.meta.rain_time <= 0 {
                    self.meta.raining = !self.meta.raining;
                    self.send_weather();
                }
            }
        }
        for w in self.worlds.values_mut() {
            w.level.raining = self.meta.raining;
        }
        if self.tick.is_multiple_of(20) {
            let (age, day) = (self.meta.world_age, self.meta.day_time);
            for s in &self.sessions {
                let _ = s.conn.send(S2C::Time { world_age: age, day_time: day });
            }
        }
    }

    pub(crate) fn send_weather(&mut self) {
        let rain = if self.meta.raining { 1.0 } else { 0.0 };
        let thunder = if self.meta.thundering && self.meta.raining { 1.0 } else { 0.0 };
        for s in &self.sessions {
            let _ = s.conn.send(S2C::Weather { rain, thunder });
        }
    }

    /// Passe la nuit si tous les joueurs de l'Overworld dorment depuis 100 ticks.
    fn tick_sleep(&mut self) {
        let ow: Vec<&Session> =
            self.sessions.iter().filter(|s| s.p.dimension == Dimension::Overworld && s.p.mode != GameMode::Spectator).collect();
        if ow.is_empty() || !ow.iter().all(|s| s.p.sleeping.is_some() && s.p.sleep_ticks >= 100) {
            return;
        }
        let w = &mut self.worlds.get_mut(&Dimension::Overworld).unwrap().level;
        let t = w.day_time;
        w.day_time = t + 24000 - t % 24000;
        self.meta.raining = false;
        self.meta.thundering = false;
        for s in &mut self.sessions {
            s.p.wake_up();
        }
        self.send_weather();
    }

    // ---------------------------------------------------------------- chunks

    fn manage_chunks(&mut self) {
        // Distance de vue / centre des joueurs.
        for s in &mut self.sessions {
            let c = (ChunkPos::from_world(s.p.body.pos), s.view_distance);
            if s.center != Some(c) {
                s.center = Some(c);
                if let Some(w) = self.worlds.get_mut(&s.p.dimension) {
                    w.wanted_dirty = true;
                }
            }
        }
        let dims: Vec<Dimension> = self.worlds.keys().copied().collect();
        for dim in &dims {
            let dirty = self.worlds[dim].wanted_dirty || self.tick.is_multiple_of(40);
            if !dirty {
                continue;
            }
            let mut prio: FxHashMap<ChunkPos, i64> = FxHashMap::default();
            let mut keep = FxHashSet::default();
            for s in self.sessions.iter().filter(|s| s.p.dimension == *dim) {
                let c = ChunkPos::from_world(s.p.body.pos);
                let load = s.view_distance as i32 + 1;
                for &(dx, dz) in spiral() {
                    let cheb = dx.abs().max(dz.abs());
                    if cheb > load + 2 {
                        continue;
                    }
                    let p = c.offset(dx, dz);
                    keep.insert(p);
                    if cheb <= load {
                        let d = (dx * dx + dz * dz) as i64;
                        let e = prio.entry(p).or_insert(d);
                        *e = (*e).min(d);
                    }
                }
            }
            let w = self.worlds.get_mut(dim).unwrap();
            w.tickets.retain(|_, exp| *exp > self.tick);
            for cp in w.tickets.keys() {
                keep.insert(*cp);
                prio.entry(*cp).or_insert(0);
            }
            let wanted: Vec<(ChunkPos, i64)> = prio.into_iter().filter(|(p, _)| !w.level.chunks.contains_key(p)).collect();
            self.pool.set_wanted(*dim, &wanted);
            w.keep = keep;
            w.wanted_dirty = false;
        }
        // Intégration des chunks générés/chargés (bornée par tick).
        let deadline = Instant::now() + Duration::from_millis(20);
        let mut n = 0;
        while let Ok(r) = self.pool.results.try_recv() {
            let Some(w) = self.worlds.get_mut(&r.dim) else { continue };
            if w.keep.contains(&r.chunk.pos) && !w.level.chunks.contains_key(&r.chunk.pos) {
                let pos = r.chunk.pos;
                let secs = w.level.insert_chunk(r.chunk);
                w.level.light_dirty.extend(secs);
                // Entités persistées, ou groupes d'animaux à la génération (`performWorldGenSpawning`).
                if let Some(data) = self.stores[&r.dim].take_entities(pos) {
                    if voxel_game::entity::load_chunk_entities(&mut w.level, &data) > 0 {
                        w.ent_chunks.insert(pos);
                    }
                } else if !r.from_disk {
                    voxel_game::spawn::populate_chunk(&mut w.level, pos);
                }
            }
            n += 1;
            if n >= 64 || Instant::now() > deadline {
                break;
            }
        }
        // Streaming vers les joueurs (spirale du plus proche au plus loin).
        let budget = self.opts.chunks_per_tick;
        for s in &mut self.sessions {
            let Some(w) = self.worlds.get_mut(&s.p.dimension) else { continue };
            let c = ChunkPos::from_world(s.p.body.pos);
            let vd = s.view_distance as i32;
            let mut sent = 0;
            for &(dx, dz) in spiral() {
                if dx.abs().max(dz.abs()) > vd {
                    continue;
                }
                if sent >= budget {
                    break;
                }
                let p = c.offset(dx, dz);
                if s.sent.contains(&p) {
                    continue;
                }
                let Some(chunk) = w.level.chunks.get(&p) else { continue };
                let data = w.cache.entry(p).or_insert_with(|| Arc::new(storage::encode_chunk(chunk))).clone();
                if !s.conn.send(S2C::ChunkData { pos: p, data: (*data).clone() }) {
                    s.kick.get_or_insert_with(|| "Client trop lent".into());
                    break;
                }
                s.sent.insert(p);
                sent += 1;
            }
            let far: Vec<ChunkPos> = s.sent.iter().filter(|p| p.chebyshev(c) > vd + 1).copied().collect();
            for p in far {
                s.sent.remove(&p);
                let _ = s.conn.send(S2C::UnloadChunk { pos: p });
            }
        }
        // Déchargement des chunks sans joueur (sauvegardés s'ils sont modifiés).
        if self.tick.is_multiple_of(20) {
            for dim in dims {
                let w = self.worlds.get_mut(&dim).unwrap();
                let gone: Vec<ChunkPos> = w.level.chunks.keys().filter(|p| !w.keep.contains(p)).copied().collect();
                let gone_set: FxHashSet<ChunkPos> = gone.iter().copied().collect();
                let mut ents = voxel_game::entity::save_chunk_entities(&w.level, &gone_set);
                for p in gone {
                    if let Some(mut c) = w.level.chunks.remove(&p) {
                        let e = ents.remove(&p);
                        if c.dirty || e.is_some() || w.ent_chunks.contains(&p) {
                            c.dirty = false;
                            self.stores[&dim].queue_with_entities(Arc::from(c), e);
                        }
                    }
                    w.cache.remove(&p);
                    w.ent_chunks.remove(&p);
                    // Entités du chunk : sauvegardées avec lui ci-dessus, retirées du monde.
                    let ids: Vec<EntityId> = w.level.entities.map.iter().filter(|(_, e)| e.chunk() == p).map(|(id, _)| *id).collect();
                    for id in ids {
                        w.level.entities.remove(id);
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------- diffusion

    fn broadcast(&mut self) {
        let dims: Vec<Dimension> = self.worlds.keys().copied().collect();
        for dim in dims {
            let w = self.worlds.get_mut(&dim).unwrap();
            let changes = w.level.take_block_changes();
            for (cp, _) in &changes {
                w.cache.remove(cp);
            }
            let light: Vec<_> = w.level.light_dirty.drain().collect();
            let events: Vec<_> = std::mem::take(&mut w.level.events);
            let be_dirty: Vec<BlockPos> = w.level.be_dirty.drain().collect();
            let mut light_msgs = Vec::new();
            for sp in light {
                if !(0..16).contains(&sp.y) {
                    continue;
                }
                let cp = sp.chunk();
                w.cache.remove(&cp);
                if let Some(c) = w.level.chunks.get(&cp) {
                    let y = sp.y as usize;
                    light_msgs.push((
                        cp,
                        S2C::LightUpdate {
                            pos: cp,
                            section: y as u8,
                            sky: nibble_bytes(&c.sky_light[y]),
                            block: nibble_bytes(&c.block_light[y]),
                        },
                    ));
                }
            }
            let mut be_msgs = Vec::new();
            for p in be_dirty {
                if let Some(be @ (BlockEntity::Sign { .. } | BlockEntity::Bed { .. })) = w.level.block_entity(p) {
                    if let Ok(json) = serde_json::to_string(be) {
                        be_msgs.push((p.chunk(), S2C::BlockEntityData { pos: p, json }));
                    }
                }
            }
            for s in self.sessions.iter_mut().filter(|s| s.p.dimension == dim) {
                for (cp, list) in &changes {
                    if !s.sent.contains(cp) {
                        continue;
                    }
                    let m = if list.len() == 1 {
                        S2C::BlockUpdate { pos: list[0].0, state: list[0].1 }
                    } else {
                        S2C::MultiBlockUpdate { updates: list.clone() }
                    };
                    s.p.out.push(m);
                }
                for (cp, m) in light_msgs.iter().chain(be_msgs.iter()) {
                    if s.sent.contains(cp) {
                        s.p.out.push(m.clone());
                    }
                }
                for e in &events {
                    if Some(s.p.id) != e.exclude && s.sent.contains(&e.chunk) {
                        s.p.out.push(e.msg.clone());
                    }
                }
            }
            self.track_entities(dim);
        }
        // Messages de mort / chat produits par les joueurs.
        let chats: Vec<String> = self.sessions.iter_mut().flat_map(|s| std::mem::take(&mut s.p.chat_out)).collect();
        for c in chats {
            log::info!("{c}");
            self.broadcast_chat(&c, ChatKind::System);
        }
    }

    /// Apparition / mouvement / disparition des entités et des autres joueurs.
    fn track_entities(&mut self, dim: Dimension) {
        let tick = self.tick;
        let w = self.worlds.get_mut(&dim).unwrap();
        let level = &mut w.level;
        let removed: Vec<EntityId> = std::mem::take(&mut level.entities.removed);
        let collected = std::mem::take(&mut level.entities.collected);
        type PlayerView = (EntityId, String, DVec3, f32, f32, bool, bool, GameMode);
        let players: Vec<PlayerView> = self
            .sessions
            .iter()
            .filter(|s| s.p.dimension == dim)
            .map(|s| (s.p.id, s.p.name.clone(), s.p.body.pos, s.p.body.yaw, s.p.body.pitch, s.p.body.on_ground, s.p.dead, s.p.mode))
            .collect();
        let moved_players: FxHashSet<EntityId> = self
            .sessions
            .iter_mut()
            .filter(|s| s.p.dimension == dim)
            .filter_map(|s| {
                let now = (s.p.body.pos, s.p.body.yaw, s.p.body.pitch);
                if now != s.last_broadcast {
                    s.last_broadcast = now;
                    Some(s.p.id)
                } else {
                    None
                }
            })
            .collect();
        for s in self.sessions.iter_mut().filter(|s| s.p.dimension == dim) {
            let me = s.p.body.pos;
            let mut gone: Vec<EntityId> = Vec::new();
            for (item, collector, count) in &collected {
                if s.tracked.contains(item) || *collector == s.p.id {
                    s.p.out.push(S2C::CollectItem { item: *item, collector: *collector, count: *count });
                }
            }
            for id in &removed {
                if s.tracked.remove(id) {
                    gone.push(*id);
                }
            }
            // Entités du niveau.
            let mut visible = FxHashSet::default();
            for (id, e) in &level.entities.map {
                let range = e.tracking_range();
                let d2 = e.pos.distance_squared(me);
                if s.sent.contains(&e.chunk()) && d2 <= range * range {
                    visible.insert(*id);
                    if s.tracked.insert(*id) {
                        s.p.out.push(S2C::SpawnEntity(e.spawn_packet()));
                        let eq = e.equipment();
                        if !eq.is_empty() {
                            s.p.out.push(S2C::EntityEquipment { id: *id, slots: eq });
                        }
                    } else if (e.moved && d2 <= 32.0 * 32.0) || (e.move_ticks > 0 && tick.is_multiple_of(3)) {
                        // Proches : chaque tick ; au-delà de 32 blocs : tous les 3 ticks.
                        s.p.out.push(S2C::EntityMove {
                            id: *id,
                            pos: e.pos,
                            yaw: e.yaw,
                            pitch: e.pitch,
                            head_yaw: e.head_yaw,
                            on_ground: e.on_ground,
                        });
                    }
                }
            }
            // Autres joueurs.
            for (id, name, pos, yaw, pitch, on_ground, dead, mode) in &players {
                if *id == s.p.id || *dead || *mode == GameMode::Spectator {
                    continue;
                }
                if s.sent.contains(&ChunkPos::from_world(*pos)) {
                    visible.insert(*id);
                    if s.tracked.insert(*id) {
                        s.p.out.push(S2C::SpawnEntity(EntitySpawn {
                            id: *id,
                            kind: EntityKind::Player { name: name.clone() },
                            pos: *pos,
                            vel: DVec3::ZERO,
                            yaw: *yaw,
                            pitch: *pitch,
                            head_yaw: *yaw,
                            meta: EntityMeta { health: 20.0, max_health: 20.0, ..Default::default() },
                        }));
                    } else if moved_players.contains(id) {
                        s.p.out.push(S2C::EntityMove {
                            id: *id,
                            pos: *pos,
                            yaw: *yaw,
                            pitch: *pitch,
                            head_yaw: *yaw,
                            on_ground: *on_ground,
                        });
                    }
                }
            }
            let stale: Vec<EntityId> = s.tracked.iter().filter(|id| !visible.contains(id)).copied().collect();
            for id in stale {
                s.tracked.remove(&id);
                gone.push(id);
            }
            if !gone.is_empty() {
                s.p.out.push(S2C::RemoveEntities { ids: gone });
            }
        }
        for e in level.entities.map.values_mut() {
            e.moved = false;
            e.move_ticks = e.move_ticks.saturating_sub(1);
        }
    }

    fn keepalive(&mut self) {
        // Statut public (liste multijoueur) rafraîchi chaque seconde.
        if self.tick.is_multiple_of(20) {
            if let Ok(mut st) = self.status.lock() {
                st.online = self.sessions.len() as u32;
                st.sample = self.sessions.iter().take(12).map(|s| s.p.name.clone()).collect();
            }
        }
        // Latences mises à jour : diffusées à tous (`PlayerListItem UPDATE_LATENCY`).
        let pings: Vec<(EntityId, u32)> =
            self.sessions.iter_mut().filter_map(|s| std::mem::take(&mut s.ping_dirty).then_some((s.p.id, s.ping_ms))).collect();
        for (id, ms) in pings {
            for s in &self.sessions {
                let _ = s.conn.send(S2C::PlayerListPing { id, ms });
            }
        }
        let now = Instant::now();
        for s in &mut self.sessions {
            if s.conn.is_local() {
                continue;
            }
            if s.ka_pending && now.duration_since(s.ka_sent) > Duration::from_secs(30) {
                s.kick.get_or_insert_with(|| "Délai dépassé (keepalive)".into());
            } else if !s.ka_pending && now.duration_since(s.ka_sent) > Duration::from_secs(15) {
                s.ka_id = s.ka_id.wrapping_add(0x9E37_79B9_7F4A_7C15) | 1;
                s.ka_sent = now;
                s.ka_pending = true;
                let _ = s.conn.send(S2C::KeepAlive { id: s.ka_id });
            }
        }
    }

    fn flush_sessions(&mut self) {
        for s in &mut self.sessions {
            for m in s.p.out.drain(..) {
                if !s.conn.send(m) {
                    s.kick.get_or_insert_with(|| "Client trop lent".into());
                    break;
                }
            }
            s.p.out.clear();
        }
        self.remove_kicked();
    }

    // ---------------------------------------------------------------- sauvegarde

    /// Sauvegarde joueurs, chunks modifiés et `level.json`. `sync` : attend l'écriture des régions.
    pub fn save_all(&mut self, sync: bool) {
        for s in &self.sessions {
            if let Err(e) = storage::write_player(&self.dir, &s.p.name, &s.p.to_save()) {
                log::error!("sauvegarde de {} : {e}", s.p.name);
            }
        }
        let mut n = 0;
        for (dim, w) in self.worlds.iter_mut() {
            crate::dimension::save_poi(&self.dir, *dim, &w.level.portals);
            if *dim == Dimension::End {
                crate::dimension::save_fight(&self.dir, &w.level);
            }
            let all: FxHashSet<ChunkPos> = w.level.chunks.keys().copied().collect();
            let mut ents = voxel_game::entity::save_chunk_entities(&w.level, &all);
            for c in w.level.chunks.values_mut() {
                let e = ents.remove(&c.pos);
                if c.dirty || e.is_some() || w.ent_chunks.contains(&c.pos) {
                    c.dirty = false;
                    if e.is_some() {
                        w.ent_chunks.insert(c.pos);
                    } else {
                        w.ent_chunks.remove(&c.pos);
                    }
                    self.stores[dim].queue_with_entities(Arc::new((**c).clone()), e);
                    n += 1;
                }
            }
        }
        let ow = &self.worlds[&Dimension::Overworld].level;
        self.meta.world_age = ow.time;
        self.meta.day_time = ow.day_time;
        self.meta.rules = ow.rules.clone();
        self.meta.last_played = storage::now_millis();
        if let Err(e) = storage::write_level(&self.dir, &self.meta) {
            log::error!("level.json : {e}");
        }
        if sync {
            for s in self.stores.values() {
                if let Err(e) = s.flush() {
                    log::error!("régions : {e}");
                }
            }
        }
        log::info!("Sauvegarde : {n} chunks, {} joueurs", self.sessions.len());
    }

    /// Arrêt propre : expulsion, sauvegarde synchrone, arrêt des threads.
    pub fn shutdown(&mut self) {
        self.listener = None;
        for s in &mut self.sessions {
            s.kick = Some("Serveur arrêté".into());
        }
        self.remove_kicked();
        self.save_all(true);
        if let Some((stop, t)) = self.saver.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = t.join();
        }
        for s in self.stores.values() {
            let _ = s.flush();
        }
        log::info!("Serveur arrêté");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some((stop, t)) = self.saver.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = t.join();
            for s in self.stores.values() {
                let _ = s.flush();
            }
        }
    }
}

/// Point de réapparition : lit (s'il existe encore) sinon point du monde.
pub(crate) fn respawn_point(level: &Level, p: &PlayerState, meta: &LevelData) -> DVec3 {
    if let Some(bed) = p.spawn {
        if level.is_loaded(bed) && voxel_game::block_info::info(level.get(bed)).kind == voxel_game::block_info::Kind::Bed {
            return DVec3::new(bed.x as f64 + 0.5, bed.y as f64 + 0.5625, bed.z as f64 + 0.5);
        }
        if level.is_loaded(bed) && !registry().is_air(level.get(bed.down())) {
            return DVec3::new(bed.x as f64 + 0.5, bed.y as f64, bed.z as f64 + 0.5);
        }
    }
    let sp = meta.spawn_pos();
    DVec3::new(sp.x as f64 + 0.5, sp.y as f64, sp.z as f64 + 0.5)
}

fn update_sign(level: &mut Level, p: &PlayerState, pos: BlockPos, lines: [String; 4]) {
    if p.body.pos.distance_squared(pos.center()) > 64.0 {
        return;
    }
    if let Some(BlockEntity::Sign { lines: l, .. }) = level.block_entity_mut(pos) {
        for (dst, src) in l.iter_mut().zip(lines.iter()) {
            *dst = src.chars().filter(|c| !c.is_control()).take(90).collect();
        }
    }
}
