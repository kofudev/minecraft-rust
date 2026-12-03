//! Multijoueur (`MultiplayerScreen`) : liste persistée `servers.json`, ajout/modification/
//! suppression, connexion directe, écran de connexion.
use super::worlds::{draw_list_frame, draw_scrollbar};
use super::{background, Action, Confirm, Cx, Screen};
use crate::gui::widgets::{Event, KeyInput, TextField, Widgets};
use crate::gui::Ui;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerEntry {
    pub name: String,
    pub address: String,
}

pub fn load_servers(path: &Path) -> Vec<ServerEntry> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<ServerEntry>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .take(1000)
        .collect()
}

pub fn save_servers(path: &Path, list: &[ServerEntry]) {
    if let Ok(s) = serde_json::to_string_pretty(list) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

const JOIN: u32 = 0;
const DIRECT: u32 = 1;
const ADD: u32 = 2;
const EDIT: u32 = 3;
const DELETE: u32 = 4;
const REFRESH: u32 = 5;
const CANCEL: u32 = 6;
const ROW_H: i32 = 36;

/// Résultat du ping d'un serveur de la liste (`ServerPinger`).
#[derive(Clone, Debug)]
enum Ping {
    Pending,
    Ok(voxel_net::status::ServerStatus, u32),
    Err(String),
}

/// Lance le ping de chaque adresse en arrière-plan (3 s au plus) ; résultats (index, adresse, ping).
fn ping_all(servers: &[ServerEntry]) -> crossbeam_channel::Receiver<(usize, String, Ping)> {
    let (tx, rx) = crossbeam_channel::unbounded();
    for (i, s) in servers.iter().enumerate().take(64) {
        let (tx, addr) = (tx.clone(), s.address.clone());
        let _ = std::thread::Builder::new().name("ping-serveur".into()).spawn(move || {
            let res = match crate::bridge::parse_address(&addr) {
                Ok((host, port)) => match voxel_net::status::query_status((host.as_str(), port), std::time::Duration::from_secs(3)) {
                    Ok((st, ms)) => Ping::Ok(st, ms),
                    // Réponse illisible : serveur Ferrocube trop ancien (sans ping de statut) ou autre service.
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData || e.kind() == std::io::ErrorKind::UnexpectedEof => {
                        Ping::Err("Version incompatible (serveur plus ancien) ou autre service".into())
                    }
                    Err(_) => Ping::Err("Impossible de joindre le serveur".into()),
                },
                Err(e) => Ping::Err(e),
            };
            let _ = tx.send((i, addr, res));
        });
    }
    rx
}

pub struct ServerList {
    w: Widgets,
    servers: Vec<ServerEntry>,
    selected: Option<usize>,
    scroll: i32,
    size: (i32, i32),
    last_click: (u64, Option<usize>),
    pings: Vec<Ping>,
    ping_rx: Option<crossbeam_channel::Receiver<(usize, String, Ping)>>,
}

impl ServerList {
    pub fn new(cx: &mut Cx) -> Self {
        ServerList {
            w: Widgets::default(),
            servers: load_servers(&cx.paths.servers()),
            selected: None,
            scroll: 0,
            size: (0, 0),
            last_click: (0, None),
            pings: Vec::new(),
            ping_rx: None,
        }
    }
    fn refresh_pings(&mut self) {
        self.pings = vec![Ping::Pending; self.servers.len()];
        self.ping_rx = Some(ping_all(&self.servers));
    }
    fn update(&mut self) {
        let sel = self.selected.is_some();
        for id in [JOIN, EDIT, DELETE] {
            self.w.set_active(id, sel);
        }
    }
    fn join(&self) -> Action {
        match self.selected.and_then(|i| self.servers.get(i)) {
            Some(s) => Action::Connect(s.address.clone()),
            None => Action::None,
        }
    }
}

impl Screen for ServerList {
    fn name(&self) -> &'static str {
        "multiplayer"
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        self.size = (w, h);
        let fresh = load_servers(&cx.paths.servers());
        if fresh != self.servers || self.ping_rx.is_none() {
            self.servers = fresh;
            self.refresh_pings();
        }
        if self.selected.map(|i| i >= self.servers.len()).unwrap_or(false) {
            self.selected = None;
        }
        self.w.clear();
        self.w.button(JOIN, w / 2 - 154, h - 52, 100, 20, "Rejoindre");
        self.w.button(DIRECT, w / 2 - 50, h - 52, 100, 20, "Connexion directe");
        self.w.button(ADD, w / 2 + 54, h - 52, 100, 20, "Ajouter");
        self.w.button(EDIT, w / 2 - 154, h - 28, 70, 20, "Modifier");
        self.w.button(DELETE, w / 2 - 74, h - 28, 70, 20, "Supprimer");
        self.w.button(REFRESH, w / 2 + 4, h - 28, 70, 20, "Actualiser");
        self.w.button(CANCEL, w / 2 + 80, h - 28, 75, 20, "Annuler");
        self.update();
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        false
    }
    fn render(&mut self, ui: &mut Ui, _cx: &mut Cx) {
        let (w, h) = (ui.w(), ui.h());
        let (top, bottom) = (32, h - 64);
        if let Some(rx) = &self.ping_rx {
            while let Ok((i, addr, p)) = rx.try_recv() {
                // Ignore un résultat périmé (liste modifiée entre-temps).
                if self.servers.get(i).map(|s| s.address == addr).unwrap_or(false) {
                    if let Some(slot) = self.pings.get_mut(i) {
                        *slot = p;
                    }
                }
            }
        }
        draw_list_frame(ui, top, bottom, self.scroll);
        let x = w / 2 - 152;
        ui.d.push_scissor(0, top, w, bottom);
        for (i, s) in self.servers.iter().enumerate() {
            let y = top + 4 + i as i32 * ROW_H - self.scroll;
            if y + ROW_H < top || y > bottom {
                continue;
            }
            if self.selected == Some(i) {
                ui.fill(x - 2, y - 2, x + 304, y + ROW_H - 2, 0xFFFF_FFFF);
                ui.fill(x - 1, y - 1, x + 303, y + ROW_H - 3, 0xFF00_0000);
            }
            if ui.assets.textures.contains_key("misc/unknown_server") {
                let t = ui.tex("misc/unknown_server");
                ui.d.blit_sized(t, x as f32, y as f32, 0.0, 0.0, 32.0, 32.0, 32.0, 32.0, [255; 4]);
            } else {
                ui.fill(x, y, x + 32, y + 32, 0xFF20_2020);
            }
            ui.text_flat(&s.name, x + 35, y + 1, 0xFFFF_FFFF);
            // Ligne 2 : message du jour ; à droite : joueurs et latence (`ServerListEntryNormal`).
            match self.pings.get(i).unwrap_or(&Ping::Pending) {
                Ping::Pending => {
                    ui.text_flat("Recherche du serveur...", x + 35, y + 12, 0xFF80_8080);
                }
                Ping::Err(e) => {
                    ui.text_flat(&format!("§4{e}"), x + 35, y + 12, 0xFFFF_FFFF);
                    ui.text_flat("§4x", x + 291, y + 1, 0xFFFF_FFFF);
                }
                Ping::Ok(st, ms) => {
                    let compatible = st.protocol == voxel_net::PROTOCOL_VERSION;
                    let motd: String = st.motd.chars().take(60).collect();
                    ui.text_flat(&motd, x + 35, y + 12, 0xFF80_8080);
                    if !compatible {
                        let v = format!("§cVersion incompatible : {}", st.version);
                        ui.text_flat(&v, x + 35, y + 23, 0xFFFF_FFFF);
                    } else if st.password {
                        ui.text_flat("§8Compte avec mot de passe", x + 35, y + 23, 0xFFFF_FFFF);
                    }
                    let count = format!("§7{}§8/§7{}", st.online, st.max);
                    let cw = ui.width(&count);
                    ui.text_flat(&count, x + 300 - cw - 15, y + 1, 0xFFFF_FFFF);
                    let bars = if !compatible {
                        0
                    } else if *ms < 150 {
                        5
                    } else if *ms < 300 {
                        4
                    } else if *ms < 600 {
                        3
                    } else if *ms < 1000 {
                        2
                    } else {
                        1
                    };
                    for b in 0..5 {
                        let bx = x + 289 + b * 2;
                        let col = if b < bars { 0xFF20_E020 } else { 0xFF30_3030 };
                        ui.fill(bx, y + 8 - (2 + b), bx + 1, y + 8, col);
                    }
                }
            }
        }
        ui.d.pop_scissor();
        draw_scrollbar(ui, w / 2 + 156, top, bottom, self.scroll, self.servers.len() as i32 * ROW_H + 4);
        if self.servers.is_empty() {
            ui.centered("Aucun serveur enregistré", w / 2, top + 20, 0xFF80_8080);
        }
        ui.centered("Jouer en multijoueur", w / 2, 20, 0xFFFFFF);
        self.w.render(ui);
    }
    fn mouse_down(&mut self, cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        let (w, h) = self.size;
        if (32..h - 64).contains(&y) && x >= w / 2 - 154 && x < w / 2 + 154 && button == 0 {
            let row = (y - 36 + self.scroll) / ROW_H;
            if row >= 0 && (row as usize) < self.servers.len() {
                let i = row as usize;
                let double = self.last_click.1 == Some(i) && cx.ticks.saturating_sub(self.last_click.0) <= 5;
                self.last_click = (cx.ticks, Some(i));
                self.selected = Some(i);
                self.update();
                if double {
                    cx.click_sound();
                    return self.join();
                }
            }
            return Action::None;
        }
        match self.w.mouse_down(x, y, button) {
            Some(e) => {
                cx.click_sound();
                self.on_widget(cx, e)
            }
            None => Action::None,
        }
    }
    fn scroll(&mut self, _cx: &mut Cx, _x: i32, _y: i32, delta: f64) -> Action {
        let max = (self.servers.len() as i32 * ROW_H + 4 - (self.size.1 - 96)).max(0);
        self.scroll = (self.scroll - (delta * 18.0) as i32).clamp(0, max);
        Action::None
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        let path = cx.paths.servers();
        match ev {
            Event::Click(JOIN) => self.join(),
            Event::Click(DIRECT) => Action::Push(Box::new(EditServer::direct(&cx.settings.last_server))),
            Event::Click(ADD) => {
                Action::Push(Box::new(EditServer::new(None, ServerEntry { name: "Serveur Ferrocube".into(), address: String::new() })))
            }
            Event::Click(EDIT) => match self.selected.and_then(|i| self.servers.get(i).cloned().map(|s| (i, s))) {
                Some((i, s)) => Action::Push(Box::new(EditServer::new(Some(i), s))),
                None => Action::None,
            },
            Event::Click(DELETE) => {
                let Some(i) = self.selected else { return Action::None };
                let Some(s) = self.servers.get(i).cloned() else { return Action::None };
                Action::Push(Box::new(Confirm::new(
                    "Êtes-vous sûr de vouloir retirer ce serveur ?",
                    &format!("« {} » sera perdu à jamais ! (Très longtemps !)", s.name),
                    "Supprimer",
                    "Annuler",
                    move || {
                        let mut list = load_servers(&path);
                        if i < list.len() && list[i] == s {
                            list.remove(i);
                            save_servers(&path, &list);
                        }
                        Action::Pop
                    },
                )))
            }
            Event::Click(REFRESH) => {
                self.servers = load_servers(&path);
                self.refresh_pings();
                self.selected = None;
                self.update();
                Action::None
            }
            Event::Click(CANCEL) => Action::Pop,
            _ => Action::None,
        }
    }
    fn key(&mut self, cx: &mut Cx, k: &KeyInput) -> Action {
        use winit::keyboard::KeyCode;
        let n = self.servers.len();
        match k.code {
            KeyCode::Escape => Action::Pop,
            KeyCode::ArrowDown if n > 0 => {
                self.selected = Some(self.selected.map(|s| (s + 1).min(n - 1)).unwrap_or(0));
                self.update();
                Action::None
            }
            KeyCode::ArrowUp if n > 0 => {
                self.selected = Some(self.selected.map(|s| s.saturating_sub(1)).unwrap_or(0));
                self.update();
                Action::None
            }
            KeyCode::Enter | KeyCode::NumpadEnter if self.selected.is_some() && self.w.focused_id().is_none() => self.join(),
            _ => match self.w.key(k) {
                Some(e) => {
                    cx.click_sound();
                    self.on_widget(cx, e)
                }
                None => Action::None,
            },
        }
    }
}

/// Ajout/modification d'un serveur (`AddServerScreen`) ou connexion directe (`DirectConnectScreen`).
pub struct EditServer {
    index: Option<usize>,
    entry: ServerEntry,
    direct: bool,
    w: Widgets,
}

const F_NAME: u32 = 10;
const F_ADDR: u32 = 11;
const OK: u32 = 12;
const BACK: u32 = 13;

impl EditServer {
    pub fn new(index: Option<usize>, entry: ServerEntry) -> Self {
        EditServer { index, entry, direct: false, w: Widgets::default() }
    }
    pub fn direct(last: &str) -> Self {
        EditServer { index: None, entry: ServerEntry { name: String::new(), address: last.into() }, direct: true, w: Widgets::default() }
    }
    fn valid(&self) -> bool {
        crate::bridge::parse_address(&self.w.text(F_ADDR)).is_ok() && (self.direct || !self.w.text(F_NAME).trim().is_empty())
    }
    fn submit(&mut self, cx: &mut Cx) -> Action {
        if !self.valid() {
            return Action::None;
        }
        let addr = self.w.text(F_ADDR).trim().to_string();
        if self.direct {
            cx.settings.last_server = addr.clone();
            return Action::Many(vec![Action::SettingsChanged, Action::Pop, Action::Connect(addr)]);
        }
        let path = cx.paths.servers();
        let mut list = load_servers(&path);
        let e = ServerEntry { name: self.w.text(F_NAME).trim().to_string(), address: addr };
        match self.index {
            Some(i) if i < list.len() => list[i] = e,
            _ => list.push(e),
        }
        save_servers(&path, &list);
        Action::Pop
    }
}

impl Screen for EditServer {
    fn name(&self) -> &'static str {
        if self.direct {
            "direct_connect"
        } else {
            "edit_server"
        }
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        if self.direct {
            self.w.field(F_ADDR, w / 2 - 100, 116, 200, 20, TextField::new(&self.entry.address, 128));
            self.w.button(OK, w / 2 - 100, h / 4 + 108, 200, 20, "Rejoindre le serveur");
            self.w.button(BACK, w / 2 - 100, h / 4 + 132, 200, 20, "Annuler");
            self.w.set_focus(F_ADDR);
        } else {
            self.w.field(F_NAME, w / 2 - 100, 66, 200, 20, TextField::new(&self.entry.name, 32));
            self.w.field(F_ADDR, w / 2 - 100, 106, 200, 20, TextField::new(&self.entry.address, 128));
            self.w.button(OK, w / 2 - 100, h / 4 + 114, 200, 20, "Terminé");
            self.w.button(BACK, w / 2 - 100, h / 4 + 138, 200, 20, "Annuler");
            self.w.set_focus(F_NAME);
        }
        let v = self.valid();
        self.w.set_active(OK, v);
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        false
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        background(ui, cx);
        let w = ui.w();
        if self.direct {
            ui.centered("Connexion directe", w / 2, 20, 0xFFFFFF);
            ui.text("Adresse du serveur", w / 2 - 100, 100, 0xA0A0A0);
        } else {
            ui.centered("Informations du serveur", w / 2, 17, 0xFFFFFF);
            ui.text("Nom du serveur", w / 2 - 100, 53, 0xA0A0A0);
            ui.text("Adresse du serveur", w / 2 - 100, 94, 0xA0A0A0);
        }
        if let Err(e) = crate::bridge::parse_address(&self.w.text(F_ADDR)) {
            if !self.w.text(F_ADDR).is_empty() {
                ui.centered(&format!("§c{e}"), w / 2, 142, 0xFFFFFF);
            }
        }
        self.w.render(ui);
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Text(_) => {
                let v = self.valid();
                self.w.set_active(OK, v);
                Action::None
            }
            Event::Click(OK) | Event::Submit(_) => self.submit(cx),
            Event::Click(BACK) => Action::Pop,
            _ => Action::None,
        }
    }
}

/// Mot de passe du compte sur un serveur Ferrocube qui en exige un (propre à Ferrocube : pas
/// d'équivalent vanilla, les comptes Mojang n'existent pas ici). Au premier passage, le mot de passe
/// saisi crée le compte du pseudo sur ce serveur.
pub struct PasswordScreen {
    addr: String,
    user: String,
    message: String,
    w: Widgets,
}

const F_PASS: u32 = 20;
const LOGIN: u32 = 21;
const CANCEL_LOGIN: u32 = 22;

impl PasswordScreen {
    pub fn new(addr: &str, user: &str, message: &str) -> Self {
        PasswordScreen { addr: addr.into(), user: user.into(), message: message.into(), w: Widgets::default() }
    }
    fn valid(&self) -> bool {
        (4..=64).contains(&self.w.text(F_PASS).chars().count())
    }
    fn submit(&mut self) -> Action {
        if !self.valid() {
            return Action::None;
        }
        Action::Many(vec![Action::Pop, Action::Login { addr: self.addr.clone(), password: self.w.text(F_PASS) }])
    }
}

impl Screen for PasswordScreen {
    fn name(&self) -> &'static str {
        "password"
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        let old = self.w.text(F_PASS);
        self.w.clear();
        let mut f = TextField::new(&old, 64);
        f.masked = true;
        self.w.field(F_PASS, w / 2 - 100, 116, 200, 20, f);
        self.w.button(LOGIN, w / 2 - 100, h / 4 + 108, 200, 20, "Se connecter");
        self.w.button(CANCEL_LOGIN, w / 2 - 100, h / 4 + 132, 200, 20, "Annuler");
        self.w.set_focus(F_PASS);
        let v = self.valid();
        self.w.set_active(LOGIN, v);
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        false
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        background(ui, cx);
        let w = ui.w();
        ui.centered("Compte sur ce serveur", w / 2, 20, 0xFFFFFF);
        ui.centered(&format!("{} — {}", self.user, self.addr), w / 2, 40, 0xA0A0A0);
        ui.centered(&format!("§e{}", self.message), w / 2, 62, 0xFFFFFF);
        ui.centered("Première connexion : le mot de passe choisi crée votre compte.", w / 2, 80, 0xA0A0A0);
        ui.text("Mot de passe (4 à 64 caractères)", w / 2 - 100, 104, 0xA0A0A0);
        self.w.render(ui);
    }
    fn on_widget(&mut self, _cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Text(_) => {
                let v = self.valid();
                self.w.set_active(LOGIN, v);
                Action::None
            }
            Event::Click(LOGIN) | Event::Submit(_) => self.submit(),
            Event::Click(CANCEL_LOGIN) => Action::Pop,
            _ => Action::None,
        }
    }
}

/// Connexion en cours (`ConnectScreen`) : l'application remplace cet écran à l'issue.
pub struct ConnectingScreen {
    pub address: String,
    w: Widgets,
}

impl ConnectingScreen {
    pub fn new(address: &str) -> Self {
        ConnectingScreen { address: address.into(), w: Widgets::default() }
    }
}

impl Screen for ConnectingScreen {
    fn name(&self) -> &'static str {
        "connecting"
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        self.w.button(0, w / 2 - 100, h / 4 + 132, 200, 20, "Annuler");
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        false
    }
    fn render(&mut self, ui: &mut Ui, _cx: &mut Cx) {
        ui.dirt_background(0, 64);
        let (w, h) = (ui.w(), ui.h());
        ui.centered("Connexion au serveur...", w / 2, h / 2 - 50, 0xFFFFFF);
        ui.centered(&self.address.clone(), w / 2, h / 2 - 30, 0xA0A0A0);
        self.w.render(ui);
    }
    fn on_widget(&mut self, _cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(0) => Action::ToTitle,
            _ => Action::None,
        }
    }
    fn on_escape(&mut self, _cx: &mut Cx) -> Action {
        Action::ToTitle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_json_roundtrip_and_garbage() {
        let dir = std::env::temp_dir().join(format!("fc-srv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("servers.json");
        assert!(load_servers(&p).is_empty());
        let list = vec![
            ServerEntry { name: "A".into(), address: "localhost:25575".into() },
            ServerEntry { name: "B".into(), address: "10.0.0.2".into() },
        ];
        save_servers(&p, &list);
        assert_eq!(load_servers(&p), list);
        std::fs::write(&p, "{pas du json").unwrap();
        assert!(load_servers(&p).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
