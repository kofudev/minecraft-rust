//! Textures d'entités originales aux dispositions UV des modèles 1.16.5.
//!
//! Convention vanilla des boîtes (`ModelRenderer.addBox` avec `texOffs(u, v)`, taille
//! w x h x d) : dessus (u+d, v, w, d), dessous (u+d+w, v, w, d), puis sur la ligne v+d :
//! droite (u, v+d, d, h), avant (u+d, v+d, w, h), gauche (u+d+w, v+d, d, h),
//! arrière (u+2d+w, v+d, w, h). Les décalages de chaque modèle sont cités ci-dessous.
use super::*;

pub const NAMES: &[&str] = &[
    "steve",
    "alex",
    "zombie/zombie",
    "skeleton/skeleton",
    "creeper/creeper",
    "spider/spider",
    "spider_eyes",
    "enderman/enderman",
    "enderman/enderman_eyes",
    "pig/pig",
    "cow/cow",
    "sheep/sheep",
    "sheep/sheep_fur",
    "chicken",
    "villager/villager",
    "chest/normal",
    "chest/normal_left",
    "chest/normal_right",
    "chest/trapped",
    "chest/ender",
    "shield_base_nopattern",
    "experience_orb",
    "minecart",
    "projectiles/arrow",
    "zombie/husk",
    "zombie/drowned",
    "zombie/drowned_outer_layer",
    "skeleton/stray",
    "skeleton/stray_overlay",
    "skeleton/wither_skeleton",
    "spider/cave_spider",
    "piglin/piglin",
    "piglin/zombified_piglin",
    "hoglin/hoglin",
    "hoglin/zoglin",
    "strider/strider",
    "strider/strider_cold",
    "ghast/ghast",
    "ghast/ghast_shooting",
    "blaze",
    "slime/slime",
    "slime/magmacube",
    "witch",
    "bat",
    "squid",
    "wolf/wolf",
    "wolf/wolf_tame",
    "wolf/wolf_angry",
    "wolf/wolf_collar",
    "silverfish",
    "enchanting_table_book",
    "enderdragon/dragon",
    "enderdragon/dragon_eyes",
    "enderdragon/dragon_exploding",
    "enderdragon/dragon_fireball",
    "end_crystal/end_crystal",
    "end_crystal/end_crystal_beam",
    "beacon_beam",
    "end_gateway_beam",
    "armor/leather_layer_1",
    "armor/leather_layer_2",
    "armor/leather_layer_1_overlay",
    "armor/leather_layer_2_overlay",
    "armor/chainmail_layer_1",
    "armor/chainmail_layer_2",
    "armor/iron_layer_1",
    "armor/iron_layer_2",
    "armor/gold_layer_1",
    "armor/gold_layer_2",
    "armor/diamond_layer_1",
    "armor/diamond_layer_2",
    "armor/netherite_layer_1",
    "armor/netherite_layer_2",
];

/// Armure portée (`BipedArmorLayer`), 64x32 aux boîtes du `BipedModel` : tête (0,0) 8x8x8,
/// chapeau (32,0), torse (16,16) 8x12x4, bras (40,16) 4x12x4, jambes (0,16) 4x12x4.
/// `layer2` = jambières (torse + jambes seulement). Dessin original : plaques à rivets.
fn armor(r: &mut Rng, name: &str) -> RgbaImage {
    let layer2 = name.contains("layer_2");
    let mat = name.trim_start_matches("armor/").split("_layer").next().unwrap_or("iron");
    let base = match mat {
        "leather" => rgb(0xC8C4BC),
        "chainmail" => rgb(0x8A8E94),
        "gold" => rgb(0xE8C040),
        "diamond" => rgb(0x40D8C8),
        "netherite" => rgb(0x4A4448),
        _ => rgb(0xD0D2D6),
    };
    let overlay = name.ends_with("overlay");
    let mut img = new_img(64, 32);
    // Pièces : (u, v, w, h, d, rôle). Le calque 1 porte casque, plastron (torse + épaulières) et bottes
    // (boîtes des jambes) ; le calque 2 les jambières (ceinture + cuisses).
    #[derive(Clone, Copy, PartialEq)]
    enum Piece {
        Helmet,
        Chest,
        Shoulder,
        Boot,
        Belt,
        Thigh,
    }
    let pieces: Vec<(i32, i32, i32, i32, i32, Piece)> = if layer2 {
        vec![(16, 16, 8, 12, 4, Piece::Belt), (0, 16, 4, 12, 4, Piece::Thigh)]
    } else {
        vec![
            (0, 0, 8, 8, 8, Piece::Helmet),
            (16, 16, 8, 12, 4, Piece::Chest),
            (40, 16, 4, 12, 4, Piece::Shoulder),
            (0, 16, 4, 12, 4, Piece::Boot),
        ]
    };
    // Parties couvertes (dessin original) : visage dégagé, épaulières courtes, bottes basses, jambières
    // de la taille aux chevilles. Le reste reste transparent pour laisser voir le corps.
    let covered = |p: Piece, f: Face, x: i32, y: i32, w: i32| -> bool {
        match p {
            Piece::Helmet => match f {
                Face::Bottom => false,
                Face::Front => y <= 1 || ((x == 0 || x == w - 1) && y <= 5),
                Face::Left | Face::Right => y <= 6,
                _ => true,
            },
            Piece::Chest => f != Face::Bottom,
            Piece::Shoulder => f == Face::Top || (!matches!(f, Face::Bottom) && y <= 4),
            Piece::Boot => f == Face::Bottom || (!matches!(f, Face::Top) && y >= 8),
            Piece::Belt => !matches!(f, Face::Top | Face::Bottom) && y >= 8,
            Piece::Thigh => f == Face::Top || (!matches!(f, Face::Bottom) && y <= 9),
        }
    };
    for (u, v, w, h, d, piece) in pieces {
        paint_box(&mut img, u, v, w, h, d, |f, x, y| {
            if !covered(piece, f, x, y, w) {
                return [0; 4];
            }
            if overlay {
                // Coutures du cuir : points clairs sur les bords des faces.
                return if (x + y) % 4 == 0 && (x == 0 || y == 0) && !matches!(f, Face::Top | Face::Bottom) {
                    rgb(0xFFFFFF)
                } else {
                    [0; 4]
                };
            }
            let fw = match f {
                Face::Left | Face::Right => d,
                _ => w,
            };
            let k = match f {
                Face::Top => 1.12,
                Face::Bottom => 0.72,
                Face::Front => 1.0,
                _ => 0.9,
            };
            let mut c = shade(base, k * (1.0 + (r.f() - 0.5) * 0.1));
            if mat == "chainmail" && (x + y) % 2 == 0 {
                c = shade(c, 0.72);
            }
            // Arêtes : bord haut éclairé, bords latéraux et bas assombris (relief des plaques).
            let last_row = match piece {
                Piece::Shoulder => 4,
                Piece::Thigh => 9,
                Piece::Helmet if matches!(f, Face::Left | Face::Right | Face::Front) => 5,
                _ => h - 1,
            };
            if !matches!(f, Face::Top | Face::Bottom) {
                if y == 0 || (piece == Piece::Boot && y == 8) || (piece == Piece::Belt && y == 8) {
                    c = shade(c, 1.25);
                } else if x == 0 || x == fw - 1 || y == last_row {
                    c = shade(c, 0.74);
                }
                // Rivets clairs sur les plaques de métal.
                if mat != "leather" && mat != "chainmail" && (x == 1 || x == fw - 2) && (y == 2 || y == 10) && fw > 3 {
                    c = shade(base, 1.45);
                }
            }
            c
        });
    }
    if !overlay && !layer2 && mat != "leather" {
        // Arête du nasal sur le devant du casque.
        let (fx, fy) = front(0, 0, 8);
        img.put(fx + 3, fy + 2, shade(base, 0.8));
        img.put(fx + 4, fy + 2, shade(base, 0.8));
    }
    img
}

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Top,
    Bottom,
    Right,
    Front,
    Left,
    Back,
}

/// Rectangles (x, y, w, h) des faces d'une boîte.
fn faces(u: i32, v: i32, w: i32, h: i32, d: i32) -> [(Face, i32, i32, i32, i32); 6] {
    [
        (Face::Top, u + d, v, w, d),
        (Face::Bottom, u + d + w, v, w, d),
        (Face::Right, u, v + d, d, h),
        (Face::Front, u + d, v + d, w, h),
        (Face::Left, u + d + w, v + d, d, h),
        (Face::Back, u + 2 * d + w, v + d, w, h),
    ]
}

/// Remplit toutes les faces d'une boîte avec `col(face, x_local, y_local)`.
fn paint_box(img: &mut RgbaImage, u: i32, v: i32, w: i32, h: i32, d: i32, mut col: impl FnMut(Face, i32, i32) -> C) {
    for (f, x, y, fw, fh) in faces(u, v, w, h, d) {
        for yy in 0..fh {
            for xx in 0..fw {
                img.put(x + xx, y + yy, col(f, xx, yy));
            }
        }
    }
}

/// Boîte unie bruitée, dessus plus clair, dessous plus sombre.
fn fill_box(img: &mut RgbaImage, r: &mut Rng, (u, v, w, h, d): (i32, i32, i32, i32, i32), c: C, var: f32) {
    paint_box(img, u, v, w, h, d, |f, _, _| {
        let k = match f {
            Face::Top => 1.06,
            Face::Bottom => 0.86,
            _ => 1.0,
        };
        shade(c, k * (1.0 + (r.f() - 0.5) * var))
    });
}

/// Origine (x, y) de la face avant d'une boîte.
fn front(u: i32, v: i32, d: i32) -> (i32, i32) {
    (u + d, v + d)
}

fn eyes(img: &mut RgbaImage, fx: i32, fy: i32, w: i32, row: i32, white: C, pupil: C) {
    let (l, rr) = (fx + w / 2 - 3, fx + w / 2 + 1);
    img.put(l, fy + row, white);
    img.put(l + 1, fy + row, pupil);
    img.put(rr, fy + row, pupil);
    img.put(rr + 1, fy + row, white);
}

/// Joueur / zombie (modèle humanoïde 64x64).
#[allow(clippy::too_many_arguments)]
fn humanoid(r: &mut Rng, skin: C, hair: C, shirt: C, pants: C, shoes: C, slim: bool, overlay: bool) -> RgbaImage {
    let mut img = new_img(64, 64);
    let aw = if slim { 3 } else { 4 };
    // Tête (0,0) 8x8x8 : cheveux sur le dessus, l'arrière et le haut des côtés.
    paint_box(&mut img, 0, 0, 8, 8, 8, |f, _x, y| {
        let n = 1.0 + (r.f() - 0.5) * 0.08;
        match f {
            Face::Top | Face::Back => shade(hair, n),
            Face::Right | Face::Left if y < 3 => shade(hair, n),
            Face::Front if y < 2 => shade(hair, n),
            Face::Bottom => shade(skin, 0.85),
            _ => shade(skin, n),
        }
    });
    let (fx, fy) = front(0, 0, 8);
    eyes(&mut img, fx, fy, 8, 4, rgb(0xF0F0F0), rgb(0x3A2A5A));
    img.hline(fx + 3, fy + 6, 2, shade(skin, 0.7));
    img.put(fx, fy + 2, hair);
    img.put(fx + 7, fy + 2, hair);
    // Corps (16,16) 8x12x4 ; bras droit (40,16) ; jambe droite (0,16).
    fill_box(&mut img, r, (16, 16, 8, 12, 4), shirt, 0.08);
    fill_box(&mut img, r, (40, 16, aw, 12, 4), shirt, 0.08);
    fill_box(&mut img, r, (0, 16, 4, 12, 4), pants, 0.08);
    // Bras/jambe gauches (32,48) / (16,48).
    fill_box(&mut img, r, (32, 48, aw, 12, 4), shirt, 0.08);
    fill_box(&mut img, r, (16, 48, 4, 12, 4), pants, 0.08);
    // Mains (bas des bras en peau) et chaussures.
    for (u, v) in [(40, 16), (32, 48)] {
        for (f, x, y, fw, fh) in faces(u, v, aw, 12, 4) {
            if !matches!(f, Face::Top) {
                let start = if matches!(f, Face::Bottom) { 0 } else { fh - 4 };
                img.rect(x, y + start, fw, fh - start, skin);
            }
        }
    }
    for (u, v) in [(0, 16), (16, 48)] {
        for (f, x, y, fw, fh) in faces(u, v, 4, 12, 4) {
            if !matches!(f, Face::Top) {
                let start = if matches!(f, Face::Bottom) { 0 } else { fh - 2 };
                img.rect(x, y + start, fw, fh - start, shoes);
            }
        }
    }
    // Ceinture et col.
    img.hline(20, 20 + 10, 8, shade(pants, 0.6));
    img.hline(22, 20, 4, shade(skin, 0.95));
    if overlay {
        // Calque « chapeau » : mèche de cheveux sur le front.
        let (hx, hy) = front(32, 0, 8);
        img.hline(hx, hy, 8, shade(hair, 1.1));
        img.put(hx + 1, hy + 1, shade(hair, 1.1));
        img.put(hx + 6, hy + 1, shade(hair, 0.9));
    }
    img
}

fn quadruped_legs(img: &mut RgbaImage, r: &mut Rng, (u, v): (i32, i32), (w, h, d): (i32, i32, i32), c: C, hoof: C) {
    fill_box(img, r, (u, v, w, h, d), c, 0.08);
    for (f, x, y, fw, fh) in faces(u, v, w, h, d) {
        if matches!(f, Face::Bottom) {
            img.rect(x, y, fw, fh, hoof);
        } else if !matches!(f, Face::Top) {
            img.rect(x, y + fh - 2, fw, 2, hoof);
        }
    }
}

fn chest(r: &mut Rng, wood: C, trim: C, lock: C, width: i32) -> RgbaImage {
    let mut img = new_img(64, 64);
    let plank = |r: &mut Rng, y: i32| shade(wood, 0.92 + (y % 4 == 3) as i32 as f32 * -0.15 + r.f() * 0.12);
    // Couvercle (0,0) w x 5 x 14 ; corps (0,19) w x 10 x 14 (ChestTileEntityRenderer 1.15+).
    for (v, h) in [(0, 5), (19, 10)] {
        paint_box(&mut img, 0, v, width, h, 14, |_, _, y| plank(r, y));
        for (_, x, y, fw, fh) in faces(0, v, width, h, 14) {
            img.frame(x, y, fw, fh, trim);
        }
    }
    // Serrure (0,0) 2x4x1 (1x4x1 pour les moitiés de coffre double).
    let lw = if width == 14 { 2 } else { 1 };
    paint_box(&mut img, 0, 0, lw, 4, 1, |_, _, _| lock);
    img.put(1, 2, shade(lock, 0.5));
    img
}

/// Bouclier 64x64 (`ShieldModel` 1.16.5) : planche (0,0) 12x22x1, poignée (26,0) 2x6x6.
/// Planches verticales cerclées de fer sur la face avant, revers plus sombre.
fn shield(r: &mut Rng) -> RgbaImage {
    let mut img = new_img(64, 64);
    let wood = rgb(0x8A6238);
    let iron = rgb(0x9A9AA2);
    paint_box(&mut img, 0, 0, 12, 22, 1, |f, x, _| match f {
        Face::Front => shade(wood, 0.9 + (x % 4 == 3) as i32 as f32 * -0.2 + r.f() * 0.12),
        Face::Back => shade(wood, 0.7 + r.f() * 0.08),
        _ => shade(iron, 0.85 + r.f() * 0.1),
    });
    // Face avant (1,1) et revers (14,1), celui que voit le joueur qui tient le bouclier : cerclage de fer.
    for bx in [1, 14] {
        img.frame(bx, 1, 12, 22, iron);
        img.hline(bx + 1, 11, 10, shade(iron, 0.8));
    }
    paint_box(&mut img, 26, 0, 2, 6, 6, |_, _, _| shade(rgb(0x5A3E22), 0.9 + r.f() * 0.1));
    img
}

/// Humanoïdes 64x64 : husk, noyé (+ calque extérieur), piglins.
fn humanoid_variant(r: &mut Rng, name: &str) -> RgbaImage {
    match name {
        "zombie/husk" => {
            let mut img = humanoid(r, rgb(0x8A7A5A), rgb(0x5A4A32), rgb(0x6A5A3A), rgb(0x4A3E2A), rgb(0x3A3020), false, false);
            let (fx, fy) = front(0, 0, 8);
            eyes(&mut img, fx, fy, 8, 4, rgb(0x2A2216), rgb(0x0A0A0A));
            img
        }
        "zombie/drowned" => {
            let mut img = humanoid(r, rgb(0x4A8A84), rgb(0x2A5A56), rgb(0x3A6A70), rgb(0x2A4A5A), rgb(0x2A3A3A), false, false);
            let (fx, fy) = front(0, 0, 8);
            eyes(&mut img, fx, fy, 8, 4, rgb(0x9AF0E0), rgb(0x40C8B0));
            img
        }
        "zombie/drowned_outer_layer" => {
            // Algues pendantes (alpha) sur les boîtes du corps et des membres.
            let mut img = new_img(64, 64);
            for (u, v, w, h, d) in
                [(0, 0, 8, 8, 8), (16, 16, 8, 12, 4), (40, 16, 4, 12, 4), (0, 16, 4, 12, 4), (32, 48, 4, 12, 4), (16, 48, 4, 12, 4)]
            {
                paint_box(&mut img, u, v, w, h, d, |f, x, y| {
                    if !matches!(f, Face::Top | Face::Bottom) && (x * 5 + 3) % 7 < 2 && y < 9 {
                        shade(rgb(0x3A7A2A), 0.8 + (y % 3) as f32 * 0.1)
                    } else {
                        [0; 4]
                    }
                });
            }
            img
        }
        "piglin/zombified_piglin" | "piglin/piglin" => {
            let zomb = name.ends_with("zombified_piglin");
            let skin = if zomb { rgb(0xD8988A) } else { rgb(0xE8A496) };
            let mut img = humanoid(r, skin, skin, rgb(0x6A4A2A), rgb(0x5A3A22), rgb(0x3A2A1A), false, true);
            // Tête 10x8x8 (0,0) : recouvre la tête humaine.
            fill_box(&mut img, r, (0, 0, 10, 8, 8), skin, 0.06);
            let (fx, fy) = front(0, 0, 8);
            img.put(fx + 2, fy + 3, WHITE);
            img.put(fx + 3, fy + 3, rgb(0x2A1A1A));
            img.put(fx + 6, fy + 3, rgb(0x2A1A1A));
            img.put(fx + 7, fy + 3, WHITE);
            fill_box(&mut img, r, (31, 1, 4, 4, 1), shade(skin, 1.08), 0.04);
            let (sx, sy) = front(31, 1, 1);
            img.put(sx + 1, sy + 2, rgb(0x6A3A3A));
            img.put(sx + 2, sy + 2, rgb(0x6A3A3A));
            fill_box(&mut img, r, (2, 4, 1, 2, 1), rgb(0xF0E8D0), 0.0);
            fill_box(&mut img, r, (2, 0, 1, 2, 1), rgb(0xF0E8D0), 0.0);
            fill_box(&mut img, r, (51, 6, 1, 5, 4), shade(skin, 0.9), 0.06);
            fill_box(&mut img, r, (39, 6, 1, 5, 4), shade(skin, 0.9), 0.06);
            // Ceinture dorée (motif original).
            img.hline(20, 20 + 7, 8, rgb(0xE0B830));
            if zomb {
                // Os à nu et peau verdâtre par plaques.
                for _ in 0..30 {
                    let (x, y) = ((r.f() * 56.0) as i32, (r.f() * 48.0) as i32 + 16);
                    if img.get_pixel(x as u32, y as u32)[3] > 0 {
                        img.put(x, y, if r.chance(0.5) { rgb(0x7AA060) } else { rgb(0xE8E4D8) });
                    }
                }
                let (hx, hy) = front(0, 0, 8);
                img.rect(hx + 6, hy + 1, 3, 2, rgb(0xE8E4D8));
            }
            img
        }
        _ => noise_tex(r, 64, 64, super::blocks::hashed_color(name), 0.8, 1.15, 4),
    }
}

/// Squelettes 64x32 : stray (+ calque de haillons), squelette wither.
fn skeleton_variant(r: &mut Rng, name: &str) -> RgbaImage {
    let mut img = new_img(64, 32);
    if name.ends_with("stray_overlay") {
        let cloth = rgb(0x7A8C90);
        for (u, v, w, h, d) in [(32, 0, 8, 8, 8), (16, 16, 8, 12, 4), (40, 16, 2, 12, 2), (0, 16, 2, 12, 2)] {
            paint_box(&mut img, u, v, w, h, d, |f, x, y| {
                if matches!(f, Face::Bottom) || (y > 6 && (x + y) % 3 == 0) {
                    [0; 4]
                } else {
                    shade(cloth, 0.85 + ((x * 3 + y) % 4) as f32 * 0.06)
                }
            });
        }
        return img;
    }
    let (bone, dark) = if name.ends_with("wither_skeleton") { (rgb(0x2E2E30), rgb(0x0C0C0C)) } else { (rgb(0xC0CCD0), rgb(0x2A3A44)) };
    fill_box(&mut img, r, (0, 0, 8, 8, 8), bone, 0.08);
    let (fx, fy) = front(0, 0, 8);
    img.rect(fx + 1, fy + 3, 2, 2, dark);
    img.rect(fx + 5, fy + 3, 2, 2, dark);
    img.hline(fx + 2, fy + 6, 4, dark);
    paint_box(&mut img, 16, 16, 8, 12, 4, |_, x, y| if y % 2 == 1 && y < 8 && x > 0 { dark } else { bone });
    fill_box(&mut img, r, (40, 16, 2, 12, 2), bone, 0.08);
    fill_box(&mut img, r, (0, 16, 2, 12, 2), bone, 0.08);
    img
}

pub fn generate(name: &str) -> RgbaImage {
    let mut r = Rng::from_name(&format!("entity/{name}"));
    let r = &mut r;
    match name {
        "steve" => humanoid(r, rgb(0xC8966E), rgb(0x3A2614), rgb(0x3C7848), rgb(0x32374E), rgb(0x3A2A1E), false, true),
        "alex" => humanoid(r, rgb(0xE6BE96), rgb(0xC86E32), rgb(0x965AA0), rgb(0x5A4632), rgb(0x2A2A2A), true, true),
        "zombie/zombie" => {
            let mut img = humanoid(r, rgb(0x5A8C50), rgb(0x2E4A2A), rgb(0x3C506E), rgb(0x463C5A), rgb(0x3A3A3A), false, false);
            let (fx, fy) = front(0, 0, 8);
            eyes(&mut img, fx, fy, 8, 4, rgb(0x1A2A1A), rgb(0x0A0A0A));
            img.hline(fx + 2, fy + 6, 4, rgb(0x2A3A28));
            img
        }
        "skeleton/skeleton" => {
            let mut img = new_img(64, 32);
            let bone = rgb(0xD2D2C8);
            fill_box(&mut img, r, (0, 0, 8, 8, 8), bone, 0.06);
            let (fx, fy) = front(0, 0, 8);
            img.rect(fx + 1, fy + 3, 2, 2, rgb(0x2A2A2A));
            img.rect(fx + 5, fy + 3, 2, 2, rgb(0x2A2A2A));
            img.rect(fx + 3, fy + 5, 2, 1, rgb(0x5A5A5A));
            img.hline(fx + 1, fy + 7, 6, rgb(0x4A4A4A));
            // Corps (16,16) 8x12x4 : côtes.
            paint_box(&mut img, 16, 16, 8, 12, 4, |_, x, y| if y % 2 == 1 && y < 8 && x > 0 { rgb(0x3A3A3A) } else { bone });
            fill_box(&mut img, r, (40, 16, 2, 12, 2), bone, 0.06);
            fill_box(&mut img, r, (0, 16, 2, 12, 2), bone, 0.06);
            img
        }
        "creeper/creeper" => {
            let mut img = new_img(64, 32);
            let green = rgb(0x4CA03C);
            let mottled = |r: &mut Rng| shade(mix(green, rgb(0xA8D890), if r.chance(0.18) { 0.6 } else { 0.0 }), 0.85 + r.f() * 0.3);
            paint_box(&mut img, 0, 0, 8, 8, 8, |_, _, _| mottled(r));
            paint_box(&mut img, 16, 16, 8, 12, 4, |_, _, _| mottled(r));
            paint_box(&mut img, 0, 16, 4, 6, 4, |_, _, _| mottled(r));
            // Visage original : yeux ronds écartés, bouche en fente horizontale.
            let (fx, fy) = front(0, 0, 8);
            img.rect(fx + 1, fy + 2, 2, 2, rgb(0x101810));
            img.rect(fx + 5, fy + 2, 2, 2, rgb(0x101810));
            img.hline(fx + 2, fy + 6, 4, rgb(0x101810));
            img.put(fx + 2, fy + 5, rgb(0x101810));
            img.put(fx + 5, fy + 5, rgb(0x101810));
            img
        }
        "spider/spider" | "spider_eyes" => {
            let mut img = new_img(64, 32);
            let eyes_only = name == "spider_eyes";
            if !eyes_only {
                let body = rgb(0x3A322C);
                fill_box(&mut img, r, (32, 4, 8, 8, 8), body, 0.1); // tête
                fill_box(&mut img, r, (0, 0, 6, 6, 6), shade(body, 0.9), 0.1); // cou
                fill_box(&mut img, r, (0, 12, 10, 8, 12), shade(body, 1.1), 0.12); // abdomen
                fill_box(&mut img, r, (18, 0, 16, 2, 2), shade(body, 0.8), 0.1); // pattes
                for (_, x, y, fw, _) in faces(0, 12, 10, 8, 12) {
                    img.hline(x + 1, y + 2, fw - 2, rgb(0x6A2A20));
                }
            }
            let (fx, fy) = front(32, 4, 8);
            for (x, y) in [(1, 3), (6, 3), (2, 2), (5, 2)] {
                img.put(fx + x, fy + y, rgb(0xE01818));
            }
            img
        }
        "enderman/enderman" | "enderman/enderman_eyes" => {
            let mut img = new_img(64, 32);
            if name.ends_with("enderman") {
                let c = rgb(0x18161C);
                fill_box(&mut img, r, (0, 0, 8, 8, 8), c, 0.15);
                fill_box(&mut img, r, (0, 16, 8, 8, 8), shade(c, 1.1), 0.15);
                fill_box(&mut img, r, (32, 16, 8, 12, 4), c, 0.15);
                fill_box(&mut img, r, (56, 0, 2, 30, 2), c, 0.15);
            }
            let (fx, fy) = front(0, 0, 8);
            img.hline(fx, fy + 4, 3, rgb(0xD070F0));
            img.hline(fx + 5, fy + 4, 3, rgb(0xD070F0));
            img.put(fx + 1, fy + 4, rgb(0xF0C0FF));
            img.put(fx + 6, fy + 4, rgb(0xF0C0FF));
            img
        }
        "pig/pig" => {
            let mut img = new_img(64, 32);
            let pink = rgb(0xEEA4A4);
            fill_box(&mut img, r, (0, 0, 8, 8, 8), pink, 0.06);
            let (fx, fy) = front(0, 0, 8);
            img.rect(fx + 1, fy + 3, 1, 1, WHITE);
            img.rect(fx + 2, fy + 3, 1, 1, rgb(0x2A1A1A));
            img.rect(fx + 5, fy + 3, 1, 1, rgb(0x2A1A1A));
            img.rect(fx + 6, fy + 3, 1, 1, WHITE);
            // Groin (16,16) 4x3x1.
            fill_box(&mut img, r, (16, 16, 4, 3, 1), rgb(0xE08890), 0.05);
            let (sx, sy) = front(16, 16, 1);
            img.put(sx + 1, sy + 1, rgb(0x8A4A50));
            img.put(sx + 2, sy + 1, rgb(0x8A4A50));
            // Corps (28,8) 10x16x8, pattes (0,16) 4x6x4.
            fill_box(&mut img, r, (28, 8, 10, 16, 8), pink, 0.07);
            quadruped_legs(&mut img, r, (0, 16), (4, 6, 4), pink, rgb(0xB07070));
            img
        }
        "cow/cow" => {
            let mut img = new_img(64, 32);
            let brown = rgb(0x4A3426);
            let white = rgb(0xE4E0D8);
            let patch =
                |r: &mut Rng, x: i32, y: i32| if ((x / 3 + y / 4) * 7 + (x * y) % 5) % 6 == 0 || r.chance(0.04) { white } else { brown };
            paint_box(&mut img, 0, 0, 8, 8, 6, |_, x, y| shade(patch(r, x, y), 0.95 + r.f() * 0.1));
            let (fx, fy) = front(0, 0, 6);
            img.rect(fx + 2, fy + 5, 4, 3, rgb(0xB89A8A));
            img.put(fx + 1, fy + 3, BLACK);
            img.put(fx + 6, fy + 3, BLACK);
            fill_box(&mut img, r, (22, 0, 1, 3, 1), rgb(0xD8D0C0), 0.05); // cornes
            paint_box(&mut img, 18, 4, 12, 18, 10, |_, x, y| shade(patch(r, x + 3, y), 0.95 + r.f() * 0.1));
            fill_box(&mut img, r, (52, 0, 4, 6, 1), rgb(0xE0A0A8), 0.05); // pis
            quadruped_legs(&mut img, r, (0, 16), (4, 12, 4), brown, rgb(0x2A2018));
            img
        }
        "sheep/sheep" => {
            let mut img = new_img(64, 32);
            let face = rgb(0xC8B4A8);
            fill_box(&mut img, r, (0, 0, 6, 6, 8), face, 0.06);
            let (fx, fy) = front(0, 0, 8);
            img.put(fx, fy + 2, BLACK);
            img.put(fx + 5, fy + 2, BLACK);
            img.rect(fx + 2, fy + 4, 2, 1, rgb(0x8A6A6A));
            fill_box(&mut img, r, (28, 8, 8, 16, 6), rgb(0xD8D4CC), 0.1);
            quadruped_legs(&mut img, r, (0, 16), (4, 12, 4), face, rgb(0x6A5A50));
            img
        }
        "sheep/sheep_fur" => {
            // Laine blanche en niveaux de gris (teintée par la couleur du mouton côté client).
            let mut img = new_img(64, 32);
            let wool = gray(235);
            paint_box(&mut img, 0, 0, 6, 6, 6, |_, _, _| shade(wool, 0.88 + r.f() * 0.14));
            paint_box(&mut img, 28, 8, 8, 16, 6, |_, x, y| shade(wool, if (x + y) % 3 == 0 { 0.86 } else { 0.95 + r.f() * 0.07 }));
            paint_box(&mut img, 0, 16, 4, 6, 4, |_, _, _| shade(wool, 0.88 + r.f() * 0.14));
            map_px(&mut img, |_, _, c| to_gray(c));
            img
        }
        "chicken" => {
            let mut img = new_img(64, 32);
            let white = rgb(0xF0F0EC);
            fill_box(&mut img, r, (0, 0, 4, 6, 3), white, 0.05);
            let (fx, fy) = front(0, 0, 3);
            img.put(fx, fy + 2, BLACK);
            img.put(fx + 3, fy + 2, BLACK);
            fill_box(&mut img, r, (14, 0, 4, 2, 2), rgb(0xF0A830), 0.05); // bec
            fill_box(&mut img, r, (14, 4, 2, 2, 2), rgb(0xD02020), 0.05); // barbillon
            fill_box(&mut img, r, (0, 9, 6, 8, 6), white, 0.06); // corps
            fill_box(&mut img, r, (26, 0, 3, 5, 3), rgb(0xE8A030), 0.05); // pattes
            fill_box(&mut img, r, (24, 13, 1, 4, 6), shade(white, 0.92), 0.06); // ailes
            img
        }
        "villager/villager" => {
            let mut img = new_img(64, 64);
            let skin = rgb(0xB88A6A);
            let robe = rgb(0x6A4A32);
            fill_box(&mut img, r, (0, 0, 8, 10, 8), skin, 0.05);
            let (fx, fy) = front(0, 0, 8);
            img.hline(fx + 1, fy + 3, 6, rgb(0x3A2A20)); // sourcils
            eyes(&mut img, fx, fy, 8, 4, WHITE, rgb(0x2A6A3A));
            fill_box(&mut img, r, (24, 0, 2, 4, 2), shade(skin, 0.9), 0.05); // nez
            fill_box(&mut img, r, (16, 20, 8, 12, 6), robe, 0.08);
            fill_box(&mut img, r, (0, 38, 8, 18, 6), shade(robe, 0.9), 0.08);
            fill_box(&mut img, r, (44, 22, 4, 8, 4), robe, 0.08);
            fill_box(&mut img, r, (40, 38, 8, 4, 4), skin, 0.05);
            fill_box(&mut img, r, (0, 22, 4, 12, 4), shade(robe, 0.7), 0.08);
            img
        }
        "chest/normal" => chest(r, rgb(0xA07840), rgb(0x4A3418), rgb(0xA8A8B0), 14),
        "chest/normal_left" | "chest/normal_right" => chest(r, rgb(0xA07840), rgb(0x4A3418), rgb(0xA8A8B0), 15),
        "chest/trapped" => chest(r, rgb(0xA07840), rgb(0x8A2A20), rgb(0xA8A8B0), 14),
        "chest/ender" => chest(r, rgb(0x1A2A28), rgb(0x0A1210), rgb(0x40C8A0), 14),
        "shield_base_nopattern" => shield(r),
        n if n.starts_with("armor/") => armor(r, n),
        "experience_orb" => {
            // 4x4 cellules de 16x16, orbes de tailles croissantes (gris-vert teinté par le client).
            let mut img = new_img(64, 64);
            for i in 0..16 {
                let (ox, oy) = ((i % 4) * 16, (i / 4) * 16);
                let rad = 2.0 + (i as f32) * 0.28;
                img.disc(ox as f32 + 8.0, oy as f32 + 8.0, rad, rgb(0xB8E860));
                img.disc(ox as f32 + 7.0, oy as f32 + 7.0, rad * 0.45, rgb(0xF0FFB0));
            }
            img
        }
        "minecart" => {
            let mut img = noise_tex(r, 64, 32, rgb(0x6A6A70), 0.8, 1.15, 4);
            for y in (0..32).step_by(8) {
                img.hline(0, y, 64, rgb(0x3A3A40));
            }
            img
        }
        "projectiles/arrow" => {
            let mut img = new_img(32, 32);
            img.hline(0, 2, 16, rgb(0x6B4F2A));
            img.rect(0, 0, 4, 5, rgb(0xE8E8E8));
            img.rect(13, 1, 3, 3, rgb(0x9A9A9A));
            img.rect(0, 5, 5, 5, rgb(0xE8E8E8));
            img
        }
        n if n.starts_with("zombie/") || n.starts_with("piglin/") => humanoid_variant(r, n),
        n if n.starts_with("skeleton/") => skeleton_variant(r, n),
        "spider/cave_spider" => {
            let mut img = new_img(64, 32);
            let body = rgb(0x1E3A40);
            fill_box(&mut img, r, (32, 4, 8, 8, 8), body, 0.12);
            fill_box(&mut img, r, (0, 0, 6, 6, 6), shade(body, 0.85), 0.12);
            fill_box(&mut img, r, (0, 12, 10, 8, 12), shade(body, 1.15), 0.14);
            fill_box(&mut img, r, (18, 0, 16, 2, 2), shade(body, 0.75), 0.1);
            // Dos tacheté (motif original : losanges sombres).
            for (_, x, y, fw, fh) in faces(0, 12, 10, 8, 12) {
                for i in 0..fw.min(fh) / 3 {
                    img.put(x + 1 + i * 3, y + 1 + (i % 2) * 2, rgb(0x0A1A1C));
                }
            }
            let (fx, fy) = front(32, 4, 8);
            for (x, y) in [(1, 3), (6, 3), (2, 5), (5, 5)] {
                img.put(fx + x, fy + y, rgb(0xE02020));
            }
            img
        }
        n if n.starts_with("hoglin/") => {
            let zog = n.ends_with("zoglin");
            let mut img = new_img(128, 64);
            let hide = if zog { rgb(0xD8A8A4) } else { rgb(0xB0745A) };
            let mane = if zog { rgb(0x9AA088) } else { rgb(0x5A3A2C) };
            fill_box(&mut img, r, (1, 1, 16, 14, 26), hide, 0.12);
            fill_box(&mut img, r, (61, 1, 14, 6, 19), shade(hide, 1.05), 0.1);
            // Groin et yeux sur la face avant de la tête.
            let (fx, fy) = front(61, 1, 19);
            img.rect(fx + 4, fy + 2, 6, 3, shade(hide, 0.75));
            img.put(fx + 5, fy + 3, rgb(0x2A1410));
            img.put(fx + 8, fy + 3, rgb(0x2A1410));
            img.put(fx + 1, fy, rgb(0x101010));
            img.put(fx + 12, fy, rgb(0x101010));
            fill_box(&mut img, r, (1, 1, 6, 1, 4), shade(hide, 0.9), 0.1);
            fill_box(&mut img, r, (1, 6, 6, 1, 4), shade(hide, 0.9), 0.1);
            fill_box(&mut img, r, (10, 13, 2, 11, 2), rgb(0xE8DCC0), 0.06);
            fill_box(&mut img, r, (1, 13, 2, 11, 2), rgb(0xE8DCC0), 0.06);
            for (u, v, w, h) in [(66, 42, 6, 14), (41, 42, 6, 14), (21, 45, 5, 11), (0, 45, 5, 11)] {
                quadruped_legs(&mut img, r, (u, v), (w, h, w), shade(hide, 0.9), rgb(0x3A2A22));
            }
            paint_box(&mut img, 90, 33, 0, 10, 19, |_, _, y| shade(mane, 0.8 + (y % 3) as f32 * 0.1));
            // Crinière : bande sombre sur le dessus du corps.
            let (tx, ty) = (1 + 26, 1);
            for y in 0..26 {
                img.hline(tx + 5, ty + y, 6, shade(mane, 0.9 + r.f() * 0.2));
            }
            if zog {
                // Plaies (motif original) : taches vertes.
                for _ in 0..40 {
                    let (x, y) = ((r.f() * 85.0) as i32 + 1, (r.f() * 14.0) as i32 + 27);
                    img.put(x, y, rgb(0x6A9A5A));
                }
            }
            img
        }
        n if n.starts_with("strider/") => {
            let cold = n.ends_with("cold");
            let mut img = new_img(64, 128);
            let skin = if cold { rgb(0x6A5C8C) } else { rgb(0xA0303C) };
            fill_box(&mut img, r, (0, 0, 16, 14, 16), skin, 0.1);
            let (fx, fy) = front(0, 0, 16);
            img.rect(fx + 3, fy + 4, 3, 2, rgb(0x1A0A0A));
            img.rect(fx + 10, fy + 4, 3, 2, rgb(0x1A0A0A));
            img.hline(fx + 4, fy + 9, 8, shade(skin, 0.5));
            for (u, v) in [(0, 32), (0, 55)] {
                quadruped_legs(&mut img, r, (u, v), (4, 16, 4), shade(skin, 0.85), shade(skin, 0.6));
            }
            let bristle = if cold { rgb(0xB0A8D8) } else { rgb(0xE8C070) };
            for v in [33, 49, 65] {
                paint_box(&mut img, 16, v, 12, 0, 16, |_, x, y| if (x + y) % 3 == 0 { shade(bristle, 0.8) } else { bristle });
            }
            img
        }
        n if n.starts_with("ghast/") => {
            let shooting = n.ends_with("shooting");
            let mut img = new_img(64, 32);
            let c = rgb(0xEEEEEA);
            fill_box(&mut img, r, (0, 0, 16, 16, 16), c, 0.05);
            // Coin (0,0) : tentacules (même décalage UV que le corps).
            fill_box(&mut img, r, (0, 0, 2, 14, 2), shade(c, 0.92), 0.05);
            let (fx, fy) = front(0, 0, 16);
            if shooting {
                img.rect(fx + 3, fy + 4, 3, 3, rgb(0xC02020));
                img.rect(fx + 10, fy + 4, 3, 3, rgb(0xC02020));
                img.rect(fx + 5, fy + 9, 6, 4, rgb(0x2A1A1A));
            } else {
                img.hline(fx + 3, fy + 6, 3, rgb(0x5A5A5A));
                img.hline(fx + 10, fy + 6, 3, rgb(0x5A5A5A));
                img.hline(fx + 6, fy + 11, 4, rgb(0x6A6A6A));
            }
            img.put(fx + 4, fy + 8, rgb(0xB8B8C0));
            img.put(fx + 11, fy + 8, rgb(0xB8B8C0));
            img
        }
        "blaze" => {
            let mut img = new_img(64, 32);
            paint_box(&mut img, 0, 0, 8, 8, 8, |_, x, y| {
                shade(mix(rgb(0xF0C030), rgb(0xD07010), ((x * 3 + y * 5) % 7) as f32 / 9.0), 0.9 + r.f() * 0.15)
            });
            let (fx, fy) = front(0, 0, 8);
            img.rect(fx + 1, fy + 3, 2, 1, rgb(0x2A1004));
            img.rect(fx + 5, fy + 3, 2, 1, rgb(0x2A1004));
            img.hline(fx + 2, fy + 6, 4, rgb(0x7A3008));
            paint_box(&mut img, 0, 16, 2, 8, 2, |_, _, y| shade(rgb(0xF8D040), 1.1 - y as f32 * 0.04));
            img
        }
        "slime/slime" => {
            let mut img = new_img(64, 32);
            let g = rgb(0x6CC45C);
            paint_box(&mut img, 0, 0, 8, 8, 8, |_, _, _| {
                let c = shade(g, 0.9 + r.f() * 0.15);
                [c[0], c[1], c[2], 150]
            });
            fill_box(&mut img, r, (0, 16, 6, 6, 6), shade(g, 0.8), 0.08);
            fill_box(&mut img, r, (32, 0, 2, 2, 2), rgb(0x1A3A16), 0.05);
            fill_box(&mut img, r, (32, 4, 2, 2, 2), rgb(0x1A3A16), 0.05);
            fill_box(&mut img, r, (32, 8, 1, 1, 1), rgb(0x2A5A24), 0.05);
            img
        }
        "slime/magmacube" => {
            let mut img = new_img(64, 32);
            let lava = |r: &mut Rng, x: i32, y: i32| {
                if (x * 7 + y * 3) % 5 == 0 || r.chance(0.08) {
                    rgb(0xF08020)
                } else {
                    shade(rgb(0x3A1410), 0.8 + r.f() * 0.4)
                }
            };
            for i in 0..8 {
                let (u, v) = match i {
                    2 => (24, 10),
                    3 => (24, 19),
                    _ => (0, i),
                };
                paint_box(&mut img, u, v, 8, 1, 8, |_, x, y| lava(r, x, y + i));
            }
            fill_box(&mut img, r, (0, 16, 4, 4, 4), rgb(0xF8B030), 0.1);
            let (fx, fy) = front(0, 0, 8);
            img.put(fx + 2, fy, rgb(0xF8E060));
            img.put(fx + 5, fy, rgb(0xF8E060));
            img
        }
        "witch" => {
            let mut img = new_img(64, 128);
            let skin = rgb(0x9AB07A);
            let robe = rgb(0x3A2A4A);
            fill_box(&mut img, r, (0, 0, 8, 10, 8), skin, 0.05);
            let (fx, fy) = front(0, 0, 8);
            eyes(&mut img, fx, fy, 8, 4, rgb(0xE8E8D8), rgb(0x6A2A8A));
            img.hline(fx + 2, fy + 7, 4, shade(skin, 0.6));
            fill_box(&mut img, r, (24, 0, 2, 4, 2), shade(skin, 0.9), 0.05);
            fill_box(&mut img, r, (0, 0, 1, 1, 1), rgb(0x4A6A2A), 0.0);
            fill_box(&mut img, r, (16, 20, 8, 12, 6), robe, 0.08);
            fill_box(&mut img, r, (0, 38, 8, 18, 6), shade(robe, 0.9), 0.08);
            fill_box(&mut img, r, (44, 22, 4, 8, 4), robe, 0.08);
            fill_box(&mut img, r, (40, 38, 8, 4, 4), skin, 0.05);
            fill_box(&mut img, r, (0, 22, 4, 12, 4), shade(robe, 0.7), 0.08);
            let hat = rgb(0x2A2A30);
            for (u, v, w, h, d) in [(0, 64, 10, 2, 10), (0, 76, 7, 4, 7), (0, 87, 4, 4, 4), (0, 95, 1, 2, 1)] {
                fill_box(&mut img, r, (u, v, w, h, d), hat, 0.1);
            }
            // Bande violette sur le chapeau (motif original).
            for (_, x, y, fw, _) in faces(0, 76, 7, 4, 7) {
                img.hline(x, y + 3, fw, rgb(0x7A3AAA));
            }
            img
        }
        "bat" => {
            let mut img = new_img(64, 64);
            let fur = rgb(0x4A3626);
            fill_box(&mut img, r, (0, 0, 6, 6, 6), fur, 0.1);
            let (fx, fy) = front(0, 0, 6);
            img.put(fx + 1, fy + 2, rgb(0xC8A040));
            img.put(fx + 4, fy + 2, rgb(0xC8A040));
            fill_box(&mut img, r, (24, 0, 3, 4, 1), shade(fur, 0.8), 0.1);
            fill_box(&mut img, r, (0, 16, 6, 12, 6), fur, 0.1);
            fill_box(&mut img, r, (0, 34, 10, 6, 1), shade(fur, 0.9), 0.1);
            let wing = rgb(0x2A2020);
            paint_box(&mut img, 42, 0, 10, 16, 1, |_, x, y| if (x + y / 4) % 4 == 0 { shade(wing, 1.4) } else { wing });
            paint_box(&mut img, 24, 16, 8, 12, 1, |_, x, y| if (x + y / 4) % 4 == 0 { shade(wing, 1.4) } else { wing });
            img
        }
        "squid" => {
            let mut img = new_img(64, 32);
            let c = rgb(0x2A3E5A);
            paint_box(&mut img, 0, 0, 12, 16, 12, |_, x, y| shade(c, 0.85 + ((x * y) % 5) as f32 * 0.05 + r.f() * 0.08));
            let (fx, fy) = front(0, 0, 12);
            img.rect(fx + 2, fy + 10, 2, 2, rgb(0xE8E8E8));
            img.rect(fx + 8, fy + 10, 2, 2, rgb(0xE8E8E8));
            img.put(fx + 3, fy + 11, BLACK);
            img.put(fx + 8, fy + 11, BLACK);
            paint_box(&mut img, 48, 0, 2, 18, 2, |_, _, y| shade(c, 1.1 - y as f32 * 0.02));
            img
        }
        n if n.starts_with("wolf/") => {
            let mut img = new_img(64, 32);
            if n.ends_with("collar") {
                // Collier en niveaux de gris (teinté) : bande autour de la crinière.
                for (_, x, y, fw, fh) in faces(21, 0, 8, 6, 7) {
                    if fh > 0 {
                        img.rect(x, y + fh.min(6) - 2, fw, 2, gray(220));
                    }
                }
                return img;
            }
            let fur = if n.ends_with("tame") { rgb(0xD8D4CC) } else { rgb(0xB0AAA2) };
            fill_box(&mut img, r, (0, 0, 6, 6, 4), fur, 0.06);
            let (fx, fy) = front(0, 0, 4);
            let eye = if n.ends_with("angry") { rgb(0xC01010) } else { rgb(0x1A1A1A) };
            img.put(fx + 1, fy + 2, eye);
            img.put(fx + 4, fy + 2, eye);
            fill_box(&mut img, r, (16, 14, 2, 2, 1), shade(fur, 0.8), 0.05);
            fill_box(&mut img, r, (0, 10, 3, 3, 4), shade(fur, 0.95), 0.05);
            let (nx, ny) = front(0, 10, 4);
            img.put(nx + 1, ny, rgb(0x1A1A1A));
            fill_box(&mut img, r, (18, 14, 6, 9, 6), fur, 0.07);
            fill_box(&mut img, r, (21, 0, 8, 6, 7), shade(fur, 0.9), 0.08);
            fill_box(&mut img, r, (0, 18, 2, 8, 2), fur, 0.06);
            fill_box(&mut img, r, (9, 18, 2, 8, 2), shade(fur, 0.85), 0.06);
            img
        }
        "silverfish" => {
            let mut img = new_img(64, 32);
            let c = rgb(0x8A8E96);
            const B: [(i32, i32, i32, i32, i32); 10] = [
                (0, 0, 3, 2, 2),
                (0, 4, 4, 3, 2),
                (0, 9, 6, 4, 3),
                (0, 16, 3, 3, 3),
                (0, 22, 2, 2, 3),
                (11, 0, 2, 1, 2),
                (13, 4, 1, 1, 2),
                (20, 0, 10, 8, 3),
                (20, 11, 6, 4, 3),
                (20, 18, 6, 5, 2),
            ];
            for (i, b) in B.iter().enumerate() {
                fill_box(&mut img, r, *b, shade(c, if i >= 7 { 0.8 } else { 1.0 }), 0.12);
            }
            img
        }
        "enchanting_table_book" => {
            // Livre de la table d'enchantement (dessin original), UV du `BookModel` : couvertures
            // (0,0) et (16,0) 12x10 recto/verso, dos (12,0) 4x10, blocs de pages (0,10) et (12,10),
            // page volante (24,10) 10x8.
            let mut img = new_img(64, 32);
            let leather = rgb(0x6A2E1E);
            for (u, w) in [(0, 12), (16, 12)] {
                for y in 0..10 {
                    for x in 0..w {
                        let back = x >= w / 2; // face intérieure de la couverture
                        let edge = y == 0 || y == 9 || x == 0 || x == w - 1 || x == w / 2 - 1 || x == w / 2;
                        let c = if back {
                            rgb(0x8A5A3A)
                        } else if edge {
                            rgb(0xC89A3A)
                        } else {
                            shade(leather, 0.9 + ((x * 5 + y * 3) % 4) as f32 * 0.05)
                        };
                        img.put(u + x, y, c);
                    }
                }
                // Motif doré sur la couverture.
                img.put(u + 2, 4, rgb(0xE8C060));
                img.put(u + 3, 5, rgb(0xE8C060));
                img.put(u + 2, 5, rgb(0x9A3A8A));
            }
            for y in 0..10 {
                for x in 12..16 {
                    img.put(x, y, if y == 0 || y == 9 { rgb(0xC89A3A) } else { shade(leather, 0.75) });
                }
            }
            // Pages : tranche crème, faces lignées d'écriture violette pâle.
            for (u, v) in [(0, 10), (12, 10)] {
                for y in 0..9 {
                    for x in 0..12 {
                        img.put(u + x, v + y, if y == 0 { rgb(0xE6DCC0) } else { rgb(0xF2EAD2) });
                    }
                }
                for y in (13..19).step_by(2) {
                    img.hline(u + 2, y, 3, rgb(0xA898B8));
                    img.hline(u + 8, y, 3, rgb(0xA898B8));
                }
            }
            for y in 10..18 {
                for x in 24..34 {
                    let line = (y - 10) % 2 == 1 && (1..4).contains(&((x - 24) % 5)) && y < 17;
                    img.put(x, y, if line { rgb(0xA898B8) } else { rgb(0xF6EFDA) });
                }
            }
            img
        }
        "enderdragon/dragon" => dragon(r, false),
        "enderdragon/dragon_eyes" => dragon(r, true),
        "enderdragon/dragon_exploding" => {
            // Dissolution de la mort : bruit d'alpha (seuil croissant) sur fond clair.
            let mut img = new_img(256, 256);
            for y in 0..256 {
                for x in 0..256 {
                    let a = (r.f() * 255.0) as u8;
                    img.put(x, y, [250, 225, 255, a.max(1)]);
                }
            }
            img
        }
        "enderdragon/dragon_fireball" => {
            // Boule de souffle : disque violet lumineux, cœur clair.
            let mut img = new_img(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    let d = (((x as f32 - 7.5).powi(2) + (y as f32 - 7.5).powi(2)).sqrt()) / 7.5;
                    if d <= 1.0 {
                        let c = mix(rgb(0xF8D0FF), rgb(0x8A1CB0), d);
                        img.put(x, y, shade(c, 0.9 + r.f() * 0.2));
                    }
                }
            }
            img
        }
        "end_crystal/end_crystal" => crystal(r),
        "end_crystal/end_crystal_beam" | "beacon_beam" | "end_gateway_beam" => {
            // Faisceau répété verticalement : stries claires.
            let mut img = new_img(16, 16);
            let base = if name.contains("crystal") { rgb(0xF080F0) } else { gray(235) };
            for x in 0..16 {
                let k = 0.6 + ((x * 7 + 3) % 5) as f32 * 0.1;
                for y in 0..16 {
                    let s = k + ((y + x * 3) % 8) as f32 * 0.03 + r.f() * 0.05;
                    let mut c = shade(base, s);
                    c[3] = if name.contains("crystal") { 255 } else { (150.0 + 100.0 * (s - 0.6)) as u8 };
                    img.put(x, y, c);
                }
            }
            img
        }
        _ => {
            // Entité sans dessin dédié : peau bruitée colorée selon le nom (64x32).
            noise_tex(r, 64, 32, super::blocks::hashed_color(name), 0.8, 1.15, 4)
        }
    }
}

/// Dragon de l'Ender (dessin original, 256×256) aux UV du `DragonModel` 1.16.5 : corps (0,0) 24×24×64,
/// crêtes (220,53), tête (112,30), lèvre (176,44), mâchoire (176,65), narines (112,0), vertèbre
/// (192,104), ailes (112,88) / (112,136) et membranes (0,88)/(56,88), (0,144)/(56,144), pattes
/// (112,104), (226,138), (144,104), (0,0), (196,0), (112,0). `eyes` : yeux seuls (le reste transparent).
fn dragon(r: &mut Rng, eyes: bool) -> RgbaImage {
    let mut img = new_img(256, 256);
    let eye = rgb(0xE040F0);
    if eyes {
        // Yeux sur les flancs avant de la tête (16×16×16 en (112,30)) : droite (bord u+d), gauche (bord u+d+w).
        for (x0, dir) in [(112 + 16 - 5, 0), (112 + 16 + 16, 0)] {
            let _ = dir;
            for y in 30 + 16 + 4..30 + 16 + 6 {
                for x in x0..x0 + 5 {
                    img.put(x, y, if y == 30 + 16 + 4 { shade(eye, 1.3) } else { eye });
                }
            }
        }
        return img;
    }
    let hide = rgb(0x1C1722);
    let scale = |r: &mut Rng, x: i32, y: i32| {
        let ring = (x % 4 == 0) || ((y + (x / 4) * 2) % 4 == 0);
        shade(hide, if ring { 0.75 } else { 1.0 + r.f() * 0.18 })
    };
    // Pattes arrière (0,0) puis corps (0,0) qui le recouvre en partie (UV partagées comme en vanilla).
    paint_box(&mut img, 0, 0, 16, 32, 16, |_, x, y| scale(r, x, y));
    paint_box(&mut img, 0, 0, 24, 24, 64, |f, x, y| match f {
        Face::Bottom => shade(rgb(0x2E2834), 1.0 + ((x + y) % 3) as f32 * 0.05),
        _ => scale(r, x, y),
    });
    // Crêtes dorsales.
    paint_box(&mut img, 220, 53, 2, 6, 12, |_, _, y| shade(rgb(0x5A5266), 1.15 - y as f32 * 0.05));
    paint_box(&mut img, 48, 0, 2, 4, 6, |_, _, y| shade(rgb(0x5A5266), 1.1 - y as f32 * 0.05));
    paint_box(&mut img, 0, 0, 2, 4, 6, |_, _, y| shade(rgb(0x5A5266), 1.1 - y as f32 * 0.05));
    // Tête, lèvre, mâchoire, narines.
    paint_box(&mut img, 112, 30, 16, 16, 16, |f, x, y| match f {
        Face::Top => shade(hide, 1.1 + r.f() * 0.1),
        _ => scale(r, x, y),
    });
    paint_box(
        &mut img,
        176,
        44,
        12,
        5,
        16,
        |f, x, _| if f == Face::Bottom { rgb(0x3A2232) } else { shade(hide, 1.05 + (x % 3) as f32 * 0.04) },
    );
    paint_box(&mut img, 176, 65, 12, 4, 16, |f, x, y| match f {
        Face::Top => rgb(0x3A2232),
        _ => shade(hide, 0.95 + ((x + y) % 3) as f32 * 0.05),
    });
    paint_box(&mut img, 112, 0, 2, 2, 4, |_, _, _| rgb(0x0A080C));
    // Yeux (repris en émissif par la couche `dragon_eyes`).
    for x0 in [112 + 16 - 5, 112 + 16 + 16] {
        img.rect(x0, 30 + 16 + 4, 5, 2, rgb(0x8A2A9A));
    }
    // Vertèbres du cou et de la queue.
    paint_box(&mut img, 192, 104, 10, 10, 10, |_, x, y| scale(r, x + 1, y));
    // Ailes : os puis membranes (dessus / dessous) veinées.
    for (u, v, w, h, d) in [(112, 88, 56, 8, 8), (112, 136, 56, 4, 4)] {
        paint_box(&mut img, u, v, w, h, d, |_, x, _| shade(rgb(0x2A2430), 1.0 + ((x / 7) % 2) as f32 * 0.1));
    }
    for (u, v) in [(0, 88), (56, 88), (0, 144), (56, 144)] {
        for y in 0..56 {
            for x in 0..56 {
                let vein = (x + y / 3) % 14 == 0 || y % 19 == 0;
                let c = if vein { rgb(0x3E3446) } else { shade(rgb(0x241D2C), 0.92 + r.f() * 0.12) };
                img.put(u + x, v + y, c);
            }
        }
    }
    // Pattes avant, griffes.
    paint_box(&mut img, 112, 104, 8, 24, 8, |_, x, y| scale(r, x, y));
    paint_box(&mut img, 226, 138, 6, 24, 6, |_, x, y| scale(r, x, y + 1));
    paint_box(&mut img, 144, 104, 8, 4, 16, |f, x, _| if f == Face::Front && x % 2 == 0 { rgb(0xB8B0C0) } else { shade(hide, 0.9) });
    paint_box(&mut img, 196, 0, 12, 32, 12, |_, x, y| scale(r, x, y));
    paint_box(&mut img, 112, 0, 18, 6, 24, |f, x, _| if f == Face::Front && x % 3 == 0 { rgb(0xB8B0C0) } else { shade(hide, 0.9) });
    // Les narines sont peintes en dernier (le pied arrière partage la zone (112,0)).
    paint_box(&mut img, 112, 0, 2, 2, 4, |_, _, _| rgb(0x0A080C));
    img
}

/// Cristal de l'End (64×32) : verre (0,0) 8×8×8 en cadre clair transparent, cœur (32,0) rose,
/// socle (0,16) 12×4×12 façon bedrock.
fn crystal(r: &mut Rng) -> RgbaImage {
    let mut img = new_img(64, 32);
    paint_box(&mut img, 0, 0, 8, 8, 8, |_, x, y| {
        let edge = x == 0 || y == 0 || x == 7 || y == 7;
        if edge {
            rgb(0xEDE4F8)
        } else if (x + y) % 5 == 0 {
            [230, 210, 250, 120]
        } else {
            CLEAR
        }
    });
    paint_box(&mut img, 32, 0, 8, 8, 8, |_, x, y| {
        let c = if (x == 3 || x == 4) && (y == 3 || y == 4) { rgb(0xFFE0FF) } else { rgb(0xD040C8) };
        shade(c, 0.85 + ((x * 3 + y * 5) % 4) as f32 * 0.07)
    });
    paint_box(&mut img, 0, 16, 12, 4, 12, |_, _, _| gray((60.0 + r.f() * 60.0) as u8));
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailles_vanilla() {
        let sz = |n: &str| {
            let i = generate(n);
            (i.width(), i.height())
        };
        for n in ["steve", "alex", "zombie/zombie", "villager/villager", "chest/normal", "experience_orb"] {
            assert_eq!(sz(n), (64, 64), "{n}");
        }
        for n in [
            "pig/pig",
            "cow/cow",
            "sheep/sheep",
            "sheep/sheep_fur",
            "chicken",
            "skeleton/skeleton",
            "creeper/creeper",
            "spider/spider",
            "enderman/enderman",
        ] {
            assert_eq!(sz(n), (64, 32), "{n}");
        }
    }

    #[test]
    fn tailles_vanilla_mobs_du_nether_et_ajouts() {
        let sz = |n: &str| {
            let i = generate(n);
            (i.width(), i.height())
        };
        for n in ["hoglin/hoglin", "hoglin/zoglin"] {
            assert_eq!(sz(n), (128, 64), "{n}");
        }
        for n in ["strider/strider", "strider/strider_cold", "witch"] {
            assert_eq!(sz(n), (64, 128), "{n}");
        }
        for n in ["piglin/piglin", "piglin/zombified_piglin", "zombie/husk", "zombie/drowned", "zombie/drowned_outer_layer", "bat"] {
            assert_eq!(sz(n), (64, 64), "{n}");
        }
        for n in [
            "ghast/ghast",
            "ghast/ghast_shooting",
            "blaze",
            "slime/slime",
            "slime/magmacube",
            "skeleton/wither_skeleton",
            "skeleton/stray",
            "skeleton/stray_overlay",
            "spider/cave_spider",
            "squid",
            "wolf/wolf",
            "wolf/wolf_tame",
            "wolf/wolf_angry",
            "wolf/wolf_collar",
            "silverfish",
        ] {
            assert_eq!(sz(n), (64, 32), "{n}");
        }
        // Faces avant peintes : tête du piglin (8..18, 8..16), corps du hoglin (27, 27), soies du strider (32, 33).
        assert_eq!(generate("piglin/piglin").get_pixel(12, 10)[3], 255);
        assert_eq!(generate("hoglin/hoglin").get_pixel(30, 30)[3], 255);
        assert_eq!(generate("strider/strider").get_pixel(33, 34)[3], 255);
        // Gelée du slime translucide.
        assert!(generate("slime/slime").get_pixel(10, 10)[3] < 255);
    }

    #[test]
    fn faces_peintes_aux_uv_vanilla() {
        let s = generate("steve");
        // Face avant de la tête (8..16, 8..16), corps (20..28, 20..32), bras gauche (36..40, 52..64).
        for (x, y) in [(8, 8), (15, 15), (20, 20), (27, 31), (36, 52), (20, 52)] {
            assert!(s.get_pixel(x, y)[3] == 255, "steve ({x},{y})");
        }
        // Zone inutilisée du modèle 64x64 (coin haut droit) transparente.
        assert_eq!(s.get_pixel(60, 2)[3], 0);
        let p = generate("pig/pig");
        assert!(p.get_pixel(36, 16)[3] == 255 && p.get_pixel(17, 17)[3] == 255);
    }
}
