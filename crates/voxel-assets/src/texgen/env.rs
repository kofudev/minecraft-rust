//! Environnement (`environment/*`), effets plein écran (`misc/*`) et particules
//! (`particle/*`, hors atlas blocs : le client peut construire son atlas de particules).
//!
//! Liste des particules produites (tailles) : `generic_0..7`, `splash_0..3`, `bubble`,
//! `bubble_pop_0..4`, `flame`, `soul_fire_flame`, `lava`, `big_smoke_0..11`, `critical_hit`,
//! `enchanted_hit`, `damage`, `heart`, `angry`, `note`, `effect_0..7`, `spell_0..7`,
//! `spark_0..7`, `glitter_0..7`, `drip_hang`, `drip_fall`, `drip_land` (8x8) ;
//! `explosion_0..15`, `sweep_0..7` (16x16).
use super::*;

const PARTICLES_8: &[(&str, u32)] =
    &[("generic", 8), ("splash", 4), ("bubble_pop", 5), ("big_smoke", 12), ("effect", 8), ("spell", 8), ("spark", 8), ("glitter", 8)];
const PARTICLES_SINGLE: &[&str] = &[
    "bubble",
    "flame",
    "soul_fire_flame",
    "lava",
    "critical_hit",
    "enchanted_hit",
    "damage",
    "heart",
    "angry",
    "note",
    "drip_hang",
    "drip_fall",
    "drip_land",
];

/// Noms complets (avec dossier) de toutes les textures produites par ce module.
pub fn names() -> Vec<String> {
    let mut v: Vec<String> =
        ["sun", "moon_phases", "clouds", "rain", "snow", "end_sky"].iter().map(|n| format!("environment/{n}")).collect();
    for n in ["underwater", "vignette", "shadow", "pumpkinblur", "enchanted_item_glint", "white"] {
        v.push(format!("misc/{n}"));
    }
    for (p, n) in PARTICLES_8 {
        v.extend((0..*n).map(|i| format!("particle/{p}_{i}")));
    }
    v.extend(PARTICLES_SINGLE.iter().map(|p| format!("particle/{p}")));
    v.extend((0..16).map(|i| format!("particle/explosion_{i}")));
    v.extend((0..8).map(|i| format!("particle/sweep_{i}")));
    v
}

pub fn generate(kind: &str, name: &str) -> Option<RgbaImage> {
    let mut r = Rng::from_name(&format!("{kind}/{name}"));
    match kind {
        "environment" => environment(name, &mut r),
        "misc" => misc(name, &mut r),
        "particle" => particle(name, &mut r),
        _ => None,
    }
}

fn environment(name: &str, r: &mut Rng) -> Option<RgbaImage> {
    Some(match name {
        "sun" => {
            // Soleil 32x32 : disque carré lumineux centré (le ciel l'additionne).
            let mut img = new_img(32, 32);
            img.rect(8, 8, 16, 16, rgb(0xFFF2A0));
            img.rect(10, 10, 12, 12, rgb(0xFFFAD8));
            img.frame(8, 8, 16, 16, rgb(0xF8D860));
            {
                img.rect(14, 3, 4, 3, rgb(0xC8A040));
                img.rect(14, 26, 4, 3, rgb(0xC8A040));
                img.rect(3, 14, 3, 4, rgb(0xC8A040));
                img.rect(26, 14, 3, 4, rgb(0xC8A040));
            }
            img
        }
        "moon_phases" => {
            // 4x2 phases de 32x32 (pleine lune en 0, nouvelle lune en 4).
            let mut img = new_img(128, 64);
            for p in 0..8i32 {
                let (ox, oy) = ((p % 4) * 32, (p / 4) * 32);
                for y in 0..12 {
                    for x in 0..12 {
                        let fx = (x as f32 + 0.5) / 12.0;
                        // Phases 1..3 : l'ombre gagne par la droite ; 5..7 : elle se retire par la gauche.
                        let shadowed = match p {
                            0 => false,
                            4 => true,
                            1..=3 => fx > 1.0 - p as f32 / 4.0,
                            _ => fx < (8 - p) as f32 / 4.0,
                        };
                        let base = if (x * 5 + y * 3) % 7 == 0 { rgb(0xB8BCC8) } else { rgb(0xE0E4F0) };
                        img.put(ox + 10 + x, oy + 10 + y, if shadowed { rgb(0x20222C) } else { base });
                    }
                }
            }
            img
        }
        "clouds" => {
            // Motif 256x256 blanc/transparent : 1 pixel = 1 cellule de nuage (12 blocs).
            let f = fbm(r, 256, 256, &[(64, 0.5), (32, 0.6), (16, 0.4), (8, 0.25)]);
            let mut img = new_img(256, 256);
            for y in 0..256 {
                for x in 0..256 {
                    if f.get(x, y) > 0.6 {
                        img.put(x, y, WHITE);
                    }
                }
            }
            img
        }
        "rain" | "snow" => {
            // 64x256 : 4 colonnes de gouttes/flocons défilant verticalement.
            let mut img = new_img(64, 256);
            let snow = name == "snow";
            for _ in 0..if snow { 260 } else { 160 } {
                let (x, y) = (r.range(0, 64), r.range(0, 256));
                if snow {
                    img.put(x, y, [240, 244, 255, 230]);
                    if r.chance(0.4) {
                        img.put(x + 1, y, [220, 228, 250, 200]);
                    }
                } else {
                    let len = r.range(4, 10);
                    for k in 0..len {
                        img.put(x, (y + k) % 256, [120, 150, 230, (90 + k * 12) as u8]);
                    }
                }
            }
            img
        }
        "end_sky" => {
            let mut img = noise_tex(r, 128, 128, rgb(0x2A2030), 0.7, 1.3, 5);
            for _ in 0..60 {
                img.put(r.range(0, 128), r.range(0, 128), rgb(0x8A7A9A));
            }
            img
        }
        _ => return None,
    })
}

fn radial(size: u32, f: impl Fn(f32) -> C) -> RgbaImage {
    let mut img = new_img(size, size);
    let c = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = ((x as f32 + 0.5 - c) / c, (y as f32 + 0.5 - c) / c);
            img.put(x as i32, y as i32, f((dx * dx + dy * dy).sqrt()));
        }
    }
    img
}

fn misc(name: &str, r: &mut Rng) -> Option<RgbaImage> {
    Some(match name {
        "missing" => crate::fallback::missing_texture(),
        "white" => filled(16, 16, WHITE),
        // Vignette : noir au bord (le client l'applique en multiplicatif inverse comme vanilla).
        "vignette" => radial(256, |d| {
            let v = (d.clamp(0.0, 1.4) / 1.4).powf(1.8);
            let g = (v * 255.0) as u8;
            [g, g, g, 255]
        }),
        "shadow" => radial(32, |d| [0, 0, 0, ((1.0 - d).clamp(0.0, 1.0) * 200.0) as u8]),
        "underwater" => {
            let mut img = noise_tex(r, 64, 64, rgb(0x3A5A8A), 0.7, 1.3, 5);
            map_px(&mut img, |_, _, c| alpha(c, 110));
            img
        }
        "pumpkinblur" => {
            let mut img = filled(256, 256, [12, 6, 0, 255]);
            // Deux fentes « yeux » et une bouche, bords flous.
            for (cx, cy, rx, ry) in [(80.0, 100.0, 40.0, 30.0), (176.0, 100.0, 40.0, 30.0), (128.0, 190.0, 80.0, 18.0)] {
                for y in 0..256 {
                    for x in 0..256 {
                        let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
                        let d = (dx * dx + dy * dy).sqrt();
                        if d < 1.3 {
                            let a = ((d - 0.8) / 0.5).clamp(0.0, 1.0);
                            let cur = img.at(x, y)[3] as f32 / 255.0;
                            img.put(x, y, [12, 6, 0, (cur.min(a) * 255.0) as u8]);
                        }
                    }
                }
            }
            img
        }
        "enchanted_item_glint" => {
            let mut img = new_img(64, 64);
            for y in 0..64 {
                for x in 0..64 {
                    let v = (((x + y) as f32 * 0.35).sin() * 0.5 + 0.5) * (((x as f32 - y as f32) * 0.12).sin() * 0.5 + 0.5);
                    let g = (v * 255.0) as u8;
                    img.put(x, y, [g / 2 + g / 4, g / 3, g, 255]);
                }
            }
            img
        }
        _ => return None,
    })
}

fn puff(r: &mut Rng, size: u32, c: C, radius: f32, soft: bool) -> RgbaImage {
    let mut img = new_img(size, size);
    let mid = size as f32 / 2.0;
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let (dx, dy) = (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
            let d = (dx * dx + dy * dy).sqrt();
            if d <= radius + if soft { r.f() * 0.8 } else { 0.0 } {
                let s = 1.15 - 0.35 * (d / radius.max(0.1)) - if dx + dy > 0.0 { 0.1 } else { 0.0 };
                img.put(x, y, shade(c, s));
            }
        }
    }
    img
}

fn particle(name: &str, r: &mut Rng) -> Option<RgbaImage> {
    let (stem, idx) = match name.rsplit_once('_') {
        Some((s, n)) if n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() => (s, n.parse::<u32>().unwrap_or(0)),
        _ => (name, 0),
    };
    Some(match stem {
        // Gris clair (teinté par le client selon la particule), du plus gros au plus petit.
        "generic" => puff(r, 8, gray(220), 3.6 - idx as f32 * 0.4, true),
        "big_smoke" => puff(r, 8, gray(200 - (idx * 6) as u8), 3.8 - idx as f32 * 0.22, true),
        "effect" | "spell" => {
            let mut img = new_img(8, 8);
            let s = 3 - (idx as i32) / 3;
            img.line(4 - s, 4, 4 + s, 4, gray(230));
            img.line(4, 4 - s, 4, 4 + s, gray(230));
            if stem == "spell" {
                img.put(4 - s, 4 - s, gray(200));
                img.put(4 + s, 4 + s, gray(200));
            }
            img
        }
        "spark" | "glitter" => {
            let mut img = new_img(8, 8);
            let s = 3 - (idx as i32) / 3;
            img.line(4 - s, 4 - s, 4 + s, 4 + s, WHITE);
            img.line(4 - s, 4 + s, 4 + s, 4 - s, WHITE);
            img
        }
        "splash" => {
            let mut img = new_img(8, 8);
            for _ in 0..(6 - idx) {
                img.put(r.range(1, 7), r.range(1, 7), [200, 220, 255, 230]);
            }
            img
        }
        "bubble" => {
            let mut img = new_img(8, 8);
            img.disc(4.0, 4.0, 3.0, [160, 200, 255, 200]);
            img.disc(4.0, 4.0, 2.0, [200, 230, 255, 90]);
            img.put(3, 2, WHITE);
            img
        }
        "bubble_pop" => {
            let mut img = new_img(8, 8);
            let s = 1 + idx as i32 / 2;
            for (dx, dy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                img.put(4 + dx * s, 4 + dy * s, [200, 230, 255, 220]);
            }
            img
        }
        "flame" => puff(r, 8, rgb(0xF8A030), 3.0, false),
        "soul_fire_flame" => puff(r, 8, rgb(0x40D8E0), 3.0, false),
        "lava" => puff(r, 8, rgb(0xF06A10), 2.2, false),
        "critical_hit" | "enchanted_hit" | "damage" => {
            let mut img = new_img(8, 8);
            img.line(1, 4, 6, 4, gray(240));
            img.line(4, 1, 4, 6, gray(240));
            img
        }
        "heart" | "angry" => {
            let mut img = new_img(8, 8);
            let c = if stem == "heart" { rgb(0xE02030) } else { rgb(0x6A0A0A) };
            img.rect(1, 1, 2, 2, c);
            img.rect(5, 1, 2, 2, c);
            img.rect(1, 3, 6, 2, c);
            img.rect(2, 5, 4, 1, c);
            img.rect(3, 6, 2, 1, c);
            img
        }
        "note" => {
            let mut img = new_img(8, 8);
            img.vline(5, 1, 5, gray(235));
            img.rect(2, 5, 3, 2, gray(235));
            img.hline(5, 1, 2, gray(235));
            img
        }
        "drip_hang" | "drip_fall" | "drip_land" => {
            let mut img = new_img(8, 8);
            match stem {
                "drip_hang" => img.rect(3, 0, 2, 3, gray(230)),
                "drip_fall" => img.rect(3, 2, 2, 4, gray(230)),
                _ => img.rect(1, 6, 6, 1, gray(230)),
            }
            img
        }
        "explosion" => {
            let t = idx as f32 / 15.0;
            let c = mix(rgb(0xF0E0C0), rgb(0x6A6A6A), t);
            puff(r, 16, c, 7.5 - t * 3.0, true)
        }
        "sweep" => {
            let mut img = new_img(16, 16);
            for k in 0..12 {
                let a = std::f32::consts::PI * (0.15 + 0.7 * k as f32 / 11.0);
                let rad = 6.0 + idx as f32 * 0.2;
                img.put((8.0 + a.cos() * rad) as i32, (12.0 - a.sin() * rad) as i32, [240, 240, 240, (220 - idx * 20) as u8]);
            }
            img
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailles_environnement() {
        let sz = |k: &str, n: &str| {
            let i = generate(k, n).unwrap();
            (i.width(), i.height())
        };
        assert_eq!(sz("environment", "sun"), (32, 32));
        assert_eq!(sz("environment", "moon_phases"), (128, 64));
        assert_eq!(sz("environment", "clouds"), (256, 256));
        assert_eq!(sz("environment", "rain"), (64, 256));
        assert_eq!(sz("environment", "snow"), (64, 256));
        for n in names() {
            let (k, rest) = n.split_once('/').unwrap();
            assert!(generate(k, rest).is_some(), "{n}");
        }
        // Les nuages contiennent du blanc et du transparent.
        let c = generate("environment", "clouds").unwrap();
        let white = c.pixels().filter(|p| p[3] == 255).count();
        assert!(white > 5000 && white < 60000, "{white}");
    }
}
