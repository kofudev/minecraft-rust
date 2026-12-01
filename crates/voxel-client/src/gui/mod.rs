//! Interface 2D (écrans, HUD, inventaires) dessinée aux coordonnées UV vanilla.
pub mod draw;
pub mod hud;
pub mod item;
pub mod logo;
pub mod text;
pub mod widgets;

pub use draw::{argb, Blend, DrawList, GuiRenderer, TexId};

use voxel_assets::Assets;
use voxel_core::ItemStack;

/// Contexte de dessin d'une frame pour les écrans et le HUD.
pub struct Ui<'a> {
    pub d: &'a mut DrawList,
    pub assets: &'a Assets,
    /// Souris en pixels GUI.
    pub mouse: (i32, i32),
    /// Ticks client écoulés (animations) et fraction du tick courant.
    pub ticks: u64,
    pub partial: f32,
    /// Millisecondes depuis le lancement (animations temps réel : splash).
    pub millis: u64,
}

impl Ui<'_> {
    pub fn w(&self) -> i32 {
        self.d.width
    }
    pub fn h(&self) -> i32 {
        self.d.height
    }
    pub fn tex(&mut self, name: &str) -> TexId {
        self.d.tex(name)
    }
    pub fn width(&self, s: &str) -> i32 {
        text::width(&self.assets.font, s)
    }
    /// Texte avec ombre (`drawWithShadow`).
    pub fn text(&mut self, s: &str, x: i32, y: i32, color: u32) -> i32 {
        text::draw(self.d, &self.assets.font, s, x as f32, y as f32, color, true) as i32
    }
    /// Texte sans ombre (`draw`, titres des conteneurs).
    pub fn text_flat(&mut self, s: &str, x: i32, y: i32, color: u32) -> i32 {
        text::draw(self.d, &self.assets.font, s, x as f32, y as f32, color, false) as i32
    }
    pub fn centered(&mut self, s: &str, cx: i32, y: i32, color: u32) {
        text::draw_centered(self.d, &self.assets.font, s, cx, y, color);
    }
    pub fn item(&mut self, stack: &ItemStack, x: i32, y: i32) {
        item::draw_item(self.d, self.assets, stack, x, y);
    }
    pub fn item_with_overlay(&mut self, stack: &ItemStack, x: i32, y: i32) {
        item::draw_item(self.d, self.assets, stack, x, y);
        item::draw_item_overlay(self.d, self.assets, stack, x, y, None);
    }
    pub fn tooltip(&mut self, lines: &[String], x: i32, y: i32) {
        item::draw_tooltip(self.d, &self.assets.font, lines, x, y);
    }
    pub fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.d.fill(x0, y0, x1, y1, color);
    }
    /// Fond « terre » des menus (`renderBackgroundTexture`) : `options_background` en
    /// mosaïque 32x32, teinte 64/255 (vanilla), défilement `v_offset`.
    pub fn dirt_background(&mut self, v_offset: i32, shade: u8) {
        let t = self.d.tex("gui/options_background");
        let (w, h) = (self.w() as f32, self.h() as f32);
        let c = [shade, shade, shade, 255];
        self.d.rect_uv(t, 0.0, 0.0, w, h, 0.0, v_offset as f32 / 32.0, w / 32.0, (h + v_offset as f32) / 32.0, c);
    }
    /// Assombrissement en jeu (`renderBackground` avec monde : dégradé 0xC0101010 -> 0xD0101010).
    pub fn ingame_darken(&mut self) {
        let (w, h) = (self.w(), self.h());
        self.d.fill_gradient(0, 0, w, h, 0xC010_1010, 0xD010_1010);
    }
}
