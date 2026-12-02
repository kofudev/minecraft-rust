//! Écrans (menus, inventaires) : pile d'écrans, contexte, actions vers l'application.
pub mod container;
pub mod creative;
pub mod ingame;
pub mod multiplayer;
pub mod options;
pub mod title;
pub mod workstations;
pub mod worlds;

use crate::audio::Audio;
use crate::bridge::NewWorld;
use crate::game::session::Session;
use crate::gui::widgets::{Event, KeyInput, Widgets};
use crate::gui::Ui;
use crate::input::KeyBindings;
use crate::paths::GamePaths;
use crate::settings::Settings;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use voxel_assets::Assets;
use voxel_net::C2S;
use winit::keyboard::KeyCode;

/// Contexte passé aux écrans.
pub struct Cx<'a> {
    pub settings: &'a mut Settings,
    pub keys: &'a mut KeyBindings,
    pub paths: &'a GamePaths,
    pub assets: &'a Arc<Assets>,
    pub session: Option<&'a mut Session>,
    pub audio: &'a mut Audio,
    /// Caractère produit par chaque touche physique sur la disposition de l'utilisateur.
    pub layout: &'a FxHashMap<KeyCode, String>,
    pub window_px: (u32, u32),
    pub fullscreen: bool,
    /// Le serveur intégré tourne (partie solo) et peut s'ouvrir au LAN.
    pub lan_available: bool,
    pub lan_port: Option<u16>,
    pub ticks: u64,
    /// Touche Maj maintenue (clics de conteneur).
    pub shift: bool,
    /// Le fond panoramique (monde rendu hors écran) est prêt.
    pub panorama: bool,
}

impl Cx<'_> {
    pub fn click_sound(&mut self) {
        self.audio.play_ui("ui.button.click", 1.0);
    }
    pub fn in_world(&self) -> bool {
        self.session.is_some()
    }
}

/// Demande d'un écran à l'application.
pub enum Action {
    None,
    Push(Box<dyn Screen>),
    Pop,
    Replace(Box<dyn Screen>),
    /// Ferme tous les écrans (retour au jeu).
    CloseAll,
    /// Retour à l'écran titre (quitte la partie, sauvegarde en solo).
    ToTitle,
    Quit,
    PlayWorld(String),
    CreateWorld(NewWorld),
    DeleteWorld(String),
    Connect(String),
    /// Reconnexion avec le mot de passe du compte saisi (serveur qui en exige un).
    Login {
        addr: String,
        password: String,
    },
    Send(C2S),
    Respawn,
    SettingsChanged,
    ToggleFullscreen,
    OpenLan,
    Many(Vec<Action>),
}

pub trait Screen {
    /// (Re)construit la mise en page pour une taille GUI.
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32);
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx);
    fn name(&self) -> &'static str;
    fn tick(&mut self, _cx: &mut Cx) -> Action {
        if let Some(w) = self.widgets() {
            w.tick();
        }
        Action::None
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        None
    }
    fn on_widget(&mut self, _cx: &mut Cx, _ev: Event) -> Action {
        Action::None
    }
    fn on_escape(&mut self, _cx: &mut Cx) -> Action {
        Action::Pop
    }
    fn mouse_down(&mut self, cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        let ev = self.widgets().and_then(|w| w.mouse_down(x, y, button));
        match ev {
            Some(e) => {
                if matches!(e, Event::Click(_) | Event::RightClick(_)) {
                    cx.click_sound();
                }
                self.on_widget(cx, e)
            }
            None => Action::None,
        }
    }
    fn mouse_up(&mut self, _cx: &mut Cx, _x: i32, _y: i32, _button: u8) -> Action {
        if let Some(w) = self.widgets() {
            w.mouse_up();
        }
        Action::None
    }
    fn mouse_move(&mut self, cx: &mut Cx, x: i32, y: i32) -> Action {
        match self.widgets().and_then(|w| w.mouse_drag(x, y)) {
            Some(e) => self.on_widget(cx, e),
            None => Action::None,
        }
    }
    fn scroll(&mut self, _cx: &mut Cx, _x: i32, _y: i32, _delta: f64) -> Action {
        Action::None
    }
    fn key(&mut self, cx: &mut Cx, k: &KeyInput) -> Action {
        if k.code == KeyCode::Escape {
            return self.on_escape(cx);
        }
        match self.widgets().and_then(|w| w.key(k)) {
            Some(e) => {
                if matches!(e, Event::Click(_)) {
                    cx.click_sound();
                }
                self.on_widget(cx, e)
            }
            None => Action::None,
        }
    }
    fn char_typed(&mut self, cx: &mut Cx, c: char) -> Action {
        match self.widgets().and_then(|w| w.char_typed(c)) {
            Some(e) => self.on_widget(cx, e),
            None => Action::None,
        }
    }
    /// Met le jeu solo en pause (le joueur local ne bouge plus).
    fn pauses(&self) -> bool {
        true
    }
    /// Écran dessiné par-dessus le monde (inventaires, tchat) plutôt qu'en plein écran.
    fn over_world(&self) -> bool {
        false
    }
    /// Libellés des boutons visibles (automatisation `--script button "..."`).
    fn button_at(&mut self, label: &str) -> Option<(i32, i32)> {
        let w = self.widgets()?;
        w.list.iter().find(|b| b.visible && b.active && b.label == label).map(|b| (b.x + b.w / 2, b.y + b.h / 2))
    }
}

/// Fond standard d'un menu : assombrissement en jeu, terre sinon (`renderBackground`).
pub fn background(ui: &mut Ui, cx: &Cx) {
    if cx.in_world() {
        ui.ingame_darken();
    } else {
        ui.dirt_background(0, 64);
    }
}

/// Écran de confirmation (`ConfirmScreen`) : deux lignes et deux boutons.
pub struct Confirm {
    title: String,
    message: String,
    yes: String,
    no: String,
    on_yes: Option<Box<dyn FnOnce() -> Action>>,
    w: Widgets,
}

impl Confirm {
    pub fn new(title: &str, message: &str, yes: &str, no: &str, on_yes: impl FnOnce() -> Action + 'static) -> Self {
        Confirm {
            title: title.into(),
            message: message.into(),
            yes: yes.into(),
            no: no.into(),
            on_yes: Some(Box::new(on_yes)),
            w: Widgets::default(),
        }
    }
}

impl Screen for Confirm {
    fn name(&self) -> &'static str {
        "confirm"
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        self.w.button(0, w / 2 - 155, h / 6 + 96, 150, 20, &self.yes.clone());
        self.w.button(1, w / 2 - 155 + 160, h / 6 + 96, 150, 20, &self.no.clone());
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        background(ui, cx);
        let w = ui.w();
        ui.centered(&self.title.clone(), w / 2, 70, 0xFFFFFF);
        let lines = crate::gui::text::wrap(&ui.assets.font, &self.message, w - 50);
        for (i, l) in lines.iter().enumerate() {
            ui.centered(l, w / 2, 90 + i as i32 * 9, 0xFFFFFF);
        }
        self.w.render(ui);
    }
    fn on_widget(&mut self, _cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(0) => match self.on_yes.take() {
                Some(f) => f(),
                None => Action::Pop,
            },
            Event::Click(1) => Action::Pop,
            _ => Action::None,
        }
    }
}

/// Écran de message avec un bouton (déconnexion, erreur) — `DisconnectedScreen`.
pub struct Message {
    title: String,
    reason: String,
    button: String,
    /// Action du bouton.
    to_title: bool,
    w: Widgets,
}

impl Message {
    pub fn new(title: &str, reason: &str, button: &str, to_title: bool) -> Self {
        Message { title: title.into(), reason: reason.into(), button: button.into(), to_title, w: Widgets::default() }
    }
}

impl Screen for Message {
    fn name(&self) -> &'static str {
        "message"
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        let lines = crate::gui::text::wrap(&cx.assets.font, &self.reason, w - 50).len() as i32;
        let y = (h / 2 + lines * 9 / 2 + 9).min(h - 30);
        self.w.button(0, w / 2 - 100, y, 200, 20, &self.button.clone());
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        background(ui, cx);
        let (w, h) = (ui.w(), ui.h());
        let lines = crate::gui::text::wrap(&ui.assets.font, &self.reason, w - 50);
        let total = lines.len() as i32 * 9;
        ui.centered(&self.title.clone(), w / 2, h / 2 - total / 2 - 18, 0xAAAAAA);
        for (i, l) in lines.iter().enumerate() {
            ui.centered(l, w / 2, h / 2 - total / 2 + i as i32 * 9, 0xFFFFFF);
        }
        self.w.render(ui);
    }
    fn on_widget(&mut self, _cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(0) if self.to_title => Action::ToTitle,
            Event::Click(0) => Action::Pop,
            _ => Action::None,
        }
    }
    fn on_escape(&mut self, _cx: &mut Cx) -> Action {
        if self.to_title {
            Action::ToTitle
        } else {
            Action::Pop
        }
    }
}
