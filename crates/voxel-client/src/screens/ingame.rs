//! Écrans en jeu : pause, mort, tchat, chargement du terrain, panneau.
use super::{Action, Confirm, Cx, Screen};
use crate::gui::widgets::{Event, KeyInput, TextField, Widgets};
use crate::gui::Ui;
use voxel_core::{BlockPos, ChunkPos};
use voxel_net::C2S;
use winit::keyboard::KeyCode;

// ------------------------------------------------------------------ pause

pub struct PauseScreen {
    w: Widgets,
    /// F3+Échap : pause sans menu (rien d'affiché, Échap reprend).
    hidden: bool,
}

const RESUME: u32 = 0;
const OPTIONS: u32 = 1;
const LAN: u32 = 2;
const QUIT: u32 = 3;

impl PauseScreen {
    pub fn new() -> Self {
        PauseScreen { w: Widgets::default(), hidden: false }
    }
    pub fn without_menu() -> Self {
        PauseScreen { w: Widgets::default(), hidden: true }
    }
}

impl Default for PauseScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for PauseScreen {
    fn name(&self) -> &'static str {
        "pause"
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        if self.hidden {
            return;
        }
        self.w.button(RESUME, w / 2 - 102, h / 4 + 8, 204, 20, "Reprendre la partie");
        if cx.lan_available {
            self.w.button(OPTIONS, w / 2 - 102, h / 4 + 32, 98, 20, "Options...");
            let lan = self.w.button(LAN, w / 2 + 4, h / 4 + 32, 98, 20, "Ouvrir au LAN");
            lan.active = cx.lan_port.is_none();
        } else {
            self.w.button(OPTIONS, w / 2 - 102, h / 4 + 32, 204, 20, "Options...");
        }
        let single = cx.session.as_deref().map(|s| s.singleplayer).unwrap_or(false);
        self.w.button(QUIT, w / 2 - 102, h / 4 + 56, 204, 20, if single { "Sauvegarder et quitter" } else { "Se déconnecter" });
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn over_world(&self) -> bool {
        true
    }
    fn render(&mut self, ui: &mut Ui, _cx: &mut Cx) {
        if self.hidden {
            return;
        }
        ui.ingame_darken();
        let w = ui.w();
        ui.centered("Menu du jeu", w / 2, 40, 0xFFFFFF);
        self.w.render(ui);
    }
    fn on_widget(&mut self, _cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(RESUME) => Action::CloseAll,
            Event::Click(OPTIONS) => Action::Push(Box::new(super::options::OptionsScreen::new())),
            Event::Click(LAN) => {
                self.w.set_active(LAN, false);
                Action::OpenLan
            }
            Event::Click(QUIT) => Action::ToTitle,
            _ => Action::None,
        }
    }
    fn on_escape(&mut self, _cx: &mut Cx) -> Action {
        Action::CloseAll
    }
}

// ------------------------------------------------------------------ mort

pub struct DeathScreen {
    w: Widgets,
    message: String,
    ticks: u32,
    hardcore: bool,
}

impl DeathScreen {
    pub fn new(message: &str, hardcore: bool) -> Self {
        DeathScreen { w: Widgets::default(), message: message.into(), ticks: 0, hardcore }
    }
}

impl Screen for DeathScreen {
    fn name(&self) -> &'static str {
        "death"
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        let active = self.ticks >= 20;
        if !self.hardcore {
            self.w.button(0, w / 2 - 100, h / 4 + 72, 200, 20, "Réapparaître").active = active;
        }
        self.w.button(1, w / 2 - 100, h / 4 + 96, 200, 20, "Écran titre").active = active;
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        false
    }
    fn over_world(&self) -> bool {
        true
    }
    fn tick(&mut self, _cx: &mut Cx) -> Action {
        self.ticks += 1;
        if self.ticks == 20 {
            for id in [0, 1] {
                self.w.set_active(id, true);
            }
        }
        Action::None
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let (w, h) = (ui.w(), ui.h());
        ui.d.fill_gradient(0, 0, w, h, 0x6050_0000, 0xA080_3030);
        // Titre à l'échelle 2 (`matrices.scale(2, 2, 2)`).
        let start = ui.d.verts.len();
        let title = if self.hardcore { "Partie terminée !" } else { "Vous êtes mort !" };
        ui.centered(title, w / 2 / 2, 30, 0xFFFFFF);
        for v in &mut ui.d.verts[start..] {
            v.pos = [v.pos[0] * 2.0, v.pos[1] * 2.0];
        }
        if !self.message.is_empty() {
            ui.centered(&self.message.clone(), w / 2, 85, 0xFFFFFF);
        }
        let score = cx.session.as_deref().map(|s| s.xp_total).unwrap_or(0);
        ui.centered(&format!("Score : §e{score}"), w / 2, 100, 0xFFFFFF);
        self.w.render(ui);
    }
    fn on_widget(&mut self, _cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(0) => Action::Respawn,
            Event::Click(1) if self.hardcore => Action::ToTitle,
            Event::Click(1) => {
                Action::Push(Box::new(Confirm::new("Êtes-vous sûr de vouloir quitter ?", "", "Écran titre", "Annuler", || {
                    Action::ToTitle
                })))
            }
            _ => Action::None,
        }
    }
    fn on_escape(&mut self, _cx: &mut Cx) -> Action {
        Action::None
    }
}

// ------------------------------------------------------------------ tchat

/// Suggestions de commande (interface `CommandSuggestionHelper` vanilla 1.13+).
#[derive(Default)]
struct Suggest {
    /// Texte pour lequel les suggestions ont été reçues, début du mot remplacé (en caractères).
    for_text: String,
    start: usize,
    items: Vec<String>,
    sel: usize,
    /// Dernière requête envoyée : (identifiant, texte).
    sent: Option<(u32, String)>,
    /// Tick de la dernière modification du texte (debounce).
    changed_at: u64,
    last_seen: String,
}

const SUGGEST_ROWS: usize = 10;

pub struct ChatScreen {
    field: TextField,
    history_pos: Option<usize>,
    draft: String,
    blink: u64,
    sg: Suggest,
}

impl ChatScreen {
    /// Suggestions affichables : texte courant identique à celui de la réponse.
    fn visible(&self) -> bool {
        !self.sg.items.is_empty() && self.sg.for_text == self.field.text && self.field.text.starts_with('/')
    }

    /// Remplace le mot courant par la suggestion sélectionnée (touche Tab).
    fn apply_selected(&mut self) {
        if !self.visible() {
            return;
        }
        let chars: Vec<char> = self.field.text.chars().collect();
        let start = self.sg.start.min(chars.len());
        let cur = self.field.cursor.min(chars.len());
        if start > cur {
            return;
        }
        let mut t: String = chars[..start].iter().collect();
        t.push_str(&self.sg.items[self.sg.sel]);
        let cursor = t.chars().count();
        t.extend(chars[cur..].iter());
        self.field.set(&t);
        self.field.cursor = cursor.min(self.field.text.chars().count());
        self.sg.items.clear();
    }

    pub fn new(initial: &str) -> Self {
        let mut field = TextField::new(initial, 256);
        field.bordered = false;
        ChatScreen { field, history_pos: None, draft: String::new(), blink: 0, sg: Suggest::default() }
    }
}

impl Screen for ChatScreen {
    fn name(&self) -> &'static str {
        "chat"
    }
    fn init(&mut self, _cx: &mut Cx, _w: i32, _h: i32) {}
    fn pauses(&self) -> bool {
        false
    }
    fn over_world(&self) -> bool {
        true
    }
    fn tick(&mut self, cx: &mut Cx) -> Action {
        self.blink += 1;
        let ticks = self.blink;
        if self.field.text != self.sg.last_seen {
            self.sg.last_seen = self.field.text.clone();
            self.sg.changed_at = ticks;
        }
        let Some(s) = cx.session.as_deref_mut() else { return Action::None };
        // Réponse du serveur (seule la plus récente demande compte).
        if let (Some((id, start, m)), Some((sid, text))) = (s.tab_result.take(), self.sg.sent.clone()) {
            if id == sid {
                self.sg.for_text = text;
                self.sg.start = start as usize;
                self.sg.items = m;
                self.sg.sel = 0;
            }
        }
        if !self.field.text.starts_with('/') {
            self.sg.items.clear();
            self.sg.sent = None;
        } else if self.sg.sent.as_ref().map(|x| x.1.as_str()) != Some(self.field.text.as_str()) && ticks >= self.sg.changed_at + 3 {
            // Debounce de 3 ticks (le serveur limite à une requête tous les 2 ticks).
            s.tab_id = s.tab_id.wrapping_add(1);
            let (id, text) = (s.tab_id, self.field.text.clone());
            self.sg.sent = Some((id, text.clone()));
            s.send(C2S::TabComplete { id, text });
        }
        Action::None
    }
    fn render(&mut self, ui: &mut Ui, _cx: &mut Cx) {
        let (w, h) = (ui.w(), ui.h());
        ui.fill(2, h - 14, w - 2, h - 2, 0x8000_0000);
        self.field.render(ui, 4, h - 12, w - 4, 12, true, self.blink, 0xFFFF_FFFF);
        if !self.visible() {
            return;
        }
        let chars: Vec<char> = self.field.text.chars().collect();
        let start = self.sg.start.min(chars.len());
        // Texte « fantôme » : fin de la suggestion sélectionnée après le curseur.
        let word: String = chars[start..].iter().collect();
        let sel = &self.sg.items[self.sg.sel];
        if self.field.cursor >= chars.len() && sel.starts_with(&word) && sel.len() > word.len() {
            let x = 4 + ui.width(&self.field.text);
            ui.text(&sel[word.len()..], x, h - 12, 0xFF80_8080);
        }
        // Boîte des suggestions au-dessus du champ, alignée sur le mot courant.
        let n = self.sg.items.len();
        let rows = n.min(SUGGEST_ROWS);
        let first = self.sg.sel.saturating_sub(rows - 1).min(n - rows);
        let first = if self.sg.sel < first { self.sg.sel } else { first };
        let bw = self.sg.items.iter().map(|m| ui.width(m)).max().unwrap_or(0) + 1;
        let prefix: String = chars[..start].iter().collect();
        let x = (4 + ui.width(&prefix) - 1).clamp(2, (w - bw - 2).max(2));
        let y1 = h - 14;
        let y0 = y1 - rows as i32 * 12;
        ui.fill(x, y0, x + bw + 1, y1, 0xD020_2020);
        for (k, m) in self.sg.items.iter().enumerate().skip(first).take(rows) {
            let y = y0 + (k - first) as i32 * 12;
            ui.text(m, x + 1, y + 2, if k == self.sg.sel { 0xFFFF_FF00 } else { 0xFFAA_AAAA });
        }
        if n > rows {
            let t = format!("({}/{})", self.sg.sel + 1, n);
            ui.text(&t, x + 1, y0 - 10, 0xFF80_8080);
        }
    }
    fn key(&mut self, cx: &mut Cx, k: &KeyInput) -> Action {
        let Some(s) = cx.session.as_deref_mut() else { return Action::Pop };
        match k.code {
            KeyCode::Escape => Action::Pop,
            KeyCode::Enter | KeyCode::NumpadEnter => {
                let text = self.field.text.trim().to_string();
                if !text.is_empty() {
                    if s.sent_history.last() != Some(&text) {
                        s.sent_history.push(text.clone());
                    }
                    s.chat_scroll = 0;
                    s.send(C2S::Chat { text });
                }
                Action::Pop
            }
            KeyCode::Tab => {
                self.apply_selected();
                Action::None
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown if self.visible() => {
                let n = self.sg.items.len();
                self.sg.sel = if k.code == KeyCode::ArrowUp { (self.sg.sel + n - 1) % n } else { (self.sg.sel + 1) % n };
                Action::None
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                let n = s.sent_history.len();
                if n == 0 {
                    return Action::None;
                }
                let up = k.code == KeyCode::ArrowUp;
                let cur = self.history_pos.unwrap_or(n);
                if self.history_pos.is_none() {
                    self.draft = self.field.text.clone();
                }
                let next = if up { cur.saturating_sub(1) } else { (cur + 1).min(n) };
                self.history_pos = Some(next);
                let t = if next >= n { self.draft.clone() } else { s.sent_history[next].clone() };
                self.field.set(&t);
                Action::None
            }
            KeyCode::PageUp => {
                s.chat_scroll += 19;
                Action::None
            }
            KeyCode::PageDown => {
                s.chat_scroll = (s.chat_scroll - 19).max(0);
                Action::None
            }
            _ => {
                self.field.key(k);
                Action::None
            }
        }
    }
    fn mouse_down(&mut self, _cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        // Clic sur des coordonnées du tchat : la commande de téléportation est proposée dans le champ.
        if button == 0 {
            if let Some(cmd) = crate::gui::hud::chat_link_at(x, y) {
                self.field.set(&cmd);
            }
        }
        Action::None
    }
    fn char_typed(&mut self, _cx: &mut Cx, c: char) -> Action {
        self.field.insert(c);
        Action::None
    }
    fn scroll(&mut self, cx: &mut Cx, _x: i32, _y: i32, delta: f64) -> Action {
        if let Some(s) = cx.session.as_deref_mut() {
            let max = s.chat.len() as i32;
            s.chat_scroll = (s.chat_scroll + delta.signum() as i32 * if delta.abs() >= 1.0 { delta.abs() as i32 } else { 1 }).clamp(0, max);
        }
        Action::None
    }
}

// ------------------------------------------------------------------ chargement

/// Écran de chargement (« Génération du terrain... ») : carte des tronçons reçus autour du
/// joueur (comme `LevelLoadingScreen`) et pourcentage réel.
pub struct LoadingScreen {
    pub status: String,
    pub ticks: u32,
}

/// Rayon (en tronçons) affiché/attendu autour du point d'apparition.
pub const LOAD_RADIUS: i32 = 3;
/// Rayon devant être chargé avant d'entrer en jeu.
pub const READY_RADIUS: i32 = 2;

/// (chargés, total) dans le carré de rayon `r` autour de `center`.
pub fn chunk_progress(loaded: &dyn Fn(ChunkPos) -> bool, center: ChunkPos, r: i32) -> (usize, usize) {
    let mut n = 0;
    for dx in -r..=r {
        for dz in -r..=r {
            if loaded(center.offset(dx, dz)) {
                n += 1;
            }
        }
    }
    (n, ((2 * r + 1) * (2 * r + 1)) as usize)
}

impl LoadingScreen {
    pub fn new(status: &str) -> Self {
        LoadingScreen { status: status.into(), ticks: 0 }
    }
}

impl Screen for LoadingScreen {
    fn name(&self) -> &'static str {
        "loading"
    }
    fn init(&mut self, _cx: &mut Cx, _w: i32, _h: i32) {}
    fn pauses(&self) -> bool {
        false
    }
    fn tick(&mut self, _cx: &mut Cx) -> Action {
        self.ticks += 1;
        Action::None
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.dirt_background(0, 64);
        let (w, h) = (ui.w(), ui.h());
        let Some(s) = cx.session.as_deref() else {
            ui.centered(&self.status.clone(), w / 2, h / 2 - 30, 0xFFFFFF);
            let dots = ".".repeat((self.ticks / 10 % 4) as usize);
            ui.centered(&dots, w / 2, h / 2 - 18, 0xA0A0A0);
            return;
        };
        if !s.has_position {
            ui.centered("Connexion au monde...", w / 2, h / 2 - 30, 0xFFFFFF);
            return;
        }
        let center = BlockPos::from_vec(s.player.body.pos).chunk();
        let (n, total) = chunk_progress(&|p| s.world.is_loaded(p), center, LOAD_RADIUS);
        let pct = n * 100 / total.max(1);
        ui.centered(&format!("Génération du terrain... {pct} %"), w / 2, h / 2 - 50, 0xFFFFFF);
        // Carte des tronçons : 4 px par tronçon (couleurs de `LevelLoadingScreen`).
        let size = 2 * LOAD_RADIUS + 1;
        let cell = 6;
        let x0 = w / 2 - size * cell / 2;
        let y0 = h / 2 - 30;
        ui.fill(x0 - 1, y0 - 1, x0 + size * cell + 1, y0 + size * cell + 1, 0xFF00_0000);
        for dz in -LOAD_RADIUS..=LOAD_RADIUS {
            for dx in -LOAD_RADIUS..=LOAD_RADIUS {
                let loaded = s.world.is_loaded(center.offset(dx, dz));
                let col = if loaded { 0xFF19_A019 } else { 0xFF40_4040 };
                let (x, y) = (x0 + (dx + LOAD_RADIUS) * cell, y0 + (dz + LOAD_RADIUS) * cell);
                ui.fill(x, y, x + cell - 1, y + cell - 1, col);
            }
        }
        // Barre de progression.
        let (bx, by, bw) = (w / 2 - 50, y0 + size * cell + 10, 100);
        ui.fill(bx - 1, by - 1, bx + bw + 1, by + 3, 0xFF80_8080);
        ui.fill(bx, by, bx + bw, by + 2, 0xFF00_0000);
        ui.fill(bx, by, bx + bw * pct as i32 / 100, by + 2, 0xFF80_FF80);
    }
    fn on_escape(&mut self, _cx: &mut Cx) -> Action {
        Action::None
    }
}

// ------------------------------------------------------------------ panneau

pub struct SignScreen {
    pos: BlockPos,
    lines: [TextField; 4],
    current: usize,
    w: Widgets,
    blink: u64,
}

impl SignScreen {
    pub fn new(pos: BlockPos) -> Self {
        let f = || TextField { max_len: 384, bordered: false, ..Default::default() };
        SignScreen { pos, lines: [f(), f(), f(), f()], current: 0, w: Widgets::default(), blink: 0 }
    }
    fn finish(&self) -> Action {
        Action::Many(vec![Action::Send(C2S::UpdateSign { pos: self.pos, lines: self.lines.clone().map(|l| l.text) }), Action::CloseAll])
    }
}

impl Screen for SignScreen {
    fn name(&self) -> &'static str {
        "sign"
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        self.w.button(0, w / 2 - 100, h / 4 + 120, 200, 20, "Terminé");
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn over_world(&self) -> bool {
        true
    }
    fn tick(&mut self, _cx: &mut Cx) -> Action {
        self.blink += 1;
        Action::None
    }
    fn render(&mut self, ui: &mut Ui, _cx: &mut Cx) {
        ui.ingame_darken();
        let w = ui.w();
        ui.centered("Modifier le message du panneau", w / 2, 40, 0xFFFFFF);
        // Planche de panneau (le modèle 3D vanilla n'est pas rendu dans l'interface).
        let (bx, by) = (w / 2 - 50, 70);
        ui.fill(bx - 2, by - 2, bx + 102, by + 52, 0xFF4A_3520);
        ui.fill(bx, by, bx + 100, by + 50, 0xFFA8_8454);
        for (i, l) in self.lines.iter().enumerate() {
            let y = by + 5 + i as i32 * 10;
            let t = if i == self.current && (self.blink / 6) & 1 == 0 { format!("> {} <", l.text) } else { l.text.clone() };
            let tw = ui.width(&t);
            ui.text_flat(&t, w / 2 - tw / 2, y, 0xFF00_0000);
        }
        self.w.render(ui);
    }
    fn on_widget(&mut self, _cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(0) => self.finish(),
            _ => Action::None,
        }
    }
    fn key(&mut self, cx: &mut Cx, k: &KeyInput) -> Action {
        match k.code {
            KeyCode::Escape => self.finish(),
            KeyCode::ArrowUp => {
                self.current = (self.current + 3) % 4;
                Action::None
            }
            KeyCode::ArrowDown | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Tab => {
                self.current = (self.current + 1) % 4;
                Action::None
            }
            _ => {
                self.lines[self.current].key(k);
                let _ = cx;
                Action::None
            }
        }
    }
    fn char_typed(&mut self, cx: &mut Cx, c: char) -> Action {
        let line = &mut self.lines[self.current];
        let mut t = line.text.clone();
        t.push(c);
        // Largeur max 90 px (SignEditScreen).
        if crate::gui::text::width(&cx.assets.font, &t) <= 90 {
            line.insert(c);
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_progress_counts_square() {
        let c = ChunkPos::new(-3, 5);
        let (n, t) = chunk_progress(&|p| p.x >= -3, c, 2);
        assert_eq!(t, 25);
        assert_eq!(n, 15);
    }
}
