//! Boucle d'application winit : fenêtre, frames, ticks à 20 Hz, pile d'écrans, session.
use crate::args::Args;
use crate::audio::Audio;
use crate::bridge::{self, Integrated, NewWorld};
use crate::game::player::Controls;
use crate::game::script::{Cmd, KeyState, Script};
use crate::game::session::{Link, Session, SessionEvent};
use crate::game::world::ClientWorld;
use crate::gfx::Gfx;
use crate::gui::hud::{DebugInfo, Hud, CHAT_OPEN};
use crate::gui::widgets::KeyInput;
use crate::gui::{draw, GuiRenderer, Ui};
use crate::input::{look_delta, Action as KeyAction, Binding, KeyBindings};
use crate::paths::GamePaths;
use crate::render::{RenderView, WorldRenderer};
use crate::screens::{self, Action, Cx, Screen};
use crate::settings::Settings;
use crossbeam_channel::Receiver;
use glam::DVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use voxel_assets::{Assets, LoadOptions};
use voxel_core::{BlockPos, GameMode};
use voxel_net::C2S;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

pub fn run(args: Args) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("boucle d'évènements : {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App { args, client: None, error: None };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct App {
    args: Args,
    client: Option<Client>,
    error: Option<String>,
}

/// Connexion en cours d'établissement (fil d'arrière-plan).
enum Pending {
    Integrated(Receiver<Result<(Integrated, Link), String>>),
    Remote(Receiver<Result<Link, String>>, String),
}

/// Fond panoramique de l'écran titre : petit monde généré localement, caméra rotative.
struct Panorama {
    rx: Option<Receiver<ClientWorld>>,
    world: Option<ClientWorld>,
    renderer: Option<WorldRenderer>,
    target: Option<(wgpu::Texture, wgpu::TextureView, (u32, u32))>,
}

pub struct Client {
    /// Pseudo imposé par `--username` (non enregistré dans les options).
    username_override: Option<String>,
    window: Arc<Window>,
    gfx: Gfx,
    assets: Arc<Assets>,
    renderer: WorldRenderer,
    gui: GuiRenderer,
    settings: Settings,
    keys: KeyBindings,
    paths: GamePaths,
    audio: Audio,
    screens: Vec<Box<dyn Screen>>,
    session: Option<Session>,
    integrated: Option<Integrated>,
    pending: Option<Pending>,
    /// Mots de passe saisis pendant cette exécution (adresse -> mot de passe), jamais écrits sur disque.
    passwords: std::collections::HashMap<String, String>,
    /// Adresse du serveur distant de la partie en cours (pour redemander le mot de passe).
    remote_addr: Option<String>,
    hud: Hud,
    keys_down: FxHashSet<KeyCode>,
    mouse_down: [bool; 8],
    mods: ModifiersState,
    cursor_px: (f64, f64),
    layout: FxHashMap<KeyCode, String>,
    presses: (u8, u8, u8),
    grabbed: bool,
    focused: bool,
    start: Instant,
    last_frame: Instant,
    tick_acc: f64,
    ticks: u64,
    frame: u64,
    fps: u32,
    fps_frames: u32,
    fps_time: Instant,
    frame_ms: f32,
    hide_gui: bool,
    show_debug: bool,
    /// Ressources Minecraft 1.16.5 importées localement (`--assets-dir` ou dossier du jeu), pour F3+T.
    imported_root: Option<std::path::PathBuf>,
    /// F3 maintenu, et une combinaison F3+touche utilisée (F3 relâché n'ouvre alors pas l'écran de debug).
    f3_down: bool,
    f3_used: bool,
    /// Debug F3+G / F3+B / F3+H, pause à la perte du focus (F3+P), sélecteur de mode F3+F4.
    chunk_borders: bool,
    hitboxes: bool,
    pause_on_lost_focus: bool,
    gm_switcher: Option<GameMode>,
    /// Mode de jeu avant le passage en spectateur par F3+N.
    prev_game_mode: GameMode,
    third_person: u8,
    fullscreen: bool,
    panorama: Panorama,
    script: Option<Script>,
    script_mouse: (i32, i32),
    script_keys: FxHashSet<KeyCode>,
    script_buttons: [bool; 3],
    loading_ticks: u32,
    lan_port: Option<u16>,
    screenshot: Option<PathBuf>,
    quit: bool,
    /// Mode `--render-test` : monde local sans serveur.
    test_world: Option<ClientWorld>,
    test_camera: (DVec3, f32, f32),
}

/// Bouton souris winit -> index vanilla (0 gauche, 1 droit, 2 milieu).
fn mouse_index(b: MouseButton) -> Option<u8> {
    Some(match b {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
        MouseButton::Back => 3,
        MouseButton::Forward => 4,
        MouseButton::Other(n) if n < 8 => n as u8,
        _ => return None,
    })
}

impl App {
    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let paths = GamePaths::new(self.args.game_dir.clone());
        let settings = Settings::load(&paths.options());
        let mut attrs = Window::default_attributes()
            .with_title("Ferrocube 1.16.5")
            .with_inner_size(winit::dpi::PhysicalSize::new(self.args.width, self.args.height))
            .with_min_inner_size(winit::dpi::PhysicalSize::new(320, 240));
        if settings.fullscreen {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| format!("fenêtre : {e}"))?);
        let gfx = Gfx::new(window.clone(), settings.vsync)?;
        // Dossier importé présent (même cassé : lien vers un dossier disparu) : on tente le chargement pour que
        // l'échec soit journalisé et affiché, au lieu de passer en silence aux ressources originales.
        let imported = self.args.assets_dir.clone().or_else(|| {
            let p = paths.imported_assets();
            std::fs::symlink_metadata(&p).is_ok().then_some(p)
        });
        let t = Instant::now();
        let assets = Arc::new(Assets::load(&LoadOptions { imported_root: imported.clone() }));
        crate::gui::item::install_lang(assets.lang.clone());
        log::info!("ressources chargées ({:?}) en {:.0} ms", assets.source, t.elapsed().as_secs_f64() * 1000.0);
        let renderer = WorldRenderer::new(&gfx, &assets);
        let gui = GuiRenderer::new(&gfx, assets.clone());
        let audio = Audio::new(assets.sounds.clone(), &settings);
        let keys = KeyBindings::from_config(&settings.keys);
        let script = match &self.args.script {
            Some(p) => Some(Script::load(p)?),
            None => None,
        };
        let now = Instant::now();
        let mut c = Client {
            username_override: self.args.username.clone(),
            window,
            gfx,
            assets,
            renderer,
            gui,
            fullscreen: settings.fullscreen,
            settings,
            keys,
            paths,
            audio,
            screens: Vec::new(),
            session: None,
            integrated: None,
            pending: None,
            passwords: std::collections::HashMap::new(),
            remote_addr: None,
            hud: Hud::new(),
            keys_down: FxHashSet::default(),
            mouse_down: [false; 8],
            mods: ModifiersState::empty(),
            cursor_px: (0.0, 0.0),
            layout: FxHashMap::default(),
            presses: (0, 0, 0),
            grabbed: false,
            focused: true,
            start: now,
            last_frame: now,
            tick_acc: 0.0,
            ticks: 0,
            frame: 0,
            fps: 0,
            fps_frames: 0,
            fps_time: now,
            frame_ms: 0.0,
            hide_gui: false,
            show_debug: false,
            imported_root: imported.clone(),
            f3_down: false,
            f3_used: false,
            chunk_borders: false,
            hitboxes: false,
            pause_on_lost_focus: true,
            gm_switcher: None,
            prev_game_mode: GameMode::Creative,
            third_person: 0,
            panorama: Panorama { rx: None, world: None, renderer: None, target: None },
            script,
            script_mouse: (0, 0),
            script_keys: FxHashSet::default(),
            script_buttons: [false; 3],
            loading_ticks: 0,
            lan_port: None,
            screenshot: None,
            quit: false,
            test_world: None,
            test_camera: (DVec3::new(0.5, 80.0, 0.5), 0.0, 20.0),
        };
        if self.args.render_test {
            let seed = self.args.seed.as_deref().map(bridge::seed_from_text).unwrap_or(1);
            c.test_world = Some(build_world(seed, c.settings.render_distance.min(8) as i32));
            if let Some(cam) = &self.args.camera {
                let v: Vec<f64> = cam.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if v.len() >= 5 {
                    c.test_camera = (DVec3::new(v[0], v[1], v[2]), v[3] as f32, v[4] as f32);
                }
            }
        } else {
            c.open_screen(Box::new(screens::title::TitleScreen::new(now.elapsed().as_nanos() as u64 ^ std::process::id() as u64)));
            c.start_panorama();
            if let Some(world) = self.args.quickplay.clone() {
                c.quickplay(&world, self.args.seed.as_deref(), self.args.gamemode.as_deref());
            } else if let Some(addr) = self.args.connect.clone() {
                // Mot de passe du compte transmis par le launcher (variable d'environnement : jamais
                // sur la ligne de commande, visible par les autres programmes).
                if let Ok(p) = std::env::var("FERROCUBE_PASSWORD") {
                    if !p.is_empty() {
                        c.passwords.insert(addr.clone(), p);
                    }
                }
                c.connect(&addr);
            }
        }
        self.client = Some(c);
        Ok(())
    }
}

/// Monde généré localement (mode `--render-test` et fond panoramique).
fn build_world(seed: i64, radius: i32) -> ClientWorld {
    use voxel_core::ChunkPos;
    use voxel_world::light::LightWorld;
    struct Lw<'a>(&'a mut FxHashMap<ChunkPos, voxel_core::Chunk>);
    impl LightWorld for Lw<'_> {
        fn chunk(&self, p: ChunkPos) -> Option<&voxel_core::Chunk> {
            self.0.get(&p)
        }
        fn chunk_mut(&mut self, p: ChunkPos) -> Option<&mut voxel_core::Chunk> {
            self.0.get_mut(&p)
        }
    }
    let gen = voxel_world::generator_for(voxel_core::Dimension::Overworld, seed);
    let t = Instant::now();
    let mut map = FxHashMap::default();
    for x in -radius..=radius {
        for z in -radius..=radius {
            map.insert(ChunkPos::new(x, z), gen.generate(ChunkPos::new(x, z)));
        }
    }
    let keys: Vec<ChunkPos> = map.keys().copied().collect();
    for p in keys {
        voxel_world::light::light_new_chunk(&mut Lw(&mut map), p);
    }
    log::info!("monde local : {} tronçons générés et éclairés en {:.0} ms", map.len(), t.elapsed().as_secs_f64() * 1000.0);
    let mut w = ClientWorld::new(voxel_core::Dimension::Overworld);
    w.day_time = 6000;
    for (_, c) in map {
        w.insert_chunk(c);
    }
    w
}

impl Client {
    fn scale(&self) -> u32 {
        let (w, h) = self.gfx.size();
        draw::compute_gui_scale(w, h, self.settings.gui_scale)
    }

    fn gui_size(&self) -> (i32, i32) {
        let (w, h) = self.gfx.size();
        draw::scaled_size(w, h, self.scale())
    }

    fn mouse_gui(&self) -> (i32, i32) {
        if self.script_mouse != (0, 0) {
            return self.script_mouse;
        }
        let s = self.scale() as f64;
        ((self.cursor_px.0 / s) as i32, (self.cursor_px.1 / s) as i32)
    }

    /// Construit le contexte des écrans (emprunts disjoints des champs).
    fn shift_down(&self) -> bool {
        self.mods.shift_key()
            || [KeyCode::ShiftLeft, KeyCode::ShiftRight].iter().any(|k| self.keys_down.contains(k) || self.script_keys.contains(k))
    }

    fn with_cx<R>(&mut self, f: impl FnOnce(&mut Vec<Box<dyn Screen>>, &mut Cx) -> R) -> R {
        let shift = self.shift_down();
        let lan_available = self.integrated.is_some() && Integrated::lan_supported();
        let mut cx = Cx {
            settings: &mut self.settings,
            keys: &mut self.keys,
            paths: &self.paths,
            assets: &self.assets,
            session: self.session.as_mut(),
            audio: &mut self.audio,
            layout: &self.layout,
            window_px: self.gfx.size(),
            fullscreen: self.fullscreen,
            lan_available,
            lan_port: self.lan_port,
            ticks: self.ticks,
            shift,
            panorama: self.panorama.world.is_some() && self.panorama.target.is_some(),
        };
        f(&mut self.screens, &mut cx)
    }

    fn open_screen(&mut self, mut s: Box<dyn Screen>) {
        let (w, h) = self.gui_size();
        self.with_cx(|_, cx| s.init(cx, w, h));
        self.screens.push(s);
        self.center_cursor();
    }

    fn center_cursor(&mut self) {
        let (w, h) = self.gfx.size();
        self.cursor_px = (w as f64 / 2.0, h as f64 / 2.0);
        let _ = self.window.set_cursor_position(winit::dpi::PhysicalPosition::new(self.cursor_px.0, self.cursor_px.1));
    }

    fn reinit_top(&mut self) {
        let (w, h) = self.gui_size();
        let mut top = self.screens.pop();
        if let Some(s) = top.as_mut() {
            self.with_cx(|_, cx| s.init(cx, w, h));
        }
        if let Some(s) = top {
            self.screens.push(s);
        }
    }

    /// Applique une action d'écran.
    fn apply(&mut self, a: Action) {
        match a {
            Action::None => {}
            Action::Push(s) => self.open_screen(s),
            Action::Pop => {
                self.screens.pop();
                self.reinit_top();
            }
            Action::Replace(s) => {
                self.screens.pop();
                self.open_screen(s);
            }
            Action::CloseAll => {
                if self.session.is_some() {
                    self.screens.clear();
                } else {
                    self.screens.truncate(1);
                }
            }
            Action::ToTitle => self.quit_to_title(None),
            Action::Quit => self.quit = true,
            Action::PlayWorld(folder) => self.play_world(&folder, None),
            Action::CreateWorld(nw) => {
                let folder = bridge::unique_folder(&self.paths.saves(), &nw.name);
                self.play_world(&folder, Some(nw));
            }
            Action::DeleteWorld(folder) => {
                if let Err(e) = bridge::delete_world(&self.paths.saves(), &folder) {
                    log::warn!("suppression du monde {folder} : {e}");
                }
                self.reinit_top();
            }
            Action::Connect(addr) => self.connect(&addr),
            Action::Login { addr, password } => {
                self.passwords.insert(addr.clone(), password);
                self.connect(&addr);
            }
            Action::Send(m) => {
                if let Some(s) = self.session.as_mut() {
                    s.send(m);
                }
            }
            Action::Respawn => {
                if let Some(s) = self.session.as_mut() {
                    s.send(C2S::Respawn);
                }
                self.screens.clear();
            }
            Action::SettingsChanged => self.apply_settings(),
            Action::ToggleFullscreen => self.toggle_fullscreen(),
            Action::OpenLan => self.open_lan(),
            Action::Many(v) => {
                for a in v {
                    self.apply(a);
                }
            }
        }
    }

    fn apply_settings(&mut self) {
        self.gfx.set_vsync(self.settings.vsync);
        self.audio.apply_settings(&self.settings);
        self.settings.fullscreen = self.fullscreen;
        self.settings.keys = self.keys.to_config();
        self.settings.save(&self.paths.options());
        if let Some(s) = self.session.as_mut() {
            let vd = self.settings.render_distance.clamp(2, 32) as u8;
            s.send(C2S::Settings { view_distance: vd });
        }
    }

    fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        self.window.set_fullscreen(if self.fullscreen { Some(Fullscreen::Borderless(None)) } else { None });
        self.settings.fullscreen = self.fullscreen;
        self.settings.save(&self.paths.options());
    }

    fn open_lan(&mut self) {
        let Some(srv) = self.integrated.as_mut() else { return };
        // Port par défaut, sinon un port libre choisi par le système (vanilla : port disponible).
        let res = srv.open_to_lan(voxel_net::DEFAULT_PORT).or_else(|_| srv.open_to_lan(0));
        match res {
            Ok(port) => {
                self.lan_port = Some(port);
                if let Some(s) = self.session.as_mut() {
                    s.add_chat(format!("Monde local hébergé sur le port {port}"));
                }
            }
            Err(e) => {
                if let Some(s) = self.session.as_mut() {
                    s.add_chat(format!("§cImpossible d'ouvrir au LAN : {e}"));
                }
            }
        }
        self.screens.clear();
    }

    fn username(&self) -> String {
        // `--username` (ligne de commande) prime sur le pseudo des options.
        let n = self.username_override.as_deref().unwrap_or(&self.settings.username).trim();
        if n.is_empty() {
            "Player".into()
        } else {
            n.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(16).collect()
        }
    }

    fn quickplay(&mut self, name: &str, seed: Option<&str>, mode: Option<&str>) {
        let saves = self.paths.saves();
        let exists = saves.join(name).join("level.json").exists() || bridge::list_worlds(&saves).iter().any(|w| w.folder == name);
        if exists {
            self.play_world(name, None);
        } else {
            let gm = mode.and_then(GameMode::from_name).unwrap_or(GameMode::Survival);
            let nw = NewWorld {
                name: name.into(),
                seed: seed.map(bridge::seed_from_text).unwrap_or_else(|| self.start.elapsed().as_nanos() as i64),
                game_mode: gm,
                hardcore: false,
                difficulty: voxel_core::Difficulty::Normal,
                cheats: true,
            };
            self.play_world(name, Some(nw));
        }
    }

    fn play_world(&mut self, folder: &str, new: Option<NewWorld>) {
        let dir = self.paths.saves().join(folder);
        let user = self.username();
        let vd = self.settings.render_distance.clamp(2, 32) as u8;
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name("démarrage-serveur".into())
            .spawn(move || {
                let _ = tx.send(bridge::start_integrated(&dir, new.as_ref(), &user, vd));
            })
            .ok();
        self.pending = Some(Pending::Integrated(rx));
        self.screens.truncate(1);
        self.open_screen(Box::new(screens::ingame::LoadingScreen::new("Démarrage du serveur intégré...")));
    }

    fn connect(&mut self, addr: &str) {
        let user = self.username();
        let password = self.passwords.get(addr).cloned().unwrap_or_default();
        let skin = self.paths.load_skin();
        self.remote_addr = Some(addr.to_string());
        let vd = self.settings.render_distance.clamp(2, 32) as u8;
        let a = addr.to_string();
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name("connexion".into())
            .spawn(move || {
                let _ = tx.send(bridge::connect_tcp(&a, &user, vd, &password, skin));
            })
            .ok();
        self.pending = Some(Pending::Remote(rx, addr.to_string()));
        self.open_screen(Box::new(screens::multiplayer::ConnectingScreen::new(addr)));
    }

    fn poll_pending(&mut self) {
        let Some(p) = self.pending.take() else { return };
        match p {
            Pending::Integrated(rx) => match rx.try_recv() {
                Ok(Ok((srv, link))) => {
                    self.integrated = Some(srv);
                    self.start_session(link, true);
                }
                Ok(Err(e)) => {
                    self.screens.truncate(1);
                    self.open_screen(Box::new(screens::Message::new("Impossible de lancer le monde", &e, "Retour à l'écran titre", true)));
                }
                Err(crossbeam_channel::TryRecvError::Empty) => self.pending = Some(Pending::Integrated(rx)),
                Err(_) => self.open_screen(Box::new(screens::Message::new(
                    "Impossible de lancer le monde",
                    "Le serveur intégré s'est arrêté",
                    "Retour à l'écran titre",
                    true,
                ))),
            },
            Pending::Remote(rx, addr) => match rx.try_recv() {
                Ok(Ok(link)) => {
                    self.start_session(link, false);
                }
                Ok(Err(e)) => {
                    if self.screens.last().map(|s| s.name() == "connecting").unwrap_or(false) {
                        self.screens.pop();
                    }
                    self.open_screen(Box::new(screens::Message::new("Échec de la connexion au serveur", &e, "Retour", false)));
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {
                    // Annulé par l'utilisateur ?
                    if self.screens.last().map(|s| s.name() == "connecting").unwrap_or(false) {
                        self.pending = Some(Pending::Remote(rx, addr));
                    }
                }
                Err(_) => {}
            },
        }
    }

    fn start_session(&mut self, link: Link, single: bool) {
        let user = self.username();
        let mut session = Session::new(link, &user, single);
        // Sa propre skin (solo comme multijoueur) : vue à la troisième personne et main.
        session.world.local_name = Some(user.to_ascii_lowercase());
        let skin = self.paths.load_skin();
        if !skin.is_empty() {
            session.world.set_skin(&user, &skin);
        }
        self.session = Some(session);
        self.loading_ticks = 0;
        self.hud = Hud::new();
        self.third_person = 0;
        // Le panorama n'est plus nécessaire en jeu.
        self.panorama = Panorama { rx: None, world: None, renderer: None, target: None };
        self.screens.clear();
        self.open_screen(Box::new(screens::ingame::LoadingScreen::new("Connexion...")));
    }

    /// Quitte la partie (sauvegarde en solo) et revient au titre, avec un message éventuel.
    fn quit_to_title(&mut self, message: Option<(String, String)>) {
        if let Some(mut s) = self.session.take() {
            s.disconnect();
            s.world.clear();
            // Le rendu libère les maillages des tronçons retirés.
            let view = self.view_for(&s, 0.0);
            self.renderer.prepare(&self.gfx, &mut s.world, &view);
        }
        if let Some(srv) = self.integrated.take() {
            log::info!("arrêt du serveur intégré (sauvegarde)");
            srv.shutdown();
        }
        self.pending = None;
        self.lan_port = None;
        self.screens.clear();
        self.open_screen(Box::new(screens::title::TitleScreen::new(self.ticks)));
        if let Some((title, reason)) = message {
            self.open_screen(Box::new(screens::Message::new(&title, &reason, "Retour à l'écran titre", true)));
        }
        self.start_panorama();
    }

    fn start_panorama(&mut self) {
        if self.panorama.world.is_some() || self.panorama.rx.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name("panorama".into())
            .spawn(move || {
                let _ = tx.send(build_world(20_241_201, 3));
            })
            .ok();
        self.panorama.rx = Some(rx);
    }

    fn view_for(&self, s: &Session, partial: f32) -> RenderView {
        let p = &s.player;
        RenderView {
            eye: p.eye(partial),
            yaw: p.yaw,
            pitch: p.pitch,
            partial_tick: partial,
            dimension: s.world.dimension,
            eye_in_water: p.eye_in_water,
            eye_in_lava: p.eye_in_lava,
            target: p.target_block().map(|h| h.pos),
            breaking: p.breaking(),
            // Objet affiché par la main : celui en cours d'équipement (change une fois la main en bas).
            held_item: p.equip_stack.clone(),
            swing_progress: p.swing_progress(partial),
            equip_progress: 1.0 - p.equip_progress(partial),
            use_ticks: if p.use_active && s.using_stack().is_some() { p.use_ticks as f32 + partial } else { -1.0 },
            fov_scale: {
                // `FOVModifier` : arc tendu, 1 - 0.15 × min(1, t/20)².
                if p.use_active && s.held().name() == "bow" {
                    let f = ((p.use_ticks as f32 + partial) / 20.0).min(1.0);
                    1.0 - f * f * 0.15
                } else {
                    1.0
                }
            },
            walk_dist: p.prev_horizontal_speed + (p.horizontal_speed - p.prev_horizontal_speed) * partial,
            bob_amount: p.prev_stride + (p.stride - p.prev_stride) * partial,
            third_person: self.third_person,
            local_entity: Some(s.entity_id),
            hide_hand: self.hide_gui || s.game_mode == GameMode::Spectator,
            night_vision: s.night_vision_factor(partial),
            settings: self.settings.render_settings(),
            chunk_borders: self.chunk_borders,
            hitboxes: self.hitboxes,
        }
    }

    fn in_game_no_screen(&self) -> bool {
        self.session.is_some() && self.screens.is_empty()
    }

    fn update_grab(&mut self) {
        let want = self.in_game_no_screen() && self.focused;
        if want == self.grabbed {
            return;
        }
        self.grabbed = want;
        if want {
            if self.window.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                let _ = self.window.set_cursor_grab(CursorGrabMode::Confined);
            }
            self.window.set_cursor_visible(false);
        } else {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            self.window.set_cursor_visible(true);
        }
    }

    fn binding_down(&self, a: KeyAction) -> bool {
        match self.keys.get(a) {
            Binding::Key(k) => self.keys_down.contains(&k) || self.script_keys.contains(&k),
            Binding::Mouse(b) => self.mouse_down.get(b as usize).copied().unwrap_or(false) || (b < 3 && self.script_buttons[b as usize]),
            Binding::None => false,
        }
    }

    fn controls(&mut self) -> Controls {
        let c = Controls {
            forward: self.binding_down(KeyAction::Forward),
            back: self.binding_down(KeyAction::Back),
            left: self.binding_down(KeyAction::Left),
            right: self.binding_down(KeyAction::Right),
            jump: self.binding_down(KeyAction::Jump),
            sneak: self.binding_down(KeyAction::Sneak),
            sprint: self.binding_down(KeyAction::Sprint),
            attack: self.binding_down(KeyAction::Attack),
            use_item: self.binding_down(KeyAction::Use),
            attack_presses: self.presses.0,
            use_presses: self.presses.1,
            pick_presses: self.presses.2,
        };
        self.presses = (0, 0, 0);
        c
    }

    /// Entrée en jeu (touches/boutons liés) hors écran.
    fn game_input(&mut self, b: Binding) {
        let actions: Vec<KeyAction> = self.keys.actions_for(b).collect();
        let creative = self.session.as_ref().map(|s| s.is_creative()).unwrap_or(false);
        for a in actions {
            match a {
                KeyAction::Attack => self.presses.0 = self.presses.0.saturating_add(1),
                KeyAction::Use => self.presses.1 = self.presses.1.saturating_add(1),
                KeyAction::PickItem => self.presses.2 = self.presses.2.saturating_add(1),
                KeyAction::Inventory => {
                    let Some(s) = self.session.as_ref() else { continue };
                    if s.game_mode == GameMode::Spectator {
                        continue;
                    }
                    if creative {
                        self.open_screen(Box::new(screens::creative::CreativeScreen::new()));
                    } else if let Some(sc) = screens::container::ContainerScreen::new(0, voxel_net::WindowKind::PlayerInventory) {
                        self.open_screen(Box::new(sc));
                    }
                }
                KeyAction::Chat => self.open_screen(Box::new(screens::ingame::ChatScreen::new(""))),
                KeyAction::Command => self.open_screen(Box::new(screens::ingame::ChatScreen::new("/"))),
                KeyAction::Drop => {
                    let ctrl = self.mods.control_key();
                    if let Some(s) = self.session.as_mut() {
                        if !s.held().is_empty() {
                            s.send(C2S::DropHeld { whole_stack: ctrl });
                            s.player.swing();
                        }
                    }
                }
                KeyAction::SwapOffhand => {
                    if let Some(s) = self.session.as_mut() {
                        s.send(C2S::SwapHands);
                    }
                }
                KeyAction::Hotbar(i) => {
                    if let Some(s) = self.session.as_mut() {
                        s.select_hotbar(i);
                    }
                }
                KeyAction::TogglePerspective => self.third_person = (self.third_person + 1) % 3,
                _ => {}
            }
        }
    }

    fn key_event(&mut self, code: KeyCode, pressed: bool, repeat: bool, text: Option<&str>) {
        if pressed {
            self.keys_down.insert(code);
        } else {
            self.keys_down.remove(&code);
            if code == KeyCode::F3 && self.f3_down {
                self.f3_down = false;
                if let Some(gm) = self.gm_switcher.take() {
                    self.send_command(&format!("/gamemode {}", gm.name()));
                } else if !self.f3_used && self.screens.is_empty() && self.session.is_some() {
                    self.show_debug = !self.show_debug;
                    self.settings.show_debug = self.show_debug;
                }
            }
            return;
        }
        // Raccourcis globaux.
        if !repeat && self.keys.get(KeyAction::Fullscreen) == Binding::Key(code) {
            self.toggle_fullscreen();
            return;
        }
        if !repeat && self.keys.get(KeyAction::Screenshot) == Binding::Key(code) {
            let dir = self.paths.screenshots();
            self.screenshot = Some(dir.join(format!("{}.png", screenshot_name())));
            return;
        }
        if !self.screens.is_empty() {
            let k = KeyInput { code, shift: self.mods.shift_key(), ctrl: self.mods.control_key(), alt: self.mods.alt_key(), repeat };
            let a = self.with_cx(|st, cx| st.last_mut().map(|s| s.key(cx, &k)).unwrap_or(Action::None));
            let opened_now = matches!(a, Action::Push(_));
            self.apply(a);
            if let Some(t) = text.filter(|_| !opened_now) {
                for c in t.chars().filter(|c| !c.is_control()) {
                    let a = self.with_cx(|st, cx| st.last_mut().map(|s| s.char_typed(cx, c)).unwrap_or(Action::None));
                    self.apply(a);
                }
            }
            return;
        }
        if self.session.is_none() {
            return;
        }
        if repeat {
            return;
        }
        match code {
            KeyCode::Escape => self.open_screen(Box::new(screens::ingame::PauseScreen::new())),
            KeyCode::F1 => self.hide_gui = !self.hide_gui,
            // F3 : l'écran de debug bascule au relâchement, sauf si une combinaison F3+touche a servi.
            KeyCode::F3 => {
                self.f3_down = true;
                self.f3_used = false;
            }
            _ if self.f3_down && self.f3_combo(code) => self.f3_used = true,
            _ => self.game_input(Binding::Key(code)),
        }
    }

    /// Message local « [Debug]: ... » (jaune gras, comme `KeyboardListener.printDebugMessage`).
    fn debug_message(&mut self, text: &str) {
        if let Some(s) = self.session.as_mut() {
            s.add_chat(format!("§e§l[Debug]:§r {text}"));
        }
    }

    fn send_command(&mut self, cmd: &str) {
        if let Some(s) = self.session.as_mut() {
            s.send(C2S::Chat { text: cmd.to_string() });
        }
    }

    /// Combinaisons F3 + touche de 1.16.5 (`KeyboardListener.processKeyF3`). Vrai si la touche est utilisée.
    fn f3_combo(&mut self, code: KeyCode) -> bool {
        let shift = self.shift_down();
        match code {
            KeyCode::KeyA => {
                if let Some(s) = self.session.as_ref() {
                    self.renderer.remesh_all(&s.world);
                }
                self.debug_message("Rechargement de tous les tronçons");
            }
            KeyCode::KeyB => {
                self.hitboxes = !self.hitboxes;
                self.debug_message(if self.hitboxes { "Boîtes de collision : affichées" } else { "Boîtes de collision : masquées" });
            }
            KeyCode::KeyC => {
                let Some(s) = self.session.as_ref() else { return true };
                let dim = match s.world.dimension {
                    voxel_core::Dimension::Nether => "the_nether",
                    voxel_core::Dimension::End => "the_end",
                    _ => "overworld",
                };
                let p = s.player.body.pos;
                let cmd = format!(
                    "/execute in minecraft:{dim} run tp @s {:.2} {:.2} {:.2} {:.2} {:.2}",
                    p.x, p.y, p.z, s.player.yaw, s.player.pitch
                );
                crate::gui::widgets::clipboard_set(&cmd);
                self.debug_message("Position copiée dans le presse-papiers");
            }
            KeyCode::KeyD => {
                if let Some(s) = self.session.as_mut() {
                    s.chat.clear();
                    s.chat_scroll = 0;
                }
            }
            KeyCode::KeyF => {
                let d = self.settings.render_distance as i32 + if shift { -1 } else { 1 };
                self.settings.render_distance = d.clamp(2, 32) as u32;
                let n = self.settings.render_distance;
                self.apply(Action::SettingsChanged);
                self.debug_message(&format!("Distance d'affichage : {n}"));
            }
            KeyCode::KeyG => {
                self.chunk_borders = !self.chunk_borders;
                self.debug_message(if self.chunk_borders {
                    "Bordures des tronçons : affichées"
                } else {
                    "Bordures des tronçons : masquées"
                });
            }
            KeyCode::KeyH => {
                let on = !crate::gui::item::advanced_tooltips();
                crate::gui::item::set_advanced_tooltips(on);
                self.debug_message(if on { "Infobulles avancées : affichées" } else { "Infobulles avancées : masquées" });
            }
            KeyCode::KeyI => {
                // Copie l'état du bloc visé sous forme de commande /setblock.
                let Some(s) = self.session.as_ref() else { return true };
                match s.player.target_block() {
                    Some(h) => {
                        let state = voxel_core::BlockGetter::get(&s.world, h.pos);
                        let cmd =
                            format!("/setblock {} {} {} {}", h.pos.x, h.pos.y, h.pos.z, voxel_core::registry().state_to_string(state));
                        crate::gui::widgets::clipboard_set(&cmd);
                        self.debug_message("Données du bloc visé copiées dans le presse-papiers");
                    }
                    None => self.debug_message("Aucun bloc visé"),
                }
            }
            KeyCode::KeyN => {
                // Spectateur <-> mode précédent (commande : nécessite d'être opérateur).
                let Some(s) = self.session.as_ref() else { return true };
                let cur = s.game_mode;
                if cur == GameMode::Spectator {
                    let back = self.prev_game_mode;
                    self.send_command(&format!("/gamemode {}", back.name()));
                } else {
                    self.prev_game_mode = cur;
                    self.send_command("/gamemode spectator");
                }
            }
            KeyCode::KeyP => {
                self.pause_on_lost_focus = !self.pause_on_lost_focus;
                self.debug_message(if self.pause_on_lost_focus {
                    "Pause à la perte du focus : activée"
                } else {
                    "Pause à la perte du focus : désactivée"
                });
            }
            KeyCode::KeyQ => {
                for l in [
                    "§eTouches disponibles :",
                    "F3 + A = recharger les tronçons",
                    "F3 + B = afficher les boîtes de collision",
                    "F3 + C = copier la position (commande /execute ... tp)",
                    "F3 + D = effacer le tchat",
                    "F3 + F = distance d'affichage (Maj : réduire)",
                    "F3 + G = bordures des tronçons",
                    "F3 + H = infobulles avancées",
                    "F3 + I = copier les données du bloc visé",
                    "F3 + N = spectateur <-> mode précédent",
                    "F3 + P = pause à la perte du focus",
                    "F3 + Q = cette aide",
                    "F3 + T = recharger les ressources",
                    "F3 + F4 = sélecteur de mode de jeu",
                    "F3 + Échap = pause sans menu",
                ] {
                    if let Some(s) = self.session.as_mut() {
                        s.add_chat(l.to_string());
                    }
                }
            }
            KeyCode::KeyT => {
                // F3+T : rechargement des ressources (textures, modèles, langue) depuis le disque.
                let assets = Arc::new(Assets::load(&LoadOptions { imported_root: self.imported_root.clone() }));
                crate::gui::item::install_lang(assets.lang.clone());
                if let Some(s) = self.session.as_ref() {
                    self.renderer.reload_assets(&self.gfx, &assets, &s.world);
                }
                self.gui = GuiRenderer::new(&self.gfx, assets.clone());
                self.assets = assets;
                // F3+T : rechargement des packs de shaders (agent shaders)
                let shaders = self.renderer.reload_shader_pack(&self.gfx, &self.paths).unwrap_or_else(|e| e);
                self.debug_message("Ressources rechargées");
                self.debug_message(&shaders);
            }
            KeyCode::F4 => {
                // Sélecteur de mode de jeu (1.16) : F4 fait défiler, appliqué au relâchement de F3.
                let cur = self.gm_switcher.or_else(|| self.session.as_ref().map(|s| s.game_mode)).unwrap_or(GameMode::Survival);
                self.gm_switcher = Some(match cur {
                    GameMode::Survival => GameMode::Creative,
                    GameMode::Creative => GameMode::Adventure,
                    GameMode::Adventure => GameMode::Spectator,
                    GameMode::Spectator => GameMode::Survival,
                });
            }
            KeyCode::Escape => {
                // Pause sans menu : écran de pause masqué (jeu figé en solo).
                self.open_screen(Box::new(screens::ingame::PauseScreen::without_menu()));
            }
            _ => return false,
        }
        true
    }
    fn mouse_event(&mut self, b: u8, pressed: bool) {
        self.mouse_event_from(b, pressed, false);
    }

    /// `scripted` : clic d'un script de test (n'exige pas la capture de la souris).
    fn mouse_event_from(&mut self, b: u8, pressed: bool, scripted: bool) {
        if (b as usize) < self.mouse_down.len() {
            self.mouse_down[b as usize] = pressed;
        }
        let (mx, my) = self.mouse_gui();
        if !self.screens.is_empty() {
            let a = self.with_cx(|st, cx| match st.last_mut() {
                Some(s) if pressed => s.mouse_down(cx, mx, my, b),
                Some(s) => s.mouse_up(cx, mx, my, b),
                None => Action::None,
            });
            self.apply(a);
            return;
        }
        if pressed && self.session.is_some() {
            if !self.grabbed && !scripted {
                self.update_grab();
                return;
            }
            self.game_input(Binding::Mouse(b));
        }
    }

    fn scroll_event(&mut self, delta: f64) {
        if delta == 0.0 {
            return;
        }
        let (mx, my) = self.mouse_gui();
        if !self.screens.is_empty() {
            let a = self.with_cx(|st, cx| st.last_mut().map(|s| s.scroll(cx, mx, my, delta)).unwrap_or(Action::None));
            self.apply(a);
            return;
        }
        if let Some(s) = self.session.as_mut() {
            // Molette : emplacement précédent vers le haut (`PlayerInventory.scrollInHotbar`).
            let d = if delta > 0.0 { -1 } else { 1 };
            let next = (s.selected as i32 + d).rem_euclid(9) as u8;
            s.select_hotbar(next);
        }
    }

    /// Un tick client (20 Hz).
    fn tick(&mut self) {
        self.ticks += 1;
        self.poll_pending();
        self.run_script();
        let paused_single =
            self.session.as_ref().map(|s| s.singleplayer).unwrap_or(false) && self.screens.last().map(|s| s.pauses()).unwrap_or(false);
        let controls = if self.in_game_no_screen() { self.controls() } else { Controls::default() };
        if let Some(s) = self.session.as_mut() {
            s.poll();
            s.tick_local(&controls, paused_single);
            s.tick_world();
            self.hud.tick(s);
        }
        self.handle_session_events();
        // Fin du chargement.
        if self.screens.last().map(|s| s.name() == "loading").unwrap_or(false) {
            if let Some(s) = self.session.as_ref() {
                self.loading_ticks += 1;
                let center = BlockPos::from_vec(s.player.body.pos).chunk();
                let (n, total) = screens::ingame::chunk_progress(&|p| s.world.is_loaded(p), center, screens::ingame::READY_RADIUS);
                let ready = s.has_position && (n == total || (self.loading_ticks > 600 && s.world.is_loaded(center)));
                if ready {
                    self.screens.retain(|sc| sc.name() != "loading");
                    if self.screens.iter().any(|sc| sc.name() == "title") {
                        self.screens.clear();
                    }
                }
            }
        }
        let a = self.with_cx(|st, cx| st.last_mut().map(|s| s.tick(cx)).unwrap_or(Action::None));
        self.apply(a);
        let in_game = self.session.is_some();
        self.audio.tick_music(in_game);
        // Panorama prêt ?
        if let Some(rx) = &self.panorama.rx {
            if let Ok(w) = rx.try_recv() {
                self.panorama.world = Some(w);
                self.panorama.rx = None;
            }
        }
    }

    fn handle_session_events(&mut self) {
        let Some(s) = self.session.as_mut() else { return };
        let events = std::mem::take(&mut s.events);
        let listener = s.player.eye(1.0);
        let yaw = s.player.yaw;
        let hardcore = s.hardcore;
        for e in events {
            match e {
                SessionEvent::Sound { name, pos, volume, pitch, category } => {
                    self.audio.play_at(&name, pos, volume, pitch, category, listener, yaw)
                }
                SessionEvent::OpenWindow(id) => {
                    let kind = self.session.as_ref().and_then(|s| s.window.as_ref()).map(|w| w.kind);
                    self.screens
                        .retain(|sc| !matches!(sc.name(), "inventory" | "crafting_table" | "furnace" | "container" | "creative" | "chat"));
                    match kind.and_then(|k| screens::container::ContainerScreen::new(id, k)) {
                        Some(sc) => self.open_screen(Box::new(sc)),
                        None => {
                            if let Some(s) = self.session.as_mut() {
                                s.send(C2S::CloseWindow { window: id });
                                s.window = None;
                                s.add_chat("§7Cette interface n'est pas encore prise en charge par le client.".into());
                            }
                        }
                    }
                }
                SessionEvent::CloseWindow(_) => {
                    self.screens.retain(|sc| !matches!(sc.name(), "crafting_table" | "furnace" | "container"));
                }
                SessionEvent::Death(msg) => {
                    self.screens.clear();
                    self.open_screen(Box::new(screens::ingame::DeathScreen::new(&msg, hardcore)));
                }
                SessionEvent::Respawned => {
                    self.screens.retain(|sc| sc.name() != "death");
                    // Changement de dimension : écran « terrain » jusqu'à l'arrivée des chunks.
                    if self.screens.iter().all(|sc| sc.name() != "loading") {
                        self.loading_ticks = 0;
                        self.open_screen(Box::new(screens::ingame::LoadingScreen::new("Chargement du terrain")));
                    }
                }
                SessionEvent::Disconnected(reason) => {
                    let single = self.session.as_ref().map(|s| s.singleplayer).unwrap_or(false);
                    // Compte : le serveur demande (ou refuse) le mot de passe -> écran de saisie.
                    if let (false, Some(msg), Some(addr)) = (single, reason.strip_prefix(voxel_net::AUTH_PREFIX), self.remote_addr.clone())
                    {
                        let msg = msg.to_string();
                        self.passwords.remove(&addr);
                        self.quit_to_title(None);
                        let user = self.username();
                        self.open_screen(Box::new(screens::multiplayer::PasswordScreen::new(&addr, &user, &msg)));
                        return;
                    }
                    self.quit_to_title(Some((if single { "Partie interrompue".into() } else { "Connexion perdue".into() }, reason)));
                    return;
                }
                SessionEvent::SignEditor(pos) => {
                    self.screens.clear();
                    self.open_screen(Box::new(screens::ingame::SignScreen::new(pos)));
                }
                SessionEvent::Particles { kind, pos, spread, speed, count } => {
                    use crate::render::ParticleKind as RK;
                    use voxel_net::ParticleKind as NK;
                    match kind {
                        // Casse de bloc : 4x4x4 particules texturées (`addBlockDestroyEffects`).
                        NK::Block(state) => self.renderer.spawn_block_break(voxel_core::BlockPos::from_vec(pos), state),
                        other => {
                            let rk = match other {
                                NK::Smoke | NK::Poof => Some(RK::Smoke),
                                NK::LargeSmoke | NK::Explosion => Some(RK::LargeSmoke),
                                NK::Splash | NK::DripWater => Some(RK::Splash),
                                NK::Bubble => Some(RK::Bubble),
                                NK::Crit | NK::Enchant => Some(RK::Crit),
                                NK::Flame | NK::Lava | NK::DripLava => Some(RK::Flame),
                                NK::Heart | NK::HappyVillager => Some(RK::Heart),
                                _ => None,
                            };
                            // Types sans sprite dédié dans ce moteur de particules : ignorés (pas d'effet simulé).
                            if let Some(rk) = rk {
                                self.renderer.spawn_particles(rk, pos, spread, speed, count as u32);
                            }
                        }
                    }
                }
                SessionEvent::BlockHit { pos, face, state } => self.renderer.spawn_block_hit(pos, face, state),
                SessionEvent::Explosion(pos, _) => {
                    self.audio.play_at("entity.generic.explode", pos, 4.0, 1.0, voxel_net::SoundCategory::Blocks, listener, yaw)
                }
            }
        }
    }

    fn run_script(&mut self) {
        if self.screenshot.is_some() {
            return;
        }
        let Some(mut script) = self.script.take() else { return };
        let in_game = self.in_game_no_screen()
            || (self.session.is_some() && self.screens.iter().all(|s| s.name() != "loading" && s.name() != "title"));
        let top = self.screens.last().map(|s| s.name()).unwrap_or("game");
        let cmds = script.step(&|what| match what {
            "ingame" => in_game,
            w => w.strip_prefix("screen ").map(|n| n == top).unwrap_or(false),
        });
        for c in cmds {
            self.exec(c);
        }
        if script.done() {
            log::info!("script terminé");
        } else {
            self.script = Some(script);
        }
    }

    fn exec(&mut self, c: Cmd) {
        log::info!("script : {c:?}");
        match c {
            Cmd::Wait(_) | Cmd::WaitFor { .. } => {}
            Cmd::Key { name, state } => {
                let Some(code) = crate::input::key_from_name(&name) else {
                    log::warn!("script : touche inconnue {name}");
                    return;
                };
                match state {
                    KeyState::Down => {
                        self.script_keys.insert(code);
                        self.key_event(code, true, false, None);
                    }
                    KeyState::Up => {
                        self.script_keys.remove(&code);
                        self.key_event(code, false, false, None);
                    }
                    KeyState::Press => {
                        self.key_event(code, true, false, None);
                        self.keys_down.remove(&code);
                    }
                }
            }
            Cmd::Look(y, p) => {
                if let Some(s) = self.session.as_mut() {
                    s.player.yaw = y;
                    s.player.pitch = p.clamp(-90.0, 90.0);
                }
            }
            Cmd::Turn(dy, dp) => {
                if let Some(s) = self.session.as_mut() {
                    s.player.yaw += dy;
                    s.player.pitch = (s.player.pitch + dp).clamp(-90.0, 90.0);
                }
            }
            Cmd::Click { button, state } => {
                let b = button as usize;
                match state {
                    KeyState::Down => {
                        self.script_buttons[b] = true;
                        self.mouse_event_from(button, true, true);
                        self.mouse_down[b] = false;
                    }
                    KeyState::Up => {
                        self.script_buttons[b] = false;
                        self.mouse_event_from(button, false, true);
                    }
                    KeyState::Press => {
                        self.mouse_event_from(button, true, true);
                        self.mouse_event_from(button, false, true);
                    }
                }
            }
            Cmd::Mouse(x, y) => {
                self.script_mouse = (x, y);
                let a = self.with_cx(|st, cx| st.last_mut().map(|s| s.mouse_move(cx, x, y)).unwrap_or(Action::None));
                self.apply(a);
            }
            Cmd::Button(label) => {
                let pos = self.screens.last_mut().and_then(|s| s.button_at(&label));
                match pos {
                    Some((x, y)) => {
                        self.script_mouse = (x, y);
                        self.mouse_event(0, true);
                        self.mouse_event(0, false);
                    }
                    None => log::warn!("script : bouton « {label} » introuvable"),
                }
            }
            Cmd::Select(i) => {
                if let Some(s) = self.session.as_mut() {
                    s.select_hotbar(i);
                }
            }
            Cmd::Chat(t) => {
                if let Some(s) = self.session.as_mut() {
                    s.send(C2S::Chat { text: t });
                }
            }
            Cmd::Type(t) => {
                for ch in t.chars() {
                    let a = self.with_cx(|st, cx| st.last_mut().map(|s| s.char_typed(cx, ch)).unwrap_or(Action::None));
                    self.apply(a);
                }
            }
            Cmd::Open(what) => match what.as_str() {
                "inventory" => self.game_input(self.keys.get(KeyAction::Inventory)),
                "chat" => self.open_screen(Box::new(screens::ingame::ChatScreen::new(""))),
                "pause" => self.open_screen(Box::new(screens::ingame::PauseScreen::new())),
                "options" => self.open_screen(Box::new(screens::options::OptionsScreen::new())),
                "video" => self.open_screen(Box::new(screens::options::OptionList::video())),
                "sounds" => self.open_screen(Box::new(screens::options::OptionList::sounds())),
                "controls" => self.open_screen(Box::new(screens::options::ControlsScreen::new())),
                "creative" => self.open_screen(Box::new(screens::creative::CreativeScreen::new())),
                "survival_inventory" => {
                    if let Some(sc) = screens::container::ContainerScreen::new(0, voxel_net::WindowKind::PlayerInventory) {
                        self.open_screen(Box::new(sc));
                    }
                }
                "worlds" => {
                    let s = self.with_cx(|_, cx| screens::worlds::SelectWorld::new(cx));
                    self.open_screen(Box::new(s));
                }
                "create_world" => {
                    let s = self.with_cx(|_, cx| screens::worlds::CreateWorld::new(cx));
                    self.open_screen(Box::new(s));
                }
                "multiplayer" => {
                    let s = self.with_cx(|_, cx| screens::multiplayer::ServerList::new(cx));
                    self.open_screen(Box::new(s));
                }
                "close" => self.screens.clear(),
                "debug" => self.show_debug = !self.show_debug,
                "playerlist" => {}
                o => log::warn!("script : écran inconnu {o}"),
            },
            Cmd::Screenshot(p) => self.screenshot = Some(p),
            Cmd::Log(m) => log::info!("script : {m}"),
            Cmd::Quit => self.quit = true,
        }
    }

    fn ensure_panorama_target(&mut self) {
        let size = self.gfx.size();
        if self.panorama.target.as_ref().map(|t| t.2 == size).unwrap_or(false) {
            return;
        }
        let tex = self.gfx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("panorama"),
            size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.gfx.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        self.gui.set_external(&self.gfx, "$panorama", &view);
        self.panorama.target = Some((tex, view, size));
    }

    fn frame(&mut self, args: &Args) -> Result<(), String> {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64();
        self.last_frame = now;
        self.frame += 1;
        self.fps_frames += 1;
        self.frame_ms = (dt * 1000.0) as f32;
        if (now - self.fps_time).as_secs_f64() >= 1.0 {
            self.fps = self.fps_frames;
            self.fps_frames = 0;
            self.fps_time = now;
        }
        self.tick_acc += dt.min(0.5);
        let mut n = 0;
        // Une capture demandée fige la simulation jusqu'au rendu de la frame.
        while self.tick_acc >= 0.05 && n < 10 && self.screenshot.is_none() {
            self.tick_acc -= 0.05;
            self.tick();
            n += 1;
        }
        self.update_grab();
        let partial = (self.tick_acc / 0.05).clamp(0.0, 1.0) as f32;
        let surface = match self.gfx.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                let (w, h) = self.gfx.size();
                self.gfx.resize(w, h);
                return Ok(());
            }
            Err(e) => return Err(e.to_string()),
        };
        let target = surface.texture.create_view(&Default::default());
        let mut encoder = self.gfx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        // --- Monde ---
        let mut world_drawn = false;
        if let Some(mut s) = self.session.take() {
            s.player.update_target(&s.world, &self.assets, s.game_mode, partial, s.entity_id);
            let view = self.view_for(&s, partial);
            self.renderer.prepare(&self.gfx, &mut s.world, &view);
            self.renderer.render(&self.gfx, &mut encoder, &target, &s.world, &view);
            world_drawn = true;
            self.session = Some(s);
        } else if let Some(mut w) = self.test_world.take() {
            let view = RenderView {
                eye: self.test_camera.0,
                yaw: self.test_camera.1,
                pitch: self.test_camera.2,
                hide_hand: true,
                settings: self.settings.render_settings(),
                ..Default::default()
            };
            self.renderer.prepare(&self.gfx, &mut w, &view);
            self.renderer.render(&self.gfx, &mut encoder, &target, &w, &view);
            world_drawn = true;
            self.test_world = Some(w);
        } else if self.panorama.world.is_some() && self.screens.first().map(|s| s.name() == "title").unwrap_or(false) {
            self.ensure_panorama_target();
            if self.panorama.renderer.is_none() {
                self.panorama.renderer = Some(WorldRenderer::new(&self.gfx, &self.assets));
            }
            let t = self.start.elapsed().as_secs_f32();
            let mut settings = self.settings.render_settings();
            settings.render_distance = settings.render_distance.min(4);
            // Caméra quelques blocs au-dessus du sol au centre du monde généré.
            let pano_y = self
                .panorama
                .world
                .as_ref()
                .and_then(|w| w.chunks.get(&voxel_core::ChunkPos::new(0, 0)))
                .map(|c| c.height(8, 8) as f64 + 6.0)
                .unwrap_or(90.0)
                .clamp(8.0, 250.0);
            let view = RenderView {
                eye: DVec3::new(8.5, pano_y, 8.5),
                yaw: -t * 3.0,
                pitch: 25.0 + (t * 0.05).sin() * 5.0,
                hide_hand: true,
                settings,
                ..Default::default()
            };
            if let (Some(r), Some(w), Some((_, tv, _))) =
                (self.panorama.renderer.as_mut(), self.panorama.world.as_mut(), self.panorama.target.as_ref())
            {
                r.prepare(&self.gfx, w, &view);
                r.render(&self.gfx, &mut encoder, tv, w, &view);
            }
        }
        if !world_drawn {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("effacement"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }
        // --- Interface ---
        let (pw, ph) = self.gfx.size();
        let scale = self.scale();
        self.gui.begin(pw, ph, scale);
        let mouse = self.mouse_gui();
        let millis = self.start.elapsed().as_millis() as u64;
        let debug = DebugInfo {
            fps: self.fps,
            frame_ms: self.frame_ms,
            renderer: self.renderer.stats(),
            window: (pw, ph),
            gpu: self.gfx.adapter_info.name.clone(),
            backend: format!("{:?}", self.gfx.adapter_info.backend),
        };
        let tab_down = self.binding_down(KeyAction::PlayerList);
        CHAT_OPEN.with(|c| c.set(self.screens.last().map(|s| s.name() == "chat").unwrap_or(false)));
        {
            let mut ui = Ui { d: &mut self.gui.list, assets: &self.assets, mouse, ticks: self.ticks, partial, millis };
            let hud_visible = self.screens.iter().all(|s| s.over_world());
            if let Some(s) = self.session.as_ref() {
                if !self.hide_gui && hud_visible && s.has_position {
                    // Écart voulu (demande de Tomy) : la liste Tab s'affiche aussi en solo, où vanilla la masque.
                    let multi = true;
                    self.hud.render(
                        &mut ui,
                        s,
                        &self.settings,
                        millis,
                        self.show_debug,
                        self.third_person != 0,
                        &debug,
                        tab_down && multi && self.screens.is_empty(),
                    );
                }
            }
            // Sélecteur de mode de jeu F3+F4 (`GameModeSwitcherScreen`) : appliqué au relâchement de F3.
            if let Some(sel) = self.gm_switcher {
                let (w, h) = (ui.w(), ui.h());
                let modes = [
                    (GameMode::Creative, "Créatif"),
                    (GameMode::Survival, "Survie"),
                    (GameMode::Adventure, "Aventure"),
                    (GameMode::Spectator, "Spectateur"),
                ];
                let (bw, bh) = (60, 24);
                let x0 = w / 2 - (bw * 4 + 15) / 2;
                let y0 = h / 2 - 31;
                ui.fill(x0 - 6, y0 - 22, x0 + bw * 4 + 15 + 6, y0 + bh + 22, 0xA000_0000);
                let label = modes.iter().find(|m| m.0 == sel).map(|m| m.1).unwrap_or("");
                ui.centered(label, w / 2, y0 - 14, 0xFFFFFF);
                for (k, (m, name)) in modes.iter().enumerate() {
                    let x = x0 + k as i32 * (bw + 5);
                    let on = *m == sel;
                    ui.fill(x, y0, x + bw, y0 + bh, if on { 0xFFFF_FFFF } else { 0xFF40_4040 });
                    ui.fill(x + 1, y0 + 1, x + bw - 1, y0 + bh - 1, 0xFF20_2020);
                    ui.centered(name, x + bw / 2, y0 + 8, if on { 0xFFFF55 } else { 0xA0A0A0 });
                }
                ui.centered("§7[ F4 ] Suivant", w / 2, y0 + bh + 8, 0xFFFFFF);
            }
        }
        if !self.screens.is_empty() {
            let shift = self.shift_down();
            let gui = &mut self.gui;
            let assets = self.assets.clone();
            let lan_available = self.integrated.is_some() && Integrated::lan_supported();
            let mut cx = Cx {
                settings: &mut self.settings,
                keys: &mut self.keys,
                paths: &self.paths,
                assets: &self.assets,
                session: self.session.as_mut(),
                audio: &mut self.audio,
                layout: &self.layout,
                window_px: (pw, ph),
                fullscreen: self.fullscreen,
                lan_available,
                lan_port: self.lan_port,
                ticks: self.ticks,
                shift,
                panorama: self.panorama.world.is_some() && self.panorama.target.is_some(),
            };
            let mut ui = Ui { d: &mut gui.list, assets: &assets, mouse, ticks: self.ticks, partial, millis };
            if let Some(top) = self.screens.last_mut() {
                top.render(&mut ui, &mut cx);
            }
        }
        self.gui.render(&self.gfx, &mut encoder, &target);
        self.gfx.queue.submit(Some(encoder.finish()));
        let mut shot = self.screenshot.take();
        if shot.is_none() {
            if let Some(p) = &args.screenshot {
                if self.frame == args.screenshot_frame {
                    shot = Some(p.clone());
                }
            }
        }
        if let Some(path) = shot {
            let ok = save_screenshot(&self.gfx, &surface.texture, &path);
            if let (Some(s), true) = (self.session.as_mut(), ok) {
                if path.starts_with(self.paths.screenshots()) {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    s.add_chat(format!("Capture d'écran enregistrée sous §n{name}"));
                }
            }
        }
        surface.present();
        // Limite d'images par seconde (menus : 60 comme vanilla).
        let limit = if self.session.is_none() && self.test_world.is_none() { 60 } else { self.settings.max_fps };
        if !self.settings.vsync && limit < 260 {
            let target = Duration::from_secs_f64(1.0 / limit.max(10) as f64);
            let spent = now.elapsed();
            if spent < target {
                std::thread::sleep(target - spent);
            }
        }
        Ok(())
    }

    fn shutdown(&mut self) {
        if let Some(mut s) = self.session.take() {
            s.disconnect();
        }
        if let Some(srv) = self.integrated.take() {
            srv.shutdown();
        }
        self.settings.fullscreen = self.fullscreen;
        self.settings.save(&self.paths.options());
    }
}

/// Nom de capture vanilla : `AAAA-MM-JJ_HH.MM.SS.png` (UTC).
pub fn screenshot_name() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let d = screens::worlds::format_date(ms); // jj/mm/aaaa hh:mm
    let secs = (ms / 1000) % 60;
    let (date, time) = d.split_once(' ').unwrap_or(("", ""));
    let p: Vec<&str> = date.split('/').collect();
    if p.len() == 3 {
        format!("{}-{}-{}_{}.{:02}", p[2], p[1], p[0], time.replace(':', "."), secs)
    } else {
        format!("capture-{ms}")
    }
}

pub fn save_screenshot(gfx: &Gfx, tex: &wgpu::Texture, path: &std::path::Path) -> bool {
    if !gfx.can_copy_surface {
        log::warn!("capture impossible : la surface n'autorise pas COPY_SRC");
        return false;
    }
    match gfx.read_texture(tex) {
        Some(img) => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match img.save(path) {
                Ok(()) => {
                    log::info!("capture enregistrée : {}", path.display());
                    true
                }
                Err(e) => {
                    log::warn!("capture : {e}");
                    false
                }
            }
        }
        None => {
            log::warn!("capture : lecture GPU échouée");
            false
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.client.is_none() {
            if let Err(e) = self.init(event_loop) {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(c) = self.client.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => {
                c.shutdown();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                c.gfx.resize(size.width, size.height);
                c.reinit_top();
            }
            WindowEvent::Focused(f) => {
                c.focused = f;
                if !f {
                    c.keys_down.clear();
                    c.mouse_down = [false; 8];
                    // Pause automatique à la perte du focus (pauseOnLostFocus) — sauf tests scriptés.
                    if c.pause_on_lost_focus && c.in_game_no_screen() && c.script.is_none() {
                        c.open_screen(Box::new(screens::ingame::PauseScreen::new()));
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => c.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if let winit::keyboard::Key::Character(ch) = &event.logical_key {
                        c.layout.insert(code, ch.to_string());
                    }
                    let text = event.text.as_ref().map(|t| t.to_string());
                    c.key_event(code, event.state == ElementState::Pressed, event.repeat, text.as_deref());
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(b) = mouse_index(button) {
                    c.script_mouse = (0, 0);
                    c.mouse_event(b, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 20.0,
                };
                c.scroll_event(d);
            }
            WindowEvent::CursorMoved { position, .. } => {
                c.cursor_px = (position.x, position.y);
                c.script_mouse = (0, 0);
                if !c.screens.is_empty() {
                    let (mx, my) = c.mouse_gui();
                    let a = c.with_cx(|st, cx| st.last_mut().map(|s| s.mouse_move(cx, mx, my)).unwrap_or(Action::None));
                    c.apply(a);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = c.frame(&self.args) {
                    log::error!("frame : {e}");
                }
                if c.quit || (self.args.exit_frame > 0 && c.frame >= self.args.exit_frame) {
                    c.shutdown();
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        let Some(c) = self.client.as_mut() else { return };
        if let DeviceEvent::MouseMotion { delta } = event {
            if c.grabbed && c.screens.is_empty() {
                let (dy, dp) = look_delta(delta.0, delta.1, c.settings.mouse_sensitivity as f64, c.settings.invert_mouse);
                if let Some(s) = c.session.as_mut() {
                    s.player.yaw += dy;
                    s.player.pitch = (s.player.pitch + dp).clamp(-90.0, 90.0);
                }
            }
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(c) = &self.client {
            c.window.request_redraw();
        }
    }
}
