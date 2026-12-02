//! Thème sombre « fer et rouille » et polices du système (aucune police embarquée).
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use std::path::PathBuf;
use std::sync::Arc;

/// Couleur opaque depuis 0xRRGGBB.
pub const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub const BG: Color32 = hex(0x111318);
pub const SIDEBAR: Color32 = hex(0x0B0D10);
pub const CARD: Color32 = hex(0x1A1D23);
pub const CARD_HI: Color32 = hex(0x22262E);
pub const BORDER: Color32 = hex(0x2B3038);
pub const FIELD: Color32 = hex(0x0D0F13);
pub const TEXT: Color32 = hex(0xE7E9EC);
pub const MUTED: Color32 = hex(0x9AA1AB);
pub const FAINT: Color32 = hex(0x666D78);
pub const ACCENT: Color32 = hex(0xD06A2E);
pub const ACCENT_HI: Color32 = hex(0xE27C3E);
pub const OK: Color32 = hex(0x68B874);
pub const WARN: Color32 = hex(0xE2B04A);
pub const ERR: Color32 = hex(0xE5624F);

/// Famille de la police semi-grasse des titres.
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, bold())
}

/// Premier fichier de police existant parmi les candidats.
fn find(cands: &[PathBuf]) -> Option<Vec<u8>> {
    cands.iter().find_map(|p| std::fs::read(p).ok())
}

fn system_fonts() -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let mut regular = Vec::new();
    let mut semibold = Vec::new();
    let mut mono = Vec::new();
    let mut symbols = Vec::new();
    if let Some(p) = std::env::var_os("FERROCUBE_LAUNCHER_FONT") {
        regular.push(PathBuf::from(p));
    }
    if cfg!(windows) {
        let win = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let f = win.join("Fonts");
        regular.extend([f.join("segoeui.ttf"), f.join("arial.ttf"), f.join("tahoma.ttf")]);
        semibold.extend([f.join("seguisb.ttf"), f.join("segoeuib.ttf"), f.join("arialbd.ttf")]);
        mono.extend([f.join("CascadiaMono.ttf"), f.join("consola.ttf"), f.join("cour.ttf")]);
        symbols.extend([f.join("seguisym.ttf")]);
    } else {
        for base in ["/usr/share/fonts/truetype", "/usr/share/fonts/TTF", "/usr/share/fonts"] {
            let b = PathBuf::from(base);
            regular.extend([
                b.join("dejavu/DejaVuSans.ttf"),
                b.join("DejaVuSans.ttf"),
                b.join("noto/NotoSans-Regular.ttf"),
                b.join("liberation/LiberationSans-Regular.ttf"),
            ]);
            semibold.extend([b.join("dejavu/DejaVuSans-Bold.ttf"), b.join("DejaVuSans-Bold.ttf"), b.join("noto/NotoSans-SemiBold.ttf")]);
            mono.extend([
                b.join("dejavu/DejaVuSansMono.ttf"),
                b.join("DejaVuSansMono.ttf"),
                b.join("liberation/LiberationMono-Regular.ttf"),
            ]);
        }
        regular.extend(["/System/Library/Fonts/Supplemental/Arial.ttf", "/Library/Fonts/Arial.ttf"].map(PathBuf::from));
        semibold.extend(["/System/Library/Fonts/Supplemental/Arial Bold.ttf"].map(PathBuf::from));
        mono.extend(["/System/Library/Fonts/Supplemental/Courier New.ttf"].map(PathBuf::from));
    }
    (regular, semibold, mono, symbols)
}

/// Charge les polices du système ; erreur claire si aucune n'est trouvée.
pub fn install_fonts(ctx: &egui::Context) -> Result<(), String> {
    let (regular, semibold, mono, symbols) = system_fonts();
    let Some(rdata) = find(&regular) else {
        return Err(
            "Aucune police système utilisable trouvée. Indiquez un fichier .ttf avec la variable d'environnement FERROCUBE_LAUNCHER_FONT."
                .into(),
        );
    };
    let mut defs = FontDefinitions::empty();
    let mut add = |key: &str, data: Vec<u8>| {
        defs.font_data.insert(key.to_string(), Arc::new(FontData::from_owned(data)));
    };
    add("regular", rdata);
    let bold_key = match find(&semibold) {
        Some(d) => {
            add("semibold", d);
            "semibold"
        }
        None => "regular",
    };
    let mono_key = match find(&mono) {
        Some(d) => {
            add("mono", d);
            "mono"
        }
        None => "regular",
    };
    let sym = find(&symbols).map(|d| add("symbols", d)).is_some();
    let with_sym = |k: &str| {
        let mut v = vec![k.to_string()];
        if sym {
            v.push("symbols".into());
        }
        v
    };
    defs.families.insert(FontFamily::Proportional, with_sym("regular"));
    defs.families.insert(FontFamily::Monospace, with_sym(mono_key));
    defs.families.insert(bold(), with_sym(bold_key));
    ctx.set_fonts(defs);
    Ok(())
}

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(24.0, bold())),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.interact_size.y = 32.0;
    style.spacing.text_edit_width = 260.0;
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = CARD_HI;
    v.override_text_color = None;
    v.hyperlink_color = ACCENT_HI;
    v.selection.bg_fill = hex(0x7A3C18);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT_HI);
    let r = CornerRadius::same(6);
    for (w, fill, stroke) in [
        (&mut v.widgets.noninteractive, CARD, BORDER),
        (&mut v.widgets.inactive, hex(0x2A2F37), hex(0x343A43)),
        (&mut v.widgets.hovered, hex(0x353B45), hex(0x4A515C)),
        (&mut v.widgets.active, hex(0x3F4651), ACCENT),
        (&mut v.widgets.open, hex(0x2A2F37), BORDER),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0_f32, stroke);
        w.corner_radius = r;
    }
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    ctx.set_style(style);
}
