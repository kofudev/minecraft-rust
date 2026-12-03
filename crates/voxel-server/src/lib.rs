//! voxel-server : serveur autoritaire (intégré pour le solo/LAN et dédié `ferrocube-server`),
//! connexions (mémoire ou TCP), persistance (ADR-005).
//!
//! API utilisée par le client :
//! - `start_integrated(dir, settings)` → `(IntegratedServer, ClientLink)` : solo ;
//! - `connect_tcp(addr, nom, distance)` → `ClientLink` : multijoueur ;
//! - `list_worlds` / `create_world` / `delete_world` / `seed_from_text` : menu solo.
//!
//! Sur un `ClientLink`, le premier message reçu est `S2C::Login` (ou `S2C::Disconnect`).

pub mod accounts;
pub mod combat;
pub mod commands;
pub mod completion;
pub mod config;
pub mod dimension;
pub mod genpool;
pub mod locate;
pub mod mods;
pub mod net;
pub mod plugins;
pub mod server;
pub mod storage;

pub use config::DedicatedConfig;
pub use net::{connect_tcp, connect_tcp_with_password, ClientLink, ConnectError};
pub use server::{Server, ServerOptions, TickStats};
pub use storage::{delete_world, list_worlds, seed_from_text, LevelData, WorldSummary};

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use voxel_core::{Difficulty, GameMode};

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("E/S : {0}")]
    Io(String),
    #[error("sauvegarde : {0}")]
    Storage(String),
    #[error("nom invalide : {0}")]
    InvalidName(String),
    #[error("pas un monde : {0}")]
    NotAWorld(String),
    #[error("monde déjà ouvert par un autre serveur : {0}")]
    WorldInUse(String),
    #[error("le serveur s'est arrêté de façon inattendue")]
    Crashed,
}

/// Paramètres d'un monde (création) et du joueur local (solo).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSettings {
    /// Nom affiché du monde (utilisé à la création).
    pub name: String,
    /// Graine (None = aléatoire). Ignorée si le monde existe déjà.
    pub seed: Option<i64>,
    /// Mode de jeu par défaut des nouveaux joueurs (création).
    pub game_mode: GameMode,
    pub difficulty: Difficulty,
    /// Commandes autorisées (solo : ON par défaut).
    pub allow_cheats: bool,
    pub hardcore: bool,
    /// Pseudo du joueur local (3..16 caractères `[A-Za-z0-9_]`).
    pub username: String,
    /// Distance de vue demandée (chunks, 2..32).
    pub view_distance: u8,
    /// Skin du joueur local (PNG 64x64), partagée avec les invités en LAN ; vide = défaut.
    pub skin: Vec<u8>,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            name: "New World".into(),
            seed: None,
            game_mode: GameMode::Survival,
            difficulty: Difficulty::Normal,
            allow_cheats: true,
            hardcore: false,
            username: "Player".into(),
            view_distance: 10,
            skin: Vec::new(),
        }
    }
}

/// Crée un monde dans `saves_dir` (dossier assaini et unique) et renvoie son chemin.
pub fn create_world(saves_dir: &Path, settings: &WorldSettings) -> Result<PathBuf, ServerError> {
    std::fs::create_dir_all(saves_dir).map_err(|e| ServerError::Io(e.to_string()))?;
    let base = storage::sanitize_folder_name(&settings.name);
    let mut folder = base.clone();
    let mut n = 1;
    while saves_dir.join(&folder).exists() {
        folder = format!("{base} ({n})");
        n += 1;
        if n > 10000 {
            return Err(ServerError::InvalidName(settings.name.clone()));
        }
    }
    let dir = saves_dir.join(&folder);
    std::fs::create_dir_all(&dir).map_err(|e| ServerError::Io(e.to_string()))?;
    let meta = LevelData {
        name: settings.name.chars().filter(|c| !c.is_control()).take(64).collect(),
        seed: settings.seed.unwrap_or_else(|| voxel_game::rng::Rng::from_time().next_u64() as i64),
        game_mode: settings.game_mode,
        difficulty: settings.difficulty,
        hardcore: settings.hardcore,
        allow_cheats: settings.allow_cheats,
        last_played: storage::now_millis(),
        ..Default::default()
    };
    storage::write_level(&dir, &meta).map_err(|e| ServerError::Storage(e.to_string()))?;
    Ok(dir)
}

/// Serveur intégré tournant dans un thread.
pub struct IntegratedServer {
    control: Arc<server::Control>,
    thread: Option<JoinHandle<()>>,
    lan: Mutex<Option<net::Listener>>,
    dir: PathBuf,
}

impl IntegratedServer {
    /// Ouvre le monde au réseau local sur `port` (0 = port libre). Renvoie l'adresse d'écoute.
    pub fn open_to_lan(&self, port: u16) -> Result<SocketAddr, ServerError> {
        let mut g = self.lan.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = g.as_ref() {
            return Ok(l.addr);
        }
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let l = net::Listener::bind(
            addr,
            self.control.logins.clone(),
            std::sync::Arc::new(accounts::Accounts::open_access()),
            self.control.status.clone(),
        )
        .map_err(|e| ServerError::Io(format!("bind {addr} : {e}")))?;
        let a = l.addr;
        *g = Some(l);
        Ok(a)
    }
    pub fn lan_address(&self) -> Option<SocketAddr> {
        self.lan.lock().ok().and_then(|g| g.as_ref().map(|l| l.addr))
    }
    /// Le thread serveur tourne encore.
    pub fn is_running(&self) -> bool {
        self.control.running.load(Ordering::Relaxed) && self.thread.as_ref().map(|t| !t.is_finished()).unwrap_or(false)
    }
    /// Exécute une commande comme la console (sans '/').
    pub fn console(&self, cmd: &str) {
        let _ = self.control.console.send(cmd.to_string());
    }
    pub fn world_dir(&self) -> &Path {
        &self.dir
    }
    /// Arrête le serveur : expulse, SAUVEGARDE et attend la fin du thread.
    pub fn shutdown(mut self) -> Result<(), ServerError> {
        self.stop_and_join()
    }
    fn stop_and_join(&mut self) -> Result<(), ServerError> {
        self.lan.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.control.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            return t.join().map_err(|_| ServerError::Crashed);
        }
        Ok(())
    }
}

impl Drop for IntegratedServer {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

/// Démarre le serveur intégré sur `world_dir` (créé si absent avec `settings`) et connecte le
/// joueur local `settings.username`. Le premier message de `ClientLink::rx` est `S2C::Login`.
pub fn start_integrated(world_dir: &Path, settings: WorldSettings) -> Result<(IntegratedServer, ClientLink), ServerError> {
    if !storage::valid_username(&settings.username) {
        return Err(ServerError::InvalidName(settings.username.clone()));
    }
    let existing = storage::read_level(world_dir).ok().flatten();
    let cheats = existing.as_ref().map(|l| l.allow_cheats).unwrap_or(settings.allow_cheats);
    let opts = ServerOptions {
        integrated: true,
        max_players: 8,
        view_distance: 32,
        ops: vec![settings.username.clone()],
        cheats_for_all: cheats,
        chunks_per_tick: 16,
        // Solo : `plugins/` et `mods/` du dossier du monde (absents : rien n'est chargé).
        plugins_dir: Some(world_dir.join("plugins")),
        mods_dir: Some(world_dir.join("mods")),
        ..Default::default()
    };
    let mut srv = Server::open(world_dir, &settings, opts)?;
    if !cheats {
        // Sans triches : le joueur local n'a pas accès aux commandes (vanilla).
        srv.opts.ops.clear();
    }
    let (link, conn) = net::local_pair();
    let _ = srv.logins_tx.send(net::PendingLogin {
        username: settings.username.clone(),
        view_distance: settings.view_distance.clamp(2, 32),
        skin: settings.skin.clone(),
        conn,
    });
    let control = srv.control();
    let c2 = control.clone();
    let thread = std::thread::Builder::new()
        .name("integrated-server".into())
        .spawn(move || srv.run(c2))
        .map_err(|e| ServerError::Io(e.to_string()))?;
    Ok((IntegratedServer { control, thread: Some(thread), lan: Mutex::new(None), dir: world_dir.to_path_buf() }, link))
}

/// Serveur dédié : `server.properties` + `ops.json` dans `root`, monde dans `root/<level-name>`.
/// Commandes console lues sur l'entrée standard (`stop` sauvegarde et quitte).
pub fn run_dedicated(root: &Path) -> Result<(), ServerError> {
    let props = root.join("server.properties");
    let (cfg, warnings) = DedicatedConfig::load_or_create(&props).map_err(|e| ServerError::Io(e.to_string()))?;
    for w in warnings {
        log::warn!("server.properties : {w}");
    }
    let ops_file = root.join("ops.json");
    let opts = ServerOptions {
        motd: cfg.motd.clone(),
        max_players: cfg.max_players,
        view_distance: cfg.view_distance,
        ops: config::read_ops(&ops_file),
        ops_file: Some(ops_file),
        accounts_file: Some(root.join("accounts.json")),
        require_password: cfg.require_password,
        // Dédié : `plugins/` et `mods/` à côté de `server.properties`.
        plugins_dir: Some(root.join("plugins")),
        mods_dir: Some(root.join("mods")),
        ..Default::default()
    };
    let settings = WorldSettings {
        name: cfg.level_name.clone(),
        seed: cfg.seed,
        game_mode: cfg.gamemode,
        difficulty: cfg.difficulty,
        allow_cheats: false,
        ..Default::default()
    };
    let mut srv = Server::open(&root.join(&cfg.level_name), &settings, opts)?;
    let addr = srv.bind(cfg.addr())?;
    if !cfg.bind.is_loopback() {
        if cfg.require_password {
            log::warn!("Écoute sur {addr} : comptes avec mot de passe, mais transport non chiffré (mots de passe en clair sur le réseau)");
        } else {
            log::warn!("Écoute sur {addr} : aucune authentification, réservé au réseau local de confiance");
        }
    }
    let control = srv.control();
    let console = control.console.clone();
    let stop_ctl = control.clone();
    // Ctrl+C / SIGTERM (docker stop, arrêt du panel) : même chemin que « stop » (sauvegarde puis arrêt).
    let sig = control.clone();
    if let Err(e) = ctrlc::set_handler(move || {
        log::info!("Signal d'arrêt reçu : sauvegarde puis arrêt");
        sig.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }) {
        log::warn!("gestionnaire de signal indisponible : {e}");
    }
    std::thread::Builder::new()
        .name("console".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut line = String::new();
            loop {
                line.clear();
                match stdin.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let l = line.trim().trim_start_matches('/');
                        if !l.is_empty() && console.send(l.to_string()).is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = stop_ctl;
        })
        .map_err(|e| ServerError::Io(e.to_string()))?;
    log::info!("Serveur prêt sur {addr} (tapez « stop » pour arrêter proprement)");
    srv.run(control);
    Ok(())
}
