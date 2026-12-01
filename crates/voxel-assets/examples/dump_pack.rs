//! Génère le pack original complet, mesure le temps et écrit des planches de contact
//! dans `run/asset-preview/` (revue visuelle). Usage :
//! `cargo run --release -p voxel-assets --example dump_pack [dossier_sortie]`
use image::{imageops, Rgba, RgbaImage};
use std::time::Instant;
use voxel_assets::{atlas, fallback, texgen, RawPack};
use voxel_core::registry;

fn all_atlas_names() -> Vec<String> {
    let reg = registry();
    let mut names: Vec<String> = texgen::blocks::known_names().into_iter().map(|n| format!("block/{n}")).collect();
    for b in &reg.blocks {
        names.push(format!("block/{}", b.name));
    }
    for i in reg.items.iter().flatten() {
        names.push(format!("item/{}", i.name));
    }
    for n in
        ["bow_pulling_0", "bow_pulling_1", "bow_pulling_2", "leather_helmet_overlay", "potion_overlay", "spawn_egg", "spawn_egg_overlay"]
    {
        names.push(format!("item/{n}"));
    }
    names.extend((0..32).map(|i| format!("item/compass_{i:02}")));
    names.extend((0..64).map(|i| format!("item/clock_{i:02}")));
    names.sort();
    names.dedup();
    names
}

/// Planche : textures mises à l'échelle `scale`, `per_row` par ligne, sur fond damier.
fn contact(images: &[&RgbaImage], scale: u32, per_row: u32) -> RgbaImage {
    let cell = 16 * scale + 4;
    let rows = (images.len() as u32).div_ceil(per_row).max(1);
    let mut out = RgbaImage::from_fn(per_row * cell, rows * cell, |x, y| {
        if ((x / 8) + (y / 8)) % 2 == 0 {
            Rgba([60, 60, 70, 255])
        } else {
            Rgba([80, 80, 90, 255])
        }
    });
    for (i, img) in images.iter().enumerate() {
        let frame = imageops::crop_imm(*img, 0, 0, img.width().min(16), img.width().min(img.height()).min(16)).to_image();
        let big = imageops::resize(&frame, 16 * scale, 16 * scale, imageops::FilterType::Nearest);
        let (x, y) = ((i as u32 % per_row) * cell + 2, (i as u32 / per_row) * cell + 2);
        imageops::overlay(&mut out, &big, x as i64, y as i64);
    }
    out
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "run/asset-preview".into());
    std::fs::create_dir_all(&out).expect("dossier de sortie");
    let names = all_atlas_names();
    let _ = registry();

    let t0 = Instant::now();
    let mut pack = RawPack::default();
    fallback::fill_missing(&mut pack);
    let t_fill = t0.elapsed();
    fallback::ensure_textures(&mut pack, &names);
    let t_ensure = t0.elapsed();
    let atlas = atlas::build_atlas(&pack, &names);
    let t_total = t0.elapsed();
    println!(
        "pack original : {} textures, {} évènements sonores, atlas {}x{} ({} sprites)",
        pack.textures.len(),
        pack.sounds.events.len(),
        atlas.width,
        atlas.height,
        atlas.sprites.len()
    );
    println!(
        "temps : fill_missing (hors atlas + sons) {:.0} ms, ensure_textures {:.0} ms, build_atlas {:.0} ms, total {:.0} ms",
        t_fill.as_secs_f64() * 1e3,
        (t_ensure - t_fill).as_secs_f64() * 1e3,
        (t_total - t_ensure).as_secs_f64() * 1e3,
        t_total.as_secs_f64() * 1e3
    );

    atlas.image.save(format!("{out}/atlas.png")).expect("écriture");
    let blocks: Vec<&RgbaImage> = names.iter().filter(|n| n.starts_with("block/")).filter_map(|n| pack.textures.get(n)).collect();
    let items: Vec<&RgbaImage> = names.iter().filter(|n| n.starts_with("item/")).filter_map(|n| pack.textures.get(n)).collect();
    for (k, chunk) in blocks.chunks(240).enumerate() {
        contact(chunk, 3, 20).save(format!("{out}/blocks_{k}.png")).expect("écriture");
    }
    for (k, chunk) in items.chunks(240).enumerate() {
        contact(chunk, 3, 20).save(format!("{out}/items_{k}.png")).expect("écriture");
    }
    for n in fallback::offatlas_textures() {
        if let Some(img) = pack.textures.get(&n) {
            let scale = if img.width() <= 64 { 4 } else { 2 };
            let big = imageops::resize(img, img.width() * scale, img.height() * scale, imageops::FilterType::Nearest);
            big.save(format!("{out}/{}.png", n.replace('/', "__"))).expect("écriture");
        }
    }
    println!("aperçus écrits dans {out}/");
}
