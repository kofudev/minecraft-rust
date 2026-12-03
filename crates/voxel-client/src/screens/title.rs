//! Écran titre (`TitleScreen` 1.16.5) : logo original, phrase d'accueil, boutons.
use super::{Action, Cx, Screen};
use crate::gui::widgets::{Event, Widgets};
use crate::gui::{logo, Blend, Ui};
use std::sync::Arc;

pub struct TitleScreen {
    w: Widgets,
    splash: &'static str,
}

impl TitleScreen {
    pub fn new(seed: u64) -> Self {
        TitleScreen { w: Widgets::default(), splash: logo::SPLASHES[(seed % logo::SPLASHES.len() as u64) as usize] }
    }
}

const SOLO: u32 = 0;
const MULTI: u32 = 1;
const OPTIONS: u32 = 2;
const QUIT: u32 = 3;

/// Dessine le fond des menus principaux : panorama flouté et assombri, sinon terre.
pub fn draw_menu_background(ui: &mut Ui, panorama: bool) {
    let (w, h) = (ui.w(), ui.h());
    if panorama {
        let t = ui.tex("$panorama");
        ui.d.blit_blend(t, Blend::Blur, 0.0, 0.0, w as f32, h as f32, [0.0, 0.0, 1.0, 1.0], [255; 4]);
        // Équivalent de `panorama_overlay` : bords haut et bas assombris.
        ui.d.fill_gradient(0, 0, w, h / 2, 0x7000_0000, 0x1000_0000);
        ui.d.fill_gradient(0, h / 2, w, h, 0x1000_0000, 0x7000_0000);
    } else {
        ui.dirt_background(0, 64);
    }
}

impl Screen for TitleScreen {
    fn name(&self) -> &'static str {
        "title"
    }
    fn init(&mut self, cx: &mut Cx, w: i32, h: i32) {
        self.w.clear();
        let j = h / 4 + 48;
        let solo = self.w.button(SOLO, w / 2 - 100, j, 200, 20, "Solo");
        solo.active = crate::bridge::integrated_available();
        self.w.button(MULTI, w / 2 - 100, j + 24, 200, 20, "Multijoueur");
        self.w.button(OPTIONS, w / 2 - 100, j + 60, 98, 20, "Options...");
        self.w.button(QUIT, w / 2 + 2, j + 60, 98, 20, "Quitter le jeu");
        let _ = cx;
    }
    fn widgets(&mut self) -> Option<&mut Widgets> {
        Some(&mut self.w)
    }
    fn pauses(&self) -> bool {
        false
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        draw_menu_background(ui, cx.panorama);
        let (w, h) = (ui.w(), ui.h());
        // Logo (généré une fois, puis conservé comme texture).
        let logo_img = LOGO.get_or_init(|| Arc::new(logo::generate("FERROCUBE"))).clone();
        let (lw, lh) = (logo_img.width() as f32, logo_img.height() as f32);
        let t = if ui.d.textures.has_custom("$logo") { ui.d.tex("$logo") } else { ui.d.textures.set_custom("$logo", logo_img, false) };
        let lx = (w as f32 - lw) / 2.0;
        ui.d.blit_sized(t, lx, 30.0, 0.0, 0.0, lw, lh, lw, lh, [255; 4]);
        // Phrase d'accueil jaune oscillante, inclinée de -20° (`TitleScreen.render`).
        let ms = ui.millis % 1000;
        let mut scale = 1.8 - ((ms as f32 / 1000.0 * std::f32::consts::TAU).sin() * 0.1).abs();
        scale = scale * 100.0 / (ui.width(self.splash) + 32) as f32;
        let start = ui.d.verts.len();
        let sw = ui.width(self.splash);
        crate::gui::text::draw(ui.d, &ui.assets.font, self.splash, -(sw as f32) / 2.0, -8.0, 0xFFFF_FF00, true);
        let (sn, cs) = (-20f32).to_radians().sin_cos();
        let (ox, oy) = (lx + lw / 2.0 + 90.0, 70.0);
        for v in &mut ui.d.verts[start..] {
            let (x, y) = (v.pos[0] * scale, v.pos[1] * scale);
            v.pos = [ox + x * cs - y * sn, oy + x * sn + y * cs];
        }
        ui.text("Ferrocube 1.16.5", 2, h - 10, 0xFFFFFF);
        // Ressources 1.16.5 importées présentes mais non chargées : le dire au lieu de basculer en silence.
        if ui.assets.import_error.is_some() {
            let msg = "Ressources 1.16.5 ignorées : voir logs/latest.log";
            let mw = ui.width(msg);
            ui.text(msg, w - mw - 2, h - 10, 0xFF5555);
        }
        self.w.render(ui);
    }
    fn on_widget(&mut self, cx: &mut Cx, ev: Event) -> Action {
        match ev {
            Event::Click(SOLO) => Action::Push(Box::new(super::worlds::SelectWorld::new(cx))),
            Event::Click(MULTI) => Action::Push(Box::new(super::multiplayer::ServerList::new(cx))),
            Event::Click(OPTIONS) => Action::Push(Box::new(super::options::OptionsScreen::new())),
            Event::Click(QUIT) => Action::Quit,
            _ => Action::None,
        }
    }
    fn on_escape(&mut self, _cx: &mut Cx) -> Action {
        Action::None
    }
}

static LOGO: std::sync::OnceLock<Arc<image::RgbaImage>> = std::sync::OnceLock::new();
