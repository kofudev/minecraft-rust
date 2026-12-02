//! Environnement visuel vanilla 1.16.5 : temps céleste, couleurs du ciel, du brouillard, des nuages,
//! lever/coucher de soleil, lightmap (`LightTexture`). Fonctions pures (testables sans GPU).
use voxel_core::Dimension;

/// `DimensionType.getCelestrialAngleByTime` (Nether figé à 18000, End à 6000).
pub fn celestial_angle(day_time: u64, partial: f32, dim: Dimension) -> f32 {
    let t = match dim {
        Dimension::Overworld => day_time as f64 + partial as f64,
        Dimension::Nether => 18000.0,
        Dimension::End => 6000.0,
    };
    let d0 = (t / 24000.0 - 0.25).rem_euclid(1.0);
    let d1 = 0.5 - (d0 * std::f64::consts::PI).cos() / 2.0;
    ((d0 * 2.0 + d1) / 3.0) as f32
}

/// `getMoonPhase` : (jour / 24000) % 8.
pub fn moon_phase(day_time: u64, dim: Dimension) -> u32 {
    let t = match dim {
        Dimension::Overworld => day_time,
        Dimension::Nether => 18000,
        Dimension::End => 6000,
    };
    ((t / 24000) % 8) as u32
}

#[inline]
fn tau_cos(a: f32) -> f32 {
    (a * std::f32::consts::TAU).cos()
}

/// `ClientWorld.getSunBrightness` (luminosité du ciel 0.2..1 utilisée par la lightmap).
pub fn sun_brightness(angle: f32, rain: f32, thunder: f32) -> f32 {
    let mut f1 = 1.0 - (tau_cos(angle) * 2.0 + 0.2);
    f1 = 1.0 - f1.clamp(0.0, 1.0);
    f1 = (f1 as f64 * (1.0 - (rain * 5.0) as f64 / 16.0)) as f32;
    f1 = (f1 as f64 * (1.0 - (thunder * 5.0) as f64 / 16.0)) as f32;
    f1 * 0.8 + 0.2
}

/// `getStarBrightness`.
pub fn star_brightness(angle: f32) -> f32 {
    let f1 = (1.0 - (tau_cos(angle) * 2.0 + 0.25)).clamp(0.0, 1.0);
    f1 * f1 * 0.5
}

/// `MathHelper.hsvToRGB`.
pub fn hsv_to_rgb(hue: f32, sat: f32, val: f32) -> u32 {
    let i = ((hue * 6.0) as i32).rem_euclid(6);
    let f = hue * 6.0 - i as f32;
    let f1 = val * (1.0 - sat);
    let f2 = val * (1.0 - f * sat);
    let f3 = val * (1.0 - (1.0 - f) * sat);
    let (r, g, b) = match i {
        0 => (val, f3, f1),
        1 => (f2, val, f1),
        2 => (f1, val, f3),
        3 => (f1, f2, val),
        4 => (f3, f1, val),
        _ => (val, f1, f2),
    };
    let c = |v: f32| ((v * 255.0) as i32).clamp(0, 255) as u32;
    c(r) << 16 | c(g) << 8 | c(b)
}

/// Couleur de ciel d'un biome : `BiomeMaker.getSkyColorWithTemperatureModifier`.
pub fn biome_sky_color(temperature: f32) -> u32 {
    let t = (temperature / 3.0).clamp(-1.0, 1.0);
    hsv_to_rgb(0.622_222_24 - t * 0.05, 0.5 + t * 0.1, 1.0)
}

/// Couleur de brouillard du biome (`BiomeAmbience.fogColor`).
pub fn biome_fog_color(name: &str, dim: Dimension) -> u32 {
    match name {
        "nether_wastes" => 0x330808,
        "soul_sand_valley" => 0x1B4745,
        "crimson_forest" => 0x330303,
        "warped_forest" => 0x1A051A,
        "basalt_deltas" => 0x685F70,
        _ if dim == Dimension::End => 0xA080A0,
        _ => 0xC0D8FF,
    }
}

/// Couleur du brouillard sous l'eau (`waterFogColor`).
pub fn biome_water_fog_color(name: &str) -> u32 {
    match name {
        "swamp" | "swamp_hills" => 0x232317,
        "warm_ocean" | "deep_warm_ocean" => 0x041F33,
        "lukewarm_ocean" | "deep_lukewarm_ocean" => 0x041633,
        _ => 0x050533,
    }
}

pub fn rgb(c: u32) -> [f32; 3] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

/// `ClientWorld.getSkyColor` (sans éclair).
pub fn sky_color(biome_sky: u32, angle: f32, rain: f32, thunder: f32) -> [f32; 3] {
    let f1 = (tau_cos(angle) * 2.0 + 0.5).clamp(0.0, 1.0);
    let c = rgb(biome_sky);
    let (mut r, mut g, mut b) = (c[0] * f1, c[1] * f1, c[2] * f1);
    if rain > 0.0 {
        let f6 = (r * 0.3 + g * 0.59 + b * 0.11) * 0.6;
        let f7 = 1.0 - rain * 0.75;
        r = r * f7 + f6 * (1.0 - f7);
        g = g * f7 + f6 * (1.0 - f7);
        b = b * f7 + f6 * (1.0 - f7);
    }
    if thunder > 0.0 {
        let f10 = (r * 0.3 + g * 0.59 + b * 0.11) * 0.2;
        let f8 = 1.0 - thunder * 0.75;
        r = r * f8 + f10 * (1.0 - f8);
        g = g * f8 + f10 * (1.0 - f8);
        b = b * f8 + f10 * (1.0 - f8);
    }
    [r, g, b]
}

/// `DimensionRenderInfo.getSunriseColor` : RGBA ou None hors lever/coucher.
pub fn sunrise_color(angle: f32) -> Option<[f32; 4]> {
    let f1 = tau_cos(angle);
    if (-0.4..=0.4).contains(&f1) {
        let f3 = f1 / 0.4 * 0.5 + 0.5;
        let mut f4 = 1.0 - (1.0 - (f3 * std::f32::consts::PI).sin()) * 0.99;
        f4 *= f4;
        Some([f3 * 0.3 + 0.7, f3 * f3 * 0.7 + 0.2, 0.2, f4])
    } else {
        None
    }
}

/// `ClientWorld.getCloudColor`.
pub fn cloud_color(angle: f32, rain: f32, thunder: f32) -> [f32; 3] {
    let f1 = (tau_cos(angle) * 2.0 + 0.5).clamp(0.0, 1.0);
    let (mut r, mut g, mut b) = (1.0f32, 1.0f32, 1.0f32);
    if rain > 0.0 {
        let f6 = (r * 0.3 + g * 0.59 + b * 0.11) * 0.6;
        let f7 = 1.0 - rain * 0.95;
        r = r * f7 + f6 * (1.0 - f7);
        g = g * f7 + f6 * (1.0 - f7);
        b = b * f7 + f6 * (1.0 - f7);
    }
    r *= f1 * 0.9 + 0.1;
    g *= f1 * 0.9 + 0.1;
    b *= f1 * 0.85 + 0.15;
    if thunder > 0.0 {
        let f10 = (r * 0.3 + g * 0.59 + b * 0.11) * 0.2;
        let f8 = 1.0 - thunder * 0.95;
        r = r * f8 + f10 * (1.0 - f8);
        g = g * f8 + f10 * (1.0 - f8);
        b = b * f8 + f10 * (1.0 - f8);
    }
    [r, g, b]
}

/// Entrées de `FogRenderer.updateFogColor`.
pub struct FogInput {
    pub dim: Dimension,
    pub angle: f32,
    pub rain: f32,
    pub thunder: f32,
    pub render_distance: u32,
    pub sky: [f32; 3],
    pub biome_fog: u32,
    pub water_fog: u32,
    pub in_water: bool,
    pub in_lava: bool,
    /// Vecteur de vue (unitaire) pour la teinte de lever/coucher.
    pub view_dir: [f32; 3],
    pub eye_y: f64,
    /// `ClientPlayerEntity.getWaterBrightness` (adaptation sous l'eau).
    pub water_brightness: f32,
}

/// `FogRenderer.updateFogColor` 1.16.5 (sans effets de potion ni boss).
pub fn fog_color(i: &FogInput) -> [f32; 3] {
    let (mut r, mut g, mut b);
    if i.in_water {
        [r, g, b] = rgb(i.water_fog);
    } else if i.in_lava {
        (r, g, b) = (0.6, 0.1, 0.0);
    } else {
        let mut f4 = 0.25 + 0.75 * i.render_distance as f32 / 32.0;
        f4 = 1.0 - f4.powf(0.25);
        let f12 = (tau_cos(i.angle) * 2.0 + 0.5).clamp(0.0, 1.0);
        let c = rgb(i.biome_fog);
        // DimensionRenderInfo.func_230494_a_ (luminosité du brouillard).
        [r, g, b] = match i.dim {
            Dimension::Overworld => [c[0] * (f12 * 0.94 + 0.06), c[1] * (f12 * 0.94 + 0.06), c[2] * (f12 * 0.91 + 0.09)],
            Dimension::Nether => c,
            Dimension::End => [c[0] * 0.15, c[1] * 0.15, c[2] * 0.15],
        };
        if i.render_distance >= 4 && i.dim == Dimension::Overworld {
            let sun_side = if (i.angle * std::f32::consts::TAU).sin() > 0.0 { -1.0 } else { 1.0 };
            let f16 = (i.view_dir[0] * sun_side).max(0.0);
            if f16 > 0.0 {
                if let Some(s) = sunrise_color(i.angle) {
                    let f16 = f16 * s[3];
                    r = r * (1.0 - f16) + s[0] * f16;
                    g = g * (1.0 - f16) + s[1] * f16;
                    b = b * (1.0 - f16) + s[2] * f16;
                }
            }
        }
        if i.dim != Dimension::Nether {
            r += (i.sky[0] - r) * f4;
            g += (i.sky[1] - g) * f4;
            b += (i.sky[2] - b) * f4;
        }
        if i.rain > 0.0 {
            let f14 = 1.0 - i.rain * 0.5;
            let f17 = 1.0 - i.rain * 0.4;
            r *= f14;
            g *= f14;
            b *= f17;
        }
        if i.thunder > 0.0 {
            let f18 = 1.0 - i.thunder * 0.5;
            r *= f18;
            g *= f18;
            b *= f18;
        }
    }
    // Assombrissement près du vide (getFogDistance = 0.03125 hors monde plat).
    let mut d0 = i.eye_y * 0.03125;
    if d0 < 1.0 && !i.in_lava && i.dim == Dimension::Overworld {
        d0 = d0.max(0.0);
        d0 *= d0;
        r *= d0 as f32;
        g *= d0 as f32;
        b *= d0 as f32;
    }
    if i.in_water {
        let f6 = i.water_brightness;
        let f9 = (1.0 / r).min(1.0 / g).min(1.0 / b);
        if f9.is_finite() {
            r = r * (1.0 - f6) + r * f9 * f6;
            g = g * (1.0 - f6) + g * f9 * f6;
            b = b * (1.0 - f6) + b * f9 * f6;
        }
    }
    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

/// `DimensionType.getAmbientLight` (table créée par `createAmbientLightLookup`).
pub fn ambient_light(dim: Dimension, level: usize) -> f32 {
    let ambient = if dim == Dimension::Nether { 0.1 } else { 0.0 };
    let f = level as f32 / 15.0;
    let f1 = f / (4.0 - 3.0 * f);
    f1 + (1.0 - f1) * ambient
}

/// `LightTexture.updateLightmap` : image 16x16 (x = lumière de bloc, y = lumière du ciel), RGBA8.
pub fn lightmap(dim: Dimension, sun: f32, flicker: f32, gamma: f32, night_vision: f32) -> [u8; 16 * 16 * 4] {
    let mut out = [255u8; 1024];
    let f1 = sun * 0.95 + 0.05;
    // vector3f = lerp((f, f, 1), (1,1,1), 0.35)
    let sky_tint = [sun + (1.0 - sun) * 0.35, sun + (1.0 - sun) * 0.35, 1.0];
    let f4 = flicker + 1.5;
    let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    for i in 0..16 {
        for j in 0..16 {
            let f5 = ambient_light(dim, i) * f1;
            let f6 = ambient_light(dim, j) * f4;
            let f7 = f6 * ((f6 * 0.6 + 0.4) * 0.6 + 0.4);
            let f8 = f6 * (f6 * f6 * 0.6 + 0.4);
            let mut v = [f6, f7, f8];
            if dim == Dimension::End {
                v = lerp3(v, [0.99, 1.12, 1.0], 0.25);
            } else {
                v = [v[0] + sky_tint[0] * f5, v[1] + sky_tint[1] * f5, v[2] + sky_tint[2] * f5];
                v = lerp3(v, [0.75; 3], 0.04);
            }
            v = v.map(|c| c.clamp(0.0, 1.0));
            if night_vision > 0.0 {
                let m = v[0].max(v[1]).max(v[2]);
                if m < 1.0 && m > 0.0 {
                    let s = [v[0] / m, v[1] / m, v[2] / m];
                    v = lerp3(v, s, night_vision);
                }
            }
            let inv = v.map(|c| {
                let f = 1.0 - c;
                1.0 - f * f * f * f
            });
            v = lerp3(v, inv, gamma);
            v = lerp3(v, [0.75; 3], 0.04);
            v = v.map(|c| c.clamp(0.0, 1.0) * 255.0);
            let o = (i * 16 + j) * 4;
            out[o] = v[0] as u8;
            out[o + 1] = v[1] as u8;
            out[o + 2] = v[2] as u8;
            out[o + 3] = 255;
        }
    }
    out
}

/// `java.util.Random` (LCG 48 bits) pour reproduire les étoiles vanilla.
pub struct JavaRandom(u64);

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        JavaRandom((seed as u64 ^ 0x5DEECE66D) & ((1 << 48) - 1))
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i64 as i32
    }
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
    pub fn next_double(&mut self) -> f64 {
        (((self.next(26) as i64) << 27) + self.next(27) as i64) as f64 * (1.0 / (1u64 << 53) as f64)
    }
    pub fn next_gaussian(&mut self) -> f64 {
        // Méthode polaire de java.util.Random (sans cache du second tirage).
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                return v1 * (-2.0 * s.ln() / s).sqrt();
            }
        }
    }
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        if (bound as u32).is_power_of_two() {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits - val + (bound - 1) >= 0 {
                return val;
            }
        }
    }
}

/// `WorldRenderer.renderStars` : quads des étoiles (graine 10842), 4 sommets par étoile.
pub fn star_quads() -> Vec<[f32; 3]> {
    let mut rng = JavaRandom::new(10842);
    let mut out = Vec::new();
    for _ in 0..1500 {
        let mut d0 = (rng.next_float() * 2.0 - 1.0) as f64;
        let mut d1 = (rng.next_float() * 2.0 - 1.0) as f64;
        let mut d2 = (rng.next_float() * 2.0 - 1.0) as f64;
        let d3 = (0.15 + rng.next_float() * 0.1) as f64;
        let mut d4 = d0 * d0 + d1 * d1 + d2 * d2;
        if d4 < 1.0 && d4 > 0.01 {
            d4 = 1.0 / d4.sqrt();
            d0 *= d4;
            d1 *= d4;
            d2 *= d4;
            let (d5, d6, d7) = (d0 * 100.0, d1 * 100.0, d2 * 100.0);
            let d8 = d0.atan2(d2);
            let (d9, d10) = (d8.sin(), d8.cos());
            let d11 = (d0 * d0 + d2 * d2).sqrt().atan2(d1);
            let (d12, d13) = (d11.sin(), d11.cos());
            let d14 = rng.next_double() * std::f64::consts::PI * 2.0;
            let (d15, d16) = (d14.sin(), d14.cos());
            for j in 0..4 {
                let d18 = ((j & 2) - 1) as f64 * d3;
                let d19 = (((j + 1) & 2) - 1) as f64 * d3;
                let d21 = d18 * d16 - d19 * d15;
                let d22 = d19 * d16 + d18 * d15;
                let d23 = d21 * d12;
                let d24 = -d21 * d13;
                let d25 = d24 * d9 - d22 * d10;
                let d26 = d22 * d9 + d24 * d10;
                out.push([(d5 + d25) as f32, (d6 + d23) as f32, (d7 + d26) as f32]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_and_midnight_angles() {
        assert!((celestial_angle(6000, 0.0, Dimension::Overworld) - 0.0).abs() < 1e-5);
        assert!((celestial_angle(18000, 0.0, Dimension::Overworld) - 0.5).abs() < 1e-5);
        assert!(sun_brightness(0.0, 0.0, 0.0) > 0.99);
        assert!(sun_brightness(0.5, 0.0, 0.0) < 0.21);
        assert!(star_brightness(0.5) > 0.4 && star_brightness(0.0) == 0.0);
    }

    #[test]
    fn plains_sky_color_matches_vanilla() {
        // Plaines (température 0.8) : 7907327 = 0x78A7FF en 1.16.5.
        assert_eq!(biome_sky_color(0.8), 0x78A7FF);
        // Désert (2.0) : 7254527 = 0x6EB1FF.
        assert_eq!(biome_sky_color(2.0), 0x6EB1FF);
    }

    #[test]
    fn java_random_matches_reference() {
        // new Random(42).nextInt() == -1170105035 → nextInt(100) == 30, nextInt(10) == 0.
        assert_eq!(JavaRandom::new(42).next(32), -1170105035);
        assert_eq!(JavaRandom::new(42).next_int(100), 30);
        assert_eq!(JavaRandom::new(42).next_int(10), 0);
        let n = star_quads().len();
        assert!(n.is_multiple_of(4) && n > 2000 && n < 6000, "{n}");
    }

    #[test]
    fn lightmap_day_is_bright_and_night_dark() {
        let day = lightmap(Dimension::Overworld, 1.0, 0.0, 0.0, 0.0);
        let night = lightmap(Dimension::Overworld, 0.2, 0.0, 0.0, 0.0);
        let px = |m: &[u8; 1024], sky: usize, block: usize| m[(sky * 16 + block) * 4];
        assert!(px(&day, 15, 0) > 240);
        assert!(px(&night, 15, 0) < 120);
        assert!(px(&day, 0, 0) < 20);
        // Lumière de bloc moyenne sans ciel : rouge > bleu (teinte chaude des torches).
        assert!(day[8 * 4] > day[8 * 4 + 2] + 30);
    }
}
