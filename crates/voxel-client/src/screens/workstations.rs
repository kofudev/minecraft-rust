//! Écrans des postes de travail (table d'enchantement, enclume, alambic) : dispositions, éléments
//! dynamiques (boutons d'offre, coût, bulles) et liste des effets de potion.
//!
//! Écart de fidélité documenté : la police « galactique » vanilla n'existe pas dans le pack original.
//! Les offres de la table affichent à la place des **glyphes runiques originaux** (traits sur une grille 5x7)
//! tirés de la graine d'enchantement (`xpSeed`) avec le même générateur que le serveur ; le livre 3D
//! de la table n'est pas rendu (socle 2D dessiné dans la feuille GUI de secours).
use crate::game::inventory::Layout;
use crate::game::session::Session;
use crate::gui::item::roman;
use crate::gui::Ui;
use voxel_core::{registry, ItemStack};
use voxel_game::enchanting::JavaRandom;
use voxel_game::potion;
use voxel_net::{WindowKind, C2S};

fn player_inv(slots: &mut Vec<(i32, i32)>, y0: i32) {
    for r in 0..3 {
        for c in 0..9 {
            slots.push((8 + c * 18, y0 + r * 18));
        }
    }
    for c in 0..9 {
        slots.push((8 + c * 18, y0 + 58));
    }
}

/// Dispositions vanilla (`EnchantmentContainer`, `RepairContainer`, `BrewingStandContainer`).
pub fn layout(kind: WindowKind) -> Option<Layout> {
    let mut s = Vec::new();
    Some(match kind {
        WindowKind::EnchantingTable => {
            s.extend_from_slice(&[(15, 47), (35, 47)]);
            player_inv(&mut s, 84);
            Layout {
                texture: "gui/container/enchanting_table",
                w: 176,
                h: 166,
                slots: s,
                title: Some((12, 5)),
                title_y: 5,
                inv_label: Some((8, 72)),
                player_start: 2,
                result_slots: vec![],
            }
        }
        WindowKind::Anvil => {
            s.extend_from_slice(&[(27, 47), (76, 47), (134, 47)]);
            player_inv(&mut s, 84);
            Layout {
                texture: "gui/container/anvil",
                w: 176,
                h: 166,
                slots: s,
                title: Some((60, 6)),
                title_y: 6,
                inv_label: Some((8, 72)),
                player_start: 3,
                result_slots: vec![2],
            }
        }
        WindowKind::BrewingStand => {
            s.extend_from_slice(&[(56, 51), (79, 58), (102, 51), (79, 17), (17, 17)]);
            player_inv(&mut s, 84);
            Layout {
                texture: "gui/container/brewing_stand",
                w: 176,
                h: 166,
                slots: s,
                title: None,
                title_y: 6,
                inv_label: Some((8, 72)),
                player_start: 5,
                result_slots: vec![],
            }
        }
        _ => return None,
    })
}

pub fn title(kind: WindowKind) -> Option<&'static str> {
    match kind {
        WindowKind::EnchantingTable => Some("Enchanter"),
        WindowKind::Anvil => Some("Réparer et nommer"),
        WindowKind::BrewingStand => Some("Alambic"),
        _ => None,
    }
}

// ------------------------------------------------------------------ glyphes runiques

/// Segments d'un glyphe : 9 traits possibles sur une grille 3x4 de points (x 0..2, y 0..3).
const STROKES: [((i32, i32), (i32, i32)); 12] = [
    ((0, 0), (0, 3)),
    ((2, 0), (2, 3)),
    ((1, 0), (1, 3)),
    ((0, 0), (2, 0)),
    ((0, 3), (2, 3)),
    ((0, 1), (2, 1)),
    ((0, 2), (2, 2)),
    ((0, 0), (2, 3)),
    ((2, 0), (0, 3)),
    ((0, 0), (1, 2)),
    ((2, 0), (1, 2)),
    ((1, 1), (2, 3)),
];

/// Dessine un glyphe 5x7 (cellule de 6 px d'avance) pour le code donné.
fn draw_glyph(ui: &mut Ui, code: u32, x: i32, y: i32, color: u32) {
    let mut c = code;
    let n = 3 + (c % 3) as i32; // 3 à 5 traits
    c /= 3;
    let mut used = 0u32;
    for _ in 0..n {
        let k = (c % 12) as usize;
        c /= 12;
        if used & (1 << k) != 0 {
            continue;
        }
        used |= 1 << k;
        // Grille 3x4 étirée à 5x7 pixels ; segment tracé pixel par pixel.
        let ((x0, y0), (x1, y1)) = STROKES[k];
        let (x0, y0, x1, y1) = (x0 * 2, y0 * 2, x1 * 2, y1 * 2);
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=steps {
            let px = x0 + (x1 - x0) * i / steps;
            let py = y0 + (y1 - y0) * i / steps;
            ui.fill(x + px, y + py, x + px + 1, y + py + 1, color);
        }
    }
}

/// Texte runique d'une offre : codes de glyphes tirés de `xpSeed` (même suite pour les trois boutons).
fn rune_codes(seed: i32) -> [Vec<u32>; 3] {
    let mut r = JavaRandom::new(seed as i64);
    let mut out: [Vec<u32>; 3] = Default::default();
    for o in out.iter_mut() {
        let n = 8 + r.next_int_bound(9);
        *o = (0..n).map(|_| r.next_int_bound(1 << 20) as u32).collect();
    }
    out
}

fn draw_runes(ui: &mut Ui, codes: &[u32], x: i32, y: i32, color: u32) {
    // Retour à la ligne à 86 px (14 glyphes de 6 px), 2 lignes au plus.
    for (i, &g) in codes.iter().enumerate().take(28) {
        let (col, row) = ((i % 14) as i32, (i / 14) as i32);
        draw_glyph(ui, g, x + col * 6, y + row * 8 - (row > 0) as i32, color);
    }
}

// ------------------------------------------------------------------ rendu

const BUBBLES: [i32; 7] = [29, 24, 20, 16, 11, 6, 0];

fn props(s: &Session, window: u8) -> [i16; 16] {
    s.window.as_ref().filter(|w| w.id == window).map(|w| w.props).unwrap_or([0; 16])
}

fn slot_stack(s: &Session, window: u8, i: usize) -> ItemStack {
    s.window.as_ref().filter(|w| w.id == window).and_then(|w| w.slots.get(i).cloned()).unwrap_or_default()
}

fn offer_enabled(s: &Session, window: u8, l: usize, cost: i32) -> bool {
    s.is_creative() || (slot_stack(s, window, 1).count as usize > l && s.xp_level as i32 >= cost)
}

/// Éléments dessinés par-dessus le fond de la fenêtre (avant les titres et les slots).
pub fn render_background(kind: WindowKind, ui: &mut Ui, s: &Session, window: u8, tex: crate::gui::TexId, ox: i32, oy: i32) {
    let p = props(s, window);
    match kind {
        WindowKind::EnchantingTable => {
            let (mx, my) = ui.mouse;
            let codes = rune_codes(p[3] as u16 as i32);
            for l in 0..3usize {
                let (bx, by) = (ox + 60, oy + 14 + 19 * l as i32);
                let cost = p[l] as i32;
                if cost == 0 {
                    ui.d.blit(tex, bx, by, 0, 185, 108, 19);
                    continue;
                }
                let (text_col, num_col);
                if !offer_enabled(s, window, l, cost) {
                    ui.d.blit(tex, bx, by, 0, 185, 108, 19);
                    ui.d.blit(tex, bx + 1, by + 1, 16 * l as i32, 239, 16, 16);
                    text_col = 0xFF40_7F10;
                    num_col = 0xFF40_7F10;
                } else {
                    let hover = mx >= bx && mx < bx + 108 && my >= by && my < by + 19;
                    ui.d.blit(tex, bx, by, 0, if hover { 204 } else { 166 }, 108, 19);
                    ui.d.blit(tex, bx + 1, by + 1, 16 * l as i32, 223, 16, 16);
                    text_col = if hover { 0xFFFF_FF80 } else { 0xFF68_5E4A };
                    num_col = 0xFF80_FF20;
                }
                draw_runes(ui, &codes[l], bx + 20, by + 2, text_col);
                let t = cost.to_string();
                let w = ui.width(&t);
                ui.text(&t, bx + 20 + 86 - w, by + 9, num_col);
            }
        }
        WindowKind::Anvil => {
            let left = slot_stack(s, window, 0);
            let (right, out) = (slot_stack(s, window, 1), slot_stack(s, window, 2));
            let active = !left.is_empty();
            ui.d.blit(tex, ox + 59, oy + 20, 0, if active { 166 } else { 182 }, 110, 16);
            if active {
                // Le renommage n'est pas pris en charge par le protocole : le nom est affiché en lecture seule.
                let name = crate::gui::item::stack_display_name(&left);
                ui.text(&name, ox + 62, oy + 24, 0xFFE0_E0E0);
            }
            if (active || !right.is_empty()) && out.is_empty() {
                ui.d.blit(tex, ox + 99, oy + 45, 176, 0, 28, 21);
            }
            let cost = p[0] as i32;
            if cost > 0 {
                let creative = s.is_creative();
                let mut col = 0xFF80_FF20u32;
                let mut shown = true;
                let mut label = format!("Coût d'enchantement : {cost}");
                if cost >= 40 && !creative {
                    label = "Trop cher !".into();
                    col = 0xFFFF_6060;
                } else if out.is_empty() {
                    shown = false;
                } else if !creative && (s.xp_level as i32) < cost {
                    col = 0xFFFF_6060;
                }
                if shown {
                    let x = 176 - 8 - ui.width(&label) - 2;
                    ui.fill(ox + x - 2, oy + 67, ox + 176 - 8, oy + 79, 0x4F00_0000);
                    ui.text(&label, ox + x, oy + 69, col);
                }
            }
        }
        WindowKind::BrewingStand => {
            let fuel = p[1] as i32;
            let l = ((18 * fuel + 19) / 20).clamp(0, 18);
            if l > 0 {
                ui.d.blit(tex, ox + 60, oy + 44, 176, 29, l, 4);
            }
            let k = p[0] as i32;
            if k > 0 {
                let h = (28.0 * (1.0 - k as f32 / 400.0)) as i32;
                if h > 0 {
                    ui.d.blit(tex, ox + 97, oy + 16, 176, 0, 9, h);
                }
                let b = BUBBLES[(k / 2 % 7) as usize];
                if b > 0 {
                    ui.d.blit(tex, ox + 63, oy + 14 + 29 - b, 185, 29 - b, 12, b);
                }
            }
        }
        _ => {}
    }
}

/// Info-bulle du bouton d'offre survolé (indice, coût en lapis et en niveaux).
pub fn offer_tooltip(kind: WindowKind, s: &Session, window: u8, ox: i32, oy: i32, mouse: (i32, i32)) -> Option<Vec<String>> {
    if kind != WindowKind::EnchantingTable {
        return None;
    }
    let p = props(s, window);
    for l in 0..3usize {
        let (bx, by) = (ox + 60, oy + 14 + 19 * l as i32);
        let cost = p[l] as i32;
        if cost == 0 || mouse.0 < bx || mouse.0 >= bx + 108 || mouse.1 < by || mouse.1 >= by + 19 {
            continue;
        }
        let mut lines = Vec::new();
        let (id, lvl) = (p[4 + l] as i32, p[7 + l] as i32);
        if id >= 0 && lvl > 0 {
            if let Some(d) = registry().enchantment(id as u16) {
                let name =
                    if d.max_level <= 1 && lvl <= 1 { d.display_name.clone() } else { format!("{} {}", d.display_name, roman(lvl as u32)) };
                lines.push(format!("§f{name} . . . ?"));
            }
        }
        if !s.is_creative() {
            lines.push(String::new());
            let n = l as i32 + 1;
            if (s.xp_level as i32) < cost {
                lines.push(format!("§cNiveau requis : {cost}"));
            } else {
                let lapis = slot_stack(s, window, 1).count as i32;
                let c1 = if lapis >= n { "§7" } else { "§c" };
                lines.push(format!("{c1}{n} lapis-lazuli"));
                let c2 = if s.xp_level as i32 >= n { "§7" } else { "§c" };
                lines.push(format!("{c2}{n} niveau{} d'enchantement", if n > 1 { "x" } else { "" }));
            }
        }
        return Some(lines);
    }
    None
}

/// Clic sur un bouton d'offre : envoie `WindowButton`. Renvoie vrai si le clic est consommé.
pub fn mouse_down(kind: WindowKind, s: &mut Session, window: u8, ox: i32, oy: i32, x: i32, y: i32) -> bool {
    if kind != WindowKind::EnchantingTable {
        return false;
    }
    let p = props(s, window);
    for (l, &c) in p.iter().enumerate().take(3) {
        let (bx, by) = (ox + 60, oy + 14 + 19 * l as i32);
        if x >= bx && x < bx + 108 && y >= by && y < by + 19 {
            let cost = c as i32;
            if cost > 0 && offer_enabled(s, window, l, cost) {
                s.send(C2S::WindowButton { window, button: l as u8 });
            }
            return true;
        }
    }
    false
}

/// Infobulle d'une pile : potions (nom et effets) ; `None` = infobulle standard.
pub fn stack_tooltip(st: &ItemStack) -> Option<Vec<String>> {
    if st.name() != "potion" {
        return None;
    }
    let mut lines = vec![format!("§f{}", potion::display_name(st))];
    let fx = potion::effect_lines(st);
    if fx.is_empty() {
        lines.push("§7Aucun effet".into());
    }
    for l in fx {
        lines.push(format!("§9{l}"));
    }
    Some(lines)
}

// ------------------------------------------------------------------ effets

fn effect_label(id: u16) -> String {
    match potion::effect_name(id) {
        "speed" => "Vitesse",
        "slowness" => "Lenteur",
        "haste" => "Précipitation",
        "mining_fatigue" => "Fatigue",
        "strength" => "Force",
        "instant_health" => "Soin instantané",
        "instant_damage" => "Dégâts instantanés",
        "jump_boost" => "Saut amélioré",
        "nausea" => "Nausée",
        "regeneration" => "Régénération",
        "resistance" => "Résistance",
        "fire_resistance" => "Résistance au feu",
        "water_breathing" => "Respiration aquatique",
        "invisibility" => "Invisibilité",
        "blindness" => "Cécité",
        "night_vision" => "Vision nocturne",
        "hunger" => "Faim",
        "weakness" => "Faiblesse",
        "poison" => "Poison",
        "wither" => "Wither",
        "slow_falling" => "Chute lente",
        other => other,
    }
    .to_string()
}

/// Liste des effets actifs à gauche de l'inventaire (`DisplayEffectsScreen`, version texte : le pack
/// original ne contient pas encore d'icônes d'effets).
pub fn render_effects(ui: &mut Ui, s: &Session, ox: i32, oy: i32) {
    if s.effects.is_empty() || ox < 124 {
        return;
    }
    let mut y = oy;
    let step = if s.effects.len() > 5 { 132 / (s.effects.len() as i32 - 1) } else { 33 };
    for (&id, &(amp, dur)) in s.effects.iter() {
        let x = ox - 124;
        ui.fill(x, y, x + 120, y + 32, 0xC010_1018);
        ui.fill(x, y, x + 120, y + 1, 0xFF5A_5856);
        ui.fill(x, y + 31, x + 120, y + 32, 0xFF5A_5856);
        let lvl = if amp > 0 { format!(" {}", roman(amp as u32 + 1)) } else { String::new() };
        ui.text(&format!("{}{lvl}", effect_label(id)), x + 6, y + 7, 0xFFFF_FFFF);
        let secs = dur.max(0) / 20;
        let t = if dur > 1 { format!("{}:{:02}", secs / 60, secs % 60) } else { "**:**".to_string() };
        ui.text(&t, x + 6, y + 18, 0xFF7F_7F7F);
        y += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_follow_vanilla_slot_positions() {
        let e = layout(WindowKind::EnchantingTable).unwrap();
        assert_eq!((e.slots.len(), e.slots[0], e.slots[1], e.slots[2]), (38, (15, 47), (35, 47), (8, 84)));
        let a = layout(WindowKind::Anvil).unwrap();
        assert_eq!((a.slots.len(), a.slots[2], a.result_slots.clone()), (39, (134, 47), vec![2]));
        let b = layout(WindowKind::BrewingStand).unwrap();
        assert_eq!((b.slots.len(), b.slots[3], b.slots[4], b.slots[5]), (41, (79, 17), (17, 17), (8, 84)));
    }

    #[test]
    fn rune_text_is_deterministic_per_seed() {
        assert_eq!(rune_codes(1234), rune_codes(1234));
        assert_ne!(rune_codes(1234), rune_codes(1235));
        assert!(rune_codes(7).iter().all(|c| (8..=16).contains(&c.len())));
    }
}
