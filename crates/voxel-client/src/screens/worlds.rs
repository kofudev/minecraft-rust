//! Sélection de monde (`SelectWorldScreen`) et création (`CreateWorldScreen`) 1.16.5.
use super::{background, Action, Confirm, Cx, Screen};
use crate::bridge::{self, NewWorld, WorldSummary};
use crate::gui::widgets::{Event, TextField, Widgets};
use crate::gui::Ui;
use voxel_core::{Difficulty, GameMode};

/// Fond de liste vanilla (`EntryListWidget.render`) : terre sombre dans la zone de liste,
/// bandeaux haut/bas en terre normale et ombres de 4 pixels.
pub fn draw_list_frame(ui: &mut Ui, top: i32, bottom: i32, scroll: i32) {
    let (w, h) = (ui.w() as f32, ui.h() as f32);
    let t = ui.tex("gui/options_background");
    ui.d.rect_uv(
        t,
        0.0,
        top as f32,
        w,
        bottom as f32,
        0.0,
        (top + scroll) as f32 / 32.0,
        w / 32.0,
        (bottom + scroll) as f32 / 32.0,
        [32, 32, 32, 255],
    );
    ui.d.rect_uv(t, 0.0, 0.0, w, top as f32, 0.0, 0.0, w / 32.0, top as f32 / 32.0, [64, 64, 64, 255]);
    ui.d.rect_uv(t, 0.0, bottom as f32, w, h, 0.0, bottom as f32 / 32.0, w / 32.0, h / 32.0, [64, 64, 64, 255]);
    ui.d.fill_gradient(0, top, w as i32, top + 4, 0xFF00_0000, 0x0000_0000);
    ui.d.fill_gradient(0, bottom - 4, w as i32, bottom, 0x0000_0000, 0xFF00_0000);
}

/// Barre de défilement vanilla d'une liste.
pub fn draw_scrollbar(ui: &mut Ui, x: i32, top: i32, bottom: i32, scroll: i32, content: i32) {
    let view = bottom - top;
    if content <= view {
        return;
    }
    let max = content - view;
    let bar_h = ((view * view) / content).clamp(32, view - 8);
    let y = top + scroll * (view - bar_h) / max.max(1);
    ui.fill(x, top, x + 6, bottom, 0xFF00_0000);
    ui.fill(x, y, x + 6, y + bar_h, 0xFF80_8080);
    ui.fill(x, y, x + 5, y + bar_h - 1, 0xFFC0_C0C0);
}

/// Date « jj/mm/aaaa hh:mm » (UTC) depuis des millisecondes Unix.
pub fn format_date(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    // Algorithme civil_from_days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:02}/{:02}/{} {:02}:{:02}", d, m, y, rem / 3600, rem % 3600 / 60)
}

const PLAY: u32 = 0;
const CREATE: u32 = 1;
const DELETE: u32 = 2;
const CANCEL: u32 = 3;
const SEARCH: u32 = 4;
const ROW_H: i32 = 36;

pub struct SelectWorld {
    w: Widgets,
    worlds: Vec<WorldSummary>,
    selected: Option<usize>,
    scroll: i32,
    last_click: (u64, Option<usize>),
    size: (i32, i32),
}

impl SelectWorld {
    pub fn new(cx: &mut Cx) -> Self {
        SelectWorld {
            w: Widgets::default(),
            worlds: bridge::list_worlds(&cx.paths.saves()),
            selected: None,
            scroll: 0,
            last_click: (0, None),
            size: (0, 0),
        }
    }
    fn visible(&self) -> Vec<usize> {
        let q = self.w.text(SEARCH).to_lowercase();
        (0..self.worlds.len())
            .filter(|&i| {
                q.is_empty() || self.worlds[i].name.to_lowercase().contains(&q) || self.worlds[i].folder.to_lowercase().contains(&q)
            })
            .collect()
    }
    fn update_buttons(&mut self) {
        let sel = self.selected.is_some();
        self.w.set_active(PLAY, sel);
        self.w.set_active(DELETE, sel);
    }
    fn play(&self) -> Action {
        match self.selected.and_then(|i| self.worlds.get(i)) {
            Some(wd) => Action::PlayWorld(wd.folder.clone()),
            None => Action::None,
        }
    }
}

impl Screen for SelectWorld {
    fn name(&self) -> &'static str {
        "select_world"
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        let search = self.w.field_mut(SEARCH).map(|f| f.text.clone()).unwrap_or_default();
        self.w.clear();
        self.size = (w, h);
        self.worlds = bridge::list_worlds(&cx.paths.saves());
        let mut f = TextField::new(&search, 32);
        f.hint = String::new();
        self.w.field(SEARCH, w / 2 - 100, 22, 200, 20, f);
        self.w.button(PLAY, w / 2 - 154, h - 52, 150, 20, "Jouer au monde sélectionné");
        self.w.button(CREATE, w / 2 + 4, h - 52, 150, 20, "Créer un nouveau monde");
        self.w.button(DELETE, w / 2 - 154, h - 28, 150, 20, "Supprimer");
        self.w.button(CANCEL, w / 2 + 4, h - 28, 150, 20, "Annuler");
        if self.selected.map(|i| i >= self.worlds.len()).unwrap_or(false) {
            self.selected = None;
        }
        self.update_buttons();
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        false
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let (w, h) = (ui.w(), ui.h());
        let (top, bottom) = (48, h - 64);
        draw_list_frame(ui, top, bottom, self.scroll);
        let vis = self.visible();
        let x = w / 2 - 110;
        ui.d.push_scissor(0, top, w, bottom);
        for (row, &i) in vis.iter().enumerate() {
            let y = top + 4 + row as i32 * ROW_H - self.scroll;
            if y + ROW_H < top || y > bottom {
                continue;
            }
            let wd = &self.worlds[i];
            if self.selected == Some(i) {
                ui.fill(x - 2, y - 2, x + 220 + 2 - 2 + 2, y + ROW_H - 4 + 2, 0xFFFF_FFFF);
                ui.fill(x - 1, y - 1, x + 220 + 1 - 2 + 2 - 1, y + ROW_H - 4 + 1, 0xFF00_0000);
            }
            if ui.assets.textures.contains_key("misc/unknown_server") {
                let t = ui.tex("misc/unknown_server");
                ui.d.blit_sized(t, x as f32, y as f32, 0.0, 0.0, 32.0, 32.0, 32.0, 32.0, [255; 4]);
            } else {
                ui.fill(x, y, x + 32, y + 32, 0xFF20_2020);
            }
            let name = if wd.name.is_empty() { wd.folder.clone() } else { wd.name.clone() };
            ui.text_flat(&name, x + 35, y + 1, 0xFFFF_FFFF);
            ui.text_flat(&format!("{} ({})", wd.folder, format_date(wd.last_played)), x + 35, y + 12, 0xFF80_8080);
            let mode = if wd.hardcore {
                "§4Mode Hardcore !".to_string()
            } else {
                match wd.game_mode {
                    GameMode::Creative => "Mode Créatif".into(),
                    GameMode::Adventure => "Mode Aventure".into(),
                    GameMode::Spectator => "Mode Spectateur".into(),
                    GameMode::Survival => "Mode Survie".into(),
                }
            };
            let line = if wd.cheats { format!("{mode}, Commandes") } else { mode };
            ui.text_flat(&line, x + 35, y + 23, 0xFF80_8080);
        }
        ui.d.pop_scissor();
        draw_scrollbar(ui, w / 2 + 124, top, bottom, self.scroll, vis.len() as i32 * ROW_H + 4);
        if vis.is_empty() {
            let msg = if self.worlds.is_empty() { "Aucun monde : créez-en un nouveau" } else { "Aucun monde ne correspond" };
            ui.centered(msg, w / 2, top + 20, 0xFF80_8080);
        }
        ui.centered("Choisir un monde", w / 2, 8, 0xFFFFFF);
        self.w.render(ui);
        let _ = cx;
    }
    fn mouse_down(&mut self, cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        let (w, h) = self.size;
        if y >= 48 && y < h - 64 && x >= w / 2 - 112 && x < w / 2 + 112 && button == 0 {
            let row = (y - 48 - 4 + self.scroll) / ROW_H;
            let vis = self.visible();
            if row >= 0 && (row as usize) < vis.len() {
                let i = vis[row as usize];
                let now = cx.ticks;
                let double = self.last_click.1 == Some(i) && now.saturating_sub(self.last_click.0) <= 5;
                self.last_click = (now, Some(i));
                self.selected = Some(i);
                self.update_buttons();
                if double {
                    cx.click_sound();
                    return self.play();
                }
            }
            return Action::None;
        }
        let ev = self.w.mouse_down(x, y, button);
        match ev {
            Some(e) => {
                if matches!(e, Event::Click(_)) {
                    cx.click_sound();
                }
                self.on_widget(cx, e)
            }
            None => Action::None,
        }
    }
    fn scroll(&mut self, _cx: &mut Cx, _x: i32, _y: i32, delta: f64) -> Action {
        let (_, h) = self.size;
        let content = self.visible().len() as i32 * ROW_H + 4;
        let max = (content - (h - 64 - 48)).max(0);
        self.scroll = (self.scroll - (delta * ROW_H as f64 / 2.0) as i32).clamp(0, max);
        Action::None
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(PLAY) => self.play(),
            Event::Click(CREATE) => Action::Push(Box::new(CreateWorld::new(cx))),
            Event::Click(DELETE) => {
                let Some(wd) = self.selected.and_then(|i| self.worlds.get(i)).cloned() else { return Action::None };
                let folder = wd.folder.clone();
                Action::Push(Box::new(Confirm::new(
                    "Êtes-vous sûr de vouloir supprimer ce monde ?",
                    &format!("« {} » sera perdu à jamais ! (Très longtemps !)", if wd.name.is_empty() { &wd.folder } else { &wd.name }),
                    "Supprimer",
                    "Annuler",
                    move || Action::Many(vec![Action::Pop, Action::DeleteWorld(folder)]),
                )))
            }
            Event::Click(CANCEL) => Action::Pop,
            Event::Text(SEARCH) => {
                self.scroll = 0;
                Action::None
            }
            Event::Submit(SEARCH) => self.play(),
            _ => Action::None,
        }
    }
    fn key(&mut self, cx: &mut Cx, k: &crate::gui::widgets::KeyInput) -> Action {
        use winit::keyboard::KeyCode;
        if !self.w.typing() || matches!(k.code, KeyCode::ArrowUp | KeyCode::ArrowDown) {
            let vis = self.visible();
            let pos = self.selected.and_then(|s| vis.iter().position(|&i| i == s));
            match k.code {
                KeyCode::ArrowDown if !vis.is_empty() => {
                    self.selected = Some(vis[pos.map(|p| (p + 1).min(vis.len() - 1)).unwrap_or(0)]);
                    self.update_buttons();
                    return Action::None;
                }
                KeyCode::ArrowUp if !vis.is_empty() => {
                    self.selected = Some(vis[pos.map(|p| p.saturating_sub(1)).unwrap_or(0)]);
                    self.update_buttons();
                    return Action::None;
                }
                KeyCode::Enter | KeyCode::NumpadEnter if self.selected.is_some() && self.w.focused_id().is_none() => return self.play(),
                _ => {}
            }
        }
        if k.code == KeyCode::Escape {
            return Action::Pop;
        }
        match self.w.key(k) {
            Some(e) => {
                if matches!(e, Event::Click(_)) {
                    cx.click_sound();
                }
                self.on_widget(cx, e)
            }
            None => Action::None,
        }
    }
}

// ------------------------------------------------------------------ création

const NAME: u32 = 10;
const MODE: u32 = 11;
const DIFF: u32 = 12;
const CHEATS: u32 = 13;
const MORE: u32 = 14;
const SEED: u32 = 15;
const DO_CREATE: u32 = 16;
const BACK: u32 = 17;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Survival,
    Hardcore,
    Creative,
}

pub struct CreateWorld {
    w: Widgets,
    mode: Mode,
    difficulty: Difficulty,
    cheats: bool,
    cheats_touched: bool,
    more: bool,
    name: String,
    seed: String,
}

pub fn difficulty_name(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Peaceful => "Paisible",
        Difficulty::Easy => "Facile",
        Difficulty::Normal => "Normale",
        Difficulty::Hard => "Difficile",
    }
}

impl CreateWorld {
    pub fn new(cx: &mut Cx) -> Self {
        CreateWorld {
            w: Widgets::default(),
            mode: Mode::Survival,
            difficulty: Difficulty::from_name(&cx.settings.default_difficulty).unwrap_or(Difficulty::Normal),
            cheats: false,
            cheats_touched: false,
            more: false,
            name: "Nouveau monde".into(),
            seed: String::new(),
        }
    }
    fn refresh(&mut self) {
        let mode = match self.mode {
            Mode::Survival => "Survie",
            Mode::Hardcore => "Hardcore",
            Mode::Creative => "Créatif",
        };
        self.w.set_label(MODE, &format!("Mode de jeu : {mode}"));
        let hard = self.mode == Mode::Hardcore;
        let diff = if hard { "Difficulté : Hardcore".to_string() } else { format!("Difficulté : {}", difficulty_name(self.difficulty)) };
        self.w.set_label(DIFF, &diff);
        self.w.set_active(DIFF, !hard);
        let cheats = self.cheats && !hard;
        self.w.set_label(CHEATS, &format!("Commandes : {}", if cheats { "OUI" } else { "NON" }));
        self.w.set_active(CHEATS, !hard);
        self.w.set_label(MORE, if self.more { "Terminé" } else { "Plus d'options du monde..." });
        let more = self.more;
        for id in [NAME, MODE, DIFF, CHEATS] {
            if let Some(b) = self.w.get_mut(id) {
                b.visible = !more;
            }
        }
        if let Some(b) = self.w.get_mut(SEED) {
            b.visible = more;
        }
        let name_ok = !self.w.text(NAME).trim().is_empty();
        self.w.set_active(DO_CREATE, name_ok);
    }
    fn params(&self) -> NewWorld {
        let seed = if self.seed.trim().is_empty() {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as i64).unwrap_or(0) ^ 0x5DEE_CE66D
        } else {
            bridge::seed_from_text(&self.seed)
        };
        NewWorld {
            name: self.name.trim().to_string(),
            seed,
            game_mode: if self.mode == Mode::Creative { GameMode::Creative } else { GameMode::Survival },
            hardcore: self.mode == Mode::Hardcore,
            difficulty: if self.mode == Mode::Hardcore { Difficulty::Hard } else { self.difficulty },
            cheats: self.cheats && self.mode != Mode::Hardcore,
        }
    }
}

impl Screen for CreateWorld {
    fn name(&self) -> &'static str {
        "create_world"
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        self.w.field(NAME, w / 2 - 100, 60, 200, 20, TextField::new(&self.name, 32));
        self.w.button(MODE, w / 2 - 155, 100, 150, 20, "");
        self.w.button(DIFF, w / 2 + 5, 100, 150, 20, "");
        self.w.button(CHEATS, w / 2 - 155, 151, 150, 20, "");
        self.w.button(MORE, w / 2 + 5, 151, 150, 20, "");
        self.w.field(SEED, w / 2 - 100, 60, 200, 20, TextField::new(&self.seed, 32));
        self.w.button(DO_CREATE, w / 2 - 155, h - 28, 150, 20, "Créer un nouveau monde");
        self.w.button(BACK, w / 2 + 5, h - 28, 150, 20, "Annuler");
        self.w.set_focus(if self.more { SEED } else { NAME });
        self.refresh();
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
        ui.centered("Créer un nouveau monde", w / 2, 20, 0xFFFFFF);
        if self.more {
            ui.text("Graine pour le générateur de monde", w / 2 - 100, 47, 0xA0A0A0);
            ui.text("Laisser vide pour une graine aléatoire", w / 2 - 100, 85, 0xA0A0A0);
        } else {
            ui.text("Nom du monde", w / 2 - 100, 47, 0xA0A0A0);
            let folder = bridge::unique_folder(&cx.paths.saves(), &self.name);
            ui.text(&format!("Sera sauvegardé dans : {folder}"), w / 2 - 100, 85, 0xA0A0A0);
            let (l1, l2) = match self.mode {
                Mode::Survival => ("Cherchez des ressources, fabriquez, gagnez", "des niveaux, de la santé et de la faim"),
                Mode::Hardcore => ("Identique à la survie, mais verrouillé sur", "la difficulté maximale, et une seule vie"),
                Mode::Creative => ("Ressources illimitées, vol libre et", "destruction instantanée des blocs"),
            };
            ui.text(l1, w / 2 - 150, 122, 0xA0A0A0);
            ui.text(l2, w / 2 - 150, 134, 0xA0A0A0);
            ui.text("Commandes comme /gamemode, /give", w / 2 - 150, 172, 0xA0A0A0);
        }
        self.w.render(ui);
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(MODE) | Event::RightClick(MODE) => {
                let fwd = matches!(ev, Event::Click(_));
                self.mode = match (self.mode, fwd) {
                    (Mode::Survival, true) | (Mode::Creative, false) => Mode::Hardcore,
                    (Mode::Hardcore, true) | (Mode::Survival, false) => Mode::Creative,
                    _ => Mode::Survival,
                };
                if !self.cheats_touched {
                    self.cheats = self.mode == Mode::Creative;
                }
                self.refresh();
            }
            Event::Click(DIFF) | Event::RightClick(DIFF) => {
                let order = [Difficulty::Peaceful, Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];
                let i = order.iter().position(|d| *d == self.difficulty).unwrap_or(2);
                let n = if matches!(ev, Event::Click(_)) { (i + 1) % 4 } else { (i + 3) % 4 };
                self.difficulty = order[n];
                cx.settings.default_difficulty = self.difficulty.name().into();
                self.refresh();
            }
            Event::Click(CHEATS) => {
                self.cheats = !self.cheats;
                self.cheats_touched = true;
                self.refresh();
            }
            Event::Click(MORE) => {
                self.more = !self.more;
                self.w.set_focus(if self.more { SEED } else { NAME });
                self.refresh();
            }
            Event::Text(NAME) => {
                self.name = self.w.text(NAME);
                self.refresh();
            }
            Event::Text(SEED) => self.seed = self.w.text(SEED),
            Event::Click(DO_CREATE) | Event::Submit(NAME) | Event::Submit(SEED) => {
                if self.name.trim().is_empty() {
                    return Action::None;
                }
                return Action::CreateWorld(self.params());
            }
            Event::Click(BACK) => return Action::Pop,
            _ => {}
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_format() {
        assert_eq!(format_date(0), "01/01/1970 00:00");
        // 2026-12-01 13:45 UTC.
        assert_eq!(format_date(1_796_132_700_000), "01/12/2026 13:45");
    }
}
