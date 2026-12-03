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

/// `GrassColors.get(0.5, 1.0)` : teinte de l'herbe et des fougères dans l'inventaire.
pub const GRASS_ITEM: u32 = 0x7CBD6B;

/// Couleur (RVB) des effets de potion 1.16.5 (`Effects`), puis poids = amplificateur + 1.
fn effect_color(name: &str) -> u32 {
    match name {
        "speed" => 0x7CAFC6,
        "slowness" => 0x5A6C81,
        "strength" => 0x932423,
        "instant_health" => 0xF82423,
        "instant_damage" => 0x430A09,
        "jump_boost" => 0x22FF4C,
        "regeneration" => 0xCD5CAB,
        "resistance" => 0x99453A,
        "fire_resistance" => 0xE49A3A,
        "water_breathing" => 0x2E5299,
        "invisibility" => 0x7F8392,
        "night_vision" => 0x1F1FA1,
        "weakness" => 0x484D48,
        "poison" => 0x4E9331,
        "luck" => 0x339900,
        "slow_falling" => 0xF7F8E0,
        _ => 0x385DC6,
    }
}

/// Effets (nom, amplificateur) d'une potion vanilla ; vide pour eau/épaisse/étrange/banale.
fn potion_effects(potion: &str) -> Vec<(&'static str, u32)> {
    let p = potion.strip_prefix("minecraft:").unwrap_or(potion);
    let strong = p.starts_with("strong_");
    let base = p.trim_start_matches("long_").trim_start_matches("strong_");
    let amp = strong as u32;
    match base {
        "night_vision" => vec![("night_vision", 0)],
        "invisibility" => vec![("invisibility", 0)],
        "leaping" => vec![("jump_boost", amp)],
        "fire_resistance" => vec![("fire_resistance", 0)],
        "swiftness" => vec![("speed", amp)],
        "slowness" => vec![("slowness", if strong { 3 } else { 0 })],
        "turtle_master" => vec![("slowness", if strong { 5 } else { 3 }), ("resistance", if strong { 3 } else { 2 })],
        "water_breathing" => vec![("water_breathing", 0)],
        "healing" => vec![("instant_health", amp)],
        "harming" => vec![("instant_damage", amp)],
        "poison" => vec![("poison", amp)],
        "regeneration" => vec![("regeneration", amp)],
        "strength" => vec![("strength", amp)],
        "weakness" => vec![("weakness", 0)],
        "luck" => vec![("luck", 0)],
        "slow_falling" => vec![("slow_falling", 0)],
        _ => Vec::new(),
    }
}

/// `PotionUtils.getColor` : moyenne des couleurs d'effets pondérée par (amplificateur + 1) ; eau = 0x385DC6.
pub fn potion_color(potion: Option<&str>) -> u32 {
    let effects = potion.map(potion_effects).unwrap_or_default();
    if effects.is_empty() {
        return 0x385DC6;
    }
    let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (name, amp) in effects {
        let (c, w) = (effect_color(name), (amp + 1) as f32);
        r += w * (c >> 16 & 255) as f32;
        g += w * (c >> 8 & 255) as f32;
        b += w * (c & 255) as f32;
        n += w;
    }
    ((r / n) as u32) << 16 | ((g / n) as u32) << 8 | (b / n) as u32
}

/// Couleurs (principale, secondaire) des œufs d'apparition 1.16.5 (`EntityType` + `SpawnEggItem`).
pub fn spawn_egg_colors(item: &str) -> (u32, u32) {
    let mob = item.strip_suffix("_spawn_egg").unwrap_or(item);
    match mob {
        "bat" => (4996656, 986895),
        "blaze" => (16167425, 16775294),
        "cat" => (15714446, 9794134),
        "cave_spider" => (803406, 11013646),
        "chicken" => (10592673, 16711680),
        "cod" => (12691306, 15058059),
        "cow" => (4470310, 10592673),
        "creeper" => (894731, 0),
        "dolphin" => (2243405, 16382457),
        "donkey" => (5457209, 8811878),
        "drowned" => (9433559, 7969893),
        "elder_guardian" => (13552826, 7632531),
        "enderman" => (1447446, 0),
        "endermite" => (1447446, 7237230),
        "evoker" => (9804699, 1973790),
        "fox" => (14005919, 13396256),
        "ghast" => (16382457, 12369084),
        "guardian" => (5931634, 15826224),
        "hoglin" => (13004373, 6251620),
        "horse" => (12623485, 15656192),
        "husk" => (7958625, 15125652),
        "llama" => (12623485, 10051392),
        "magma_cube" => (3407872, 16579584),
        "mooshroom" => (10489616, 12040119),
        "mule" => (1769984, 5321501),
        "ocelot" => (15720061, 5653556),
        "panda" => (15198183, 1776418),
        "parrot" => (894731, 16711680),
        "phantom" => (4411786, 8978176),
        "pig" => (15771042, 14377823),
        "piglin" => (10051392, 16380836),
        "pillager" => (5451574, 9804699),
        "polar_bear" => (15921906, 9803152),
        "pufferfish" => (16167425, 3654642),
        "rabbit" => (10051392, 7555121),
        "ravager" => (7697520, 5984329),
        "salmon" => (10489616, 951412),
        "sheep" => (15198183, 16758197),
        "shulker" => (9725844, 5060690),
        "silverfish" => (7237230, 3158064),
        "skeleton" => (12698049, 4802889),
        "skeleton_horse" => (6842447, 15066584),
        "slime" => (5349438, 8306542),
        "spider" => (3419431, 11013646),
        "squid" => (2243405, 7375001),
        "stray" => (6387319, 14543594),
        "strider" => (10236982, 5065037),
        "trader_llama" => (15377456, 4547222),
        "tropical_fish" => (15690005, 16775663),
        "turtle" => (15198183, 44975),
        "vex" => (8032420, 15265265),
        "villager" => (5651507, 12422002),
        "vindicator" => (9804699, 2580065),
        "wandering_trader" => (4547222, 15377456),
        "witch" => (3407872, 5349438),
        "wither_skeleton" => (1315860, 4672845),
        "wolf" => (14144467, 13545366),
        "zoglin" => (13004373, 15132390),
        "zombie" => (44975, 7969893),
        "zombie_horse" => (3232308, 9945732),
        "zombie_villager" => (5651507, 7969893),
        "zombified_piglin" => (15373203, 5009705),
        _ => (0xB0B0B0, 0x606060),
    }
}

/// Couleur d'une feuille d'objet (`ItemColors`).
pub fn leaves_item_tint(name: &str) -> u32 {
    match name {
        "spruce_leaves" => 0x619961,
        "birch_leaves" => 0x80A755,
        _ => 0x48B518,
    }
}

/// Couleur de teinte d'un bloc dans l'inventaire (`ItemColors`/`BlockColors` par défaut).
pub fn block_item_tint(state: BlockStateId) -> u32 {
    let r = registry();
    let b = r.block_of(state);
    if let Some(&c) = r.constant_tints.get(&b.id) {
        return c;
    }
    match b.name.as_str() {
        // ItemColors : GrassColors.get(0.5, 1.0) pour l'herbe, FoliageColors par essence pour les feuilles.
        "grass_block" | "grass" | "tall_grass" | "fern" | "large_fern" | "potted_fern" | "sugar_cane" => GRASS_ITEM,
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
pub fn flat_item_tint(stack: &ItemStack, layer_tint: i8) -> u32 {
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
        let p = stack.tag.as_ref().and_then(|t| t.potion.as_deref());
        return if layer_tint == 0 { potion_color(p) } else { 0xFFFFFF };
    }
    if name.ends_with("_spawn_egg") {
        let (a, b) = spawn_egg_colors(name);
        return if layer_tint == 0 { a } else { b };
    }
    match name {
        "filled_map" => 0x46402E,
        "firework_star" => 0x8A8A8A,
        "grass" | "tall_grass" | "fern" | "large_fern" => GRASS_ITEM,
        "vine" => 0x48B518,
        n if n.ends_with("_leaves") => leaves_item_tint(n),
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

/// Vrai si l'objet affiche le reflet d'enchantement (`ItemStack.hasEffect`).
pub fn item_has_glint(stack: &ItemStack) -> bool {
    let name = stack.name();
    if !stack.enchantments().is_empty() || stack.tag.as_ref().map(|t| !t.stored_enchantments.is_empty()).unwrap_or(false) {
        return true;
    }
    if matches!(name, "enchanted_golden_apple" | "enchanted_book" | "nether_star" | "experience_bottle") {
        return true;
    }
    // PotionItem.hasEffect : potion avec au moins un effet.
    if name.ends_with("potion") {
        return stack.tag.as_ref().and_then(|t| t.potion.as_deref()).map(|p| !potion_effects(p).is_empty()).unwrap_or(false);
    }
    false
}

/// Couleur du reflet en (u, v) 0..1 sur l'icône : texture `misc/enchanted_item_glint` mise à l'échelle 8,
/// pivotée de 10 degres et défilante (`RenderState.GlintTexturing`) ; alpha selon l'intensité.
fn glint_sample(img: &image::RgbaImage, u: f32, v: f32, alpha: u8) -> [u8; 4] {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let ms = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as f32;
    let (f, f1) = ((ms % 3000.0) / 3000.0 * 8.0, (ms % 4873.0) / 4873.0 * 8.0);
    let (c, s) = (10f32.to_radians().cos(), 10f32.to_radians().sin());
    let (a, b) = (u * 8.0, v * 8.0);
    let (tu, tv) = (c * a - s * b + f, s * a + c * b + f1);
    let (w, h) = (img.width().max(1), img.height().max(1));
    let px = img.get_pixel(((tu.rem_euclid(1.0)) * w as f32) as u32 % w, ((tv.rem_euclid(1.0)) * h as f32) as u32 % h).0;
    let m = px[0].max(px[1]).max(px[2]).max(1) as f32;
    let k = (m / 255.0 * 0.6 * alpha as f32).min(255.0);
    [(px[0] as f32 / m * 255.0) as u8, (px[1] as f32 / m * 255.0) as u8, (px[2] as f32 / m * 255.0) as u8, k as u8]
}

/// Reflet d'un sprite plat : un bloc coloré par pixel opaque du sprite.
fn draw_flat_glint(list: &mut DrawList, assets: &Assets, sp: &voxel_assets::AtlasSprite, x: f32, y: f32, size: f32, alpha: u8) {
    let glint = assets.texture("misc/enchanted_item_glint");
    let atlas = &assets.atlas.image;
    let (aw, ah) = (atlas.width() as f32, atlas.height() as f32);
    let (w, h) = (sp.w.max(1), sp.h.max(1));
    let (pw, ph) = (size / w as f32, size / h as f32);
    for j in 0..h {
        for i in 0..w {
            let ax = ((sp.u0 + (sp.u1 - sp.u0) * (i as f32 + 0.5) / w as f32) * aw) as u32;
            let ay = ((sp.v0 + (sp.v1 - sp.v0) * (j as f32 + 0.5) / h as f32) * ah) as u32;
            if ax >= atlas.width() || ay >= atlas.height() || atlas.get_pixel(ax, ay).0[3] < 128 {
                continue;
            }
            let c = glint_sample(glint, (i as f32 + 0.5) / w as f32, (j as f32 + 0.5) / h as f32, alpha);
            list.fill_f(x + i as f32 * pw, y + j as f32 * ph, x + (i + 1) as f32 * pw, y + (j + 1) as f32 * ph, c);
        }
    }
}

/// Projection GUI d'un modèle cuit (bloc ou modèle d'inventaire `*_inventory`).
pub fn draw_model_icon(list: &mut DrawList, model: &voxel_assets::BakedModel, tint: u32, x: f32, y: f32, size: f32, alpha: u8) {
    draw_model_icon_ex(list, model, tint, x, y, size, alpha, None);
}

/// Idem avec reflet d'enchantement optionnel (texture du reflet) sur chaque face visible.
#[allow(clippy::too_many_arguments)]
pub fn draw_model_icon_ex(
    list: &mut DrawList,
    model: &voxel_assets::BakedModel,
    tint: u32,
    x: f32,
    y: f32,
    size: f32,
    alpha: u8,
    glint: Option<&image::RgbaImage>,
) {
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
    for q in &quads {
        list.quad(TexId::ATLAS, Blend::Alpha, q.pts, q.uv, [q.col; 4]);
    }
    if let Some(g) = glint {
        // Reflet : face découpée en 4x4 cellules colorées selon la position sur l'icône.
        const N: usize = 4;
        for q in &quads {
            let at = |s: f32, t: f32| {
                let top = [q.pts[0][0] + (q.pts[3][0] - q.pts[0][0]) * s, q.pts[0][1] + (q.pts[3][1] - q.pts[0][1]) * s];
                let bot = [q.pts[1][0] + (q.pts[2][0] - q.pts[1][0]) * s, q.pts[1][1] + (q.pts[2][1] - q.pts[1][1]) * s];
                [top[0] + (bot[0] - top[0]) * t, top[1] + (bot[1] - top[1]) * t]
            };
            for j in 0..N {
                for i in 0..N {
                    let (s0, s1, t0, t1) = (i as f32 / N as f32, (i + 1) as f32 / N as f32, j as f32 / N as f32, (j + 1) as f32 / N as f32);
                    let c = at((s0 + s1) / 2.0, (t0 + t1) / 2.0);
                    let col = glint_sample(g, (c[0] - x) / size, (c[1] - y) / size, alpha);
                    list.quad(TexId::WHITE, Blend::Alpha, [at(s0, t0), at(s0, t1), at(s1, t1), at(s1, t0)], [[0.0; 2]; 4], [col; 4]);
                }
            }
        }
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
    let glint = item_has_glint(stack).then(|| assets.texture("misc/enchanted_item_glint"));
    // Modèle d'inventaire exact (clôture, mur, bouton...) s'il existe.
    if let Some(baked) = assets.item_models.baked(stack.item) {
        let tint = match model {
            ItemModel::Block { state } => block_item_tint(*state),
            _ => 0xFFFFFF,
        };
        draw_model_icon_ex(list, baked, tint, x, y, size, alpha, glint);
        return;
    }
    match model {
        ItemModel::Block { state } => {
            draw_model_icon_ex(list, assets.block_models.get(*state, BlockPos::ZERO), block_item_tint(*state), x, y, size, alpha, glint)
        }
        ItemModel::Flat { layers } => {
            for (sprite, tint) in layers {
                let c = flat_item_tint(stack, *tint);
                list.rect_uv(TexId::ATLAS, x, y, x + size, y + size, sprite.u0, sprite.v0, sprite.u1, sprite.v1, mul_color(c, 1.0, alpha));
            }
            if glint.is_some() {
                for (sprite, _) in layers.iter().take(1) {
                    draw_flat_glint(list, assets, sprite, x, y, size, alpha);
                }
            }
        }
        ItemModel::Special { .. } if stack.name() == "shield" => {
            // Bouclier : modèle 3D (`ShieldModel`) rendu une fois en logiciel, puis mis en cache.
            let tex_name = crate::render::entity::SHIELD_TEX;
            let key = format!("$icon:{tex_name}");
            let id = if list.textures.has_custom(&key) {
                list.textures.id(&key)
            } else {
                let tex = assets.textures.get(tex_name).unwrap_or_else(|| assets.texture(tex_name));
                let img = crate::render::entity::render_shield_icon(tex, 64);
                list.textures.set_custom(&key, std::sync::Arc::new(img), true)
            };
            list.rect_uv(id, x, y, x + size, y + size, 0.0, 0.0, 1.0, 1.0, [255, 255, 255, alpha]);
        }
        ItemModel::Special { .. } if chest_texture(stack.name()).is_some() => {
            // Coffres : modèle 3D de l'entité de bloc rendu une fois en logiciel, puis mis en cache.
            let tex_name = chest_texture(stack.name()).unwrap_or("entity/chest/normal");
            let key = format!("$icon:{tex_name}");
            let id = if list.textures.has_custom(&key) {
                list.textures.id(&key)
            } else {
                let tex = assets.textures.get(tex_name).unwrap_or_else(|| assets.texture(tex_name));
                let img = crate::render::entity::render_chest_icon(tex, 64);
                list.textures.set_custom(&key, std::sync::Arc::new(img), true)
            };
            list.rect_uv(id, x, y, x + size, y + size, 0.0, 0.0, 1.0, 1.0, [255, 255, 255, alpha]);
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
            if glint.is_some() {
                draw_flat_glint(list, assets, fallback, x, y, size, alpha);
            }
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
static LANG: std::sync::OnceLock<rustc_hash::FxHashMap<String, String>> = std::sync::OnceLock::new();

/// Installe les traductions du pack importé (`lang/fr_fr.json`) ; sans appel, noms anglais du registry.
pub fn install_lang(lang: rustc_hash::FxHashMap<String, String>) {
    if !lang.is_empty() {
        let _ = LANG.set(lang);
    }
}

/// Nom affiché d'une pile : nom personnalisé, sinon traduction `item.minecraft.x`/`block.minecraft.x`, sinon registry.
pub fn stack_display_name(stack: &ItemStack) -> String {
    let custom = stack.tag.as_ref().and_then(|t| t.display_name.clone());
    custom.or_else(|| translate_name(LANG.get()?, stack.name())).unwrap_or_else(|| stack.display_name())
}

fn translate_name(lang: &rustc_hash::FxHashMap<String, String>, name: &str) -> Option<String> {
    lang.get(&format!("item.minecraft.{name}")).or_else(|| lang.get(&format!("block.minecraft.{name}"))).cloned()
}

thread_local! {
    /// Infobulles avancées (F3+H) : identifiant, durabilité et nombre d'étiquettes NBT.
    static ADVANCED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn advanced_tooltips() -> bool {
    ADVANCED.with(|a| a.get())
}

pub fn set_advanced_tooltips(on: bool) {
    ADVANCED.with(|a| a.set(on));
}

pub fn tooltip_lines(stack: &ItemStack) -> Vec<String> {
    let mut lines = Vec::new();
    if stack.is_empty() {
        return lines;
    }
    let name = stack_display_name(stack);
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
    // `ItemStack.getTooltip` avec `TooltipFlags.ADVANCED` : durabilité (si abîmé), identifiant, NBT.
    if advanced_tooltips() {
        let max = stack.max_damage();
        if max > 0 && stack.damage > 0 {
            lines.push(format!("Durabilité : {} / {}", max - stack.damage.min(max), max));
        }
        lines.push(format!("§8minecraft:{}", stack.name()));
        if stack.tag.is_some() {
            lines.push("§8NBT : étiquettes présentes".into());
        }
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

/// Texture d'entité des coffres dessinés en 3D dans l'inventaire.
fn chest_texture(name: &str) -> Option<&'static str> {
    match name {
        "chest" => Some("entity/chest/normal"),
        "trapped_chest" => Some("entity/chest/trapped"),
        "ender_chest" => Some("entity/chest/ender"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn potion_colors_follow_vanilla() {
        assert_eq!(potion_color(None), 0x385DC6);
        assert_eq!(potion_color(Some("minecraft:awkward")), 0x385DC6);
        assert_eq!(potion_color(Some("minecraft:healing")), 0xF82423);
        assert_eq!(potion_color(Some("minecraft:strong_swiftness")), 0x7CAFC6);
        // Maître tortue : lenteur IV (poids 4) et résistance III (poids 3).
        let c = potion_color(Some("minecraft:turtle_master"));
        let want = ((0x5Ai32 * 4 + 0x99 * 3) / 7) as u32;
        assert_eq!(c >> 16, want);
    }

    #[test]
    fn spawn_egg_and_foliage_tints() {
        assert_eq!(spawn_egg_colors("creeper_spawn_egg"), (894731, 0));
        assert_eq!(spawn_egg_colors("pig_spawn_egg"), (15771042, 14377823));
        assert_eq!(leaves_item_tint("oak_leaves"), 0x48B518);
        assert_eq!(leaves_item_tint("birch_leaves"), 0x80A755);
        let egg = ItemStack::of("zombie_spawn_egg", 1);
        assert_eq!(flat_item_tint(&egg, 0), 44975);
        assert_eq!(flat_item_tint(&egg, 1), 7969893);
        let mut boots = ItemStack::of("leather_boots", 1);
        assert_eq!(flat_item_tint(&boots, 0), 0xA06540);
        boots.tag = Some(Box::new(voxel_core::ItemTag { color: Some(0x3AB3DA), ..Default::default() }));
        assert_eq!(flat_item_tint(&boots, 0), 0x3AB3DA);
        assert_eq!(flat_item_tint(&boots, 1), 0xFFFFFF);
    }

    #[test]
    fn lang_translates_items_and_blocks() {
        let mut l = rustc_hash::FxHashMap::default();
        l.insert("item.minecraft.apple".to_string(), "Pomme".to_string());
        l.insert("block.minecraft.stone".to_string(), "Pierre".to_string());
        assert_eq!(translate_name(&l, "apple").as_deref(), Some("Pomme"));
        assert_eq!(translate_name(&l, "stone").as_deref(), Some("Pierre"));
        assert_eq!(translate_name(&l, "diamond"), None);
    }

    #[test]
    fn glint_only_for_effect_items() {
        assert!(!item_has_glint(&ItemStack::of("diamond_sword", 1)));
        assert!(item_has_glint(&ItemStack::of("enchanted_golden_apple", 1)));
        assert!(!item_has_glint(&ItemStack::of("potion", 1)));
        let mut p = ItemStack::of("potion", 1);
        p.tag = Some(Box::new(voxel_core::ItemTag { potion: Some("minecraft:healing".into()), ..Default::default() }));
        assert!(item_has_glint(&p));
    }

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
