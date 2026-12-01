//! Métriques de la police bitmap (font/ascii.png 128x128, 16x16 glyphes de 8x8).
use image::RgbaImage;

#[derive(Clone, Debug)]
pub struct FontMetrics {
    /// Avance (en pixels de police) de chaque caractère 0..256, ombre comprise (largeur + 1).
    pub advance: [u8; 256],
}

impl FontMetrics {
    /// Calcule les largeurs comme vanilla : dernière colonne non transparente + 1, espace = 4.
    pub fn from_image(img: Option<&RgbaImage>) -> Self {
        let mut advance = [6u8; 256];
        if let Some(img) = img {
            let cell_w = img.width() / 16;
            let cell_h = img.height() / 16;
            for c in 0..256u32 {
                let cx = (c % 16) * cell_w;
                let cy = (c / 16) * cell_h;
                let mut w = 0;
                for x in (0..cell_w).rev() {
                    if (0..cell_h).any(|y| img.get_pixel(cx + x, cy + y)[3] > 0) {
                        w = x + 1;
                        break;
                    }
                }
                // Mise à l'échelle vers des glyphes de 8 px.
                let w8 = (w * 8).div_ceil(cell_w.max(1));
                advance[c as usize] = (w8 + 1) as u8;
            }
        }
        advance[b' ' as usize] = 4;
        Self { advance }
    }
    /// Largeur d'une chaîne en pixels GUI (sans codes de formatage §).
    pub fn width(&self, s: &str) -> i32 {
        let mut w = 0;
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '§' {
                chars.next();
                continue;
            }
            let i = c as u32;
            w += if i < 256 { self.advance[i as usize] as i32 } else { 6 };
        }
        w
    }
}
