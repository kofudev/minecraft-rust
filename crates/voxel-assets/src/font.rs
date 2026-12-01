//! Métriques de la police bitmap (font/ascii.png 128x128, 16x16 glyphes de 8x8).
use image::RgbaImage;

/// Caractères de la page `font/ascii.png` dans l'ordre des cellules (16 lignes de 16),
/// comme le fournisseur « bitmap » de `font/default.json` 1.16.5 (`\0` = cellule vide).
pub const ASCII_PAGE: [&str; 16] = [
    "ÀÁÂÈÊËÍÓÔÕÚßãõğİ",
    "ıŒœŞşŴŵžȇ\0\0\0\0\0\0\0",
    " !\"#$%&'()*+,-./",
    "0123456789:;<=>?",
    "@ABCDEFGHIJKLMNO",
    "PQRSTUVWXYZ[\\]^_",
    "`abcdefghijklmno",
    "pqrstuvwxyz{|}~\0",
    "ÇüéâäàåçêëèïîìÄÅ",
    "ÉæÆôöòûùÿÖÜø£Ø×ƒ",
    "áíóúñÑªº¿®¬½¼¡«»",
    "░▒▓│┤╡╢╖╕╣║╗╝╜╛┐",
    "└┴┬├─┼╞╟╚╔╩╦╠═╬╧",
    "╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀",
    "αβΓπΣσμτΦΘΩδ∞∅∈∩",
    "≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\0",
];

/// Index de cellule (ligne * 16 + colonne) du caractère `c` dans la page ascii.
pub fn glyph_index(c: char) -> Option<usize> {
    if c == '\0' {
        return None;
    }
    // Chemin rapide : ASCII imprimable (lignes 2..7 = codes 32..126).
    if (' '..='~').contains(&c) {
        return Some(c as usize);
    }
    ASCII_PAGE.iter().enumerate().find_map(|(row, line)| line.chars().position(|x| x == c).map(|col| row * 16 + col))
}

#[derive(Clone, Debug)]
pub struct FontMetrics {
    /// Avance (en pixels de police) de chaque **cellule** 0..256 de la page ascii
    /// (largeur + 1) ; utiliser [`FontMetrics::char_advance`] pour un caractère.
    pub advance: [u8; 256],
}

impl FontMetrics {
    /// Calcule les largeurs comme vanilla 1.16.5 (`BitmapProvider`) : dernière colonne non
    /// transparente + 1, mise à l'échelle 8 / hauteur de cellule (arrondi), + 1 d'avance ;
    /// espace = 4.
    pub fn from_image(img: Option<&RgbaImage>) -> Self {
        let mut advance = [6u8; 256];
        if let Some(img) = img {
            let cell_w = img.width() / 16;
            let cell_h = img.height() / 16;
            if cell_w > 0 && cell_h > 0 {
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
                    let w8 = (0.5 + w as f64 * 8.0 / cell_h as f64) as u32;
                    advance[c as usize] = (w8 + 1).min(255) as u8;
                }
            }
        }
        advance[b' ' as usize] = 4;
        Self { advance }
    }

    /// Avance d'un caractère en pixels GUI (hors page ascii : 6, comme un glyphe moyen).
    pub fn char_advance(&self, c: char) -> i32 {
        if c == ' ' {
            return 4;
        }
        glyph_index(c).map(|i| self.advance[i] as i32).unwrap_or(6)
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
            w += self.char_advance(c);
        }
        w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_coherente() {
        for line in ASCII_PAGE {
            assert_eq!(line.chars().count(), 16);
        }
        assert_eq!(glyph_index('A'), Some(65));
        assert_eq!(glyph_index('é'), Some(8 * 16 + 2));
        assert_eq!(glyph_index('À'), Some(0));
        assert_eq!(glyph_index('€'), None);
    }

    #[test]
    fn largeur_depuis_image_hd() {
        // Cellules 16x16 (pack HD) : un glyphe de 10 px -> 5 px de police + 1.
        let mut img = RgbaImage::new(256, 256);
        for y in 0..14 {
            for x in 0..10 {
                img.put_pixel(65 % 16 * 16 + x, 65 / 16 * 16 + y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let m = FontMetrics::from_image(Some(&img));
        assert_eq!(m.char_advance('A'), 6);
        assert_eq!(m.char_advance('B'), 1);
        assert_eq!(FontMetrics::from_image(None).char_advance('x'), 6);
    }
}
