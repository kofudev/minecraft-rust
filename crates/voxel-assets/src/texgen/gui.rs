//! Feuilles GUI originales aux dispositions (tailles et positions UV) de 1.16.5.
//!
//! Les coordonnées reprennent celles utilisées par le code vanilla (IngameGui, écrans de
//! conteneurs, CreativeScreen) pour que le client dessine aux UV vanilla ; le style
//! (couleurs, biseaux, motifs) est propre à Ferrocube.
use super::*;

/// Feuilles produites (noms relatifs à `gui/`).
pub const NAMES: &[&str] = &[
    "widgets",
    "icons",
    "bars",
    "options_background",
    "container/inventory",
    "container/crafting_table",
    "container/furnace",
    "container/blast_furnace",
    "container/smoker",
    "container/generic_54",
    "container/dispenser",
    "container/hopper",
    "container/enchanting_table",
    "container/anvil",
    "container/brewing_stand",
    "container/creative_inventory/tabs",
    "container/creative_inventory/tab_items",
    "container/creative_inventory/tab_item_search",
    "container/creative_inventory/tab_inventory",
];

pub fn generate(name: &str) -> Option<RgbaImage> {
    Some(match name {
        "widgets" => widgets(),
        "icons" => icons(),
        "bars" => bars(),
        "options_background" => options_background(),
        "container/inventory" => inventory(),
        "container/crafting_table" => crafting_table(),
        "container/furnace" => furnace(rgb(0xF08A20)),
        "container/blast_furnace" => furnace(rgb(0xF0B040)),
        "container/smoker" => furnace(rgb(0xE06A20)),
        "container/generic_54" => generic_54(),
        "container/dispenser" => dispenser(),
        "container/hopper" => hopper(),
        "container/enchanting_table" => enchanting_table(),
        "container/anvil" => anvil(),
        "container/brewing_stand" => brewing_stand(),
        "container/creative_inventory/tabs" => creative_tabs(),
        "container/creative_inventory/tab_items" => creative_items(false),
        "container/creative_inventory/tab_item_search" => creative_items(true),
        "container/creative_inventory/tab_inventory" => creative_inventory(),
        _ => return None,
    })
}

// ---------------------------------------------------------------- style

/// Barres de boss (`BossOverlayGui` : 182×5, ligne `couleur × 10` = fond, `+5` = remplissage ;
/// graduations 6/10/12/20 à v = 80 + i×10). Dessin original : biseau clair, cœur saturé.
fn bars() -> RgbaImage {
    let mut img = new_img(256, 256);
    // Rose, bleu, rouge, vert, jaune, violet, blanc (ordre `BossInfo.Color`).
    const COLORS: [u32; 7] = [0xEC00B8, 0x00B7EC, 0xEC3500, 0x1DEC00, 0xE9EC00, 0x7B00EC, 0xE0E0E0];
    for (i, col) in COLORS.iter().enumerate() {
        let c = rgb(*col);
        let v = i as i32 * 10;
        for x in 0..182 {
            let edge = x == 0 || x == 181;
            for y in 0..5 {
                let shade_k = match y {
                    0 => 1.25,
                    4 => 0.7,
                    _ => 1.0,
                };
                let bg = if edge || y == 0 || y == 4 { shade(c, 0.22) } else { shade(c, 0.35) };
                img.put(x, v + y, bg);
                img.put(x, v + 5 + y, if edge { shade(c, 0.6) } else { shade(c, shade_k) });
            }
        }
    }
    for (i, n) in [6, 10, 12, 20].iter().enumerate() {
        let v = 80 + i as i32 * 10;
        for k in 1..*n {
            let x = k * 182 / n;
            for y in 1..4 {
                img.put(x, v + y, [0, 0, 0, 140]);
                img.put(x, v + 5 + y, [255, 255, 255, 120]);
            }
        }
    }
    img
}

const BG: C = rgb(0xC4C2BE);
const HI: C = rgb(0xFAFAF7);
const SH: C = rgb(0x5A5856);
const OUT: C = rgb(0x141416);
const SLOT_IN: C = rgb(0x888684);
const SLOT_DARK: C = rgb(0x3A3838);

/// Panneau à coins arrondis. `top`/`bottom` : dessiner le bord haut/bas (les feuilles de
/// coffre sont coupées en deux morceaux raccordés).
fn panel(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, top: bool, bottom: bool) {
    img.rect(x + 1, y, w - 2, h, BG);
    img.rect(x, y + if top { 1 } else { 0 }, w, h - if top { 1 } else { 0 } - if bottom { 1 } else { 0 }, BG);
    // Contour noir (coins coupés).
    let (y0, y1) = (if top { y + 2 } else { y }, if bottom { y + h - 2 } else { y + h });
    img.vline(x, y0, y1 - y0, OUT);
    img.vline(x + w - 1, y0, y1 - y0, OUT);
    if top {
        img.hline(x + 2, y, w - 4, OUT);
        img.put(x + 1, y + 1, OUT);
        img.put(x + w - 2, y + 1, OUT);
        img.hline(x + 2, y + 1, w - 5, HI);
        img.hline(x + 2, y + 2, w - 6, HI);
        img.put(x + w - 3, y + 1, BG);
    }
    if bottom {
        img.hline(x + 2, y + h - 1, w - 4, OUT);
        img.put(x + 1, y + h - 2, OUT);
        img.put(x + w - 2, y + h - 2, OUT);
        img.hline(x + 3, y + h - 2, w - 5, SH);
        img.hline(x + 4, y + h - 3, w - 6, SH);
        img.put(x + 2, y + h - 2, BG);
    }
    // Biseaux gauche (clair) / droit (sombre), 2 px.
    let (a, b) = (if top { y + 1 } else { y }, if bottom { y + h - 3 } else { y + h });
    img.vline(x + 1, a, b - a, HI);
    img.vline(x + 2, a + 1, b - a - 1, HI);
    let (a, b) = (if top { y + 3 } else { y }, if bottom { y + h - 1 } else { y + h });
    img.vline(x + w - 2, a, b - a - if bottom { 1 } else { 0 }, SH);
    img.vline(x + w - 3, a, b - a - if bottom { 2 } else { 0 }, SH);
}

/// Case d'inventaire 18x18 (coin haut-gauche = position de l'item - 1).
fn slot(img: &mut RgbaImage, x: i32, y: i32) {
    sized_slot(img, x, y, 18);
}

fn sized_slot(img: &mut RgbaImage, x: i32, y: i32, s: i32) {
    img.rect(x, y, s, s, SLOT_IN);
    img.hline(x, y, s - 1, SLOT_DARK);
    img.vline(x, y, s - 1, SLOT_DARK);
    img.hline(x + 1, y + s - 1, s - 1, WHITE);
    img.vline(x + s - 1, y + 1, s - 1, WHITE);
    img.put(x + s - 1, y, SLOT_IN);
    img.put(x, y + s - 1, SLOT_IN);
}

fn slot_grid(img: &mut RgbaImage, x: i32, y: i32, cols: i32, rows: i32) {
    for j in 0..rows {
        for i in 0..cols {
            slot(img, x + i * 18, y + j * 18);
        }
    }
}

/// Inventaire du joueur (3 rangées + barre) : items en (8 + 18i, iy + 18j), barre en hy.
fn player_inventory(img: &mut RgbaImage, iy: i32, hy: i32) {
    slot_grid(img, 7, iy - 1, 9, 3);
    slot_grid(img, 7, hy - 1, 9, 1);
}

/// Flèche de progression (vers la droite), largeur 22, hauteur 15.
fn arrow(img: &mut RgbaImage, x: i32, y: i32, c: C) {
    img.rect(x, y + 5, 15, 6, c);
    for k in 0..8 {
        img.vline(x + 15 + k, y + k, 16 - 2 * k - 1, c);
    }
}

fn flame(img: &mut RgbaImage, x: i32, y: i32, c: C, outline_only: bool) {
    // Flamme 14x14 (lignes du bas plus larges).
    let rows = [
        "......##......",
        "......##......",
        ".....###......",
        ".....####.....",
        "....#####.....",
        "....######.#..",
        "...########...",
        "..#########.#.",
        "..###########.",
        ".############.",
        ".#############",
        ".############.",
        "..##########..",
        "...########...",
    ];
    for (j, row) in rows.iter().enumerate() {
        for (i, ch) in row.chars().enumerate() {
            if ch == '#' {
                let col = if outline_only { SH } else { shade(c, 0.75 + 0.35 * (j as f32 / 13.0)) };
                img.put(x + i as i32, y + j as i32, col);
            }
        }
    }
    if !outline_only {
        img.put(x + 6, y + 9, rgb(0xFFF4B0));
        img.put(x + 7, y + 10, rgb(0xFFF4B0));
    }
}

// ---------------------------------------------------------------- widgets

fn widgets() -> RgbaImage {
    let mut img = new_img(256, 256);
    // Barre d'accès rapide 182x22 : 9 cases de 20 px.
    img.frame(0, 0, 182, 22, rgb(0x1C1C1E));
    img.frame(1, 1, 180, 20, rgb(0x5E5E62));
    for i in 0..9 {
        let x = 1 + i * 20;
        img.rect(x + 1, 2, 18, 18, [36, 36, 40, 170]);
        img.frame(x, 1, 20, 20, rgb(0x6E6E74));
        img.hline(x + 1, 2, 18, [90, 90, 96, 200]);
        img.put(x, 1, rgb(0x8A8A90));
    }
    // Sélection 24x24 en (0,22).
    img.frame(0, 22, 24, 24, OUT);
    img.frame(1, 23, 22, 22, rgb(0xF4F4F0));
    img.frame(2, 24, 20, 20, rgb(0xB8B8B4));
    img.put(1, 23, rgb(0xFFFFFF));
    // Main secondaire : case 22x22 à gauche (24,22) et à droite (53,22) de leur zone 29x24.
    for (x, y) in [(24, 23), (60, 23)] {
        img.frame(x, y, 22, 22, rgb(0x1C1C1E));
        img.frame(x + 1, y + 1, 20, 20, rgb(0x6E6E74));
        img.rect(x + 2, y + 2, 18, 18, [36, 36, 40, 170]);
    }
    // Boutons 200x20 : désactivé (0,46), normal (0,66), survol (0,86).
    button(&mut img, 46, rgb(0x2E2E30), rgb(0x3E3E40), rgb(0x222224), OUT, 1);
    button(&mut img, 66, rgb(0x6E6D6A), rgb(0xA8A6A2), rgb(0x45443F), OUT, 2);
    button(&mut img, 86, rgb(0x7A82AE), rgb(0xBAC2EA), rgb(0x4A5078), rgb(0xF0F0F0), 3);
    img
}

fn button(img: &mut RgbaImage, y: i32, body: C, light: C, dark: C, outline: C, seed: u64) {
    let mut r = Rng::new(0xB077 + seed);
    for yy in 0..20 {
        for xx in 0..200 {
            // Grain discret, régulier horizontalement (le client coupe le bouton en deux).
            let n = ((xx * 7 + yy * 13) % 5) as f32 * 0.012 + r.f() * 0.02;
            img.put(xx, y + yy, shade(body, 0.98 + n));
        }
    }
    img.frame(0, y, 200, 20, outline);
    img.bevel(1, y + 1, 198, 18, light, dark, 1);
    img.hline(2, y + 2, 196, mix(light, body, 0.5));
    img.vline(2, y + 2, 16, mix(light, body, 0.5));
    img.hline(2, y + 17, 196, mix(dark, body, 0.5));
    img.vline(197, y + 2, 16, mix(dark, body, 0.5));
}

// ---------------------------------------------------------------- icons

const HEART_OUT: [&str; 9] =
    [".kkk.kkk.", "k...k...k", "k.......k", "k.......k", ".k.....k.", "..k...k..", "...k.k...", "....k....", "........."];
const HEART_IN: [&str; 9] =
    [".........", ".fhf.fff.", ".hfffffd.", ".fffffff.", "..fffffd.", "...fffd..", "....fd...", ".........", "........."];

fn sprite9(img: &mut RgbaImage, x: i32, y: i32, rows: &[&str], pal: &dyn Fn(char, i32) -> Option<C>) {
    for (j, row) in rows.iter().enumerate() {
        for (i, ch) in row.chars().enumerate() {
            if let Some(c) = pal(ch, i as i32) {
                img.put(x + i as i32, y + j as i32, c);
            }
        }
    }
}

fn heart_fill(img: &mut RgbaImage, x: i32, y: i32, c: C, half: bool, hardcore: bool) {
    sprite9(img, x, y, &HEART_IN, &|ch, i| {
        if half && i > 4 {
            return None;
        }
        match ch {
            'f' => Some(c),
            'h' => Some(shade(c, 1.5)),
            'd' => Some(shade(c, 0.65)),
            _ => None,
        }
    });
    if hardcore {
        // Variante « extrême » : deux pointes sombres sur le haut du cœur.
        img.put(x + 2, y + 3, shade(c, 0.45));
        if !half {
            img.put(x + 6, y + 3, shade(c, 0.45));
        }
    }
}

fn icons() -> RgbaImage {
    let mut img = new_img(256, 256);
    // Réticule (0,0,15,15).
    img.hline(3, 7, 9, WHITE);
    img.vline(7, 3, 9, WHITE);
    let red = rgb(0xDC1E28);
    let poison = rgb(0x8C9A28);
    let wither = rgb(0x2E2A2C);
    let gold = rgb(0xE6BE28);
    for (row, hardcore) in [(0, false), (45, true)] {
        // Contenants : normal (16) et clignotant (25).
        for (x, oc) in [(16, OUT), (25, WHITE)] {
            img.rect(x + 1, row + 1, 7, 6, [40, 16, 18, 255]);
            sprite9(&mut img, x, row, &HEART_IN, &|ch, _| (ch != '.').then_some(rgb(0x3A1416)));
            sprite9(&mut img, x, row, &HEART_OUT, &|ch, _| (ch == 'k').then_some(oc));
            for (px, py) in [(1, 1), (7, 1), (1, 4), (7, 4), (2, 5), (6, 5), (3, 6), (5, 6)] {
                // Nettoie le fond hors du cœur.
                if img.at(x + px, row + py) == [40, 16, 18, 255] && HEART_IN[py as usize].as_bytes()[px as usize] == b'.' {
                    img.put(x + px, row + py, CLEAR);
                }
            }
        }
        // Base i5 : 16 normal, 52 poison, 88 wither ; plein +36, demi +45, clignotants +54/+63 ;
        // absorption +144/+153 (IngameGui.renderHearts 1.16.5).
        for (base, c) in [(16, red), (52, poison), (88, wither)] {
            heart_fill(&mut img, base + 36, row, c, false, hardcore);
            heart_fill(&mut img, base + 45, row, c, true, hardcore);
            heart_fill(&mut img, base + 54, row, shade(c, 1.4), false, hardcore);
            heart_fill(&mut img, base + 63, row, shade(c, 1.4), true, hardcore);
            heart_fill(&mut img, base + 144, row, gold, false, hardcore);
            heart_fill(&mut img, base + 153, row, gold, true, hardcore);
        }
    }
    // Santé de monture (rangée 9) : contenant (52,9), plein (88,9), demi (97,9).
    sprite9(&mut img, 52, 9, &HEART_OUT, &|ch, _| (ch == 'k').then_some(OUT));
    heart_fill(&mut img, 88, 9, rgb(0xD8A040), false, false);
    heart_fill(&mut img, 97, 9, rgb(0xD8A040), true, false);
    // Armure : vide (16,9), demi (25,9), pleine (34,9).
    const ARMOR: [&str; 9] =
        [".kk...kk.", "kffkkkffk", "kfffffffk", ".kfffffk.", ".kfffffk.", ".kfffffk.", ".kfffffk.", "..kkkkk..", "........."];
    let steel = rgb(0xD8DCE0);
    for (x, mode) in [(16, 0), (25, 1), (34, 2)] {
        sprite9(&mut img, x, 9, &ARMOR, &|ch, i| match ch {
            'k' => Some(rgb(0x2A2A2E)),
            'f' if mode == 2 || (mode == 1 && i <= 4) => Some(if i < 3 { WHITE } else { steel }),
            'f' => Some(rgb(0x55565A)),
            _ => None,
        });
    }
    // Air : bulle (16,18), bulle éclatée (25,18).
    const BUBBLE: [&str; 9] =
        ["..kkkk...", ".kwbbbk..", "kwbbbbbk.", "kbbbbbbk.", "kbbbbbbk.", "kbbbbbbk.", ".kbbbbk..", "..kkkk...", "........."];
    sprite9(&mut img, 16, 18, &BUBBLE, &|ch, _| match ch {
        'k' => Some(rgb(0x1E4A9A)),
        'w' => Some(WHITE),
        'b' => Some(rgb(0x7AB8F0)),
        _ => None,
    });
    for (dx, dy) in [(0, 0), (6, 0), (0, 6), (6, 6), (3, 0), (0, 3), (6, 3), (3, 6)] {
        img.put(25 + dx + 1, 18 + dy + 1, rgb(0x7AB8F0));
    }
    // Faim : contenant (16,27), contenant « effet faim » (133,27), plein (52,27), demi (61,27),
    // plein faim (88,27), demi faim (97,27).
    const FOOD: [&str; 9] =
        ["....kkk..", "...kfffk.", "..kfffffk", "..kfffffk", ".kkfffffk", "kwkkfffk.", "kwwkkkk..", ".kk......", "........."];
    let meat = rgb(0xB8642A);
    let rotten = rgb(0x6E8A2A);
    for (x, fill, half, cont) in [
        (16, None, false, OUT),
        (133, None, false, rgb(0x3A4A1A)),
        (52, Some(meat), false, OUT),
        (61, Some(meat), true, OUT),
        (88, Some(rotten), false, OUT),
        (97, Some(rotten), true, OUT),
    ] {
        sprite9(&mut img, x, 27, &FOOD, &|ch, i| match (ch, fill) {
            ('k', None) => Some(cont),
            ('f', None) => Some(rgb(0x2A2220)),
            (_, Some(_)) if half && i < 4 => None,
            ('k', Some(c)) => Some(shade(c, 0.5)),
            ('f', Some(c)) => Some(if i > 5 { shade(c, 1.25) } else { c }),
            ('w', Some(_)) => Some(rgb(0xF0ECE0)),
            _ => None,
        });
    }
    // Barres d'expérience (0,64) / (0,69) et de saut (0,84) / (0,89), 182x5.
    for (y, fill) in [(64, None), (69, Some(rgb(0x7EE03A))), (84, None), (89, Some(rgb(0xE8A030)))] {
        match fill {
            None => {
                img.rect(0, y, 182, 5, rgb(0x1E1E1E));
                img.rect(1, y + 1, 180, 3, rgb(0x3A3A3A));
                for k in (1..181).step_by(20) {
                    img.vline(k, y + 1, 3, rgb(0x1E1E1E));
                }
            }
            Some(c) => {
                img.rect(0, y, 182, 5, shade(c, 0.4));
                img.rect(1, y + 1, 180, 3, c);
                img.hline(1, y + 1, 180, shade(c, 1.3));
                for k in (1..181).step_by(20) {
                    img.vline(k, y + 1, 3, shade(c, 0.4));
                }
            }
        }
    }
    img
}

// ---------------------------------------------------------------- conteneurs

fn sheet() -> RgbaImage {
    new_img(256, 256)
}

fn inventory() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 166, true, true);
    // Armure (items en (8, 8+18i)) et zone de prévisualisation noire 51x72 en (26,8).
    slot_grid(&mut img, 7, 7, 1, 4);
    img.rect(25, 7, 53, 74, SLOT_DARK);
    img.rect(26, 8, 51, 72, rgb(0x000000));
    img.hline(26, 80, 52, WHITE);
    img.vline(77, 8, 73, WHITE);
    // Main secondaire (77,62).
    slot(&mut img, 76, 61);
    // Grille 2x2 (98,18) -> case résultat (154,28), flèche entre les deux.
    slot_grid(&mut img, 97, 17, 2, 2);
    arrow(&mut img, 135, 29, SH);
    slot(&mut img, 153, 27);
    player_inventory(&mut img, 84, 142);
    // Fond d'effet de potion (0,166,140,32).
    panel(&mut img, 0, 166, 140, 32, true, true);
    img
}

fn crafting_table() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 166, true, true);
    slot_grid(&mut img, 29, 16, 3, 3);
    arrow(&mut img, 90, 35, SH);
    sized_slot(&mut img, 119, 30, 26);
    player_inventory(&mut img, 84, 142);
    img
}

fn furnace(fire: C) -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 166, true, true);
    slot(&mut img, 55, 16); // entrée (56,17)
    slot(&mut img, 55, 52); // combustible (56,53)
    sized_slot(&mut img, 111, 30, 26); // sortie (116,35)
    flame(&mut img, 56, 36, fire, true); // flamme éteinte
    arrow(&mut img, 79, 35, SH); // flèche vide (79,34)
    player_inventory(&mut img, 84, 142);
    // Sprites animés : flamme (176,0,14,14) et flèche pleine (176,14,24,17).
    flame(&mut img, 176, 0, fire, false);
    arrow(&mut img, 177, 15, WHITE);
    img
}

fn generic_54() -> RgbaImage {
    let mut img = sheet();
    // Haut : en-tête + 6 rangées (176 x 125), sans bord bas.
    panel(&mut img, 0, 0, 176, 125, true, false);
    slot_grid(&mut img, 7, 17, 9, 6);
    // Bas (y >= 126) : inventaire du joueur, 176 x 96, sans bord haut.
    panel(&mut img, 0, 126, 176, 96, false, true);
    slot_grid(&mut img, 7, 126 + 13, 9, 3);
    slot_grid(&mut img, 7, 126 + 71, 9, 1);
    img
}

fn dispenser() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 166, true, true);
    slot_grid(&mut img, 61, 16, 3, 3);
    player_inventory(&mut img, 84, 142);
    img
}

fn hopper() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 133, true, true);
    slot_grid(&mut img, 43, 19, 5, 1);
    player_inventory(&mut img, 51, 109);
    img
}

/// Table d'enchantement (UV vanilla) : fond 176x166 ; boutons d'offre 108x19 en (0,166) normal,
/// (0,185) désactivé, (0,204) survolé ; icônes de niveau 16x16 en (16*n,223) actives et (16*n,239) grisées.
fn enchanting_table() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 166, true, true);
    // Niche du livre (dessin original) : livre ouvert vu de face au-dessus des deux emplacements.
    img.rect(8, 14, 46, 30, rgb(0x2A2530));
    img.frame(8, 14, 46, 30, OUT);
    img.rect(9, 15, 44, 28, rgb(0x34293F));
    // Halo violet diffus derrière le livre.
    for y in 16..42 {
        for x in 10..52 {
            let (dx, dy) = ((x - 31) as f32 / 20.0, (y - 29) as f32 / 12.0);
            let k = (1.0 - (dx * dx + dy * dy)).max(0.0);
            if k > 0.0 {
                img.put(x, y, mix(rgb(0x34293F), rgb(0x6A4A9A), k * 0.7));
            }
        }
    }
    // Couverture (cuir brun, coins dorés) puis pages crème lignées.
    img.rect(13, 19, 37, 21, rgb(0x5A2618));
    img.frame(13, 19, 37, 21, rgb(0x2A1008));
    for (x, y) in [(13, 19), (48, 19), (13, 38), (48, 38)] {
        img.rect(x, y, 2, 2, rgb(0xD8A93A));
    }
    img.rect(15, 20, 16, 18, rgb(0xF2EAD2));
    img.rect(32, 20, 16, 18, rgb(0xF2EAD2));
    img.vline(31, 20, 18, rgb(0x8A6A4A));
    img.vline(15, 20, 18, rgb(0xD8CCA8));
    img.vline(47, 20, 18, rgb(0xD8CCA8));
    for y in (23..36).step_by(3) {
        img.hline(17, y, 12, rgb(0xA898B8));
        img.hline(34, y, if y > 30 { 7 } else { 12 }, rgb(0xA898B8));
    }
    slot(&mut img, 14, 46); // objet (15,47)
    slot(&mut img, 34, 46); // lapis (35,47)
    player_inventory(&mut img, 84, 142);
    // Boutons d'offre.
    for (y, body, edge, light) in [
        (166, rgb(0x8C8A86), rgb(0x3A3838), rgb(0xC4C2BE)),
        (185, rgb(0x6A6866), rgb(0x2A2828), rgb(0x8C8A86)),
        (204, rgb(0x9A94B8), rgb(0x3A3358), rgb(0xD8D2F0)),
    ] {
        img.rect(0, y, 108, 19, body);
        img.frame(0, y, 108, 19, edge);
        img.hline(1, y + 1, 106, light);
        img.vline(1, y + 1, 17, light);
        img.hline(1, y + 17, 106, shade(body, 0.7));
        img.vline(106, y + 1, 17, shade(body, 0.7));
    }
    // Icônes de niveau : 1, 2, 3 pastilles.
    for n in 0..3 {
        for (y, col) in [(223, rgb(0x80FF20)), (239, rgb(0x407F10))] {
            let x = 16 * n;
            img.rect(x + 1, y + 1, 14, 14, shade(col, 0.35));
            img.frame(x + 1, y + 1, 14, 14, col);
            for k in 0..=n {
                let cx = x + 8 - n + 2 * k;
                img.rect(cx, y + 5, 2, 6, col);
            }
        }
    }
    img
}

/// Enclume (UV vanilla) : fond 176x166 ; champ de texte 110x16 en (0,166) actif et (0,182) inactif ;
/// croix « impossible » 28x21 en (176,0).
fn anvil() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 166, true, true);
    slot(&mut img, 26, 46); // gauche (27,47)
    slot(&mut img, 75, 46); // droite (76,47)
    sized_slot(&mut img, 129, 42, 26); // résultat (134,47)
                                       // Champ de nom.
    img.rect(59, 20, 110, 16, rgb(0x141416));
    img.rect(60, 21, 108, 14, rgb(0x3A3838));
    // Flèche / symbole « + » entre les slots.
    img.rect(50, 51, 21, 3, SH);
    img.rect(58, 43, 3, 19, SH);
    arrow(&mut img, 99, 46, SH);
    player_inventory(&mut img, 84, 142);
    for (y, bg) in [(166, rgb(0x141416)), (182, rgb(0x141416))] {
        img.rect(0, y, 110, 16, bg);
        img.rect(1, y + 1, 108, 14, if y == 166 { rgb(0x3A3838) } else { rgb(0x5A5856) });
    }
    // Croix rouge 28x21.
    for k in 0..15 {
        for t in 0..3 {
            img.put(176 + 6 + k + t, 3 + k, rgb(0xB02020));
            img.put(176 + 6 + 14 - k + t, 3 + k, rgb(0xB02020));
        }
    }
    img
}

/// Alambic (UV vanilla) : fond 176x166 ; flèche de progression 9x28 en (176,0), barre de carburant
/// 18x4 en (176,29), bulles 12x29 en (185,29).
fn brewing_stand() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 176, 166, true, true);
    slot(&mut img, 55, 50); // bouteille 1 (56,51)
    slot(&mut img, 78, 57); // bouteille 2 (79,58)
    slot(&mut img, 101, 50); // bouteille 3 (102,51)
    slot(&mut img, 78, 16); // ingrédient (79,17)
    slot(&mut img, 16, 16); // carburant (17,17)
                            // Bâti : tube de bulles, rail du carburant, flèche vide.
    img.rect(60, 44, 18, 4, rgb(0x3A3838));
    img.frame(60, 44, 18, 4, OUT);
    img.rect(63, 14, 12, 29, rgb(0x6A6866));
    img.frame(63, 14, 12, 29, OUT);
    img.rect(97, 16, 9, 28, rgb(0x6A6866));
    img.frame(97, 16, 9, 28, OUT);
    img.vline(60, 31, 2, SH);
    player_inventory(&mut img, 84, 142);
    // Flèche de progression (176,0,9,28) pleine, barre (176,29,18,4), bulles (185,29,12,29).
    img.rect(176, 0, 9, 28, rgb(0xF0F0F0));
    img.rect(176, 29, 18, 4, rgb(0xFFC02A));
    for (i, (x, y, r)) in [(190, 54, 3), (192, 47, 3), (190, 41, 2), (193, 36, 2)].into_iter().enumerate() {
        let _ = i;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    img.put(x + dx, y + dy, rgb(0xE8F4FF));
                }
            }
        }
    }
    img
}

/// Onglets créatifs 28x32 : haut non sélectionné y=0, haut sélectionné y=32, bas non
/// sélectionné y=64, bas sélectionné y=96 (colonne * 28 en x) ; barre de défilement
/// (232,0,12,15) et désactivée (244,0,12,15).
fn creative_tabs() -> RgbaImage {
    let mut img = sheet();
    for col in 0..7 {
        let x = col * 28;
        for (y, selected, top) in [(0, false, true), (32, true, true), (64, false, false), (96, true, false)] {
            let body = if selected { BG } else { shade(BG, 0.82) };
            img.rect(x + 1, y + 1, 26, 30, body);
            if top {
                img.hline(x + 2, y, 24, OUT);
                img.put(x + 1, y + 1, OUT);
                img.put(x + 26, y + 1, OUT);
                img.vline(x, y + 2, if selected { 30 } else { 28 }, OUT);
                img.vline(x + 27, y + 2, if selected { 30 } else { 28 }, OUT);
                img.hline(x + 2, y + 1, 23, HI);
                img.vline(x + 1, y + 2, 29, HI);
                img.vline(x + 26, y + 2, 29, SH);
                if !selected {
                    img.hline(x, y + 30, 28, OUT);
                    img.hline(x, y + 31, 28, CLEAR);
                }
            } else {
                img.hline(x + 2, y + 31, 24, OUT);
                img.put(x + 1, y + 30, OUT);
                img.put(x + 26, y + 30, OUT);
                img.vline(x, y, 30, OUT);
                img.vline(x + 27, y, 30, OUT);
                img.vline(x + 1, y, 30, HI);
                img.vline(x + 26, y, 30, SH);
                img.hline(x + 2, y + 30, 24, SH);
                if !selected {
                    img.hline(x, y + 1, 28, OUT);
                    img.hline(x, y, 28, CLEAR);
                }
            }
        }
    }
    for (x, on) in [(232, true), (244, false)] {
        let c = if on { rgb(0xC6C6C6) } else { rgb(0x8A8A8A) };
        img.rect(x, 0, 12, 15, c);
        img.bevel(x, 0, 12, 15, if on { WHITE } else { rgb(0xA8A8A8) }, if on { rgb(0x555555) } else { rgb(0x5A5A5A) }, 1);
        for k in 0..3 {
            img.hline(x + 3, 5 + 2 * k, 6, shade(c, 0.7));
        }
    }
    img
}

/// Fond des onglets d'items créatifs 195x136 : grille 9x5 (9,18), barre de défilement
/// (175,18,12,112) ; variante recherche avec champ de saisie (80,4,90,12).
fn creative_items(search: bool) -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 195, 136, true, true);
    slot_grid(&mut img, 8, 17, 9, 5);
    img.rect(174, 17, 14, 114, SLOT_DARK);
    img.rect(175, 18, 12, 112, rgb(0x6A6866));
    img.hline(175, 130, 13, WHITE);
    img.vline(187, 18, 113, WHITE);
    slot_grid(&mut img, 8, 111, 9, 1);
    if search {
        img.rect(80, 4, 90, 12, OUT);
        img.frame(80, 4, 90, 12, rgb(0xA0A0A0));
    }
    img
}

/// Onglet « inventaire » créatif : armure (54,6)/(54,33)/(108,6)/(108,33), main secondaire
/// (35,20), joueur entre les colonnes, inventaire (9,54), barre (9,112), corbeille (173,112).
fn creative_inventory() -> RgbaImage {
    let mut img = sheet();
    panel(&mut img, 0, 0, 195, 136, true, true);
    for (x, y) in [(54, 6), (54, 33), (108, 6), (108, 33), (35, 20), (173, 112)] {
        slot(&mut img, x - 1, y - 1);
    }
    img.rect(72, 5, 34, 44, SLOT_DARK);
    img.rect(73, 6, 32, 42, rgb(0x000000));
    slot_grid(&mut img, 8, 53, 9, 3);
    slot_grid(&mut img, 8, 111, 9, 1);
    // Croix de la corbeille.
    img.line(176, 115, 186, 125, rgb(0xA02020));
    img.line(186, 115, 176, 125, rgb(0xA02020));
    img
}

/// Fond d'options : terre 16x16 en tuile (luminosité normale ; le client applique la
/// teinte sombre vanilla 64/255 comme `renderDirtBackground`).
fn options_background() -> RgbaImage {
    let mut r = Rng::from_name("gui/options_background");
    let mut img = super::blocks::dirt(&mut r, rgb(0x7A5A40));
    for _ in 0..4 {
        img.put(r.range(0, 16), r.range(0, 16), rgb(0x9A8A7A));
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailles_des_feuilles() {
        for n in NAMES {
            let img = generate(n).unwrap();
            let expect = if *n == "options_background" { (16, 16) } else { (256, 256) };
            assert_eq!((img.width(), img.height()), expect, "{n}");
        }
    }

    fn opaque(img: &RgbaImage, x: u32, y: u32) -> bool {
        img.get_pixel(x, y)[3] > 0
    }

    #[test]
    fn dispositions_vanilla() {
        let w = generate("widgets").unwrap();
        // Barre (0,0,182,22) opaque sur ses bords, sélection (0,22,24,24), boutons 200x20.
        assert!(opaque(&w, 0, 0) && opaque(&w, 181, 21) && !opaque(&w, 182, 0));
        assert!(opaque(&w, 0, 22) && opaque(&w, 23, 45) && !opaque(&w, 12, 34));
        for y in [46, 66, 86] {
            assert!(opaque(&w, 0, y) && opaque(&w, 199, y + 19) && !opaque(&w, 200, y));
        }
        let i = generate("icons").unwrap();
        assert!(opaque(&i, 7, 7)); // réticule
        for x in [16, 25, 52, 61, 70, 79, 88, 97, 124, 133, 160, 169] {
            assert!((x..x + 9).any(|xx| (0..9).any(|y| opaque(&i, xx, y))), "cœur {x}");
            assert!((x..x + 9).any(|xx| (45..54).any(|y| opaque(&i, xx, y))), "cœur extrême {x}");
        }
        for (x, y) in [(16, 9), (25, 9), (34, 9), (16, 18), (25, 18), (16, 27), (52, 27), (61, 27), (88, 27), (97, 27)] {
            assert!((x..x + 9).any(|xx| (y..y + 9).any(|yy| opaque(&i, xx, yy))), "icône {x},{y}");
        }
        assert!(opaque(&i, 0, 64) && opaque(&i, 181, 73));
        let inv = generate("container/inventory").unwrap();
        assert!(opaque(&inv, 0, 10) && opaque(&inv, 175, 100) && opaque(&inv, 100, 165) && !opaque(&inv, 176, 10));
        assert_eq!(inv.get_pixel(50, 40).0, [0, 0, 0, 255]); // prévisualisation noire
        let c = generate("container/generic_54").unwrap();
        assert!(opaque(&c, 0, 124) && !opaque(&c, 5, 125) && opaque(&c, 5, 126) && opaque(&c, 5, 221) && !opaque(&c, 5, 222));
        let f = generate("container/furnace").unwrap();
        assert!((176..190).any(|x| (0..14).any(|y| opaque(&f, x, y))));
        assert!((176..200).any(|x| (14..31).any(|y| opaque(&f, x, y))));
        let t = generate("container/creative_inventory/tabs").unwrap();
        for y in [0, 32, 64, 96] {
            assert!(opaque(&t, 14, y + 16), "onglet y={y}");
        }
        assert!(opaque(&t, 232, 0) && opaque(&t, 255, 14));
    }
}
