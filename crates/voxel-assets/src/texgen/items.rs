//! Textures d'items originales (sprites 16x16 sur fond transparent).
//!
//! Formes dessinées à la main en petits gabarits ASCII (originaux) ou procéduralement, puis
//! ombrées automatiquement (bord haut-gauche clair, bas-droit sombre, contour foncé) pour
//! le rendu « item généré » extrudé du client.
use super::palette;
use super::*;

/// Génère la texture d'item `name` (sans `item/`). Ne panique jamais.
pub fn generate(name: &str) -> Tex {
    generate_with_family(name).0
}

pub fn generate_with_family(name: &str) -> (Tex, &'static str) {
    let mut r = Rng::from_name(name);
    let (img, fam) = draw(name, &mut r);
    (Tex::still(img), fam)
}

// ---------------------------------------------------------------- gabarits

/// Gabarit ASCII 16x16 : '.' transparent ; chaque autre caractère est résolu par `pal`.
fn tpl(rows: &[&str], pal: &dyn Fn(char) -> Option<C>) -> RgbaImage {
    let mut img = new_img(16, 16);
    for (y, row) in rows.iter().enumerate().take(16) {
        for (x, ch) in row.chars().enumerate().take(16) {
            if let Some(c) = pal(ch) {
                img.put(x as i32, y as i32, c);
            }
        }
    }
    img
}

/// Ombrage automatique d'un sprite : clair en haut-gauche, sombre en bas-droite, contour.
fn shade_sprite(img: &mut RgbaImage) {
    let src = img.clone();
    let solid = |x: i32, y: i32| src.at(x, y)[3] > 0;
    for y in 0..16 {
        for x in 0..16 {
            let c = src.at(x, y);
            if c[3] == 0 {
                continue;
            }
            let edge_tl = !solid(x - 1, y) || !solid(x, y - 1);
            let edge_br = !solid(x + 1, y) || !solid(x, y + 1);
            let out = if edge_br && !edge_tl {
                shade(c, 0.62)
            } else if edge_tl && !edge_br {
                shade(c, 1.22)
            } else if edge_tl && edge_br {
                shade(c, 0.82)
            } else {
                c
            };
            img.put(x, y, out);
        }
    }
}

/// Bruit léger sur les pixels opaques (évite les aplats).
fn texture_sprite(img: &mut RgbaImage, r: &mut Rng, amt: f32) {
    map_px(img, |_, _, c| if c[3] == 0 { c } else { shade(c, 1.0 + (r.f() - 0.5) * amt) });
}

fn finish(mut img: RgbaImage, r: &mut Rng) -> RgbaImage {
    texture_sprite(&mut img, r, 0.1);
    shade_sprite(&mut img);
    img
}

const HANDLE: C = rgb(0x6B4F2A);

const INGOT: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "......lllllll...",
    "....ll#######l..",
    "...l##########..",
    "..l##########d..",
    "..###########d..",
    "..d#########d...",
    "...ddddddddd....",
    "................",
    "................",
    "................",
    "................",
];
const NUGGET: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "......ll........",
    ".....l##l.......",
    ".....###d.ll....",
    "......dd.l##....",
    ".....ll..##d....",
    "....l###.dd.....",
    "....###d........",
    ".....dd.........",
    "................",
    "................",
    "................",
];
const GEM: [&str; 16] = [
    "................",
    "................",
    "................",
    ".....llllll.....",
    "....l######l....",
    "...l##ll####d...",
    "..l##l######dd..",
    "..############..",
    "...d########d...",
    "....d######d....",
    ".....d####d.....",
    "......d##d......",
    ".......dd.......",
    "................",
    "................",
    "................",
];
const BUCKET: [&str; 16] = [
    "................",
    "................",
    "................",
    "....kkkkkkkk....",
    "...k........k...",
    "...#aaaaaaaa#...",
    "...#aaaaaaaa#...",
    "...l########d...",
    "....l######d....",
    "....l######d....",
    "....l######d....",
    ".....l####d.....",
    ".....######.....",
    "................",
    "................",
    "................",
];
const BOTTLE: [&str; 16] = [
    "................",
    "................",
    "......kkkk......",
    ".......ww.......",
    ".......ww.......",
    "......w..w......",
    ".....w....w.....",
    "....waaaaaaw....",
    "...waaaaaaaaw...",
    "...waaaaaaaaw...",
    "...waaaaaaaaw...",
    "...waaaaaaaaw...",
    "....waaaaaaw....",
    ".....wwwwww.....",
    "................",
    "................",
];
const BOWL: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "...aaaaaaaaaa...",
    "..#aaaaaaaaaa#..",
    "..############..",
    "...##########...",
    "....########....",
    ".....######.....",
    "................",
    "................",
    "................",
    "................",
];
const BOOK: [&str; 16] = [
    "................",
    "................",
    "....##########..",
    "...#l########d..",
    "..#l#########d..",
    "..#l########ad..",
    "..#l#######awd..",
    "..#l######awwd..",
    "..#l#####awww...",
    "..#l####awww....",
    "..#l###awww.....",
    "..#l##awww......",
    "..#llawww.......",
    "..#ddddd........",
    "................",
    "................",
];
const DISC: [&str; 16] = [
    "................",
    "................",
    ".....######.....",
    "....#llllll#....",
    "...#l######d#...",
    "..#l###aa###d#..",
    "..#l##aaaa##d#..",
    "..#l##a..a##d#..",
    "..#l##a..a##d#..",
    "..#l##aaaa##d#..",
    "..#l###aa###d#..",
    "...#l######d#...",
    "....#dddddd#....",
    ".....######.....",
    "................",
    "................",
];
const BOAT: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "..h..........h..",
    "..h..........h..",
    ".#h##########h#.",
    ".#llllllllllll#.",
    "..#l########d#..",
    "...#l######d#...",
    "....########....",
    "................",
    "................",
    "................",
    "................",
];
const MINECART: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "..############..",
    "..#llllllllll#..",
    "..#aaaaaaaaaa#..",
    "..#aaaaaaaaaa#..",
    "..#l########d#..",
    "..############..",
    "...kk......kk...",
    "...kk......kk...",
    "................",
    "................",
    "................",
    "................",
];
const SIGN: [&str; 16] = [
    "................",
    "................",
    "..############..",
    "..#llllllllll#..",
    "..#l#kkkkkk#d#..",
    "..#l########d#..",
    "..#l#kkkk###d#..",
    "..#l########d#..",
    "..#dddddddddd#..",
    "..#####hh#####..",
    ".......hh.......",
    ".......hh.......",
    ".......hh.......",
    ".......hh.......",
    "................",
    "................",
];
const DOOR: [&str; 16] = [
    "....########....",
    "....#l####d#....",
    "....#l#..#d#....",
    "....#l#..#d#....",
    "....#l####d#....",
    "....#l####d#....",
    "....#l####d#....",
    "....#l####d#....",
    "....#l###kd#....",
    "....#l####d#....",
    "....#l####d#....",
    "....#l####d#....",
    "....#l####d#....",
    "....#l####d#....",
    "....#ddddddd....",
    "................",
];
const MEAT: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "......####......",
    "....##aaaa##....",
    "...#aa####aa#...",
    "..#a###ww###a#..",
    "..#a##w..w##a#..",
    "..#a###ww###a#..",
    "...#a######a#...",
    "....##aaaa##....",
    "......####......",
    "................",
    "................",
    "................",
];
const FISH: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    ".......####.....",
    ".a...########...",
    ".aa.##########..",
    ".aaa######k###..",
    ".aa.##########..",
    ".a...########...",
    ".......####.....",
    "................",
    "................",
    "................",
    "................",
];
const STICK: [&str; 16] = [
    "................",
    "................",
    "............##..",
    "...........##...",
    "..........##....",
    ".........##.....",
    "........##......",
    ".......##.......",
    "......##........",
    ".....##.........",
    "....##..........",
    "...##...........",
    "..##............",
    "................",
    "................",
    "................",
];
const BOW: [&str; 16] = [
    "................",
    "........####....",
    "......##...aa...",
    ".....#....a.....",
    "....#....a......",
    "...#....a.......",
    "...#...a........",
    "..#...a.........",
    "..#..a..........",
    "..#.a...........",
    "..#a............",
    "..a.............",
    ".a..............",
    "................",
    "................",
    "................",
];
const ARROW: [&str; 16] = [
    "................",
    "..........aaa...",
    "...........aa...",
    "..........a.a...",
    ".........h......",
    "........h.......",
    ".......h........",
    "......h.........",
    ".....h..........",
    "....h...........",
    "...h............",
    ".ww.............",
    ".ww.............",
    "..w.............",
    "................",
    "................",
];
const HORSE_ARMOR: [&str; 16] = [
    "................",
    "................",
    "................",
    "........####....",
    ".......#llll#...",
    "......#l####d#..",
    ".....#l#####d#..",
    "..####l####d#...",
    ".#llll####d#....",
    ".#l#######d.....",
    ".#l######d......",
    "..#l####d.......",
    "...#dddd........",
    "................",
    "................",
    "................",
];
const SPAWN_EGG: [&str; 16] = [
    "................",
    "................",
    "......####......",
    ".....######.....",
    "....########....",
    "....########....",
    "...##########...",
    "...##########...",
    "...##########...",
    "...##########...",
    "...##########...",
    "....########....",
    ".....######.....",
    "................",
    "................",
    "................",
];

fn mk(rows: &[&str], main: C, accent: C, r: &mut Rng) -> RgbaImage {
    let img = tpl(rows, &|ch| match ch {
        '#' => Some(main),
        'l' => Some(shade(main, 1.18)),
        'd' => Some(shade(main, 0.7)),
        'a' => Some(accent),
        'h' => Some(HANDLE),
        'k' => Some(rgb(0x2A2A2E)),
        'w' => Some(rgb(0xE8ECEE)),
        _ => None,
    });
    finish(img, r)
}

// ---------------------------------------------------------------- formes procédurales

fn blob(r: &mut Rng, main: C, radius: f32, highlight: bool) -> RgbaImage {
    let mut img = new_img(16, 16);
    img.disc(8.0, 8.5, radius, main);
    if highlight {
        img.put(6, 5, shade(main, 1.5));
        img.put(5, 6, shade(main, 1.3));
    }
    finish(img, r)
}

fn dust(r: &mut Rng, c: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    for _ in 0..70 {
        let x = r.range(2, 14);
        let base = 13 - (6 - (x - 8).abs()).max(0);
        let y = r.range(base.min(13), 14);
        img.put(x, y, shade(c, 0.75 + r.f() * 0.5));
    }
    for _ in 0..6 {
        img.put(r.range(3, 13), r.range(4, 10), shade(c, 1.2));
    }
    img
}

fn food_round(r: &mut Rng, c: C, stem: bool, leaf: Option<C>) -> RgbaImage {
    let mut img = new_img(16, 16);
    img.disc(8.0, 9.0, 5.6, c);
    img.put(8, 3, BLACK);
    if stem {
        img.vline(8, 1, 3, HANDLE);
    }
    if let Some(l) = leaf {
        img.rect(9, 2, 3, 2, l);
    }
    let mut img = finish(img, r);
    img.put(6, 6, shade(c, 1.6));
    img.put(5, 7, shade(c, 1.35));
    img
}

fn carrot(r: &mut Rng, c: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    for i in 0..10 {
        let w = (10 - i) / 3 + 1;
        img.rect(4 + i - w / 2, 11 - i, w + 1, 2, c);
    }
    img.line(13, 2, 11, 4, rgb(0x3E8C1E));
    img.line(14, 4, 12, 4, rgb(0x4E9C2E));
    img.line(11, 1, 11, 3, rgb(0x4E9C2E));
    finish(img, r)
}

fn shard(r: &mut Rng, c: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    for k in 0..3 {
        let (x, y) = (4 + k * 3, 12 - k * 2);
        img.line(x, y, x + 2, y - 7, c);
        img.line(x + 1, y, x + 3, y - 6, shade(c, 0.8));
    }
    finish(img, r)
}

fn rod(r: &mut Rng, c: C, glow: bool) -> RgbaImage {
    let mut img = tpl(&STICK, &|ch| (ch == '#').then_some(c));
    if glow {
        for (x, y) in [(13, 2), (3, 11)] {
            img.put(x, y, shade(c, 1.5));
        }
    }
    finish(img, r)
}

fn string_item(r: &mut Rng) -> RgbaImage {
    let mut img = new_img(16, 16);
    let c = rgb(0xE8E8E8);
    let mut x = 3.0f32;
    for y in 1..15 {
        x += (y as f32 * 0.9).sin() * 0.9;
        img.put(x as i32 + 3, y, c);
    }
    finish(img, r)
}

fn feather(r: &mut Rng) -> RgbaImage {
    let mut img = new_img(16, 16);
    img.line(3, 13, 12, 2, rgb(0xC8C8C8));
    for k in 0..7 {
        let (x, y) = (5 + k, 11 - k);
        img.line(x, y, x - 2, y - 2, rgb(0xF0F0F0));
        img.line(x + 1, y, x + 2, y + 2, rgb(0xE0E0E0));
    }
    finish(img, r)
}

fn compass(r: &mut Rng, frame: usize, clock: bool) -> RgbaImage {
    let mut img = new_img(16, 16);
    let rim = if clock { rgb(0xE8C040) } else { rgb(0x8A8A90) };
    img.disc(8.0, 8.0, 6.6, rim);
    img.disc(8.0, 8.0, 5.2, if clock { rgb(0x3A5AA8) } else { rgb(0xD8D0C0) });
    let n = if clock { 64.0 } else { 32.0 };
    let a = frame as f32 / n * std::f32::consts::TAU;
    if clock {
        // Moitié jour (claire) / nuit (sombre) qui tourne.
        for y in 3..13 {
            for x in 3..13 {
                let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
                if dx * dx + dy * dy < 27.0 && (dx * a.cos() + dy * a.sin()) < 0.0 {
                    img.put(x, y, rgb(0x6AA8E8));
                }
            }
        }
        img.put(8, 3, rgb(0xF8E060));
    } else {
        let (dx, dy) = (a.sin(), -a.cos());
        for k in 0..5 {
            img.put((7.5 + dx * k as f32) as i32, (7.5 + dy * k as f32) as i32, rgb(0xD02020));
            img.put((7.5 - dx * k as f32) as i32, (7.5 - dy * k as f32) as i32, rgb(0x5A5A60));
        }
    }
    let mut img = finish(img, r);
    img.put(8, 8, rgb(0x2A2A2A));
    img
}

/// Contour sombre : chaque pixel transparent voisin (4-connexe) d'un pixel opaque prend `f(voisin)`.
fn outline(img: &mut RgbaImage, f: impl Fn(C) -> C) {
    let src = img.clone();
    for y in 0..16 {
        for x in 0..16 {
            if src.at(x, y)[3] != 0 {
                continue;
            }
            let n = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].into_iter().map(|(a, b)| src.at(a, b)).find(|p| p[3] > 0);
            if let Some(p) = n {
                img.put(x, y, f(p));
            }
        }
    }
}

/// Outils (dessin original) : le manche suit l'anti-diagonale bas-gauche → haut-droit.
/// Repère tourné : `s = x + y` (travers du manche, 15-16 = axe) et `w = x - y` (le long du manche,
/// croissant vers le haut-droit). Volumes ombrés en 3 tons + contour sombre teinté.
fn tool(r: &mut Rng, kind: &str, mat: &str) -> Option<RgbaImage> {
    let (main, dark) = palette::tool_material(mat)?;
    let (hl, hd) = (HANDLE, shade(HANDLE, 0.68));
    let (ml, mm, md) = (shade(main, 1.28), main, shade(main, 0.74));
    let handle = |s: i32, w: i32, top: i32| (s == 15 || s == 16) && (-14..=top).contains(&w);
    let hcol = |s: i32| if s == 15 { hl } else { hd };
    let mut img = new_img(16, 16);
    for y in 0..16i32 {
        for x in 0..16i32 {
            let (s, w) = (x + y, x - y);
            let c = match kind {
                "sword" => {
                    if (14..=16).contains(&s) && (-3..=12).contains(&w) || (s == 15 && w == 13) {
                        Some(match s {
                            14 => ml,
                            15 => mm,
                            _ => md,
                        })
                    } else if (w == -5 || w == -6) && (12..=19).contains(&s) {
                        Some(if w == -5 { shade(dark, 1.25) } else { dark })
                    } else if (s == 15 || s == 16) && (-11..=-7).contains(&w) {
                        Some(hcol(s))
                    } else if (s == 15 || s == 16) && (-13..=-12).contains(&w) {
                        Some(dark)
                    } else {
                        None
                    }
                }
                "pickaxe" => {
                    let (dx, dy) = (x as f32 + 0.5 - 2.0, y as f32 + 0.5 - 14.0);
                    let d = (dx * dx + dy * dy).sqrt();
                    let cos = (dx - dy) / (std::f32::consts::SQRT_2 * d.max(0.01));
                    if (10.9..=12.9).contains(&d) && cos >= 0.72 {
                        Some(if cos < 0.79 {
                            md
                        } else if d > 11.9 {
                            ml
                        } else {
                            mm
                        })
                    } else if handle(s, w, 7) {
                        Some(hcol(s))
                    } else {
                        None
                    }
                }
                "axe" => {
                    let head = (0..=8).contains(&w) && (9..=14).contains(&s) && !(s < 11 && !(2..=7).contains(&w));
                    if head {
                        Some(if s <= 10 {
                            ml
                        } else if s == 14 {
                            md
                        } else {
                            mm
                        })
                    } else if handle(s, w, 8) {
                        Some(hcol(s))
                    } else {
                        None
                    }
                }
                "shovel" => {
                    let blade = (13..=18).contains(&s)
                        && (4..=11).contains(&w)
                        && !(w >= 10 && (s == 13 || s == 18))
                        && !(w == 11 && (s == 14 || s == 17));
                    if blade {
                        Some(if s <= 14 {
                            ml
                        } else if s >= 17 {
                            md
                        } else {
                            mm
                        })
                    } else if handle(s, w, 4) {
                        Some(hcol(s))
                    } else {
                        None
                    }
                }
                "hoe" => {
                    let head = ((6..=8).contains(&w) && (9..=16).contains(&s)) || ((4..=5).contains(&w) && (9..=10).contains(&s));
                    if head {
                        Some(if w == 8 {
                            ml
                        } else if w <= 6 {
                            md
                        } else {
                            mm
                        })
                    } else if handle(s, w, 7) {
                        Some(hcol(s))
                    } else {
                        None
                    }
                }
                _ => return None,
            };
            if let Some(c) = c {
                img.put(x, y, c);
            }
        }
    }
    texture_sprite(&mut img, r, 0.06);
    outline(&mut img, |c| shade(c, 0.32));
    Some(img)
}

// Armures (dessin original revu) : 'o' contour, 'l' reflet, 'm' teinte, 'd' ombre.
const HELMET: [&str; 16] = [
    "................",
    "................",
    "................",
    "....oooooooo....",
    "...ollllllllo...",
    "..olmmmmmmmmdo..",
    "..olmmmmmmmmdo..",
    "..olmdoooodmdo..",
    "..olmo....omdo..",
    "..olmo....omdo..",
    "..oddo....oddo..",
    "..oooo....oooo..",
    "................",
    "................",
    "................",
    "................",
];
const CHESTPLATE: [&str; 16] = [
    "................",
    "..oooo....oooo..",
    ".ollmmoooommmdo.",
    ".olmmmmmmmmmmdo.",
    ".olmmmmmmmmmmdo.",
    ".oddolmmmmdoddo.",
    ".oooolmmmmdoooo.",
    "....olmmmmdo....",
    "....olmmmmdo....",
    "....olmmmmdo....",
    "....olmmmmdo....",
    "....oddddddo....",
    "....oooooooo....",
    "................",
    "................",
    "................",
];
const LEGGINGS: [&str; 16] = [
    "................",
    "................",
    "...ooooooooooo..",
    "...olmmmmmmmdo..",
    "...olmmdolmmdo..",
    "...olmdo.olmdo..",
    "...olmdo.olmdo..",
    "...olmdo.olmdo..",
    "...olmdo.olmdo..",
    "...olmdo.olmdo..",
    "...olmdo.olmdo..",
    "...oddo..oddo...",
    "...oooo..oooo...",
    "................",
    "................",
    "................",
];
const BOOTS: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "..ooooo..ooooo..",
    "..olmdo..olmdo..",
    "..olmdo..olmdo..",
    "..olmdo..olmdo..",
    ".oolmdo..olmdoo.",
    ".ollmdo..olmmdo.",
    ".oddddo..oddddo.",
    ".oooooo..oooooo.",
    "................",
    "................",
];

fn armor_sprite(rows: &[&str], main: C, r: &mut Rng) -> RgbaImage {
    let mut img = tpl(rows, &|ch| match ch {
        'o' => Some(shade(main, 0.34)),
        'l' => Some(shade(main, 1.3)),
        'm' => Some(main),
        'd' => Some(shade(main, 0.72)),
        _ => None,
    });
    texture_sprite(&mut img, r, 0.06);
    img
}

fn armor(r: &mut Rng, kind: &str, mat: &str) -> Option<RgbaImage> {
    let (main, _) = palette::tool_material(mat)?;
    // Cuir : niveaux de gris (teinte de couleur appliquée par le client, défaut 0xA06540).
    let main = if mat == "leather" { gray(200) } else { main };
    let rows: &[&str] = match kind {
        "helmet" => &HELMET,
        "chestplate" => &CHESTPLATE,
        "leggings" => &LEGGINGS,
        "boots" => &BOOTS,
        _ => return None,
    };
    let mut img = armor_sprite(rows, main, r);
    if mat == "leather" {
        map_px(&mut img, |_, _, c| to_gray(c));
    }
    if mat == "chainmail" {
        // Mailles : un pixel sur deux assombri à l'intérieur (pas sur le contour).
        let src = img.clone();
        map_px(&mut img, |x, y, c| {
            let inner = c[3] > 0 && luma(c) > luma(shade(main, 0.5));
            if inner && (x + y) % 2 == 0 && src.at(x as i32, y as i32 - 1)[3] > 0 {
                shade(c, 0.66)
            } else {
                c
            }
        });
    }
    Some(img)
}

/// Couleurs (coquille, taches) des œufs d'apparition (couleurs du jeu de données vanilla
/// SpawnEggItem pour les créatures principales, sinon dérivées du nom).
fn spawn_egg_colors(mob: &str) -> (C, C) {
    let (a, b) = match mob {
        "pig" => (0xF0A5A2, 0xDB635F),
        "cow" => (0x443626, 0xA1A1A1),
        "sheep" => (0xE7E7E7, 0xFFB5B5),
        "chicken" => (0xA1A1A1, 0xFF0000),
        "zombie" => (0x00AFAF, 0x799C65),
        "skeleton" => (0xC1C1C1, 0x494949),
        "creeper" => (0x0DA70B, 0x000000),
        "spider" => (0x342D27, 0xA80E0E),
        "enderman" => (0x161616, 0x000000),
        "villager" => (0x563C33, 0xBD8B72),
        _ => {
            let c = super::blocks::hashed_color(mob);
            let d = shade(c, 0.6);
            return (c, d);
        }
    };
    (rgb(a), rgb(b))
}

// ---------------------------------------------------------------- répartiteur

fn draw(name: &str, r: &mut Rng) -> (RgbaImage, &'static str) {
    // Outils et armures par matériau.
    if let Some((mat, kind)) = name.rsplit_once('_') {
        if let Some(img) = tool(r, kind, mat) {
            return (img, "tool");
        }
        if let Some(img) = armor(r, kind, mat) {
            return (img, "armor");
        }
    }
    if let Some(base) = name.strip_suffix("_overlay") {
        // Calques non teintés : détails (lacets du cuir, étiquette des potions...).
        let mut img = new_img(16, 16);
        if base.starts_with("leather_") {
            for y in (5..11).step_by(2) {
                img.put(7, y, rgb(0x5A3A1E));
                img.put(8, y, rgb(0x5A3A1E));
            }
        } else if base == "potion" {
            // Liquide en niveaux de gris (teinté par la couleur de l'effet).
            img = tpl(&BOTTLE, &|ch| (ch == 'a').then_some(gray(220)));
        } else if base == "spawn_egg" {
            for (x, y) in [(5, 4), (9, 6), (6, 9), (10, 10), (7, 12)] {
                img.rect(x, y, 2, 2, gray(230));
            }
        } else if base == "firework_star" {
            img.disc(8.0, 8.0, 2.5, gray(230));
        }
        return (img, "overlay");
    }
    if let Some(n) = name.strip_prefix("compass_").and_then(|s| s.parse::<usize>().ok()) {
        return (compass(r, n, false), "dial");
    }
    if let Some(n) = name.strip_prefix("clock_").and_then(|s| s.parse::<usize>().ok()) {
        return (compass(r, n, true), "dial");
    }
    if let Some(d) = name.strip_suffix("_dye").and_then(palette::dye_index) {
        let c = palette::dye(d);
        let mut img = new_img(16, 16);
        img.disc(8.0, 9.0, 4.6, c);
        img.disc(7.0, 7.0, 2.0, shade(c, 1.2));
        return (finish(img, r), "dye");
    }
    if let Some(m) = name.strip_prefix("music_disc_") {
        return (mk(&DISC, rgb(0x2A2A2E), super::blocks::hashed_color(m), r), "disc");
    }
    if let Some(mob) = name.strip_suffix("_spawn_egg") {
        let (a, b) = spawn_egg_colors(mob);
        let mut img = mk(&SPAWN_EGG, a, a, r);
        for (x, y) in [(5, 4), (9, 6), (6, 9), (10, 10), (7, 12)] {
            img.rect(x, y, 2, 2, b);
        }
        return (img, "egg");
    }
    if let Some(n) = name.strip_prefix("bow_pulling_").and_then(|s| s.parse::<i32>().ok()) {
        let mut img = mk(&BOW, palette::WOODS[0].planks, rgb(0xE8E8E8), r);
        let arrow = mk(&ARROW, rgb(0x9A9A9A), rgb(0x8A8A8A), r);
        paste(&mut img, &arrow, -2 + n, 2 - n, true);
        return (img, "bow");
    }
    if let Some(wood) = name.strip_suffix("_boat").and_then(palette::wood) {
        return (mk(&BOAT, wood.planks, wood.planks, r), "boat");
    }
    if let Some(wood) = name.strip_suffix("_sign").and_then(palette::wood) {
        return (mk(&SIGN, wood.planks, wood.planks, r), "sign");
    }
    if let Some(wood) = name.strip_suffix("_door").and_then(palette::wood) {
        return (mk(&DOOR, wood.planks, wood.planks, r), "door");
    }
    if let Some(base) = name.strip_suffix("_horse_armor") {
        let c = palette::tool_material(base).map(|m| m.0).unwrap_or(rgb(0xA0643A));
        let c = if base == "leather" { gray(200) } else { c };
        return (mk(&HORSE_ARMOR, c, c, r), "armor");
    }
    if let Some(slot) = name.strip_prefix("empty_armor_slot_") {
        let rows: &[&str] = match slot {
            "helmet" => &HELMET,
            "chestplate" => &CHESTPLATE,
            "leggings" => &LEGGINGS,
            "boots" => &BOOTS,
            _ => &SPAWN_EGG,
        };
        // Silhouette grise semi-transparente (emplacement vide de l'inventaire).
        let img = tpl(rows, &|ch| (ch != '.').then_some([60, 60, 60, 110]));
        return (img, "slot");
    }
    if let Some(kind) = name.strip_suffix("_banner_pattern") {
        let mut img = mk(&BOOK, rgb(0xE8E0C8), rgb(0xD0C8B0), r);
        img.disc(8.0, 7.0, 2.5, super::blocks::hashed_color(kind));
        return (img, "misc");
    }
    if let Some(kind) = name.strip_suffix("_minecart") {
        let accent = match kind {
            "chest" => rgb(0x9A6A30),
            "furnace" => rgb(0x5A5A5A),
            "tnt" => rgb(0xC82A1E),
            "hopper" => rgb(0x3A3A3E),
            "command_block" => rgb(0xB08A6A),
            _ => rgb(0x2A2A2E),
        };
        return (mk(&MINECART, rgb(0x8A8A90), accent, r), "minecart");
    }
    if let Some(item) = special(name, r) {
        return (item, "special");
    }
    // Repli : matériau deviné depuis le nom, gabarit de « gemme ».
    let c = super::blocks::hashed_color(name);
    if name.contains("bucket") {
        return (mk(&BUCKET, rgb(0xB8B8BC), c, r), "bucket");
    }
    if name.contains("ingot") {
        return (mk(&INGOT, c, c, r), "ingot");
    }
    (mk(&GEM, c, c, r), "generic")
}

fn special(name: &str, r: &mut Rng) -> Option<RgbaImage> {
    let iron = rgb(0xD8D8D8);
    let gold = rgb(0xF4D23C);
    let bucket = |r: &mut Rng, content: Option<C>| {
        let c = content.unwrap_or([0, 0, 0, 0]);
        let mut img = mk(&BUCKET, rgb(0xB8B8BC), c, r);
        if content.is_none() {
            img.rect(4, 5, 8, 2, CLEAR);
            img.hline(4, 6, 8, rgb(0x6A6A70));
        }
        img
    };
    Some(match name {
        "stick" | "debug_stick" => rod(r, HANDLE, false),
        "blaze_rod" => rod(r, rgb(0xF0A020), true),
        "bone" => {
            let mut img = tpl(&STICK, &|ch| (ch == '#').then_some(rgb(0xE8E4D4)));
            for (x, y) in [(12, 1), (14, 3), (1, 12), (3, 14)] {
                img.rect(x, y, 2, 2, rgb(0xE8E4D4));
            }
            finish(img, r)
        }
        "string" => string_item(r),
        "feather" => feather(r),
        "flint" => blob(r, rgb(0x3A3A3E), 4.2, true),
        "flint_and_steel" => {
            let mut img = mk(&NUGGET, rgb(0x3A3A3E), BLACK, r);
            let ring = tpl(&STICK, &|ch| (ch == '#').then_some(rgb(0xA0A0A8)));
            paste(&mut img, &ring, 2, -1, true);
            img
        }
        "leather" | "rabbit_hide" => {
            let c = if name == "leather" { rgb(0x9A5A30) } else { rgb(0xC8A080) };
            let mut img = new_img(16, 16);
            img.rect(3, 3, 10, 10, c);
            for (x, y) in [(3, 3), (12, 3), (3, 12), (12, 12)] {
                img.put(x, y, CLEAR);
            }
            finish(img, r)
        }
        "paper" | "map" => {
            let mut img = new_img(16, 16);
            img.rect(2, 3, 12, 10, rgb(0xF0EADA));
            if name == "map" {
                img.rect(4, 5, 8, 6, rgb(0xC8B890));
            }
            finish(img, r)
        }
        "filled_map" => {
            let mut img = new_img(16, 16);
            img.rect(2, 3, 12, 10, rgb(0xE8DCC0));
            img.rect(4, 5, 4, 3, rgb(0x6A9A4A));
            img.rect(8, 7, 4, 3, rgb(0x4A7AC8));
            finish(img, r)
        }
        "filled_map_markings" => {
            let mut img = new_img(16, 16);
            img.rect(4, 5, 2, 2, gray(220));
            img.rect(9, 9, 2, 2, gray(220));
            img
        }
        "book" => mk(&BOOK, rgb(0x8A3A20), rgb(0xE8E0C8), r),
        "writable_book" => {
            let mut img = mk(&BOOK, rgb(0x8A3A20), rgb(0xE8E0C8), r);
            let quill = feather(r);
            paste(&mut img, &quill, 3, -3, true);
            img
        }
        "written_book" => mk(&BOOK, rgb(0x2A4A8A), rgb(0xE8E0C8), r),
        "enchanted_book" => mk(&BOOK, rgb(0x6A2A8A), rgb(0xE8C860), r),
        "knowledge_book" => mk(&BOOK, rgb(0xC8A030), rgb(0xE8E0C8), r),
        "coal" => blob(r, rgb(0x2A2A2A), 4.6, true),
        "charcoal" => blob(r, rgb(0x3A2A20), 4.6, true),
        "diamond" => mk(&GEM, rgb(0x5CEAD8), rgb(0x5CEAD8), r),
        "emerald" => {
            let mut img = new_img(16, 16);
            img.rect(6, 2, 4, 12, rgb(0x20C860));
            img.rect(4, 4, 8, 8, rgb(0x20C860));
            img.vline(7, 3, 9, rgb(0x80F0A0));
            finish(img, r)
        }
        "lapis_lazuli" => blob(r, rgb(0x2346C0), 4.4, true),
        "quartz" => shard(r, rgb(0xEDE6DC)),
        "prismarine_shard" => shard(r, rgb(0x5A9A90)),
        "prismarine_crystals" => {
            let mut img = new_img(16, 16);
            for (x, y) in [(5, 6), (9, 4), (7, 10), (10, 9)] {
                img.rect(x, y, 3, 3, rgb(0xC8F0E0));
            }
            finish(img, r)
        }
        "iron_ingot" => mk(&INGOT, iron, iron, r),
        "gold_ingot" => mk(&INGOT, gold, gold, r),
        "netherite_ingot" => mk(&INGOT, rgb(0x4A4446), rgb(0x4A4446), r),
        "brick" => mk(&INGOT, rgb(0xA85A44), rgb(0xA85A44), r),
        "nether_brick" => mk(&INGOT, rgb(0x4A2028), rgb(0x4A2028), r),
        "netherite_scrap" => blob(r, rgb(0x5A3A34), 4.6, true),
        "iron_nugget" => mk(&NUGGET, iron, iron, r),
        "gold_nugget" => mk(&NUGGET, gold, gold, r),
        "redstone" => dust(r, rgb(0xC81A10)),
        "glowstone_dust" => dust(r, rgb(0xF0D060)),
        "gunpowder" => dust(r, rgb(0x6A6A6A)),
        "sugar" => dust(r, rgb(0xF4F4F4)),
        "blaze_powder" => dust(r, rgb(0xF08A20)),
        "bone_meal" => dust(r, rgb(0xE8E8F0)),
        "apple" => food_round(r, rgb(0xD02A22), true, Some(rgb(0x4A9A2A))),
        "golden_apple" | "enchanted_golden_apple" => food_round(r, gold, true, Some(rgb(0xE8C030))),
        "bread" => {
            let mut img = new_img(16, 16);
            for i in 0..11 {
                img.rect(2 + i, 10 - i / 2, 3, 4, rgb(0xC88A3A));
            }
            for k in 0..3 {
                img.put(5 + k * 3, 9 - k * 2, rgb(0xE8B060));
            }
            finish(img, r)
        }
        "porkchop" => mk(&MEAT, rgb(0xF0A0A0), rgb(0xE88080), r),
        "cooked_porkchop" => mk(&MEAT, rgb(0xC8885A), rgb(0xA06A40), r),
        "beef" => mk(&MEAT, rgb(0xC83A30), rgb(0xE8A0A0), r),
        "cooked_beef" => mk(&MEAT, rgb(0x7A4A2A), rgb(0x5A3418), r),
        "mutton" => mk(&MEAT, rgb(0xD04A40), rgb(0xF0D0C8), r),
        "cooked_mutton" => mk(&MEAT, rgb(0x8A5A3A), rgb(0xC8A080), r),
        "rabbit" => mk(&MEAT, rgb(0xE8A890), rgb(0xD08A70), r),
        "cooked_rabbit" => mk(&MEAT, rgb(0xB0784A), rgb(0x8A5A34), r),
        "chicken" => mk(&MEAT, rgb(0xF0C8B0), rgb(0xE8B8A0), r),
        "cooked_chicken" => mk(&MEAT, rgb(0xC8904A), rgb(0xA87030), r),
        "rotten_flesh" => mk(&MEAT, rgb(0x8A6A3A), rgb(0x5A7A3A), r),
        "cod" => mk(&FISH, rgb(0xB89A70), rgb(0xA08A60), r),
        "cooked_cod" => mk(&FISH, rgb(0xE0C8A0), rgb(0xC8B090), r),
        "salmon" => mk(&FISH, rgb(0xC85A48), rgb(0x8A3A30), r),
        "cooked_salmon" => mk(&FISH, rgb(0xE8906A), rgb(0xC0704A), r),
        "tropical_fish" => mk(&FISH, rgb(0xF08A20), rgb(0xF0F0F0), r),
        "pufferfish" => blob(r, rgb(0xE8C830), 5.0, true),
        "cookie" => {
            let mut img = blob(r, rgb(0xC8883A), 5.0, false);
            for (x, y) in [(6, 6), (10, 8), (7, 11)] {
                img.put(x, y, rgb(0x4A2A14));
            }
            img
        }
        "melon_slice" | "glistering_melon_slice" => {
            let mut img = new_img(16, 16);
            for y in 0..10 {
                img.hline(3 + y / 2, 4 + y, 10 - y, rgb(0xE84040));
            }
            img.line(3, 4, 12, 4, rgb(0x4A8A2A));
            for (x, y) in [(6, 6), (9, 6), (8, 9)] {
                img.put(x, y, BLACK);
            }
            if name.starts_with("glistering") {
                for (x, y) in [(5, 5), (11, 5), (8, 8)] {
                    img.put(x, y, gold);
                }
            }
            finish(img, r)
        }
        "carrot" => carrot(r, rgb(0xF08A1E)),
        "golden_carrot" => carrot(r, gold),
        "potato" => blob(r, rgb(0xC8A860), 4.6, false),
        "baked_potato" => blob(r, rgb(0xB8803A), 4.6, true),
        "poisonous_potato" => blob(r, rgb(0xA0B050), 4.6, false),
        "beetroot" => food_round(r, rgb(0xA02838), false, Some(rgb(0x4A9A2A))),
        "beetroot_soup" => mk(&BOWL, rgb(0x7A5030), rgb(0xA02838), r),
        "mushroom_stew" => mk(&BOWL, rgb(0x7A5030), rgb(0xC8A080), r),
        "rabbit_stew" => mk(&BOWL, rgb(0x7A5030), rgb(0xB0703A), r),
        "suspicious_stew" => mk(&BOWL, rgb(0x7A5030), rgb(0x8A9A5A), r),
        "bowl" => mk(&BOWL, rgb(0x7A5030), rgb(0x3A2410), r),
        "pumpkin_pie" => {
            let mut img = new_img(16, 16);
            img.rect(2, 7, 12, 5, rgb(0xC8883A));
            img.rect(3, 6, 10, 2, rgb(0xE8A040));
            finish(img, r)
        }
        "cake" => {
            let mut img = new_img(16, 16);
            img.rect(2, 6, 12, 7, rgb(0xC88A4A));
            img.rect(2, 4, 12, 3, rgb(0xF4F0E8));
            for x in [4, 8, 11] {
                img.put(x, 4, rgb(0xD02020));
            }
            finish(img, r)
        }
        "sweet_berries" => {
            let mut img = new_img(16, 16);
            for (x, y) in [(5.0, 9.0), (9.0, 8.0), (7.0, 12.0), (11.0, 11.0)] {
                img.disc(x, y, 2.0, rgb(0xC81E3A));
            }
            img.line(7, 2, 8, 6, rgb(0x3E7A2A));
            finish(img, r)
        }
        "honey_bottle" => mk(&BOTTLE, rgb(0xE8ECEE), rgb(0xF0A020), r),
        "dried_kelp" => {
            let mut img = new_img(16, 16);
            for y in 2..14 {
                img.hline(5 + (y % 3), y, 5, rgb(0x3A5A2A));
            }
            finish(img, r)
        }
        "chorus_fruit" => blob(r, rgb(0x8A5A8A), 4.8, true),
        "popped_chorus_fruit" => blob(r, rgb(0xC8A0C8), 4.8, true),
        "spider_eye" | "fermented_spider_eye" => {
            let c = if name.starts_with("fermented") { rgb(0x8A4A3A) } else { rgb(0xA0202A) };
            let mut img = blob(r, c, 4.6, true);
            img.rect(7, 7, 2, 2, BLACK);
            img
        }
        "bucket" => bucket(r, None),
        "water_bucket" => bucket(r, Some(rgb(0x3A60D8))),
        "lava_bucket" => bucket(r, Some(rgb(0xF07A1A))),
        "milk_bucket" => bucket(r, Some(rgb(0xF4F4F4))),
        "cod_bucket" | "salmon_bucket" | "pufferfish_bucket" | "tropical_fish_bucket" => {
            let mut img = bucket(r, Some(rgb(0x3A60D8)));
            img.rect(6, 5, 4, 2, rgb(0xC8904A));
            img
        }
        "glass_bottle" => mk(&BOTTLE, rgb(0xE8ECEE), [200, 220, 230, 90], r),
        "potion" | "splash_potion" | "lingering_potion" => {
            let mut img = tpl(&BOTTLE, &|ch| match ch {
                'w' | 'k' => Some(rgb(0xD8E4EA)),
                _ => None,
            });
            if name != "potion" {
                img.rect(6, 1, 4, 2, rgb(0x8A8A90));
            }
            img
        }
        "experience_bottle" => mk(&BOTTLE, rgb(0xE8ECEE), rgb(0x9AE040), r),
        "dragon_breath" => mk(&BOTTLE, rgb(0xE8ECEE), rgb(0xE070B0), r),
        "slime_ball" => blob(r, rgb(0x6FC05B), 4.4, true),
        "magma_cream" => blob(r, rgb(0xE07020), 4.4, true),
        "egg" => {
            let mut img = new_img(16, 16);
            for y in 0..10 {
                let w = [2, 4, 5, 6, 6, 7, 7, 7, 6, 4][y as usize];
                img.hline(8 - w / 2, 3 + y, w, rgb(0xE8D8B8));
            }
            finish(img, r)
        }
        "snowball" => blob(r, rgb(0xF4F8FA), 4.6, false),
        "ender_pearl" => blob(r, rgb(0x1E6A5A), 4.6, true),
        "ender_eye" => {
            let mut img = blob(r, rgb(0x2A8A5A), 4.6, true);
            img.rect(6, 7, 4, 3, rgb(0xD0F0A0));
            img.rect(7, 7, 2, 3, rgb(0x0A1A10));
            img
        }
        "ghast_tear" => {
            let mut img = new_img(16, 16);
            img.disc(8.0, 10.0, 3.0, rgb(0xD8F0F8));
            img.line(8, 3, 8, 7, rgb(0xD8F0F8));
            finish(img, r)
        }
        "nether_star" => {
            let mut img = new_img(16, 16);
            for k in 0..4 {
                let a = k as f32 * std::f32::consts::FRAC_PI_2 + 0.3;
                img.line(8, 8, (8.0 + a.cos() * 6.5) as i32, (8.0 + a.sin() * 6.5) as i32, rgb(0xF0F0D8));
            }
            img.disc(8.0, 8.0, 2.5, rgb(0xFFFFF0));
            finish(img, r)
        }
        "fire_charge" => {
            let mut img = blob(r, rgb(0x5A3020), 4.8, false);
            for _ in 0..8 {
                img.put(r.range(4, 12), r.range(4, 12), rgb(0xF08A20));
            }
            img
        }
        "firework_rocket" => {
            let mut img = new_img(16, 16);
            img.rect(6, 4, 4, 9, rgb(0xC83020));
            img.rect(7, 2, 2, 2, rgb(0xE8E0C8));
            img.vline(8, 13, 3, HANDLE);
            finish(img, r)
        }
        "firework_star" => blob(r, rgb(0x6A6A6A), 4.0, true),
        "name_tag" => {
            let mut img = new_img(16, 16);
            img.rect(3, 6, 10, 5, rgb(0xE8E0C8));
            img.put(4, 8, BLACK);
            img.line(1, 3, 3, 7, rgb(0x8A8A8A));
            finish(img, r)
        }
        "lead" => {
            let mut img = new_img(16, 16);
            img.disc(10.0, 6.0, 4.0, rgb(0x9A7A50));
            img.disc(10.0, 6.0, 2.4, CLEAR);
            img.line(7, 9, 2, 14, rgb(0x9A7A50));
            finish(img, r)
        }
        "saddle" => {
            let mut img = new_img(16, 16);
            img.rect(3, 5, 10, 5, rgb(0x8A4A20));
            img.rect(4, 4, 3, 1, rgb(0x8A4A20));
            img.vline(5, 10, 4, rgb(0x5A5A5A));
            img.vline(11, 10, 4, rgb(0x5A5A5A));
            finish(img, r)
        }
        "minecart" => mk(&MINECART, rgb(0x8A8A90), rgb(0x2A2A2E), r),
        "iron_door" => mk(&DOOR, iron, iron, r),
        "arrow" => mk(&ARROW, rgb(0x9A9A9A), rgb(0x8A8A8A), r),
        "spectral_arrow" => mk(&ARROW, rgb(0xE8C040), rgb(0xE8C040), r),
        "tipped_arrow_base" => mk(&ARROW, rgb(0x9A9A9A), CLEAR, r),
        "tipped_arrow_head" => tpl(&ARROW, &|ch| (ch == 'a').then_some(gray(220))),
        "bow" => mk(&BOW, palette::WOODS[0].planks, rgb(0xE8E8E8), r),
        "crossbow_standby" | "crossbow_arrow" | "crossbow_firework" | "crossbow_pulling_0" | "crossbow_pulling_1"
        | "crossbow_pulling_2" => {
            let mut img = mk(&BOW, palette::WOODS[0].planks, rgb(0xE8E8E8), r);
            let stock = tpl(&STICK, &|ch| (ch == '#').then_some(rgb(0x5A4020)));
            paste(&mut img, &stock, 1, 1, true);
            if name.ends_with("arrow") || name.ends_with("firework") {
                img.line(4, 11, 11, 4, if name.ends_with("firework") { rgb(0xC83020) } else { rgb(0x9A9A9A) });
            }
            img
        }
        "trident" => {
            let mut img = rod(r, rgb(0x4A8A7A), false);
            img.line(11, 1, 14, 1, rgb(0x6AB0A0));
            img.line(14, 1, 14, 4, rgb(0x6AB0A0));
            img
        }
        "shears" => {
            let mut img = new_img(16, 16);
            img.line(3, 12, 12, 3, iron);
            img.line(3, 3, 12, 12, iron);
            img.disc(4.0, 12.0, 1.8, rgb(0x6A6A6A));
            finish(img, r)
        }
        "fishing_rod" | "fishing_rod_cast" | "carrot_on_a_stick" | "warped_fungus_on_a_stick" => {
            let mut img = rod(r, HANDLE, false);
            img.line(14, 1, 14, if name == "fishing_rod_cast" { 4 } else { 11 }, rgb(0xE8E8E8));
            match name {
                "carrot_on_a_stick" => img.rect(12, 10, 3, 4, rgb(0xF08A1E)),
                "warped_fungus_on_a_stick" => img.rect(12, 10, 3, 4, rgb(0x16A094)),
                _ => {}
            }
            img
        }
        "clay_ball" => blob(r, rgb(0xA0A6B3), 4.2, true),
        "honeycomb" => blob(r, rgb(0xE8A030), 4.6, true),
        "rabbit_foot" => {
            let mut img = new_img(16, 16);
            img.rect(6, 3, 4, 9, rgb(0xC8A880));
            img.rect(5, 11, 6, 3, rgb(0xE8D8C0));
            finish(img, r)
        }
        "totem_of_undying" => {
            let mut img = new_img(16, 16);
            img.rect(5, 2, 6, 5, rgb(0xE8C040));
            img.rect(4, 7, 8, 7, rgb(0xE8C040));
            img.rect(6, 4, 1, 1, rgb(0x20A060));
            img.rect(9, 4, 1, 1, rgb(0x20A060));
            finish(img, r)
        }
        "shulker_shell" => blob(r, rgb(0x8A5E8A), 5.2, true),
        "phantom_membrane" => {
            let mut img = new_img(16, 16);
            for y in 3..13 {
                img.hline(3 + (y % 3), y, 9, rgb(0xC8C0B0));
            }
            finish(img, r)
        }
        "nautilus_shell" => {
            let mut img = blob(r, rgb(0xE8D8C0), 5.0, false);
            for k in 0..12 {
                let a = k as f32 * 0.7;
                img.put((8.0 + a.cos() * k as f32 * 0.4) as i32, (8.5 + a.sin() * k as f32 * 0.4) as i32, rgb(0xC07050));
            }
            img
        }
        "heart_of_the_sea" => blob(r, rgb(0x2A8AC8), 5.0, true),
        "scute" => blob(r, rgb(0x4FA34A), 4.6, false),
        "turtle_helmet" => armor_sprite(&HELMET, rgb(0x4FA34A), r),
        "elytra" | "broken_elytra" => {
            let mut img = new_img(16, 16);
            for y in 2..14i32 {
                let w = 7 - (y - 7).abs() / 2;
                img.hline(8 - w, y, w, rgb(0x8A8AA8));
                img.hline(9, y, w, rgb(0x7A7A98));
            }
            if name.starts_with("broken") {
                crack_img(&mut img, r);
            }
            finish(img, r)
        }
        "armor_stand" => {
            let mut img = new_img(16, 16);
            img.vline(8, 2, 12, HANDLE);
            img.hline(4, 5, 9, HANDLE);
            img.hline(5, 14, 7, rgb(0x8A8A8A));
            finish(img, r)
        }
        "item_frame" | "painting" => {
            let mut img = new_img(16, 16);
            img.rect(2, 2, 12, 12, rgb(0x8A6A40));
            img.rect(4, 4, 8, 8, if name == "painting" { rgb(0x4A8AC8) } else { rgb(0xC8A878) });
            if name == "painting" {
                img.rect(4, 9, 8, 3, rgb(0x4A9A3A));
            }
            finish(img, r)
        }
        "barrier" => {
            let mut img = new_img(16, 16);
            img.disc(8.0, 8.0, 6.5, rgb(0xD02020));
            img.disc(8.0, 8.0, 4.8, CLEAR);
            img.line(4, 4, 11, 11, rgb(0xD02020));
            img.line(5, 4, 12, 11, rgb(0xD02020));
            img
        }
        "structure_void" => {
            let mut img = new_img(16, 16);
            img.frame(3, 3, 10, 10, rgb(0xE8E8E8));
            img
        }
        "wheat" => {
            let mut img = new_img(16, 16);
            for k in 0..3 {
                img.line(4 + k * 3, 14, 6 + k * 3, 2, rgb(0xC8A43A));
                img.rect(5 + k * 3, 2, 2, 4, rgb(0xE0C050));
            }
            finish(img, r)
        }
        "wheat_seeds" | "pumpkin_seeds" | "melon_seeds" | "beetroot_seeds" | "cocoa_beans" => {
            let c = match name {
                "wheat_seeds" => rgb(0x6AA030),
                "pumpkin_seeds" => rgb(0xE8D8A0),
                "melon_seeds" => rgb(0x2A2A20),
                "beetroot_seeds" => rgb(0xC8B080),
                _ => rgb(0x7A4A20),
            };
            let mut img = new_img(16, 16);
            for (x, y) in [(5, 6), (9, 5), (7, 9), (10, 10), (4, 11)] {
                img.rect(x, y, 2, 2, c);
            }
            finish(img, r)
        }
        "ink_sac" => blob(r, rgb(0x2A2A3A), 4.6, true),
        "sugar_cane" | "bamboo" | "kelp" => {
            let c = match name {
                "kelp" => rgb(0x4A8A2A),
                "bamboo" => rgb(0x5E9A1E),
                _ => rgb(0x8AB860),
            };
            rod(r, c, false)
        }
        "nether_wart" => blob(r, rgb(0x8E1418), 4.0, true),
        "cauldron" | "hopper" => mk(&BUCKET, rgb(0x4A4A4E), rgb(0x1E1E22), r),
        "brewing_stand" => {
            let mut img = new_img(16, 16);
            img.vline(8, 2, 12, rgb(0xC8A040));
            img.rect(3, 9, 3, 4, rgb(0xD0E8F0));
            img.rect(11, 9, 3, 4, rgb(0xD0E8F0));
            img.hline(3, 14, 11, rgb(0x6A6A6A));
            finish(img, r)
        }
        "flower_pot" => {
            let mut img = new_img(16, 16);
            img.rect(5, 8, 6, 6, rgb(0x8A4A30));
            img.hline(4, 8, 8, rgb(0xA05A3A));
            finish(img, r)
        }
        "repeater" | "comparator" => {
            let mut img = new_img(16, 16);
            img.rect(1, 9, 14, 4, rgb(0x9E9E9E));
            img.rect(4, 5, 2, 4, rgb(0xC81A10));
            img.rect(10, 5, 2, 4, rgb(0xC81A10));
            finish(img, r)
        }
        "campfire" | "soul_campfire" => {
            let mut img = new_img(16, 16);
            img.line(2, 13, 13, 9, HANDLE);
            img.line(2, 9, 13, 13, HANDLE);
            img.disc(8.0, 7.0, 3.0, if name.starts_with("soul") { rgb(0x40D8E0) } else { rgb(0xF89A20) });
            finish(img, r)
        }
        "lantern" | "soul_lantern" => {
            let mut img = new_img(16, 16);
            img.rect(5, 5, 6, 8, rgb(0x3C3C44));
            img.rect(6, 7, 4, 4, if name.starts_with("soul") { rgb(0x7CE8F0) } else { rgb(0xFFD070) });
            img.rect(7, 2, 2, 3, rgb(0x3C3C44));
            finish(img, r)
        }
        "chain" => {
            let mut img = new_img(16, 16);
            for y in (1..15).step_by(4) {
                img.frame(6, y, 3, 4, rgb(0x3E4250));
            }
            img
        }
        "bell" => {
            let mut img = new_img(16, 16);
            for y in 0..9 {
                img.hline(6 - y / 3, 4 + y, 4 + 2 * (y / 3), gold);
            }
            img.hline(3, 13, 10, shade(gold, 0.8));
            finish(img, r)
        }
        "beacon" | "conduit" => blob(r, rgb(0x7AF0E0), 5.0, true),
        "skull_banner_pattern" => mk(&BOOK, rgb(0xE8E0C8), rgb(0xD0C8B0), r),
        _ => return None,
    })
}

fn crack_img(img: &mut RgbaImage, r: &mut Rng) {
    for _ in 0..3 {
        let (x, y) = (r.range(3, 13), r.range(3, 13));
        img.put(x, y, CLEAR);
        img.put(x + 1, y + 1, CLEAR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_core::registry;

    #[test]
    fn tous_les_items_du_registry() {
        let reg = registry();
        let mut n = 0;
        let mut generic = Vec::new();
        for it in reg.items.iter().flatten() {
            let (t, fam) = generate_with_family(&it.name);
            assert_eq!((t.img.width(), t.img.height()), (16, 16));
            assert!(t.img.pixels().any(|p| p[3] > 0), "{} vide", it.name);
            if fam == "generic" && reg.item_to_block(it.id).is_none() {
                generic.push(it.name.clone());
            }
            n += 1;
        }
        assert!(n > 900);
        // Items non-blocs sans dessin dédié : repli « gemme » colorée, à garder rare.
        assert!(generic.len() < 40, "{} items en repli : {generic:?}", generic.len());
    }

    #[test]
    fn outils_par_materiau() {
        for m in ["wooden", "stone", "iron", "golden", "diamond", "netherite"] {
            for k in ["pickaxe", "axe", "shovel", "sword", "hoe"] {
                let (t, fam) = generate_with_family(&format!("{m}_{k}"));
                assert_eq!(fam, "tool");
                assert!(t.img.pixels().filter(|p| p[3] > 0).count() > 15);
            }
        }
        assert_ne!(generate("iron_pickaxe").img, generate("diamond_pickaxe").img);
    }
}
