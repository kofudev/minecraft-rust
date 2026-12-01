//! Texte bitmap vanilla (`font/ascii.png`, grille 16x16) : ombre, codes `§`, largeurs.
//!
//! Disposition des glyphes = fournisseur « bitmap » de `font/default.json` 1.16.5 :
//! ASCII imprimable à sa place (0x20..0x7E), lettres accentuées des lignes 0, 1 et 8..10
//! (CP437 étendu). Les largeurs viennent de `assets.font.advance` indexé par **case**.
use super::draw::{argb, Blend, DrawList, TexId};
use voxel_assets::FontMetrics;

/// Hauteur d'une ligne de texte vanilla (`fontHeight`).
pub const LINE_HEIGHT: i32 = 9;

/// Caractères des lignes non ASCII de `ascii.png` (1.16.5), indexés par case (ligne*16+colonne).
const EXTRA_ROWS: [(u8, &str); 10] = [
    (0, "ÀÁÂÈÊËÍÓÔÕÚßãõğİ"),
    (1, "ıŒœŞşŴŵžȇ"),
    (8, "ÇüéâäàåçêëèïîìÄÅ"),
    (9, "ÉæÆôöòûùÿÖÜø£Ø×ƒ"),
    (10, "áíóúñÑªº¿®¬½¼¡«»"),
    (11, "░▒▓│┤╡╢╖╕╣║╗╝╜╛┐"),
    (12, "└┴┬├─┼╞╟╚╔╩╦╠═╬╧"),
    (13, "╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀"),
    (14, "αβΓπΣσμτΦΘΩδ∞∅∈∩"),
    (15, "≡±≥≤⌠⌡÷≈°∙\u{0}√ⁿ²■"),
];

/// Case de `ascii.png` pour un caractère (None : absent de la police bitmap).
pub fn glyph_index(c: char) -> Option<u8> {
    let u = c as u32;
    if (0x20..=0x7E).contains(&u) {
        return Some(u as u8);
    }
    if c == '\u{0}' {
        return None;
    }
    for (row, chars) in EXTRA_ROWS {
        for (col, ch) in chars.chars().enumerate() {
            if ch == c && ch != '\u{0}' {
                return Some(row * 16 + col as u8);
            }
        }
    }
    // Repli lisible : lettre de base sans accent (Î -> I, Û -> U...), sinon '?'.
    let base = match c {
        'Î' | 'Ï' | 'Ì' => 'I',
        'Û' | 'Ù' => 'U',
        'Ã' | 'Ä' => 'A',
        'Ò' | 'Ö' => 'O',
        'Ÿ' => 'Y',
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        '…' => '.',
        '\u{a0}' | '\u{202f}' => ' ',
        '–' | '—' => '-',
        _ => '?',
    };
    Some(base as u8)
}

/// Couleurs des codes `§0`..`§f` (ChatFormatting vanilla).
pub const FORMAT_COLORS: [u32; 16] = [
    0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555,
    0xFF55FF, 0xFFFF55, 0xFFFFFF,
];

/// Avance d'un caractère (pixels GUI) ; gras +1.
pub fn char_advance(font: &FontMetrics, c: char) -> i32 {
    if c == ' ' {
        return 4;
    }
    match glyph_index(c) {
        Some(i) => font.advance[i as usize] as i32,
        None => 6,
    }
}

/// Largeur d'une chaîne, codes `§` interprétés (gras compris), comme `TextRenderer.getWidth`.
pub fn width(font: &FontMetrics, s: &str) -> i32 {
    let mut w = 0;
    let mut bold = false;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            match it.next().map(|c| c.to_ascii_lowercase()) {
                Some('l') => bold = true,
                Some('r') => bold = false,
                Some(c) if c.is_ascii_hexdigit() => bold = false,
                _ => {}
            }
            continue;
        }
        w += char_advance(font, c) + bold as i32;
    }
    w
}

/// Retire les codes de formatage.
pub fn strip_format(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            it.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// Coupe le texte pour tenir dans `max` pixels (sans couper les codes).
pub fn trim_to_width(font: &FontMetrics, s: &str, max: i32) -> String {
    let mut out = String::new();
    let mut w = 0;
    let mut it = s.chars().peekable();
    let mut bold = false;
    while let Some(c) = it.next() {
        if c == '§' {
            if let Some(n) = it.next() {
                match n.to_ascii_lowercase() {
                    'l' => bold = true,
                    'r' => bold = false,
                    c if c.is_ascii_hexdigit() => bold = false,
                    _ => {}
                }
                out.push(c);
                out.push(n);
            }
            continue;
        }
        let a = char_advance(font, c) + bold as i32;
        if w + a > max {
            break;
        }
        w += a;
        out.push(c);
    }
    out
}

/// Découpe en lignes de largeur max (retour aux espaces, comme `wrapLines`), en
/// propageant le dernier code de couleur actif.
pub fn wrap(font: &FontMetrics, s: &str, max: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in s.split('\n') {
        let mut line = String::new();
        let mut line_w = 0;
        let mut active_fmt = String::new();
        for word in para.split(' ') {
            let ww = width(font, word);
            let sep = if line.is_empty() { 0 } else { 4 };
            if !line.is_empty() && line_w + sep + ww > max {
                lines.push(std::mem::take(&mut line));
                line.push_str(&active_fmt);
                line_w = 0;
            } else if !line.is_empty() || line_w > 0 {
                line.push(' ');
                line_w += sep;
            }
            if ww > max {
                // Mot trop long : coupure brutale.
                let mut cur = String::new();
                let mut cw = 0;
                for c in word.chars() {
                    let a = char_advance(font, c);
                    if cw + a > max && !cur.is_empty() {
                        line.push_str(&cur);
                        lines.push(std::mem::take(&mut line));
                        cur.clear();
                        cw = 0;
                    }
                    cur.push(c);
                    cw += a;
                }
                line.push_str(&cur);
                line_w = cw;
            } else {
                line.push_str(word);
                line_w += ww;
            }
            // Dernier code actif du mot.
            let mut it = word.chars();
            while let Some(c) = it.next() {
                if c == '§' {
                    if let Some(n) = it.next() {
                        if n == 'r' {
                            active_fmt.clear();
                        } else {
                            active_fmt.push('§');
                            active_fmt.push(n);
                        }
                    }
                }
            }
        }
        lines.push(line);
    }
    lines
}

/// Style courant pendant le dessin.
#[derive(Clone, Copy)]
struct Style {
    color: u32,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    obfuscated: bool,
}

/// Dessine `s` à (x, y) ; `color` ARGB (alpha 0 => opaque, comme vanilla qui force 0xFF
/// si l'alpha est nul). Retourne l'abscisse de fin.
pub fn draw(list: &mut DrawList, font: &FontMetrics, s: &str, x: f32, y: f32, color: u32, shadow: bool) -> f32 {
    let font_tex = list.tex("font/ascii");
    let color = if color & 0xFC00_0000 == 0 { color | 0xFF00_0000 } else { color };
    if shadow {
        // Ombre : couleur/4 décalée d'un pixel (TextRenderer.drawWithShadow).
        let sc = (color & 0xFF00_0000) | ((color & 0x00FC_FCFC) >> 2);
        draw_layer(list, font, font_tex, s, x + 1.0, y + 1.0, sc, true);
    }
    draw_layer(list, font, font_tex, s, x, y, color, false)
}

#[allow(clippy::too_many_arguments)]
fn draw_layer(list: &mut DrawList, font: &FontMetrics, tex: TexId, s: &str, x: f32, y: f32, base: u32, is_shadow: bool) -> f32 {
    let alpha = base & 0xFF00_0000;
    let mut st = Style { color: base, bold: false, italic: false, underline: false, strike: false, obfuscated: false };
    let mut cx = x;
    let mut it = s.chars();
    let mut seed: u32 = 0x9E37_79B9;
    while let Some(c) = it.next() {
        if c == '§' {
            let Some(code) = it.next() else { break };
            let code = code.to_ascii_lowercase();
            if let Some(i) = code.to_digit(16) {
                let rgb = FORMAT_COLORS[i as usize];
                let rgb = if is_shadow { (rgb & 0xFCFCFC) >> 2 } else { rgb };
                st = Style { color: alpha | rgb, bold: false, italic: false, underline: false, strike: false, obfuscated: false };
            } else {
                match code {
                    'k' => st.obfuscated = true,
                    'l' => st.bold = true,
                    'm' => st.strike = true,
                    'n' => st.underline = true,
                    'o' => st.italic = true,
                    'r' => st = Style { color: base, bold: false, italic: false, underline: false, strike: false, obfuscated: false },
                    _ => {}
                }
            }
            continue;
        }
        let mut ch = c;
        if st.obfuscated && c != ' ' {
            // Caractère aléatoire de même largeur (approximation de l'effet vanilla).
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let w = char_advance(font, c);
            for k in 0..16 {
                let cand = (33 + ((seed >> 8) + k) % 94) as u8 as char;
                if char_advance(font, cand) == w {
                    ch = cand;
                    break;
                }
            }
        }
        let adv = char_advance(font, ch) as f32;
        if ch != ' ' {
            if let Some(gi) = glyph_index(ch) {
                let col = (gi % 16) as f32;
                let row = (gi / 16) as f32;
                let (u0, v0) = (col / 16.0, row / 16.0);
                let (u1, v1) = ((col + 1.0) / 16.0, (row + 1.0) / 16.0);
                let skew = if st.italic { 1.0 } else { 0.0 };
                let c4 = argb(st.color);
                let draw_glyph = |list: &mut DrawList, ox: f32| {
                    list.quad(
                        tex,
                        Blend::Alpha,
                        [[cx + ox + skew, y], [cx + ox - skew, y + 8.0], [cx + ox + 8.0 - skew, y + 8.0], [cx + ox + 8.0 + skew, y]],
                        [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
                        [c4; 4],
                    );
                };
                draw_glyph(list, 0.0);
                if st.bold {
                    draw_glyph(list, 1.0);
                }
            }
        }
        let full = adv + st.bold as i32 as f32;
        if st.strike {
            list.fill_f(cx - 1.0, y + 3.5, cx + full, y + 4.5, argb(st.color));
        }
        if st.underline {
            list.fill_f(cx - 1.0, y + 8.0, cx + full, y + 9.0, argb(st.color));
        }
        cx += full;
    }
    cx
}

/// Texte centré horizontalement sur `cx` (`drawCenteredText` vanilla, avec ombre).
pub fn draw_centered(list: &mut DrawList, font: &FontMetrics, s: &str, cx: i32, y: i32, color: u32) {
    let w = width(font, s);
    draw(list, font, s, (cx - w / 2) as f32, y as f32, color, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> FontMetrics {
        // Glyphes de 5 px (avance 6) sauf espace (4), 'i' (2), 'l' (3), comme la police vanilla.
        let mut f = FontMetrics::from_image(None);
        f.advance = [6u8; 256];
        f.advance[b' ' as usize] = 4;
        f.advance[b'i' as usize] = 2;
        f.advance[b'l' as usize] = 3;
        f.advance[b'!' as usize] = 2;
        f
    }

    #[test]
    fn glyph_table_matches_vanilla_layout() {
        assert_eq!(glyph_index('A'), Some(65));
        assert_eq!(glyph_index(' '), Some(32));
        assert_eq!(glyph_index('~'), Some(126));
        // Lettres françaises : lignes 8-9 (CP437) et ligne 0.
        assert_eq!(glyph_index('é'), Some(8 * 16 + 2));
        assert_eq!(glyph_index('à'), Some(8 * 16 + 5));
        assert_eq!(glyph_index('ç'), Some(8 * 16 + 7));
        assert_eq!(glyph_index('è'), Some(8 * 16 + 10));
        assert_eq!(glyph_index('É'), Some(9 * 16));
        assert_eq!(glyph_index('ô'), Some(9 * 16 + 3));
        assert_eq!(glyph_index('À'), Some(0));
        assert_eq!(glyph_index('È'), Some(3));
        assert_eq!(glyph_index('œ'), Some(16 + 2));
        assert_eq!(glyph_index('«'), Some(10 * 16 + 14));
        // Absent : repli lisible.
        assert_eq!(glyph_index('Î'), Some(b'I'));
        assert_eq!(glyph_index('中'), Some(b'?'));
    }

    #[test]
    fn text_width_ignores_formatting_and_counts_bold() {
        let f = metrics();
        assert_eq!(width(&f, "Ab"), 12);
        assert_eq!(width(&f, "i l"), 2 + 4 + 3);
        assert_eq!(width(&f, "§eAb"), 12);
        assert_eq!(width(&f, "§lAb"), 14);
        assert_eq!(width(&f, "§lA§rb"), 13);
        assert_eq!(width(&f, ""), 0);
        assert_eq!(strip_format("§cRouge§r normal"), "Rouge normal");
    }

    #[test]
    fn wrap_and_trim() {
        let f = metrics();
        let lines = wrap(&f, "aaa bbb ccc", 40);
        assert_eq!(lines, vec!["aaa bbb".to_string(), "ccc".to_string()]);
        assert!(lines.iter().all(|l| width(&f, l) <= 40));
        // La couleur active est propagée à la ligne suivante.
        let lines = wrap(&f, "§caaa bbb ccc", 40);
        assert_eq!(lines[1], "§cccc");
        assert_eq!(trim_to_width(&f, "abcdef", 20), "abc");
        assert_eq!(wrap(&f, "a\nb", 100), vec!["a".to_string(), "b".to_string()]);
    }
}
