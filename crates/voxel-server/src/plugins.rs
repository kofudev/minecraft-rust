//! Plugins serveur en scripts Rhai, exécutés en bac à sable (voir `docs/PLUGINS.md`).
//!
//! - Chargement : `plugins/*.rhai` (dossier du serveur dédié, ou `plugins/` du monde en solo) ;
//!   permissions accordées par l'administrateur dans `plugins/permissions.json`.
//! - Événements : `on_join`, `on_quit`, `on_chat` (annulable), `on_block_break` / `on_block_place`
//!   (annulables), `on_death`, `on_command` (annulable) ; commandes personnalisées.
//! - API : lectures directes (avec `world.read`) ; écritures mises en FILE et appliquées par le
//!   serveur après l'appel (`Server::apply_plugin_actions`), refusées sans la permission.
//! - Bac à sable : aucun module disque/réseau (Rhai n'en fournit pas ; `import` et `eval` sont
//!   désactivés, résolveur de modules factice), limites d'opérations, de profondeur, de taille, et
//!   délai par appel (`on_progress`) : un `loop {}` est interrompu sans figer le serveur.
use crate::server::Server;
use glam::DVec3;
use rhai::{Array, CallFnOptions, Dynamic, Engine, EvalAltResult, ImmutableString, Map, Scope, AST};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use voxel_core::{registry, BlockPos, BlockStateId, Chunk, ChunkPos, Dimension, GameMode, ItemId, ItemStack};
use voxel_game::level::{BlockGuard, Level};
use voxel_game::player::PlayerState;
use voxel_net::{ChatKind, S2C};

/// Nombre maximal de plugins chargés.
pub const MAX_PLUGINS: usize = 64;
/// Taille maximale d'un script.
pub const MAX_SCRIPT_BYTES: u64 = 256 * 1024;
/// Délai maximal d'un appel d'événement ou de commande.
pub const CALL_TIME_LIMIT: Duration = Duration::from_millis(25);
/// Délai maximal du chargement (code de haut niveau + `init`).
pub const LOAD_TIME_LIMIT: Duration = Duration::from_millis(250);
/// Opérations Rhai maximales par appel.
pub const MAX_OPERATIONS: u64 = 2_000_000;
/// Longueur maximale d'une chaîne (octets).
pub const MAX_STRING: usize = 16 * 1024;
/// Taille maximale d'un tableau / d'une table.
pub const MAX_ARRAY: usize = 4096;
pub const MAX_MAP: usize = 1024;
/// Actions mises en file au maximum par appel, et dans la file entière.
pub const MAX_ACTIONS_PER_CALL: usize = 256;
pub const MAX_ACTIONS: usize = 4096;
/// Dépassements de limite consécutifs avant désactivation du plugin.
pub const MAX_STRIKES: u32 = 3;
/// Commandes enregistrées au maximum par plugin.
pub const MAX_COMMANDS_PER_PLUGIN: usize = 32;
/// Longueur maximale d'un message envoyé par un plugin (caractères).
const MAX_MESSAGE: usize = 1024;

/// Permissions accordées à un plugin (`plugins/permissions.json`). Sans entrée : messages et
/// commandes seulement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Perms {
    /// `world.read` : lire les blocs et la liste des joueurs.
    pub world_read: bool,
    /// `world.write` : poser des blocs.
    pub world_write: bool,
    /// `players.modify` : donner des objets, téléporter.
    pub players_modify: bool,
}

impl Perms {
    pub fn names(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.world_read {
            v.push("world.read");
        }
        if self.world_write {
            v.push("world.write");
        }
        if self.players_modify {
            v.push("players.modify");
        }
        v
    }
    fn has(&self, p: &str) -> bool {
        match p {
            "world.read" => self.world_read,
            "world.write" => self.world_write,
            "players.modify" => self.players_modify,
            "messages" | "commands" => true,
            _ => false,
        }
    }
}

/// Vue d'un joueur transmise aux plugins.
#[derive(Clone, Debug)]
pub struct PlayerInfo {
    pub name: String,
    pub pos: DVec3,
    pub health: f32,
    pub dimension: Dimension,
    pub mode: GameMode,
    pub op: bool,
}

/// Nom court d'une dimension pour les scripts.
pub fn dim_name(d: Dimension) -> &'static str {
    match d {
        Dimension::Overworld => "overworld",
        Dimension::Nether => "the_nether",
        Dimension::End => "the_end",
    }
}

fn parse_dim(s: &str) -> Option<Dimension> {
    match s.strip_prefix("minecraft:").unwrap_or(s) {
        "overworld" => Some(Dimension::Overworld),
        "the_nether" | "nether" => Some(Dimension::Nether),
        "the_end" | "end" => Some(Dimension::End),
        _ => None,
    }
}

impl PlayerInfo {
    pub fn of(p: &PlayerState, op: bool) -> Self {
        Self { name: p.name.clone(), pos: p.body.pos, health: p.health, dimension: p.dimension, mode: p.mode, op }
    }
    /// Table Rhai `#{ name, x, y, z, health, dimension, mode, op, console }`.
    pub fn to_dynamic(&self) -> Dynamic {
        let mut m = Map::new();
        m.insert("name".into(), self.name.clone().into());
        m.insert("x".into(), Dynamic::from_float(self.pos.x));
        m.insert("y".into(), Dynamic::from_float(self.pos.y));
        m.insert("z".into(), Dynamic::from_float(self.pos.z));
        m.insert("health".into(), Dynamic::from_float(self.health as f64));
        m.insert("dimension".into(), dim_name(self.dimension).into());
        m.insert("mode".into(), self.mode.name().into());
        m.insert("op".into(), self.op.into());
        m.insert("console".into(), false.into());
        Dynamic::from_map(m)
    }
}

/// Expéditeur « console » d'une commande.
fn console_sender() -> Dynamic {
    let mut m = Map::new();
    m.insert("name".into(), "Server".into());
    m.insert("op".into(), true.into());
    m.insert("console".into(), true.into());
    Dynamic::from_map(m)
}

/// Action d'écriture demandée par un plugin, appliquée par le serveur après l'appel.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// `to` : joueur (ou « Server » pour la console) ; `None` : tous.
    Message {
        to: Option<String>,
        text: String,
    },
    SetBlock {
        dim: Dimension,
        pos: BlockPos,
        state: BlockStateId,
    },
    Give {
        player: String,
        item: ItemId,
        count: u32,
    },
    Teleport {
        player: String,
        pos: DVec3,
    },
}

/// Commande enregistrée par un plugin.
#[derive(Clone, Debug)]
pub struct PluginCommand {
    pub name: String,
    pub plugin: String,
    pub func: String,
    pub op: bool,
    pub description: String,
}

/// Contexte partagé avec les fonctions natives de l'API (verrouillé seulement le temps d'un appel natif).
#[derive(Default)]
struct Ctx {
    plugin: String,
    perms: Perms,
    /// Chargement en cours (seul moment où `register_command` est permis).
    loading: bool,
    /// Fonctions du plugin courant (`nom/arité`).
    fns: FxHashSet<String>,
    players: Vec<PlayerInfo>,
    /// Chunks prêtés par le serveur pendant un appel (lecture seule).
    chunks: FxHashMap<Dimension, FxHashMap<ChunkPos, Box<Chunk>>>,
    actions: Vec<Action>,
    call_actions: usize,
    commands: Vec<PluginCommand>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type RhaiResult<T> = Result<T, Box<EvalAltResult>>;

fn need(c: &Ctx, perm: &str) -> RhaiResult<()> {
    if c.perms.has(perm) {
        Ok(())
    } else {
        Err(format!("permission refusée : « {perm} » non accordée au plugin « {} » (plugins/permissions.json)", c.plugin).into())
    }
}

fn push(ctx: &Mutex<Ctx>, perm: Option<&str>, a: Action) -> RhaiResult<()> {
    let mut c = lock(ctx);
    if let Some(p) = perm {
        need(&c, p)?;
    }
    if c.call_actions >= MAX_ACTIONS_PER_CALL || c.actions.len() >= MAX_ACTIONS {
        return Err(format!("trop d'actions en file (maximum {MAX_ACTIONS_PER_CALL} par appel)").into());
    }
    c.call_actions += 1;
    c.actions.push(a);
    Ok(())
}

fn num(v: &Dynamic, what: &str) -> RhaiResult<f64> {
    let x = if let Ok(i) = v.as_int() {
        i as f64
    } else if let Ok(f) = v.as_float() {
        f
    } else {
        return Err(format!("{what} : nombre attendu, reçu {}", v.type_name()).into());
    };
    if !x.is_finite() || x.abs() > 3.0e7 {
        return Err(format!("{what} hors limites").into());
    }
    Ok(x)
}

fn block_pos(x: &Dynamic, y: &Dynamic, z: &Dynamic) -> RhaiResult<BlockPos> {
    Ok(BlockPos::new(num(x, "x")?.floor() as i32, num(y, "y")?.floor() as i32, num(z, "z")?.floor() as i32))
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(MAX_MESSAGE).collect()
}

fn dim_arg(s: &str) -> RhaiResult<Dimension> {
    parse_dim(s).ok_or_else(|| format!("dimension inconnue : {s} (overworld, the_nether, the_end)").into())
}

fn get_block(ctx: &Mutex<Ctx>, dim: &str, x: Dynamic, y: Dynamic, z: Dynamic) -> RhaiResult<Dynamic> {
    let c = lock(ctx);
    need(&c, "world.read")?;
    let dim = dim_arg(dim)?;
    let pos = block_pos(&x, &y, &z)?;
    if !pos.in_height() {
        return Ok("minecraft:air".into());
    }
    let st = c.chunks.get(&dim).and_then(|m| m.get(&pos.chunk())).map(|ch| ch.get_at(pos));
    Ok(st.map(|s| registry().state_to_string(s).into()).unwrap_or(Dynamic::UNIT))
}

fn set_block(ctx: &Mutex<Ctx>, dim: &str, x: Dynamic, y: Dynamic, z: Dynamic, block: &str) -> RhaiResult<()> {
    need(&lock(ctx), "world.write")?;
    let dim = dim_arg(dim)?;
    let pos = block_pos(&x, &y, &z)?;
    if !pos.in_height() {
        return Err(format!("hauteur hors du monde : {}", pos.y).into());
    }
    let state = registry().parse_state(block.trim()).ok_or_else(|| format!("bloc inconnu : {block}"))?;
    push(ctx, Some("world.write"), Action::SetBlock { dim, pos, state })
}

fn register_command(ctx: &Mutex<Ctx>, name: &str, func: &str, op: bool, description: &str) -> RhaiResult<()> {
    let mut c = lock(ctx);
    if !c.loading {
        return Err("register_command n'est possible qu'au chargement (code de haut niveau ou init)".into());
    }
    let name = name.trim_start_matches('/').to_ascii_lowercase();
    if name.is_empty()
        || name.len() > 32
        || !name.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
    {
        return Err(format!("nom de commande invalide : « {name} » ([a-z0-9_-], 32 caractères max)").into());
    }
    if crate::completion::COMMAND_NAMES.contains(&name.as_str()) {
        return Err(format!("/{name} est une commande intégrée").into());
    }
    if let Some(o) = c.commands.iter().find(|x| x.name == name) {
        return Err(format!("/{name} déjà enregistrée par le plugin « {} »", o.plugin).into());
    }
    if !c.fns.contains(&format!("{func}/2")) {
        return Err(format!("fonction {func}(player, args) introuvable dans le plugin").into());
    }
    let plugin = c.plugin.clone();
    if c.commands.iter().filter(|x| x.plugin == plugin).count() >= MAX_COMMANDS_PER_PLUGIN {
        return Err(format!("trop de commandes (maximum {MAX_COMMANDS_PER_PLUGIN})").into());
    }
    let description = clean(description).chars().take(128).collect();
    c.commands.push(PluginCommand { name, plugin, func: func.to_string(), op, description });
    Ok(())
}

/// Moteur Rhai en bac à sable avec l'API des plugins.
fn build_engine(ctx: &Arc<Mutex<Ctx>>, deadline: &Arc<AtomicU64>, base: Instant) -> Engine {
    let mut e = Engine::new();
    // Aucun accès disque : pas de module importable ni d'`eval` dynamique.
    e.set_module_resolver(rhai::module_resolvers::DummyModuleResolver::new());
    e.disable_symbol("import");
    e.disable_symbol("eval");
    e.set_max_operations(MAX_OPERATIONS);
    e.set_max_call_levels(32);
    e.set_max_expr_depths(64, 32);
    e.set_max_string_size(MAX_STRING);
    e.set_max_array_size(MAX_ARRAY);
    e.set_max_map_size(MAX_MAP);
    e.set_max_variables(512);
    e.set_max_functions(256);
    let dl = deadline.clone();
    e.on_progress(move |ops| {
        if ops & 0xFF == 0 && base.elapsed().as_micros() as u64 > dl.load(Ordering::Relaxed) {
            Some("limite de temps dépassée".into())
        } else {
            None
        }
    });
    let c = ctx.clone();
    e.on_print(move |s| log::info!("[plugin {}] {}", lock(&c).plugin, clean(s)));
    let c = ctx.clone();
    e.on_debug(move |s, _, pos| log::debug!("[plugin {}] {pos:?} {}", lock(&c).plugin, clean(s)));

    // --- Toujours permis : messages, journal, commandes.
    let c = ctx.clone();
    e.register_fn("log", move |text: Dynamic| log::info!("[plugin {}] {}", lock(&c).plugin, clean(&text.to_string())));
    let c = ctx.clone();
    e.register_fn("send_message", move |to: ImmutableString, text: Dynamic| -> RhaiResult<()> {
        push(&c, None, Action::Message { to: Some(to.to_string()), text: clean(&text.to_string()) })
    });
    let c = ctx.clone();
    e.register_fn("broadcast", move |text: Dynamic| -> RhaiResult<()> {
        push(&c, None, Action::Message { to: None, text: clean(&text.to_string()) })
    });
    let c = ctx.clone();
    e.register_fn("has_permission", move |p: ImmutableString| lock(&c).perms.has(p.as_str()));
    let c = ctx.clone();
    e.register_fn("register_command", move |name: ImmutableString, func: ImmutableString| -> RhaiResult<()> {
        register_command(&c, &name, &func, false, "")
    });
    let c = ctx.clone();
    e.register_fn("register_command", move |name: ImmutableString, func: ImmutableString, op: bool| -> RhaiResult<()> {
        register_command(&c, &name, &func, op, "")
    });
    let c = ctx.clone();
    e.register_fn(
        "register_command",
        move |name: ImmutableString, func: ImmutableString, op: bool, desc: ImmutableString| -> RhaiResult<()> {
            register_command(&c, &name, &func, op, &desc)
        },
    );

    // --- world.read
    let c = ctx.clone();
    e.register_fn("players", move || -> RhaiResult<Array> {
        let g = lock(&c);
        need(&g, "world.read")?;
        Ok(g.players.iter().map(PlayerInfo::to_dynamic).collect())
    });
    let c = ctx.clone();
    e.register_fn("player", move |name: ImmutableString| -> RhaiResult<Dynamic> {
        let g = lock(&c);
        need(&g, "world.read")?;
        Ok(g.players.iter().find(|p| p.name.eq_ignore_ascii_case(&name)).map(PlayerInfo::to_dynamic).unwrap_or(Dynamic::UNIT))
    });
    let c = ctx.clone();
    e.register_fn("get_block", move |dim: ImmutableString, x: Dynamic, y: Dynamic, z: Dynamic| get_block(&c, &dim, x, y, z));
    let c = ctx.clone();
    e.register_fn("get_block", move |x: Dynamic, y: Dynamic, z: Dynamic| get_block(&c, "overworld", x, y, z));

    // --- world.write
    let c = ctx.clone();
    e.register_fn("set_block", move |dim: ImmutableString, x: Dynamic, y: Dynamic, z: Dynamic, b: ImmutableString| {
        set_block(&c, &dim, x, y, z, &b)
    });
    let c = ctx.clone();
    e.register_fn("set_block", move |x: Dynamic, y: Dynamic, z: Dynamic, b: ImmutableString| set_block(&c, "overworld", x, y, z, &b));

    // --- players.modify
    let c = ctx.clone();
    e.register_fn("give", move |player: ImmutableString, item: ImmutableString, count: i64| -> RhaiResult<()> {
        need(&lock(&c), "players.modify")?;
        let def = registry().item_by_name(item.trim()).filter(|d| d.name != "air").ok_or_else(|| format!("objet inconnu : {item}"))?;
        if !(1..=640).contains(&count) {
            return Err(format!("quantité hors limites : {count} (1..=640)").into());
        }
        push(&c, Some("players.modify"), Action::Give { player: player.to_string(), item: def.id, count: count as u32 })
    });
    let c = ctx.clone();
    e.register_fn("teleport", move |player: ImmutableString, x: Dynamic, y: Dynamic, z: Dynamic| -> RhaiResult<()> {
        need(&lock(&c), "players.modify")?;
        let pos = DVec3::new(num(&x, "x")?, num(&y, "y")?, num(&z, "z")?);
        if !(-64.0..1024.0).contains(&pos.y) {
            return Err("y hors limites (-64..1024)".into());
        }
        push(&c, Some("players.modify"), Action::Teleport { player: player.to_string(), pos })
    });
    e
}

struct Plugin {
    name: String,
    ast: AST,
    scope: Scope<'static>,
    /// `this` des fonctions : table persistante propre au plugin (perdue au rechargement).
    state: Dynamic,
    perms: Perms,
    fns: FxHashSet<String>,
    strikes: u32,
    disabled: Option<String>,
}

/// Résultat d'un événement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventResult {
    /// Un plugin a renvoyé `false`.
    pub cancelled: bool,
    /// Texte remplacé (un plugin a renvoyé une chaîne) pour les événements qui le permettent.
    pub text: Option<String>,
}

/// Hôte des plugins : moteur, scripts chargés, contexte de l'API.
pub struct PluginHost {
    engine: Engine,
    ctx: Arc<Mutex<Ctx>>,
    deadline: Arc<AtomicU64>,
    base: Instant,
    plugins: Vec<Plugin>,
    failed: Vec<(String, String)>,
    dir: Option<PathBuf>,
}

impl PluginHost {
    /// Hôte sans plugin ; `dir` : dossier `plugins/` (lu par `reload`).
    pub fn new(dir: Option<PathBuf>) -> Self {
        let ctx = Arc::new(Mutex::new(Ctx::default()));
        let deadline = Arc::new(AtomicU64::new(0));
        let base = Instant::now();
        let engine = build_engine(&ctx, &deadline, base);
        Self { engine, ctx, deadline, base, plugins: Vec::new(), failed: Vec::new(), dir }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    fn arm(&self, limit: Duration) {
        self.deadline.store((self.base.elapsed() + limit).as_micros() as u64, Ordering::Relaxed);
    }

    /// (Re)charge tous les plugins du dossier. Renvoie le compte rendu (une ligne par plugin).
    pub fn reload(&mut self) -> Vec<String> {
        self.plugins.clear();
        self.failed.clear();
        {
            let mut c = lock(&self.ctx);
            c.commands.clear();
            c.actions.clear();
        }
        let mut report = Vec::new();
        let Some(dir) = self.dir.clone() else { return report };
        if !dir.is_dir() {
            return report;
        }
        let perms = read_permissions(&dir, &mut report);
        let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                    .filter_map(|e| {
                        let p = e.path();
                        (p.extension().and_then(|x| x.to_str()) == Some("rhai"))
                            .then(|| (p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), p))
                    })
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        for (name, path) in files {
            if self.plugins.len() >= MAX_PLUGINS {
                report.push(format!("Plus de {MAX_PLUGINS} plugins : « {name} » et suivants ignorés"));
                break;
            }
            let res = if !valid_plugin_name(&name) {
                Err("nom de fichier invalide ([A-Za-z0-9_.-], 64 caractères max)".to_string())
            } else {
                match std::fs::metadata(&path) {
                    Ok(m) if m.len() > MAX_SCRIPT_BYTES => {
                        Err(format!("script trop grand ({} octets, maximum {MAX_SCRIPT_BYTES})", m.len()))
                    }
                    Ok(_) => match std::fs::read_to_string(&path) {
                        Ok(src) => self.load_source(&name, &src, perms.get(&name).copied().unwrap_or_default()),
                        Err(e) => Err(format!("lecture : {e}")),
                    },
                    Err(e) => Err(format!("lecture : {e}")),
                }
            };
            match res {
                Ok(()) => {
                    let p = self.plugins.last().map(|p| p.perms.names().join(", ")).unwrap_or_default();
                    let perms = if p.is_empty() { "messages et commandes".to_string() } else { p };
                    report.push(format!("Plugin « {name} » chargé (permissions : {perms})"));
                }
                Err(e) => {
                    report.push(format!("Plugin « {name} » refusé : {e}"));
                    self.failed.push((name, e));
                }
            }
        }
        for name in perms.keys() {
            if !self.plugins.iter().any(|p| &p.name == name) && !self.failed.iter().any(|f| &f.0 == name) {
                report.push(format!("permissions.json : aucun plugin « {name} »"));
            }
        }
        report
    }

    /// Compile et initialise un plugin (code de haut niveau puis `init()` s'il existe).
    /// En cas d'erreur, le plugin est refusé et ses commandes / actions sont annulées.
    pub fn load_source(&mut self, name: &str, source: &str, perms: Perms) -> Result<(), String> {
        if self.plugins.iter().any(|p| p.name == name) {
            return Err("nom déjà chargé".into());
        }
        let ast = self.engine.compile(source).map_err(|e| format!("erreur de compilation : {e}"))?;
        let fns: FxHashSet<String> = ast.iter_functions().map(|f| format!("{}/{}", f.name, f.params.len())).collect();
        let mut p = Plugin {
            name: name.to_string(),
            ast,
            scope: Scope::new(),
            state: Dynamic::from_map(Map::new()),
            perms,
            fns,
            strikes: 0,
            disabled: None,
        };
        let before = {
            let mut c = lock(&self.ctx);
            c.plugin = p.name.clone();
            c.perms = perms;
            c.loading = true;
            c.fns = p.fns.clone();
            c.call_actions = 0;
            c.actions.len()
        };
        self.arm(LOAD_TIME_LIMIT);
        let mut r = self.engine.run_ast_with_scope(&mut p.scope, &p.ast).map_err(|e| format!("erreur au chargement : {}", describe(&e)));
        if r.is_ok() && p.fns.contains("init/0") {
            let opts = CallFnOptions::new().eval_ast(false).rewind_scope(false).bind_this_ptr(&mut p.state);
            r = self
                .engine
                .call_fn_with_options::<Dynamic>(opts, &mut p.scope, &p.ast, "init", ())
                .map(|_| ())
                .map_err(|e| format!("erreur dans init() : {}", describe(&e)));
        }
        {
            let mut c = lock(&self.ctx);
            c.loading = false;
            c.fns.clear();
            if r.is_err() {
                c.commands.retain(|x| x.plugin != name);
                c.actions.truncate(before);
            }
        }
        r?;
        self.plugins.push(p);
        Ok(())
    }

    /// Appelle `func(args)` dans le plugin `idx` avec le délai `limit`.
    fn call(&mut self, idx: usize, func: &str, args: Vec<Dynamic>, limit: Duration) -> Result<Dynamic, String> {
        self.arm(limit);
        let Self { engine, plugins, ctx, .. } = self;
        let p = &mut plugins[idx];
        if let Some(d) = &p.disabled {
            return Err(format!("plugin désactivé ({d})"));
        }
        {
            let mut c = lock(ctx);
            c.plugin = p.name.clone();
            c.perms = p.perms;
            c.call_actions = 0;
        }
        let opts = CallFnOptions::new().eval_ast(false).rewind_scope(true).bind_this_ptr(&mut p.state);
        match engine.call_fn_with_options::<Dynamic>(opts, &mut p.scope, &p.ast, func, args) {
            Ok(v) => {
                p.strikes = 0;
                Ok(v)
            }
            Err(e) => {
                let msg = describe(&e);
                if matches!(*e, EvalAltResult::ErrorTerminated(..) | EvalAltResult::ErrorTooManyOperations(..)) {
                    p.strikes += 1;
                    if p.strikes >= MAX_STRIKES {
                        let why = format!("{MAX_STRIKES} dépassements de limite consécutifs");
                        log::error!("plugin « {} » désactivé : {why}", p.name);
                        lock(ctx).commands.retain(|x| x.plugin != p.name);
                        p.disabled = Some(why);
                    }
                }
                log::warn!("plugin « {} » : {func} : {msg}", p.name);
                Err(msg)
            }
        }
    }

    /// Un plugin actif définit `func` avec `arity` paramètres.
    pub fn has_handler(&self, func: &str, arity: usize) -> bool {
        let key = format!("{func}/{arity}");
        self.plugins.iter().any(|p| p.disabled.is_none() && p.fns.contains(&key))
    }

    /// Événement : appelle `func` dans chaque plugin (ordre alphabétique) qui la définit.
    /// Un retour `false` annule (les plugins suivants ne sont pas appelés). Si `text_arg` est donné,
    /// un retour chaîne remplace cet argument pour la suite. Une erreur n'annule rien.
    pub fn fire(&mut self, func: &str, mut args: Vec<Dynamic>, text_arg: Option<usize>) -> EventResult {
        let key = format!("{func}/{}", args.len());
        let mut res = EventResult::default();
        for idx in 0..self.plugins.len() {
            if self.plugins[idx].disabled.is_some() || !self.plugins[idx].fns.contains(&key) {
                continue;
            }
            let Ok(v) = self.call(idx, func, args.clone(), CALL_TIME_LIMIT) else { continue };
            if v.as_bool() == Ok(false) {
                res.cancelled = true;
                break;
            }
            if let (Some(i), true) = (text_arg, v.is_string()) {
                let t = clean(&v.to_string());
                args[i] = t.clone().into();
                res.text = Some(t);
            }
        }
        res
    }

    /// Commandes des plugins actifs : (nom, réservée aux opérateurs).
    pub fn command_names(&self) -> Vec<(String, bool)> {
        lock(&self.ctx).commands.iter().map(|c| (c.name.clone(), c.op)).collect()
    }

    /// Exécute une commande de plugin. `None` : inconnue ou non autorisée (« commande inconnue »).
    pub fn run_command(&mut self, name: &str, sender: Dynamic, args: &[&str], is_op: bool) -> Option<Vec<String>> {
        let cmd = lock(&self.ctx).commands.iter().find(|c| c.name == name).cloned()?;
        if cmd.op && !is_op {
            return None;
        }
        let idx = self.plugins.iter().position(|p| p.name == cmd.plugin && p.disabled.is_none())?;
        let arr: Array = args.iter().take(64).map(|a| Dynamic::from(a.chars().take(256).collect::<String>())).collect();
        Some(match self.call(idx, &cmd.func, vec![sender, Dynamic::from_array(arr)], CALL_TIME_LIMIT) {
            Ok(v) => output_lines(v),
            Err(e) => vec![format!("§cErreur du plugin « {} » dans /{name} : {e}", cmd.plugin)],
        })
    }

    /// État des plugins (commande `plugins`).
    pub fn list(&self) -> Vec<String> {
        let cmds = lock(&self.ctx).commands.clone();
        let mut out = vec![format!(
            "Plugins : {} actif(s), {} refusé(s) ou désactivé(s)",
            self.plugins.iter().filter(|p| p.disabled.is_none()).count(),
            self.failed.len() + self.plugins.iter().filter(|p| p.disabled.is_some()).count()
        )];
        for p in &self.plugins {
            let names = p.perms.names();
            let perms = if names.is_empty() { "messages et commandes".to_string() } else { names.join(", ") };
            let c: Vec<String> = cmds.iter().filter(|c| c.plugin == p.name).map(|c| format!("/{}", c.name)).collect();
            match &p.disabled {
                Some(d) => out.push(format!("- {} : désactivé ({d})", p.name)),
                None => out.push(format!(
                    "- {} : actif ; permissions : {perms}{}",
                    p.name,
                    if c.is_empty() { String::new() } else { format!(" ; commandes : {}", c.join(" ")) }
                )),
            }
        }
        for (n, e) in &self.failed {
            out.push(format!("- {n} : refusé ({e})"));
        }
        out
    }

    /// Noms des plugins actifs.
    pub fn active(&self) -> Vec<String> {
        self.plugins.iter().filter(|p| p.disabled.is_none()).map(|p| p.name.clone()).collect()
    }

    /// Instantané des joueurs vu par `players()` / `player()`.
    pub fn set_players(&self, players: Vec<PlayerInfo>) {
        lock(&self.ctx).players = players;
    }

    fn player_op(&self, name: &str) -> bool {
        lock(&self.ctx).players.iter().any(|p| p.name == name && p.op)
    }

    /// Prête les chunks d'une dimension pour la durée des appels (lecture par `get_block`).
    pub fn lend_chunks(&self, dim: Dimension, chunks: FxHashMap<ChunkPos, Box<Chunk>>) {
        lock(&self.ctx).chunks.insert(dim, chunks);
    }

    /// Rend les chunks prêtés.
    pub fn take_back_chunks(&self) -> Vec<(Dimension, FxHashMap<ChunkPos, Box<Chunk>>)> {
        lock(&self.ctx).chunks.drain().collect()
    }

    /// Vide la file d'actions.
    pub fn take_actions(&self) -> Vec<Action> {
        std::mem::take(&mut lock(&self.ctx).actions)
    }
}

/// Message d'erreur lisible (délai et opérations en français).
fn describe(e: &EvalAltResult) -> String {
    match e {
        EvalAltResult::ErrorTerminated(..) => format!("limite de temps dépassée ({} ms)", CALL_TIME_LIMIT.as_millis()),
        EvalAltResult::ErrorTooManyOperations(..) => format!("limite d'opérations dépassée ({MAX_OPERATIONS})"),
        e => e.to_string(),
    }
}

fn output_lines(v: Dynamic) -> Vec<String> {
    if v.is_unit() {
        return Vec::new();
    }
    let items: Vec<Dynamic> = if v.is_array() { v.into_array().unwrap_or_default() } else { vec![v] };
    items.into_iter().take(32).map(|x| clean(&x.to_string())).collect()
}

fn valid_plugin_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// `permissions.json` : `{ "plugin": ["world.read", "world.write", "players.modify"] }`.
fn read_permissions(dir: &Path, report: &mut Vec<String>) -> FxHashMap<String, Perms> {
    let mut out = FxHashMap::default();
    let path = dir.join("permissions.json");
    let text = match std::fs::metadata(&path) {
        Err(_) => return out,
        Ok(m) if m.len() > 64 * 1024 => {
            report.push("permissions.json trop grand : ignoré (aucune permission accordée)".into());
            return out;
        }
        Ok(_) => match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                report.push(format!("permissions.json illisible ({e}) : aucune permission accordée"));
                return out;
            }
        },
    };
    let Ok(serde_json::Value::Object(obj)) = serde_json::from_str::<serde_json::Value>(&text) else {
        report.push("permissions.json invalide (objet { \"plugin\": [\"world.read\", ...] } attendu) : aucune permission accordée".into());
        return out;
    };
    for (name, list) in obj {
        let mut p = Perms::default();
        for v in list.as_array().into_iter().flatten() {
            match v.as_str() {
                Some("world.read") => p.world_read = true,
                Some("world.write") => p.world_write = true,
                Some("players.modify") => p.players_modify = true,
                other => report.push(format!("permissions.json : permission inconnue pour « {name} » : {other:?}")),
            }
        }
        out.insert(name, p);
    }
    out
}

/// Poignée partagée vers l'hôte (serveur + gardes des niveaux).
#[derive(Clone)]
pub struct Plugins(Arc<Mutex<PluginHost>>);

impl Plugins {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self(Arc::new(Mutex::new(PluginHost::new(dir))))
    }
    pub fn lock(&self) -> MutexGuard<'_, PluginHost> {
        lock(&self.0)
    }
    /// Garde à installer dans chaque niveau (`Level::block_guard`).
    pub fn guard(&self) -> Box<dyn BlockGuard> {
        Box::new(Guard(self.clone()))
    }
}

/// Événements `on_block_break` / `on_block_place`, consultés AVANT l'action par `voxel_game`.
struct Guard(Plugins);

impl BlockGuard for Guard {
    fn allow(&mut self, level: &mut Level, p: &PlayerState, pos: BlockPos, state: BlockStateId, place: bool) -> bool {
        let func = if place { "on_block_place" } else { "on_block_break" };
        // Verrou déjà pris (réentrance) ou empoisonné : on laisse faire.
        let Ok(mut host) = self.0 .0.try_lock() else { return true };
        if !host.has_handler(func, 5) {
            return true;
        }
        let info = PlayerInfo::of(p, host.player_op(&p.name));
        let dim = level.dimension;
        host.lend_chunks(dim, std::mem::take(&mut level.chunks));
        let args = vec![
            info.to_dynamic(),
            registry().state_to_string(state).into(),
            Dynamic::from_int(pos.x as i64),
            Dynamic::from_int(pos.y as i64),
            Dynamic::from_int(pos.z as i64),
        ];
        let r = host.fire(func, args, None);
        for (d, c) in host.take_back_chunks() {
            if d == dim {
                level.chunks = c;
            }
        }
        !r.cancelled
    }
}

// ------------------------------------------------------------------ intégration au serveur

impl Server {
    /// Instantané des joueurs pour l'API.
    pub(crate) fn plugin_players(&self) -> Vec<PlayerInfo> {
        self.sessions.iter().map(|s| PlayerInfo::of(&s.p, s.op)).collect()
    }

    /// Exécute `f` sur l'hôte avec les joueurs à jour et les chunks prêtés (lecture), puis les rend.
    pub(crate) fn with_plugins<R>(&mut self, f: impl FnOnce(&mut PluginHost) -> R) -> R {
        let plugins = self.plugins.clone();
        let mut host = plugins.lock();
        host.set_players(self.plugin_players());
        for (d, w) in self.worlds.iter_mut() {
            host.lend_chunks(*d, std::mem::take(&mut w.level.chunks));
        }
        let r = f(&mut host);
        for (d, c) in host.take_back_chunks() {
            if let Some(w) = self.worlds.get_mut(&d) {
                w.level.chunks = c;
            }
        }
        r
    }

    /// Déclenche un événement (sans coût si aucun plugin ne le gère).
    pub(crate) fn plugin_event(&mut self, func: &str, args: Vec<Dynamic>, text_arg: Option<usize>) -> EventResult {
        if !self.plugins.lock().has_handler(func, args.len()) {
            return EventResult::default();
        }
        self.with_plugins(|h| h.fire(func, args, text_arg))
    }

    /// `on_death` pour les joueurs morts depuis le dernier passage.
    pub(crate) fn detect_plugin_deaths(&mut self) {
        let mut died = Vec::new();
        for s in &mut self.sessions {
            if s.p.dead && !s.plugin_dead {
                let msg = s.p.chat_out.last().cloned().unwrap_or_else(|| format!("{} est mort", s.p.name));
                died.push((PlayerInfo::of(&s.p, s.op).to_dynamic(), msg));
            }
            s.plugin_dead = s.p.dead;
        }
        for (p, msg) in died {
            self.plugin_event("on_death", vec![p, msg.into()], None);
        }
    }

    /// Applique les actions mises en file par les plugins.
    pub(crate) fn apply_plugin_actions(&mut self) {
        let actions = self.plugins.lock().take_actions();
        for a in actions {
            match a {
                Action::Message { to: None, text } => {
                    log::info!("{text}");
                    self.broadcast_chat(&text, ChatKind::System);
                }
                Action::Message { to: Some(n), text } => {
                    if n.eq_ignore_ascii_case("Server") {
                        log::info!("{text}");
                        self.console_out.push(text);
                    } else if let Some(s) = self.sessions.iter().find(|s| s.p.name.eq_ignore_ascii_case(&n)) {
                        let _ = s.conn.send(S2C::Chat { text, kind: ChatKind::System });
                    }
                }
                Action::SetBlock { dim, pos, state } => {
                    let Some(w) = self.worlds.get_mut(&dim) else { continue };
                    if w.level.is_loaded(pos) {
                        w.level.set_block(pos, state, voxel_game::level::UPDATE_NEIGHBORS);
                    } else {
                        log::warn!("plugin : set_block en {pos} ignoré (chunk non chargé)");
                    }
                }
                Action::Give { player, item, count } => {
                    let Some(i) = self.sessions.iter().position(|s| s.p.name.eq_ignore_ascii_case(&player)) else { continue };
                    let max = registry().item(item).map(|d| d.stack_size.max(1) as u32).unwrap_or(64);
                    let mut left = count;
                    while left > 0 {
                        let n = left.min(max);
                        left -= n;
                        let rest = self.sessions[i].p.inv.add(ItemStack::new(item, n as u8));
                        if !rest.is_empty() {
                            let (dim, pos) = (self.sessions[i].p.dimension, self.sessions[i].p.body.pos);
                            if let Some(w) = self.worlds.get_mut(&dim) {
                                w.level.entities.spawn_item(pos, DVec3::ZERO, rest, 0);
                            }
                        }
                    }
                    self.sessions[i].p.send_inventory();
                }
                Action::Teleport { player, pos } => {
                    if let Some(s) = self.sessions.iter_mut().find(|s| s.p.name.eq_ignore_ascii_case(&player)) {
                        if !s.p.dead {
                            s.p.teleport(pos);
                        }
                    }
                }
            }
        }
    }
}

/// Commande de plugin (`None` : inconnue ou non autorisée).
pub(crate) fn run_command(server: &mut Server, sender: Option<usize>, name: &str, args: &[&str], is_op: bool) -> Option<Vec<String>> {
    let sender_map = match sender.and_then(|i| server.sessions.get(i)) {
        Some(s) => PlayerInfo::of(&s.p, s.op).to_dynamic(),
        None => console_sender(),
    };
    server.with_plugins(|h| h.run_command(name, sender_map, args, is_op))
}

/// Commande d'administration `plugins [list|reload]` (opérateurs et console).
pub(crate) fn admin_command(server: &mut Server, args: &[&str]) -> Vec<String> {
    match args.first().copied() {
        None | Some("list") => server.plugins.lock().list(),
        Some("reload") => {
            let mut out = server.with_plugins(|h| h.reload());
            if server.plugins.lock().dir().is_none() {
                out.push("Aucun dossier de plugins configuré".into());
            }
            for l in &out {
                log::info!("{l}");
            }
            out.extend(server.plugins.lock().list());
            out
        }
        _ => vec!["Usage : /plugins [list|reload]".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> PluginHost {
        PluginHost::new(None)
    }

    #[test]
    fn sandbox_refuses_disk_modules_and_eval() {
        let mut h = host();
        assert!(h.load_source("imp", "import \"fichier\" as f;", Perms::default()).is_err(), "import désactivé");
        assert!(h.load_source("ev", "eval(\"1 + 1\");", Perms::default()).is_err(), "eval désactivé");
        assert!(h.load_source("fs", "open_file(\"x\");", Perms::default()).is_err(), "aucune fonction disque");
        assert!(h.load_source("net", "http_get(\"http://x\");", Perms::default()).is_err(), "aucune fonction réseau");
        // Limites de taille.
        let e = h.load_source("big", "let s = \"x\"; loop { s += s; }", Perms::default()).unwrap_err();
        assert!(e.contains("ength") || e.contains("ize") || e.contains("limite"), "{e}");
        assert!(h.load_source("rec", "fn f(n) { f(n + 1) } f(0);", Perms::default()).is_err(), "profondeur d'appel");
        assert!(h.active().is_empty());
    }

    #[test]
    fn infinite_loop_is_interrupted_by_time_limit() {
        let mut h = host();
        h.load_source("boucle", "fn on_chat(p, m) { loop { } }", Perms::default()).unwrap();
        let t = Instant::now();
        let r = h.fire("on_chat", vec![Dynamic::UNIT, "x".into()], Some(1));
        assert!(!r.cancelled, "une erreur n'annule rien");
        assert!(t.elapsed() < Duration::from_secs(2), "interrompu en {:?}", t.elapsed());
        h.fire("on_chat", vec![Dynamic::UNIT, "x".into()], Some(1));
        h.fire("on_chat", vec![Dynamic::UNIT, "x".into()], Some(1));
        assert!(!h.has_handler("on_chat", 2), "désactivé après {MAX_STRIKES} dépassements");
        assert!(h.list().iter().any(|l| l.contains("désactivé")));
    }

    #[test]
    fn write_actions_need_permission_and_are_queued() {
        let mut h = host();
        let src = "fn on_join(p) { set_block(\"overworld\", 1, 64, 2, \"minecraft:gold_block\"); }";
        h.load_source("sans", src, Perms::default()).unwrap();
        h.fire("on_join", vec![Dynamic::UNIT], None);
        assert!(h.take_actions().is_empty(), "refusé sans world.write");
        let mut h = host();
        h.load_source("avec", src, Perms { world_write: true, ..Default::default() }).unwrap();
        h.fire("on_join", vec![Dynamic::UNIT], None);
        let a = h.take_actions();
        assert_eq!(a.len(), 1);
        assert!(matches!(a[0], Action::SetBlock { pos, .. } if pos == BlockPos::new(1, 64, 2)));
        // Valeurs invalides refusées même avec la permission.
        h.load_source("bad", "set_block(1, 999, 2, \"stone\");", Perms { world_write: true, ..Default::default() }).unwrap_err();
        h.load_source("bad2", "set_block(1, 9, 2, \"pas_un_bloc\");", Perms { world_write: true, ..Default::default() }).unwrap_err();
    }

    #[test]
    fn commands_registration_rules() {
        let mut h = host();
        h.load_source("a", "fn c(p, a) { `ok ${a.len()}` } register_command(\"Salut\", \"c\");", Perms::default()).unwrap();
        assert_eq!(h.command_names(), vec![("salut".to_string(), false)]);
        assert!(h.load_source("b", "fn c(p, a) {} register_command(\"salut\", \"c\");", Perms::default()).is_err(), "doublon");
        assert!(h.load_source("c", "fn c(p, a) {} register_command(\"gamemode\", \"c\");", Perms::default()).is_err(), "intégrée");
        assert!(h.load_source("d", "register_command(\"x\", \"absente\");", Perms::default()).is_err(), "fonction absente");
        assert!(h.load_source("e", "fn c(p, a) {} fn on_join(p) { register_command(\"y\", \"c\"); }", Perms::default()).is_ok());
        h.fire("on_join", vec![Dynamic::UNIT], None);
        assert_eq!(h.command_names().len(), 1, "pas d'enregistrement hors chargement");
        assert_eq!(h.run_command("salut", console_sender(), &["1", "2"], true), Some(vec!["ok 2".to_string()]));
        assert_eq!(h.run_command("inconnue", console_sender(), &[], true), None);
    }
}
