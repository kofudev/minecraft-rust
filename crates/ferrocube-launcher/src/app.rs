//! Interface du launcher (egui) : pages Jouer, Compte, Serveurs, Skin, Options et Journal.
use crate::config::{self, Config, ServerEntry};
use crate::game::{self, GameEvent, LaunchSpec, LogLine, Reach, Running};
use crate::theme::{self, hex, ACCENT, ACCENT_HI, BORDER, CARD, CARD_HI, ERR, FAINT, FIELD, MUTED, OK, SIDEBAR, TEXT, WARN};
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
        .with_inner_size([1040.0, 680.0])
        .with_min_inner_size([880.0, 580.0])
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
            Some("Le jeu est introuvable : voir l'encadré ci-dessous.")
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

    /// Barre du haut : marque, onglets, carte du joueur. Transparente au-dessus de l'image sur l'accueil.
    fn topbar(&mut self, ui: &mut Ui) {
        let running = self.running.is_some();
        ui.horizontal_centered(|ui| {
            let k = pixel_scale(ui, 0.5);
            ui.add(egui::Image::new((self.tex.cube.id(), Vec2::splat(64.0 * k))));
            ui.add_space(4.0);
            ui.label(RichText::new("FERROCUBE").font(theme::heading(17.0)).color(TEXT));
            ui.add_space(34.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            for (label, page, badge) in [
                ("Jouer", Page::Play, None),
                ("Compte", Page::Account, None),
                ("Serveurs", Page::Servers, None),
                ("Skin", Page::Skin, None),
                ("Options", Page::Options, self.exe.is_none().then_some(ERR)),
                ("Journal", Page::Log, running.then_some(OK)),
            ] {
                if nav_tab(ui, label, self.page == page, badge).clicked() && self.page != page {
                    self.page = page;
                    if page == Page::Servers {
                        self.reload_servers(ui.ctx());
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Carte du joueur (taille fixe, dessinée à la main) : tête, pseudo, état ; clic = page Skin.
                let (name, name_color) =
                    if self.username_ok() { (self.cfg.username.clone(), TEXT) } else { ("Pseudo à choisir".to_string(), WARN) };
                let (c, status) = if running {
                    (OK, "En jeu")
                } else if self.exe.is_none() {
                    (ERR, "Jeu introuvable")
                } else {
                    (OK, "Prêt à jouer")
                };
                let name_font = theme::heading(14.0);
                let small = FontId::new(11.5, FontFamily::Proportional);
                let wn = ui.painter().layout_no_wrap(name.clone(), name_font.clone(), name_color).size().x;
                let ws = ui.painter().layout_no_wrap(status.to_string(), small.clone(), MUTED).size().x + 12.0;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(48.0 + wn.max(ws) + 16.0, 42.0), Sense::click());
                let hot = ui.ctx().animate_bool_with_time(resp.id.with("survol"), resp.hovered(), 0.12);
                let p = ui.painter();
                p.rect(
                    rect,
                    CornerRadius::same(21),
                    Color32::from_rgba_unmultiplied(0x0B, 0x0D, 0x10, (150.0 + 60.0 * hot) as u8),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, (22.0 + 30.0 * hot) as u8)),
                    egui::StrokeKind::Inside,
                );
                let head = Rect::from_min_size(rect.min + Vec2::new(7.0, 7.0), Vec2::splat(28.0));
                p.image(self.tex.head.id(), head, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                let x = head.right() + 10.0;
                p.text(pos2(x, rect.top() + 6.0), Align2::LEFT_TOP, name, name_font, name_color);
                p.circle_filled(pos2(x + 3.5, rect.bottom() - 11.0), 3.5, c);
                p.text(pos2(x + 12.0, rect.bottom() - 11.0), Align2::LEFT_CENTER, status, small, MUTED);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Changer de skin").clicked() {
                    self.page = Page::Skin;
                }
            });
        });
    }

    /// Fond de l'accueil sur toute la fenêtre (sous la barre du haut) : image qui dérive lentement, voiles, braises.
    fn paint_home_background(&self, ctx: &egui::Context, t: f32, intro: f32) {
        let full = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let ts = self.tex.background.size_vec2();
        let k = (full.width() / ts.x).max(full.height() / ts.y);
        let zoom = 1.08 + 0.03 * (t * 0.07).sin();
        let (uw, uh) = (full.width() / (ts.x * k) / zoom, full.height() / (ts.y * k) / zoom);
        let (cx, cy) = (0.5 + (1.0 - uw) / 2.0 * 0.8 * (t * 0.045).sin(), 0.5 + (1.0 - uh) / 2.0 * 0.5 * (t * 0.06).cos());
        painter.image(self.tex.background.id(), full, Rect::from_center_size(pos2(cx, cy), Vec2::new(uw, uh)), Color32::WHITE);
        let ink = |a: u8| Color32::from_rgba_unmultiplied(0x0A, 0x0B, 0x0E, a);
        // Gauche sombre (texte lisible), droite libre pour l'image ; bas et barre du haut assombris.
        horizontal_gradient(
            &painter,
            Rect::from_min_max(full.min, pos2(full.left() + full.width() * 0.62, full.bottom())),
            ink(215),
            ink(0),
        );
        vertical_gradient(&painter, Rect::from_min_max(full.min, pos2(full.right(), full.top() + 150.0)), ink(190), ink(0));
        vertical_gradient(
            &painter,
            Rect::from_min_max(pos2(full.left(), full.bottom() - full.height() * 0.42), full.max),
            ink(0),
            ink(230),
        );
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

    /// Accueil : logo, accroche, bouton « Jouer » (écran titre du jeu) et pseudo, alignés en bas à gauche.
    /// Aucun choix de serveur ici : le multijoueur se fait depuis le jeu ou la page Serveurs.
    fn page_play(&mut self, ui: &mut Ui, t: f32) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let painter = ui.painter_at(full);
        let appear = |delay: f32| ease_out(((t - delay) / 0.8).clamp(0.0, 1.0));
        let left = full.left() + 56.0;
        let width = (full.width() - 112.0).min(640.0);
        let blocker = self.blocker();

        // Bloc du bas : mesuré de bas en haut pour rester collé au bas de la fenêtre.
        let base = full.bottom() - 52.0;
        let row_h = 64.0;
        let row_top = base - row_h - 26.0;
        // Logo (pixel art, échelle entière) et accroche au-dessus du bouton.
        let lk = pixel_scale(ui, if full.height() > 760.0 { 2.0 } else { 1.5 });
        let logo = self.tex.logo.size_vec2() * lk;
        let a_logo = appear(0.0);
        let logo_pos = pos2(left - 6.0 + (1.0 - a_logo) * -24.0, row_top - 86.0 - logo.y);
        painter.image(
            self.tex.logo.id(),
            Rect::from_min_size(logo_pos, logo),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::from_white_alpha((a_logo * 255.0) as u8),
        );
        let a_tag = appear(0.15);
        let tag_pos = pos2(left + (1.0 - a_tag) * -18.0, row_top - 70.0);
        painter.text(
            tag_pos,
            Align2::LEFT_TOP,
            "Construire, miner, survivre.",
            FontId::new(24.0, theme::bold()),
            with_alpha(hex(0xF4F0E8), a_tag),
        );
        painter.text(
            tag_pos + Vec2::new(0.0, 32.0),
            Align2::LEFT_TOP,
            "Un monde de blocs natif, écrit en Rust, fidèle à la 1.16.5.",
            FontId::new(15.5, FontFamily::Proportional),
            with_alpha(hex(0xB9B4AB), a_tag),
        );

        let a_row = appear(0.3);
        let row = Rect::from_min_size(pos2(left + (1.0 - a_row) * -18.0, row_top), Vec2::new(width, full.bottom() - row_top - 8.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(Layout::top_down(Align::Min)), |ui| {
            ui.multiply_opacity(a_row);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                // Bouton Jouer : halo qui respire, plus vif au survol.
                let enabled = blocker.is_none();
                let glow_slot = ui.painter().add(egui::Shape::Noop);
                let hot = ui.ctx().animate_bool_with_time(ui.id().with("jouer-survol"), self.play_hovered && enabled, 0.18);
                let label = if self.running.is_some() { "EN JEU" } else { "JOUER" };
                let b = egui::Button::new(RichText::new(label).font(theme::heading(22.0)).color(Color32::WHITE))
                    .fill(if enabled { lerp_color(ACCENT, ACCENT_HI, hot) } else { Color32::from_rgba_unmultiplied(0x3A, 0x3F, 0x47, 220) })
                    .stroke(Stroke::NONE)
                    .min_size(Vec2::new(236.0, row_h))
                    .corner_radius(8);
                let r = ui.add_enabled(enabled, b).on_hover_cursor(egui::CursorIcon::PointingHand);
                self.play_hovered = r.hovered();
                if enabled {
                    // Reflet en haut du bouton (relief discret).
                    ui.painter().rect_filled(
                        Rect::from_min_size(r.rect.min + Vec2::new(8.0, 1.0), Vec2::new(r.rect.width() - 16.0, 1.0)),
                        0,
                        Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 60),
                    );
                    let strength = 0.45 + 0.2 * (t * 2.0).sin() + 0.45 * hot;
                    let glow: Vec<egui::Shape> = (1..=12)
                        .map(|n| {
                            let grow = n as f32 * 2.0;
                            egui::Shape::rect_filled(
                                r.rect.expand(grow).translate(Vec2::new(0.0, 3.0)),
                                CornerRadius::same((8.0 + grow) as u8),
                                Color32::from_rgba_unmultiplied(0xE0, 0x72, 0x30, (strength * 13.0 * (1.0 - n as f32 / 13.0)) as u8),
                            )
                        })
                        .collect();
                    ui.painter().set(glow_slot, egui::Shape::Vec(glow));
                }
                if r.clicked() {
                    self.launch(&ctx, None);
                }
                // Pseudo : champ en pilule avec la tête de la skin.
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(0x0B, 0x0D, 0x10, 170))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 28)))
                    .corner_radius(8)
                    .inner_margin(Margin { left: 10, right: 12, top: 8, bottom: 8 })
                    .show(ui, |ui| {
                        ui.set_min_height(row_h - 16.0);
                        ui.horizontal_centered(|ui| {
                            ui.add(egui::Image::new((self.tex.head.id(), Vec2::splat(40.0))).corner_radius(4));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(RichText::new("PSEUDO").size(11.0).color(FAINT));
                                let r = ui.add(
                                    egui::TextEdit::singleline(&mut self.name_edit)
                                        .char_limit(16)
                                        .hint_text("3 à 16 caractères")
                                        .desired_width(170.0)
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
            ui.add_space(10.0);
            match config::validate_username(self.name_edit.trim()) {
                Err(e) => {
                    ui.label(RichText::new(e).size(13.0).color(ERR));
                }
                Ok(()) => match blocker.filter(|_| self.running.is_none()) {
                    Some(why) => {
                        ui.label(RichText::new(why).size(13.0).color(WARN));
                    }
                    None => {
                        ui.label(RichText::new("Ouvre le jeu sur l'écran titre : solo, multijoueur, options.").size(13.0).color(FAINT));
                    }
                },
            }
            ui.add_space(6.0);
            self.game_status(ui);
        });
    }

    /// Encadré d'état du jeu (en cours, dernière sortie, erreurs, exécutable).
    fn game_status(&mut self, ui: &mut Ui) {
        if let Some(r) = &self.running {
            let (label, pid, dur) = (r.label.clone(), r.child.id(), r.started.elapsed());
            banner(ui, OK, |ui| {
                ui.horizontal(|ui| {
                    dot(ui, OK);
                    ui.label(RichText::new(format!("En cours : {label} — processus {pid}, depuis {}", fmt_dur(dur))).color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(danger_button("Forcer l'arrêt")).clicked() {
                            self.kill();
                        }
                        if ui.button("Voir le journal").clicked() {
                            self.page = Page::Log;
                        }
                    });
                });
            });
        } else if let Some(m) = &self.last_exit {
            let (ok, text) = (m.ok, m.text.clone());
            banner(ui, if ok { BORDER } else { ERR }, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(text).color(if ok { MUTED } else { ERR }));
                    if !ok {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Voir le journal").clicked() {
                                self.page = Page::Log;
                            }
                        });
                    }
                });
            });
        }
        if let Some(e) = &self.launch_error {
            let e = e.clone();
            banner(ui, ERR, |ui| {
                ui.label(RichText::new(e).color(ERR));
            });
        }
        match &self.exe {
            Some(_) => {}
            None => {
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
        let mut action = None;
        ui.horizontal(|ui| {
            ui.heading("Serveurs");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Actualiser").on_hover_text("Relire servers.json et tester les serveurs").clicked() {
                    action = Some(SrvAction::Refresh);
                }
            });
        });
        ui.label(
            RichText::new(format!(
                "Liste partagée avec le menu Multijoueur du jeu ({}). L'état indique si le port du serveur répond.",
                self.servers_path().display()
            ))
            .color(MUTED),
        );
        ui.add_space(4.0);
        if self.servers.is_empty() {
            card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Aucun serveur enregistré").font(theme::heading(18.0)));
                    ui.label(
                        RichText::new(format!(
                            "Ajoutez l'adresse d'un serveur Ferrocube avec le formulaire ci-dessous, ou hébergez le vôtre avec ferrocube-server (port {} par défaut).",
                            config::DEFAULT_PORT
                        ))
                        .color(MUTED),
                    );
                    ui.add_space(8.0);
                });
            });
        }
        let blocked = self.blocker().is_some();
        for (i, s) in self.servers.iter().enumerate() {
            Frame::new()
                .fill(if self.form.editing.as_ref() == Some(s) { CARD_HI } else { CARD })
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(10)
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(RichText::new(&s.name).font(theme::heading(16.0)).color(TEXT));
                            ui.label(RichText::new(&s.address).monospace().color(MUTED));
                        });
                        ui.add_space(12.0);
                        reach_badge(ui, self.reach.get(i));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let confirm = self.confirm_delete == Some(i);
                            let del = if confirm { danger_button("Confirmer la suppression") } else { egui::Button::new("Supprimer") };
                            if ui.add(del).clicked() {
                                action = Some(SrvAction::Delete(i));
                            }
                            if ui.button("Modifier").clicked() {
                                action = Some(SrvAction::Edit(i));
                            }
                            if primary_button(ui, "Jouer", !blocked, Vec2::new(90.0, 32.0)).clicked() {
                                action = Some(SrvAction::Join(i));
                            }
                        });
                    });
                });
        }
        ui.add_space(6.0);
        card(ui, |ui| {
            let title = match &self.form.editing {
                Some(e) => format!("Modifier « {} »", e.name),
                None => "Ajouter un serveur".into(),
            };
            ui.label(RichText::new(title).font(theme::heading(17.0)));
            egui::Grid::new("server-form").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                ui.label(RichText::new("Nom").color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.name)
                        .hint_text("Serveur Ferrocube")
                        .desired_width(320.0)
                        .margin(Margin::symmetric(8, 6)),
                );
                ui.end_row();
                ui.label(RichText::new("Adresse").color(MUTED));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.form.address)
                        .hint_text(format!("hôte ou hôte:port (défaut {})", config::DEFAULT_PORT))
                        .desired_width(320.0)
                        .margin(Margin::symmetric(8, 6)),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    action = Some(SrvAction::Save);
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                let label = if self.form.editing.is_some() { "Enregistrer" } else { "Ajouter" };
                if ui.add(egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(ACCENT)).clicked() {
                    action = Some(SrvAction::Save);
                }
                if (self.form.editing.is_some() || !self.form.name.is_empty() || !self.form.address.is_empty())
                    && ui.button("Annuler").clicked()
                {
                    action = Some(SrvAction::Cancel);
                }
            });
            show_msg(ui, &self.srv_msg);
        });

        let ctx = ui.ctx().clone();
        match action {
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
        ui.heading("Compte");
        ui.label(
            RichText::new(
                "Chaque serveur garde ses propres comptes (il n'y a pas de compte central). Créez votre compte ici avant de rejoindre, ou vérifiez votre mot de passe : le launcher le transmet ensuite au jeu.",
            )
            .color(MUTED),
        );
        ui.add_space(4.0);
        if !self.username_ok() {
            banner(ui, WARN, |ui| {
                ui.label(RichText::new("Choisissez d'abord votre pseudo dans la page Jouer.").color(WARN));
            });
            return;
        }
        if self.servers.is_empty() {
            banner(ui, WARN, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Aucun serveur enregistré.").color(WARN));
                    if ui.button("Ajouter un serveur").clicked() {
                        self.page = Page::Servers;
                    }
                });
            });
            return;
        }
        let i = self.home_server.min(self.servers.len() - 1);
        let address = self.servers[i].address.clone();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new((self.tex.head.id(), Vec2::splat(40.0))));
                ui.vertical(|ui| {
                    ui.label(RichText::new(&self.cfg.username).font(theme::heading(19.0)));
                    ui.label(RichText::new("Pseudo du compte").small().color(FAINT));
                });
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("Serveur").small().color(MUTED));
                    egui::ComboBox::from_id_salt("account-server").width(320.0).selected_text(self.servers[i].name.clone()).show_ui(
                        ui,
                        |ui| {
                            for (j, s) in self.servers.iter().enumerate() {
                                ui.selectable_value(&mut self.home_server, j, format!("{} — {}", s.name, s.address));
                            }
                        },
                    );
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(address.clone()).small().monospace().color(FAINT));
                        reach_badge(ui, self.reach.get(i));
                    });
                });
            });
        });
        let f = &mut self.account;
        let send = card(ui, |ui| {
            ui.horizontal(|ui| {
                for (label, tab) in [
                    ("Créer un compte", AccountTab::Create),
                    ("Se connecter", AccountTab::Login),
                    ("Changer le mot de passe", AccountTab::Change),
                ] {
                    if ui.selectable_label(f.tab == tab, RichText::new(label).font(theme::heading(15.0))).clicked() && f.tab != tab {
                        f.tab = tab;
                        f.msg = None;
                    }
                }
            });
            ui.add_space(8.0);
            let field = |ui: &mut Ui, label: &str, value: &mut String| {
                ui.label(RichText::new(label).color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(value)
                        .password(true)
                        .char_limit(MAX_PASSWORD)
                        .desired_width(320.0)
                        .margin(Margin::symmetric(10, 7)),
                );
            };
            let pw_len = f.password.chars().count();
            let problem = match f.tab {
                AccountTab::Create => {
                    field(ui, "Mot de passe", &mut f.password);
                    field(ui, "Confirmer le mot de passe", &mut f.confirm);
                    if pw_len < MIN_PASSWORD {
                        Some(format!("Au moins {MIN_PASSWORD} caractères."))
                    } else if f.password != f.confirm {
                        Some("Les deux mots de passe sont différents.".into())
                    } else {
                        None
                    }
                }
                AccountTab::Login => {
                    field(ui, "Mot de passe", &mut f.password);
                    (pw_len < MIN_PASSWORD).then(|| format!("Au moins {MIN_PASSWORD} caractères."))
                }
                AccountTab::Change => {
                    field(ui, "Mot de passe actuel", &mut f.password);
                    field(ui, "Nouveau mot de passe", &mut f.new_password);
                    field(ui, "Confirmer le nouveau mot de passe", &mut f.confirm);
                    if pw_len < MIN_PASSWORD || f.new_password.chars().count() < MIN_PASSWORD {
                        Some(format!("Au moins {MIN_PASSWORD} caractères."))
                    } else if f.new_password != f.confirm {
                        Some("Les deux nouveaux mots de passe sont différents.".into())
                    } else {
                        None
                    }
                }
            };
            ui.add_space(4.0);
            ui.checkbox(&mut f.remember, "Retenir le mot de passe sur cet ordinateur");
            ui.label(
                RichText::new("Il est alors enregistré en clair dans launcher.json. Sinon, il est oublié à la fermeture du launcher.")
                    .small()
                    .color(FAINT),
            );
            ui.add_space(6.0);
            let label = match f.tab {
                AccountTab::Create => "Créer le compte",
                AccountTab::Login => "Se connecter",
                AccountTab::Change => "Changer le mot de passe",
            };
            let can = problem.is_none() && !f.busy;
            let mut send = false;
            ui.horizontal(|ui| {
                if primary_button(ui, label, can, Vec2::new(240.0, 40.0)).clicked() {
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
            send
        });
        if send {
            self.send_account_request(&ctx, address.clone());
        }
        let key = config::password_key(&self.cfg.username, &address);
        if self.cfg.saved_passwords.contains_key(&key) {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Un mot de passe est retenu pour ce serveur.").small().color(MUTED));
                if ui.button("L'oublier").clicked() {
                    self.cfg.saved_passwords.remove(&key);
                    self.session_passwords.remove(&key);
                    self.save_cfg();
                }
            });
        }
        ui.label(
            RichText::new("Le mot de passe circule sans chiffrement entre le jeu et le serveur : n'utilisez pas celui d'un autre compte.")
                .small()
                .color(FAINT),
        );
    }

    fn page_skin(&mut self, ui: &mut Ui) {
        ui.heading("Skin");
        ui.label(RichText::new("Votre apparence en jeu. Elle est envoyée aux serveurs quand vous vous connectez.").color(MUTED));
        ui.add_space(4.0);
        let ctx = ui.ctx().clone();
        card(ui, |ui| {
            ui.horizontal_top(|ui| {
                let k = pixel_scale(ui, 9.0);
                Frame::new()
                    .fill(FIELD)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(36, 20))
                    .show(ui, |ui| {
                        ui.add(egui::Image::new((self.tex.front.id(), Vec2::new(16.0 * k, 32.0 * k))));
                    });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    let skin_path = self.game_dir().join("skin.png");
                    if self.skin_custom {
                        ui.label(RichText::new("Skin personnalisée").font(theme::heading(19.0)));
                        ui.label(RichText::new(skin_path.display().to_string()).small().color(FAINT));
                    } else {
                        ui.label(RichText::new("Skin par défaut du jeu").font(theme::heading(19.0)));
                        ui.label(RichText::new("Aucune skin.png dans le dossier du jeu.").small().color(FAINT));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let k2 = pixel_scale(ui, 2.0);
                        Frame::new().fill(FIELD).corner_radius(4).inner_margin(Margin::same(6)).show(ui, |ui| {
                            ui.add(egui::Image::new((self.tex.raw.id(), Vec2::splat(64.0 * k2))));
                        });
                        ui.label(RichText::new("Texture 64x64").small().color(FAINT));
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new("Choisir une image PNG…").color(Color32::WHITE)).fill(ACCENT)).clicked()
                        {
                            self.pick_skin(&ctx);
                        }
                        if ui.add_enabled(self.skin_custom, egui::Button::new("Revenir à la skin par défaut")).clicked() {
                            let dir = self.game_dir();
                            self.skin_msg = match config::backup_skin(&dir).and_then(|_| std::fs::remove_file(dir.join("skin.png"))) {
                                Ok(()) => Msg::ok("Skin par défaut rétablie (l'ancienne est gardée dans skin-precedente.png)."),
                                Err(e) => Msg::err(format!("Impossible de retirer skin.png : {e}")),
                            };
                            self.reload_skin(&ctx);
                        }
                    });
                    show_msg(ui, &self.skin_msg);
                    ui.add_space(8.0);
                    ui.label(RichText::new("Format accepté").font(theme::heading(15.0)).color(MUTED));
                    for line in [
                        "Image PNG de 64x64 pixels exactement (format à deux calques).",
                        "32 Kio au plus : c'est la limite acceptée par les serveurs.",
                        "Copiée en skin.png dans le dossier du jeu ; l'ancienne est conservée.",
                        "Prise en compte au prochain lancement du jeu.",
                    ] {
                        ui.label(RichText::new(format!("·  {line}")).color(MUTED));
                    }
                });
            });
        });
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
        ui.heading("Options");
        ui.add_space(4.0);
        let ctx = ui.ctx().clone();
        card(ui, |ui| {
            ui.label(RichText::new("Mises à jour").font(theme::heading(17.0)));
            let (c, status) = match &self.update {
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
            let how = match self.update_kind {
                InstallKind::Installed => {
                    "Le launcher cherche les nouvelles versions sur GitHub au démarrage et télécharge l'installateur en arrière-plan ; « Installer » le lance (empreinte vérifiée) puis rouvre le launcher."
                }
                InstallKind::Portable => "Version portable (ZIP) : une nouvelle version est signalée, « Télécharger » ouvre sa page.",
                InstallKind::Dev => "Compilé depuis les sources : pas de mise à jour automatique (git pull puis cargo build).",
            };
            ui.label(RichText::new(how).small().color(MUTED));
            ui.horizontal(|ui| {
                let mut check = !self.cfg.skip_update_check;
                if ui.checkbox(&mut check, "Rechercher les mises à jour au démarrage").changed() {
                    self.cfg.skip_update_check = !check;
                    self.save_cfg();
                }
                let busy = matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. });
                if ui.add_enabled(!busy, egui::Button::new("Rechercher maintenant")).clicked() {
                    self.check_updates(&ctx);
                }
            });
        });
        card(ui, |ui| {
            ui.label(RichText::new("Dossier du jeu").font(theme::heading(17.0)));
            ui.label(RichText::new(self.game_dir().display().to_string()).monospace().color(TEXT));
            ui.label(
                RichText::new(format!(
                    "Mondes, options.json, servers.json et skin.png. Par défaut : {}",
                    config::default_game_dir().display()
                ))
                .small()
                .color(MUTED),
            );
            if self.cli_game_dir.is_some() {
                ui.label(RichText::new("Imposé par --game-dir pour cette session.").small().color(WARN));
            }
            ui.horizontal(|ui| {
                if ui.button("Parcourir…").clicked() {
                    if let Some(d) =
                        rfd::FileDialog::new().set_title("Dossier du jeu Ferrocube").set_directory(self.game_dir()).pick_folder()
                    {
                        self.set_game_dir(&ctx, Some(d));
                    }
                }
                if ui.button("Ouvrir le dossier").clicked() {
                    let dir = self.game_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(e) = open_folder(&dir) {
                        self.options_msg = Msg::err(format!("Ouverture du dossier impossible : {e}"));
                    }
                }
                if ui.add_enabled(self.cfg.game_dir.is_some(), egui::Button::new("Par défaut")).clicked() {
                    self.set_game_dir(&ctx, None);
                }
            });
        });
        card(ui, |ui| {
            ui.label(RichText::new("Exécutable du jeu").font(theme::heading(17.0)));
            match &self.exe {
                Some(p) => {
                    ui.label(RichText::new(p.display().to_string()).monospace().color(TEXT));
                }
                None => {
                    ui.label(RichText::new(format!("{} introuvable.", game::EXE_NAME)).color(ERR));
                }
            }
            let mode = if self.cfg.game_exe.is_some() {
                "Choisi manuellement."
            } else {
                "Détection automatique : à côté du launcher, puis target/release et target/debug."
            };
            ui.label(RichText::new(mode).small().color(MUTED));
            ui.horizontal(|ui| {
                if ui.button("Parcourir…").clicked() {
                    self.pick_exe();
                }
                if ui.add_enabled(self.cfg.game_exe.is_some(), egui::Button::new("Détection automatique")).clicked() {
                    self.cfg.game_exe = None;
                    self.save_cfg();
                    self.exe = game::detect(None);
                }
                if ui.button("Rechercher à nouveau").clicked() {
                    self.exe = game::detect(self.cfg.game_exe.as_deref());
                }
            });
            egui::CollapsingHeader::new(RichText::new("Emplacements examinés").color(MUTED)).show(ui, |ui| {
                for p in game::candidates() {
                    let found = p.is_file();
                    ui.horizontal(|ui| {
                        dot(ui, if found { OK } else { FAINT });
                        ui.label(RichText::new(p.display().to_string()).small().monospace().color(if found { TEXT } else { FAINT }));
                    });
                }
            });
        });
        card(ui, |ui| {
            ui.label(RichText::new("Lancement").font(theme::heading(17.0)));
            ui.label(RichText::new("Arguments supplémentaires").color(MUTED));
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.cfg.extra_args)
                    .hint_text("ex. --width 1280 --height 720")
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace)
                    .margin(Margin::symmetric(8, 6)),
            );
            if r.lost_focus() || (r.changed() && !r.has_focus()) {
                self.save_cfg();
            }
            if let Some(exe) = &self.exe {
                let spec = LaunchSpec {
                    exe: exe.clone(),
                    game_dir: self.game_dir(),
                    username: self.cfg.username.clone(),
                    connect: None,
                    extra: game::split_args(&self.cfg.extra_args),
                    password: None,
                };
                ui.label(RichText::new("Commande lancée en solo :").small().color(MUTED));
                Frame::new().fill(FIELD).corner_radius(6).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(spec.display()).small().monospace().color(TEXT));
                });
            }
            if ui.checkbox(&mut self.cfg.minimize_on_launch, "Réduire le launcher pendant la partie").changed() {
                self.save_cfg();
            }
            ui.label(RichText::new("Le jeu est natif (Rust) : aucun réglage de mémoire Java n'est nécessaire.").small().color(FAINT));
        });
        show_msg(ui, &self.options_msg);
        ui.label(RichText::new(format!("Réglages du launcher : {}", self.cfg_path.display())).small().color(FAINT));
    }

    fn page_log(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading("Journal");
            ui.add_space(8.0);
            if let Some(r) = &self.running {
                dot(ui, OK);
                ui.label(RichText::new(format!("{} — en cours depuis {}", r.label, fmt_dur(r.started.elapsed()))).color(MUTED));
            } else if let Some(m) = &self.last_exit {
                ui.label(RichText::new(&m.text).color(if m.ok { MUTED } else { ERR }));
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
        ui.label(RichText::new("Sortie standard et erreurs du jeu lancé depuis le launcher.").color(MUTED));
        Frame::new().fill(FIELD).stroke(Stroke::new(1.0_f32, BORDER)).corner_radius(8).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ui.available_height());
            if self.log.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("Aucune sortie pour l'instant.\nLancez une partie : ce que le jeu écrit s'affichera ici.")
                            .color(FAINT),
                    );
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
        });
    }
}

impl eframe::App for Launcher {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.automation(ctx);
        self.close_guard(ctx);
        // Accueil : image sur toute la fenêtre, panneaux transparents par-dessus. Animations seulement sans
        // partie en cours (le launcher ne doit pas prendre le GPU au jeu), à 30 images/s au plus.
        let home = self.page == Page::Play;
        let t = if self.running.is_none() { self.started.elapsed().as_secs_f32() } else { 60.0 };
        if home {
            if self.running.is_none() {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
            self.paint_home_background(ctx, t, ease_out((t / 0.9).min(1.0)));
        }
        let bar = if home {
            Frame::new().inner_margin(Margin::symmetric(28, 0))
        } else {
            Frame::new().fill(SIDEBAR).inner_margin(Margin::symmetric(28, 0)).stroke(Stroke::new(1.0_f32, BORDER))
        };
        self.update_toast(ctx);
        egui::TopBottomPanel::top("nav").exact_height(64.0).show_separator_line(false).frame(bar).show(ctx, |ui| self.topbar(ui));
        let page_frame = if home { Frame::new() } else { Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(56, 26)) };
        egui::CentralPanel::default().frame(page_frame).show(ctx, |ui| {
            if home {
                self.page_play(ui, t);
                return;
            }
            if self.page == Page::Log {
                self.page_log(ui);
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(860.0));
                match self.page {
                    Page::Play => {}
                    Page::Account => self.page_account(ui),
                    Page::Servers => self.page_servers(ui),
                    Page::Skin => self.page_skin(ui),
                    Page::Options => self.page_options(ui),
                    Page::Log => {}
                }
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

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(10)
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn banner(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(CARD).stroke(Stroke::new(1.0_f32, color)).corner_radius(8).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
}

fn show_msg(ui: &mut Ui, m: &Option<Msg>) {
    if let Some(m) = m {
        ui.label(RichText::new(&m.text).color(if m.ok { OK } else { ERR }));
    }
}

fn primary_button(ui: &mut Ui, text: &str, enabled: bool, size: Vec2) -> egui::Response {
    let b = egui::Button::new(RichText::new(text).font(theme::heading(if size.y > 40.0 { 18.0 } else { 15.0 })).color(Color32::WHITE))
        .fill(if enabled { ACCENT } else { hex(0x3A3F47) })
        .stroke(Stroke::NONE)
        .min_size(size)
        .corner_radius(8);
    ui.add_enabled(enabled, b).on_hover_cursor(egui::CursorIcon::PointingHand)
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
        Some(Reach::Up(d)) => (OK, format!("Joignable · {} ms", d.as_millis())),
        Some(Reach::Down(why)) => (ERR, format!("Hors ligne ({why})")),
        _ => (FAINT, "Test…".to_string()),
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        dot(ui, c);
        ui.label(RichText::new(t).small().color(MUTED));
    });
}

/// Onglet de la barre du haut : soulignement d'accent animé, texte qui s'éclaire au survol.
fn nav_tab(ui: &mut Ui, label: &str, active: bool, badge: Option<Color32>) -> egui::Response {
    let font = theme::heading(14.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), TEXT);
    let size = Vec2::new(galley.size().x + 28.0, ui.available_height().max(40.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hot = ui.ctx().animate_bool_with_time(resp.id.with("survol"), resp.hovered(), 0.12);
    let on = ui.ctx().animate_bool_with_time(resp.id.with("actif"), active, 0.2);
    let p = ui.painter();
    let color = lerp_color(lerp_color(MUTED, TEXT, hot), Color32::WHITE, on);
    p.text(rect.center(), Align2::CENTER_CENTER, label, font, color);
    let line = (galley.size().x + 8.0) * on.max(hot * 0.35);
    if line > 0.5 {
        let c = if on > 0.0 { ACCENT } else { Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 60) };
        p.rect_filled(Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 3.0), Vec2::new(line, 3.0)), CornerRadius::same(2), c);
    }
    if let Some(c) = badge {
        p.circle_filled(pos2(rect.right() - 9.0, rect.center().y - 9.0), 3.5, c);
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
