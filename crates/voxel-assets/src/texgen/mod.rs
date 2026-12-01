//! Générateur procédural du pack original Ferrocube (aucun pixel Mojang).
//!
//! Tout est déterministe : chaque texture est dessinée à partir d'un PRNG dont la graine est
//! le hash FNV-1a de son nom vanilla. Les dispositions (tailles, positions UV des feuilles GUI
//! et des textures d'entités) suivent celles d'un resource pack 1.16.5 pour que le client
//! puisse utiliser les coordonnées vanilla ; les dessins eux-mêmes sont originaux.
//!
//! Sous-modules :
//! - [`blocks`] / [`items`] : textures de l'atlas (heuristiques sur le nom + tables de couleurs) ;
//! - [`gui`] : feuilles `gui/*` aux dispositions vanilla ;
//! - [`glyphs`] : police pixel originale `font/ascii` ;
//! - [`env`] : environnement, `misc/*`, particules ;
//! - [`entity`] : textures d'entités aux dispositions UV des modèles 1.16.5 ;
//! - [`sfx`] : effets sonores synthétisés (WAV PCM 16 bits).
use image::{Rgba, RgbaImage};

pub mod blocks;
pub mod entity;
pub mod env;
pub mod glyphs;
pub mod gui;
pub mod items;
pub mod palette;
pub mod sfx;

/// Couleur RGBA.
pub type C = [u8; 4];

/// Texture générée et métadonnée d'animation éventuelle (`.png.mcmeta`, JSON vanilla).
pub struct Tex {
    pub img: RgbaImage,
    pub mcmeta: Option<String>,
}

impl Tex {
    pub fn still(img: RgbaImage) -> Self {
        Tex { img, mcmeta: None }
    }
}

/// Hash FNV-1a 64 bits (graine déterministe par nom).
pub fn hash_name(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// PRNG SplitMix64 (rapide, déterministe, sans dépendance).
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn from_name(name: &str) -> Self {
        Rng::new(hash_name(name))
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Flottant uniforme dans [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Entier uniforme dans [lo, hi) (renvoie lo si l'intervalle est vide).
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next_u64() % (hi - lo) as u64) as i32
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
    /// Sous-générateur indépendant (pour ne pas décaler les tirages des étapes suivantes).
    pub fn fork(&mut self, salt: u64) -> Rng {
        Rng::new(self.next_u64() ^ salt.wrapping_mul(0x2545_F491_4F6C_DD1D))
    }
}

// ---------------------------------------------------------------- couleurs

pub const CLEAR: C = [0, 0, 0, 0];
pub const BLACK: C = [0, 0, 0, 255];
pub const WHITE: C = [255, 255, 255, 255];

/// Couleur opaque depuis 0xRRGGBB.
pub const fn rgb(hex: u32) -> C {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

pub const fn gray(v: u8) -> C {
    [v, v, v, 255]
}

fn clamp8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Multiplie la luminosité ; au-dessus de 1, éclaircit vers le blanc avec léger désaturage.
pub fn shade(c: C, f: f32) -> C {
    if c[0] == c[1] && c[1] == c[2] {
        // Gris (textures teintées par le client) : pas de dérive de teinte.
        let v = clamp8(c[0] as f32 * f + if f > 1.0 { (255.0 - c[0] as f32) * (f - 1.0).min(1.0) * 0.25 } else { 0.0 });
        return [v, v, v, c[3]];
    }
    if f <= 1.0 {
        // Ombre « pixel art » : légère dérive vers le bleu-violet dans les ombres.
        let d = 1.0 - f;
        [clamp8(c[0] as f32 * f - 6.0 * d), clamp8(c[1] as f32 * f - 3.0 * d), clamp8(c[2] as f32 * f + 8.0 * d), c[3]]
    } else {
        let t = (f - 1.0).min(1.0);
        [
            clamp8(c[0] as f32 * f + (255.0 - c[0] as f32) * t * 0.25 + 4.0 * t),
            clamp8(c[1] as f32 * f + (255.0 - c[1] as f32) * t * 0.25 + 3.0 * t),
            clamp8(c[2] as f32 * f + (255.0 - c[2] as f32) * t * 0.25 - 2.0 * t),
            c[3],
        ]
    }
}

pub fn mix(a: C, b: C, t: f32) -> C {
    let t = t.clamp(0.0, 1.0);
    [
        clamp8(a[0] as f32 + (b[0] as f32 - a[0] as f32) * t),
        clamp8(a[1] as f32 + (b[1] as f32 - a[1] as f32) * t),
        clamp8(a[2] as f32 + (b[2] as f32 - a[2] as f32) * t),
        clamp8(a[3] as f32 + (b[3] as f32 - a[3] as f32) * t),
    ]
}

pub fn alpha(c: C, a: u8) -> C {
    [c[0], c[1], c[2], a]
}

/// Luminance perceptuelle 0..255.
pub fn luma(c: C) -> f32 {
    0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32
}

/// Convertit en niveaux de gris (textures teintées par biome comme l'herbe vanilla).
pub fn to_gray(c: C) -> C {
    let l = clamp8(luma(c));
    [l, l, l, c[3]]
}

/// Rampe de `n` teintes du sombre (`lo`) au clair (`hi`), facteurs de luminosité.
pub fn ramp(base: C, n: usize, lo: f32, hi: f32) -> Vec<C> {
    let n = n.max(2);
    (0..n).map(|i| shade(base, lo + (hi - lo) * i as f32 / (n - 1) as f32)).collect()
}

// ---------------------------------------------------------------- dessin

pub fn new_img(w: u32, h: u32) -> RgbaImage {
    RgbaImage::new(w.max(1), h.max(1))
}

pub fn filled(w: u32, h: u32, c: C) -> RgbaImage {
    RgbaImage::from_pixel(w.max(1), h.max(1), Rgba(c))
}

/// Primitives de dessin bornées (aucune panique hors limites).
pub trait Draw {
    fn put(&mut self, x: i32, y: i32, c: C);
    fn at(&self, x: i32, y: i32) -> C;
    /// Mélange alpha « over ».
    fn blend(&mut self, x: i32, y: i32, c: C);
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: C) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.put(xx, yy, c);
            }
        }
    }
    fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, c: C) {
        self.rect(x, y, w, 1, c);
        self.rect(x, y + h - 1, w, 1, c);
        self.rect(x, y, 1, h, c);
        self.rect(x + w - 1, y, 1, h, c);
    }
    fn hline(&mut self, x: i32, y: i32, w: i32, c: C) {
        self.rect(x, y, w, 1, c);
    }
    fn vline(&mut self, x: i32, y: i32, h: i32, c: C) {
        self.rect(x, y, 1, h, c);
    }
    /// Segment (Bresenham).
    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: C) {
        let (mut x, mut y) = (x0, y0);
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        for _ in 0..256 {
            self.put(x, y, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    /// Disque plein (centre en pixels, rayon en pixels).
    fn disc(&mut self, cx: f32, cy: f32, r: f32, c: C) {
        let (x0, x1) = ((cx - r - 1.0) as i32, (cx + r + 1.0) as i32);
        let (y0, y1) = ((cy - r - 1.0) as i32, (cy + r + 1.0) as i32);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                if dx * dx + dy * dy <= r * r {
                    self.put(x, y, c);
                }
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    /// Biseau pixel-art : bord haut/gauche clair, bas/droite sombre, sur `t` pixels.
    fn bevel(&mut self, x: i32, y: i32, w: i32, h: i32, light: C, dark: C, t: i32) {
        for i in 0..t {
            self.rect(x + i, y + i, w - 2 * i, 1, light);
            self.rect(x + i, y + i, 1, h - 2 * i, light);
            self.rect(x + i, y + h - 1 - i, w - 2 * i, 1, dark);
            self.rect(x + w - 1 - i, y + i, 1, h - 2 * i, dark);
        }
    }
}

impl Draw for RgbaImage {
    #[inline]
    fn put(&mut self, x: i32, y: i32, c: C) {
        if x >= 0 && y >= 0 && (x as u32) < self.width() && (y as u32) < self.height() {
            self.put_pixel(x as u32, y as u32, Rgba(c));
        }
    }
    #[inline]
    fn at(&self, x: i32, y: i32) -> C {
        if x >= 0 && y >= 0 && (x as u32) < self.width() && (y as u32) < self.height() {
            self.get_pixel(x as u32, y as u32).0
        } else {
            CLEAR
        }
    }
    fn blend(&mut self, x: i32, y: i32, c: C) {
        if c[3] == 255 {
            return self.put(x, y, c);
        }
        if c[3] == 0 {
            return;
        }
        let d = self.at(x, y);
        let a = c[3] as f32 / 255.0;
        let da = d[3] as f32 / 255.0;
        let oa = a + da * (1.0 - a);
        if oa <= 0.0 {
            return;
        }
        let ch = |s: u8, t: u8| clamp8((s as f32 * a + t as f32 * da * (1.0 - a)) / oa);
        self.put(x, y, [ch(c[0], d[0]), ch(c[1], d[1]), ch(c[2], d[2]), clamp8(oa * 255.0)]);
    }
}

/// Copie `src` dans `dst` en (x, y) (mélange alpha si `blend`).
pub fn paste(dst: &mut RgbaImage, src: &RgbaImage, x: i32, y: i32, blend: bool) {
    for sy in 0..src.height() as i32 {
        for sx in 0..src.width() as i32 {
            let c = src.at(sx, sy);
            if blend {
                dst.blend(x + sx, y + sy, c);
            } else {
                dst.put(x + sx, y + sy, c);
            }
        }
    }
}

/// Applique une fonction à chaque pixel.
pub fn map_px(img: &mut RgbaImage, mut f: impl FnMut(u32, u32, C) -> C) {
    for (x, y, p) in img.enumerate_pixels_mut() {
        p.0 = f(x, y, p.0);
    }
}

// ---------------------------------------------------------------- bruit

/// Champ scalaire w x h.
#[derive(Clone)]
pub struct Field {
    pub w: u32,
    pub h: u32,
    pub v: Vec<f32>,
}

impl Field {
    pub fn get(&self, x: i32, y: i32) -> f32 {
        let x = x.rem_euclid(self.w as i32) as usize;
        let y = y.rem_euclid(self.h as i32) as usize;
        self.v[y * self.w as usize + x]
    }
    /// Étire les valeurs sur [0, 1].
    pub fn normalize(mut self) -> Self {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for &x in &self.v {
            lo = lo.min(x);
            hi = hi.max(x);
        }
        let d = (hi - lo).max(1e-6);
        for x in &mut self.v {
            *x = (*x - lo) / d;
        }
        self
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Bruit de valeur fractal et raccordable (tuilable) : `octaves` = (taille de cellule, poids).
pub fn fbm(rng: &mut Rng, w: u32, h: u32, octaves: &[(u32, f32)]) -> Field {
    let (w, h) = (w.max(1), h.max(1));
    let mut v = vec![0.0f32; (w * h) as usize];
    for &(cell, weight) in octaves {
        let cell = cell.max(1);
        let gw = (w / cell).max(1);
        let gh = (h / cell).max(1);
        let grid: Vec<f32> = (0..gw * gh).map(|_| rng.f()).collect();
        let g = |gx: u32, gy: u32| grid[((gy % gh) * gw + (gx % gw)) as usize];
        for y in 0..h {
            let fy = y as f32 * gh as f32 / h as f32;
            let (iy, ty) = (fy.floor() as u32, smooth(fy.fract()));
            for x in 0..w {
                let fx = x as f32 * gw as f32 / w as f32;
                let (ix, tx) = (fx.floor() as u32, smooth(fx.fract()));
                let a = g(ix, iy) + (g(ix + 1, iy) - g(ix, iy)) * tx;
                let b = g(ix, iy + 1) + (g(ix + 1, iy + 1) - g(ix, iy + 1)) * tx;
                v[(y * w + x) as usize] += (a + (b - a) * ty) * weight;
            }
        }
    }
    Field { w, h, v }.normalize()
}

/// Bruit « pierre » par défaut (amas + grain).
pub fn grain(rng: &mut Rng, w: u32, h: u32) -> Field {
    fbm(rng, w, h, &[(8, 0.35), (4, 0.45), (2, 0.3), (1, 0.28)])
}

/// Cellules de Voronoï raccordables : (index de cellule, distance au bord normalisée) par pixel.
pub struct Voronoi {
    pub w: u32,
    pub h: u32,
    pub cell: Vec<usize>,
    /// d2 - d1 (petit = proche d'une frontière).
    pub edge: Vec<f32>,
    /// distance au centre de la cellule.
    pub dist: Vec<f32>,
    pub points: Vec<(f32, f32)>,
}

pub fn voronoi(rng: &mut Rng, w: u32, h: u32, n: usize) -> Voronoi {
    let pts: Vec<(f32, f32)> = (0..n.max(1)).map(|_| (rng.f() * w as f32, rng.f() * h as f32)).collect();
    let mut cell = vec![0; (w * h) as usize];
    let mut edge = vec![0.0; (w * h) as usize];
    let mut dist = vec![0.0; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (mut d1, mut d2, mut best) = (f32::MAX, f32::MAX, 0);
            for (i, &(qx, qy)) in pts.iter().enumerate() {
                let mut dx = (px - qx).abs();
                let mut dy = (py - qy).abs();
                dx = dx.min(w as f32 - dx);
                dy = dy.min(h as f32 - dy);
                let d = (dx * dx + dy * dy).sqrt();
                if d < d1 {
                    d2 = d1;
                    d1 = d;
                    best = i;
                } else if d < d2 {
                    d2 = d;
                }
            }
            let k = (y * w + x) as usize;
            cell[k] = best;
            edge[k] = d2 - d1;
            dist[k] = d1;
        }
    }
    Voronoi { w, h, cell, edge, dist, points: pts }
}

/// Remplit l'image en associant chaque valeur du champ à un niveau de la rampe.
pub fn paint_field(img: &mut RgbaImage, f: &Field, pal: &[C]) {
    let n = pal.len();
    for y in 0..img.height().min(f.h) {
        for x in 0..img.width().min(f.w) {
            let v = f.v[(y * f.w + x) as usize];
            let i = ((v * n as f32) as usize).min(n - 1);
            img.put_pixel(x, y, Rgba(pal[i]));
        }
    }
}

/// Texture de bruit quantifié sur une rampe (style pixel-art).
pub fn noise_tex(rng: &mut Rng, w: u32, h: u32, base: C, lo: f32, hi: f32, levels: usize) -> RgbaImage {
    let f = grain(rng, w, h);
    let mut img = new_img(w, h);
    paint_field(&mut img, &f, &ramp(base, levels, lo, hi));
    img
}

/// Bandes verticales d'images (format d'animation vanilla).
pub fn vstrip(frames: &[RgbaImage]) -> RgbaImage {
    let w = frames.first().map(|f| f.width()).unwrap_or(16);
    let h = frames.first().map(|f| f.height()).unwrap_or(16);
    let mut out = new_img(w, h * frames.len().max(1) as u32);
    for (i, f) in frames.iter().enumerate() {
        paste(&mut out, f, 0, (i as u32 * h) as i32, false);
    }
    out
}

/// JSON `.png.mcmeta` d'une animation simple.
pub fn anim_meta(frametime: u32, frames: Option<&[u32]>, interpolate: bool) -> String {
    let mut s = format!("{{\"animation\":{{\"frametime\":{frametime}");
    if interpolate {
        s.push_str(",\"interpolate\":true");
    }
    if let Some(fr) = frames {
        let list: Vec<String> = fr.iter().map(|i| i.to_string()).collect();
        s.push_str(&format!(",\"frames\":[{}]", list.join(",")));
    }
    s.push_str("}}");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_deterministe() {
        let mut a = Rng::from_name("block/stone");
        let mut b = Rng::from_name("block/stone");
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut c = Rng::from_name("block/dirt");
        assert_ne!(Rng::from_name("block/stone").next_u64(), c.next_u64());
    }

    #[test]
    fn fbm_tuilable_et_normalise() {
        let mut r = Rng::new(7);
        let f = fbm(&mut r, 16, 16, &[(4, 1.0), (2, 0.5)]);
        let lo = f.v.iter().cloned().fold(f32::MAX, f32::min);
        let hi = f.v.iter().cloned().fold(f32::MIN, f32::max);
        assert!(lo.abs() < 1e-5 && (hi - 1.0).abs() < 1e-5);
        // Raccord : l'écart entre colonnes 15 et 0 reste comparable aux écarts internes.
        let seam: f32 = (0..16).map(|y| (f.get(15, y) - f.get(0, y)).abs()).sum::<f32>() / 16.0;
        assert!(seam < 0.5, "raccord {seam}");
    }

    #[test]
    fn dessin_borne() {
        let mut img = new_img(4, 4);
        img.rect(-10, -10, 100, 100, WHITE);
        img.line(-5, -5, 50, 20, BLACK);
        img.disc(2.0, 2.0, 10.0, BLACK);
        assert_eq!(img.at(99, 99), CLEAR);
    }
}
