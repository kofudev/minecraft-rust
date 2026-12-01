//! Icônes d'objets dans l'interface (`ItemRenderer.renderInGui` vanilla).
//!
//! - Blocs : modèle cuit projeté avec la transformation GUI de `block/block.json`
//!   (rotation X 30°, Y 225°, échelle 0.625), faces triées de l'arrière vers l'avant,
//!   éclairage « GUI 3D » vanilla (ambiant 0.4 + diffus 0.6, deux lumières).
//! - Objets « generated » : calques de sprites plats 16x16 (sans éclairage).
//! - Surimpressions : nombre (ombre, aligné à droite) et barre de durabilité.
use super::draw::{argb, Blend, DrawList, TexId};
use super::text;
use glam::Vec3;
use voxel_assets::{Assets, ItemModel};
use voxel_core::{registry, BlockPos, BlockStateId, ItemStack};

/// Lumières de `DiffuseLighting.enableGuiDepthLighting` (1.16.5) exprimées dans l'espace
/// œil GUI (axe Y vers le bas) : vecteurs (0.2, 1, -0.7) et (-0.2, 1, 0.7) normalisés puis
/// transformés par scale(1,-1,1)·rotY(-22.5°)·rotX(135°).
fn gui_lights() -> [Vec3; 2] {
    let m = glam::Mat3::from_diagonal(Vec3::new(1.0, -1.0, 1.0))
        * glam::Mat3::from_rotation_y((-22.5f32).to_radians())
        * glam::Mat3::from_rotation_x(135f32.to_radians());
    [m * Vec3::new(0.2, 1.0, -0.7).normalize(), m * Vec3::new(-0.2, 1.0, 0.7).normalize()]
}

/// Rotation d'affichage GUI des blocs (`display.gui` de `block/block.json`).
fn gui_rotation() -> glam::Mat3 {
    glam::Mat3::from_rotation_x(30f32.to_radians()) * glam::Mat3::from_rotation_y(225f32.to_radians())
}

/// Luminosité d'une face de normale `n` (espace modèle, Y vers le haut) dans l'interface.
pub fn gui_face_light(n: Vec3) -> f32 {
    let r = gui_rotation() * n;
    // Le rendu GUI retourne Y (scale(1,-1,1)) : normale dans l'espace œil Y-bas.
    let e = Vec3::new(r.x, -r.y, r.z);
    let [l0, l1] = gui_lights();
    (0.4 + 0.6 * (e.dot(l0).max(0.0) + e.dot(l1).max(0.0))).min(1.0)
}

/// Couleur de teinte d'un bloc dans l'inventaire (`ItemColors`/`BlockColors` par défaut).
pub fn block_item_tint(state: BlockStateId) -> u32 {
    let r = registry();
    let b = r.block_of(state);
    if let Some(&c) = r.constant_tints.get(&b.id) {
        return c;
    }
    match b.name.as_str() {
        "grass_block" | "grass" | "tall_grass" | "fern" | "large_fern" | "potted_fern" | "sugar_cane" => 0x79C05A,
        "spruce_leaves" => 0x619961,
        "birch_leaves" => 0x80A755,
        "lily_pad" => 0x208030,
        "water" | "bubble_column" => 0x3F76E4,
        "redstone_wire" => 0xFF0000,
        n if n.ends_with("_leaves") || n == "vine" => 0x48B518,
        "melon_stem" | "pumpkin_stem" => 0xE0C71C,
        _ => 0xFFFFFF,
    }
}

/// Teinte d'un calque d'objet plat (`ItemColors`).
fn flat_item_tint(stack: &ItemStack, layer_tint: i8) -> u32 {
    if layer_tint < 0 {
        return 0xFFFFFF;
    }
    let name = stack.name();
    if name.starts_with("leather_") {
        if layer_tint == 0 {
            return stack.tag.as_ref().and_then(|t| t.color).unwrap_or(0xA06540);
        }
        return 0xFFFFFF;
    }
    if name.ends_with("potion") || name == "tipped_arrow" {
        // Eau par défaut (PotionUtil.getColor sans effet).
        return if layer_tint == 0 { 0x385DC6 } else { 0xFFFFFF };
    }
    if name.ends_with("_spawn_egg") {
        // Couleurs d'œufs : non répliquées, gris neutre.
        return if layer_tint == 0 { 0xB0B0B0 } else { 0x606060 };
    }
    match name {
        "filled_map" => 0x46402E,
        "firework_star" => 0x8A8A8A,
        "grass" | "tall_grass" | "fern" | "large_fern" => 0x79C05A,
        "vine" | "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" => 0x48B518,
        "lily_pad" => 0x208030,
        _ => 0xFFFFFF,
    }
}

fn mul_color(rgb: u32, k: f32, alpha: u8) -> [u8; 4] {
    let r = ((rgb >> 16) & 255) as f32 * k;
    let g = ((rgb >> 8) & 255) as f32 * k;
    let b = (rgb & 255) as f32 * k;
    [r.min(255.0) as u8, g.min(255.0) as u8, b.min(255.0) as u8, alpha]
}

/// Dessine l'icône d'un bloc (modèle cuit) dans le carré 16x16 en (x, y), taille `size`.
pub fn draw_block_icon(list: &mut DrawList, assets: &Assets, state: BlockStateId, x: f32, y: f32, size: f32, alpha: u8) {
    draw_model_icon(list, assets.block_models.get(state, BlockPos::ZERO), block_item_tint(state), x, y, size, alpha);
}

/// Projection GUI d'un modèle cuit (bloc ou modèle d'inventaire `*_inventory`).
pub fn draw_model_icon(list: &mut DrawList, model: &voxel_assets::BakedModel, tint: u32, x: f32, y: f32, size: f32, alpha: u8) {
    let rot = gui_rotation();
    struct Q {
        pts: [[f32; 2]; 4],
        uv: [[f32; 2]; 4],
        depth: f32,
        col: [u8; 4],
    }
    let mut quads: Vec<Q> = Vec::with_capacity(model.quads.len());
    let k = size / 16.0;
    for q in &model.quads {
        let p: Vec<Vec3> = q.pos.iter().map(|v| rot * ((Vec3::from(*v) - Vec3::splat(0.5)) * 0.625)).collect();
        // Normale géométrique (robuste aux quads non alignés).
        let n_model = (Vec3::from(q.pos[1]) - Vec3::from(q.pos[0])).cross(Vec3::from(q.pos[2]) - Vec3::from(q.pos[0]));
        let n_model = if n_model.length_squared() > 1e-12 {
            n_model.normalize()
        } else {
            let (dx, dy, dz) = q.face.offset();
            Vec3::new(dx as f32, dy as f32, dz as f32)
        };
        let n_view = rot * n_model;
        if n_view.z <= 1e-4 {
            continue; // face arrière
        }
        let light = gui_face_light(n_model);
        let rgb = if q.tint >= 0 { tint } else { 0xFFFFFF };
        let pts = [0, 1, 2, 3].map(|i| [x + (8.0 + 16.0 * p[i].x) * k, y + (8.0 - 16.0 * p[i].y) * k]);
        let depth = p.iter().map(|v| v.z).sum::<f32>() / 4.0;
        quads.push(Q { pts, uv: q.uv, depth, col: mul_color(rgb, light, alpha) });
    }
    quads.sort_by(|a, b| a.depth.partial_cmp(&b.depth).unwrap_or(std::cmp::Ordering::Equal));
    for q in quads {
        list.quad(TexId::ATLAS, Blend::Alpha, q.pts, q.uv, [q.col; 4]);
    }
}

/// Dessine un objet (icône seule) en (x, y), carré 16x16 GUI.
pub fn draw_item(list: &mut DrawList, assets: &Assets, stack: &ItemStack, x: i32, y: i32) {
    draw_item_scaled(list, assets, stack, x as f32, y as f32, 16.0, 255);
}

pub fn draw_item_scaled(list: &mut DrawList, assets: &Assets, stack: &ItemStack, x: f32, y: f32, size: f32, alpha: u8) {
    if stack.is_empty() {
        return;
    }
    let model = assets.item_models.get(stack.item);
    // Modèle d'inventaire exact (clôture, mur, bouton...) s'il existe.
    if let Some(baked) = assets.item_models.baked(stack.item) {
        let tint = match model {
            ItemModel::Block { state } => block_item_tint(*state),
            _ => 0xFFFFFF,
        };
        draw_model_icon(list, baked, tint, x, y, size, alpha);
        return;
    }
    match model {
        ItemModel::Block { state } => draw_block_icon(list, assets, *state, x, y, size, alpha),
        ItemModel::Flat { layers } => {
            for (sprite, tint) in layers {
                let c = flat_item_tint(stack, *tint);
                list.rect_uv(TexId::ATLAS, x, y, x + size, y + size, sprite.u0, sprite.v0, sprite.u1, sprite.v1, mul_color(c, 1.0, alpha));
            }
        }
        ItemModel::Special { fallback } => {
            list.rect_uv(
                TexId::ATLAS,
                x,
                y,
                x + size,
                y + size,
                fallback.u0,
                fallback.v0,
                fallback.u1,
                fallback.v1,
                [255, 255, 255, alpha],
            );
        }
    }
}

/// Couleur de la barre de durabilité (`MathHelper.hsvToRgb(h/3, 1, 1)`).
pub fn durability_color(fraction_left: f32) -> u32 {
    let h = (fraction_left.clamp(0.0, 1.0)) / 3.0;
    hsv_to_rgb(h, 1.0, 1.0)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let i = ((h * 6.0) as i32).rem_euclid(6);
    let f = h * 6.0 - (h * 6.0).floor();
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let c = |x: f32| (x * 255.0).clamp(0.0, 255.0) as u32;
    (c(r) << 16) | (c(g) << 8) | c(b)
}

/// Largeur (pixels) de la partie restante de la barre (`Math.round(13 - dmg*13/max)`).
pub fn durability_width(damage: u16, max: u16) -> i32 {
    if max == 0 {
        return 13;
    }
    (13.0 - damage as f32 * 13.0 / max as f32).round() as i32
}

/// Surimpressions d'un slot (`renderGuiItemOverlay`) : nombre et usure.
pub fn draw_item_overlay(list: &mut DrawList, assets: &Assets, stack: &ItemStack, x: i32, y: i32, count_text: Option<&str>) {
    if stack.is_empty() {
        return;
    }
    let max = stack.max_damage();
    if max > 0 && stack.damage > 0 {
        let w = durability_width(stack.damage, max);
        let frac = (max as f32 - stack.damage as f32) / max as f32;
        let col = durability_color(frac);
        list.fill(x + 2, y + 13, x + 2 + 13, y + 13 + 2, 0xFF000000);
        list.fill(x + 2, y + 13, x + 2 + w, y + 13 + 1, 0xFF000000 | col);
    }
    let owned;
    let txt = match count_text {
        Some(t) => Some(t),
        None if stack.count != 1 => {
            owned = stack.count.to_string();
            Some(owned.as_str())
        }
        None => None,
    };
    if let Some(t) = txt {
        let w = text::width(&assets.font, t);
        text::draw(list, &assets.font, t, (x + 19 - 2 - w) as f32, (y + 6 + 3) as f32, 0xFFFFFFFF, true);
    }
}

/// Texte d'info-bulle d'une pile (nom coloré selon la rareté, enchantements en gris).
pub fn tooltip_lines(stack: &ItemStack) -> Vec<String> {
    let mut lines = Vec::new();
    if stack.is_empty() {
        return lines;
    }
    let name = stack.display_name();
    let enchanted = !stack.enchantments().is_empty();
    let color = item_rarity_color(stack.name(), enchanted);
    let custom = stack.tag.as_ref().and_then(|t| t.display_name.as_ref()).is_some();
    lines.push(format!("{color}{}{name}", if custom { "§o" } else { "" }));
    let r = registry();
    let stored = stack.tag.as_ref().map(|t| t.stored_enchantments.as_slice()).unwrap_or(&[]);
    for e in stack.enchantments().iter().chain(stored.iter()) {
        if let Some(def) = r.enchantment(e.id) {
            let col = if def.curse { "§c" } else { "§7" };
            if def.max_level <= 1 && e.level <= 1 {
                lines.push(format!("{col}{}", def.display_name));
            } else {
                lines.push(format!("{col}{} {}", def.display_name, roman(e.level as u32)));
            }
        }
    }
    let max = stack.max_damage();
    if max > 0 && stack.damage > 0 {
        lines.push(format!("§7Durabilité : {} / {}", max - stack.damage.min(max), max));
    }
    lines
}

/// Couleur de rareté vanilla (`Rarity`), relevée d'un cran si enchanté.
fn item_rarity_color(name: &str, enchanted: bool) -> &'static str {
    // 0 commun, 1 peu commun, 2 rare, 3 épique.
    let base = match name {
        "golden_apple"
        | "experience_bottle"
        | "dragon_breath"
        | "elytra"
        | "creeper_head"
        | "dragon_head"
        | "player_head"
        | "zombie_head"
        | "skeleton_skull"
        | "wither_skeleton_skull"
        | "heart_of_the_sea"
        | "nether_star"
        | "totem_of_undying"
        | "enchanted_book" => 1,
        "beacon" | "conduit" | "end_crystal" | "trident" => 2,
        "enchanted_golden_apple"
        | "command_block"
        | "chain_command_block"
        | "repeating_command_block"
        | "structure_block"
        | "jigsaw"
        | "barrier"
        | "dragon_egg"
        | "debug_stick"
        | "knowledge_book" => 3,
        n if n.starts_with("music_disc_") => 2,
        _ => 0,
    };
    let r = if enchanted { (base.max(1) + (base < 2) as i32).min(3) } else { base };
    match r {
        0 => "§f",
        1 => "§e",
        2 => "§b",
        _ => "§d",
    }
}

pub fn roman(n: u32) -> String {
    match n {
        1 => "I".into(),
        2 => "II".into(),
        3 => "III".into(),
        4 => "IV".into(),
        5 => "V".into(),
        6 => "VI".into(),
        7 => "VII".into(),
        8 => "VIII".into(),
        9 => "IX".into(),
        10 => "X".into(),
        n => n.to_string(),
    }
}

/// Info-bulle vanilla (`Screen.renderTooltip`) : fond violet très sombre, bordure dégradée.
pub fn draw_tooltip(list: &mut DrawList, font: &voxel_assets::FontMetrics, lines: &[String], mouse_x: i32, mouse_y: i32) {
    if lines.is_empty() {
        return;
    }
    let k = lines.iter().map(|l| text::width(font, l)).max().unwrap_or(0);
    let mut l = mouse_x + 12;
    let mut m = mouse_y - 12;
    let mut n = 8;
    if lines.len() > 1 {
        n += 2 + (lines.len() as i32 - 1) * 10;
    }
    if l + k > list.width {
        l -= 28 + k;
    }
    if m + n + 6 > list.height {
        m = list.height - n - 6;
    }
    let o = 0xF010_0010u32;
    list.fill_gradient(l - 3, m - 4, l + k + 3, m - 3, o, o);
    list.fill_gradient(l - 3, m + n + 3, l + k + 3, m + n + 4, o, o);
    list.fill_gradient(l - 3, m - 3, l + k + 3, m + n + 3, o, o);
    list.fill_gradient(l - 4, m - 3, l - 3, m + n + 3, o, o);
    list.fill_gradient(l + k + 3, m - 3, l + k + 4, m + n + 3, o, o);
    let p = 0x5050_00FFu32;
    let q = 0x5028_007Fu32;
    list.fill_gradient(l - 3, m - 3 + 1, l - 3 + 1, m + n + 3 - 1, p, q);
    list.fill_gradient(l + k + 2, m - 3 + 1, l + k + 3, m + n + 3 - 1, p, q);
    list.fill_gradient(l - 3, m - 3, l + k + 3, m - 3 + 1, p, p);
    list.fill_gradient(l - 3, m + n + 2, l + k + 3, m + n + 3, q, q);
    let mut y = m;
    for (i, line) in lines.iter().enumerate() {
        text::draw(list, font, line, l as f32, y as f32, 0xFFFFFFFF, true);
        if i == 0 {
            y += 2;
        }
        y += 10;
    }
}

/// Surbrillance d'un slot survolé (`fillGradient(..., -2130706433)`).
pub fn draw_slot_highlight(list: &mut DrawList, x: i32, y: i32) {
    list.fill_f(x as f32, y as f32, (x + 16) as f32, (y + 16) as f32, argb(0x80FF_FFFF));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_block_lighting_follows_vanilla_lights() {
        // Faces visibles avec la rotation GUI : dessus, est (gauche), nord (droite).
        let rot = gui_rotation();
        assert!((rot * Vec3::Y).z > 0.0);
        assert!((rot * Vec3::X).z > 0.0 && (rot * Vec3::X).x < 0.0, "est à gauche");
        assert!((rot * Vec3::NEG_Z).z > 0.0 && (rot * Vec3::NEG_Z).x > 0.0, "nord à droite");
        assert!((rot * Vec3::Z).z < 0.0 && (rot * Vec3::NEG_X).z < 0.0);
        let top = gui_face_light(Vec3::Y);
        let left = gui_face_light(Vec3::X);
        let right = gui_face_light(Vec3::NEG_Z);
        // Valeurs de la formule fixe vanilla (0.4 + 0.6 * somme des diffus).
        assert!((0.55..0.65).contains(&top), "dessus {top}");
        assert!((left - 1.0).abs() < 1e-3, "gauche {left}");
        assert!((0.8..0.9).contains(&right), "droite {right}");
    }

    #[test]
    fn durability_bar_matches_vanilla() {
        assert_eq!(durability_width(0, 250), 13);
        assert_eq!(durability_width(125, 250), 7); // round(6.5) = 7
        assert_eq!(durability_width(249, 250), 0);
        assert_eq!(durability_color(1.0), 0x00FF00);
        assert_eq!(durability_color(0.0), 0xFF0000);
        assert_eq!(roman(4), "IV");
    }
}
