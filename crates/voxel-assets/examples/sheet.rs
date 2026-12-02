//! Planche-contact des textures générées (revue visuelle avant/après).
//!
//! `cargo run -p voxel-assets --example sheet -- <sortie.png> <item|block|entity|gui>:<nom> ...`
//! Chaque texture est agrandie (×6 pour les items et blocs 16x16, ×2 pour les autres) sur un damier.
use image::{imageops, Rgba, RgbaImage};
use voxel_assets::texgen;

fn load(spec: &str) -> Option<RgbaImage> {
    let (kind, name) = spec.split_once(':')?;
    let img = match kind {
        "item" => texgen::items::generate(name).img,
        "block" => {
            let t = texgen::blocks::generate(name).img;
            let w = t.width();
            imageops::crop_imm(&t, 0, 0, w, w).to_image() // première image d'une animation
        }
        "entity" => texgen::entity::generate(name),
        "gui" => texgen::gui::generate(name)?,
        _ => return None,
    };
    Some(img)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("chemin de sortie");
    let specs: Vec<String> = args.collect();
    let imgs: Vec<RgbaImage> = specs
        .iter()
        .filter_map(|s| {
            let i = load(s);
            if i.is_none() {
                eprintln!("ignoré : {s}");
            }
            i
        })
        .map(|i| {
            let k = if i.width() <= 16 {
                6
            } else if i.width() <= 64 {
                3
            } else {
                1
            };
            imageops::resize(&i, i.width() * k, i.height() * k, imageops::FilterType::Nearest)
        })
        .collect();
    let cols = 8.min(imgs.len().max(1));
    let cell_w = imgs.iter().map(|i| i.width()).max().unwrap_or(16) + 8;
    let cell_h = imgs.iter().map(|i| i.height()).max().unwrap_or(16) + 8;
    let rows = imgs.len().div_ceil(cols);
    let mut sheet = RgbaImage::from_fn(cell_w * cols as u32, cell_h * rows.max(1) as u32, |x, y| {
        if (x / 8 + y / 8) % 2 == 0 {
            Rgba([0x8B, 0x8B, 0x8B, 255])
        } else {
            Rgba([0x9E, 0x9E, 0x9E, 255])
        }
    });
    for (n, img) in imgs.iter().enumerate() {
        let (cx, cy) = ((n % cols) as u32 * cell_w + 4, (n / cols) as u32 * cell_h + 4);
        imageops::overlay(&mut sheet, img, cx as i64, cy as i64);
    }
    sheet.save(&out).expect("écriture");
    println!("{out} : {} textures", imgs.len());
}
