//! Logo original de Ferrocube, entièrement généré par le code (pixel art, aucune ressource
//! externe) : un cube isométrique de plaques de fer rivetées que la rouille gagne par le bas,
//! et le mot « FERROCUBE » en lettres pixel 5x7 dessinées ici.

/// Image RGBA 8 bits non prémultipliée.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

type C = [u8; 4];

impl Pixels {
    pub fn new(w: u32, h: u32) -> Pixels {
        Pixels { w, h, rgba: vec![0; (w * h * 4) as usize] }
    }
    pub fn get(&self, x: i32, y: i32) -> C {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return [0; 4];
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }
    pub fn set(&mut self, x: i32, y: i32, c: C) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        self.rgba[i..i + 4].copy_from_slice(&c);
    }
    /// Colle `src` en (x, y) ; les pixels transparents de `src` sont ignorés.
    pub fn paste(&mut self, src: &Pixels, x: i32, y: i32) {
        for sy in 0..src.h as i32 {
            for sx in 0..src.w as i32 {
                let c = src.get(sx, sy);
                if c[3] > 0 {
                    self.set(x + sx, y + sy, c);
                }
            }
        }
    }
    /// Agrandissement au plus proche voisin (pixels nets).
    pub fn scaled(&self, n: u32) -> Pixels {
        let mut out = Pixels::new(self.w * n, self.h * n);
        for y in 0..out.h as i32 {
            for x in 0..out.w as i32 {
                out.set(x, y, self.get(x / n as i32, y / n as i32));
            }
        }
        out
    }
}

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343) ^ (y as u32).wrapping_mul(0xD816_3841) ^ seed.wrapping_mul(0xCB1A_B31F);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5BD1_E995);
    h ^ (h >> 15)
}

fn rnd(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) & 0xFFFF) as f32 / 65535.0
}

/// Bruit de valeur lissé sur une grille de pas `cell`.
fn value_noise(x: f32, y: f32, cell: f32, seed: u32) -> f32 {
    let (fx, fy) = (x / cell, y / cell);
    let (x0, y0) = (fx.floor() as i32, fy.floor() as i32);
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(tx), s(ty));
    let a = rnd(x0, y0, seed) + (rnd(x0 + 1, y0, seed) - rnd(x0, y0, seed)) * sx;
    let b = rnd(x0, y0 + 1, seed) + (rnd(x0 + 1, y0 + 1, seed) - rnd(x0, y0 + 1, seed)) * sx;
    a + (b - a) * sy
}

fn rgb(hex: u32) -> [f32; 3] {
    [((hex >> 16) & 0xFF) as f32, ((hex >> 8) & 0xFF) as f32, (hex & 0xFF) as f32]
}

fn mul(c: [f32; 3], f: f32) -> [f32; 3] {
    [c[0] * f, c[1] * f, c[2] * f]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn opaque(c: [f32; 3]) -> C {
    [c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, 255]
}

/// Couleur de contour (presque noir bleuté).
pub const OUTLINE: C = [0x12, 0x13, 0x18, 0xFF];

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Top,
    Left,
    Right,
}

/// Texture 16x16 d'une face (avant ombrage) : plaque d'acier bordée, quatre rivets,
/// soudure horizontale sur les côtés, rouille qui monte du bas et coule sous les rivets.
fn face_texel(face: Face, i: i32, j: i32) -> [f32; 3] {
    let seed = match face {
        Face::Top => 11,
        Face::Left => 23,
        Face::Right => 37,
    };
    let steel = rgb(0x9EA6B0);
    let mut c = mul(steel, 0.93 + 0.12 * rnd(i, j, seed));
    // Biseau de la plaque : arête haute éclairée, arête basse dans l'ombre.
    let edge_lo = i == 0 || j == 0;
    let edge_hi = i == 15 || j == 15;
    if face == Face::Top {
        if edge_lo || edge_hi {
            c = mul(c, 1.16);
        }
    } else if j == 0 {
        c = mul(c, 1.22);
    } else if edge_hi || i == 0 {
        c = mul(c, 0.78);
    }
    // Soudure horizontale des faces latérales.
    if face != Face::Top {
        if j == 7 {
            c = mul(c, 0.7);
        } else if j == 8 {
            c = mul(c, 1.1);
        }
    }
    // Rouille : bruit + accumulation vers le bas (côtés) ou vers l'avant (dessus).
    let bias = match face {
        Face::Top => 0.22 * ((i.max(j) as f32 - 9.0) / 6.0).max(0.0),
        _ => 0.62 * (j as f32 / 15.0).powi(2),
    };
    let n = 0.7 * value_noise(i as f32, j as f32, 4.0, seed) + 0.3 * rnd(i, j, seed + 101);
    let mut r = n + bias;
    // Coulures sous les rivets du haut.
    if face != Face::Top && (i == 3 || i == 12) && (3..=6).contains(&j) && rnd(i, 0, seed + 7) > 0.35 {
        r = r.max(0.68 + 0.04 * (6 - j) as f32);
    }
    // Le dessus, plus exposé à l'usure qu'à l'eau, rouille moins que les côtés.
    let thr = if face == Face::Top { 0.74 } else { 0.66 };
    if r > thr {
        let t = ((r - thr) / 0.35).min(1.0);
        let light = rgb(0xCC6A2C);
        let mid = rgb(0x9C4420);
        let deep = rgb(0x672B14);
        let rust = if t < 0.45 { mix(light, mid, t / 0.45) } else { mix(mid, deep, (t - 0.45) / 0.55) };
        c = mix(rust, mul(rust, 0.85 + 0.3 * rnd(i, j, seed + 5)), 0.5);
    }
    // Rivets (dessinés par-dessus la rouille) : tête claire, ombre portée en bas à droite.
    for &(ri, rj) in &[(3, 2), (12, 2), (3, 13), (12, 13)] {
        if i == ri && j == rj {
            c = rgb(0xE4E9EE);
        } else if i == ri + 1 && j == rj + 1 {
            c = rgb(0x3A3E46);
        }
    }
    c
}

/// Résout p = o + a·A + b·B ; renvoie (a, b) si le point est dans le parallélogramme.
fn in_face(p: (f32, f32), o: (f32, f32), a: (f32, f32), b: (f32, f32)) -> Option<(f32, f32)> {
    let det = a.0 * b.1 - a.1 * b.0;
    let (dx, dy) = (p.0 - o.0, p.1 - o.1);
    let u = (dx * b.1 - dy * b.0) / det;
    let v = (a.0 * dy - a.1 * dx) / det;
    ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some((u, v))
}

/// Cube isométrique 64x64 (icône de fenêtre et emblème du launcher).
pub fn cube() -> Pixels {
    const S: u32 = 64;
    let mut img = Pixels::new(S, S);
    // Sommets : haut (32,2), gauche (2,17), droite (62,17), centre (32,32), bas (32,62).
    let faces = [
        (Face::Top, (32.0, 2.0), (30.0, 15.0), (-30.0, 15.0), 1.0),
        (Face::Left, (2.0, 17.0), (30.0, 15.0), (0.0, 30.0), 0.8),
        (Face::Right, (32.0, 32.0), (30.0, -15.0), (0.0, 30.0), 0.6),
    ];
    for y in 0..S as i32 {
        for x in 0..S as i32 {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            for &(face, o, a, b, light) in &faces {
                if let Some((u, v)) = in_face(p, o, a, b) {
                    let (i, j) = ((u * 16.0) as i32, (v * 16.0) as i32);
                    let mut c = mul(face_texel(face, i, j), light);
                    // Arête avant du dessus : reflet vif qui sépare le dessus des côtés.
                    if face == Face::Top && (u > 0.965 || v > 0.965) {
                        c = mul(c, 1.18);
                    }
                    // Arête verticale centrale légèrement éclairée.
                    if face == Face::Left && u > 0.975 {
                        c = mul(c, 1.12);
                    }
                    img.set(x, y, opaque(c));
                    break;
                }
            }
        }
    }
    outline(&img)
}

/// Ajoute un contour d'un pixel autour des pixels opaques.
fn outline(src: &Pixels) -> Pixels {
    let mut out = src.clone();
    for y in 0..src.h as i32 {
        for x in 0..src.w as i32 {
            if src.get(x, y)[3] == 0 && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| src.get(x + dx, y + dy)[3] > 0) {
                out.set(x, y, OUTLINE);
            }
        }
    }
    out
}

const GLYPHS: &[(char, [&str; 7])] = &[
    ('F', ["#####", "#....", "#....", "####.", "#....", "#....", "#...."]),
    ('E', ["#####", "#....", "#....", "####.", "#....", "#....", "#####"]),
    ('R', ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"]),
    ('O', [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."]),
    ('C', [".####", "#....", "#....", "#....", "#....", "#....", ".####"]),
    ('U', ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."]),
    ('B', ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."]),
];

/// Mot « FERROCUBE » : lettres 5x7 en blocs de `block` pixels, dégradé acier vers rouille,
/// contour et ombre portée.
pub fn wordmark(block: u32) -> Pixels {
    let text = "FERROCUBE";
    let b = block as i32;
    let n = text.chars().count() as i32;
    let (w, h) = ((n * 6 - 1) * b + 4, 7 * b + 4);
    let mut letters = Pixels::new(w as u32, h as u32);
    let rows = [0xE6EAEF, 0xD3D9E0, 0xB9C1CA, 0xA3ACB7, 0x8C96A2, 0xB05A2A, 0x8E421E];
    for (k, ch) in text.chars().enumerate() {
        let Some((_, g)) = GLYPHS.iter().find(|(c, _)| *c == ch) else { continue };
        for (gy, row) in g.iter().enumerate() {
            for (gx, cell) in row.chars().enumerate() {
                if cell != '#' {
                    continue;
                }
                let base = rgb(rows[gy]);
                for py in 0..b {
                    for px in 0..b {
                        let x = 1 + (k as i32 * 6 + gx as i32) * b + px;
                        let y = 1 + gy as i32 * b + py;
                        let mut c = mul(base, 0.95 + 0.08 * rnd(x, y, 3));
                        if py == 0 && gy == 0 {
                            c = mul(c, 1.08);
                        }
                        letters.set(x, y, opaque(c));
                    }
                }
            }
        }
    }
    let lined = outline(&letters);
    // Ombre portée : la silhouette décalée de (1, 2) sous les lettres.
    let mut out = Pixels::new(lined.w, lined.h);
    for y in 0..lined.h as i32 {
        for x in 0..lined.w as i32 {
            if lined.get(x - 1, y - 2)[3] > 0 {
                out.set(x, y, [0x05, 0x06, 0x08, 0xB0]);
            }
        }
    }
    out.paste(&lined, 0, 0);
    out
}

/// Logo complet : cube puis mot, centrés verticalement.
pub fn full() -> Pixels {
    let cube = cube();
    let word = wordmark(4);
    let gap = 10;
    let mut out = Pixels::new(cube.w + gap + word.w, cube.h.max(word.h));
    out.paste(&cube, 0, 0);
    out.paste(&word, (cube.w + gap) as i32, (out.h as i32 - word.h as i32) / 2 + 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_is_deterministic_and_shaped() {
        let a = cube();
        assert_eq!(a, cube());
        assert_eq!((a.w, a.h), (64, 64));
        // Coins vides, centre plein, contour présent.
        assert_eq!(a.get(0, 0)[3], 0);
        assert_eq!(a.get(32, 32)[3], 255);
        assert_eq!(a.get(32, 1), OUTLINE);
        // Le dessus est plus clair que la face droite (ombrage).
        let luma = |c: C| c[0] as u32 + c[1] as u32 + c[2] as u32;
        assert!(luma(a.get(32, 10)) > luma(a.get(50, 30)));
    }

    #[test]
    fn wordmark_and_full_sizes() {
        let w = wordmark(4);
        assert_eq!(w.w, (9 * 6 - 1) * 4 + 4);
        assert_eq!(w.h, 7 * 4 + 4);
        let f = full();
        assert_eq!(f.w, 64 + 10 + w.w);
        assert_eq!(f.scaled(2).w, f.w * 2);
    }
}
