//! Écrans de conteneur (`HandledScreen` 1.16.5) : inventaire joueur (E), table de craft,
//! fours, coffres... Les clics sont envoyés au serveur (`ClickSlot`, sémantique vanilla) qui
//! renvoie l'état ; seul l'aperçu du glisser-répartir est calculé localement.
use super::{Action, Cx, Screen};
use crate::game::inventory::{layout, Layout};
use crate::game::session::Session;
use crate::gui::item::{draw_slot_highlight, tooltip_lines};
use crate::gui::widgets::{KeyInput, TextField};
use crate::gui::Ui;
use crate::input::{Action as KeyAction, Binding};
use voxel_core::ItemStack;
use voxel_net::{ClickMode, WindowKind, C2S};
use winit::keyboard::KeyCode;

#[derive(Clone, Debug, PartialEq)]
struct Drag {
    /// 0 gauche, 1 droit, 2 milieu (créatif).
    button: u8,
    slots: Vec<usize>,
}

pub struct ContainerScreen {
    pub window: u8,
    kind: WindowKind,
    layout: Layout,
    origin: (i32, i32),
    drag: Option<Drag>,
    last_click: (u64, Option<usize>, u8),
    double: bool,
    hovered: Option<usize>,
    /// Le relâchement suivant ne doit rien faire (clic déjà traité à l'appui).
    skip_release: bool,
    /// Enclume : champ de renommage (35 caractères), objet de gauche suivi et tick pour le clignotement.
    rename: Option<(TextField, Option<(u16, String)>)>,
    blink: u64,
}

/// Nombre d'objets déposés par slot lors d'un glisser (`ScreenHandler.calculateStackSize`).
/// Aperçu du joueur (zone 51x72 en (26, 8), `InventoryScreen.drawEntityOnScreen`) : rendu 3D logiciel
/// du modèle joueur avec armure, orienté vers la souris, affiché comme texture GUI.
pub fn draw_player_preview(ui: &mut Ui, x: i32, y: i32, bw: i32, inventory: &[ItemStack], skin: Option<&image::RgbaImage>) {
    let bh = bw * 72 / 51;
    let k = ui.d.scale.max(1.0);
    let (w, h) = ((bw as f32 * k).round() as u32, (bh as f32 * k).round() as u32);
    let mut eq: [ItemStack; 6] = Default::default();
    for (slot, inv) in [(5usize, 5usize), (4, 6), (3, 7), (2, 8)] {
        eq[slot] = inventory.get(inv).cloned().unwrap_or_default();
    }
    // Le regard suit la souris depuis les yeux (`drawEntityOnScreen`), ramené à l'échelle de survie.
    let s = 51.0 / bw as f32;
    let (mx, my) = ((x + bw / 2 - ui.mouse.0) as f32 * s, (y + bw * 17 / 51 - ui.mouse.1) as f32 * s);
    let img = crate::render::entity::render_player_preview(ui.assets, skin, &eq, mx, my, w, h);
    let tex = ui.d.textures.set_custom("$player_preview", std::sync::Arc::new(img), false);
    ui.d.rect_uv(tex, x as f32, y as f32, (x + bw) as f32, (y + bh) as f32, 0.0, 0.0, 1.0, 1.0, [255; 4]);
}

pub fn drag_amount(button: u8, carried: u8, slots: usize, max: u8) -> u8 {
    let n = slots.max(1) as u32;
    let v = match button {
        0 => carried as u32 / n,
        1 => 1,
        _ => max as u32,
    };
    v.min(max as u32) as u8
}

/// Aperçu de répartition : contenu prévu de chaque slot et reste sur le curseur.
pub fn drag_preview(button: u8, carried: &ItemStack, targets: &[(usize, ItemStack)]) -> (Vec<(usize, ItemStack)>, u8) {
    let max = carried.max_stack();
    let per = drag_amount(button, carried.count, targets.len(), max);
    let mut left = carried.count as i32;
    let mut out = Vec::new();
    for (i, cur) in targets {
        let existing = if cur.is_empty() { 0 } else { cur.count };
        let mut n = existing as i32 + per as i32;
        n = n.min(max as i32);
        let added = n - existing as i32;
        if button != 2 {
            left -= added;
        }
        out.push((*i, carried.clone().with_count(n.max(0) as u8)));
    }
    (out, left.max(0) as u8)
}

impl ContainerScreen {
    pub fn new(window: u8, kind: WindowKind) -> Option<Self> {
        let layout = layout(kind).or_else(|| super::workstations::layout(kind))?;
        Some(ContainerScreen {
            window,
            kind,
            layout,
            origin: (0, 0),
            drag: None,
            last_click: (0, None, 0),
            double: false,
            hovered: None,
            skip_release: false,
            rename: (kind == WindowKind::Anvil).then(|| {
                let mut f = TextField::new("", 35);
                f.bordered = false;
                (f, None)
            }),
            blink: 0,
        })
    }

    /// Enclume : le champ n'est actif que si le slot de gauche contient un objet.
    fn rename_active(&self, s: &Session) -> bool {
        self.rename.is_some() && self.slots(s).first().is_some_and(|l| !l.is_empty())
    }

    /// Envoie `C2S::RenameItem`. Un nom égal au nom par défaut affiché (éventuellement traduit par le client)
    /// est envoyé vide : le serveur compare avec le nom du registre et facturerait sinon un renommage.
    fn send_rename(&self, s: &mut Session) {
        let Some((f, _)) = &self.rename else { return };
        let left = self.slots(s).first().cloned().unwrap_or_default();
        let custom = left.tag.as_ref().is_some_and(|t| t.display_name.is_some());
        let name = if left.is_empty() || (!custom && f.text == crate::gui::item::stack_display_name(&left)) {
            String::new()
        } else {
            f.text.clone()
        };
        s.send(C2S::RenameItem { name });
    }

    fn slots<'a>(&self, s: &'a Session) -> &'a [ItemStack] {
        if self.window == 0 {
            &s.inventory
        } else {
            s.window.as_ref().filter(|w| w.id == self.window).map(|w| w.slots.as_slice()).unwrap_or(&[])
        }
    }

    fn slot_at(&self, x: i32, y: i32) -> Option<usize> {
        let (ox, oy) = self.origin;
        self.layout.slots.iter().position(|&(sx, sy)| x >= ox + sx - 1 && x < ox + sx + 17 && y >= oy + sy - 1 && y < oy + sy + 17)
    }

    fn outside(&self, x: i32, y: i32) -> bool {
        let (ox, oy) = self.origin;
        x < ox || y < oy || x >= ox + self.layout.w || y >= oy + self.layout.h
    }

    fn click(&self, s: &mut Session, slot: i16, button: u8, mode: ClickMode) {
        s.send(C2S::ClickSlot { window: self.window, slot, button, mode });
    }

    fn close(&self, s: &mut Session) {
        s.send(C2S::CloseWindow { window: self.window });
        if self.window != 0 {
            s.window = None;
        }
    }
}

impl Screen for ContainerScreen {
    fn name(&self) -> &'static str {
        match self.kind {
            WindowKind::PlayerInventory => "inventory",
            WindowKind::CraftingTable => "crafting_table",
            WindowKind::Furnace | WindowKind::BlastFurnace | WindowKind::Smoker => "furnace",
            _ => "container",
        }
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.origin = ((w - self.layout.w) / 2, (h - self.layout.h) / 2);
    }
    fn pauses(&self) -> bool {
        false
    }
    fn over_world(&self) -> bool {
        true
    }
    fn tick(&mut self, cx: &mut Cx) -> Action {
        self.blink += 1;
        // Enclume : un nouvel objet à gauche remet le champ à son nom (`RepairScreen.slotChanged`).
        if self.rename.is_some() {
            if let Some(s) = cx.session.as_deref_mut() {
                let left = self.slots(s).first().cloned().unwrap_or_default();
                let key = (!left.is_empty()).then(|| (left.item, crate::gui::item::stack_display_name(&left)));
                let changed = self.rename.as_ref().is_some_and(|r| r.1 != key);
                if changed {
                    if let Some((f, track)) = &mut self.rename {
                        f.set(&key.as_ref().map(|k| k.1.clone()).unwrap_or_default());
                        *track = key;
                    }
                    self.send_rename(s);
                }
            }
        }
        // Fenêtre fermée par le serveur.
        match cx.session.as_deref() {
            Some(s) if self.window == 0 || s.window.as_ref().map(|w| w.id == self.window).unwrap_or(false) => Action::None,
            _ => Action::Pop,
        }
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(s) = cx.session.as_deref() else { return };
        ui.ingame_darken();
        let (ox, oy) = self.origin;
        let tex = ui.tex(self.layout.texture);
        if let WindowKind::Chest { rows } = self.kind {
            let rows = rows.clamp(1, 6) as i32;
            ui.d.blit(tex, ox, oy, 0, 0, 176, rows * 18 + 17);
            ui.d.blit(tex, ox, oy + rows * 18 + 17, 0, 126, 176, 96);
        } else {
            ui.d.blit(tex, ox, oy, 0, 0, self.layout.w, self.layout.h);
        }
        if self.kind == WindowKind::PlayerInventory && self.window == 0 {
            let skin = s.world.local_name.as_ref().and_then(|n| s.world.skins.get(n));
            draw_player_preview(ui, ox + 26, oy + 8, 51, &s.inventory, skin);
        }
        super::workstations::render_background(self.kind, ui, s, self.window, tex, ox, oy);
        if self.kind == WindowKind::PlayerInventory {
            super::workstations::render_effects(ui, s, ox, oy);
        }
        let props = s.window.as_ref().filter(|w| w.id == self.window).map(|w| w.props).unwrap_or([0; 16]);
        if matches!(self.kind, WindowKind::Furnace | WindowKind::BlastFurnace | WindowKind::Smoker) {
            // Flamme (getFuelProgress) et flèche (getCookProgress), `AbstractFurnaceScreen`.
            if props[0] > 0 {
                let total = if props[1] == 0 { 200 } else { props[1] as i32 };
                let l = (props[0] as i32 * 13 / total).clamp(0, 13);
                ui.d.blit(tex, ox + 56, oy + 36 + 12 - l, 176, 12 - l, 14, l + 1);
            }
            let cook = if props[3] != 0 && props[2] != 0 { (props[2] as i32 * 24 / props[3] as i32).clamp(0, 24) } else { 0 };
            ui.d.blit(tex, ox + 79, oy + 34, 176, 14, cook + 1, 16);
        }
        // Titres (couleur 0x404040, sans ombre).
        let title = if self.window == 0 {
            "Artisanat".to_string()
        } else if let Some(t) = super::workstations::title(self.kind) {
            t.to_string()
        } else {
            s.window.as_ref().map(|w| w.title.clone()).unwrap_or_default()
        };
        let (tx, ty) = match self.layout.title {
            Some(p) => p,
            None => ((self.layout.w - ui.width(&title)) / 2, self.layout.title_y),
        };
        ui.text_flat(&title, ox + tx, oy + ty, 0xFF40_4040);
        if let Some((f, _)) = &self.rename {
            if self.rename_active(s) {
                f.render(ui, ox + 62, oy + 24, 103, 12, true, self.blink, 0xFFFF_FFFF);
            }
        }
        if let Some((lx, ly)) = self.layout.inv_label {
            ui.text_flat("Inventaire", ox + lx, oy + ly, 0xFF40_4040);
        }
        // Slots, avec aperçu du glisser-répartir.
        let slots = self.slots(s);
        let preview = match &self.drag {
            Some(d) if d.slots.len() > 1 && !s.carried.is_empty() => {
                let targets: Vec<(usize, ItemStack)> = d.slots.iter().map(|&i| (i, slots.get(i).cloned().unwrap_or_default())).collect();
                Some(drag_preview(d.button, &s.carried, &targets))
            }
            _ => None,
        };
        self.hovered = self.slot_at(ui.mouse.0, ui.mouse.1);
        for (i, &(sx, sy)) in self.layout.slots.iter().enumerate() {
            let (x, y) = (ox + sx, oy + sy);
            let mut st = slots.get(i).cloned().unwrap_or_default();
            if let Some((p, _)) = &preview {
                if let Some((_, ps)) = p.iter().find(|(k, _)| *k == i) {
                    st = ps.clone();
                    ui.fill(x, y, x + 16, y + 16, 0x80FF_FFFF);
                }
            }
            if st.is_empty() && self.kind == WindowKind::PlayerInventory {
                let icon = match i {
                    5 => Some("item/empty_armor_slot_helmet"),
                    6 => Some("item/empty_armor_slot_chestplate"),
                    7 => Some("item/empty_armor_slot_leggings"),
                    8 => Some("item/empty_armor_slot_boots"),
                    45 => Some("item/empty_armor_slot_shield"),
                    _ => None,
                };
                if let Some(n) = icon.filter(|n| ui.assets.atlas.has(n)) {
                    let sp = ui.assets.atlas.sprite(n).clone();
                    ui.d.rect_uv(
                        crate::gui::TexId::ATLAS,
                        x as f32,
                        y as f32,
                        (x + 16) as f32,
                        (y + 16) as f32,
                        sp.u0,
                        sp.v0,
                        sp.u1,
                        sp.v1,
                        [255; 4],
                    );
                }
            }
            ui.item_with_overlay(&st, x, y);
            if self.hovered == Some(i) {
                draw_slot_highlight(ui.d, x, y);
            }
        }
        // Objet porté par le curseur, au-dessus de tout.
        let (mx, my) = ui.mouse;
        if !s.carried.is_empty() {
            let mut c = s.carried.clone();
            let mut txt = None;
            if let Some((_, left)) = &preview {
                c.count = (*left).max(1);
                txt = Some(if *left == 0 { "§e0".to_string() } else { left.to_string() });
            }
            crate::gui::item::draw_item(ui.d, ui.assets, &c, mx - 8, my - 8);
            crate::gui::item::draw_item_overlay(ui.d, ui.assets, &c, mx - 8, my - 8, txt.as_deref());
        } else if let Some(i) = self.hovered {
            if let Some(st) = slots.get(i).filter(|st| !st.is_empty()) {
                let lines = super::workstations::stack_tooltip(st).unwrap_or_else(|| tooltip_lines(st));
                ui.tooltip(&lines, mx, my);
            }
        } else if let Some(lines) = super::workstations::offer_tooltip(self.kind, s, self.window, ox, oy, (mx, my)) {
            ui.tooltip(&lines, mx, my);
        }
    }
    fn mouse_down(&mut self, cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        let slot = self.slot_at(x, y);
        let shift = cx.shift;
        let now = cx.ticks;
        let Some(s) = cx.session.as_deref_mut() else { return Action::None };
        if button == 0 && super::workstations::mouse_down(self.kind, s, self.window, self.origin.0, self.origin.1, x, y) {
            self.skip_release = true;
            return Action::None;
        }
        self.double =
            slot.is_some() && self.last_click.1 == slot && self.last_click.2 == button && now.saturating_sub(self.last_click.0) <= 5;
        self.last_click = (now, slot, button);
        self.skip_release = false;
        let Some(i) = slot else {
            if self.outside(x, y) && !s.carried.is_empty() && button <= 1 {
                self.click(s, -999, button, ClickMode::Pickup);
                self.skip_release = true;
            }
            return Action::None;
        };
        if button == 2 {
            if s.is_creative() && s.carried.is_empty() {
                self.click(s, i as i16, 2, ClickMode::Clone);
            }
            self.skip_release = true;
            return Action::None;
        }
        if s.carried.is_empty() {
            if self.double && button == 0 {
                return Action::None; // traité au relâchement (PickupAll)
            }
            let mode = if shift { ClickMode::QuickMove } else { ClickMode::Pickup };
            self.click(s, i as i16, button, mode);
            self.skip_release = true;
        } else {
            self.drag = Some(Drag { button, slots: Vec::new() });
            self.mouse_move_inner(s, x, y);
        }
        Action::None
    }
    fn mouse_move(&mut self, cx: &mut Cx, x: i32, y: i32) -> Action {
        if let Some(s) = cx.session.as_deref_mut() {
            self.mouse_move_inner(s, x, y);
        }
        Action::None
    }
    fn mouse_up(&mut self, cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        let Some(s) = cx.session.as_deref_mut() else { return Action::None };
        let slot = self.slot_at(x, y);
        if self.double && button == 0 {
            if let Some(i) = slot {
                self.click(s, i as i16, 0, ClickMode::PickupAll);
            }
            self.double = false;
            self.drag = None;
            self.last_click.0 = 0;
            return Action::None;
        }
        if self.skip_release {
            self.skip_release = false;
            self.drag = None;
            return Action::None;
        }
        let Some(d) = self.drag.take() else { return Action::None };
        if d.button != button {
            return Action::None;
        }
        if d.slots.len() > 1 {
            let base = d.button * 4;
            self.click(s, -999, base, ClickMode::QuickCraft);
            for &i in &d.slots {
                self.click(s, i as i16, base + 1, ClickMode::QuickCraft);
            }
            self.click(s, -999, base + 2, ClickMode::QuickCraft);
        } else if let Some(i) = d.slots.first().copied().or(slot) {
            self.click(s, i as i16, button, ClickMode::Pickup);
        } else if self.outside(x, y) {
            self.click(s, -999, button, ClickMode::Pickup);
        }
        Action::None
    }
    fn key(&mut self, cx: &mut Cx, k: &KeyInput) -> Action {
        let b = Binding::Key(k.code);
        let inv_key = cx.keys.get(KeyAction::Inventory) == b;
        let Some(s) = cx.session.as_deref_mut() else { return Action::Pop };
        if k.code == KeyCode::Escape || (inv_key && !self.rename_active(s)) {
            self.close(s);
            return Action::Pop;
        }
        // Champ de renommage actif : il capte les touches (comme un `TextFieldWidget` ciblé).
        if self.rename_active(s) {
            let before = self.rename.as_ref().map(|r| r.0.text.clone());
            if let Some((f, _)) = &mut self.rename {
                f.key(k);
            }
            if before != self.rename.as_ref().map(|r| r.0.text.clone()) {
                self.send_rename(s);
            }
            return Action::None;
        }
        let Some(i) = self.hovered else { return Action::None };
        for h in 0..9u8 {
            if cx.keys.get(KeyAction::Hotbar(h)) == b {
                self.click(s, i as i16, h, ClickMode::Swap);
                return Action::None;
            }
        }
        if cx.keys.get(KeyAction::SwapOffhand) == b {
            self.click(s, i as i16, 40, ClickMode::Swap);
        } else if cx.keys.get(KeyAction::Drop) == b && s.carried.is_empty() {
            self.click(s, i as i16, k.ctrl as u8, ClickMode::Throw);
        }
        Action::None
    }
    fn char_typed(&mut self, cx: &mut Cx, c: char) -> Action {
        let Some(s) = cx.session.as_deref_mut() else { return Action::None };
        if self.rename_active(s) {
            if let Some((f, _)) = &mut self.rename {
                if f.insert(c) {
                    self.send_rename(s);
                }
            }
        }
        Action::None
    }
    fn on_escape(&mut self, cx: &mut Cx) -> Action {
        if let Some(s) = cx.session.as_deref_mut() {
            self.close(s);
        }
        Action::Pop
    }
}

impl ContainerScreen {
    fn mouse_move_inner(&mut self, s: &Session, x: i32, y: i32) {
        let Some(slot) = self.slot_at(x, y) else { return };
        let carried = s.carried.clone();
        let slots = self.slots(s).to_vec();
        let result = self.layout.result_slots.contains(&slot);
        let Some(d) = self.drag.as_mut() else { return };
        if carried.is_empty() || result || d.slots.contains(&slot) {
            return;
        }
        let cur = slots.get(slot).cloned().unwrap_or_default();
        let fits = cur.is_empty() || (cur.can_stack_with(&carried) && cur.count < cur.max_stack());
        if fits && (d.button == 2 || (carried.count as usize) > d.slots.len()) {
            d.slots.push(slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_craft_distribution_like_vanilla() {
        // 64 pierres réparties (clic gauche) sur 3 slots vides : 21 chacun, reste 1.
        let c = ItemStack::of("stone", 64);
        let t = vec![(1, ItemStack::EMPTY), (2, ItemStack::EMPTY), (3, ItemStack::EMPTY)];
        let (out, left) = drag_preview(0, &c, &t);
        assert!(out.iter().all(|(_, s)| s.count == 21));
        assert_eq!(left, 1);
        // Clic droit : 1 par slot ; un slot partiellement rempli est complété de 1.
        let t = vec![(1, ItemStack::EMPTY), (2, ItemStack::of("stone", 10))];
        let (out, left) = drag_preview(1, &c, &t);
        assert_eq!(out[1].1.count, 11);
        assert_eq!(left, 62);
        // Plafond de pile (63 + 21 -> 64).
        let t = vec![(1, ItemStack::of("stone", 63)), (2, ItemStack::EMPTY), (3, ItemStack::EMPTY)];
        let (out, left) = drag_preview(0, &c, &t);
        assert_eq!(out[0].1.count, 64);
        assert_eq!(left, 64 - 1 - 21 - 21);
        assert_eq!(drag_amount(2, 5, 3, 64), 64);
    }
}
