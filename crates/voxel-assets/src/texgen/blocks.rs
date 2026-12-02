//! Textures de blocs originales (16x16, bandes verticales pour les animations).
//!
//! Le nom (sans `block/`) pilote le dessin : table de cas particuliers, puis familles
//! reconnues par préfixe/suffixe (couleurs de teinture, essences, minerais, stades de
//! culture...), puis matériau deviné depuis les mots du nom. Les textures teintées par le
//! biome en vanilla (herbe, feuilles, fougères, lianes, nénuphar, tiges, eau, poudre de
//! redstone) sont produites en niveaux de gris pour que la teinte du client s'applique.
use super::palette::{self, Wood};
use super::*;

/// Génère la texture de bloc `name` (ex. "oak_log_top"). Ne panique jamais.
pub fn generate(name: &str) -> Tex {
    generate_with_family(name).0
}

/// Génère et indique la famille reconnue ("generic" = repli heuristique sans famille).
pub fn generate_with_family(name: &str) -> (Tex, &'static str) {
    let mut r = Rng::from_name(name);
    if let Some(t) = animated(name, &mut r) {
        return (t, "animated");
    }
    if let Some(img) = special(name, &mut r) {
        return (Tex::still(img), "special");
    }
    if let Some((img, fam)) = family(name, &mut r) {
        return (Tex::still(img), fam);
    }
    // Variantes de faces : on retire le suffixe et on dessine la base avec une variation.
    for suf in ["_top", "_bottom", "_side", "_front", "_back", "_end", "_inner", "_inside", "_outside", "_on", "_off", "_open", "_lit"] {
        if let Some(base) = name.strip_suffix(suf) {
            if base.is_empty() {
                continue;
            }
            let (t, fam) = generate_with_family(base);
            if fam != "generic" {
                return (Tex::still(face_variant(t.img, suf, &mut r)), fam);
            }
        }
    }
    (Tex::still(generic(name, &mut r)), "generic")
}

// =====================================================================================
// Primitives de matériaux
// =====================================================================================

pub fn stone(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, base, 0.78, 1.14, 5);
    // Quelques fissures sombres courtes.
    for _ in 0..r.range(2, 4) {
        let (x, y) = (r.range(0, 16), r.range(0, 16));
        let len = r.range(2, 4);
        let horiz = r.chance(0.5);
        for i in 0..len {
            let (px, py) = if horiz { (x + i, y) } else { (x, y + i) };
            img.put(px.rem_euclid(16), py.rem_euclid(16), shade(base, 0.7));
        }
    }
    img
}

fn speckled(r: &mut Rng, base: C, speck: C, density: f32) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, base, 0.84, 1.1, 4);
    let f = fbm(r, 16, 16, &[(1, 1.0), (2, 0.4)]);
    for y in 0..16 {
        for x in 0..16 {
            if f.get(x, y) > 1.0 - density {
                img.put(x, y, mix(speck, img.at(x, y), r.f() * 0.3));
            }
        }
    }
    img
}

fn smooth(r: &mut Rng, base: C, border: bool) -> RgbaImage {
    let f = fbm(r, 16, 16, &[(4, 0.4), (1, 0.3)]);
    let mut img = new_img(16, 16);
    paint_field(&mut img, &f, &ramp(base, 3, 0.95, 1.04));
    if border {
        img.frame(0, 0, 16, 16, shade(base, 0.82));
    }
    img
}

fn polished(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = smooth(r, base, false);
    img.bevel(0, 0, 16, 16, shade(base, 1.12), shade(base, 0.72), 1);
    // Reflet diagonal.
    for i in 0..4 {
        img.put(3 + i, 2 + i / 2, shade(base, 1.08));
    }
    img
}

fn cobble(r: &mut Rng, base: C) -> RgbaImage {
    let v = voronoi(r, 16, 16, 9);
    let bright: Vec<f32> = (0..v.points.len()).map(|_| 0.86 + r.f() * 0.22).collect();
    let pal = ramp(base, 6, 0.55, 1.22);
    let mut img = new_img(16, 16);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let k = (y * 16 + x) as usize;
            let c = v.cell[k];
            let (px, py) = v.points[c];
            let (mut dx, mut dy) = (x as f32 + 0.5 - px, y as f32 + 0.5 - py);
            if dx > 8.0 {
                dx -= 16.0;
            }
            if dx < -8.0 {
                dx += 16.0;
            }
            if dy > 8.0 {
                dy -= 16.0;
            }
            if dy < -8.0 {
                dy += 16.0;
            }
            let mut val = bright[c] - (dx + dy) * 0.035 + (r.f() - 0.5) * 0.12;
            if v.edge[k] < 1.1 {
                val = 0.45;
            } else if v.edge[k] < 2.0 {
                val -= 0.12;
            }
            let i = (((val - 0.45) / 0.85) * pal.len() as f32).clamp(0.0, pal.len() as f32 - 1.0) as usize;
            img.put(x as i32, y as i32, pal[i]);
        }
    }
    img
}

/// Briques : `bw` x `bh`, joints de mortier, décalage d'une demi-brique une rangée sur deux.
fn bricks(r: &mut Rng, brick: C, mortar: C, bw: i32, bh: i32) -> RgbaImage {
    let mut img = new_img(16, 16);
    let f = grain(r, 16, 16);
    let rows = 16 / bh;
    for row in 0..rows {
        let off = if row % 2 == 0 { 0 } else { bw / 2 };
        let y0 = row * bh;
        let mut bx = -off;
        while bx < 16 {
            let tone = 0.88 + r.f() * 0.2;
            for y in y0..y0 + bh {
                for x in bx..bx + bw {
                    let xx = x.rem_euclid(16);
                    let c = if y == y0 + bh - 1 || x == bx + bw - 1 {
                        shade(mortar, 0.9 + f.get(xx, y) * 0.2)
                    } else {
                        let mut t = tone * (0.86 + f.get(xx, y) * 0.26);
                        if y == y0 || x == bx {
                            t *= 1.1;
                        } else if y == y0 + bh - 2 || x == bx + bw - 2 {
                            t *= 0.9;
                        }
                        shade(brick, t)
                    };
                    img.put(xx, y, c);
                }
            }
            bx += bw;
        }
    }
    img
}

/// Grandes briques de pierre (2 rangées de 8 px).
fn stone_bricks(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, base, 0.86, 1.1, 4);
    let dark = shade(base, 0.58);
    let light = shade(base, 1.16);
    for (y0, seam) in [(0, 0), (8, 8)] {
        img.hline(0, y0 + 7, 16, dark);
        img.vline(seam, y0, 7, dark);
        img.hline(0, y0, 16, light);
        img.vline((seam + 1) % 16, y0, 7, light);
        img.hline(0, y0 + 6, 16, shade(base, 0.82));
        img.put(seam, y0, dark);
    }
    img
}

/// Dalles carrées (n x n) avec biseau.
fn tiles(r: &mut Rng, base: C, n: i32) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, base, 0.88, 1.08, 4);
    let s = 16 / n;
    for ty in 0..n {
        for tx in 0..n {
            img.bevel(tx * s, ty * s, s, s, shade(base, 1.14), shade(base, 0.66), 1);
        }
    }
    img
}

fn chiseled(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = polished(r, base);
    let d = shade(base, 0.62);
    let l = shade(base, 1.15);
    img.frame(2, 2, 12, 12, d);
    img.frame(3, 3, 10, 10, l);
    img.frame(5, 5, 6, 6, d);
    img.rect(6, 6, 4, 4, shade(base, 0.85));
    img.rect(7, 7, 2, 2, l);
    img
}

fn crack(img: &mut RgbaImage, r: &mut Rng, c: C, n: usize) {
    for _ in 0..n {
        let (mut x, mut y) = (r.range(0, 16), r.range(0, 16));
        for _ in 0..r.range(4, 9) {
            img.put(x.rem_euclid(16), y.rem_euclid(16), c);
            if r.chance(0.5) {
                x += r.range(-1, 2);
            } else {
                y += r.range(0, 2);
            }
        }
    }
}

fn moss(img: &mut RgbaImage, r: &mut Rng) {
    let f = fbm(r, 16, 16, &[(8, 0.6), (4, 0.4), (1, 0.3)]);
    let pal = [rgb(0x3E5A26), rgb(0x52722E), rgb(0x68883A)];
    for y in 0..16 {
        for x in 0..16 {
            let v = f.get(x, y);
            if v > 0.58 {
                img.put(x, y, pal[(((v - 0.58) / 0.42) * 3.0).min(2.0) as usize]);
            }
        }
    }
}

pub fn planks(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(base, 5, 0.74, 1.12);
    for board in 0..4 {
        let y0 = board * 4;
        let tone = 0.9 + r.f() * 0.15;
        let line = fbm(r, 16, 1, &[(4, 0.6), (2, 0.4), (1, 0.25)]);
        for y in y0..y0 + 4 {
            for x in 0..16 {
                let v = if y == y0 + 3 {
                    0.0
                } else {
                    (line.get(x + (y - y0), 0) * 0.7 + r.f() * 0.25) * tone + if y == y0 { 0.15 } else { 0.0 }
                };
                let i = ((v * 4.0) as usize).clamp(if y == y0 + 3 { 0 } else { 1 }, 4);
                img.put(x, y, pal[i]);
            }
        }
        let seam = (r.range(2, 14) + board * 7) % 16;
        img.vline(seam, y0, 3, pal[0]);
        img.put((seam + 1) % 16, y0, pal[4]);
        // Veine sombre.
        let gx = r.range(0, 12);
        img.hline(gx, y0 + 1 + r.range(0, 2), r.range(2, 5), pal[1]);
    }
    img
}

fn log_side(r: &mut Rng, w: &Wood) -> RgbaImage {
    let mut img = new_img(16, 16);
    if w.name == "birch" {
        img = noise_tex(r, 16, 16, w.bark, 0.92, 1.04, 3);
        for _ in 0..7 {
            let (x, y) = (r.range(0, 16), r.range(0, 16));
            let len = r.range(2, 6);
            img.hline(x, y, len, w.accent);
            img.hline(x + len - 1, y, 1, mix(w.accent, w.bark, 0.5));
            if x + len > 16 {
                img.hline(0, y, x + len - 16, w.accent);
            }
        }
        return img;
    }
    let pal = ramp(w.bark, 5, 0.66, 1.18);
    let cols = fbm(r, 16, 1, &[(2, 0.6), (1, 0.4)]);
    for x in 0..16 {
        let cv = cols.get(x, 0);
        let mut y = r.range(0, 16);
        let mut left = 16;
        while left > 0 {
            let run = r.range(2, 7).min(left);
            let v = (cv * 0.7 + r.f() * 0.35).clamp(0.0, 0.999);
            let i = (v * 5.0) as usize;
            for k in 0..run {
                img.put(x, (y + k).rem_euclid(16), pal[i]);
            }
            y += run;
            left -= run;
        }
    }
    // Sillons sombres.
    for _ in 0..3 {
        let x = r.range(0, 16);
        let y = r.range(0, 16);
        for k in 0..r.range(4, 10) {
            img.put(x, (y + k) % 16, pal[0]);
        }
    }
    if w.nether {
        // Filaments lumineux des tiges du Nether.
        for _ in 0..5 {
            let x = r.range(0, 16);
            let y = r.range(0, 16);
            for k in 0..r.range(2, 6) {
                img.put(x, (y + k) % 16, if k == 0 { shade(w.accent, 1.2) } else { w.accent });
            }
        }
    }
    img
}

fn log_top(r: &mut Rng, bark: C, inner: C, nether_accent: Option<C>) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(inner, 4, 0.78, 1.1);
    for y in 0..16 {
        for x in 0..16 {
            let d = (x as f32 - 7.5).abs().max((y as f32 - 7.5).abs()) + (r.f() - 0.5) * 0.7;
            let ring = d.floor() as i32;
            let c = if d < 1.6 {
                pal[0]
            } else if ring % 2 == 0 {
                pal[2 + (r.f() < 0.3) as usize]
            } else {
                pal[1]
            };
            img.put(x, y, c);
        }
    }
    let bp = ramp(bark, 3, 0.72, 1.08);
    for i in 0..16 {
        for (x, y) in [(i, 0), (i, 15), (0, i), (15, i)] {
            img.put(x, y, bp[r.range(0, 3) as usize]);
        }
    }
    if let Some(a) = nether_accent {
        for _ in 0..4 {
            img.put(r.range(1, 15), r.range(1, 15), a);
        }
    }
    img
}

/// Bois écorcé : côté = veinage longitudinal clair.
fn stripped_side(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(base, 4, 0.8, 1.1);
    let cols = fbm(r, 16, 1, &[(4, 0.5), (1, 0.5)]);
    for x in 0..16 {
        for y in 0..16 {
            let v = (cols.get(x, 0) * 0.75 + r.f() * 0.2).min(0.999);
            img.put(x, y, pal[(v * 4.0) as usize]);
        }
    }
    for _ in 0..3 {
        let x = r.range(0, 16);
        img.vline(x, r.range(0, 8), r.range(4, 9), pal[0]);
    }
    img
}

pub fn leaves(r: &mut Rng, base: C, holes: f32) -> RgbaImage {
    let f = fbm(r, 16, 16, &[(4, 0.5), (2, 0.4), (1, 0.45)]);
    let h = fbm(r, 16, 16, &[(2, 0.5), (1, 0.6)]);
    let pal = ramp(base, 5, 0.62, 1.2);
    let mut img = new_img(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            if h.get(x, y) < holes {
                continue;
            }
            let v = f.get(x, y);
            let mut i = ((v * 5.0) as usize).min(4);
            // Ombre sous les trous : feuillage plus sombre à côté d'un vide.
            if h.get(x, y - 1) < holes {
                i = i.saturating_sub(1);
            }
            img.put(x, y, pal[i]);
        }
    }
    img
}

fn sand(r: &mut Rng, base: C) -> RgbaImage {
    let f = fbm(r, 16, 16, &[(4, 0.25), (1, 0.75)]);
    let mut img = new_img(16, 16);
    paint_field(&mut img, &f, &ramp(base, 4, 0.88, 1.08));
    for _ in 0..5 {
        img.put(r.range(0, 16), r.range(0, 16), shade(base, 0.78));
    }
    img
}

fn gravel(r: &mut Rng) -> RgbaImage {
    let v = voronoi(r, 16, 16, 22);
    let tones: Vec<C> = (0..v.points.len())
        .map(|_| {
            let g = 0.62 + r.f() * 0.55;
            let warm = r.f() * 0.15;
            shade(mix(rgb(0x847F7D), rgb(0x8E7660), warm), g)
        })
        .collect();
    let mut img = new_img(16, 16);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let k = (y * 16 + x) as usize;
            let c = tones[v.cell[k]];
            let c = if v.edge[k] < 0.8 {
                shade(c, 0.7)
            } else if v.dist[k] < 1.0 {
                shade(c, 1.1)
            } else {
                c
            };
            img.put(x as i32, y as i32, c);
        }
    }
    img
}

pub fn dirt(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, base, 0.74, 1.12, 5);
    for _ in 0..6 {
        let (x, y) = (r.range(0, 16), r.range(0, 16));
        img.put(x, y, shade(base, 0.62));
        if r.chance(0.5) {
            img.put(x + 1, y, shade(base, 0.7));
        }
    }
    for _ in 0..4 {
        img.put(r.range(0, 16), r.range(0, 16), shade(base, 1.2));
    }
    img
}

/// Herbe (dessus) : niveaux de gris, teintée par le biome côté client.
fn grass_top(r: &mut Rng) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, gray(158), 0.72, 1.18, 5);
    for _ in 0..14 {
        let (x, y) = (r.range(0, 16), r.range(0, 16));
        img.put(x, y, gray(196));
        img.put(x, y + 1, gray(130));
    }
    img
}

/// Liseré d'herbe sur le côté : profondeur variable par colonne.
fn fringe_depths(r: &mut Rng) -> [i32; 16] {
    let mut d = [0; 16];
    for (x, v) in d.iter_mut().enumerate() {
        *v = 3 + ((x as i32 * 7 + r.range(0, 4)) % 3) + if r.chance(0.25) { 1 } else { 0 };
    }
    d
}

fn grass_side(r: &mut Rng, top: C, overlay_only: bool) -> RgbaImage {
    let mut img = if overlay_only { new_img(16, 16) } else { dirt(&mut r.fork(1), palette::material("dirt").unwrap_or(BLACK)) };
    let depth = fringe_depths(&mut r.fork(2));
    let pal = ramp(top, 4, 0.72, 1.15);
    for x in 0..16 {
        for y in 0..depth[x as usize] {
            let i = if y == depth[x as usize] - 1 { 0 } else { r.range(1, 4) as usize };
            img.put(x, y, pal[i]);
        }
    }
    img
}

fn ore(r: &mut Rng, mut img: RgbaImage, spot: C, blobs: i32) -> RgbaImage {
    let dark = shade(spot, 0.6);
    let light = shade(spot, 1.3);
    let mut placed: Vec<(i32, i32)> = Vec::new();
    for _ in 0..blobs {
        // Centre éloigné des autres taches.
        let mut c = (r.range(1, 14), r.range(1, 14));
        for _ in 0..8 {
            if placed.iter().all(|p| (p.0 - c.0).abs() + (p.1 - c.1).abs() > 4) {
                break;
            }
            c = (r.range(1, 14), r.range(1, 14));
        }
        placed.push(c);
        let mut cells = vec![c];
        let n = r.range(3, 6);
        while cells.len() < n as usize {
            let b = cells[r.range(0, cells.len() as i32) as usize];
            let d = [(1, 0), (0, 1), (-1, 0), (0, -1)][r.range(0, 4) as usize];
            let nb = (b.0 + d.0, b.1 + d.1);
            if !cells.contains(&nb) && (0..16).contains(&nb.0) && (0..16).contains(&nb.1) {
                cells.push(nb);
            }
        }
        for &(x, y) in &cells {
            let c = if !cells.contains(&(x - 1, y)) && !cells.contains(&(x, y - 1)) {
                light
            } else if !cells.contains(&(x + 1, y)) || !cells.contains(&(x, y + 1)) {
                dark
            } else {
                spot
            };
            img.put(x, y, c);
        }
    }
    img
}

fn metal_block(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = smooth(r, base, false);
    img.bevel(0, 0, 16, 16, shade(base, 1.18), shade(base, 0.62), 1);
    img.bevel(1, 1, 14, 14, shade(base, 1.06), shade(base, 0.8), 1);
    for i in 0..10 {
        img.put(3 + i, 12 - i, shade(base, 1.12));
        img.put(4 + i, 12 - i, shade(base, 1.06));
    }
    for (x, y) in [(2, 2), (13, 2), (2, 13), (13, 13)] {
        img.put(x, y, shade(base, 0.7));
    }
    img
}

fn gem_block(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = smooth(r, base, false);
    for ty in 0..4 {
        for tx in 0..4 {
            let (x0, y0) = (tx * 4, ty * 4);
            img.put(x0 + 1, y0, shade(base, 1.3));
            img.put(x0, y0 + 1, shade(base, 1.2));
            img.put(x0 + 1, y0 + 1, shade(base, 1.1));
            img.put(x0 + 3, y0 + 2, shade(base, 0.75));
            img.put(x0 + 2, y0 + 3, shade(base, 0.7));
            img.put(x0 + 3, y0 + 3, shade(base, 0.6));
        }
    }
    img.bevel(0, 0, 16, 16, shade(base, 1.25), shade(base, 0.55), 1);
    img
}

fn wool(r: &mut Rng, c: C) -> RgbaImage {
    let f = fbm(r, 16, 16, &[(4, 0.5), (2, 0.4), (1, 0.2)]);
    let pal = ramp(c, 4, 0.84, 1.08);
    let mut img = new_img(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            let mut i = ((f.get(x, y) * 4.0) as usize).min(3);
            // Maille : alternance en chevrons.
            if (x + (y / 2) * 2) % 4 == 0 && y % 2 == 0 {
                i = i.saturating_sub(1);
            }
            if (x + 2 + (y / 2) * 2) % 4 == 0 && y % 2 == 1 {
                i = (i + 1).min(3);
            }
            img.put(x, y, pal[i]);
        }
    }
    img
}

fn concrete(r: &mut Rng, c: C) -> RgbaImage {
    let f = fbm(r, 16, 16, &[(1, 1.0)]);
    let mut img = new_img(16, 16);
    paint_field(&mut img, &f, &ramp(c, 3, 0.97, 1.03));
    img
}

fn powder(r: &mut Rng, c: C) -> RgbaImage {
    let f = fbm(r, 16, 16, &[(2, 0.4), (1, 1.0)]);
    let mut img = new_img(16, 16);
    paint_field(&mut img, &f, &ramp(c, 5, 0.84, 1.14));
    img
}

fn terracotta(r: &mut Rng, c: C) -> RgbaImage {
    let f = fbm(r, 16, 16, &[(8, 0.3), (4, 0.4), (1, 0.35)]);
    let mut img = new_img(16, 16);
    paint_field(&mut img, &f, &ramp(c, 4, 0.9, 1.07));
    img
}

/// Terre cuite émaillée : motif à symétrie de rotation d'ordre 4 (quadrant pivoté).
fn glazed(r: &mut Rng, c: C) -> RgbaImage {
    let light = shade(c, 1.35);
    let dark = shade(c, 0.55);
    let accent = mix([c[2], c[0], c[1], 255], WHITE, 0.25);
    let mut q = filled(8, 8, c);
    // Traits et arcs aléatoires dans le quadrant.
    for _ in 0..4 {
        let col = [light, dark, accent, light][r.range(0, 4) as usize];
        let (x0, y0, x1, y1) = (r.range(0, 8), r.range(0, 8), r.range(0, 8), r.range(0, 8));
        q.line(x0, y0, x1, y1, col);
    }
    q.disc(r.range(2, 6) as f32, r.range(2, 6) as f32, 1.6, accent);
    q.frame(0, 0, 8, 8, dark);
    q.hline(1, 1, 3, light);
    let mut img = new_img(16, 16);
    for y in 0..8 {
        for x in 0..8 {
            let p = q.at(x, y);
            img.put(x, y, p); // haut-gauche
            img.put(15 - y, x, p); // haut-droit (rotation 90°)
            img.put(15 - x, 15 - y, p); // bas-droit (180°)
            img.put(y, 15 - x, p); // bas-gauche (270°)
        }
    }
    img
}

fn glass(r: &mut Rng, frame: C, fill: C) -> RgbaImage {
    let mut img = filled(16, 16, fill);
    let (l, d) = (shade(frame, 1.08), shade(frame, 0.78));
    img.bevel(0, 0, 16, 16, l, d, 1);
    for (x, y) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
        img.put(x, y, shade(frame, 0.66));
    }
    let hl = [255, 255, 255, (fill[3] as u16 + 120).min(220) as u8];
    let o = r.range(0, 2);
    for i in 0..3 {
        img.blend(3 + i + o, 4 - i + o, hl);
        img.blend(4 + i + o, 6 - i + o, hl);
    }
    img.blend(11, 12, hl);
    img.blend(12, 11, hl);
    img
}

fn machine_side(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, base, 0.82, 1.1, 4);
    img.bevel(0, 0, 16, 16, shade(base, 1.15), shade(base, 0.6), 1);
    img
}

/// Plateau en bois avec cadre (dessus d'établis).
fn wood_top(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = planks(r, base);
    img.frame(0, 0, 16, 16, shade(base, 0.6));
    img.frame(1, 1, 14, 14, shade(base, 1.15));
    img
}

// =====================================================================================
// Plantes (fond transparent)
// =====================================================================================

fn blades(r: &mut Rng, base: C, n: i32, hmin: i32, hmax: i32, from_top: bool) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(base, 4, 0.66, 1.2);
    for _ in 0..n {
        let x0 = r.range(1, 15);
        let h = r.range(hmin, hmax + 1);
        let lean = r.range(-1, 2);
        for k in 0..h {
            let x = x0 + (lean * k) / 6;
            let y = if from_top { k } else { 15 - k };
            let i = if k < 2 {
                0
            } else if k > h - 3 {
                3
            } else {
                r.range(1, 3) as usize
            };
            img.put(x, y, pal[i]);
        }
    }
    img
}

fn fern(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(base, 4, 0.66, 1.2);
    for f in 0..3 {
        let x0 = 3 + f * 5 + r.range(-1, 2);
        let h = r.range(9, 15);
        for k in 0..h {
            let y = 15 - k;
            img.put(x0, y, pal[1]);
            if k > 2 && k % 2 == 0 {
                let w = ((h - k) / 3).max(1);
                img.hline(x0 - w, y, w, pal[2]);
                img.hline(x0 + 1, y - 1, w, pal[3]);
            }
        }
    }
    img
}

fn stem(img: &mut RgbaImage, r: &mut Rng, x: i32, y_top: i32, col: C) {
    let mut cx = x;
    for y in (y_top..16).rev() {
        img.put(cx, y, col);
        if r.chance(0.12) {
            cx += r.range(-1, 2);
            cx = cx.clamp(5, 10);
        }
    }
}

fn leaf_pair(img: &mut RgbaImage, x: i32, y: i32, col: C) {
    img.put(x - 1, y, col);
    img.put(x - 2, y - 1, col);
    img.put(x - 3, y - 1, shade(col, 1.15));
    img.put(x + 1, y + 1, col);
    img.put(x + 2, y, col);
    img.put(x + 3, y, shade(col, 0.85));
}

fn flower(r: &mut Rng, name: &str) -> RgbaImage {
    let (petal, center) = palette::flower(name).unwrap_or((rgb(0xE84060), rgb(0xF0D040)));
    let stem_c = if name == "wither_rose" { rgb(0x2A3320) } else { rgb(0x3C7A2A) };
    let leaf_c = shade(stem_c, 1.25);
    let mut img = new_img(16, 16);
    let (pl, pd) = (shade(petal, 1.18), shade(petal, 0.72));
    match name {
        "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" => {
            stem(&mut img, r, 8, 6, stem_c);
            leaf_pair(&mut img, 8, 12, leaf_c);
            img.rect(6, 3, 5, 4, petal);
            img.put(6, 2, petal);
            img.put(8, 2, pl);
            img.put(10, 2, petal);
            img.vline(6, 3, 4, pd);
            img.hline(7, 6, 3, pd);
            img.put(8, 4, pl);
        }
        "allium" | "lilac" => {
            stem(&mut img, r, 8, 7, stem_c);
            leaf_pair(&mut img, 8, 13, leaf_c);
            for _ in 0..22 {
                let a = r.f() * std::f32::consts::TAU;
                let d = r.f().sqrt() * 3.4;
                let (x, y) = ((8.0 + a.cos() * d) as i32, (4.5 + a.sin() * d) as i32);
                img.put(
                    x,
                    y,
                    if r.chance(0.35) {
                        pl
                    } else if r.chance(0.3) {
                        pd
                    } else {
                        petal
                    },
                );
            }
        }
        "lily_of_the_valley" => {
            img.line(7, 15, 7, 4, stem_c);
            img.line(7, 4, 11, 3, stem_c);
            leaf_pair(&mut img, 7, 12, leaf_c);
            for (x, y) in [(5, 6), (9, 5), (12, 5), (5, 9)] {
                img.rect(x, y, 2, 2, petal);
                img.put(x, y + 2, pd);
                img.put(x + 1, y + 2, pd);
            }
        }
        "blue_orchid" | "cornflower" => {
            stem(&mut img, r, 8, 6, stem_c);
            leaf_pair(&mut img, 8, 11, leaf_c);
            for (dx, dy) in [(-2, -1), (2, -1), (0, -3), (-2, 1), (2, 1), (0, 0)] {
                img.put(8 + dx, 5 + dy, petal);
                img.put(8 + dx, 5 + dy - 1, pl);
            }
            img.put(8, 5, center);
            if name == "cornflower" {
                img.put(5, 3, pd);
                img.put(11, 3, pd);
            }
        }
        _ => {
            // Fleur ronde : pétales autour d'un cœur.
            let big = matches!(name, "poppy" | "rose_bush" | "peony" | "wither_rose");
            stem(&mut img, r, 8, 7, stem_c);
            leaf_pair(&mut img, 8, 12, leaf_c);
            let rad = if big { 3.2 } else { 2.6 };
            img.disc(8.0, 5.0, rad, petal);
            for (x, y) in [(6, 3), (9, 3)] {
                img.put(x, y, pl);
            }
            img.put(10, 6, pd);
            img.put(8, 7, pd);
            img.rect(7, 4, 2, 2, center);
            img.put(7, 4, shade(center, 1.2));
        }
    }
    img
}

fn sapling(r: &mut Rng, w: &Wood) -> RgbaImage {
    let leaf = match w.name {
        "spruce" => rgb(0x2E4F30),
        "birch" => rgb(0x7FA84A),
        "jungle" => rgb(0x3F8A1E),
        "acacia" => rgb(0x6A8C1C),
        "dark_oak" => rgb(0x2F5E16),
        _ => rgb(0x4E8A26),
    };
    let mut img = new_img(16, 16);
    let trunk = shade(w.bark, 0.9);
    img.vline(7, 9, 7, trunk);
    img.vline(8, 11, 5, shade(trunk, 0.8));
    let pal = ramp(leaf, 4, 0.7, 1.25);
    for _ in 0..48 {
        let a = r.f() * std::f32::consts::TAU;
        let d = r.f().sqrt() * 5.0;
        let (x, y) = ((7.5 + a.cos() * d * 1.1) as i32, (6.0 + a.sin() * d * 0.9) as i32);
        if y < 11 {
            let i = if y < 4 {
                3
            } else if y > 8 {
                0
            } else {
                r.range(1, 3) as usize
            };
            img.put(x, y, pal[i]);
        }
    }
    img
}

fn mushroom_plant(r: &mut Rng, cap: C, spot: C, red: bool) -> RgbaImage {
    let mut img = new_img(16, 16);
    let st = rgb(0xD8CFC0);
    img.rect(7, 9, 2, 6, st);
    img.vline(8, 9, 6, shade(st, 0.85));
    if red {
        img.rect(4, 5, 8, 4, cap);
        img.hline(5, 4, 6, cap);
        img.hline(4, 8, 8, shade(cap, 0.7));
        for (x, y) in [(5, 5), (9, 6), (7, 4)] {
            img.put(x, y, spot);
            let _ = r;
        }
    } else {
        img.rect(4, 7, 8, 2, cap);
        img.hline(5, 6, 6, shade(cap, 1.15));
        img.hline(4, 9, 8, shade(cap, 0.7));
    }
    img
}

fn fungus(r: &mut Rng, cap: C, dots: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    let st = rgb(0xC9A070);
    img.vline(7, 8, 8, st);
    img.vline(8, 9, 7, shade(st, 0.8));
    img.rect(4, 4, 8, 4, cap);
    img.hline(5, 3, 6, shade(cap, 1.15));
    img.hline(4, 8, 8, shade(cap, 0.65));
    for _ in 0..4 {
        img.put(r.range(4, 12), r.range(3, 8), dots);
    }
    img
}

fn roots(r: &mut Rng, c: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    for _ in 0..6 {
        let x = r.range(2, 14);
        let h = r.range(6, 13);
        for k in 0..h {
            img.put(x + if k > h / 2 { r.range(-1, 2) } else { 0 }, 15 - k, if k == h - 1 { shade(c, 1.3) } else { c });
        }
    }
    img
}

fn hanging_vines(r: &mut Rng, c: C, up: bool) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(c, 3, 0.7, 1.2);
    for x in [3, 6, 9, 12] {
        let x = x + r.range(-1, 2);
        let len = r.range(10, 17);
        for k in 0..len {
            let y = if up { 15 - k } else { k };
            img.put(x + (k / 5) % 2, y, pal[r.range(0, 3) as usize]);
            if k % 4 == 2 {
                img.put(x - 1, y, pal[2]);
            }
        }
    }
    img
}

/// Culture à un stade donné (`stage` sur `max`).
fn crop(r: &mut Rng, kind: &str, stage: i32, max: i32) -> RgbaImage {
    let t = (stage as f32 + 1.0) / (max as f32 + 1.0);
    let ripe = stage >= max;
    let green = rgb(0x3E8C1E);
    let mut img = new_img(16, 16);
    match kind {
        "wheat" => {
            let c = if ripe { rgb(0xC8A43A) } else { mix(green, rgb(0x9AA030), t * 0.6) };
            let h = 3 + (t * 12.0) as i32;
            for x in [1, 4, 7, 10, 13] {
                let hh = (h + r.range(-1, 2)).clamp(2, 15);
                for k in 0..hh {
                    img.put(x + (k / 7), 15 - k, if k == hh - 1 { shade(c, 1.2) } else { shade(c, 0.85 + 0.15 * (k % 2) as f32) });
                }
                if stage >= max - 2 {
                    for k in 0..3 {
                        img.put(x + 1 + (hh / 7), 15 - hh + 1 + k, shade(c, 1.1 - 0.1 * k as f32));
                    }
                }
            }
        }
        "nether_wart" => {
            let c = rgb(0x8E1418);
            for x in [3, 8, 12] {
                let h = 2 + stage * 3;
                img.vline(x, 16 - h, h, shade(c, 0.8));
                img.disc(x as f32 + 0.5, (15 - h) as f32 + 0.5, 1.0 + stage as f32 * 0.6, c);
                img.put(x, 15 - h, shade(c, 1.4));
            }
        }
        "sweet_berry_bush" => {
            let mut leafy = leaves(r, rgb(0x2F6A2E), 0.35 + 0.15 * (3 - stage) as f32);
            for y in 0..(12 - stage * 3).max(0) {
                for x in 0..16 {
                    leafy.put(x, y, CLEAR);
                }
            }
            if stage >= 2 {
                for _ in 0..(stage * 3) {
                    let (x, y) = (r.range(1, 15), r.range(16 - stage * 4, 15));
                    leafy.put(x, y, rgb(0xC81E3A));
                    leafy.put(x, y - 1, rgb(0xF05070));
                }
            }
            img = leafy;
        }
        "cocoa" => {
            let c = mix(rgb(0x7FA040), rgb(0xA05A20), t);
            img = noise_tex(r, 16, 16, c, 0.8, 1.15, 4);
            for y in (0..16).step_by(3) {
                img.hline(0, y, 16, shade(c, 0.75));
            }
        }
        _ => {
            // Légumes : feuillage + racine visible à maturité.
            let root = match kind {
                "carrots" => rgb(0xE8861C),
                "potatoes" => rgb(0xC8A060),
                "beetroots" => rgb(0xA02838),
                _ => rgb(0x80A040),
            };
            let h = 3 + (t * 9.0) as i32;
            for x in [2, 6, 10, 13] {
                let hh = (h + r.range(-1, 2)).max(2);
                for k in 0..hh {
                    let y = 15 - k;
                    img.put(x, y, shade(green, 0.8 + 0.1 * (k % 3) as f32));
                    if k > 1 && k % 2 == 0 {
                        img.put(x - 1, y, shade(green, 1.15));
                        img.put(x + 1, y - 1, shade(green, 1.0));
                    }
                }
                if ripe {
                    img.rect(x - 1, 13, 2, 3, root);
                    img.put(x - 1, 13, shade(root, 1.2));
                }
            }
        }
    }
    img
}

// =====================================================================================
// Formes particulières
// =====================================================================================

fn door(r: &mut Rng, base: C, top: bool, windows: bool, metal: bool) -> RgbaImage {
    let mut img = if metal { smooth(r, base, false) } else { planks(r, base) };
    if !metal {
        // Lames verticales.
        let pal = ramp(base, 4, 0.75, 1.1);
        for x in 0..16 {
            for y in 0..16 {
                let v = (r.f() * 0.4 + if x % 5 == 0 { 0.0 } else { 0.55 }).min(0.99);
                img.put(x, y, pal[(v * 4.0) as usize]);
            }
        }
    }
    let frame = shade(base, if metal { 0.6 } else { 0.62 });
    img.frame(0, 0, 16, 16, frame);
    img.vline(1, 0, 16, shade(base, 1.12));
    if top {
        img.hline(0, 0, 16, frame);
        if windows {
            for (x, y) in [(3, 3), (9, 3), (3, 9), (9, 9)] {
                img.rect(x, y, 4, 4, CLEAR);
                img.hline(x, y + 4, 4, shade(base, 1.1));
            }
        } else {
            img.frame(3, 3, 10, 10, shade(base, 0.75));
        }
    } else {
        img.hline(0, 15, 16, frame);
        img.frame(3, 2, 10, 11, shade(base, 0.75));
        img.frame(4, 3, 8, 9, shade(base, 1.1));
        // Poignée.
        img.rect(12, 1, 2, 2, if metal { shade(base, 0.5) } else { rgb(0x3A3A3A) });
    }
    if metal {
        for y in [4, 11] {
            img.put(2, y, shade(base, 0.5));
            img.put(13, y, shade(base, 0.5));
        }
    }
    img
}

fn trapdoor(r: &mut Rng, base: C, holes: bool, metal: bool) -> RgbaImage {
    let mut img = if metal { smooth(r, base, false) } else { planks(r, base) };
    img.frame(0, 0, 16, 16, shade(base, 0.6));
    img.frame(1, 1, 14, 14, shade(base, 1.12));
    if holes {
        for (x, y) in [(3, 3), (9, 3), (3, 9), (9, 9)] {
            img.rect(x, y, 4, 4, CLEAR);
        }
    } else {
        img.hline(2, 7, 12, shade(base, 0.7));
        img.vline(7, 2, 12, shade(base, 0.7));
    }
    img
}

fn ladder(r: &mut Rng, base: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(base, 3, 0.7, 1.1);
    for y in 0..16 {
        for x in [1, 2, 13, 14] {
            img.put(x, y, pal[if x == 1 || x == 13 { 2 } else { 1 }]);
        }
    }
    for y in [1, 5, 9, 13] {
        for x in 3..13 {
            img.put(x, y, pal[2]);
            img.put(x, y + 1, pal[if r.chance(0.2) { 1 } else { 0 }]);
        }
    }
    img
}

fn rail(r: &mut Rng, kind: &str, on: bool) -> RgbaImage {
    let mut img = new_img(16, 16);
    let tie = rgb(0x6B5030);
    let iron = rgb(0xA8A8A8);
    let gold = rgb(0xE6C040);
    let red = if on { rgb(0xF02010) } else { rgb(0x6A1410) };
    let corner = kind == "rail_corner";
    for y in [1, 5, 9, 13] {
        img.rect(2, y, 12, 2, tie);
        img.hline(2, y, 12, shade(tie, 1.15));
        img.put(r.range(3, 13), y + 1, shade(tie, 0.75));
    }
    let rc = if kind.starts_with("powered") { gold } else { iron };
    if corner {
        // Courbe : rails de (4,15) vers (15,4) et de (11,15) vers (15,11).
        for i in 0..12 {
            let a = i as f32 / 11.0 * std::f32::consts::FRAC_PI_2;
            let (c, s) = (a.cos(), a.sin());
            img.put((15.0 - 11.5 * c) as i32, (15.0 - 11.5 * s) as i32, rc);
            img.put((15.0 - 4.5 * c) as i32, (15.0 - 4.5 * s) as i32, rc);
        }
        return img;
    }
    for x in [3, 12] {
        img.vline(x, 0, 16, rc);
        img.vline(x + 1, 0, 16, shade(rc, 0.7));
    }
    if kind.starts_with("powered") || kind.starts_with("activator") {
        img.vline(7, 0, 16, red);
        img.vline(8, 0, 16, shade(red, 0.8));
    }
    if kind.starts_with("detector") {
        img.rect(6, 5, 4, 6, if on { rgb(0xC03020) } else { rgb(0x7A7A7A) });
        img.frame(6, 5, 4, 6, rgb(0x4A4A4A));
    }
    img
}

/// Torche : bâton en x=7..8, y=8..15 ; tête en y=6..7 (UV du modèle vanilla [7,6,9,16]).
fn torch(stick: C, flame: C, glow: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    for y in 8..16 {
        img.put(7, y, shade(stick, 1.1));
        img.put(8, y, shade(stick, 0.8));
    }
    img.put(7, 6, glow);
    img.put(8, 6, flame);
    img.put(7, 7, flame);
    img.put(8, 7, shade(flame, 0.8));
    img
}

fn cobweb(r: &mut Rng) -> RgbaImage {
    let mut img = new_img(16, 16);
    let c = [230, 230, 235, 200];
    for (x0, y0, x1, y1) in [(0, 0, 15, 15), (15, 0, 0, 15), (8, 0, 8, 15), (0, 8, 15, 8)] {
        img.line(x0, y0, x1, y1, c);
    }
    for rad in [3.0f32, 6.0] {
        for k in 0..16 {
            let a = k as f32 / 16.0 * std::f32::consts::TAU;
            img.put((8.0 + a.cos() * rad) as i32, (8.0 + a.sin() * rad) as i32, c);
        }
    }
    let _ = r;
    img
}

fn bars(metal: C) -> RgbaImage {
    let mut img = new_img(16, 16);
    for x in [0, 4, 8, 12] {
        img.vline(x + 1, 0, 16, metal);
        img.vline(x + 2, 0, 16, shade(metal, 0.7));
    }
    img.hline(0, 0, 16, shade(metal, 1.1));
    img.hline(0, 15, 16, shade(metal, 0.6));
    img
}

fn chain() -> RgbaImage {
    let mut img = new_img(16, 16);
    let c = rgb(0x3E4250);
    for y in (0..16).step_by(4) {
        img.frame(0, y, 3, 3, c);
        img.put(1, y + 3, shade(c, 1.3));
        img.vline(4, y + 1, 2, c);
        img.frame(3, y + 2, 3, 3, shade(c, 0.8));
    }
    img
}

fn lantern(soul: bool) -> RgbaImage {
    let metal = rgb(0x3C3C44);
    let glow = if soul { rgb(0x7CE8F0) } else { rgb(0xFFD070) };
    let mut img = filled(16, 16, metal);
    img.rect(1, 3, 4, 5, glow);
    img.rect(2, 4, 2, 3, shade(glow, 1.15));
    img.rect(1, 11, 4, 4, shade(glow, 0.9));
    img.rect(8, 1, 6, 6, shade(metal, 1.2));
    img.frame(0, 2, 6, 7, shade(metal, 0.8));
    img
}

fn vine(r: &mut Rng) -> RgbaImage {
    let mut img = leaves(r, gray(150), 0.52);
    // Tiges sinueuses.
    for x0 in [4, 11] {
        let mut x = x0;
        for y in 0..16 {
            img.put(x, y, gray(105));
            if r.chance(0.3) {
                x += r.range(-1, 2);
            }
        }
    }
    img
}

fn lily_pad(r: &mut Rng) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(gray(150), 4, 0.7, 1.2);
    for y in 0..16 {
        for x in 0..16 {
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
            let d = (dx * dx + dy * dy).sqrt();
            let notch = dx > -1.0 && dx < 1.5 && dy > 0.0;
            if d < 7.2 && !notch {
                let vein = (dx.atan2(dy) * 3.0).sin().abs() < 0.15;
                img.put(x, y, if vein { pal[3] } else { pal[if d > 6.2 { 0 } else { r.range(1, 3) as usize }] });
            }
        }
    }
    img
}

fn coral_plant(r: &mut Rng, c: C, fan: bool) -> RgbaImage {
    let mut img = new_img(16, 16);
    let pal = ramp(c, 3, 0.7, 1.25);
    if fan {
        for k in 0..9 {
            let a = std::f32::consts::PI * (0.1 + 0.8 * k as f32 / 8.0);
            img.line(8, 15, (8.0 - a.cos() * 7.0) as i32, (15.0 - a.sin() * 9.0) as i32, pal[r.range(0, 3) as usize]);
        }
    } else {
        for b in 0..4 {
            let mut x = 4 + b * 3;
            for y in (r.range(2, 7)..16).rev() {
                img.put(x, y, pal[1]);
                if r.chance(0.25) {
                    x += r.range(-1, 2);
                }
            }
            img.put(x, r.range(2, 5), pal[2]);
        }
    }
    img
}

fn cactus_side(r: &mut Rng) -> RgbaImage {
    let base = palette::material("cactus").unwrap_or(BLACK);
    let mut img = new_img(16, 16);
    let pal = ramp(base, 4, 0.7, 1.15);
    for x in 1..15 {
        for y in 0..16 {
            let i = if x == 1 || x == 14 {
                0
            } else if x % 4 == 2 {
                3
            } else {
                r.range(1, 3) as usize
            };
            img.put(x, y, pal[i]);
        }
    }
    for y in (1..16).step_by(4) {
        img.put(1, y, rgb(0xE0E0B0));
        img.put(14, y + 2, rgb(0xE0E0B0));
        img.put(6, y + 1, rgb(0x203010));
        img.put(10, y + 3, rgb(0x203010));
    }
    img
}

fn bamboo_stalk(r: &mut Rng) -> RgbaImage {
    let base = rgb(0x5E9A1E);
    let mut img = new_img(16, 16);
    let pal = ramp(base, 4, 0.7, 1.2);
    for y in 0..16 {
        for x in 0..16 {
            let i = if x % 3 == 0 {
                3
            } else if x % 3 == 2 {
                0
            } else {
                r.range(1, 3) as usize
            };
            img.put(x, y, pal[i]);
        }
    }
    for y in [3, 11] {
        img.hline(0, y, 16, shade(base, 0.55));
        img.hline(0, y + 1, 16, shade(base, 1.25));
    }
    img
}

fn redstone_dust(kind: &str) -> RgbaImage {
    let mut img = new_img(16, 16);
    let c = gray(236);
    let d = gray(180);
    match kind {
        "dot" => {
            img.disc(8.0, 8.0, 3.2, c);
            img.put(6, 6, d);
            img.put(9, 9, d);
        }
        "line0" => {
            img.rect(6, 0, 4, 16, c);
            img.vline(6, 0, 16, d);
        }
        "line1" => {
            img.rect(0, 6, 16, 4, c);
            img.hline(0, 6, 16, d);
        }
        _ => {
            for (x, y) in [(3, 4), (11, 3), (5, 12), (12, 10)] {
                img.put(x, y, [40, 0, 0, 90]);
            }
        }
    }
    img
}

/// Bloc lumineux (pierre lumineuse, lanterne aquatique, champilampe...).
fn glow_block(r: &mut Rng, base: C, core: C, cells: usize) -> RgbaImage {
    let v = voronoi(r, 16, 16, cells);
    let mut img = new_img(16, 16);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let k = (y * 16 + x) as usize;
            let c = if v.edge[k] < 1.0 {
                shade(base, 0.7)
            } else if v.dist[k] < 1.6 {
                core
            } else {
                mix(core, base, (v.dist[k] / 4.0).min(1.0))
            };
            img.put(x as i32, y as i32, c);
        }
    }
    img
}

fn furnace_front(r: &mut Rng, base: C, on: bool, kind: &str) -> RgbaImage {
    let mut img = machine_side(r, base);
    let dark = shade(base, 0.4);
    // Bouche du four.
    img.rect(4, 8, 8, 6, if on { rgb(0xF08A20) } else { rgb(0x1A1A1A) });
    if on {
        img.hline(5, 9, 6, rgb(0xFFD050));
        img.hline(4, 13, 8, rgb(0xC04010));
    }
    img.frame(3, 7, 10, 8, dark);
    img.hline(3, 4, 10, dark);
    img.hline(3, 5, 10, shade(base, 1.15));
    match kind {
        "smoker" => {
            img.rect(2, 1, 12, 2, rgb(0x5A3A20));
        }
        "blast_furnace" => {
            for x in (4..12).step_by(2) {
                img.vline(x, 9, 4, rgb(0x2A2A2A));
            }
        }
        _ => {}
    }
    img
}

fn tnt(r: &mut Rng, face: &str) -> RgbaImage {
    let red = rgb(0xC82A1E);
    let mut img = new_img(16, 16);
    match face {
        "top" | "bottom" => {
            img = filled(16, 16, shade(red, 0.9));
            for (x, y) in [(2, 2), (7, 2), (12, 2), (4, 7), (9, 7), (2, 12), (7, 12), (12, 12)] {
                img.disc(x as f32 + 1.0, y as f32 + 1.0, 1.6, shade(red, 1.15));
                if face == "top" {
                    img.put(x + 1, y + 1, rgb(0x303030));
                }
            }
        }
        _ => {
            for x in 0..16 {
                let c = if x % 4 == 0 { shade(red, 0.7) } else { shade(red, 0.95 + r.f() * 0.15) };
                img.vline(x, 0, 16, c);
            }
            img.rect(0, 5, 16, 6, rgb(0xE8E4DA));
            img.hline(0, 5, 16, rgb(0x9A968C));
            img.hline(0, 10, 16, rgb(0x9A968C));
            // Motif d'étiquette original (pas de texte) : trois pastilles.
            for x in [3, 7, 11] {
                img.rect(x, 7, 2, 2, rgb(0x2A2A2A));
            }
        }
    }
    img
}

fn bookshelf(r: &mut Rng) -> RgbaImage {
    let oak = palette::WOODS[0].planks;
    let mut img = planks(r, oak);
    let colors = [rgb(0x8A2A20), rgb(0x2A4A8A), rgb(0x3A7A2A), rgb(0x8A6A20), rgb(0x6A2A6A), rgb(0x2A6A6A)];
    for row in [1, 9] {
        img.rect(0, row, 16, 6, rgb(0x2A1C10));
        let mut x = 1;
        while x < 15 {
            let w = r.range(1, 3);
            let h = r.range(4, 7);
            let c = colors[r.range(0, colors.len() as i32) as usize];
            img.rect(x, row + 6 - h, w, h, c);
            img.put(x, row + 6 - h, shade(c, 1.3));
            x += w + if r.chance(0.2) { 1 } else { 0 };
        }
    }
    img
}

fn pumpkin_face(r: &mut Rng, lit: bool) -> RgbaImage {
    let mut img = pumpkin_side(r);
    let hole = if lit { rgb(0xF8D040) } else { rgb(0x2A1A08) };
    img.rect(3, 4, 3, 3, hole);
    img.rect(10, 4, 3, 3, hole);
    img.rect(7, 7, 2, 2, hole);
    img.rect(3, 10, 10, 2, hole);
    img.put(4, 12, hole);
    img.put(8, 12, hole);
    img.put(11, 12, hole);
    img
}

fn pumpkin_side(r: &mut Rng) -> RgbaImage {
    let base = palette::material("pumpkin").unwrap_or(BLACK);
    let mut img = new_img(16, 16);
    let pal = ramp(base, 4, 0.7, 1.15);
    for x in 0..16 {
        for y in 0..16 {
            let i = if x % 4 == 0 {
                0
            } else if x % 4 == 2 {
                3
            } else {
                r.range(1, 3) as usize
            };
            img.put(x, y, pal[i]);
        }
    }
    img
}

fn melon_side(r: &mut Rng) -> RgbaImage {
    let base = palette::material("melon").unwrap_or(BLACK);
    let mut img = noise_tex(r, 16, 16, base, 0.8, 1.1, 4);
    for x in (1..16).step_by(4) {
        for y in 0..16 {
            img.put(x + (y / 4) % 2, y, rgb(0xB8C860));
        }
    }
    img
}

fn command_block(r: &mut Rng, base: C, face: &str) -> RgbaImage {
    let mut img = metal_block(r, base);
    match face {
        "front" => {
            img.rect(4, 4, 8, 8, rgb(0x202830));
            img.hline(5, 6, 3, rgb(0x60F0F0));
            img.hline(5, 9, 5, rgb(0x60F0F0));
        }
        "back" => {
            img.rect(5, 5, 6, 6, shade(base, 0.7));
            img.put(7, 7, rgb(0xF0F060));
        }
        "conditional" => {
            img.frame(4, 4, 8, 8, rgb(0x202830));
            img.line(5, 5, 10, 10, rgb(0x60F0F0));
        }
        _ => {
            for y in (3..13).step_by(3) {
                img.hline(4, y, 8, shade(base, 0.7));
            }
        }
    }
    img
}

fn coral_block(r: &mut Rng, c: C) -> RgbaImage {
    let mut img = noise_tex(r, 16, 16, c, 0.75, 1.15, 4);
    for _ in 0..12 {
        let (x, y) = (r.range(0, 16), r.range(0, 16));
        img.put(x, y, shade(c, 0.55));
        img.put(x + 1, y, shade(c, 1.25));
    }
    img
}

fn coral_color(kind: &str) -> Option<C> {
    Some(match kind {
        "tube" => rgb(0x3554D0),
        "brain" => rgb(0xD45FA4),
        "bubble" => rgb(0xA424B4),
        "fire" => rgb(0xC6283A),
        "horn" => rgb(0xD8C440),
        _ => return None,
    })
}

fn destroy_stage(stage: u32) -> RgbaImage {
    // Fissures qui s'étendent depuis le centre ; pixels noirs semi-transparents.
    let mut r = Rng::new(0xD357_0000);
    let mut img = new_img(16, 16);
    let branches = 6;
    let len = 1 + stage as i32;
    for b in 0..branches {
        let a = b as f32 / branches as f32 * std::f32::consts::TAU + 0.4;
        let (mut x, mut y) = (7.5f32, 7.5f32);
        for k in 0..len {
            let wob = (r.f() - 0.5) * 0.9;
            x += (a + wob).cos();
            y += (a + wob).sin();
            img.put(x as i32, y as i32, [20, 20, 20, (110 + 10 * stage) as u8]);
            if k % 2 == 1 && stage > 4 {
                img.put(x as i32 + 1, y as i32, [30, 30, 30, 90]);
            }
        }
    }
    img
}

// =====================================================================================
// Animations
// =====================================================================================

fn scroll_sample(f: &Field, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let a = f.get(x0, y0) + (f.get(x0 + 1, y0) - f.get(x0, y0)) * tx;
    let b = f.get(x0, y0 + 1) + (f.get(x0 + 1, y0 + 1) - f.get(x0, y0 + 1)) * tx;
    a + (b - a) * ty
}

fn fluid_frames(r: &mut Rng, size: u32, frames: u32, pal: &[C], flow: bool) -> Vec<RgbaImage> {
    let f1 = fbm(r, size, size, &[(size / 2, 0.4), (size / 4, 0.6), (size / 8, 0.3)]);
    let f2 = fbm(r, size, size, &[(size / 4, 0.6), (size / 8, 0.4)]);
    (0..frames)
        .map(|i| {
            let t = i as f32 / frames as f32;
            let s = size as f32;
            let mut img = new_img(size, size);
            for y in 0..size {
                for x in 0..size {
                    let (xf, yf) = (x as f32, y as f32);
                    let v = if flow {
                        scroll_sample(&f1, xf, yf - t * s) * 0.7
                            + scroll_sample(&f2, xf + 0.5 * (t * std::f32::consts::TAU).sin(), yf - t * s) * 0.3
                    } else {
                        scroll_sample(&f1, xf + t * s, yf + t * s * 0.5) * 0.55 + scroll_sample(&f2, xf - t * s, yf + t * s) * 0.45
                    };
                    let k = ((v * pal.len() as f32) as usize).min(pal.len() - 1);
                    img.put(x as i32, y as i32, pal[k]);
                }
            }
            img
        })
        .collect()
}

fn fire_frames(r: &mut Rng, frames: usize, pal: &[C]) -> Vec<RgbaImage> {
    // Automate « feu » : la chaleur monte et se refroidit ; base réalimentée au hasard.
    let (w, h) = (16usize, 20usize);
    let mut heat = vec![0.0f32; w * h];
    let mut out = Vec::with_capacity(frames);
    for step in 0..(frames + 24) {
        for x in 0..w {
            heat[(h - 1) * w + x] = 0.65 + r.f() * 0.35;
            heat[(h - 2) * w + x] = 0.6 + r.f() * 0.4;
        }
        let prev = heat.clone();
        for y in 0..h - 2 {
            for x in 0..w {
                let below = prev[(y + 1) * w + x];
                let bl = prev[(y + 1) * w + (x + w - 1) % w];
                let br = prev[(y + 1) * w + (x + 1) % w];
                let b2 = prev[((y + 2).min(h - 1)) * w + x];
                let v = (below * 1.2 + bl + br + b2 * 0.8) / 4.0;
                heat[y * w + x] = (v - 0.035 - r.f() * 0.03).max(0.0);
            }
        }
        if step >= 24 {
            let mut img = new_img(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    let v = heat[(y + 4) * w + x];
                    if v > 0.18 {
                        let k = (((v - 0.18) / 0.62) * pal.len() as f32) as usize;
                        img.put(x as i32, y as i32, pal[k.min(pal.len() - 1)]);
                    }
                }
            }
            out.push(img);
        }
    }
    out
}

fn portal_frames(r: &mut Rng, frames: u32) -> Vec<RgbaImage> {
    let f = fbm(r, 16, 16, &[(8, 0.5), (4, 0.5), (2, 0.3)]);
    let pal = [[70, 10, 140, 190], [100, 30, 190, 190], [140, 60, 230, 200], [190, 120, 250, 210], [230, 200, 255, 220]];
    (0..frames)
        .map(|i| {
            let t = i as f32 / frames as f32 * std::f32::consts::TAU;
            let mut img = new_img(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
                    let a = dy.atan2(dx);
                    let d = (dx * dx + dy * dy).sqrt();
                    let v = ((a * 2.0 + d * 0.7 - t).sin() * 0.5 + 0.5) * 0.6 + f.get(x, y) * 0.4;
                    img.put(x, y, pal[((v * 5.0) as usize).min(4)]);
                }
            }
            img
        })
        .collect()
}

/// Textures animées : bandes verticales + `.png.mcmeta`.
fn animated(name: &str, r: &mut Rng) -> Option<Tex> {
    let water_pal: Vec<C> = (0..5).map(|i| [150 + i * 18, 160 + i * 17, 175 + i * 16, 180 + i * 8]).collect();
    let lava_pal = [rgb(0x9A2A06), rgb(0xC84A0A), rgb(0xE8741A), rgb(0xF6A030), rgb(0xFCD860)];
    let fire_pal = [rgb(0x8A1A06), rgb(0xC83A0A), rgb(0xEC7018), rgb(0xF8B030), rgb(0xFCE880)];
    let soul_pal = [rgb(0x0A4A5A), rgb(0x0E7888), rgb(0x22B0C0), rgb(0x60E0E8), rgb(0xC8FAFA)];
    Some(match name {
        "water_still" => Tex { img: vstrip(&fluid_frames(r, 16, 32, &water_pal, false)), mcmeta: Some(anim_meta(2, None, false)) },
        "water_flow" => Tex { img: vstrip(&fluid_frames(r, 32, 32, &water_pal, true)), mcmeta: Some(anim_meta(1, None, false)) },
        "lava_still" => {
            // Aller-retour (comme la séquence vanilla) : 0..19 puis 18..1.
            let seq: Vec<u32> = (0..20).chain((1..19).rev()).collect();
            Tex { img: vstrip(&fluid_frames(r, 16, 20, &lava_pal, false)), mcmeta: Some(anim_meta(2, Some(&seq), false)) }
        }
        "lava_flow" => Tex { img: vstrip(&fluid_frames(r, 32, 16, &lava_pal, true)), mcmeta: Some(anim_meta(3, None, false)) },
        "fire_0" | "fire_1" | "campfire_fire" => {
            Tex { img: vstrip(&fire_frames(r, 32, &fire_pal)), mcmeta: Some(anim_meta(1, None, false)) }
        }
        "soul_fire_0" | "soul_fire_1" | "soul_campfire_fire" => {
            Tex { img: vstrip(&fire_frames(r, 32, &soul_pal)), mcmeta: Some(anim_meta(1, None, false)) }
        }
        "nether_portal" => Tex { img: vstrip(&portal_frames(r, 32)), mcmeta: Some(anim_meta(1, None, false)) },
        "sea_lantern" => {
            let base = palette::material("sea_lantern")?;
            let frames: Vec<RgbaImage> = (0..5).map(|i| glow_block(&mut r.fork(i), base, rgb(0xF0FFF8), 6)).collect();
            Tex { img: vstrip(&frames), mcmeta: Some(anim_meta(5, None, false)) }
        }
        "magma" => {
            let base = palette::material("magma")?;
            let v = voronoi(r, 16, 16, 7);
            let frames: Vec<RgbaImage> = (0..3)
                .map(|i| {
                    let glow = mix(rgb(0xD05010), rgb(0xFCB040), i as f32 / 2.0);
                    let mut img = noise_tex(&mut r.fork(9), 16, 16, base, 0.7, 1.05, 4);
                    for (k, e) in v.edge.iter().enumerate().take(256) {
                        if *e < 1.0 {
                            img.put((k % 16) as i32, (k / 16) as i32, glow);
                        }
                    }
                    img
                })
                .collect();
            Tex { img: vstrip(&frames), mcmeta: Some(anim_meta(8, None, false)) }
        }
        "prismarine" => {
            let base = palette::material("prismarine")?;
            let frames: Vec<RgbaImage> = (0..4)
                .map(|i| {
                    let c = mix(base, rgb(0x6A9AB0), i as f32 / 3.0);
                    let mut img = noise_tex(&mut r.fork(3), 16, 16, c, 0.75, 1.15, 5);
                    crack(&mut img, &mut r.fork(4), shade(c, 0.6), 3);
                    img
                })
                .collect();
            Tex { img: vstrip(&frames), mcmeta: Some(anim_meta(75, Some(&[0, 1, 2, 3, 2, 1]), true)) }
        }
        "campfire_log_lit" | "soul_campfire_log_lit" => {
            let ember = if name.starts_with("soul") { rgb(0x40D8E0) } else { rgb(0xF89A20) };
            let oak = palette::WOODS[0];
            let frames: Vec<RgbaImage> = (0..4)
                .map(|i| {
                    let mut img = log_side(&mut r.fork(1), &oak);
                    let mut e = r.fork(10 + i);
                    for _ in 0..10 {
                        img.put(e.range(0, 16), e.range(0, 16), ember);
                    }
                    img
                })
                .collect();
            Tex { img: vstrip(&frames), mcmeta: Some(anim_meta(4, None, false)) }
        }
        _ => return None,
    })
}

// =====================================================================================
// Cas particuliers (noms exacts vanilla 1.16.5)
// =====================================================================================

fn mat(name: &str) -> C {
    palette::material(name).unwrap_or(gray(128))
}

fn special(name: &str, r: &mut Rng) -> Option<RgbaImage> {
    let oak = palette::WOODS[0];
    Some(match name {
        "stone" => stone(r, mat("stone")),
        "cobblestone" => cobble(r, mat("cobblestone")),
        "mossy_cobblestone" => {
            let mut i = cobble(r, mat("cobblestone"));
            moss(&mut i, r);
            i
        }
        "smooth_stone" => smooth(r, mat("smooth_stone"), true),
        "smooth_stone_slab_side" => {
            let mut i = smooth(r, mat("smooth_stone"), true);
            i.hline(0, 7, 16, shade(mat("smooth_stone"), 0.75));
            i.hline(0, 8, 16, shade(mat("smooth_stone"), 1.1));
            i
        }
        "stone_bricks" => stone_bricks(r, mat("stone")),
        "mossy_stone_bricks" => {
            let mut i = stone_bricks(r, mat("stone"));
            moss(&mut i, r);
            i
        }
        "cracked_stone_bricks" => {
            let mut i = stone_bricks(r, mat("stone"));
            crack(&mut i, r, shade(mat("stone"), 0.45), 4);
            i
        }
        "chiseled_stone_bricks" => chiseled(r, mat("stone")),
        "andesite" => speckled(r, mat("andesite"), rgb(0x6A6A6C), 0.18),
        "diorite" => speckled(r, mat("diorite"), rgb(0x8A8A8E), 0.16),
        "granite" => speckled(r, mat("granite"), rgb(0xC08E7A), 0.2),
        "polished_andesite" => polished(r, mat("andesite")),
        "polished_diorite" => polished(r, mat("diorite")),
        "polished_granite" => polished(r, mat("granite")),
        "bedrock" => noise_tex(r, 16, 16, mat("bedrock"), 0.35, 1.5, 6),
        "obsidian" => {
            let mut i = noise_tex(r, 16, 16, mat("obsidian"), 0.7, 2.2, 5);
            for _ in 0..6 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0x5A3A8A));
            }
            i
        }
        "crying_obsidian" => {
            let mut i = noise_tex(r, 16, 16, mat("obsidian"), 0.7, 2.2, 5);
            for _ in 0..12 {
                let (x, y) = (r.range(0, 16), r.range(0, 16));
                i.put(x, y, rgb(0x9A40F0));
                i.put(x, y + 1, rgb(0x6A20C0));
            }
            i
        }
        "dirt" => dirt(r, mat("dirt")),
        "coarse_dirt" => {
            let mut i = dirt(r, mat("coarse_dirt"));
            for _ in 0..10 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0x9A9490));
            }
            i
        }
        "farmland" | "farmland_moist" => {
            let base = if name == "farmland" { rgb(0x7A5536) } else { rgb(0x4A2C12) };
            let mut i = dirt(r, base);
            for y in (1..16).step_by(4) {
                i.hline(0, y, 16, shade(base, 0.6));
                i.hline(0, y + 1, 16, shade(base, 1.15));
            }
            i
        }
        "grass_block_top" => grass_top(r),
        "grass_block_side" => grass_side(r, rgb(0x7A9A5A), false),
        "grass_block_side_overlay" => grass_side(r, gray(150), true),
        "grass_block_snow" => grass_side(r, mat("snow"), false),
        "grass_path_top" => {
            let mut i = dirt(r, rgb(0x947A42));
            i.frame(0, 0, 16, 16, shade(rgb(0x947A42), 0.85));
            i
        }
        "grass_path_side" => {
            let mut i = dirt(r, mat("dirt"));
            let top = rgb(0x947A42);
            for x in 0..16 {
                i.vline(x, 1, 2 + r.range(0, 2), shade(top, 0.9 + r.f() * 0.2));
                i.put(x, 0, CLEAR);
            }
            i
        }
        "mycelium_top" => speckled(r, mat("mycelium"), rgb(0x9A8A9C), 0.25),
        "mycelium_side" => grass_side(r, mat("mycelium"), false),
        "podzol_top" => {
            let mut i = dirt(r, mat("podzol"));
            for _ in 0..14 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0x7A5A20));
            }
            i
        }
        "podzol_side" => grass_side(r, mat("podzol"), false),
        "crimson_nylium" => speckled(r, rgb(0x8A1A1A), rgb(0xC03030), 0.3),
        "warped_nylium" => speckled(r, rgb(0x1E6A62), rgb(0x2AA090), 0.3),
        "crimson_nylium_side" | "warped_nylium_side" => {
            let top = if name.starts_with("crimson") { rgb(0x8A1A1A) } else { rgb(0x1E6A62) };
            let mut i = stone(r, mat("netherrack"));
            let d = fringe_depths(r);
            for x in 0..16 {
                for y in 0..d[x as usize] {
                    i.put(x, y, shade(top, 0.85 + r.f() * 0.3));
                }
            }
            i
        }
        "sand" => sand(r, mat("sand")),
        "red_sand" => sand(r, mat("red_sand")),
        "gravel" => gravel(r),
        "clay" => {
            let mut i = noise_tex(r, 16, 16, mat("clay"), 0.9, 1.08, 3);
            for _ in 0..5 {
                let (x, y) = (r.range(0, 15), r.range(0, 16));
                i.hline(x, y, 2, shade(mat("clay"), 0.85));
            }
            i
        }
        "soul_sand" => {
            let mut i = sand(r, mat("soul_sand"));
            for (x, y) in [(3, 4), (10, 9)] {
                // Visages vides (motif original : trois creux).
                i.put(x, y, rgb(0x2A1C14));
                i.put(x + 2, y, rgb(0x2A1C14));
                i.hline(x, y + 2, 3, rgb(0x2A1C14));
            }
            i
        }
        "soul_soil" => dirt(r, mat("soul_soil")),
        "netherrack" => {
            let mut i = stone(r, mat("netherrack"));
            crack(&mut i, r, rgb(0x3A1010), 3);
            i
        }
        "basalt_side" | "polished_basalt_side" => {
            let base = mat("basalt");
            let mut i = new_img(16, 16);
            let pal = ramp(base, 4, 0.7, 1.15);
            for x in 0..16 {
                for y in 0..16 {
                    let edge = x % 5 == 0;
                    i.put(x, y, pal[if edge { 0 } else { r.range(1, 4) as usize }]);
                }
            }
            if name.starts_with("polished") {
                i.frame(0, 0, 16, 16, shade(base, 0.6));
            }
            i
        }
        "basalt_top" | "polished_basalt_top" => {
            let base = mat("basalt");
            let mut i = polished(r, base);
            i.frame(3, 3, 10, 10, shade(base, 0.7));
            i.rect(6, 6, 4, 4, shade(base, 0.85));
            i
        }
        "blackstone" => stone(r, mat("blackstone")),
        "blackstone_top" => smooth(r, mat("blackstone"), true),
        "polished_blackstone" => polished(r, mat("blackstone")),
        "polished_blackstone_bricks" => bricks(r, shade(mat("blackstone"), 1.15), shade(mat("blackstone"), 0.6), 8, 4),
        "cracked_polished_blackstone_bricks" => {
            let mut i = bricks(r, shade(mat("blackstone"), 1.15), shade(mat("blackstone"), 0.6), 8, 4);
            crack(&mut i, r, rgb(0x0A080A), 4);
            i
        }
        "chiseled_polished_blackstone" => chiseled(r, mat("blackstone")),
        "gilded_blackstone" => {
            let b = stone(&mut r.fork(1), mat("blackstone"));
            ore(r, b, rgb(0xF0B830), 5)
        }
        "end_stone" => {
            let mut i = speckled(r, mat("end_stone"), rgb(0xB8BC80), 0.22);
            for _ in 0..5 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0xF0F2C0));
            }
            i
        }
        "end_stone_bricks" => bricks(r, mat("end_stone"), shade(mat("end_stone"), 0.7), 8, 4),
        "purpur_block" => tiles(r, mat("purpur"), 2),
        "purpur_pillar" => {
            let mut i = noise_tex(r, 16, 16, mat("purpur"), 0.88, 1.08, 4);
            for x in [0, 5, 10, 15] {
                i.vline(x, 0, 16, shade(mat("purpur"), 0.7));
            }
            i
        }
        "purpur_pillar_top" => chiseled(r, mat("purpur")),
        "prismarine_bricks" => tiles(r, rgb(0x63AB9E), 2),
        "dark_prismarine" => {
            let mut i = noise_tex(r, 16, 16, mat("dark_prismarine"), 0.8, 1.15, 4);
            i.frame(0, 0, 16, 16, shade(mat("dark_prismarine"), 0.6));
            i.hline(0, 7, 16, shade(mat("dark_prismarine"), 0.6));
            i.vline(7, 0, 16, shade(mat("dark_prismarine"), 0.6));
            i
        }
        "bricks" => bricks(r, mat("bricks"), rgb(0xB8AFA4), 8, 4),
        "nether_bricks" => bricks(r, mat("nether_bricks"), rgb(0x1A0A0E), 8, 4),
        "red_nether_bricks" => bricks(r, mat("red_nether_bricks"), rgb(0x250306), 8, 4),
        "cracked_nether_bricks" => {
            let mut i = bricks(r, mat("nether_bricks"), rgb(0x1A0A0E), 8, 4);
            crack(&mut i, r, rgb(0x0A0406), 4);
            i
        }
        "chiseled_nether_bricks" => chiseled(r, mat("nether_bricks")),
        "quartz_block_side" | "quartz_block_top" | "quartz_block_bottom" => smooth(r, mat("quartz"), name.ends_with("side")),
        "quartz_bricks" => tiles(r, mat("quartz"), 2),
        "quartz_pillar" => {
            let mut i = smooth(r, mat("quartz"), false);
            for x in [0, 15] {
                i.vline(x, 0, 16, shade(mat("quartz"), 0.8));
            }
            i.vline(7, 0, 16, shade(mat("quartz"), 0.88));
            i
        }
        "quartz_pillar_top" | "chiseled_quartz_block_top" => chiseled(r, mat("quartz")),
        "chiseled_quartz_block" => {
            let mut i = smooth(r, mat("quartz"), true);
            i.frame(2, 2, 12, 12, shade(mat("quartz"), 0.8));
            i.line(4, 4, 11, 11, shade(mat("quartz"), 0.8));
            i.line(11, 4, 4, 11, shade(mat("quartz"), 0.8));
            i
        }
        "sandstone" | "red_sandstone" | "sandstone_bottom" | "red_sandstone_bottom" => {
            let base = mat(if name.starts_with("red") { "red_sandstone" } else { "sandstone" });
            let mut i = sand(r, base);
            if !name.ends_with("bottom") {
                i.hline(0, 3, 16, shade(base, 0.85));
                i.hline(0, 4, 16, shade(base, 1.08));
                i.hline(0, 12, 16, shade(base, 0.82));
                i.hline(0, 13, 16, shade(base, 0.9));
            }
            i
        }
        "sandstone_top" | "red_sandstone_top" => {
            let base = mat(if name.starts_with("red") { "red_sandstone" } else { "sandstone" });
            let mut i = sand(r, base);
            i.frame(0, 0, 16, 16, shade(base, 0.88));
            i
        }
        "cut_sandstone" | "cut_red_sandstone" => {
            let base = mat(if name.contains("red") { "red_sandstone" } else { "sandstone" });
            let mut i = sand(r, base);
            i.bevel(0, 0, 16, 8, shade(base, 1.1), shade(base, 0.8), 1);
            i.bevel(0, 8, 16, 8, shade(base, 1.1), shade(base, 0.8), 1);
            i
        }
        "chiseled_sandstone" | "chiseled_red_sandstone" => {
            let base = mat(if name.contains("red") { "red_sandstone" } else { "sandstone" });
            let mut i = sand(r, base);
            i.frame(1, 1, 14, 14, shade(base, 0.75));
            i.disc(8.0, 8.0, 3.5, shade(base, 0.78));
            i.disc(8.0, 8.0, 2.0, shade(base, 1.1));
            i
        }
        "terracotta" => terracotta(r, mat("terracotta")),
        "snow" => noise_tex(r, 16, 16, mat("snow"), 0.92, 1.02, 3),
        "ice" => {
            let mut i = noise_tex(r, 16, 16, mat("ice"), 0.9, 1.1, 3);
            map_px(&mut i, |_, _, c| alpha(c, 170));
            for k in 0..5 {
                i.put(3 + k, 9 - k, [235, 245, 255, 200]);
            }
            i
        }
        "packed_ice" => {
            let mut i = noise_tex(r, 16, 16, mat("packed_ice"), 0.88, 1.08, 4);
            crack(&mut i, r, rgb(0xC8DCFF), 3);
            i
        }
        "blue_ice" => {
            let mut i = noise_tex(r, 16, 16, mat("blue_ice"), 0.85, 1.1, 4);
            crack(&mut i, r, rgb(0xB8D4FF), 4);
            i
        }
        "frosted_ice_0" | "frosted_ice_1" | "frosted_ice_2" | "frosted_ice_3" => {
            let n = name.chars().last().and_then(|c| c.to_digit(10)).unwrap_or(0) as usize;
            let mut i = noise_tex(r, 16, 16, mat("ice"), 0.9, 1.1, 3);
            map_px(&mut i, |_, _, c| alpha(c, 180));
            crack(&mut i, r, [230, 240, 255, 230], n * 2);
            i
        }
        "glass" => glass(r, rgb(0xD8E8EC), CLEAR),
        "glass_pane_top" => filled(16, 16, rgb(0xC8DCE0)),
        "tinted_glass" => glass(r, rgb(0x3A3040), [40, 30, 50, 200]),
        "glowstone" => glow_block(r, mat("glowstone"), rgb(0xFCE8A0), 8),
        "shroomlight" => glow_block(r, mat("shroomlight"), rgb(0xFCD8A0), 7),
        "redstone_lamp" | "redstone_lamp_on" => {
            let on = name.ends_with("on");
            let mut i = glow_block(r, if on { rgb(0xC08040) } else { rgb(0x5A3A24) }, if on { rgb(0xFCE0A0) } else { rgb(0x8A6A4A) }, 5);
            i.frame(0, 0, 16, 16, rgb(0x3A2A1E));
            i
        }
        "sponge" | "wet_sponge" => {
            let base = mat(name);
            let mut i = noise_tex(r, 16, 16, base, 0.85, 1.12, 4);
            for _ in 0..14 {
                let (x, y) = (r.range(0, 16), r.range(0, 16));
                i.put(x, y, shade(base, 0.55));
                i.put(x + 1, y + 1, shade(base, 0.75));
            }
            i
        }
        "slime_block" => {
            let base = mat("slime");
            let mut i = filled(16, 16, alpha(base, 190));
            i.frame(0, 0, 16, 16, shade(base, 0.7));
            i.rect(4, 4, 8, 8, alpha(shade(base, 0.85), 230));
            i.put(5, 5, alpha(shade(base, 1.3), 240));
            i
        }
        "honey_block_top" | "honey_block_side" | "honey_block_bottom" => {
            let base = mat("honey");
            let mut i = filled(16, 16, alpha(base, 200));
            i.frame(0, 0, 16, 16, alpha(shade(base, 0.7), 230));
            if name.ends_with("top") {
                i.rect(3, 3, 10, 10, alpha(shade(base, 1.1), 210));
            }
            i
        }
        "honeycomb_block" => {
            let base = rgb(0xE5A030);
            let mut i = filled(16, 16, base);
            for y in (0..16).step_by(4) {
                let o = if (y / 4) % 2 == 0 { 0 } else { 2 };
                for x in (o..16).step_by(4) {
                    i.frame(x, y, 4, 4, shade(base, 0.7));
                    i.put(x + 1, y + 1, shade(base, 1.2));
                }
            }
            i
        }
        "hay_block_side" => {
            let base = mat("hay");
            let mut i = new_img(16, 16);
            for x in 0..16 {
                for y in 0..16 {
                    i.put(x, y, shade(base, 0.85 + ((x * 7 + y / 3) % 5) as f32 * 0.06 + r.f() * 0.08));
                }
            }
            for y in [3, 12] {
                i.hline(0, y, 16, rgb(0x7A3A1A));
            }
            i
        }
        "hay_block_top" => {
            let base = mat("hay");
            let mut i = noise_tex(r, 16, 16, base, 0.8, 1.15, 5);
            i.frame(0, 0, 16, 16, shade(base, 0.7));
            i
        }
        "bone_block_side" => {
            let base = mat("bone");
            let mut i = noise_tex(r, 16, 16, base, 0.9, 1.04, 3);
            for x in [0, 15] {
                i.vline(x, 0, 16, shade(base, 0.8));
            }
            i
        }
        "bone_block_top" => {
            let base = mat("bone");
            let mut i = noise_tex(r, 16, 16, base, 0.9, 1.04, 3);
            i.disc(8.0, 8.0, 4.0, shade(base, 0.82));
            i.disc(8.0, 8.0, 2.0, shade(base, 0.7));
            i
        }
        "melon_side" => melon_side(r),
        "melon_top" => {
            let base = mat("melon");
            let mut i = noise_tex(r, 16, 16, base, 0.85, 1.1, 4);
            i.disc(8.0, 8.0, 2.0, shade(base, 0.6));
            i
        }
        "pumpkin_side" => pumpkin_side(r),
        "pumpkin_top" => {
            let mut i = pumpkin_side(r);
            i.rect(6, 6, 4, 4, rgb(0x6A5020));
            i.rect(7, 7, 2, 2, rgb(0x4A3A14));
            i
        }
        "carved_pumpkin" => pumpkin_face(r, false),
        "jack_o_lantern" => pumpkin_face(r, true),
        "cactus_side" => cactus_side(r),
        "cactus_top" | "cactus_bottom" => {
            let base = mat("cactus");
            let mut i = noise_tex(r, 16, 16, base, 0.8, 1.15, 4);
            i.frame(1, 1, 14, 14, shade(base, 0.65));
            i.disc(8.0, 8.0, 2.0, shade(base, 1.2));
            for (x, y) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
                i.put(x, y, CLEAR);
            }
            i
        }
        "bookshelf" => bookshelf(r),
        "crafting_table_top" => {
            let mut i = wood_top(r, oak.planks);
            i.hline(2, 7, 12, shade(oak.planks, 0.65));
            i.vline(7, 2, 12, shade(oak.planks, 0.65));
            i
        }
        "crafting_table_side" | "crafting_table_front" => {
            let mut i = planks(r, oak.planks);
            i.rect(0, 0, 16, 3, shade(oak.planks, 0.7));
            if name.ends_with("front") {
                // Outils accrochés : silhouettes simples (scie, marteau).
                i.rect(3, 5, 2, 8, rgb(0x5A3A20));
                i.rect(2, 5, 4, 2, rgb(0x9A9A9A));
                i.line(9, 5, 13, 12, rgb(0x9A9A9A));
                i.line(10, 5, 14, 12, rgb(0x5A5A5A));
            } else {
                i.rect(4, 5, 8, 6, shade(oak.planks, 0.75));
                i.frame(4, 5, 8, 6, shade(oak.planks, 0.6));
            }
            i
        }
        "furnace_front" | "furnace_front_on" => furnace_front(r, mat("cobblestone"), name.ends_with("on"), "furnace"),
        "furnace_side" => machine_side(r, mat("cobblestone")),
        "furnace_top" => {
            let mut i = smooth(r, mat("cobblestone"), true);
            i.frame(2, 2, 12, 12, shade(mat("cobblestone"), 0.75));
            i
        }
        "smoker_front" | "smoker_front_on" => furnace_front(r, rgb(0x6A5A4A), name.ends_with("on"), "smoker"),
        "smoker_side" => {
            let mut i = machine_side(r, rgb(0x6A5A4A));
            i.rect(0, 0, 16, 4, rgb(0x5A3A20));
            i
        }
        "smoker_top" | "smoker_bottom" => {
            let mut i = smooth(r, rgb(0x5A4A3E), true);
            if name.ends_with("top") {
                i.rect(5, 5, 6, 6, rgb(0x2A2420));
            }
            i
        }
        "blast_furnace_front" | "blast_furnace_front_on" => furnace_front(r, rgb(0x6A6A70), name.ends_with("on"), "blast_furnace"),
        "blast_furnace_side" => {
            let mut i = machine_side(r, rgb(0x6A6A70));
            i.rect(0, 6, 16, 4, rgb(0x4A4A50));
            i
        }
        "blast_furnace_top" => {
            let mut i = metal_block(r, rgb(0x6A6A70));
            i.rect(5, 5, 6, 6, rgb(0x2A2A2E));
            i
        }
        "dispenser_front" | "dropper_front" | "dispenser_front_vertical" | "dropper_front_vertical" => {
            let mut i = machine_side(r, mat("cobblestone"));
            let hole = rgb(0x151515);
            if name.contains("vertical") {
                i.disc(8.0, 8.0, 3.5, hole);
            } else if name.starts_with("dispenser") {
                i.rect(5, 5, 6, 5, hole);
                i.rect(6, 10, 4, 1, hole);
            } else {
                i.rect(4, 6, 8, 4, hole);
            }
            i
        }
        "observer_front" => {
            let mut i = machine_side(r, rgb(0x5A5A5A));
            i.rect(3, 5, 4, 4, rgb(0x1A1A1A));
            i.rect(9, 5, 4, 4, rgb(0x1A1A1A));
            i.rect(4, 6, 2, 2, rgb(0x7A7A7A));
            i.rect(10, 6, 2, 2, rgb(0x7A7A7A));
            i.hline(3, 11, 10, rgb(0x2A2A2A));
            i
        }
        "observer_back" | "observer_back_on" => {
            let mut i = machine_side(r, rgb(0x5A5A5A));
            i.rect(6, 6, 4, 4, if name.ends_with("on") { rgb(0xF02010) } else { rgb(0x5A1010) });
            i
        }
        "observer_side" | "observer_top" => {
            let mut i = machine_side(r, rgb(0x5A5A5A));
            for y in (3..13).step_by(3) {
                i.hline(2, y, 12, rgb(0x3A3A3A));
            }
            if name.ends_with("top") {
                i.vline(7, 2, 12, rgb(0xA01010));
            }
            i
        }
        "piston_top" | "piston_top_sticky" => {
            let mut i = planks(r, oak.planks);
            i.frame(0, 0, 16, 16, rgb(0x6A6A6A));
            if name.ends_with("sticky") {
                i.rect(3, 3, 10, 10, rgb(0x6FB05B));
                i.rect(4, 4, 3, 3, rgb(0x9AD880));
            }
            i
        }
        "piston_side" => {
            let mut i = stone(r, mat("cobblestone"));
            let top = planks(&mut r.fork(1), oak.planks);
            for y in 0..4 {
                for x in 0..16 {
                    i.put(x, y, top.at(x, y));
                }
            }
            i.hline(0, 4, 16, rgb(0x5A5A5A));
            i.rect(6, 5, 4, 11, rgb(0x8A8A8A));
            i
        }
        "piston_bottom" => {
            let mut i = machine_side(r, mat("cobblestone"));
            i.rect(5, 5, 6, 6, rgb(0x6A6A6A));
            i
        }
        "piston_inner" => machine_side(r, rgb(0x6A6A6A)),
        "tnt_side" => tnt(r, "side"),
        "tnt_top" => tnt(r, "top"),
        "tnt_bottom" => tnt(r, "bottom"),
        "jukebox_side" | "note_block" => {
            let mut i = planks(r, rgb(0x6A4430));
            i.frame(0, 0, 16, 16, shade(rgb(0x6A4430), 0.6));
            if name == "note_block" {
                i.rect(6, 6, 4, 4, rgb(0x2A1A10));
            }
            i
        }
        "jukebox_top" => {
            let mut i = planks(r, rgb(0x6A4430));
            i.frame(0, 0, 16, 16, shade(rgb(0x6A4430), 0.6));
            i.rect(3, 7, 10, 2, rgb(0x1A1010));
            i
        }
        "spawner" => {
            let mut i = bars(rgb(0x2A3440));
            for x in 0..16 {
                i.put(x, 7, rgb(0x2A3440));
                i.put(x, 8, rgb(0x1A2028));
            }
            i
        }
        "beacon" => {
            let mut i = filled(16, 16, rgb(0x7AF0E0));
            i.bevel(0, 0, 16, 16, rgb(0xC8FFF8), rgb(0x3AA8A0), 2);
            i.rect(5, 5, 6, 6, rgb(0xF0FFFF));
            i
        }
        // Table d'enchantement (dessin original) : dessus en tissu pourpre bordé d'or sur un cadre
        // d'obsidienne, avec un diamant serti à chaque coin ; côtés : drapé pourpre à franges dorées.
        // Le modèle fait 12 px de haut : seules les lignes 4..16 des côtés sont visibles.
        "enchanting_table_top" => {
            let mut i = noise_tex(r, 16, 16, mat("obsidian"), 0.8, 2.0, 4);
            let cloth = rgb(0xA0242C);
            for y in 2..14 {
                for x in 2..14 {
                    let n = ((x * 7 + y * 13) % 5) as f32 * 0.03;
                    let edge = x == 2 || y == 2 || x == 13 || y == 13;
                    i.put(x, y, if edge { rgb(0xD8A93A) } else { shade(cloth, 0.9 + n) });
                }
            }
            // Motif central discret (losange de fil plus sombre).
            for k in 0..4 {
                for (x, y) in [(7 - k, 4 + k), (8 + k, 4 + k), (7 - k, 11 - k), (8 + k, 11 - k)] {
                    i.put(x, y, shade(cloth, 0.7));
                }
            }
            for (x, y) in [(0, 0), (13, 0), (0, 13), (13, 13)] {
                i.rect(x + 1, y + 1, 2, 2, rgb(0x5CEAD8));
                i.put(x + 1, y + 1, rgb(0xC8FFF8));
                i.put(x + 2, y + 2, rgb(0x1A7F7A));
            }
            i
        }
        "enchanting_table_side" | "enchanting_table_bottom" => {
            let mut i = noise_tex(r, 16, 16, mat("obsidian"), 0.8, 2.0, 4);
            if name.ends_with("side") {
                let cloth = rgb(0xA0242C);
                for y in 0..7 {
                    for x in 0..16 {
                        i.put(x, y, shade(cloth, if y == 6 { 0.75 } else { 0.92 + ((x + y) % 3) as f32 * 0.04 }));
                    }
                }
                i.hline(0, 7, 16, rgb(0xD8A93A));
                // Franges dorées pendantes.
                for x in (1..16).step_by(3) {
                    i.put(x, 8, rgb(0xB8892A));
                }
                // Reflets violacés dans l'obsidienne.
                for (x, y) in [(3, 11), (10, 13), (13, 10), (6, 14)] {
                    i.put(x, y, rgb(0x4A2A6A));
                }
            }
            i
        }
        "end_portal_frame_top" => {
            let mut i = speckled(r, rgb(0x5A7A6A), rgb(0x3A5A4A), 0.2);
            i.frame(0, 0, 16, 16, rgb(0x3A5048));
            i.rect(4, 4, 8, 8, rgb(0x2A4038));
            i
        }
        "end_portal_frame_side" => {
            let mut i = speckled(r, mat("end_stone"), rgb(0xB8BC80), 0.2);
            i.rect(0, 0, 16, 3, rgb(0x5A7A6A));
            i
        }
        "end_portal_frame_eye" => {
            let mut i = new_img(16, 16);
            i.rect(4, 4, 8, 8, rgb(0x1E6A50));
            i.rect(6, 6, 4, 4, rgb(0x4ADA9A));
            i.rect(7, 7, 2, 2, rgb(0x0A1A10));
            i
        }
        "end_rod" => {
            let mut i = new_img(16, 16);
            i.rect(0, 0, 2, 16, rgb(0xF4F0EA));
            i.vline(1, 0, 16, rgb(0xD8D0C8));
            i.rect(2, 0, 4, 1, rgb(0xB0A8A0));
            i.rect(2, 2, 4, 4, rgb(0xC8C0B8));
            i
        }
        "dragon_egg" => {
            let mut i = noise_tex(r, 16, 16, rgb(0x1A0A20), 0.7, 1.8, 4);
            for _ in 0..8 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0x6A3A8A));
            }
            i
        }
        "cobweb" => cobweb(r),
        "iron_bars" => bars(rgb(0x8A8A8A)),
        "chain" => chain(),
        "lantern" => lantern(false),
        "soul_lantern" => lantern(true),
        "ladder" => ladder(r, oak.planks),
        "rail" | "rail_corner" | "powered_rail" | "powered_rail_on" | "detector_rail" | "detector_rail_on" | "activator_rail"
        | "activator_rail_on" => rail(r, name, name.ends_with("_on")),
        "torch" => torch(oak.planks, rgb(0xF8C040), rgb(0xFFF4B0)),
        "soul_torch" => torch(oak.planks, rgb(0x40D8E0), rgb(0xC8FAFA)),
        "redstone_torch" => torch(oak.planks, rgb(0xF02010), rgb(0xFF9080)),
        "redstone_torch_off" => torch(oak.planks, rgb(0x6A1410), rgb(0x8A2A20)),
        "lever" => torch(rgb(0x6A5030), rgb(0x8A8A8A), rgb(0xB0B0B0)),
        "redstone_dust_dot" => redstone_dust("dot"),
        "redstone_dust_line0" => redstone_dust("line0"),
        "redstone_dust_line1" => redstone_dust("line1"),
        "redstone_dust_overlay" => redstone_dust("overlay"),
        "repeater" | "repeater_on" | "comparator" | "comparator_on" => {
            let on = name.ends_with("_on");
            let mut i = smooth(r, mat("smooth_stone"), true);
            let red = if on { rgb(0xF02010) } else { rgb(0x6A1410) };
            i.vline(7, 1, 14, red);
            i.vline(8, 1, 14, shade(red, 0.8));
            if name.starts_with("comparator") {
                i.hline(3, 4, 10, red);
            }
            i
        }
        "daylight_detector_top" | "daylight_detector_inverted_top" => {
            let inv = name.contains("inverted");
            let mut i = new_img(16, 16);
            for ty in 0..3 {
                for tx in 0..3 {
                    i.rect(1 + tx * 5, 1 + ty * 5, 4, 4, if inv { rgb(0x4A5A8A) } else { rgb(0xC8D8E8) });
                    i.frame(1 + tx * 5, 1 + ty * 5, 4, 4, rgb(0x5A4A3A));
                }
            }
            i.frame(0, 0, 16, 16, rgb(0x6A5030));
            i
        }
        "daylight_detector_side" => {
            let mut i = planks(r, oak.planks);
            i.rect(0, 0, 16, 10, CLEAR);
            i
        }
        "hopper_outside" | "hopper_inside" | "hopper_top" => {
            let base = rgb(0x4A4A4E);
            let mut i = metal_block(r, base);
            if name.ends_with("top") {
                i.rect(2, 2, 12, 12, rgb(0x1E1E22));
            }
            i
        }
        "cauldron_side" | "cauldron_top" | "cauldron_bottom" | "cauldron_inner" => {
            let base = rgb(0x4A4A4E);
            let mut i = metal_block(r, base);
            if name.ends_with("top") {
                i.rect(2, 2, 12, 12, CLEAR);
            }
            if name.ends_with("side") {
                i.rect(4, 12, 8, 4, CLEAR);
            }
            i
        }
        "brewing_stand" => {
            let mut i = new_img(16, 16);
            i.rect(7, 1, 2, 15, rgb(0xC8A040));
            i.hline(1, 4, 14, rgb(0x8A7A50));
            i.rect(1, 5, 3, 5, rgb(0xD0E8F0));
            i.rect(12, 5, 3, 5, rgb(0xD0E8F0));
            i
        }
        "brewing_stand_base" => smooth(r, rgb(0x6A6A6A), true),
        "anvil" | "anvil_top" | "chipped_anvil_top" | "damaged_anvil_top" => {
            let base = rgb(0x46464C);
            let mut i = metal_block(r, base);
            let cracks = match name {
                "chipped_anvil_top" => 2,
                "damaged_anvil_top" => 5,
                _ => 0,
            };
            crack(&mut i, r, rgb(0x1A1A1E), cracks);
            i
        }
        "grindstone_round" | "grindstone_side" | "grindstone_pivot" => {
            let mut i = speckled(r, rgb(0x8A8A8A), rgb(0x5A5A5A), 0.25);
            if name.ends_with("pivot") {
                i = planks(r, rgb(0x6A5030));
            }
            i
        }
        "stonecutter_top" | "stonecutter_side" | "stonecutter_bottom" => {
            let mut i = smooth(r, mat("smooth_stone"), true);
            if name.ends_with("side") {
                i.rect(0, 0, 16, 7, CLEAR);
                i.hline(0, 7, 16, shade(mat("smooth_stone"), 0.7));
            }
            if name.ends_with("top") {
                i.hline(1, 7, 14, rgb(0x3A3A3A));
            }
            i
        }
        "stonecutter_saw" => {
            let mut i = new_img(16, 16);
            for x in 0..16 {
                i.vline(x, 9, 7, rgb(0xB0B0B8));
                if x % 2 == 0 {
                    i.put(x, 8, rgb(0xD0D0D8));
                }
            }
            i
        }
        "bell_top" | "bell_side" | "bell_bottom" => metal_block(r, rgb(0xE8C040)),
        "campfire_log" => log_side(r, &oak),
        "scaffolding_top" | "scaffolding_side" | "scaffolding_bottom" => {
            let base = rgb(0xC8A860);
            let mut i = new_img(16, 16);
            i.frame(0, 0, 16, 16, base);
            i.frame(1, 1, 14, 14, shade(base, 0.8));
            if !name.ends_with("bottom") {
                i.line(2, 2, 13, 13, shade(base, 0.9));
            }
            if name.ends_with("top") {
                i.rect(0, 0, 16, 16, base);
                i.rect(2, 2, 12, 12, CLEAR);
                i.hline(2, 7, 12, base);
            }
            i
        }
        "composter_top" | "composter_side" | "composter_bottom" => {
            let mut i = planks(r, rgb(0x8A6A3A));
            i.frame(0, 0, 16, 16, rgb(0x5A4020));
            if name.ends_with("top") {
                i.rect(2, 2, 12, 12, CLEAR);
            }
            i
        }
        "composter_compost" => noise_tex(r, 16, 16, rgb(0x6A4A20), 0.7, 1.2, 5),
        "composter_ready" => {
            let mut i = noise_tex(r, 16, 16, rgb(0x6A4A20), 0.7, 1.2, 5);
            for _ in 0..12 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0xF0F0E8));
            }
            i
        }
        "lectern_top" | "lectern_sides" | "lectern_front" | "lectern_base" => {
            let mut i = planks(r, oak.planks);
            i.frame(0, 0, 16, 16, shade(oak.planks, 0.6));
            i
        }
        "loom_front" | "loom_side" | "loom_top" | "loom_bottom" => {
            let mut i = planks(r, rgb(0xC0A070));
            i.frame(0, 0, 16, 16, rgb(0x6A4A2A));
            if name.ends_with("front") {
                for x in (3..13).step_by(2) {
                    i.vline(x, 3, 10, rgb(0xE8E8E0));
                }
            }
            i
        }
        "cartography_table_top" => {
            let mut i = wood_top(r, rgb(0x6A4A30));
            i.rect(3, 3, 10, 10, rgb(0xE8E0C0));
            i.line(4, 10, 11, 5, rgb(0x6A8A4A));
            i
        }
        "cartography_table_side1" | "cartography_table_side2" | "cartography_table_side3" => {
            let mut i = planks(r, rgb(0x6A4A30));
            i.rect(3, 2, 10, 6, rgb(0xE8E0C0));
            i
        }
        "fletching_table_top" => {
            let mut i = wood_top(r, rgb(0xC8B080));
            i.line(3, 12, 12, 3, rgb(0x6A4A2A));
            i
        }
        "fletching_table_side" | "fletching_table_front" => {
            let mut i = planks(r, rgb(0xC8B080));
            i.rect(0, 0, 16, 3, rgb(0x7A5A3A));
            if name.ends_with("front") {
                i.line(4, 12, 11, 5, rgb(0xE8E8E8));
            }
            i
        }
        "smithing_table_top" | "smithing_table_bottom" => {
            let mut i = metal_block(r, rgb(0x3A3A44));
            if name.ends_with("bottom") {
                i = planks(r, rgb(0x5A3A2A));
            }
            i
        }
        "smithing_table_side" | "smithing_table_front" => {
            let mut i = planks(r, rgb(0x5A3A2A));
            i.rect(0, 0, 16, 4, rgb(0x3A3A44));
            i
        }
        "barrel_side" => {
            let mut i = new_img(16, 16);
            let base = rgb(0x7A5A34);
            let pal = ramp(base, 4, 0.7, 1.1);
            for x in 0..16 {
                for y in 0..16 {
                    i.put(x, y, pal[if x % 4 == 0 { 0 } else { r.range(1, 4) as usize }]);
                }
            }
            for y in [2, 13] {
                i.hline(0, y, 16, rgb(0x4A4A4E));
            }
            i
        }
        "barrel_top" | "barrel_bottom" | "barrel_top_open" => {
            let base = rgb(0x7A5A34);
            let mut i = planks(r, base);
            i.frame(0, 0, 16, 16, rgb(0x4A4A4E));
            if name.ends_with("open") {
                i.rect(2, 2, 12, 12, rgb(0x2A1A10));
            } else {
                i.rect(6, 6, 4, 2, rgb(0x4A4A4E));
            }
            i
        }
        "beehive_end" | "beehive_side" | "beehive_front" | "beehive_front_honey" => {
            let mut i = planks(r, rgb(0xC8A060));
            if name.contains("front") {
                i.rect(5, 8, 6, 4, rgb(0x2A1A10));
                if name.ends_with("honey") {
                    i.rect(5, 12, 6, 2, mat("honey"));
                }
            }
            i
        }
        "bee_nest_top" | "bee_nest_bottom" | "bee_nest_side" | "bee_nest_front" | "bee_nest_front_honey" => {
            let base = rgb(0xD8B050);
            let mut i = noise_tex(r, 16, 16, base, 0.8, 1.1, 4);
            for y in (0..16).step_by(4) {
                i.hline(0, y, 16, shade(base, 0.7));
            }
            if name.contains("front") {
                i.rect(5, 6, 6, 4, rgb(0x2A1A10));
                if name.ends_with("honey") {
                    i.rect(5, 10, 6, 2, mat("honey"));
                }
            }
            i
        }
        "respawn_anchor_top" | "respawn_anchor_top_off" => {
            let mut i = noise_tex(r, 16, 16, mat("obsidian"), 0.8, 2.0, 4);
            i.rect(3, 3, 10, 10, if name.ends_with("off") { rgb(0x2A1A3A) } else { rgb(0x9A40F0) });
            i
        }
        "respawn_anchor_bottom" => noise_tex(r, 16, 16, mat("obsidian"), 0.8, 2.0, 4),
        "lodestone_top" | "lodestone_side" => {
            let mut i = chiseled(r, rgb(0x8A8A90));
            if name.ends_with("side") {
                i.rect(0, 0, 16, 3, rgb(0x4A4A50));
            }
            i
        }
        "target_top" | "target_side" => {
            let mut i = noise_tex(r, 16, 16, rgb(0xE8DCC8), 0.9, 1.05, 3);
            for (rad, c) in [(7.0, rgb(0xC82A2A)), (5.0, rgb(0xE8DCC8)), (3.0, rgb(0xC82A2A)), (1.2, rgb(0xE8DCC8))] {
                i.disc(8.0, 8.0, rad, c);
            }
            i
        }
        "conduit" => {
            let mut i = noise_tex(r, 16, 16, rgb(0x8A7A5A), 0.8, 1.15, 4);
            i.frame(0, 0, 16, 16, rgb(0x5A4A30));
            i
        }
        "jigsaw_top" | "jigsaw_bottom" | "jigsaw_side" | "jigsaw_lock" => {
            let mut i = metal_block(r, rgb(0x5A4A6A));
            i.rect(5, 5, 6, 6, rgb(0x2A2030));
            i
        }
        "structure_block" | "structure_block_corner" | "structure_block_data" | "structure_block_load" | "structure_block_save" => {
            let mut i = metal_block(r, rgb(0x5A4A6A));
            let c = match name {
                "structure_block_corner" => rgb(0xE8E8E8),
                "structure_block_data" => rgb(0x40C0F0),
                "structure_block_load" => rgb(0x40E060),
                "structure_block_save" => rgb(0xF0C040),
                _ => rgb(0xB080F0),
            };
            i.rect(5, 5, 6, 6, c);
            i
        }
        "debug" | "debug2" => {
            let mut i = new_img(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    i.put(x, y, if (x / 4 + y / 4) % 2 == 0 { rgb(0x3A3AE8) } else { rgb(0xE8E83A) });
                }
            }
            i
        }
        "cake_top" | "cake_side" | "cake_bottom" | "cake_inner" => {
            let cream = rgb(0xF4F0E8);
            let sponge = rgb(0xC88A4A);
            let mut i =
                if name.ends_with("top") { noise_tex(r, 16, 16, cream, 0.94, 1.03, 3) } else { noise_tex(r, 16, 16, sponge, 0.85, 1.1, 4) };
            if name.ends_with("top") {
                for _ in 0..5 {
                    i.put(r.range(2, 14), r.range(2, 14), rgb(0xD02020));
                }
            }
            if name.ends_with("side") {
                i.rect(0, 0, 16, 4, cream);
                for x in (1..16).step_by(3) {
                    i.vline(x, 4, 2, cream);
                }
            }
            i
        }
        "flower_pot" => {
            let base = rgb(0x8A4A30);
            let mut i = noise_tex(r, 16, 16, base, 0.82, 1.12, 4);
            i.hline(0, 0, 16, shade(base, 1.2));
            i
        }
        "item_frame" => planks(r, rgb(0x8A6A40)),
        "dried_kelp_top" | "dried_kelp_bottom" | "dried_kelp_side" => {
            let base = rgb(0x3A4A26);
            let mut i = noise_tex(r, 16, 16, base, 0.75, 1.2, 4);
            if name.ends_with("side") {
                for y in (2..16).step_by(5) {
                    i.hline(0, y, 16, rgb(0x2A3418));
                }
            } else {
                i.frame(0, 0, 16, 16, rgb(0x2A3418));
                i.frame(3, 3, 10, 10, shade(base, 1.2));
            }
            i
        }
        "sea_pickle" => {
            let base = rgb(0x6A8A2A);
            let mut i = noise_tex(r, 16, 16, base, 0.8, 1.2, 4);
            for y in (0..16).step_by(4) {
                i.hline(0, y, 16, shade(base, 1.3));
            }
            i
        }
        "turtle_egg" | "turtle_egg_slightly_cracked" | "turtle_egg_very_cracked" => {
            let base = rgb(0xE8E0C8);
            let mut i = noise_tex(r, 16, 16, base, 0.92, 1.04, 3);
            for _ in 0..10 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0x6A9A5A));
            }
            let n = if name.contains("very") {
                4
            } else if name.contains("slightly") {
                2
            } else {
                0
            };
            crack(&mut i, r, rgb(0x5A5040), n);
            i
        }
        "mushroom_stem" => {
            let base = mat("mushroom_stem");
            let mut i = noise_tex(r, 16, 16, base, 0.88, 1.05, 3);
            for x in (0..16).step_by(3) {
                i.vline(x, r.range(0, 8), r.range(4, 9), shade(base, 0.85));
            }
            i
        }
        "mushroom_block_inside" => noise_tex(r, 16, 16, rgb(0xD8C8A8), 0.9, 1.05, 3),
        "red_mushroom_block" | "brown_mushroom_block" => {
            let red = name.starts_with("red");
            let base = mat(if red { "red_mushroom" } else { "brown_mushroom" });
            let mut i = noise_tex(r, 16, 16, base, 0.85, 1.1, 4);
            if red {
                for (x, y, s) in [(2, 2, 3), (10, 4, 4), (4, 10, 4), (12, 12, 2)] {
                    i.rect(x, y, s, s, rgb(0xF0ECE0));
                }
            }
            i
        }
        "red_mushroom" => mushroom_plant(r, mat("red_mushroom"), rgb(0xF4ECE4), true),
        "brown_mushroom" => mushroom_plant(r, mat("brown_mushroom"), rgb(0xC8A080), false),
        "crimson_fungus" => fungus(r, rgb(0xC0262A), rgb(0xF0A040)),
        "warped_fungus" => fungus(r, rgb(0x16A094), rgb(0xF08030)),
        "crimson_roots" | "crimson_roots_pot" => roots(r, rgb(0xA0202A)),
        "warped_roots" | "warped_roots_pot" => roots(r, rgb(0x14A090)),
        "nether_sprouts" => blades(r, rgb(0x14A090), 9, 2, 6, false),
        "weeping_vines" | "weeping_vines_plant" => hanging_vines(r, rgb(0xA0202A), false),
        "twisting_vines" | "twisting_vines_plant" => hanging_vines(r, rgb(0x14A090), true),
        "nether_wart_block" => noise_tex(r, 16, 16, mat("nether_wart"), 0.7, 1.3, 5),
        "warped_wart_block" => noise_tex(r, 16, 16, mat("warped_wart"), 0.7, 1.3, 5),
        "ancient_debris_side" => {
            let base = mat("ancient_debris");
            let mut i = new_img(16, 16);
            let pal = ramp(base, 4, 0.7, 1.2);
            for y in 0..16 {
                for x in 0..16 {
                    let ring = ((x - 8i32).abs() + (y % 8)) % 4;
                    i.put(x, y, pal[((ring as f32 * 0.6 + r.f() * 1.6) as usize).min(3)]);
                }
            }
            i.hline(0, 7, 16, shade(base, 0.55));
            i
        }
        "ancient_debris_top" => {
            let base = mat("ancient_debris");
            let mut i = log_top(r, base, shade(base, 1.2), None);
            i.rect(6, 6, 4, 4, shade(base, 0.5));
            i
        }
        "netherite_block" => {
            let base = mat("netherite");
            let mut i = metal_block(r, base);
            i.frame(4, 4, 8, 8, shade(base, 0.7));
            i
        }
        "iron_block" => metal_block(r, mat("iron")),
        "gold_block" => metal_block(r, mat("gold")),
        "diamond_block" => gem_block(r, mat("diamond")),
        "emerald_block" => gem_block(r, mat("emerald")),
        "lapis_block" => {
            let mut i = noise_tex(r, 16, 16, mat("lapis"), 0.75, 1.25, 5);
            for _ in 0..6 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0xE8C860));
            }
            i.bevel(0, 0, 16, 16, shade(mat("lapis"), 1.3), shade(mat("lapis"), 0.6), 1);
            i
        }
        "redstone_block" => {
            let base = mat("redstone");
            let mut i = noise_tex(r, 16, 16, base, 0.75, 1.2, 4);
            for k in (0..16).step_by(4) {
                i.hline(0, k, 16, shade(base, 0.55));
                i.vline(k, 0, 16, shade(base, 0.55));
            }
            for _ in 0..6 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0xFF6050));
            }
            i
        }
        "coal_block" => {
            let mut i = noise_tex(r, 16, 16, mat("coal"), 0.7, 1.6, 4);
            for _ in 0..8 {
                i.put(r.range(0, 16), r.range(0, 16), rgb(0x5A5A60));
            }
            i
        }
        "quartz_ore" | "nether_quartz_ore" => {
            let b = stone(&mut r.fork(1), mat("netherrack"));
            ore(r, b, mat("quartz"), 5)
        }
        "nether_gold_ore" => {
            let b = stone(&mut r.fork(1), mat("netherrack"));
            ore(r, b, rgb(0xFCE14B), 6)
        }
        "water_overlay" => {
            let mut i = noise_tex(r, 16, 16, gray(200), 0.85, 1.1, 4);
            map_px(&mut i, |_, _, c| alpha(c, 170));
            i
        }
        "grass" => blades(r, gray(160), 14, 5, 14, false),
        "fern" => fern(r, gray(150)),
        "tall_grass_bottom" => blades(r, gray(155), 16, 12, 16, false),
        "tall_grass_top" => blades(r, gray(165), 12, 4, 12, false),
        "large_fern_bottom" => fern(r, gray(145)),
        "large_fern_top" => fern(r, gray(155)),
        "dead_bush" => {
            let mut i = new_img(16, 16);
            let c = rgb(0x8A6030);
            i.line(8, 15, 8, 9, c);
            for (x1, y1) in [(3, 4), (13, 5), (5, 9), (12, 10), (8, 2)] {
                i.line(8, 11, x1, y1, if r.chance(0.5) { c } else { shade(c, 0.8) });
            }
            i
        }
        "vine" => vine(r),
        "lily_pad" => lily_pad(r),
        "sugar_cane" => {
            let mut i = new_img(16, 16);
            for x in [3, 8, 12] {
                for y in 0..16 {
                    let joint = (y + x) % 6 == 0;
                    i.put(x, y, if joint { gray(210) } else { gray(165) });
                    i.put(x + 1, y, if joint { gray(150) } else { gray(130) });
                }
                i.put(x - 1, (x * 3) % 16, gray(180));
            }
            i
        }
        "bamboo_stalk" => bamboo_stalk(r),
        "bamboo_large_leaves" | "bamboo_small_leaves" | "bamboo_singleleaf" => {
            let mut i = new_img(16, 16);
            let c = rgb(0x5A9A1E);
            let n = if name.contains("large") { 5 } else { 3 };
            for _ in 0..n {
                let (x, y) = (r.range(0, 10), r.range(0, 14));
                i.line(x, y, x + 6, y + 2, c);
                i.line(x + 1, y + 1, x + 5, y + 2, shade(c, 0.8));
            }
            i
        }
        "bamboo_stage0" => {
            let mut i = new_img(16, 16);
            i.vline(7, 6, 10, rgb(0x5E9A1E));
            i.line(7, 8, 3, 5, rgb(0x6AAA2A));
            i.line(8, 7, 12, 4, rgb(0x6AAA2A));
            i
        }
        "kelp" | "kelp_plant" => {
            let mut i = new_img(16, 16);
            let c = rgb(0x4A8A2A);
            for x in [5, 10] {
                for y in 0..16 {
                    i.put(x + ((y / 3) % 2), y, c);
                    if y % 4 == 1 {
                        i.hline(x - 2, y, 2, shade(c, 1.2));
                    }
                }
            }
            i
        }
        "seagrass" | "tall_seagrass_bottom" | "tall_seagrass_top" => blades(r, rgb(0x3A8A2A), 12, 6, 16, false),
        "chorus_plant" => noise_tex(r, 16, 16, rgb(0x5A3A5A), 0.8, 1.2, 4),
        "chorus_flower" | "chorus_flower_dead" => {
            let base = if name.ends_with("dead") { rgb(0x6A5A6A) } else { rgb(0xA87AA8) };
            let mut i = noise_tex(r, 16, 16, base, 0.8, 1.2, 4);
            i.frame(0, 0, 16, 16, shade(base, 0.6));
            i
        }
        "attached_melon_stem" | "attached_pumpkin_stem" => {
            let mut i = new_img(16, 16);
            for x in 0..12 {
                i.put(x, 8 + (x as f32 / 3.0).sin() as i32, gray(170));
            }
            i.line(11, 8, 15, 4, gray(150));
            i
        }
        "melon_stem" | "pumpkin_stem" => {
            let mut i = new_img(16, 16);
            for y in 0..16 {
                i.put(7 + ((y / 4) % 2), y, gray(170));
            }
            for y in [4, 9, 13] {
                i.hline(4, y, 3, gray(150));
                i.hline(9, y + 1, 3, gray(150));
            }
            i
        }
        "tripwire" => {
            let mut i = new_img(16, 16);
            for y in [1, 2, 7, 8] {
                i.hline(0, y, 16, [220, 220, 220, 255]);
            }
            i
        }
        "tripwire_hook" => {
            let mut i = planks(r, oak.planks);
            i.rect(0, 0, 6, 6, rgb(0x9A9A9A));
            i.rect(1, 1, 4, 4, CLEAR);
            i
        }
        "shulker_box" => shulker(r, rgb(0x8A5E8A)),
        _ => return None,
    })
}

fn shulker(r: &mut Rng, c: C) -> RgbaImage {
    let mut i = noise_tex(r, 16, 16, c, 0.85, 1.1, 4);
    i.bevel(0, 0, 16, 16, shade(c, 1.2), shade(c, 0.6), 1);
    i.hline(1, 7, 14, shade(c, 0.6));
    i
}

// =====================================================================================
// Familles reconnues par motif
// =====================================================================================

fn family(name: &str, r: &mut Rng) -> Option<(RgbaImage, &'static str)> {
    // Étapes de casse.
    if let Some(n) = name.strip_prefix("destroy_stage_").and_then(|s| s.parse::<u32>().ok()) {
        return Some((destroy_stage(n.min(9)), "destroy"));
    }
    // Couleurs de teinture.
    if let Some((d, rest)) = palette::split_dye(name) {
        let img = match rest {
            _ if palette::flower(name).is_some() => None,
            "wool" | "carpet" => Some(wool(r, palette::wool(d))),
            "concrete" => Some(concrete(r, palette::concrete(d))),
            "concrete_powder" => Some(powder(r, palette::concrete(d))),
            "terracotta" => Some(terracotta(r, palette::terracotta(d))),
            "glazed_terracotta" => Some(glazed(r, palette::concrete(d))),
            "stained_glass" => {
                let c = palette::dye(d);
                Some(glass(r, shade(c, 0.85), alpha(c, 110)))
            }
            "stained_glass_pane_top" => Some(filled(16, 16, alpha(shade(palette::dye(d), 0.9), 200))),
            "shulker_box" => Some(shulker(r, palette::dye(d))),
            "bed" | "banner" => Some(wool(r, palette::wool(d))),
            _ => None,
        };
        if let Some(img) = img {
            return Some((img, "dye"));
        }
    }
    // Essences de bois.
    if let Some(w) = name.strip_prefix("stripped_").and_then(palette::split_wood) {
        let (w, rest) = w;
        let img = match rest {
            "log" | "stem" | "wood" | "hyphae" => Some(stripped_side(r, w.inner)),
            "log_top" | "stem_top" => Some(log_top(r, shade(w.inner, 0.85), w.inner, None)),
            _ => None,
        };
        if let Some(img) = img {
            return Some((img, "wood"));
        }
    }
    if let Some((w, rest)) = palette::split_wood(name) {
        let holes = matches!(w.name, "oak" | "jungle" | "acacia" | "crimson" | "warped");
        let img = match rest {
            "planks" => Some(planks(r, w.planks)),
            "log" | "stem" | "wood" | "hyphae" => Some(log_side(r, &w)),
            "log_top" | "stem_top" => Some(log_top(r, w.bark, w.inner, w.nether.then_some(w.accent))),
            "leaves" => Some(leaves(r, gray(140), 0.24)),
            "sapling" => Some(sapling(r, &w)),
            "door_top" => Some(door(r, w.planks, true, holes, false)),
            "door_bottom" => Some(door(r, w.planks, false, false, false)),
            "trapdoor" => Some(trapdoor(r, w.planks, holes, false)),
            "sign" | "wall_sign" | "fence" | "fence_gate" | "slab" | "stairs" | "button" | "pressure_plate" => Some(planks(r, w.planks)),
            _ => None,
        };
        if let Some(img) = img {
            return Some((img, "wood"));
        }
    }
    match name {
        "iron_door_top" => return Some((door(r, mat("iron"), true, true, true), "metal")),
        "iron_door_bottom" => return Some((door(r, mat("iron"), false, false, true), "metal")),
        "iron_trapdoor" => return Some((trapdoor(r, mat("iron"), true, true), "metal")),
        _ => {}
    }
    // Minerais.
    if let Some(m) = name.strip_suffix("_ore") {
        let spot = palette::ore_color(m).unwrap_or_else(|| hashed_color(m));
        let base = if m.starts_with("nether") { stone(&mut r.fork(1), mat("netherrack")) } else { stone(&mut r.fork(1), mat("stone")) };
        let n = r.range(4, 6);
        return Some((ore(r, base, spot, n), "ore"));
    }
    // Stades de culture.
    if let Some(pos) = name.rfind("_stage") {
        let (kind, rest) = (&name[..pos], &name[pos + 6..]);
        if let Ok(stage) = rest.parse::<i32>() {
            let max = match kind {
                "wheat" => 7,
                "nether_wart" | "cocoa" => 2,
                "bamboo" => 0,
                _ => 3,
            };
            return Some((crop(r, kind, stage.min(max), max), "crop"));
        }
    }
    // Fleurs (y compris doubles plantes haut/bas).
    let flower_base = name.strip_suffix("_top").or_else(|| name.strip_suffix("_bottom")).unwrap_or(name);
    if palette::flower(flower_base).is_some() && !flower_base.ends_with("fungus") && !flower_base.ends_with("mushroom") {
        let img = if name.ends_with("_bottom") {
            let mut i = blades(r, rgb(0x3C7A2A), 6, 10, 16, false);
            leaf_pair(&mut i, 8, 10, rgb(0x4E9A36));
            i
        } else if flower_base == "sunflower" {
            sunflower(r, name)
        } else {
            flower(r, flower_base)
        };
        return Some((img, "flower"));
    }
    if let Some(s) = name.strip_prefix("sunflower_") {
        return Some((sunflower(r, s), "flower"));
    }
    // Coraux.
    let (dead, coral) = match name.strip_prefix("dead_") {
        Some(rest) => (true, rest),
        None => (false, name),
    };
    if let Some((kind, rest)) = coral.split_once("_coral") {
        if let Some(mut c) = coral_color(kind) {
            if dead {
                c = to_gray(shade(c, 0.9));
            }
            let img = match rest {
                "" => coral_plant(r, c, false),
                "_fan" | "_wall_fan" => coral_plant(r, c, true),
                "_block" => coral_block(r, c),
                _ => return None,
            };
            return Some((img, "coral"));
        }
    }
    // Blocs de commande.
    for prefix in ["chain_command_block_", "repeating_command_block_", "command_block_"] {
        if let Some(face) = name.strip_prefix(prefix) {
            let base = match prefix {
                "chain_command_block_" => rgb(0x5AA88A),
                "repeating_command_block_" => rgb(0x6A4AB0),
                _ => rgb(0xB08A6A),
            };
            return Some((command_block(r, base, face), "machine"));
        }
    }
    if let Some(n) = name.strip_prefix("respawn_anchor_side") {
        let lvl = n.parse::<i32>().unwrap_or(0);
        let mut i = noise_tex(r, 16, 16, mat("obsidian"), 0.8, 2.0, 4);
        for k in 0..4 {
            i.rect(2 + k * 3, 12, 2, 2, if k < lvl { rgb(0xF0A040) } else { rgb(0x2A2030) });
        }
        return Some((i, "machine"));
    }
    if name.ends_with("_shulker_box") || name.ends_with("_bed") {
        return Some((shulker(r, hashed_color(name)), "dye"));
    }
    None
}

fn sunflower(r: &mut Rng, part: &str) -> RgbaImage {
    let (petal, center) = palette::flower("sunflower").unwrap_or((WHITE, BLACK));
    match part.rsplit('_').next().unwrap_or(part) {
        "front" => {
            let mut i = new_img(16, 16);
            i.disc(8.0, 8.0, 7.5, petal);
            i.disc(8.0, 8.0, 4.5, center);
            for _ in 0..8 {
                i.put(r.range(5, 11), r.range(5, 11), shade(center, 1.3));
            }
            i
        }
        "back" => {
            let mut i = new_img(16, 16);
            i.disc(8.0, 8.0, 7.5, shade(petal, 0.85));
            i.disc(8.0, 8.0, 4.5, rgb(0x5A8A2A));
            i
        }
        "top" => {
            let mut i = new_img(16, 16);
            stem(&mut i, r, 8, 0, rgb(0x3C7A2A));
            leaf_pair(&mut i, 8, 8, rgb(0x4E9A36));
            i
        }
        _ => {
            let mut i = new_img(16, 16);
            stem(&mut i, r, 8, 0, rgb(0x3C7A2A));
            leaf_pair(&mut i, 8, 6, rgb(0x4E9A36));
            leaf_pair(&mut i, 8, 12, rgb(0x4E9A36));
            i
        }
    }
}

/// Couleur stable dérivée du nom (repli).
pub fn hashed_color(name: &str) -> C {
    let h = hash_name(name);
    let hue = (h % 360) as f32;
    let (s, v) = (0.35 + ((h >> 16) % 30) as f32 / 100.0, 0.5 + ((h >> 24) % 30) as f32 / 100.0);
    hsv(hue, s, v)
}

pub fn hsv(h: f32, s: f32, v: f32) -> C {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8, 255]
}

/// Variation d'une face (dessus/dessous/côté...) dérivée de la texture de base.
fn face_variant(mut img: RgbaImage, suf: &str, r: &mut Rng) -> RgbaImage {
    let avg = average(&img);
    match suf {
        "_top" | "_end" => img.frame(0, 0, 16, 16, shade(avg, 0.75)),
        "_bottom" => map_px(&mut img, |_, _, c| if c[3] == 0 { c } else { shade(c, 0.88) }),
        "_front" => {
            img.rect(4, 4, 8, 8, shade(avg, 0.45));
            img.frame(3, 3, 10, 10, shade(avg, 0.7));
        }
        "_on" | "_lit" => {
            for _ in 0..8 {
                img.put(r.range(1, 15), r.range(1, 15), rgb(0xF8D060));
            }
        }
        "_inner" | "_inside" => map_px(&mut img, |_, _, c| if c[3] == 0 { c } else { shade(c, 0.7) }),
        "_open" => img.rect(3, 3, 10, 10, shade(avg, 0.35)),
        _ => {}
    }
    img
}

pub fn average(img: &RgbaImage) -> C {
    let (mut s, mut n) = ([0u64; 3], 0u64);
    for p in img.pixels() {
        if p[3] > 0 {
            for k in 0..3 {
                s[k] += p[k] as u64;
            }
            n += 1;
        }
    }
    if n == 0 {
        return gray(128);
    }
    [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8, 255]
}

/// Repli : matériau deviné depuis les mots du nom.
fn generic(name: &str, r: &mut Rng) -> RgbaImage {
    let has = |w: &str| name.split('_').any(|t| t == w) || name.contains(w);
    if has("glass") {
        return glass(r, rgb(0xD8E8EC), CLEAR);
    }
    if has("brick") {
        return bricks(r, mat("bricks"), rgb(0xB8AFA4), 8, 4);
    }
    if has("planks") || has("wood") || has("wooden") {
        return planks(r, palette::WOODS[0].planks);
    }
    if has("leaves") {
        return leaves(r, gray(140), 0.24);
    }
    if has("iron") || has("metal") || has("anvil") {
        return metal_block(r, rgb(0x9A9A9E));
    }
    if has("nether") {
        return stone(r, mat("netherrack"));
    }
    if has("quartz") {
        return smooth(r, mat("quartz"), true);
    }
    if has("sand") {
        return sand(r, mat("sand"));
    }
    if has("dirt") || has("soil") {
        return dirt(r, mat("dirt"));
    }
    if has("stone") || has("rock") || has("cobble") {
        return stone(r, mat("stone"));
    }
    // Teinte stable dérivée du nom, panneau biseauté.
    let c = hashed_color(name);
    let mut img = noise_tex(r, 16, 16, c, 0.82, 1.12, 4);
    img.bevel(0, 0, 16, 16, shade(c, 1.15), shade(c, 0.65), 1);
    img
}

/// Liste indicative des textures de blocs vanilla 1.16.5 (hors couleurs/essences générées
/// par familles) : utilisée pour les aperçus et les tests de couverture.
pub fn known_names() -> Vec<String> {
    let mut v: Vec<String> = KNOWN.iter().map(|s| s.to_string()).collect();
    for d in palette::DYES {
        for s in [
            "wool",
            "concrete",
            "concrete_powder",
            "terracotta",
            "glazed_terracotta",
            "stained_glass",
            "stained_glass_pane_top",
            "shulker_box",
        ] {
            v.push(format!("{d}_{s}"));
        }
    }
    for w in palette::WOODS {
        let (log, wood) = if w.nether { ("stem", "hyphae") } else { ("log", "wood") };
        let _ = wood;
        v.push(format!("{}_planks", w.name));
        v.push(format!("{}_{log}", w.name));
        v.push(format!("{}_{log}_top", w.name));
        v.push(format!("stripped_{}_{log}", w.name));
        v.push(format!("stripped_{}_{log}_top", w.name));
        v.push(format!("{}_door_top", w.name));
        v.push(format!("{}_door_bottom", w.name));
        v.push(format!("{}_trapdoor", w.name));
        if !w.nether {
            v.push(format!("{}_leaves", w.name));
            v.push(format!("{}_sapling", w.name));
        }
    }
    for i in 0..10 {
        v.push(format!("destroy_stage_{i}"));
    }
    for i in 0..8 {
        v.push(format!("wheat_stage{i}"));
    }
    for c in ["carrots", "potatoes", "beetroots", "sweet_berry_bush"] {
        for i in 0..4 {
            v.push(format!("{c}_stage{i}"));
        }
    }
    for c in ["nether_wart", "cocoa"] {
        for i in 0..3 {
            v.push(format!("{c}_stage{i}"));
        }
    }
    for k in ["tube", "brain", "bubble", "fire", "horn"] {
        for s in ["_coral", "_coral_block", "_coral_fan"] {
            v.push(format!("{k}{s}"));
            v.push(format!("dead_{k}{s}"));
        }
    }
    for p in ["command_block", "chain_command_block", "repeating_command_block"] {
        for f in ["front", "back", "side", "conditional"] {
            v.push(format!("{p}_{f}"));
        }
    }
    for i in 0..5 {
        v.push(format!("respawn_anchor_side{i}"));
    }
    for i in 0..4 {
        v.push(format!("frosted_ice_{i}"));
    }
    v.sort();
    v.dedup();
    v
}

const KNOWN: &[&str] = &[
    "activator_rail",
    "activator_rail_on",
    "allium",
    "ancient_debris_side",
    "ancient_debris_top",
    "andesite",
    "anvil",
    "anvil_top",
    "attached_melon_stem",
    "attached_pumpkin_stem",
    "azure_bluet",
    "bamboo_large_leaves",
    "bamboo_singleleaf",
    "bamboo_small_leaves",
    "bamboo_stage0",
    "bamboo_stalk",
    "barrel_bottom",
    "barrel_side",
    "barrel_top",
    "barrel_top_open",
    "basalt_side",
    "basalt_top",
    "beacon",
    "bedrock",
    "bee_nest_bottom",
    "bee_nest_front",
    "bee_nest_front_honey",
    "bee_nest_side",
    "bee_nest_top",
    "beehive_end",
    "beehive_front",
    "beehive_front_honey",
    "beehive_side",
    "bell_bottom",
    "bell_side",
    "bell_top",
    "blackstone",
    "blackstone_top",
    "blast_furnace_front",
    "blast_furnace_front_on",
    "blast_furnace_side",
    "blast_furnace_top",
    "blue_ice",
    "blue_orchid",
    "bone_block_side",
    "bone_block_top",
    "bookshelf",
    "brewing_stand",
    "brewing_stand_base",
    "bricks",
    "brown_mushroom",
    "brown_mushroom_block",
    "cactus_bottom",
    "cactus_side",
    "cactus_top",
    "cake_bottom",
    "cake_inner",
    "cake_side",
    "cake_top",
    "campfire_fire",
    "campfire_log",
    "campfire_log_lit",
    "cartography_table_side1",
    "cartography_table_side2",
    "cartography_table_side3",
    "cartography_table_top",
    "carved_pumpkin",
    "cauldron_bottom",
    "cauldron_inner",
    "cauldron_side",
    "cauldron_top",
    "chain",
    "chipped_anvil_top",
    "chiseled_nether_bricks",
    "chiseled_polished_blackstone",
    "chiseled_quartz_block",
    "chiseled_quartz_block_top",
    "chiseled_red_sandstone",
    "chiseled_sandstone",
    "chiseled_stone_bricks",
    "chorus_flower",
    "chorus_flower_dead",
    "chorus_plant",
    "clay",
    "coal_block",
    "coal_ore",
    "coarse_dirt",
    "cobblestone",
    "cobweb",
    "comparator",
    "comparator_on",
    "composter_bottom",
    "composter_compost",
    "composter_ready",
    "composter_side",
    "composter_top",
    "conduit",
    "cornflower",
    "cracked_nether_bricks",
    "cracked_polished_blackstone_bricks",
    "cracked_stone_bricks",
    "crafting_table_front",
    "crafting_table_side",
    "crafting_table_top",
    "crimson_fungus",
    "crimson_nylium",
    "crimson_nylium_side",
    "crimson_roots",
    "crimson_roots_pot",
    "crying_obsidian",
    "cut_red_sandstone",
    "cut_sandstone",
    "dandelion",
    "dark_prismarine",
    "daylight_detector_inverted_top",
    "daylight_detector_side",
    "daylight_detector_top",
    "dead_bush",
    "debug",
    "debug2",
    "detector_rail",
    "detector_rail_on",
    "diamond_block",
    "diamond_ore",
    "diorite",
    "dirt",
    "dispenser_front",
    "dispenser_front_vertical",
    "dragon_egg",
    "dried_kelp_bottom",
    "dried_kelp_side",
    "dried_kelp_top",
    "dropper_front",
    "dropper_front_vertical",
    "emerald_block",
    "emerald_ore",
    "enchanting_table_bottom",
    "enchanting_table_side",
    "enchanting_table_top",
    "end_portal_frame_eye",
    "end_portal_frame_side",
    "end_portal_frame_top",
    "end_rod",
    "end_stone",
    "end_stone_bricks",
    "farmland",
    "farmland_moist",
    "fern",
    "fire_0",
    "fire_1",
    "fletching_table_front",
    "fletching_table_side",
    "fletching_table_top",
    "flower_pot",
    "furnace_front",
    "furnace_front_on",
    "furnace_side",
    "furnace_top",
    "gilded_blackstone",
    "glass",
    "glass_pane_top",
    "glowstone",
    "gold_block",
    "gold_ore",
    "granite",
    "grass",
    "grass_block_side",
    "grass_block_side_overlay",
    "grass_block_snow",
    "grass_block_top",
    "grass_path_side",
    "grass_path_top",
    "gravel",
    "grindstone_pivot",
    "grindstone_round",
    "grindstone_side",
    "hay_block_side",
    "hay_block_top",
    "honey_block_bottom",
    "honey_block_side",
    "honey_block_top",
    "honeycomb_block",
    "hopper_inside",
    "hopper_outside",
    "hopper_top",
    "ice",
    "iron_bars",
    "iron_block",
    "iron_door_bottom",
    "iron_door_top",
    "iron_ore",
    "iron_trapdoor",
    "item_frame",
    "jack_o_lantern",
    "jigsaw_bottom",
    "jigsaw_lock",
    "jigsaw_side",
    "jigsaw_top",
    "jukebox_side",
    "jukebox_top",
    "kelp",
    "kelp_plant",
    "ladder",
    "lantern",
    "lapis_block",
    "lapis_ore",
    "large_fern_bottom",
    "large_fern_top",
    "lava_flow",
    "lava_still",
    "lectern_base",
    "lectern_front",
    "lectern_sides",
    "lectern_top",
    "lever",
    "lilac_bottom",
    "lilac_top",
    "lily_of_the_valley",
    "lily_pad",
    "lodestone_side",
    "lodestone_top",
    "loom_bottom",
    "loom_front",
    "loom_side",
    "loom_top",
    "magma",
    "melon_side",
    "melon_stem",
    "melon_top",
    "mossy_cobblestone",
    "mossy_stone_bricks",
    "mushroom_block_inside",
    "mushroom_stem",
    "mycelium_side",
    "mycelium_top",
    "nether_bricks",
    "nether_gold_ore",
    "nether_portal",
    "nether_quartz_ore",
    "nether_sprouts",
    "nether_wart_block",
    "netherite_block",
    "netherrack",
    "note_block",
    "observer_back",
    "observer_back_on",
    "observer_front",
    "observer_side",
    "observer_top",
    "obsidian",
    "orange_tulip",
    "oxeye_daisy",
    "packed_ice",
    "peony_bottom",
    "peony_top",
    "pink_tulip",
    "piston_bottom",
    "piston_inner",
    "piston_side",
    "piston_top",
    "piston_top_sticky",
    "podzol_side",
    "podzol_top",
    "polished_andesite",
    "polished_basalt_side",
    "polished_basalt_top",
    "polished_blackstone",
    "polished_blackstone_bricks",
    "polished_diorite",
    "polished_granite",
    "poppy",
    "powered_rail",
    "powered_rail_on",
    "prismarine",
    "prismarine_bricks",
    "pumpkin_side",
    "pumpkin_stem",
    "pumpkin_top",
    "purpur_block",
    "purpur_pillar",
    "purpur_pillar_top",
    "quartz_block_bottom",
    "quartz_block_side",
    "quartz_block_top",
    "quartz_bricks",
    "quartz_pillar",
    "quartz_pillar_top",
    "rail",
    "rail_corner",
    "red_mushroom",
    "red_mushroom_block",
    "red_nether_bricks",
    "red_sand",
    "red_sandstone",
    "red_sandstone_bottom",
    "red_sandstone_top",
    "red_tulip",
    "redstone_block",
    "redstone_dust_dot",
    "redstone_dust_line0",
    "redstone_dust_line1",
    "redstone_dust_overlay",
    "redstone_lamp",
    "redstone_lamp_on",
    "redstone_ore",
    "redstone_torch",
    "redstone_torch_off",
    "repeater",
    "repeater_on",
    "respawn_anchor_bottom",
    "respawn_anchor_top",
    "respawn_anchor_top_off",
    "rose_bush_bottom",
    "rose_bush_top",
    "sand",
    "sandstone",
    "sandstone_bottom",
    "sandstone_top",
    "scaffolding_bottom",
    "scaffolding_side",
    "scaffolding_top",
    "sea_lantern",
    "sea_pickle",
    "seagrass",
    "shroomlight",
    "shulker_box",
    "slime_block",
    "smithing_table_bottom",
    "smithing_table_front",
    "smithing_table_side",
    "smithing_table_top",
    "smoker_bottom",
    "smoker_front",
    "smoker_front_on",
    "smoker_side",
    "smoker_top",
    "smooth_stone",
    "smooth_stone_slab_side",
    "snow",
    "soul_campfire_fire",
    "soul_campfire_log_lit",
    "soul_fire_0",
    "soul_fire_1",
    "soul_lantern",
    "soul_sand",
    "soul_soil",
    "soul_torch",
    "spawner",
    "sponge",
    "stone",
    "stone_bricks",
    "stonecutter_bottom",
    "stonecutter_saw",
    "stonecutter_side",
    "stonecutter_top",
    "structure_block",
    "structure_block_corner",
    "structure_block_data",
    "structure_block_load",
    "structure_block_save",
    "sugar_cane",
    "sunflower_back",
    "sunflower_bottom",
    "sunflower_front",
    "sunflower_top",
    "tall_grass_bottom",
    "tall_grass_top",
    "tall_seagrass_bottom",
    "tall_seagrass_top",
    "target_side",
    "target_top",
    "terracotta",
    "tnt_bottom",
    "tnt_side",
    "tnt_top",
    "torch",
    "tripwire",
    "tripwire_hook",
    "turtle_egg",
    "turtle_egg_slightly_cracked",
    "turtle_egg_very_cracked",
    "twisting_vines",
    "twisting_vines_plant",
    "vine",
    "warped_fungus",
    "warped_nylium",
    "warped_nylium_side",
    "warped_roots",
    "warped_roots_pot",
    "warped_wart_block",
    "water_flow",
    "water_overlay",
    "water_still",
    "weeping_vines",
    "weeping_vines_plant",
    "wet_sponge",
    "white_tulip",
    "wither_rose",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn is_magenta_missing(img: &RgbaImage) -> bool {
        img.pixels().filter(|p| p[0] > 240 && p[1] < 10 && p[2] > 240).count() > 16
    }

    #[test]
    fn toutes_les_textures_connues_sont_generees() {
        let names = known_names();
        assert!(names.len() > 600, "{} noms", names.len());
        let mut generic = Vec::new();
        for n in &names {
            let (t, fam) = generate_with_family(n);
            assert!(t.img.width() >= 16 && t.img.height() >= 16, "{n}");
            assert!(!is_magenta_missing(&t.img), "{n} magenta");
            if fam == "generic" {
                generic.push(n.clone());
            }
            if let Some(m) = &t.mcmeta {
                assert!(serde_json::from_str::<serde_json::Value>(m).is_ok(), "{n} mcmeta");
                assert_eq!(t.img.height() % t.img.width(), 0, "{n} bande");
            }
        }
        // dried_kelp_* : seul repli toléré (dessin par mots-clés suffisant).
        assert!(generic.len() <= 4, "repli générique pour : {generic:?}");
    }

    #[test]
    fn textures_teintees_en_niveaux_de_gris() {
        for n in ["grass_block_top", "grass_block_side_overlay", "oak_leaves", "grass", "fern", "vine", "lily_pad", "sugar_cane"] {
            let t = generate(n);
            for p in t.img.pixels().filter(|p| p[3] > 0) {
                assert!(p[0] == p[1] && p[1] == p[2], "{n} n'est pas en niveaux de gris : {p:?}");
            }
        }
    }

    #[test]
    fn eau_et_lave_animees() {
        let w = generate("water_still");
        assert_eq!((w.img.width(), w.img.height()), (16, 16 * 32));
        assert!(w.mcmeta.is_some());
        let f = generate("water_flow");
        assert_eq!((f.img.width(), f.img.height()), (32, 32 * 32));
        let l = generate("lava_still");
        assert_eq!(l.img.width(), 16);
        assert!(l.mcmeta.unwrap().contains("frames"));
    }

    #[test]
    fn deterministe() {
        assert_eq!(generate("oak_planks").img, generate("oak_planks").img);
        assert_ne!(generate("oak_planks").img, generate("spruce_planks").img);
    }

    #[test]
    fn noms_inconnus_sans_panique() {
        for n in ["", "_", "_top", "zzz_top_side", "a/b/c", "énorme_bloc", "stage_x_stage", "_stage99", "destroy_stage_99"] {
            let t = generate(n);
            assert_eq!(t.img.width(), 16);
        }
    }
}
