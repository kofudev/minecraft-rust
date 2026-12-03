//! Interface du launcher (egui) : pages Jouer, Compte, Serveurs, Skin, Options et Journal.
use crate::config::{self, Config, ServerEntry};
use crate::game::{self, GameEvent, LaunchSpec, LogLine, Reach, Running};
use crate::theme::{self, hex, ACCENT, ACCENT_HI, BORDER, CARD, ERR, FAINT, FIELD, MUTED, OK, SIDEBAR, TEXT, WARN};
use crate::update::{self, InstallKind, Release};
use crate::{logo, skin, Cli};
use eframe::egui::{
    self, pos2, Align, Align2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const MAX_LOG_LINES: usize = 5000;

pub fn run(cli: Cli) -> Result<(), String> {
    let icon = logo::cube();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Ferrocube Launcher")
        .with_app_id("ferrocube-launcher")
        .with_inner_size([1120.0, 720.0])
        .with_min_inner_size([960.0, 640.0])
        .with_icon(egui::IconData { rgba: icon.rgba, width: icon.w, height: icon.h });
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native(
        "Ferrocube Launcher",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx)?;
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(Launcher::new(&cc.egui_ctx, cli)))
        }),
    )
    .map_err(|e| format!("ouverture de la fenêtre impossible : {e}"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Play,
    Account,
    Servers,
    Skin,
    Options,
    Log,
}

impl Page {
    fn parse(s: &str) -> Page {
        match s {
            "compte" | "account" => Page::Account,
            "serveurs" | "servers" => Page::Servers,
            "skin" => Page::Skin,
            "options" => Page::Options,
            "journal" | "log" => Page::Log,
            _ => Page::Play,
        }
    }
}

/// Message d'état affiché sous une action (succès ou erreur).
struct Msg {
    text: String,
    ok: bool,
}

impl Msg {
    fn ok(t: impl Into<String>) -> Option<Msg> {
        Some(Msg { text: t.into(), ok: true })
    }
    fn err(t: impl Into<String>) -> Option<Msg> {
        Some(Msg { text: t.into(), ok: false })
    }
}

#[derive(Default)]
struct ServerForm {
    name: String,
    address: String,
    /// Entrée d'origine quand on modifie un serveur existant.
    editing: Option<ServerEntry>,
}

enum SrvAction {
    Join(usize),
    Edit(usize),
    Delete(usize),
    Save,
    Cancel,
    Refresh,
}

/// Onglet de la page Compte.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum AccountTab {
    #[default]
    Create,
    Login,
    Change,
}

#[derive(Default)]
struct AccountForm {
    tab: AccountTab,
    password: String,
    confirm: String,
    new_password: String,
    remember: bool,
    /// Demande envoyée, réponse attendue.
    busy: bool,
    msg: Option<Msg>,
}

/// État des mises à jour du launcher.
#[derive(Clone, Debug, PartialEq)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    /// Version plus récente publiée (ZIP portable : lien vers la page de téléchargement).
    Available(Release),
    Downloading {
        rel: Release,
        got: u64,
        total: u64,
    },
    /// Installateur téléchargé et vérifié, prêt à lancer.
    Ready {
        rel: Release,
        path: PathBuf,
    },
    Failed(String),
}

enum UpdateMsg {
    Checked(Result<Option<Release>, String>),
    Progress(u64, u64),
    Downloaded(Result<PathBuf, String>),
}

/// Réponse d'une demande de compte : (pseudo, adresse, mot de passe désormais valable, réponse).
type AccountResult = (String, String, String, Result<voxel_net::account::AccountReply, String>);

struct Textures {
    cube: TextureHandle,
    logo: TextureHandle,
    front: TextureHandle,
    head: TextureHandle,
    raw: TextureHandle,
    /// Fond de l'accueil : capture originale du jeu (textures générées, aucune ressource Mojang).
    background: TextureHandle,
}

struct Launcher {
    cli_game_dir: Option<PathBuf>,
    cfg_path: PathBuf,
    cfg: Config,
    page: Page,
    name_edit: String,
    exe: Option<PathBuf>,
    servers: Vec<ServerEntry>,
    reach: Vec<Reach>,
    reach_gen: u64,
    reach_tx: Sender<(u64, usize, Reach)>,
    reach_rx: Receiver<(u64, usize, Reach)>,
    home_server: usize,
    form: ServerForm,
    confirm_delete: Option<usize>,
    srv_msg: Option<Msg>,
    skin_custom: bool,
    skin_msg: Option<Msg>,
    tex: Textures,
    running: Option<Running>,
    log: VecDeque<LogLine>,
    log_tx: Sender<GameEvent>,
    log_rx: Receiver<GameEvent>,
    last_exit: Option<Msg>,
    launch_error: Option<String>,
    options_msg: Option<Msg>,
    minimized: bool,
    close_dialog: bool,
    allow_close: bool,
    started: Instant,
    /// Survol du bouton « Jouer » à l'image précédente (animation du halo).
    play_hovered: bool,
    frames: u64,
    screenshot: Option<PathBuf>,
    screenshot_delay: f32,
    shot_requested: bool,
    autolaunch: Option<String>,
    account_test: Option<String>,
    account: AccountForm,
    /// Mots de passe validés pendant cette session (clé `pseudo@adresse`), non enregistrés.
    session_passwords: std::collections::BTreeMap<String, String>,
    account_tx: Sender<AccountResult>,
    account_rx: Receiver<AccountResult>,
    update: UpdateState,
    update_kind: InstallKind,
    update_api: Option<String>,
    update_tx: Sender<UpdateMsg>,
    update_rx: Receiver<UpdateMsg>,
}

fn texture(ctx: &egui::Context, name: &str, w: u32, h: u32, rgba: &[u8]) -> TextureHandle {
    ctx.load_texture(name, ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba), TextureOptions::NEAREST)
}

fn image_texture(ctx: &egui::Context, name: &str, img: &image::RgbaImage) -> TextureHandle {
    texture(ctx, name, img.width(), img.height(), img.as_raw())
}

/// Image d'accueil embarquée (PNG), filtrée en linéaire car agrandie à la taille de la fenêtre.
fn background_texture(ctx: &egui::Context) -> TextureHandle {
    let img = image::load_from_memory_with_format(include_bytes!("../assets/fond-accueil.png"), image::ImageFormat::Png)
        .map(|i| i.to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::from_pixel(1, 1, image::Rgba([0x11, 0x13, 0x18, 0xFF])));
    let ci = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    ctx.load_texture("fond-accueil", ci, TextureOptions::LINEAR)
}

/// Courbe d'animation : départ rapide, arrivée douce.
fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Dégradé horizontal (couleur de gauche vers couleur de droite) sur un rectangle.
fn horizontal_gradient(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(egui::Shape::mesh(mesh));
}

/// Dégradé vertical (couleur du haut vers couleur du bas) sur un rectangle.
fn vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(egui::Shape::mesh(mesh));
}

impl Launcher {
    fn new(ctx: &egui::Context, cli: Cli) -> Launcher {
        let cfg_path = config::default_game_dir().join("launcher.json");
        let mut cfg = Config::load(&cfg_path);
        let game_dir = cli.game_dir.clone().unwrap_or_else(|| cfg.game_dir());
        if cfg.username.is_empty() {
            cfg.username = config::username_from_options(&game_dir).unwrap_or_default();
        }
        let cube = logo::cube();
        let full = logo::full();
        let def = skin::default_skin();
        let (reach_tx, reach_rx) = channel();
        let (log_tx, log_rx) = channel();
        let (account_tx, account_rx) = channel();
        let (update_tx, update_rx) = channel();
        let mut l = Launcher {
            cli_game_dir: cli.game_dir,
            cfg_path,
            name_edit: cfg.username.clone(),
            exe: game::detect(cfg.game_exe.as_deref()),
            cfg,
            page: cli.page.as_deref().map(Page::parse).unwrap_or(Page::Play),
            servers: Vec::new(),
            reach: Vec::new(),
            reach_gen: 0,
            reach_tx,
            reach_rx,
            home_server: 0,
            form: ServerForm::default(),
            confirm_delete: None,
            srv_msg: None,
            skin_custom: false,
            skin_msg: None,
            tex: Textures {
                cube: texture(ctx, "cube", cube.w, cube.h, &cube.rgba),
                logo: texture(ctx, "logo", full.w, full.h, &full.rgba),
                front: image_texture(ctx, "skin-front", &skin::front_view(&def)),
                head: image_texture(ctx, "skin-head", &skin::head(&def)),
                raw: image_texture(ctx, "skin-raw", &def),
                background: background_texture(ctx),
            },
            running: None,
            log: VecDeque::new(),
            log_tx,
            log_rx,
            last_exit: None,
            launch_error: None,
            options_msg: None,
            minimized: false,
            close_dialog: false,
            allow_close: false,
            started: Instant::now(),
            play_hovered: false,
            frames: 0,
            screenshot: cli.screenshot,
            screenshot_delay: cli.screenshot_delay,
            shot_requested: false,
            autolaunch: cli.autolaunch,
            account_test: cli.account_test,
            account: AccountForm::default(),
            session_passwords: Default::default(),
            account_tx,
            account_rx,
            update: UpdateState::Idle,
            update_kind: update::install_kind(),
            update_api: cli.update_api,
            update_tx,
            update_rx,
        };
        l.reload_servers(ctx);
        if let Some(last) = &l.cfg.last_server {
            l.home_server = l.servers.iter().position(|s| &s.address == last).unwrap_or(0);
        }
        l.reload_skin(ctx);
        // Vérification au démarrage : version publiée seulement (pas en développement ni pendant les captures),
        // sauf test explicite avec --update-api.
        let auto = !l.cfg.skip_update_check && l.update_kind != InstallKind::Dev && l.screenshot.is_none();
        if auto || l.update_api.is_some() {
            l.check_updates(ctx);
        }
        l
    }

    fn check_updates(&mut self, ctx: &egui::Context) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. }) {
            return;
        }
        self.update = UpdateState::Checking;
        let (tx, ctx, api) = (self.update_tx.clone(), ctx.clone(), self.update_api.clone());
        std::thread::spawn(move || {
            let _ = tx.send(UpdateMsg::Checked(update::check(api.as_deref())));
            ctx.request_repaint();
        });
    }

    fn download_update(&mut self, ctx: &egui::Context, rel: Release) {
        self.update = UpdateState::Downloading { rel: rel.clone(), got: 0, total: 0 };
        let (tx, ctx) = (self.update_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let c2 = ctx.clone();
            let r = update::download(&rel, &update::download_dir(), move |got, total| {
                let _ = progress_tx.send(UpdateMsg::Progress(got, total));
                c2.request_repaint();
            });
            let _ = tx.send(UpdateMsg::Downloaded(r));
            ctx.request_repaint();
        });
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.update_rx.try_recv() {
            match msg {
                UpdateMsg::Checked(Ok(None)) => {
                    self.update = UpdateState::UpToDate;
                    if self.update_api.is_some() {
                        println!("mise à jour : aucune version plus récente");
                    }
                }
                UpdateMsg::Checked(Ok(Some(rel))) => {
                    if self.update_api.is_some() {
                        println!("mise à jour : version {} disponible", rel.version);
                    }
                    // Installé (ou test) : téléchargement automatique en arrière-plan ; l'installation attend un clic.
                    if self.update_kind == InstallKind::Installed || self.update_api.is_some() {
                        self.download_update(ctx, rel);
                    } else {
                        self.update = UpdateState::Available(rel);
                    }
                }
                UpdateMsg::Checked(Err(e)) => {
                    if self.update_api.is_some() {
                        println!("mise à jour : échec de la vérification : {e}");
                    }
                    self.update = UpdateState::Failed(format!("Vérification impossible : {e}"));
                }
                UpdateMsg::Progress(got, total) => {
                    if let UpdateState::Downloading { got: g, total: t, .. } = &mut self.update {
                        (*g, *t) = (got, total);
                    }
                }
                UpdateMsg::Downloaded(r) => {
                    let rel = match &self.update {
                        UpdateState::Downloading { rel, .. } => rel.clone(),
                        _ => continue,
                    };
                    match r {
                        Ok(path) => {
                            if self.update_api.is_some() {
                                println!("mise à jour : installateur {} téléchargé, empreinte SHA-256 vérifiée", path.display());
                            }
                            self.update = UpdateState::Ready { rel, path };
                        }
                        Err(e) => {
                            if self.update_api.is_some() {
                                println!("mise à jour : échec du téléchargement : {e}");
                            }
                            self.update = UpdateState::Failed(format!("Mise à jour {} : {e}", rel.version));
                        }
                    }
                }
            }
        }
    }

    /// Lance l'installateur vérifié puis ferme le launcher (l'installateur le relance).
    fn install_update(&mut self, ctx: &egui::Context) {
        let UpdateState::Ready { path, .. } = &self.update else { return };
        if self.running.is_some() {
            return;
        }
        match update::run_installer(path) {
            Ok(()) => {
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Err(e) => self.update = UpdateState::Failed(e),
        }
    }

    /// Carte de mise à jour flottante en bas à droite (visible sur toutes les pages).
    fn update_toast(&mut self, ctx: &egui::Context) {
        let (title, body, action): (&str, String, Option<&str>) = match &self.update {
            UpdateState::Available(rel) => (
                "Nouvelle version",
                format!("Ferrocube {} est sortie (vous avez {}).", rel.version, env!("CARGO_PKG_VERSION")),
                Some("Télécharger"),
            ),
            UpdateState::Downloading { rel, got, total } => {
                let pct = if *total > 0 { format!(" : {} %", got * 100 / total) } else { "…".to_string() };
                ("Mise à jour", format!("Téléchargement de Ferrocube {}{pct}", rel.version), None)
            }
            UpdateState::Ready { rel, .. } => (
                "Mise à jour prête",
                format!("Ferrocube {} est téléchargée et vérifiée. Le launcher se fermera puis se rouvrira.", rel.version),
                Some("Installer"),
            ),
            _ => return,
        };
        let progress = match &self.update {
            UpdateState::Downloading { got, total, .. } if *total > 0 => Some(*got as f32 / *total as f32),
            UpdateState::Downloading { .. } => Some(0.0),
            _ => None,
        };
        let blocked = self.running.is_some() && action == Some("Installer");
        let mut clicked = false;
        egui::Area::new(egui::Id::new("maj-toast"))
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -22.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(hex(0x16191F))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xE0, 0x7A, 0x38, 120)))
                    .corner_radius(10)
                    .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(140) })
                    .inner_margin(Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.horizontal(|ui| {
                            dot(ui, ACCENT_HI);
                            ui.label(RichText::new(title).font(theme::heading(15.0)).color(TEXT));
                        });
                        ui.label(RichText::new(body).size(13.0).color(MUTED));
                        if let Some(p) = progress {
                            ui.add_space(4.0);
                            ui.add(egui::ProgressBar::new(p).desired_height(6.0).fill(ACCENT));
                        }
                        if let Some(action) = action {
                            ui.add_space(6.0);
                            let b = egui::Button::new(RichText::new(action).font(theme::heading(14.0)).color(Color32::WHITE))
                                .fill(if blocked { hex(0x3A3F47) } else { ACCENT })
                                .stroke(Stroke::NONE)
                                .corner_radius(6)
                                .min_size(Vec2::new(ui.available_width(), 32.0));
                            let r = ui.add_enabled(!blocked, b).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if blocked {
                                ui.label(RichText::new("Quittez la partie pour installer.").size(12.0).color(WARN));
                            }
                            clicked = r.clicked();
                        }
                    });
            });
        if clicked {
            match self.update.clone() {
                UpdateState::Available(rel) => {
                    if let Err(e) = update::open_url(&rel.page) {
                        self.update = UpdateState::Failed(format!("Ouverture de la page impossible : {e}"));
                    }
                }
                UpdateState::Ready { .. } => self.install_update(ctx),
                _ => {}
            }
        }
    }

    fn game_dir(&self) -> PathBuf {
        self.cli_game_dir.clone().unwrap_or_else(|| self.cfg.game_dir())
    }

    fn servers_path(&self) -> PathBuf {
        self.game_dir().join("servers.json")
    }

    fn save_cfg(&mut self) {
        if let Err(e) = self.cfg.save(&self.cfg_path) {
            self.options_msg = Msg::err(format!("Enregistrement de {} impossible : {e}", self.cfg_path.display()));
        }
    }

    // ----- Données -----

    fn reload_servers(&mut self, ctx: &egui::Context) {
        self.servers = config::load_servers(&self.servers_path());
        self.home_server = self.home_server.min(self.servers.len().saturating_sub(1));
        self.confirm_delete = None;
        self.refresh_reach(ctx);
    }

    fn refresh_reach(&mut self, ctx: &egui::Context) {
        self.reach_gen += 1;
        self.reach = vec![Reach::Pending; self.servers.len()];
        for (i, s) in self.servers.iter().enumerate() {
            let (tx, addr, gen, ctx) = (self.reach_tx.clone(), s.address.clone(), self.reach_gen, ctx.clone());
            std::thread::spawn(move || {
                let r = game::probe(&addr);
                let _ = tx.send((gen, i, r));
                ctx.request_repaint();
            });
        }
    }

    fn reload_skin(&mut self, ctx: &egui::Context) {
        let path = self.game_dir().join("skin.png");
        let (img, custom) = match std::fs::read(&path) {
            Ok(bytes) => match config::validate_skin(&bytes) {
                Ok(img) => (img, true),
                Err(e) => {
                    self.skin_msg = Msg::err(format!("skin.png est refusée par le jeu : {e} La skin par défaut est utilisée."));
                    (skin::default_skin(), false)
                }
            },
            Err(_) => (skin::default_skin(), false),
        };
        self.skin_custom = custom;
        self.tex.front = image_texture(ctx, "skin-front", &skin::front_view(&img));
        self.tex.head = image_texture(ctx, "skin-head", &skin::head(&img));
        self.tex.raw = image_texture(ctx, "skin-raw", &img);
    }

    fn set_game_dir(&mut self, ctx: &egui::Context, dir: Option<PathBuf>) {
        self.cfg.game_dir = dir;
        self.save_cfg();
        self.skin_msg = None;
        self.reload_servers(ctx);
        self.reload_skin(ctx);
    }

    fn username_ok(&self) -> bool {
        config::validate_username(&self.cfg.username).is_ok() && self.cfg.username == self.name_edit
    }

    /// Raison pour laquelle on ne peut pas lancer de partie, s'il y en a une.
    fn blocker(&self) -> Option<&'static str> {
        if self.running.is_some() {
            Some("Une partie est déjà en cours.")
        } else if self.exe.is_none() {
            Some("Le jeu est introuvable : indiquez-le dans Options.")
        } else if !self.username_ok() {
            Some("Choisissez d'abord un pseudo valide.")
        } else {
            None
        }
    }

    fn push_log(&mut self, text: String, stderr: bool) {
        if self.log.len() >= MAX_LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(LogLine { text, stderr });
    }

    fn launch(&mut self, ctx: &egui::Context, connect: Option<String>) {
        if let Some(why) = self.blocker() {
            self.launch_error = Some(why.to_string());
            return;
        }
        let Some(exe) = self.exe.clone() else { return };
        let password = connect.as_deref().and_then(|a| self.password_for(a));
        let spec = LaunchSpec {
            exe,
            game_dir: self.game_dir(),
            username: self.cfg.username.clone(),
            connect: connect.clone(),
            extra: game::split_args(&self.cfg.extra_args),
            password,
        };
        let label = match &connect {
            Some(a) => format!("Multijoueur ({a})"),
            None => "Solo".to_string(),
        };
        self.log.clear();
        self.push_log(format!("» Lancement : {}", spec.display()), false);
        let notify_ctx = ctx.clone();
        match game::launch(&spec, label, self.log_tx.clone(), move || notify_ctx.request_repaint()) {
            Ok(r) => {
                self.push_log(format!("» Processus {} démarré", r.child.id()), false);
                self.running = Some(r);
                self.launch_error = None;
                self.last_exit = None;
                if let Some(a) = connect {
                    self.cfg.last_server = Some(a);
                    self.save_cfg();
                }
                if self.cfg.minimize_on_launch && self.screenshot.is_none() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                    self.minimized = true;
                }
            }
            Err(e) => {
                let msg = format!("Impossible de lancer {} : {e}", spec.exe.display());
                self.push_log(format!("» {msg}"), true);
                self.launch_error = Some(msg);
            }
        }
    }

    /// Mot de passe connu pour le pseudo actuel sur `address` (session, puis retenu).
    fn password_for(&self, address: &str) -> Option<String> {
        let key = config::password_key(&self.cfg.username, address);
        self.session_passwords.get(&key).or_else(|| self.cfg.saved_passwords.get(&key)).cloned()
    }

    /// Envoie la demande de compte dans un fil (Argon2 et la pause après un refus prennent ~1 s).
    fn send_account_request(&mut self, ctx: &egui::Context, address: String) {
        use voxel_net::account::{AccountAction, AccountRequest};
        let f = &self.account;
        let (action, valid_after) = match f.tab {
            AccountTab::Create => (AccountAction::Register, f.password.clone()),
            AccountTab::Login => (AccountAction::Check, f.password.clone()),
            AccountTab::Change => (AccountAction::ChangePassword, f.new_password.clone()),
        };
        let req = AccountRequest {
            action,
            username: self.cfg.username.clone(),
            password: f.password.clone(),
            new_password: if f.tab == AccountTab::Change { f.new_password.clone() } else { String::new() },
        };
        self.account.busy = true;
        self.account.msg = None;
        let (tx, ctx, user) = (self.account_tx.clone(), ctx.clone(), self.cfg.username.clone());
        std::thread::spawn(move || {
            let r = config::split_host_port(&address).ok_or_else(|| "adresse invalide".to_string()).and_then(|(h, p)| {
                voxel_net::account::request((h.as_str(), p), &req, Duration::from_secs(10)).map_err(|e| account_io_error(&e))
            });
            let _ = tx.send((user, address, valid_after, r));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_updates(ctx);
        while let Ok(GameEvent::Line(l)) = self.log_rx.try_recv() {
            self.push_log(l.text, l.stderr);
        }
        while let Ok((user, address, password, r)) = self.account_rx.try_recv() {
            self.account.busy = false;
            match r {
                Ok(rep) if rep.ok => {
                    let key = config::password_key(&user, &address);
                    self.session_passwords.insert(key.clone(), password.clone());
                    if self.account.remember {
                        self.cfg.saved_passwords.insert(key, password);
                    } else {
                        self.cfg.saved_passwords.remove(&key);
                    }
                    self.save_cfg();
                    self.account.password.clear();
                    self.account.confirm.clear();
                    self.account.new_password.clear();
                    self.account.msg = Msg::ok(format!("{} : « Rejoindre » vous connectera directement.", rep.message));
                }
                Ok(rep) => self.account.msg = Msg::err(rep.message),
                Err(e) => self.account.msg = Msg::err(e),
            }
        }
        while let Ok((gen, i, r)) = self.reach_rx.try_recv() {
            if gen == self.reach_gen {
                if let Some(slot) = self.reach.get_mut(i) {
                    *slot = r;
                }
            }
        }
        let mut ended = None;
        let mut wait_err = None;
        if let Some(r) = &mut self.running {
            match r.child.try_wait() {
                Ok(Some(status)) => ended = Some((status.success(), status.code(), r.started.elapsed())),
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(500)),
                Err(e) => {
                    wait_err = Some(format!("Suivi du processus impossible : {e}"));
                    ended = Some((false, None, r.started.elapsed()));
                }
            }
        }
        if wait_err.is_some() {
            self.launch_error = wait_err;
        }
        if let Some((ok, code, dur)) = ended {
            // Laisse les fils de lecture vider la fin de la sortie.
            std::thread::sleep(Duration::from_millis(50));
            while let Ok(GameEvent::Line(l)) = self.log_rx.try_recv() {
                self.push_log(l.text, l.stderr);
            }
            let code = code.map(|c| c.to_string()).unwrap_or_else(|| "inconnu".into());
            let text = if ok {
                format!("Partie terminée normalement après {} (code {code}).", fmt_dur(dur))
            } else {
                format!("Le jeu s'est arrêté avec le code {code} après {} : consultez le journal.", fmt_dur(dur))
            };
            self.push_log(format!("» {text}"), !ok);
            self.last_exit = Some(Msg { text, ok });
            self.running = None;
            // Le jeu a peut-être modifié la liste de serveurs ou la skin.
            self.reload_servers(ctx);
            self.reload_skin(ctx);
            if self.minimized {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                self.minimized = false;
            }
        }
    }

    fn kill(&mut self) {
        if let Some(r) = &mut self.running {
            match r.child.kill() {
                Ok(()) => self.push_log("» Arrêt forcé demandé".into(), true),
                Err(e) => self.launch_error = Some(format!("Arrêt impossible : {e}")),
            }
        }
    }

    /// Modes de test : lancement automatique et capture de la fenêtre.
    fn automation(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        if self.frames == 3 {
            if let Some(what) = self.account_test.take() {
                let env = |k: &str| std::env::var(k).unwrap_or_default();
                let f = &mut self.account;
                f.tab = match what.as_str() {
                    "login" => AccountTab::Login,
                    "change" => AccountTab::Change,
                    _ => AccountTab::Create,
                };
                f.password = env("FERROCUBE_TEST_PASSWORD");
                f.new_password = env("FERROCUBE_TEST_NEW_PASSWORD");
                f.confirm = if f.tab == AccountTab::Change { f.new_password.clone() } else { f.password.clone() };
                self.page = Page::Account;
                if let Some(s) = self.servers.get(self.home_server) {
                    let a = s.address.clone();
                    self.send_account_request(ctx, a);
                }
            }
        }
        // Lancement automatique : après la réponse du test de compte, s'il y en a un.
        if self.frames >= 3 && !self.account.busy && self.autolaunch.is_some() {
            if let Some(m) = &self.account.msg {
                println!("compte : {}", m.text);
            }
            if let Some(what) = self.autolaunch.take() {
                if what == "solo" {
                    self.launch(ctx, None);
                } else if let Some(s) = what.parse::<usize>().ok().and_then(|n| self.servers.get(n.wrapping_sub(1))) {
                    let a = s.address.clone();
                    self.launch(ctx, Some(a));
                } else {
                    self.launch_error = Some(format!("--autolaunch {what} : serveur inconnu"));
                }
            }
        }
        let Some(path) = self.screenshot.clone() else { return };
        ctx.request_repaint();
        if !self.shot_requested && self.started.elapsed().as_secs_f32() >= self.screenshot_delay {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
            self.shot_requested = true;
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            match image::save_buffer(&path, img.as_raw(), w as u32, h as u32, image::ExtendedColorType::Rgba8) {
                Ok(()) => println!("capture écrite : {} ({w}x{h})", path.display()),
                Err(e) => eprintln!("capture impossible : {e}"),
            }
            if self.running.is_some() {
                self.kill();
            }
            self.allow_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn close_guard(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.running.is_some() && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.close_dialog = true;
        }
        if !self.close_dialog {
            return;
        }
        let modal = egui::Modal::new(egui::Id::new("close-guard"))
            .frame(Frame::new().fill(CARD).stroke(Stroke::new(1.0_f32, BORDER)).corner_radius(10).inner_margin(Margin::same(22)));
        modal.show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("Une partie est en cours").font(theme::heading(19.0)));
            ui.label(RichText::new("Le journal du jeu passe par le launcher : le fermer maintenant arrêterait aussi la partie. Réduisez plutôt la fenêtre pour continuer à jouer.").color(MUTED));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(danger_button("Arrêter le jeu et quitter")).clicked() {
                    self.kill();
                    self.allow_close = true;
                    self.close_dialog = false;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if ui.button("Réduire").clicked() {
                    self.close_dialog = false;
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                if ui.button("Annuler").clicked() {
                    self.close_dialog = false;
                }
            });
        });
    }

    // ----- Interface -----

    /// Barre latérale : marque, navigation à icônes pixel, carte du joueur en bas.
    fn sidebar(&mut self, ui: &mut Ui) {
        let running = self.running.is_some();
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            let k = pixel_scale(ui, 0.625);
            ui.add(egui::Image::new((self.tex.cube.id(), Vec2::splat(64.0 * k))));
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(4.0);
                ui.label(RichText::new("FERROCUBE").font(theme::heading(18.0)).color(TEXT));
                ui.label(RichText::new(format!("Launcher {}", env!("CARGO_PKG_VERSION"))).size(12.5).color(FAINT));
            });
        });
        ui.add_space(28.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        for (label, page, icon, badge) in [
            ("Jouer", Page::Play, icons::PLAY, None),
            ("Compte", Page::Account, icons::KEY, None),
            ("Serveurs", Page::Servers, icons::SERVERS, None),
            ("Skin", Page::Skin, icons::PLAYER, None),
            ("Options", Page::Options, icons::GEAR, self.exe.is_none().then_some(ERR)),
            ("Journal", Page::Log, icons::TERMINAL, running.then_some(OK)),
        ] {
            if nav_item(ui, label, icon, self.page == page, badge).clicked() && self.page != page {
                self.page = page;
                if page == Page::Servers {
                    self.reload_servers(ui.ctx());
                }
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(16.0);
            // Carte du joueur : tête, pseudo, état ; clic = page Skin.
            let (name, name_color) =
                if self.username_ok() { (self.cfg.username.clone(), TEXT) } else { ("Pseudo à choisir".to_string(), WARN) };
            let (c, status) = if running {
                (OK, "En jeu")
            } else if self.exe.is_none() {
                (ERR, "Jeu introuvable")
            } else {
                (OK, "Prêt à jouer")
            };
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::click());
            let hot = ui.ctx().animate_bool_with_time(resp.id.with("survol"), resp.hovered(), 0.12);
            let p = ui.painter();
            p.rect(
                rect,
                CornerRadius::same(10),
                lerp_color(hex(0x14171C), hex(0x1C2027), hot),
                Stroke::new(1.0_f32, BORDER),
                egui::StrokeKind::Inside,
            );
            let head = Rect::from_min_size(rect.min + Vec2::new(10.0, 11.0), Vec2::splat(36.0));
            p.image(self.tex.head.id(), head, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            let x = head.right() + 11.0;
            let w = rect.right() - x - 8.0;
            p.galley(
                pos2(x, rect.top() + 10.0),
                ui.fonts(|f| f.layout_job(one_line(&name, theme::heading(15.0), name_color, w))),
                name_color,
            );
            p.circle_filled(pos2(x + 4.0, rect.bottom() - 16.0), 3.5, c);
            p.text(pos2(x + 13.0, rect.bottom() - 16.0), Align2::LEFT_CENTER, status, FontId::new(12.5, FontFamily::Proportional), MUTED);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Changer de skin").clicked() {
                self.page = Page::Skin;
            }
        });
    }

    /// Fond de l'accueil : image qui dérive lentement, voiles, braises.
    fn paint_home_background(&self, painter: &egui::Painter, full: Rect, t: f32, intro: f32) {
        let ts = self.tex.background.size_vec2();
        let k = (full.width() / ts.x).max(full.height() / ts.y);
        let zoom = 1.08 + 0.03 * (t * 0.07).sin();
        let (uw, uh) = (full.width() / (ts.x * k) / zoom, full.height() / (ts.y * k) / zoom);
        let (cx, cy) = (0.5 + (1.0 - uw) / 2.0 * 0.8 * (t * 0.045).sin(), 0.5 + (1.0 - uh) / 2.0 * 0.5 * (t * 0.06).cos());
        painter.image(self.tex.background.id(), full, Rect::from_center_size(pos2(cx, cy), Vec2::new(uw, uh)), Color32::WHITE);
        let ink = |a: u8| Color32::from_rgba_unmultiplied(0x0A, 0x0B, 0x0E, a);
        // Gauche sombre (texte lisible), droite libre pour l'image ; haut et bas assombris.
        horizontal_gradient(painter, Rect::from_min_max(full.min, pos2(full.left() + full.width() * 0.6, full.bottom())), ink(200), ink(0));
        vertical_gradient(painter, Rect::from_min_max(full.min, pos2(full.right(), full.top() + 120.0)), ink(120), ink(0));
        vertical_gradient(painter, Rect::from_min_max(pos2(full.left(), full.bottom() - full.height() * 0.45), full.max), ink(0), ink(235));
        // Braises : peu nombreuses, lentes, positions déterministes.
        for i in 0..26u32 {
            let h = |n: u32| ((i.wrapping_mul(2_654_435_761).wrapping_add(n.wrapping_mul(40_503))) % 10_000) as f32 / 10_000.0;
            let y = 1.0 - (h(2) + t * (0.010 + 0.018 * h(1))).fract();
            let x = 0.35 + 0.65 * h(3) + 0.015 * (t * (0.4 + h(4)) + h(5) * std::f32::consts::TAU).sin();
            let twinkle = 0.55 + 0.45 * (t * (1.2 + 1.6 * h(6)) + h(7) * std::f32::consts::TAU).sin();
            let fade = (y * 4.0).min(1.0) * ((1.0 - y) * 5.0).min(1.0);
            let a = twinkle * fade * intro;
            let pos = pos2(full.left() + x.fract() * full.width(), full.top() + y * full.height());
            let r = 0.9 + 1.4 * h(8);
            painter.circle_filled(pos, r * 3.0, Color32::from_rgba_unmultiplied(0xFF, 0xA8, 0x58, (a * 22.0) as u8));
            painter.circle_filled(pos, r, Color32::from_rgba_unmultiplied(0xFF, 0xDC, 0xB0, (a * 190.0) as u8));
        }
    }

    /// Accueil : image plein cadre, logo et accroche, bandeau du bas (pseudo, état, bouton « Jouer »).
    /// Aucun choix de serveur ici : le multijoueur se fait depuis le jeu ou la page Serveurs.
    fn page_play(&mut self, ui: &mut Ui, t: f32) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let painter = ui.painter_at(full);
        self.paint_home_background(&painter, full, t, ease_out((t / 0.9).min(1.0)));
        let appear = |delay: f32| ease_out(((t - delay) / 0.8).clamp(0.0, 1.0));
        let blocker = self.blocker();
        let left = full.left() + 48.0;

        // Bandeau du bas.
        let dock = Rect::from_min_max(pos2(full.left(), full.bottom() - 96.0), full.max);
        painter.rect_filled(dock, 0, Color32::from_rgba_unmultiplied(0x0A, 0x0B, 0x0E, 225));
        painter.hline(dock.x_range(), dock.top(), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 20)));

        // Logo (pixel art, échelle entière) et accroche au-dessus du bandeau.
        let lk = pixel_scale(ui, if full.height() > 840.0 { 2.0 } else { 1.5 });
        let logo = self.tex.logo.size_vec2() * lk;
        let a_logo = appear(0.0);
        let tag_y = dock.top() - 96.0;
        let logo_pos = pos2(left - 6.0 + (1.0 - a_logo) * -24.0, tag_y - 22.0 - logo.y);
        painter.image(
            self.tex.logo.id(),
            Rect::from_min_size(logo_pos, logo),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::from_white_alpha((a_logo * 255.0) as u8),
        );
        let a_tag = appear(0.15);
        let tag_pos = pos2(left + (1.0 - a_tag) * -18.0, tag_y);
        painter.text(tag_pos, Align2::LEFT_TOP, "Construire, miner, survivre.", theme::heading(26.0), with_alpha(hex(0xF4F0E8), a_tag));
        painter.text(
            tag_pos + Vec2::new(0.0, 36.0),
            Align2::LEFT_TOP,
            "Un monde de blocs natif, écrit en Rust, fidèle à la 1.16.5.",
            FontId::new(16.0, FontFamily::Proportional),
            with_alpha(hex(0xB9B4AB), a_tag),
        );

        let a_row = appear(0.3);
        let shift = (1.0 - a_row) * 14.0;
        // Pseudo : carte avec la tête de la skin et le champ.
        let pill = Rect::from_min_size(pos2(left - 10.0, dock.center().y - 28.0 + shift), Vec2::new(262.0, 56.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(pill), |ui| {
            ui.multiply_opacity(a_row);
            Frame::new()
                .fill(hex(0x15181E))
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(10)
                .inner_margin(Margin { left: 8, right: 12, top: 7, bottom: 7 })
                .show(ui, |ui| {
                    ui.set_width(pill.width() - 22.0);
                    ui.horizontal_centered(|ui| {
                        ui.add(egui::Image::new((self.tex.head.id(), Vec2::splat(40.0))).corner_radius(5));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new("Pseudo").size(12.0).color(FAINT));
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.name_edit)
                                    .char_limit(16)
                                    .hint_text("3 à 16 caractères")
                                    .desired_width(180.0)
                                    .frame(false)
                                    .font(FontId::new(19.0, theme::bold()))
                                    .text_color(TEXT)
                                    .margin(Margin::ZERO),
                            );
                            let trimmed = self.name_edit.trim().to_string();
                            if config::validate_username(&trimmed).is_ok() && (r.changed() || self.cfg.username != trimmed) {
                                if self.cfg.username != trimmed {
                                    self.cfg.username = trimmed.clone();
                                    self.save_cfg();
                                }
                                self.name_edit = trimmed;
                            }
                        });
                    });
                });
        });

        // Bouton Jouer à droite : relief, halo qui respire, plus vif au survol.
        let enabled = blocker.is_none();
        let bsize = Vec2::new(250.0, 60.0);
        let brect = Rect::from_min_size(pos2(full.right() - 44.0 - bsize.x, dock.center().y - bsize.y / 2.0 + shift), bsize);
        let hot = ctx.animate_bool_with_time(ui.id().with("jouer-survol"), self.play_hovered && enabled, 0.18);
        if enabled && a_row > 0.0 {
            let strength = (0.45 + 0.2 * (t * 2.0).sin() + 0.45 * hot) * a_row;
            for n in 1..=12 {
                let grow = n as f32 * 2.0;
                painter.rect_filled(
                    brect.expand(grow).translate(Vec2::new(0.0, 3.0)),
                    CornerRadius::same((8.0 + grow) as u8),
                    Color32::from_rgba_unmultiplied(0xE0, 0x72, 0x30, (strength * 12.0 * (1.0 - n as f32 / 13.0)) as u8),
                );
            }
        }
        let label = if self.running.is_some() { "EN JEU" } else { "JOUER" };
        let resp = ui.allocate_rect(brect, if enabled { Sense::click() } else { Sense::hover() });
        self.play_hovered = resp.hovered();
        let resp = chunky(ui, resp, label, theme::heading(24.0), enabled);
        if resp.clicked() {
            self.launch(&ctx, None);
        }

        // État entre le pseudo et le bouton (tronqué si la fenêtre est étroite).
        let sx = pill.right() + 26.0;
        let room = brect.left() - 24.0 - sx;
        if room > 90.0 {
            let (c, title, detail) = if let Some(r) = &self.running {
                (OK, "Partie en cours".to_string(), format!("{} · depuis {}", r.label, fmt_dur(r.started.elapsed())))
            } else if self.exe.is_none() {
                (ERR, "Jeu introuvable".to_string(), "Indiquez l'exécutable dans Options.".to_string())
            } else if let Some(why) = blocker {
                (WARN, "Pas encore prêt".to_string(), why.to_string())
            } else {
                (OK, "Prêt à jouer".to_string(), "Solo et multijoueur depuis l'écran titre.".to_string())
            };
            let a = a_row;
            let y = dock.center().y + shift;
            painter.circle_filled(pos2(sx + 4.0, y - 10.0), 4.0, with_alpha(c, a));
            let g1 = ctx.fonts(|f| f.layout_job(one_line(&title, theme::heading(15.5), with_alpha(TEXT, a), room - 14.0)));
            painter.galley(pos2(sx + 14.0, y - 21.0), g1, TEXT);
            let g2 =
                ctx.fonts(|f| f.layout_job(one_line(&detail, FontId::new(13.0, FontFamily::Proportional), with_alpha(MUTED, a), room)));
            painter.galley(pos2(sx, y + 3.0), g2, MUTED);
        }

        // Avis en haut à droite : partie en cours, erreurs, pseudo refusé, jeu introuvable.
        let notes = Rect::from_min_max(
            pos2((full.right() - 40.0 - 430.0).max(full.left() + 24.0), full.top() + 26.0),
            pos2(full.right() - 40.0, logo_pos.y - 12.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(notes).layout(Layout::top_down(Align::Min)), |ui| {
            ui.multiply_opacity(a_row);
            if let Err(e) = config::validate_username(self.name_edit.trim()) {
                banner(ui, WARN, |ui| {
                    ui.label(RichText::new(format!("Pseudo : {e}")).color(WARN));
                });
            }
            self.game_status(ui);
        });
    }

    /// Bandeau d'en-tête des pages intérieures : bande de l'image d'accueil fondue dans le fond, titre, sous-titre.
    fn page_header(&self, ui: &mut Ui, title: &str, subtitle: &str, band: f32) {
        let full = ui.max_rect();
        let rect = Rect::from_min_size(full.min, Vec2::new(full.width(), 150.0));
        let p = ui.painter_at(rect);
        let ts = self.tex.background.size_vec2();
        let uh = (rect.height() / rect.width() * ts.x / ts.y).min(1.0);
        let v0 = (band - uh / 2.0).clamp(0.0, 1.0 - uh);
        p.image(self.tex.background.id(), rect, Rect::from_min_max(pos2(0.0, v0), pos2(1.0, v0 + uh)), Color32::from_gray(190));
        let ink = |a: u8| Color32::from_rgba_unmultiplied(0x0A, 0x0B, 0x0E, a);
        horizontal_gradient(&p, Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * 0.7, rect.bottom())), ink(170), ink(30));
        vertical_gradient(&p, Rect::from_min_max(pos2(rect.left(), rect.top() + 40.0), rect.max), Color32::TRANSPARENT, theme::BG);
        p.text(pos2(rect.left() + 40.0, rect.bottom() - 58.0), Align2::LEFT_BOTTOM, title, theme::heading(32.0), Color32::WHITE);
        p.text(
            pos2(rect.left() + 41.0, rect.bottom() - 30.0),
            Align2::LEFT_BOTTOM,
            subtitle,
            FontId::new(15.5, FontFamily::Proportional),
            hex(0xC4C8CE),
        );
        ui.allocate_rect(rect, Sense::hover());
    }

    /// Encadré d'état du jeu (en cours, dernière sortie, erreurs, exécutable).
    fn game_status(&mut self, ui: &mut Ui) {
        if let Some(r) = &self.running {
            let (label, pid, dur) = (r.label.clone(), r.child.id(), r.started.elapsed());
            banner(ui, OK, |ui| {
                ui.horizontal(|ui| {
                    dot(ui, OK);
                    ui.label(RichText::new(format!("En cours : {label} — processus {pid}, depuis {}", fmt_dur(dur))).color(TEXT));
                });
                ui.horizontal(|ui| {
                    if ui.button("Voir le journal").clicked() {
                        self.page = Page::Log;
                    }
                    if ui.add(danger_button("Forcer l'arrêt")).clicked() {
                        self.kill();
                    }
                });
            });
        } else if let Some(m) = &self.last_exit {
            let (ok, text) = (m.ok, m.text.clone());
            banner(ui, if ok { MUTED } else { ERR }, |ui| {
                ui.label(RichText::new(text).color(if ok { MUTED } else { ERR }));
                if !ok && ui.button("Voir le journal").clicked() {
                    self.page = Page::Log;
                }
            });
        }
        if let Some(e) = &self.launch_error {
            let e = e.clone();
            banner(ui, ERR, |ui| {
                ui.label(RichText::new(e).color(ERR));
            });
        }
        if self.exe.is_none() {
            banner(ui, ERR, |ui| {
                ui.label(RichText::new("Jeu introuvable").font(theme::heading(16.0)).color(ERR));
                ui.label(
                    RichText::new(format!(
                        "{} n'est ni à côté du launcher ni dans target/release ou target/debug. Compilez-le avec « cargo build --release -p voxel-client » ou indiquez son emplacement.",
                        game::EXE_NAME
                    ))
                    .color(MUTED),
                );
                ui.horizontal(|ui| {
                    if ui.button("Choisir l'exécutable…").clicked() {
                        self.pick_exe();
                    }
                    if ui.button("Rechercher à nouveau").clicked() {
                        self.exe = game::detect(self.cfg.game_exe.as_deref());
                    }
                });
            });
        }
    }

    fn pick_exe(&mut self) {
        let mut d = rfd::FileDialog::new().set_title("Exécutable du jeu Ferrocube");
        if cfg!(windows) {
            d = d.add_filter("Programme", &["exe"]);
        }
        if let Some(p) = d.pick_file() {
            self.cfg.game_exe = Some(p.clone());
            self.save_cfg();
            self.exe = game::detect(Some(&p));
            self.options_msg = if self.exe.is_some() {
                Msg::ok(format!("Exécutable choisi : {}", p.display()))
            } else {
                Msg::err("Ce fichier n'existe pas.")
            };
        }
    }

    fn page_servers(&mut self, ui: &mut Ui) {
        let action = std::cell::Cell::new(None);
        let blocked = self.blocker().is_some();
        columns2(
            ui,
            0.6,
            self,
            |ui, s| {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Serveurs enregistrés").font(theme::heading(18.0)).color(TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Actualiser").on_hover_text("Relire servers.json et tester les serveurs").clicked() {
                                action.set(Some(SrvAction::Refresh));
                            }
                        });
                    });
                    ui.add_space(4.0);
                    if s.servers.is_empty() {
                        empty_state(
                        ui,
                        icons::SERVERS,
                        "Aucun serveur pour l'instant",
                        &format!(
                            "Ajoutez l'adresse d'un serveur Ferrocube avec le formulaire, ou hébergez le vôtre avec ferrocube-server (port {} par défaut).",
                            config::DEFAULT_PORT
                        ),
                    );
                    }
                    for (i, srv) in s.servers.iter().enumerate() {
                        let editing = s.form.editing.as_ref() == Some(srv);
                        Frame::new()
                            .fill(if editing { hex(0x262B33) } else { hex(0x1E2228) })
                            .stroke(Stroke::new(1.0_f32, if editing { ACCENT } else { hex(0x2A2F37) }))
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    icon_tile(ui, icons::SERVERS, 40.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(RichText::new(&srv.name).font(theme::heading(16.0)).color(TEXT));
                                        ui.label(RichText::new(&srv.address).monospace().color(MUTED));
                                        reach_badge(ui, s.reach.get(i));
                                    });
                                });
                                ui.horizontal(|ui| {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let confirm = s.confirm_delete == Some(i);
                                        let del = if confirm {
                                            danger_button("Confirmer la suppression")
                                        } else {
                                            egui::Button::new("Supprimer")
                                        };
                                        if ui.add(del).clicked() {
                                            action.set(Some(SrvAction::Delete(i)));
                                        }
                                        if ui.button("Modifier").clicked() {
                                            action.set(Some(SrvAction::Edit(i)));
                                        }
                                        if primary_button(ui, "Rejoindre", !blocked, Vec2::new(116.0, 34.0)).clicked() {
                                            action.set(Some(SrvAction::Join(i)));
                                        }
                                    });
                                });
                            });
                    }
                });
            },
            |ui, s| {
                card(ui, |ui| {
                    let title = match &s.form.editing {
                        Some(e) => format!("Modifier « {} »", e.name),
                        None => "Ajouter un serveur".into(),
                    };
                    ui.label(RichText::new(title).font(theme::heading(18.0)).color(TEXT));
                    ui.add_space(4.0);
                    field_label(ui, "Nom");
                    ui.add(text_field(&mut s.form.name).hint_text("Serveur Ferrocube"));
                    field_label(ui, "Adresse");
                    let r =
                        ui.add(text_field(&mut s.form.address).hint_text(format!("hôte ou hôte:port (défaut {})", config::DEFAULT_PORT)));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        action.set(Some(SrvAction::Save));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let label = if s.form.editing.is_some() { "Enregistrer" } else { "Ajouter" };
                        if primary_button(ui, label, true, Vec2::new(130.0, 38.0)).clicked() {
                            action.set(Some(SrvAction::Save));
                        }
                        if (s.form.editing.is_some() || !s.form.name.is_empty() || !s.form.address.is_empty())
                            && ui.button("Annuler").clicked()
                        {
                            action.set(Some(SrvAction::Cancel));
                        }
                    });
                    show_msg(ui, &s.srv_msg);
                });
                ui.add_space(2.0);
                let path = s.servers_path();
                ui.label(
                    RichText::new(
                        "Liste partagée avec le menu Multijoueur du jeu (servers.json). L'état indique si le port du serveur répond.",
                    )
                    .size(13.0)
                    .color(FAINT),
                )
                .on_hover_text(path.display().to_string());
            },
        );

        let ctx = ui.ctx().clone();
        match action.into_inner() {
            Some(SrvAction::Join(i)) => {
                if let Some(s) = self.servers.get(i) {
                    let a = s.address.clone();
                    self.home_server = i;
                    self.launch(&ctx, Some(a));
                    if self.running.is_some() {
                        self.page = Page::Log;
                    } else if let Some(e) = &self.launch_error {
                        self.srv_msg = Msg::err(e.clone());
                    }
                }
            }
            Some(SrvAction::Edit(i)) => {
                if let Some(s) = self.servers.get(i) {
                    self.form = ServerForm { name: s.name.clone(), address: s.address.clone(), editing: Some(s.clone()) };
                    self.srv_msg = None;
                }
            }
            Some(SrvAction::Delete(i)) => {
                if self.confirm_delete != Some(i) {
                    self.confirm_delete = Some(i);
                } else if let Some(target) = self.servers.get(i).cloned() {
                    let path = self.servers_path();
                    let mut list = config::load_servers(&path);
                    self.srv_msg = match list.iter().position(|e| *e == target) {
                        Some(pos) => {
                            list.remove(pos);
                            match config::save_servers(&path, &list) {
                                Ok(()) => Msg::ok(format!("« {} » supprimé.", target.name)),
                                Err(e) => Msg::err(format!("Écriture de servers.json impossible : {e}")),
                            }
                        }
                        None => Msg::err("Ce serveur a déjà été modifié ailleurs : liste relue."),
                    };
                    self.reload_servers(&ctx);
                }
            }
            Some(SrvAction::Save) => match config::validate_server(&self.form.name, &self.form.address) {
                Err(e) => self.srv_msg = Msg::err(e),
                Ok(entry) => {
                    let path = self.servers_path();
                    let mut list = config::load_servers(&path);
                    let done = match &self.form.editing {
                        Some(orig) => match list.iter().position(|e| e == orig) {
                            Some(pos) => {
                                list[pos] = entry.clone();
                                true
                            }
                            None => false,
                        },
                        None => {
                            list.push(entry.clone());
                            true
                        }
                    };
                    self.srv_msg = if !done {
                        Msg::err("Ce serveur a été modifié ailleurs : liste relue, recommencez.")
                    } else {
                        match config::save_servers(&path, &list) {
                            Ok(()) => {
                                self.form = ServerForm::default();
                                Msg::ok(format!("« {} » enregistré.", entry.name))
                            }
                            Err(e) => Msg::err(format!("Écriture de servers.json impossible : {e}")),
                        }
                    };
                    self.reload_servers(&ctx);
                }
            },
            Some(SrvAction::Cancel) => {
                self.form = ServerForm::default();
                self.srv_msg = None;
            }
            Some(SrvAction::Refresh) => {
                self.reload_servers(&ctx);
                self.srv_msg = None;
            }
            None => {}
        }
    }

    fn page_account(&mut self, ui: &mut Ui) {
        use voxel_net::account::{MAX_PASSWORD, MIN_PASSWORD};
        let ctx = ui.ctx().clone();
        if !self.username_ok() {
            card(ui, |ui| {
                empty_state(
                    ui,
                    icons::PLAYER,
                    "Choisissez d'abord un pseudo",
                    "Le compte d'un serveur est lié à votre pseudo. Saisissez-le sur l'accueil.",
                );
                ui.vertical_centered(|ui| {
                    if primary_button(ui, "Aller à l'accueil", true, Vec2::new(190.0, 38.0)).clicked() {
                        self.page = Page::Play;
                    }
                });
                ui.add_space(8.0);
            });
            return;
        }
        if self.servers.is_empty() {
            card(ui, |ui| {
                empty_state(
                    ui,
                    icons::SERVERS,
                    "Aucun serveur enregistré",
                    "Chaque serveur garde ses propres comptes : ajoutez d'abord celui que vous voulez rejoindre.",
                );
                ui.vertical_centered(|ui| {
                    if primary_button(ui, "Ajouter un serveur", true, Vec2::new(200.0, 38.0)).clicked() {
                        self.page = Page::Servers;
                    }
                });
                ui.add_space(8.0);
            });
            return;
        }
        let i = self.home_server.min(self.servers.len() - 1);
        let address = self.servers[i].address.clone();
        let key = config::password_key(&self.cfg.username, &address);
        let mut send = false;
        columns2(
            ui,
            0.4,
            self,
            |ui, s| {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let k = pixel_scale(ui, 7.0);
                        ui.add(egui::Image::new((s.tex.head.id(), Vec2::splat(8.0 * k))).corner_radius(6));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add_space(6.0);
                            ui.label(RichText::new(&s.cfg.username).font(theme::heading(22.0)).color(TEXT));
                            ui.label(RichText::new("Pseudo du compte").size(13.0).color(FAINT));
                        });
                    });
                    ui.add_space(8.0);
                    field_label(ui, "Serveur");
                    egui::ComboBox::from_id_salt("account-server")
                        .width(ui.available_width())
                        .selected_text(s.servers[i].name.clone())
                        .show_ui(ui, |ui| {
                            for (j, srv) in s.servers.iter().enumerate() {
                                ui.selectable_value(&mut s.home_server, j, format!("{} — {}", srv.name, srv.address));
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(address.clone()).monospace().color(MUTED));
                    });
                    reach_badge(ui, s.reach.get(i));
                    if s.cfg.saved_passwords.contains_key(&key) {
                        ui.add_space(4.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Mot de passe retenu pour ce serveur.").size(13.0).color(MUTED));
                            if ui.button("L'oublier").clicked() {
                                s.cfg.saved_passwords.remove(&key);
                                s.session_passwords.remove(&key);
                                s.save_cfg();
                            }
                        });
                    }
                });
                banner(ui, WARN, |ui| {
                    ui.label(
                        RichText::new(
                            "Le mot de passe circule sans chiffrement entre le jeu et le serveur : n'utilisez pas celui d'un autre compte.",
                        )
                        .size(13.0)
                        .color(hex(0xD9C38F)),
                    );
                });
            },
            |ui, s| {
                let f = &mut s.account;
                card(ui, |ui| {
                    let before = f.tab;
                    segmented(
                        ui,
                        &mut f.tab,
                        &[("Créer un compte", AccountTab::Create), ("Se connecter", AccountTab::Login), ("Changer", AccountTab::Change)],
                    );
                    if f.tab != before {
                        f.msg = None;
                    }
                    ui.add_space(6.0);
                    let pw_len = f.password.chars().count();
                    let pw = |ui: &mut Ui, label: &str, value: &mut String| {
                        field_label(ui, label);
                        ui.add(text_field(value).password(true).char_limit(MAX_PASSWORD));
                    };
                    let problem = match f.tab {
                        AccountTab::Create => {
                            pw(ui, "Mot de passe", &mut f.password);
                            pw(ui, "Confirmer le mot de passe", &mut f.confirm);
                            if pw_len < MIN_PASSWORD {
                                Some(format!("Au moins {MIN_PASSWORD} caractères."))
                            } else if f.password != f.confirm {
                                Some("Les deux mots de passe sont différents.".into())
                            } else {
                                None
                            }
                        }
                        AccountTab::Login => {
                            pw(ui, "Mot de passe", &mut f.password);
                            (pw_len < MIN_PASSWORD).then(|| format!("Au moins {MIN_PASSWORD} caractères."))
                        }
                        AccountTab::Change => {
                            pw(ui, "Mot de passe actuel", &mut f.password);
                            pw(ui, "Nouveau mot de passe", &mut f.new_password);
                            pw(ui, "Confirmer le nouveau mot de passe", &mut f.confirm);
                            if pw_len < MIN_PASSWORD || f.new_password.chars().count() < MIN_PASSWORD {
                                Some(format!("Au moins {MIN_PASSWORD} caractères."))
                            } else if f.new_password != f.confirm {
                                Some("Les deux nouveaux mots de passe sont différents.".into())
                            } else {
                                None
                            }
                        }
                    };
                    ui.add_space(6.0);
                    ui.checkbox(&mut f.remember, "Retenir le mot de passe sur cet ordinateur");
                    ui.label(
                        RichText::new(
                            "Il est alors enregistré en clair dans launcher.json. Sinon, il est oublié à la fermeture du launcher.",
                        )
                        .size(12.5)
                        .color(FAINT),
                    );
                    ui.add_space(8.0);
                    let label = match f.tab {
                        AccountTab::Create => "Créer le compte",
                        AccountTab::Login => "Se connecter",
                        AccountTab::Change => "Changer le mot de passe",
                    };
                    let can = problem.is_none() && !f.busy;
                    ui.horizontal(|ui| {
                        if primary_button(ui, label, can, Vec2::new(250.0, 44.0)).clicked() {
                            send = true;
                        }
                        if f.busy {
                            ui.spinner();
                            ui.label(RichText::new("Réponse du serveur…").color(MUTED));
                        } else if let Some(p) = &problem {
                            if pw_len > 0 {
                                ui.label(RichText::new(p).color(WARN));
                            }
                        }
                    });
                    show_msg(ui, &f.msg);
                });
            },
        );
        if send {
            self.send_account_request(&ctx, address);
        }
    }

    fn page_skin(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        columns2(
            ui,
            0.38,
            self,
            |ui, s| {
                // Présentoir : dégradé, ombre au sol, personnage en pixels nets.
                let k = pixel_scale(ui, if ui.available_width() > 300.0 { 9.0 } else { 7.0 });
                let fig = Vec2::new(16.0 * k, 32.0 * k);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), fig.y + 80.0), Sense::hover());
                let p = ui.painter();
                p.rect(rect, CornerRadius::same(12), hex(0x14171C), Stroke::new(1.0_f32, BORDER), egui::StrokeKind::Inside);
                // Halo doux derrière le personnage.
                let glow = pos2(rect.center().x, rect.top() + rect.height() * 0.42);
                for n in 0..16 {
                    let r = rect.width().min(rect.height()) * (0.48 - n as f32 * 0.025);
                    p.circle_filled(glow, r, Color32::from_rgba_unmultiplied(0x40, 0x3A, 0x36, 6));
                }
                let feet = pos2(rect.center().x, rect.bottom() - 34.0);
                for n in 0..6 {
                    let w = 70.0 + n as f32 * 10.0;
                    p.add(egui::Shape::ellipse_filled(feet, Vec2::new(w, 9.0 + n as f32 * 1.5), Color32::from_black_alpha(36)));
                }
                let fr = Rect::from_min_size(pos2((feet.x - fig.x / 2.0).round(), feet.y - fig.y), fig);
                p.image(s.tex.front.id(), fr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                let label = if s.skin_custom { "Skin personnalisée" } else { "Skin par défaut du jeu" };
                p.text(pos2(rect.left() + 16.0, rect.top() + 14.0), Align2::LEFT_TOP, label, theme::heading(15.0), TEXT);
            },
            |ui, s| {
                card(ui, |ui| {
                    ui.label(RichText::new("Changer de skin").font(theme::heading(18.0)).color(TEXT));
                    let skin_path = s.game_dir().join("skin.png");
                    if s.skin_custom {
                        ui.label(RichText::new(short_path(&skin_path)).monospace().color(MUTED))
                            .on_hover_text(skin_path.display().to_string());
                    } else {
                        ui.label(RichText::new("Aucune skin.png dans le dossier du jeu : la skin par défaut est utilisée.").color(MUTED));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Choisir une image PNG…", true, Vec2::new(220.0, 40.0)).clicked() {
                            s.pick_skin(&ctx);
                        }
                        if ui.add_enabled(s.skin_custom, egui::Button::new("Revenir à la skin par défaut")).clicked() {
                            let dir = s.game_dir();
                            s.skin_msg = match config::backup_skin(&dir).and_then(|_| std::fs::remove_file(dir.join("skin.png"))) {
                                Ok(()) => Msg::ok("Skin par défaut rétablie (l'ancienne est gardée dans skin-precedente.png)."),
                                Err(e) => Msg::err(format!("Impossible de retirer skin.png : {e}")),
                            };
                            s.reload_skin(&ctx);
                        }
                    });
                    show_msg(ui, &s.skin_msg);
                });
                card(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let k2 = pixel_scale(ui, 2.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0 * k2 + 12.0), Sense::hover());
                        checker(ui.painter(), r);
                        ui.painter().image(
                            s.tex.raw.id(),
                            r.shrink(6.0),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Format accepté").font(theme::heading(16.0)).color(TEXT));
                            for line in [
                                "PNG de 64x64 pixels exactement (deux calques)",
                                "32 Kio au plus : la limite des serveurs",
                                "Copiée en skin.png ; l'ancienne est gardée",
                                "Prise en compte au prochain lancement",
                            ] {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                    paint_icon(ui.painter(), icons::CHECK, r.min + Vec2::new(0.0, 2.0), 2.0, OK);
                                    ui.add(egui::Label::new(RichText::new(line).color(MUTED)).wrap());
                                });
                            }
                        });
                    });
                });
            },
        );
    }

    fn pick_skin(&mut self, ctx: &egui::Context) {
        let Some(p) = rfd::FileDialog::new().set_title("Choisir une skin (PNG 64x64)").add_filter("Image PNG", &["png"]).pick_file() else {
            return;
        };
        let too_big = std::fs::metadata(&p).map(|m| m.len() > 1 << 20).unwrap_or(false);
        let res = if too_big {
            Err(config::SkinError::TooLarge(1 << 20).to_string())
        } else {
            std::fs::read(&p)
                .map_err(|e| format!("Lecture de {} impossible : {e}", p.display()))
                .and_then(|b| config::install_skin(&self.game_dir(), &b))
        };
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.skin_msg = match res {
            Ok(()) => Msg::ok(format!("Skin « {name} » installée.")),
            Err(e) => Msg::err(format!("« {name} » refusée : {e}")),
        };
        self.reload_skin(ctx);
    }

    fn page_options(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let how = match self.update_kind {
            InstallKind::Installed => "Recherche sur GitHub au démarrage, téléchargement en arrière-plan ; « Installer » lance l'installateur (empreinte SHA-256 vérifiée) puis rouvre le launcher.",
            InstallKind::Portable => "Version portable (ZIP) : une nouvelle version est signalée, « Télécharger » ouvre sa page.",
            InstallKind::Dev => "Compilé depuis les sources : pas de mise à jour automatique (git pull puis cargo build).",
        };
        setting(ui, self, icons::DOWNLOAD, "Mises à jour", how, |ui, s| {
            let (c, status) = match &s.update {
                UpdateState::Idle => (FAINT, format!("Version installée : {}.", env!("CARGO_PKG_VERSION"))),
                UpdateState::Checking => (MUTED, "Recherche d'une nouvelle version…".to_string()),
                UpdateState::UpToDate => (OK, format!("À jour (version {}).", env!("CARGO_PKG_VERSION"))),
                UpdateState::Available(r) => (WARN, format!("Version {} disponible (vous avez {}).", r.version, env!("CARGO_PKG_VERSION"))),
                UpdateState::Downloading { rel, got, total } => {
                    (MUTED, format!("Téléchargement de la version {} : {} / {} Ko…", rel.version, got / 1024, total / 1024))
                }
                UpdateState::Ready { rel, .. } => {
                    (OK, format!("Version {} téléchargée et vérifiée (SHA-256) : prête à installer.", rel.version))
                }
                UpdateState::Failed(e) => (ERR, e.clone()),
            };
            ui.horizontal(|ui| {
                dot(ui, c);
                ui.label(RichText::new(status).color(TEXT));
            });
            let mut check = !s.cfg.skip_update_check;
            if ui.checkbox(&mut check, "Rechercher les mises à jour au démarrage").changed() {
                s.cfg.skip_update_check = !check;
                s.save_cfg();
            }
            let busy = matches!(s.update, UpdateState::Checking | UpdateState::Downloading { .. });
            if ui.add_enabled(!busy, egui::Button::new("Rechercher maintenant")).clicked() {
                s.check_updates(&ctx);
            }
        });
        setting(ui, self, icons::FOLDER, "Dossier du jeu", "Mondes, options.json, servers.json et skin.png.", |ui, s| {
            path_box(ui, &s.game_dir());
            if s.cli_game_dir.is_some() {
                ui.label(RichText::new("Imposé par --game-dir pour cette session.").size(13.0).color(WARN));
            } else if s.cfg.game_dir.is_none() {
                ui.label(RichText::new("Emplacement par défaut.").size(13.0).color(FAINT));
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Parcourir…").clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_title("Dossier du jeu Ferrocube").set_directory(s.game_dir()).pick_folder()
                    {
                        s.set_game_dir(&ctx, Some(d));
                    }
                }
                if ui.button("Ouvrir le dossier").clicked() {
                    let dir = s.game_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(e) = open_folder(&dir) {
                        s.options_msg = Msg::err(format!("Ouverture du dossier impossible : {e}"));
                    }
                }
                if ui.add_enabled(s.cfg.game_dir.is_some(), egui::Button::new("Par défaut")).clicked() {
                    s.set_game_dir(&ctx, None);
                }
            });
        });
        let mode = if self.cfg.game_exe.is_some() {
            "Choisi manuellement."
        } else {
            "Détection automatique : à côté du launcher, puis target/release et target/debug."
        };
        setting(ui, self, icons::CUBE, "Exécutable du jeu", mode, |ui, s| {
            match &s.exe {
                Some(p) => path_box(ui, p),
                None => {
                    ui.label(RichText::new(format!("{} introuvable.", game::EXE_NAME)).color(ERR));
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Parcourir…").clicked() {
                    s.pick_exe();
                }
                if ui.add_enabled(s.cfg.game_exe.is_some(), egui::Button::new("Détection automatique")).clicked() {
                    s.cfg.game_exe = None;
                    s.save_cfg();
                    s.exe = game::detect(None);
                }
                if ui.button("Rechercher à nouveau").clicked() {
                    s.exe = game::detect(s.cfg.game_exe.as_deref());
                }
            });
            egui::CollapsingHeader::new(RichText::new("Emplacements examinés").color(MUTED)).show(ui, |ui| {
                for p in game::candidates() {
                    let found = p.is_file();
                    ui.horizontal(|ui| {
                        dot(ui, if found { OK } else { FAINT });
                        ui.label(RichText::new(short_path(&p)).size(12.5).monospace().color(if found { TEXT } else { FAINT }))
                            .on_hover_text(p.display().to_string());
                    });
                }
            });
        });
        setting(
            ui,
            self,
            icons::PLAY,
            "Lancement",
            "Le jeu est natif (Rust) : aucun réglage de mémoire Java n'est nécessaire.",
            |ui, s| {
                field_label(ui, "Arguments supplémentaires");
                let r =
                    ui.add(text_field(&mut s.cfg.extra_args).hint_text("ex. --width 1280 --height 720").font(egui::TextStyle::Monospace));
                if r.lost_focus() || (r.changed() && !r.has_focus()) {
                    s.save_cfg();
                }
                if ui.checkbox(&mut s.cfg.minimize_on_launch, "Réduire le launcher pendant la partie").changed() {
                    s.save_cfg();
                }
                if let Some(exe) = &s.exe {
                    let spec = LaunchSpec {
                        exe: exe.clone(),
                        game_dir: s.game_dir(),
                        username: s.cfg.username.clone(),
                        connect: None,
                        extra: game::split_args(&s.cfg.extra_args),
                        password: None,
                    };
                    egui::CollapsingHeader::new(RichText::new("Commande lancée en solo").color(MUTED)).show(ui, |ui| {
                        Frame::new().fill(FIELD).corner_radius(6).inner_margin(Margin::same(8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(spec.display()).size(12.5).monospace().color(TEXT));
                        });
                    });
                }
            },
        );
        show_msg(ui, &self.options_msg);
        ui.label(RichText::new(format!("Réglages du launcher : {}", short_path(&self.cfg_path))).size(12.5).color(FAINT))
            .on_hover_text(self.cfg_path.display().to_string());
    }

    fn page_log(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(r) = &self.running {
                dot(ui, OK);
                ui.label(RichText::new(format!("{} — en cours depuis {}", r.label, fmt_dur(r.started.elapsed()))).color(TEXT));
            } else if let Some(m) = &self.last_exit {
                dot(ui, if m.ok { FAINT } else { ERR });
                ui.label(RichText::new(&m.text).color(if m.ok { MUTED } else { ERR }));
            } else {
                dot(ui, FAINT);
                ui.label(RichText::new("Aucune partie lancée depuis l'ouverture du launcher.").color(MUTED));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.running.is_some() && ui.add(danger_button("Forcer l'arrêt")).clicked() {
                    self.kill();
                }
                if ui.add_enabled(!self.log.is_empty(), egui::Button::new("Effacer")).clicked() {
                    self.log.clear();
                }
                if ui.add_enabled(!self.log.is_empty(), egui::Button::new("Copier")).clicked() {
                    let all = self.log.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
                    ui.ctx().copy_text(all);
                }
            });
        });
        ui.add_space(4.0);
        Frame::new().fill(hex(0x0A0B0E)).stroke(Stroke::new(1.0_f32, BORDER)).corner_radius(10).inner_margin(Margin::same(14)).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                if self.log.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() / 2.0 - 70.0).max(0.0));
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                        paint_icon(ui.painter(), icons::TERMINAL, r.min, 4.0, hex(0x3A404A));
                        ui.add_space(6.0);
                        ui.label(RichText::new("Rien pour l'instant").font(theme::heading(17.0)).color(MUTED));
                        ui.label(RichText::new("Lancez une partie : ce que le jeu écrit s'affichera ici.").color(FAINT));
                    });
                    return;
                }
                ui.spacing_mut().item_spacing.y = 2.0;
                let row = ui.text_style_height(&egui::TextStyle::Monospace);
                egui::ScrollArea::both().stick_to_bottom(true).auto_shrink(false).show_rows(ui, row, self.log.len(), |ui, range| {
                    for l in self.log.range(range) {
                        let c = if l.text.starts_with('»') {
                            theme::ACCENT_HI
                        } else if l.text.contains("ERROR") || l.text.contains("panicked") {
                            ERR
                        } else if l.text.contains("WARN") {
                            WARN
                        } else if l.stderr {
                            MUTED
                        } else {
                            TEXT
                        };
                        ui.add(egui::Label::new(RichText::new(&l.text).monospace().color(c)).extend());
                    }
                });
            },
        );
    }
}

impl eframe::App for Launcher {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.automation(ctx);
        self.close_guard(ctx);
        // Animations de l'accueil seulement sans partie en cours (le launcher ne doit pas prendre le GPU au jeu),
        // à 30 images/s au plus.
        let home = self.page == Page::Play;
        let t = if self.running.is_none() { self.started.elapsed().as_secs_f32() } else { 60.0 };
        if home && self.running.is_none() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        self.update_toast(ctx);
        egui::SidePanel::left("nav")
            .exact_width(236.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::symmetric(14, 0)))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                ui.painter().vline(r.right() + 13.5, r.y_range(), Stroke::new(1.0_f32, BORDER));
                self.sidebar(ui)
            });
        egui::CentralPanel::default().frame(Frame::new().fill(theme::BG)).show(ctx, |ui| {
            let (title, sub, band) = match self.page {
                Page::Play => {
                    self.page_play(ui, t);
                    return;
                }
                Page::Account => {
                    ("Compte", "Chaque serveur garde ses propres comptes : créez le vôtre ou vérifiez votre mot de passe.", 0.32)
                }
                Page::Servers => ("Serveurs", "Les serveurs Ferrocube que vous rejoignez, partagés avec le menu Multijoueur du jeu.", 0.45),
                Page::Skin => ("Skin", "Votre apparence en jeu, envoyée aux serveurs à la connexion.", 0.55),
                Page::Options => ("Options", "Mises à jour, dossier du jeu, exécutable et lancement.", 0.62),
                Page::Log => ("Journal", "Ce que le jeu lancé depuis le launcher écrit, en direct.", 0.7),
            };
            self.page_header(ui, title, sub, band);
            let m = Margin { left: 40, right: 40, top: 0, bottom: 24 };
            Frame::new().inner_margin(m).show(ui, |ui| {
                if self.page == Page::Log {
                    self.page_log(ui);
                    return;
                }
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.set_max_width((ui.available_width() - 14.0).min(1040.0));
                    match self.page {
                        Page::Account => self.page_account(ui),
                        Page::Servers => self.page_servers(ui),
                        Page::Skin => self.page_skin(ui),
                        Page::Options => self.page_options(ui),
                        Page::Play | Page::Log => {}
                    }
                });
            });
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }
}

// ----- Petits composants -----

/// Échelle proche de `want` qui tombe sur un nombre entier de pixels physiques (pixel art net).
fn pixel_scale(ui: &Ui, want: f32) -> f32 {
    let ppp = ui.ctx().pixels_per_point();
    (want * ppp).round().max(1.0) / ppp
}

/// Icônes originales en pixel art (10x10 au plus) : `#` plein, `+` atténué.
mod icons {
    pub type Icon = &'static [&'static str];
    pub const PLAY: Icon = &[
        "..........",
        ".##.......",
        ".####.....",
        ".######...",
        ".########.",
        ".########.",
        ".######...",
        ".####.....",
        ".##.......",
        "..........",
    ];
    pub const KEY: Icon = &[
        "...####...",
        "..##++##..",
        "..#+..+#..",
        "..##++##..",
        "...####...",
        "....##....",
        "....####..",
        "....##....",
        "....###...",
        "....##....",
    ];
    pub const SERVERS: Icon = &[
        "..........",
        "##########",
        "#++++++++#",
        "#+##+++#+#",
        "##########",
        "..........",
        "##########",
        "#++++++++#",
        "#+##+++#+#",
        "##########",
    ];
    pub const PLAYER: Icon = &[
        "...####...",
        "...####...",
        "...####...",
        "..........",
        ".########.",
        "#.######.#",
        "#.######.#",
        "..######..",
        "..##..##..",
        "..##..##..",
    ];
    pub const GEAR: Icon = &[
        "....##....",
        ".#.####.#.",
        "..######..",
        ".###..###.",
        "####..####",
        "####..####",
        ".###..###.",
        "..######..",
        ".#.####.#.",
        "....##....",
    ];
    pub const TERMINAL: Icon = &[
        "##########",
        "#++++++++#",
        "#+#++++++#",
        "#++#+++++#",
        "#+#++++++#",
        "#+++++###+",
        "#++++++++#",
        "##########",
        "..........",
        "..........",
    ];
    pub const FOLDER: Icon = &[
        "..........",
        "####......",
        "#++#####..",
        "#+++++++#.",
        "##########",
        "#++++++++#",
        "#++++++++#",
        "#++++++++#",
        "##########",
        "..........",
    ];
    pub const DOWNLOAD: Icon = &[
        "....##....",
        "....##....",
        "....##....",
        "..######..",
        "...####...",
        "....##....",
        "..........",
        "#........#",
        "#........#",
        "##########",
    ];
    pub const CUBE: Icon = &[
        "....##....",
        "..##++##..",
        "##++++++##",
        "#+##++##+#",
        "#+++##+++#",
        "#+++#++++#",
        "#+++#++++#",
        "##++#++###",
        "..###+##..",
        "....##....",
    ];
    pub const CHECK: Icon = &["........", ".......#", "......##", "#....##.", "##..##..", ".####...", "..##....", "........"];
}

/// Dessine une icône pixel ; `px` = taille d'un pixel en points, alignée sur la grille de l'écran.
fn paint_icon(p: &egui::Painter, icon: icons::Icon, at: egui::Pos2, px: f32, c: Color32) {
    let ppp = p.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let at = pos2(snap(at.x), snap(at.y));
    let px = snap(px).max(1.0 / ppp);
    let faded = c.gamma_multiply(0.35);
    for (y, row) in icon.iter().enumerate() {
        let bytes = row.as_bytes();
        let mut x = 0;
        while x < bytes.len() {
            let ch = bytes[x];
            let mut end = x + 1;
            while end < bytes.len() && bytes[end] == ch {
                end += 1;
            }
            let col = match ch {
                b'#' => Some(c),
                b'+' => Some(faded),
                _ => None,
            };
            if let Some(col) = col {
                let r = Rect::from_min_size(at + Vec2::new(x as f32 * px, y as f32 * px), Vec2::new((end - x) as f32 * px, px));
                p.rect_filled(r, 0, col);
            }
            x = end;
        }
    }
}

/// Icône sur une tuile carrée (listes).
fn icon_tile(ui: &mut Ui, icon: icons::Icon, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(8), hex(0x2A2F38));
    let px = (size * 0.5 / 10.0).round().max(1.0);
    paint_icon(ui.painter(), icon, r.center() - Vec2::splat(5.0 * px), px, ACCENT_HI);
}

/// Texte sur une ligne, tronqué avec « … » au-delà de `width`.
fn one_line(text: &str, font: FontId, color: Color32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    job
}

/// Deux colonnes (`ratio` pour la gauche) ; empilées quand la place manque. L'état est passé à chaque colonne.
fn columns2<T>(ui: &mut Ui, ratio: f32, st: &mut T, left: impl FnOnce(&mut Ui, &mut T), right: impl FnOnce(&mut Ui, &mut T)) {
    let gap = 18.0;
    let w = ui.available_width();
    if w < 700.0 {
        left(ui, st);
        right(ui, st);
        return;
    }
    let lw = ((w - gap) * ratio).floor();
    let rw = w - gap - lw;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(Vec2::new(lw, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(lw);
            ui.spacing_mut().item_spacing.x = 10.0;
            left(ui, st)
        });
        ui.allocate_ui_with_layout(Vec2::new(rw, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(rw);
            ui.spacing_mut().item_spacing.x = 10.0;
            right(ui, st)
        });
    });
}

/// Réglage : icône, titre et explication à gauche, commandes à droite, dans une carte.
fn setting<T>(ui: &mut Ui, st: &mut T, icon: icons::Icon, title: &str, desc: &str, controls: impl FnOnce(&mut Ui, &mut T)) {
    card(ui, |ui| {
        columns2(
            ui,
            0.36,
            st,
            |ui, _| {
                ui.horizontal_top(|ui| {
                    icon_tile(ui, icon, 36.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new(title).font(theme::heading(17.0)).color(TEXT));
                        ui.label(RichText::new(desc).size(13.5).color(MUTED));
                    });
                });
            },
            controls,
        );
    });
}

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(12)
        .inner_margin(Margin::same(20))
        .shadow(egui::epaint::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(70) })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Encadré d'avis : fond teinté de la couleur, bord coloré.
fn banner(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui)) {
    let fill = lerp_color(CARD, Color32::from_rgb(color.r(), color.g(), color.b()), 0.08);
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.55)))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

/// État vide : grande icône, titre, explication, centrés.
fn empty_state(ui: &mut Ui, icon: icons::Icon, title: &str, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(14.0);
        let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
        paint_icon(ui.painter(), icon, r.min, 4.0, hex(0x4A515C));
        ui.add_space(4.0);
        ui.label(RichText::new(title).font(theme::heading(17.0)).color(TEXT));
        ui.label(RichText::new(text).color(MUTED));
        ui.add_space(10.0);
    });
}

fn field_label(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).size(13.5).color(MUTED));
}

fn text_field(value: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8))
}

/// Chemin raccourci (dossier personnel en « ~ », milieu élidé) ; le chemin complet s'affiche au survol.
fn short_path(p: &Path) -> String {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    let s = match home.as_deref().and_then(|h| p.strip_prefix(h).ok()) {
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => p.display().to_string(),
    };
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 60 {
        return s;
    }
    let head: String = chars[..22].iter().collect();
    let tail: String = chars[chars.len() - 35..].iter().collect();
    format!("{head}…{tail}")
}

fn path_box(ui: &mut Ui, p: &Path) {
    Frame::new().fill(FIELD).stroke(Stroke::new(1.0_f32, BORDER)).corner_radius(7).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(short_path(p)).monospace().color(TEXT)).truncate()).on_hover_text(p.display().to_string());
    });
}

/// Damier sous la texture de skin (zones transparentes visibles).
fn checker(p: &egui::Painter, r: Rect) {
    p.rect_filled(r, CornerRadius::same(6), hex(0x1B1E24));
    let n = 8;
    let c = r.width() / n as f32;
    for y in 0..n {
        for x in 0..n {
            if (x + y) % 2 == 0 {
                p.rect_filled(Rect::from_min_size(r.min + Vec2::new(x as f32 * c, y as f32 * c), Vec2::splat(c)), 0, hex(0x22262D));
            }
        }
    }
}

/// Sélecteur à segments (onglets dans une piste).
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(&str, T)]) {
    Frame::new().fill(FIELD).corner_radius(9).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let n = options.len() as f32;
            let w = ((ui.available_width() - 3.0 * (n - 1.0)) / n).floor();
            for (label, v) in options {
                let active = *value == *v;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
                let hot = ui.ctx().animate_bool_with_time(resp.id.with("survol"), resp.hovered(), 0.12);
                let p = ui.painter();
                if active {
                    p.rect_filled(rect, CornerRadius::same(7), hex(0x2A2F38));
                    p.rect_filled(Rect::from_min_size(pos2(rect.center().x - 14.0, rect.bottom() - 3.0), Vec2::new(28.0, 2.0)), 1, ACCENT);
                } else if hot > 0.0 {
                    p.rect_filled(rect, CornerRadius::same(7), with_alpha(hex(0x1E2228), hot));
                }
                let color = if active { Color32::WHITE } else { lerp_color(MUTED, TEXT, hot) };
                let g = ui.fonts(|f| f.layout_job(one_line(label, theme::heading(14.0), color, w - 10.0)));
                p.galley(rect.center() - g.size() / 2.0, g, color);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    *value = *v;
                }
            }
        });
    });
}

fn show_msg(ui: &mut Ui, m: &Option<Msg>) {
    if let Some(m) = m {
        ui.label(RichText::new(&m.text).color(if m.ok { OK } else { ERR }));
    }
}

/// Bouton principal en relief (face orange, lèvre plus sombre qui s'enfonce au clic).
fn chunky(ui: &mut Ui, resp: egui::Response, text: &str, font: FontId, enabled: bool) -> egui::Response {
    let rect = resp.rect;
    let hot = ui.ctx().animate_bool_with_time(resp.id.with("survol"), enabled && resp.hovered(), 0.12);
    let down = enabled && resp.is_pointer_button_down_on();
    let lip = if down { 1.0 } else { 4.0 };
    let face = Rect::from_min_max(pos2(rect.left(), rect.top() + 4.0 - lip), pos2(rect.right(), rect.bottom() - lip));
    let (fill, shade) = if enabled { (lerp_color(ACCENT, ACCENT_HI, hot), hex(0x8A3F17)) } else { (hex(0x343941), hex(0x23272D)) };
    let p = ui.painter();
    let rad = CornerRadius::same(8);
    p.rect_filled(Rect::from_min_max(pos2(rect.left(), face.top() + 6.0), rect.max), rad, shade);
    p.rect_filled(face, rad, fill);
    p.rect_filled(
        Rect::from_min_size(face.min + Vec2::new(8.0, 1.0), Vec2::new(face.width() - 16.0, 1.5)),
        0,
        Color32::from_white_alpha(if enabled { 70 } else { 14 }),
    );
    let c = face.center();
    p.text(c + Vec2::new(0.0, 1.5), Align2::CENTER_CENTER, text, font.clone(), Color32::from_black_alpha(if enabled { 90 } else { 0 }));
    p.text(c, Align2::CENTER_CENTER, text, font, if enabled { Color32::WHITE } else { hex(0x7C838E) });
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn primary_button(ui: &mut Ui, text: &str, enabled: bool, size: Vec2) -> egui::Response {
    let (_, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    chunky(ui, resp, text, theme::heading(if size.y > 40.0 { 17.0 } else { 15.0 }), enabled)
}

fn danger_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(hex(0x9C3426))
}

fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

fn reach_badge(ui: &mut Ui, r: Option<&Reach>) {
    let (c, t) = match r {
        Some(Reach::Up(d)) => (OK, format!("En ligne · {} ms", d.as_millis())),
        Some(Reach::Down(why)) => (ERR, format!("Hors ligne ({why})")),
        _ => (FAINT, "Test…".to_string()),
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        dot(ui, c);
        ui.label(RichText::new(t).size(13.0).color(MUTED));
    });
}

/// Entrée de la barre latérale : icône, libellé, barre d'accent animée, pastille éventuelle.
fn nav_item(ui: &mut Ui, label: &str, icon: icons::Icon, active: bool, badge: Option<Color32>) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
    let hot = ui.ctx().animate_bool_with_time(resp.id.with("survol"), resp.hovered(), 0.12);
    let on = ui.ctx().animate_bool_with_time(resp.id.with("actif"), active, 0.18);
    let p = ui.painter();
    let bg = (hot * 0.6).max(on);
    if bg > 0.0 {
        p.rect_filled(rect, CornerRadius::same(9), with_alpha(hex(0x1C2027), bg));
    }
    if on > 0.01 {
        p.rect_filled(
            Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), Vec2::new(3.0, 22.0 * on)),
            CornerRadius::same(2),
            ACCENT,
        );
    }
    let fg = lerp_color(lerp_color(MUTED, TEXT, hot), Color32::WHITE, on);
    paint_icon(p, icon, pos2(rect.left() + 16.0, rect.center().y - 10.0), 2.0, lerp_color(fg, ACCENT_HI, on));
    p.text(pos2(rect.left() + 50.0, rect.center().y), Align2::LEFT_CENTER, label, theme::heading(15.5), fg);
    if let Some(c) = badge {
        p.circle_filled(pos2(rect.right() - 16.0, rect.center().y), 4.0, c);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Erreur réseau lisible pour une demande de compte.
fn account_io_error(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        TimedOut | WouldBlock => "Le serveur ne répond pas (délai dépassé).".into(),
        ConnectionRefused => "Connexion refusée : serveur arrêté ou mauvais port.".into(),
        UnexpectedEof | ConnectionReset => {
            "Le serveur a fermé la connexion : il est sans doute d'une version trop ancienne pour gérer les comptes depuis le launcher."
                .into()
        }
        NotFound => "Adresse introuvable.".into(),
        _ => format!("Échec de la demande : {e}"),
    }
}

fn fmt_dur(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}h{:02}", s / 3600, (s % 3600) / 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn open_folder(dir: &Path) -> std::io::Result<()> {
    let prog = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(prog).arg(dir).spawn().map(|_| ())
}
