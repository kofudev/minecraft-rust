//! Options (`OptionsScreen`), vidéo, musique et sons, contrôles, souris — 1.16.5.
use super::{background, Action, Cx, Screen};
use crate::audio::{category_key, CATEGORIES};
use crate::gui::widgets::{Event, KeyInput, Widgets};
use crate::gui::Ui;
use crate::input::{Action as KeyAction, Binding, ALL_ACTIONS};
use voxel_net::SoundCategory;

/// Option réglable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Opt {
    Fov,
    Graphics,
    RenderDistance,
    Smooth,
    MaxFps,
    VSync,
    Bobbing,
    GuiScale,
    AttackIndicator,
    Brightness,
    Clouds,
    Fullscreen,
    Mipmap,
    Shadows,
    Sensitivity,
    Invert,
    Volume(Option<SoundCategory>),
}

fn on_off(b: bool) -> &'static str {
    if b {
        "OUI"
    } else {
        "NON"
    }
}

fn percent(label: &str, v: f32) -> String {
    if v <= 0.0 {
        format!("{label} : NON")
    } else {
        format!("{label} : {} %", (v * 100.0).round() as i32)
    }
}

pub fn category_label(c: SoundCategory) -> &'static str {
    match c {
        SoundCategory::Master => "Volume général",
        SoundCategory::Music => "Musique",
        SoundCategory::Records => "Blocs musicaux",
        SoundCategory::Weather => "Météo",
        SoundCategory::Blocks => "Blocs",
        SoundCategory::Hostile => "Créatures hostiles",
        SoundCategory::Neutral => "Créatures amicales",
        SoundCategory::Players => "Joueurs",
        SoundCategory::Ambient => "Ambiance",
        SoundCategory::Voice => "Voix/Paroles",
    }
}

impl Opt {
    pub fn is_slider(self) -> bool {
        matches!(self, Opt::Fov | Opt::RenderDistance | Opt::MaxFps | Opt::Brightness | Opt::Mipmap | Opt::Sensitivity | Opt::Volume(_))
    }
    pub fn label(self, cx: &Cx) -> String {
        let s = &*cx.settings;
        match self {
            Opt::Fov => match s.fov.round() as i32 {
                70 => "Champ de vision : Normal".into(),
                110 => "Champ de vision : Quake Pro".into(),
                f => format!("Champ de vision : {f}"),
            },
            Opt::Graphics => format!("Graphismes : {}", if s.fancy_graphics { "Détaillés" } else { "Rapides" }),
            Opt::RenderDistance => format!("Distance : {} tronçons", s.render_distance),
            Opt::Smooth => format!("Lumière adoucie : {}", on_off(s.smooth_lighting)),
            Opt::MaxFps => {
                if s.max_fps >= 260 {
                    "IPS max. : Illimitées".into()
                } else {
                    format!("IPS max. : {} ips", s.max_fps)
                }
            }
            Opt::VSync => format!("VSync : {}", on_off(s.vsync)),
            Opt::Bobbing => format!("Balancement de la vue : {}", on_off(s.view_bobbing)),
            Opt::GuiScale => {
                if s.gui_scale == 0 {
                    "Taille de l'interface : Auto".into()
                } else {
                    format!("Taille de l'interface : {}", s.gui_scale)
                }
            }
            Opt::AttackIndicator => {
                format!("Indic. d'attaque : {}", ["Désactivé", "Réticule", "Barre d'action"][s.attack_indicator.min(2) as usize])
            }
            Opt::Brightness => match (s.brightness * 100.0).round() as i32 {
                0 => "Luminosité : Sombre".into(),
                100 => "Luminosité : Lumineuse".into(),
                p => format!("Luminosité : +{p} %"),
            },
            Opt::Clouds => format!("Nuages : {}", on_off(s.clouds)),
            Opt::Fullscreen => format!("Plein écran : {}", on_off(cx.fullscreen)),
            Opt::Mipmap => {
                if s.mipmap_levels == 0 {
                    "Niveaux de mipmap : NON".into()
                } else {
                    format!("Niveaux de mipmap : {}", s.mipmap_levels)
                }
            }
            Opt::Shadows => format!("Ombres des entités : {}", on_off(s.entity_shadows)),
            Opt::Sensitivity => match (s.mouse_sensitivity * 200.0).round() as i32 {
                0 => "Sensibilité : *bâillement*".into(),
                200 => "Sensibilité : HYPERVITESSE !!!".into(),
                p => format!("Sensibilité : {p} %"),
            },
            Opt::Invert => format!("Inverser la souris : {}", on_off(s.invert_mouse)),
            Opt::Volume(None) => percent("Volume général", s.master_volume),
            Opt::Volume(Some(SoundCategory::Music)) => percent("Musique", s.music_volume),
            Opt::Volume(Some(c)) => percent(category_label(c), s.sound_volumes.get(category_key(c)).copied().unwrap_or(1.0)),
        }
    }
    pub fn value(self, cx: &Cx) -> f64 {
        let s = &*cx.settings;
        match self {
            Opt::Fov => (s.fov as f64 - 30.0) / 80.0,
            Opt::RenderDistance => (s.render_distance as f64 - 2.0) / 30.0,
            Opt::MaxFps => (s.max_fps as f64 - 10.0) / 250.0,
            Opt::Brightness => s.brightness as f64,
            Opt::Mipmap => s.mipmap_levels as f64 / 4.0,
            Opt::Sensitivity => s.mouse_sensitivity as f64,
            Opt::Volume(None) => s.master_volume as f64,
            Opt::Volume(Some(SoundCategory::Music)) => s.music_volume as f64,
            Opt::Volume(Some(c)) => s.sound_volumes.get(category_key(c)).copied().unwrap_or(1.0) as f64,
            _ => 0.0,
        }
    }
    /// Applique une valeur de curseur (pas entiers vanilla). Renvoie la valeur arrondie.
    pub fn set(self, cx: &mut Cx, v: f64) -> f64 {
        let s = &mut *cx.settings;
        match self {
            Opt::Fov => {
                s.fov = (30.0 + v * 80.0).round() as f32;
                (s.fov as f64 - 30.0) / 80.0
            }
            Opt::RenderDistance => {
                s.render_distance = (2.0 + v * 30.0).round() as u32;
                (s.render_distance as f64 - 2.0) / 30.0
            }
            Opt::MaxFps => {
                s.max_fps = ((10.0 + v * 250.0) / 10.0).round() as u32 * 10;
                (s.max_fps as f64 - 10.0) / 250.0
            }
            Opt::Brightness => {
                s.brightness = v as f32;
                v
            }
            Opt::Mipmap => {
                s.mipmap_levels = (v * 4.0).round() as u32;
                s.mipmap_levels as f64 / 4.0
            }
            Opt::Sensitivity => {
                s.mouse_sensitivity = v as f32;
                v
            }
            Opt::Volume(None) => {
                s.master_volume = v as f32;
                v
            }
            Opt::Volume(Some(SoundCategory::Music)) => {
                s.music_volume = v as f32;
                v
            }
            Opt::Volume(Some(c)) => {
                s.sound_volumes.insert(category_key(c).to_string(), v as f32);
                v
            }
            _ => v,
        }
    }
    /// Bouton à valeurs : passe à la suivante (ou précédente). Renvoie une action éventuelle.
    pub fn cycle(self, cx: &mut Cx, forward: bool) -> Action {
        let max_scale = crate::gui::draw::max_gui_scale(cx.window_px.0, cx.window_px.1);
        let s = &mut *cx.settings;
        match self {
            Opt::Graphics => s.fancy_graphics = !s.fancy_graphics,
            Opt::Smooth => s.smooth_lighting = !s.smooth_lighting,
            Opt::VSync => s.vsync = !s.vsync,
            Opt::Bobbing => s.view_bobbing = !s.view_bobbing,
            Opt::GuiScale => {
                let n = max_scale + 1;
                s.gui_scale = if forward { (s.gui_scale.min(max_scale) + 1) % n } else { (s.gui_scale.min(max_scale) + n - 1) % n };
            }
            Opt::AttackIndicator => s.attack_indicator = if forward { (s.attack_indicator + 1) % 3 } else { (s.attack_indicator + 2) % 3 },
            Opt::Clouds => s.clouds = !s.clouds,
            Opt::Fullscreen => return Action::ToggleFullscreen,
            Opt::Shadows => s.entity_shadows = !s.entity_shadows,
            Opt::Invert => s.invert_mouse = !s.invert_mouse,
            _ => {}
        }
        Action::SettingsChanged
    }
}

/// Écran générique d'une liste d'options sur deux colonnes (`VideoOptionsScreen`...).
pub struct OptionList {
    title: &'static str,
    opts: Vec<Opt>,
    /// La première option occupe toute la largeur (volume général).
    first_full: bool,
    w: Widgets,
    scroll: i32,
    size: (i32, i32),
    /// Liste défilante (vidéo) ou grille fixe (sons, souris).
    list: bool,
}

const DONE: u32 = 1000;

impl OptionList {
    pub fn video() -> Self {
        use Opt::*;
        OptionList {
            title: "Paramètres vidéo",
            opts: vec![
                Graphics,
                RenderDistance,
                Smooth,
                MaxFps,
                VSync,
                Bobbing,
                GuiScale,
                AttackIndicator,
                Brightness,
                Clouds,
                Fullscreen,
                Mipmap,
                Shadows,
            ],
            first_full: false,
            w: Widgets::default(),
            scroll: 0,
            size: (0, 0),
            list: true,
        }
    }
    pub fn sounds() -> Self {
        let mut opts = vec![Opt::Volume(None)];
        opts.extend(CATEGORIES.iter().map(|c| Opt::Volume(Some(*c))));
        OptionList { title: "Musique et sons", opts, first_full: true, w: Widgets::default(), scroll: 0, size: (0, 0), list: false }
    }
    pub fn mouse() -> Self {
        OptionList {
            title: "Paramètres de la souris",
            opts: vec![Opt::Sensitivity, Opt::Invert],
            first_full: false,
            w: Widgets::default(),
            scroll: 0,
            size: (0, 0),
            list: false,
        }
    }
    fn layout(&mut self, cx: &mut Cx) {
        let (w, h) = self.size;
        let focus = self.w.focused_id();
        self.w.clear();
        let (top, bottom) = (32, h - 32);
        for (i, o) in self.opts.clone().into_iter().enumerate() {
            let (x, y, ww) = if self.first_full && i == 0 {
                (w / 2 - 155, h / 6 - 12, 310)
            } else {
                let k = if self.first_full { i + 1 } else { i } as i32;
                if self.list {
                    (w / 2 - 155 + k % 2 * 160, top + 4 + (k / 2) * 25 - self.scroll, 150)
                } else {
                    (w / 2 - 155 + k % 2 * 160, h / 6 - 12 + 24 * (k / 2), 150)
                }
            };
            let label = o.label(cx);
            let wd = if o.is_slider() {
                self.w.slider(i as u32, x, y, ww, &label, o.value(cx))
            } else {
                self.w.button(i as u32, x, y, ww, 20, &label)
            };
            if self.list {
                wd.visible = y >= top && y + 20 <= bottom;
            }
        }
        if self.list {
            self.w.button(DONE, w / 2 - 100, h - 27, 200, 20, "Terminé");
        } else {
            self.w.button(DONE, w / 2 - 100, h / 6 + 168, 200, 20, "Terminé");
        }
        if let Some(f) = focus {
            self.w.set_focus(f);
        }
    }
    fn content_height(&self) -> i32 {
        (self.opts.len() as i32 + 1) / 2 * 25 + 8
    }
}

impl Screen for OptionList {
    fn name(&self) -> &'static str {
        match self.title {
            "Paramètres vidéo" => "video_settings",
            "Musique et sons" => "sound_settings",
            _ => "mouse_settings",
        }
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        self.size = (w, h);
        self.layout(cx);
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        true
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let (w, h) = (ui.w(), ui.h());
        if self.list {
            if cx.in_world() {
                ui.ingame_darken();
            }
            if !cx.in_world() {
                super::worlds::draw_list_frame(ui, 32, h - 32, self.scroll);
            }
            super::worlds::draw_scrollbar(ui, w / 2 + 160, 32, h - 32, self.scroll, self.content_height());
        } else {
            background(ui, cx);
        }
        ui.centered(self.title, w / 2, if self.list { 5 } else { 15 }, 0xFFFFFF);
        self.w.render(ui);
    }
    fn scroll(&mut self, cx: &mut Cx, _x: i32, _y: i32, delta: f64) -> Action {
        if !self.list {
            return Action::None;
        }
        let max = (self.content_height() - (self.size.1 - 64)).max(0);
        self.scroll = (self.scroll - (delta * 12.5) as i32).clamp(0, max);
        self.layout(cx);
        Action::None
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(DONE) => Action::Pop,
            Event::Slide(id, v) => {
                let Some(o) = self.opts.get(id as usize).copied() else { return Action::None };
                o.set(cx, v);
                let label = o.label(cx);
                self.w.set_label(id, &label);
                Action::SettingsChanged
            }
            Event::Click(id) | Event::RightClick(id) => {
                let Some(o) = self.opts.get(id as usize).copied() else { return Action::None };
                let a = o.cycle(cx, matches!(ev, Event::Click(_)));
                if matches!(a, Action::ToggleFullscreen) {
                    cx.fullscreen = !cx.fullscreen;
                }
                let label = o.label(cx);
                self.w.set_label(id, &label);
                a
            }
            _ => Action::None,
        }
    }
}

/// Écran principal des options.
pub struct OptionsScreen {
    w: Widgets,
}

const FOV: u32 = 0;
const DIFFICULTY: u32 = 1;
const SOUNDS: u32 = 2;
const VIDEO: u32 = 3;
const CONTROLS: u32 = 4;
const ODONE: u32 = 5;

impl OptionsScreen {
    pub fn new() -> Self {
        OptionsScreen { w: Widgets::default() }
    }
}

impl Default for OptionsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for OptionsScreen {
    fn name(&self) -> &'static str {
        "options"
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        let fov = Opt::Fov.label(cx);
        self.w.slider(FOV, w / 2 - 155, h / 6 - 12, 150, &fov, Opt::Fov.value(cx));
        if let Some(s) = cx.session.as_deref() {
            let label = if s.hardcore {
                "Difficulté : Hardcore".to_string()
            } else {
                format!("Difficulté : {}", super::worlds::difficulty_name(s.difficulty))
            };
            let active = s.singleplayer && !s.hardcore;
            self.w.button(DIFFICULTY, w / 2 + 5, h / 6 - 12, 150, 20, &label).active = active;
        }
        self.w.button(SOUNDS, w / 2 - 155, h / 6 + 42, 150, 20, "Musique et sons...");
        self.w.button(VIDEO, w / 2 + 5, h / 6 + 42, 150, 20, "Paramètres vidéo...");
        self.w.button(CONTROLS, w / 2 - 155, h / 6 + 66, 150, 20, "Contrôles...");
        self.w.button(ODONE, w / 2 - 100, h / 6 + 168, 200, 20, "Terminé");
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        background(ui, cx);
        let w = ui.w();
        ui.centered("Options", w / 2, 15, 0xFFFFFF);
        self.w.render(ui);
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Slide(FOV, v) => {
                Opt::Fov.set(cx, v);
                let l = Opt::Fov.label(cx);
                self.w.set_label(FOV, &l);
                Action::SettingsChanged
            }
            Event::Click(DIFFICULTY) => {
                let Some(s) = cx.session.as_deref_mut() else { return Action::None };
                use voxel_core::Difficulty::*;
                let next = match s.difficulty {
                    Peaceful => Easy,
                    Easy => Normal,
                    Normal => Hard,
                    Hard => Peaceful,
                };
                // Changement via la commande vanilla (le serveur confirme par `Difficulty`).
                s.send(voxel_net::C2S::Chat { text: format!("/difficulty {}", next.name()) });
                Action::None
            }
            Event::Click(SOUNDS) => Action::Push(Box::new(OptionList::sounds())),
            Event::Click(VIDEO) => Action::Push(Box::new(OptionList::video())),
            Event::Click(CONTROLS) => Action::Push(Box::new(ControlsScreen::new())),
            Event::Click(ODONE) => Action::Pop,
            _ => Action::None,
        }
    }
    fn tick(&mut self, cx: &mut Cx) -> Action {
        self.w.tick();
        if let Some(s) = cx.session.as_deref() {
            let label = if s.hardcore {
                "Difficulté : Hardcore".to_string()
            } else {
                format!("Difficulté : {}", super::worlds::difficulty_name(s.difficulty))
            };
            self.w.set_label(DIFFICULTY, &label);
        }
        Action::None
    }
}

/// Contrôles : réaffectation des touches avec détection de conflit (`ControlsOptionsScreen`).
pub struct ControlsScreen {
    w: Widgets,
    scroll: i32,
    size: (i32, i32),
    /// Action en attente d'une nouvelle touche.
    waiting: Option<KeyAction>,
}

const MOUSE: u32 = 900;
const RESET_ALL: u32 = 901;
const CDONE: u32 = 902;
const ROW: i32 = 20;

impl ControlsScreen {
    pub fn new() -> Self {
        ControlsScreen { w: Widgets::default(), scroll: 0, size: (0, 0), waiting: None }
    }
    /// Lignes de la liste : en-têtes de catégorie (None) et actions.
    fn rows() -> Vec<(Option<KeyAction>, &'static str)> {
        let mut out = Vec::new();
        let mut last = "";
        for a in ALL_ACTIONS {
            if a.category() != last {
                last = a.category();
                out.push((None, last));
            }
            out.push((Some(a), ""));
        }
        out
    }
    fn layout(&mut self, cx: &mut Cx) {
        let (w, h) = self.size;
        self.w.clear();
        self.w.button(MOUSE, w / 2 - 155, 18, 150, 20, "Paramètres de la souris...");
        let (top, bottom) = (48, h - 32);
        for (i, (a, _)) in Self::rows().into_iter().enumerate() {
            let y = top + 4 + i as i32 * ROW - self.scroll;
            let Some(a) = a else { continue };
            let b = cx.keys.get(a);
            let name = b.display(match b {
                Binding::Key(k) => cx.layout.get(&k).map(|s| s.as_str()),
                _ => None,
            });
            let (label, color) = if self.waiting == Some(a) {
                (format!("> §e{name}§f <"), None)
            } else if cx.keys.conflicts(a) {
                (name, Some(0xFFFF_5555))
            } else {
                (name, None)
            };
            let visible = y >= top && y + 20 <= bottom;
            let kb = self.w.button(i as u32 * 2, w / 2 + 5 - 10, y, 75, 20, &label);
            kb.color = color;
            kb.visible = visible;
            let rb = self.w.button(i as u32 * 2 + 1, w / 2 + 85 - 10, y, 50, 20, "Réinit.");
            rb.active = b != a.default_binding();
            rb.visible = visible;
        }
        self.w.button(RESET_ALL, w / 2 - 155, h - 29, 150, 20, "Tout réinitialiser").active =
            ALL_ACTIONS.iter().any(|a| cx.keys.get(*a) != a.default_binding());
        self.w.button(CDONE, w / 2 - 155 + 160, h - 29, 150, 20, "Terminé");
    }
    fn assign(&mut self, cx: &mut Cx, b: Binding) -> Action {
        if let Some(a) = self.waiting.take() {
            cx.keys.map.insert(a, b);
            cx.settings.keys = cx.keys.to_config();
            self.layout(cx);
            return Action::SettingsChanged;
        }
        Action::None
    }
}

impl Default for ControlsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for ControlsScreen {
    fn name(&self) -> &'static str {
        "controls"
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        self.size = (w, h);
        self.layout(cx);
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let (w, h) = (ui.w(), ui.h());
        if cx.in_world() {
            ui.ingame_darken();
        } else {
            super::worlds::draw_list_frame(ui, 48, h - 32, self.scroll);
        }
        ui.centered("Contrôles", w / 2, 8, 0xFFFFFF);
        let (top, bottom) = (48, h - 32);
        for (i, (a, cat)) in Self::rows().into_iter().enumerate() {
            let y = top + 4 + i as i32 * ROW - self.scroll;
            if y < top || y + 20 > bottom {
                continue;
            }
            match a {
                None => ui.centered(cat, w / 2, y + 6, 0xFFFFFF),
                Some(a) => {
                    let l = a.label();
                    let lw = ui.width(&l);
                    ui.text(&l, w / 2 - 10 - lw, y + 6, 0xFFFFFF);
                }
            }
        }
        let content = Self::rows().len() as i32 * ROW + 8;
        super::worlds::draw_scrollbar(ui, w / 2 + 150, top, bottom, self.scroll, content);
        self.w.render(ui);
    }
    fn scroll(&mut self, cx: &mut Cx, _x: i32, _y: i32, delta: f64) -> Action {
        let content = Self::rows().len() as i32 * ROW + 8;
        let max = (content - (self.size.1 - 80)).max(0);
        self.scroll = (self.scroll - (delta * 10.0) as i32).clamp(0, max);
        self.layout(cx);
        Action::None
    }
    fn mouse_down(&mut self, cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        if self.waiting.is_some() {
            return self.assign(cx, Binding::Mouse(button));
        }
        match self.w.mouse_down(x, y, button) {
            Some(e) => {
                cx.click_sound();
                self.on_widget(cx, e)
            }
            None => Action::None,
        }
    }
    fn key(&mut self, cx: &mut Cx, k: &KeyInput) -> Action {
        if self.waiting.is_some() {
            let b = if k.code == winit::keyboard::KeyCode::Escape { Binding::None } else { Binding::Key(k.code) };
            return self.assign(cx, b);
        }
        if k.code == winit::keyboard::KeyCode::Escape {
            return Action::Pop;
        }
        match self.w.key(k) {
            Some(e) => {
                cx.click_sound();
                self.on_widget(cx, e)
            }
            None => Action::None,
        }
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(MOUSE) => Action::Push(Box::new(OptionList::mouse())),
            Event::Click(CDONE) => Action::Pop,
            Event::Click(RESET_ALL) => {
                *cx.keys = crate::input::KeyBindings::defaults();
                cx.settings.keys = cx.keys.to_config();
                self.layout(cx);
                Action::SettingsChanged
            }
            Event::Click(id) => {
                let rows = Self::rows();
                let Some((Some(a), _)) = rows.get(id as usize / 2) else { return Action::None };
                if id % 2 == 0 {
                    self.waiting = Some(*a);
                    self.layout(cx);
                    Action::None
                } else {
                    cx.keys.map.insert(*a, a.default_binding());
                    cx.settings.keys = cx.keys.to_config();
                    self.layout(cx);
                    Action::SettingsChanged
                }
            }
            _ => Action::None,
        }
    }
}
