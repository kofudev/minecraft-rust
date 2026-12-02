//! Aperçu 2D d'une skin 64x64 (vue de face : tête, corps, bras, jambes et leurs calques).
use image::{Rgba, RgbaImage};

/// Skin par défaut du jeu (texture originale générée par `voxel-assets`).
pub fn default_skin() -> RgbaImage {
    voxel_assets::texgen::entity::generate("steve")
}

/// Copie la zone (sx, sy, w, h) de `skin` en (dx, dy) ; `blend` : calque par-dessus (alpha).
fn put(dst: &mut RgbaImage, skin: &RgbaImage, (sx, sy, w, h): (u32, u32, u32, u32), (dx, dy): (u32, u32), blend: bool) {
    for y in 0..h {
        for x in 0..w {
            let Some(&p) = skin.get_pixel_checked(sx + x, sy + y) else { continue };
            if blend {
                if p[3] >= 128 {
                    dst.put_pixel(dx + x, dy + y, Rgba([p[0], p[1], p[2], 255]));
                }
            } else {
                dst.put_pixel(dx + x, dy + y, Rgba([p[0], p[1], p[2], 255]));
            }
        }
    }
}

/// Vue de face 16x32 : bras droit du personnage à gauche de l'image, comme face à lui.
pub fn front_view(skin: &RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::new(16, 32);
    // (zone de base, zone du calque, destination)
    let parts = [
        ((8, 8, 8, 8), (40, 8, 8, 8), (4, 0)),       // tête
        ((20, 20, 8, 12), (20, 36, 8, 12), (4, 8)),  // corps
        ((44, 20, 4, 12), (44, 36, 4, 12), (0, 8)),  // bras droit
        ((36, 52, 4, 12), (52, 52, 4, 12), (12, 8)), // bras gauche
        ((4, 20, 4, 12), (4, 36, 4, 12), (4, 20)),   // jambe droite
        ((20, 52, 4, 12), (4, 52, 4, 12), (8, 20)),  // jambe gauche
    ];
    for (base, layer, at) in parts {
        put(&mut out, skin, base, at, false);
        put(&mut out, skin, layer, at, true);
    }
    out
}

/// Visage 8x8 avec le calque du chapeau.
pub fn head(skin: &RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::new(8, 8);
    put(&mut out, skin, (8, 8, 8, 8), (0, 0), false);
    put(&mut out, skin, (40, 8, 8, 8), (0, 0), true);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_view_layout() {
        let mut s = RgbaImage::new(64, 64);
        s.put_pixel(8, 8, Rgba([200, 0, 0, 255])); // coin du visage
        s.put_pixel(40, 8, Rgba([0, 0, 200, 0])); // calque transparent : ignoré
        s.put_pixel(20, 52, Rgba([0, 200, 0, 255])); // jambe gauche
        let v = front_view(&s);
        assert_eq!(v.dimensions(), (16, 32));
        assert_eq!(v.get_pixel(4, 0)[0], 200);
        assert_eq!(v.get_pixel(8, 20)[1], 200);
        assert_eq!(head(&s).get_pixel(0, 0)[0], 200);
        assert_eq!(default_skin().dimensions(), (64, 64));
    }
}
