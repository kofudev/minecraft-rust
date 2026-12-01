//! Logo original « FERROCUBE » en lettres de pierre pixel-art (aucune ressource Mojang).
//!
//! Chaque lettre est une grille 5x7 de « blocs » de 5x5 pixels texturés en pierre
//! (bruit déterministe), biseautés, extrudés vers le bas (relief) et cernés de noir.
use image::{Rgba, RgbaImage};

const GLYPHS: [(char, [&str; 7]); 7] = [
    ('F', ["#####", "#....", "#....", "####.", "#....", "#....", "#...."]),
    ('E', ["#####", "#....", "#....", "####.", "#....", "#....", "#####"]),
    ('R', ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"]),
    ('O', [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."]),
    ('C', [".####", "#....", "#....", "#....", "#....", "#....", ".####"]),
    ('U', ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."]),
    ('B', ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."]),
];

pub const CELL: u32 = 5;
const DEPTH: u32 = 4;

fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// Génère l'image du logo (environ 274x44 comme le logo vanilla).
pub fn generate(text: &str) -> RgbaImage {
    let letters: Vec<&[&str; 7]> = text.chars().filter_map(|c| GLYPHS.iter().find(|g| g.0 == c).map(|g| &g.1)).collect();
    let cols = letters.len() as u32 * 6 - 1;
    let (w, h) = (cols * CELL + DEPTH + 2, 7 * CELL + DEPTH + 2);
    // Masque des cellules pleines.
    let filled = |cx: i32, cy: i32| -> bool {
        if cx < 0 || !(0..7).contains(&cy) {
            return false;
        }
        let (li, lc) = (cx as usize / 6, cx as usize % 6);
        if lc == 5 || li >= letters.len() {
            return false;
        }
        letters[li][cy as usize].as_bytes()[lc] == b'#'
    };
    let mut img = RgbaImage::new(w, h);
    // 1) Extrusion (faces latérales sombres), de la plus profonde à la plus proche.
    for d in (1..=DEPTH).rev() {
        for py in 0..7 * CELL {
            for px in 0..cols * CELL {
                if filled((px / CELL) as i32, (py / CELL) as i32) {
                    let n = (hash(px + 7, py + 3) % 12) as u8;
                    let shade = 34 + n + (DEPTH - d) as u8 * 6;
                    img.put_pixel(px + 1 + d, py + 1 + d, Rgba([shade, shade, shade.saturating_add(4), 255]));
                }
            }
        }
    }
    // 2) Face avant texturée pierre, biseau clair en haut/gauche, sombre en bas/droite.
    for py in 0..7 * CELL {
        for px in 0..cols * CELL {
            let (cx, cy) = ((px / CELL) as i32, (py / CELL) as i32);
            if !filled(cx, cy) {
                continue;
            }
            let (lx, ly) = (px % CELL, py % CELL);
            let n = hash(px, py);
            let mut v = 118 + (n % 28) as i32 - 14;
            if n % 9 < 1 {
                v -= 24; // taches sombres de la pierre
            }
            if ly == 0 && !filled(cx, cy - 1) || lx == 0 && !filled(cx - 1, cy) {
                v += 46;
            } else if ly == CELL - 1 && !filled(cx, cy + 1) || lx == CELL - 1 && !filled(cx + 1, cy) {
                v -= 34;
            } else if ly == 0 || lx == 0 {
                v += 10;
            }
            let v = v.clamp(0, 255) as u8;
            img.put_pixel(px + 1, py + 1, Rgba([v, v, v.saturating_add(3), 255]));
        }
    }
    // 3) Contour noir d'un pixel autour de toute la silhouette.
    let src = img.clone();
    for y in 0..h {
        for x in 0..w {
            if src.get_pixel(x, y)[3] != 0 {
                continue;
            }
            let near = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h && src.get_pixel(nx as u32, ny as u32)[3] != 0
            });
            if near {
                img.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            }
        }
    }
    img
}

/// Phrases d'accueil originales (pas de `splashes.txt` vanilla).
pub const SPLASHES: [&str; 12] = [
    "Fait en Rust !",
    "Bloc par bloc !",
    "Aussi en AZERTY !",
    "100 % voxels !",
    "Sans ramasse-miettes !",
    "Pierre qui roule !",
    "Creusez droit !",
    "Fer et cube !",
    "Seize par seize !",
    "Le four est chaud !",
    "Attention aux creepers !",
    "Ferrocube !",
];

#[cfg(test)]
mod tests {
    #[test]
    fn logo_has_expected_size_and_content() {
        let img = super::generate("FERROCUBE");
        assert_eq!(img.width(), (9 * 6 - 1) * super::CELL + 6);
        assert!(img.height() >= 40);
        let opaque = img.pixels().filter(|p| p[3] != 0).count();
        assert!(opaque > 2000, "logo plein : {opaque}");
    }
}
