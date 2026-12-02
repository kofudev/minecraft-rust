//! Widgets vanilla : bouton (`ButtonWidget`), curseur (`SliderWidget`), champ texte
//! (`TextFieldWidget`), avec focus clavier (Tab / Maj+Tab, Entrée, flèches).
use super::Ui;
use winit::keyboard::KeyCode;

/// Touche clavier transmise aux écrans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub code: KeyCode,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub repeat: bool,
}

impl KeyInput {
    pub fn new(code: KeyCode) -> Self {
        KeyInput { code, shift: false, ctrl: false, alt: false, repeat: false }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TextField {
    pub text: String,
    /// Position du curseur en caractères.
    pub cursor: usize,
    pub max_len: usize,
    /// Cadre noir bordé (sinon champ nu, comme le tchat).
    pub bordered: bool,
    /// Texte grisé affiché quand le champ est vide et sans focus.
    pub hint: String,
    /// Champ de mot de passe : chaque caractère est affiché comme « * ».
    pub masked: bool,
    /// Tout le texte est sélectionné (Ctrl+A) : la prochaine saisie le remplace.
    pub select_all: bool,
}

/// Presse-papiers du système (vide ou indisponible : `None`).
pub fn clipboard_get() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

pub fn clipboard_set(text: &str) {
    if let Ok(mut c) = arboard::Clipboard::new() {
        let _ = c.set_text(text.to_string());
    }
}

impl TextField {
    pub fn new(text: &str, max_len: usize) -> Self {
        TextField {
            text: text.to_string(),
            cursor: text.chars().count(),
            max_len,
            bordered: true,
            hint: String::new(),
            masked: false,
            select_all: false,
        }
    }
    pub fn set(&mut self, s: &str) {
        self.text = s.chars().take(self.max_len).collect();
        self.cursor = self.text.chars().count();
    }
    fn byte_at(&self, ci: usize) -> usize {
        self.text.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(self.text.len())
    }
    /// Insère un caractère (filtre `SharedConstants.isValidChar` : pas de § ni de contrôle).
    pub fn insert(&mut self, c: char) -> bool {
        if c == '§' || c.is_control() {
            return false;
        }
        if self.select_all {
            self.set("");
            self.select_all = false;
        }
        if self.text.chars().count() >= self.max_len {
            return false;
        }
        let b = self.byte_at(self.cursor);
        self.text.insert(b, c);
        self.cursor += 1;
        true
    }
    /// Gère une touche d'édition ; renvoie vrai si le texte a changé.
    pub fn key(&mut self, k: &KeyInput) -> bool {
        // Copier-coller (`TextFieldWidget.keyPressed` : Ctrl+A / C / X / V). Un champ masqué ne se copie pas.
        if k.ctrl {
            match k.code {
                KeyCode::KeyA => {
                    self.select_all = !self.text.is_empty();
                    return false;
                }
                KeyCode::KeyC => {
                    if !self.masked {
                        clipboard_set(&self.text);
                    }
                    return false;
                }
                KeyCode::KeyX if self.select_all || !self.text.is_empty() => {
                    if !self.masked {
                        clipboard_set(&self.text);
                    }
                    self.set("");
                    self.select_all = false;
                    return true;
                }
                KeyCode::KeyV => {
                    let Some(clip) = clipboard_get() else { return false };
                    let mut changed = false;
                    for c in clip.chars().map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c }) {
                        changed |= self.insert(c);
                    }
                    return changed;
                }
                _ => {}
            }
        }
        if self.select_all && matches!(k.code, KeyCode::Backspace | KeyCode::Delete) {
            self.set("");
            self.select_all = false;
            return true;
        }
        self.select_all = false;
        let n = self.text.chars().count();
        match k.code {
            KeyCode::Backspace if self.cursor > 0 => {
                let start = if k.ctrl { self.word_left() } else { self.cursor - 1 };
                let (a, b) = (self.byte_at(start), self.byte_at(self.cursor));
                self.text.replace_range(a..b, "");
                self.cursor = start;
                true
            }
            KeyCode::Delete if self.cursor < n => {
                let (a, b) = (self.byte_at(self.cursor), self.byte_at(self.cursor + 1));
                self.text.replace_range(a..b, "");
                true
            }
            KeyCode::ArrowLeft => {
                self.cursor = if k.ctrl { self.word_left() } else { self.cursor.saturating_sub(1) };
                false
            }
            KeyCode::ArrowRight => {
                self.cursor = (self.cursor + 1).min(n);
                false
            }
            KeyCode::Home => {
                self.cursor = 0;
                false
            }
            KeyCode::End => {
                self.cursor = n;
                false
            }
            _ => false,
        }
    }
    fn word_left(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i > 0 && chars[i - 1] == ' ' {
            i -= 1;
        }
        while i > 0 && chars[i - 1] != ' ' {
            i -= 1;
        }
        i
    }

    /// Dessin (`TextFieldWidget.renderButton`) : cadre, texte E0E0E0, curseur clignotant.
    #[allow(clippy::too_many_arguments)]
    pub fn render(&self, ui: &mut Ui, x: i32, y: i32, w: i32, h: i32, focused: bool, blink: u64, color: u32) {
        if self.bordered {
            ui.fill(x - 1, y - 1, x + w + 1, y + h + 1, if focused { 0xFFFF_FFFF } else { 0xFFA0_A0A0 });
            ui.fill(x, y, x + w, y + h, 0xFF00_0000);
        }
        let (tx, ty) = if self.bordered { (x + 4, y + (h - 8) / 2) } else { (x, y) };
        let inner = if self.bordered { w - 8 } else { w };
        // Défilement horizontal : garder le curseur visible.
        let chars: Vec<char> = if self.masked { self.text.chars().map(|_| '*').collect() } else { self.text.chars().collect() };
        let mut start = 0;
        loop {
            let before: String = chars[start..self.cursor.min(chars.len())].iter().collect();
            if ui.width(&before) <= inner || start >= self.cursor {
                break;
            }
            start += 1;
        }
        let visible: String = chars[start..].iter().collect();
        let visible = super::text::trim_to_width(&ui.assets.font, &visible, inner);
        if self.text.is_empty() && !focused && !self.hint.is_empty() {
            ui.text(&self.hint, tx, ty, 0xFF70_7070);
        }
        if self.select_all && focused && !visible.is_empty() {
            // Sélection : fond bleu derrière le texte visible.
            ui.fill(tx - 1, ty - 1, tx + ui.width(&visible) + 1, ty + 9, 0xFF00_00FF);
        }
        ui.text(&visible, tx, ty, color);
        if focused && (blink / 6) & 1 == 0 {
            let before: String = chars[start..self.cursor.min(chars.len())].iter().collect();
            let cx = tx + ui.width(&before);
            if self.cursor >= chars.len() {
                ui.text("_", cx, ty, color);
            } else {
                ui.fill(cx, ty - 1, cx + 1, ty + 1 + 9, 0xFFD0_D0D0);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Kind {
    Button,
    /// Curseur, valeur 0..1.
    Slider(f64),
    Field(TextField),
    /// Bouton icône 20x20 (verrou de difficulté...) : (u, v) dans gui/widgets.
    Icon(i32, i32),
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub label: String,
    pub active: bool,
    pub visible: bool,
    pub kind: Kind,
    /// Couleur du libellé (rouge pour un conflit de touches...).
    pub color: Option<u32>,
}

impl Widget {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.visible && x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    fn focusable(&self) -> bool {
        self.visible && self.active
    }
}

/// Évènement produit par un widget.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Click(u32),
    /// Clic droit sur un bouton (cycle inverse des options).
    RightClick(u32),
    Slide(u32, f64),
    Text(u32),
    /// Entrée dans un champ.
    Submit(u32),
}

#[derive(Default)]
pub struct Widgets {
    pub list: Vec<Widget>,
    pub focus: Option<usize>,
    dragging: Option<usize>,
    pub blink: u64,
    /// Ordonnée de défilement appliquée aux widgets `scrolled` (listes d'options).
    pub scroll_y: i32,
}

impl Widgets {
    pub fn clear(&mut self) {
        self.list.clear();
        self.focus = None;
        self.dragging = None;
    }
    fn push(&mut self, w: Widget) -> &mut Widget {
        if let Some(i) = self.list.iter().position(|x| x.id == w.id) {
            self.list[i] = w;
            return &mut self.list[i];
        }
        self.list.push(w);
        self.list.last_mut().unwrap()
    }
    pub fn button(&mut self, id: u32, x: i32, y: i32, w: i32, h: i32, label: &str) -> &mut Widget {
        self.push(Widget { id, x, y, w, h, label: label.into(), active: true, visible: true, kind: Kind::Button, color: None })
    }
    pub fn slider(&mut self, id: u32, x: i32, y: i32, w: i32, label: &str, value: f64) -> &mut Widget {
        self.push(Widget {
            id,
            x,
            y,
            w,
            h: 20,
            label: label.into(),
            active: true,
            visible: true,
            kind: Kind::Slider(value.clamp(0.0, 1.0)),
            color: None,
        })
    }
    pub fn field(&mut self, id: u32, x: i32, y: i32, w: i32, h: i32, field: TextField) -> &mut Widget {
        self.push(Widget { id, x, y, w, h, label: String::new(), active: true, visible: true, kind: Kind::Field(field), color: None })
    }
    pub fn get(&self, id: u32) -> Option<&Widget> {
        self.list.iter().find(|w| w.id == id)
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Widget> {
        self.list.iter_mut().find(|w| w.id == id)
    }
    pub fn set_label(&mut self, id: u32, label: &str) {
        if let Some(w) = self.get_mut(id) {
            w.label = label.to_string();
        }
    }
    pub fn set_active(&mut self, id: u32, active: bool) {
        if let Some(w) = self.get_mut(id) {
            w.active = active;
        }
    }
    pub fn text(&self, id: u32) -> String {
        match self.get(id).map(|w| &w.kind) {
            Some(Kind::Field(f)) => f.text.clone(),
            _ => String::new(),
        }
    }
    pub fn field_mut(&mut self, id: u32) -> Option<&mut TextField> {
        match self.get_mut(id).map(|w| &mut w.kind) {
            Some(Kind::Field(f)) => Some(f),
            _ => None,
        }
    }
    pub fn set_focus(&mut self, id: u32) {
        self.focus = self.list.iter().position(|w| w.id == id);
    }
    pub fn focused_id(&self) -> Option<u32> {
        self.focus.and_then(|i| self.list.get(i)).map(|w| w.id)
    }
    pub fn tick(&mut self) {
        self.blink += 1;
    }

    pub fn render(&self, ui: &mut Ui) {
        for (i, w) in self.list.iter().enumerate() {
            if !w.visible {
                continue;
            }
            let focused = self.focus == Some(i);
            let hovered = w.contains(ui.mouse.0, ui.mouse.1) || focused;
            match &w.kind {
                Kind::Button => draw_button(ui, w.x, w.y, w.w, w.h, &w.label, w.active, hovered, w.color),
                Kind::Icon(u, v) => {
                    let t = ui.tex("gui/widgets");
                    let dv = if !w.active {
                        40
                    } else if hovered {
                        20
                    } else {
                        0
                    };
                    ui.d.blit(t, w.x, w.y, *u, v + dv, w.w, w.h);
                }
                Kind::Slider(value) => draw_slider(ui, w.x, w.y, w.w, w.h, &w.label, *value, w.active, hovered),
                Kind::Field(f) => f.render(ui, w.x, w.y, w.w, w.h, focused, self.blink, if w.active { 0xFFE0_E0E0 } else { 0xFF70_7070 }),
            }
        }
    }

    fn slider_value(w: &Widget, x: i32) -> f64 {
        ((x - (w.x + 4)) as f64 / (w.w - 8) as f64).clamp(0.0, 1.0)
    }

    /// Clic souris (bouton 0 gauche, 1 droit). Renvoie l'évènement éventuel.
    pub fn mouse_down(&mut self, x: i32, y: i32, button: u8) -> Option<Event> {
        let hit = self.list.iter().position(|w| w.contains(x, y));
        // Un clic hors d'un champ retire le focus (vanilla).
        self.focus = hit.filter(|&i| matches!(self.list[i].kind, Kind::Field(_)));
        let i = hit?;
        let w = &mut self.list[i];
        if !w.active {
            return None;
        }
        let sv = Self::slider_value(w, x);
        match &mut w.kind {
            Kind::Button | Kind::Icon(..) => match button {
                0 => Some(Event::Click(w.id)),
                1 => Some(Event::RightClick(w.id)),
                _ => None,
            },
            Kind::Slider(v) if button == 0 => {
                *v = sv;
                let (id, v) = (w.id, sv);
                self.dragging = Some(i);
                Some(Event::Slide(id, v))
            }
            Kind::Field(f) if button == 0 => {
                // Place le curseur au plus près du clic.
                let tx = if f.bordered { w.x + 4 } else { w.x };
                let rel = x - tx;
                let mut best = f.text.chars().count();
                let mut acc = 0;
                for (ci, c) in f.text.chars().enumerate() {
                    let a = 6 + (c == ' ') as i32 * -2;
                    if acc + a / 2 > rel {
                        best = ci;
                        break;
                    }
                    acc += a;
                }
                f.cursor = best;
                None
            }
            _ => None,
        }
    }

    pub fn mouse_drag(&mut self, x: i32, _y: i32) -> Option<Event> {
        let i = self.dragging?;
        let w = &mut self.list[i];
        let nv = Self::slider_value(w, x);
        if let Kind::Slider(v) = &mut w.kind {
            if (*v - nv).abs() > f64::EPSILON {
                *v = nv;
                return Some(Event::Slide(w.id, nv));
            }
        }
        None
    }

    pub fn mouse_up(&mut self) {
        self.dragging = None;
    }

    /// Navigation et édition au clavier.
    pub fn key(&mut self, k: &KeyInput) -> Option<Event> {
        if k.code == KeyCode::Tab {
            let n = self.list.len();
            if n == 0 {
                return None;
            }
            let start = self.focus.map(|f| f as isize).unwrap_or(if k.shift { n as isize } else { -1 });
            for step in 1..=n as isize {
                let i = (start + if k.shift { -step } else { step }).rem_euclid(n as isize) as usize;
                if self.list[i].focusable() {
                    self.focus = Some(i);
                    break;
                }
            }
            return None;
        }
        let i = self.focus?;
        let w = self.list.get_mut(i)?;
        if !w.focusable() {
            return None;
        }
        match &mut w.kind {
            Kind::Button | Kind::Icon(..) => match k.code {
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => Some(Event::Click(w.id)),
                _ => None,
            },
            Kind::Slider(v) => {
                let step = 1.0 / (w.w - 8).max(1) as f64;
                let nv = match k.code {
                    KeyCode::ArrowLeft => *v - step,
                    KeyCode::ArrowRight => *v + step,
                    _ => return None,
                }
                .clamp(0.0, 1.0);
                *v = nv;
                Some(Event::Slide(w.id, nv))
            }
            Kind::Field(f) => match k.code {
                KeyCode::Enter | KeyCode::NumpadEnter => Some(Event::Submit(w.id)),
                _ => f.key(k).then_some(Event::Text(w.id)),
            },
        }
    }

    pub fn char_typed(&mut self, c: char) -> Option<Event> {
        let i = self.focus?;
        let w = self.list.get_mut(i)?;
        if !w.active {
            return None;
        }
        if let Kind::Field(f) = &mut w.kind {
            if f.insert(c) {
                return Some(Event::Text(w.id));
            }
        }
        None
    }

    /// Le focus est sur un champ texte (les raccourcis clavier ne doivent pas s'appliquer).
    pub fn typing(&self) -> bool {
        self.focus.and_then(|i| self.list.get(i)).map(|w| matches!(w.kind, Kind::Field(_))).unwrap_or(false)
    }
}

/// Bouton vanilla (`AbstractButtonWidget.renderButton`) : deux moitiés de la texture
/// 200x20 de gui/widgets (v=46 inactif, 66 normal, 86 survolé), libellé centré.
#[allow(clippy::too_many_arguments)]
pub fn draw_button(ui: &mut Ui, x: i32, y: i32, w: i32, h: i32, label: &str, active: bool, hovered: bool, color: Option<u32>) {
    let t = ui.tex("gui/widgets");
    let v = 46
        + if !active {
            0
        } else if hovered {
            2
        } else {
            1
        } * 20;
    let half = w / 2;
    // Hauteur différente de 20 : haut de la texture puis bas (2 px de bordure).
    if h == 20 {
        ui.d.blit(t, x, y, 0, v, half, 20);
        ui.d.blit(t, x + half, y, 200 - (w - half), v, w - half, 20);
    } else {
        let top = h - 2;
        ui.d.blit(t, x, y, 0, v, half, top);
        ui.d.blit(t, x + half, y, 200 - (w - half), v, w - half, top);
        ui.d.blit(t, x, y + top, 0, v + 18, half, 2);
        ui.d.blit(t, x + half, y + top, 200 - (w - half), v + 18, w - half, 2);
    }
    let col = color.unwrap_or(if active { 0xFFFF_FFFF } else { 0xFFA0_A0A0 });
    let label = super::text::trim_to_width(&ui.assets.font, label, w - 6);
    ui.centered(&label, x + w / 2, y + (h - 8) / 2, col);
}

/// Curseur vanilla (`SliderWidget`) : fond v=46, poignée 8 px (v=66 / 86 survolé).
#[allow(clippy::too_many_arguments)]
pub fn draw_slider(ui: &mut Ui, x: i32, y: i32, w: i32, h: i32, label: &str, value: f64, active: bool, hovered: bool) {
    let t = ui.tex("gui/widgets");
    let half = w / 2;
    ui.d.blit(t, x, y, 0, 46, half, 20);
    ui.d.blit(t, x + half, y, 200 - (w - half), 46, w - half, 20);
    let kx = x + (value * (w - 8) as f64) as i32;
    let kv = 46 + if hovered && active { 2 } else { 1 } * 20;
    ui.d.blit(t, kx, y, 0, kv, 4, 20);
    ui.d.blit(t, kx + 4, y, 196, kv, 4, 20);
    let col = if active { 0xFFFF_FFFF } else { 0xFFA0_A0A0 };
    let label = super::text::trim_to_width(&ui.assets.font, label, w - 6);
    ui.centered(&label, x + w / 2, y + (h - 8) / 2, col);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_field_editing() {
        let mut f = TextField::new("Monde", 32);
        assert_eq!(f.cursor, 5);
        assert!(f.insert('é'));
        assert_eq!(f.text, "Mondeé");
        assert!(!f.insert('§'), "§ interdit comme vanilla");
        f.key(&KeyInput::new(KeyCode::Home));
        assert!(f.insert('X'));
        assert_eq!(f.text, "XMondeé");
        f.key(&KeyInput::new(KeyCode::End));
        assert!(f.key(&KeyInput::new(KeyCode::Backspace)));
        assert_eq!(f.text, "XMonde");
        f.key(&KeyInput::new(KeyCode::Home));
        assert!(f.key(&KeyInput::new(KeyCode::Delete)));
        assert_eq!(f.text, "Monde");
        let mut small = TextField::new("", 3);
        for c in "abcd".chars() {
            small.insert(c);
        }
        assert_eq!(small.text, "abc");
    }

    #[test]
    fn tab_navigation_skips_inactive() {
        let mut ws = Widgets::default();
        ws.button(1, 0, 0, 10, 10, "a");
        ws.button(2, 0, 20, 10, 10, "b").active = false;
        ws.button(3, 0, 40, 10, 10, "c");
        ws.key(&KeyInput::new(KeyCode::Tab));
        assert_eq!(ws.focused_id(), Some(1));
        ws.key(&KeyInput::new(KeyCode::Tab));
        assert_eq!(ws.focused_id(), Some(3));
        assert_eq!(ws.key(&KeyInput::new(KeyCode::Enter)), Some(Event::Click(3)));
        assert_eq!(ws.mouse_down(5, 5, 0), Some(Event::Click(1)));
        assert_eq!(ws.mouse_down(5, 25, 0), None, "bouton inactif");
    }
}
