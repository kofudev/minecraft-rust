//! Effets sonores originaux synthétisés (WAV PCM 16 bits mono 22050 Hz, en mémoire).
//!
//! Noms d'évènements 1.16.5 (liste `sounds.json` de minecraft-data embarquée dans
//! voxel-core). Familles : `block.<type>.{break,place,step,hit,fall}` pour tous les types
//! de blocs de la liste (timbre choisi par mots-clés du type), interface, joueur,
//! explosions, feu/lave, ambiance de grotte, créatures principales.
use super::{hash_name, Rng};

pub const RATE: u32 = 22_050;
const SOUND_NAMES_JSON: &str = include_str!("../../../voxel-core/data/mc1165/sounds.json");

/// Noms d'évènements sonores 1.16.5.
pub fn event_names() -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(SOUND_NAMES_JSON).unwrap_or(serde_json::Value::Null);
    v.as_array().map(|a| a.iter().filter_map(|e| e.get("name")?.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// Encode des échantillons [-1, 1] en WAV PCM 16 bits mono.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32000.0) as i16).to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------- briques de synthèse

struct Synth {
    r: Rng,
    buf: Vec<f32>,
}

const TAU: f32 = std::f32::consts::TAU;

impl Synth {
    fn new(seed: u64, secs: f32) -> Self {
        Synth { r: Rng::new(seed), buf: vec![0.0; (secs * RATE as f32) as usize] }
    }
    fn len(&self) -> usize {
        self.buf.len()
    }
    /// Bruit filtré (passe-bas 1 pôle `lp`, puis passe-haut `hp`, coefficients 0..1)
    /// avec enveloppe attaque/décroissance exponentielle.
    #[allow(clippy::too_many_arguments)]
    fn noise(&mut self, start: f32, dur: f32, amp: f32, lp: f32, hp: f32, attack: f32, decay: f32) {
        let (s0, n) = ((start * RATE as f32) as usize, (dur * RATE as f32) as usize);
        let (mut low, mut prev, mut hpo) = (0.0f32, 0.0f32, 0.0f32);
        for i in 0..n {
            let k = s0 + i;
            if k >= self.buf.len() {
                break;
            }
            let t = i as f32 / RATE as f32;
            let w = self.r.f() * 2.0 - 1.0;
            low += lp * (w - low);
            hpo = (1.0 - hp) * (hpo + low - prev);
            prev = low;
            let env = (t / attack.max(1e-4)).min(1.0) * (-t / decay.max(1e-4)).exp();
            self.buf[k] += hpo * amp * env;
        }
    }
    /// Oscillateur à glissement de fréquence ; `wave` : 0 sinus, 1 dent de scie, 2 carré.
    #[allow(clippy::too_many_arguments)]
    fn tone(&mut self, start: f32, dur: f32, amp: f32, f0: f32, f1: f32, wave: u8, attack: f32, decay: f32, vib: f32) {
        let (s0, n) = ((start * RATE as f32) as usize, (dur * RATE as f32) as usize);
        let mut ph = 0.0f32;
        for i in 0..n {
            let k = s0 + i;
            if k >= self.buf.len() {
                break;
            }
            let t = i as f32 / RATE as f32;
            let f = f0 + (f1 - f0) * (t / dur) + vib * f0 * (t * 6.0 * TAU).sin();
            ph = (ph + f / RATE as f32).fract();
            let s = match wave {
                1 => 2.0 * ph - 1.0,
                2 => {
                    if ph < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                _ => (ph * TAU).sin(),
            };
            let env = (t / attack.max(1e-4)).min(1.0) * (-t / decay.max(1e-4)).exp();
            self.buf[k] += s * amp * env;
        }
    }
    /// Grains de bruit courts aléatoires (craquements, gravier, feu).
    fn grains(&mut self, start: f32, dur: f32, count: usize, amp: f32, lp: f32, hp: f32) {
        for _ in 0..count {
            let t = start + self.r.f() * dur;
            let a = amp * (0.4 + self.r.f() * 0.6);
            let d = 0.008 + self.r.f() * 0.01;
            self.noise(t, 0.03, a, lp, hp, 0.001, d);
        }
    }
    /// Passe-bas global (adoucit).
    fn lowpass(&mut self, a: f32) {
        let mut y = 0.0;
        for s in &mut self.buf {
            y += a * (*s - y);
            *s = y;
        }
    }
    fn finish(mut self, gain: f32) -> Vec<u8> {
        let peak = self.buf.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
        let g = gain / peak;
        let n = self.len();
        let fade = (RATE as usize / 200).min(n / 2);
        for (i, s) in self.buf.iter_mut().enumerate() {
            let f = if i < fade {
                i as f32 / fade as f32
            } else if i + fade > n {
                (n - i) as f32 / fade as f32
            } else {
                1.0
            };
            *s *= g * f;
        }
        wav(&self.buf)
    }
}

// ---------------------------------------------------------------- matériaux de blocs

/// Timbre d'un type de bloc (`block.<type>.*`) d'après des mots-clés.
fn material_of(kind: &str) -> &'static str {
    let has = |w: &str| kind.contains(w);
    if has("glass") {
        "glass"
    } else if has("metal") || has("anvil") || has("chain") || has("lantern") || has("netherite") || has("lodestone") || has("iron") {
        "metal"
    } else if has("wool") || has("honey") || has("slime") || has("shroomlight") || has("wart") {
        "wool"
    } else if has("gravel") || has("soul_soil") || has("bone") {
        "gravel"
    } else if has("sand") || has("snow") {
        if has("snow") {
            "snow"
        } else {
            "sand"
        }
    } else if has("grass")
        || has("plant")
        || has("vine")
        || has("roots")
        || has("fungus")
        || has("sprouts")
        || has("crop")
        || has("bamboo_sapling")
        || has("sweet_berry")
        || has("nylium")
        || has("lily")
        || has("azalea")
        || has("kelp")
        || has("coral")
    {
        "grass"
    } else if has("wood") || has("ladder") || has("scaffolding") || has("bamboo") || has("stem") || has("barrel") || has("chest") {
        "wood"
    } else {
        "stone"
    }
}

fn block_sound(mat: &str, action: &str, seed: u64) -> Vec<u8> {
    let secs = match action {
        "break" => 0.38,
        "place" => 0.22,
        "fall" => 0.18,
        _ => 0.14,
    };
    let mut s = Synth::new(seed, secs);
    let big = matches!(action, "break" | "place");
    let a = if big { 1.0 } else { 0.7 };
    let pitch = 0.9 + (seed % 7) as f32 * 0.035;
    match mat {
        "stone" => {
            s.noise(0.0, secs, a, 0.55, 0.05, 0.002, 0.05);
            if big {
                s.grains(0.02, secs * 0.6, 8, 0.6, 0.6, 0.1);
            }
            s.tone(0.0, 0.08, 0.2 * a, 180.0 * pitch, 120.0 * pitch, 0, 0.001, 0.02, 0.0);
        }
        "wood" => {
            s.tone(0.0, secs, 0.8 * a, 260.0 * pitch, 200.0 * pitch, 0, 0.001, 0.05, 0.0);
            s.tone(0.0, secs, 0.3 * a, 620.0 * pitch, 520.0 * pitch, 0, 0.001, 0.03, 0.0);
            s.noise(0.0, 0.05, 0.6 * a, 0.4, 0.02, 0.001, 0.012);
            if big {
                s.grains(0.03, secs * 0.5, 5, 0.4, 0.35, 0.05);
            }
        }
        "gravel" => s.grains(0.0, secs * 0.7, if big { 26 } else { 10 }, a, 0.35, 0.02),
        "grass" => {
            s.noise(0.0, secs, 0.8 * a, 0.9, 0.35, 0.01, secs * 0.35);
            s.grains(0.0, secs * 0.6, 6, 0.3, 0.9, 0.4);
        }
        "sand" => s.noise(0.0, secs, a, 0.3, 0.05, 0.015, secs * 0.35),
        "snow" => {
            s.noise(0.0, secs, a, 0.22, 0.03, 0.01, secs * 0.3);
            s.grains(0.0, secs * 0.5, 6, 0.3, 0.3, 0.05);
        }
        "wool" => s.noise(0.0, secs, a, 0.08, 0.01, 0.01, secs * 0.3),
        "glass" => {
            let n = if action == "break" { 9 } else { 2 };
            for k in 0..n {
                let t = k as f32 * 0.025;
                let f = 2200.0 + ((seed >> (k * 3)) % 11) as f32 * 260.0;
                s.tone(t, secs - t, 0.35, f, f * 0.98, 0, 0.001, 0.06, 0.0);
            }
            s.noise(0.0, 0.08, 0.5, 0.95, 0.5, 0.001, 0.02);
        }
        _ => {
            // metal : partiels inharmoniques résonants.
            for (f, amp) in [(820.0, 0.5), (1370.0, 0.35), (2210.0, 0.25), (3010.0, 0.15)] {
                s.tone(0.0, secs, amp * a, f * pitch, f * pitch, 0, 0.001, if big { 0.12 } else { 0.05 }, 0.0);
            }
            s.noise(0.0, 0.03, 0.4, 0.8, 0.2, 0.001, 0.008);
        }
    }
    s.finish(if big { 0.8 } else { 0.5 })
}

// ---------------------------------------------------------------- voix de créatures

/// Voix : fondamentale `f` (Hz), durée, glissement, vibrato, bruit (rauque).
fn voice(seed: u64, f: f32, dur: f32, glide: f32, vib: f32, rough: f32, wave: u8) -> Vec<u8> {
    let mut s = Synth::new(seed, dur);
    s.tone(0.0, dur, 0.8, f, f * glide, wave, dur * 0.15, dur * 0.6, vib);
    s.tone(0.0, dur, 0.25, f * 2.0, f * 2.0 * glide, 0, dur * 0.15, dur * 0.5, vib);
    if rough > 0.0 {
        s.noise(0.0, dur, rough, 0.3, 0.02, dur * 0.2, dur * 0.5);
    }
    s.lowpass(0.35);
    s.finish(0.75)
}

fn mob_sound(mob: &str, act: &str, seed: u64) -> Option<Vec<u8>> {
    let v = (seed % 5) as f32 * 0.04;
    // (fondamentale, durée, rauque, forme) de base par créature.
    let (f, dur, rough, wave) = match mob {
        "pig" => (140.0, 0.35, 0.3, 1),
        "cow" => (110.0, 0.9, 0.15, 1),
        "sheep" => (290.0, 0.6, 0.1, 1),
        "chicken" => (900.0, 0.12, 0.05, 2),
        "zombie" => (85.0, 0.9, 0.5, 1),
        "skeleton" => (0.0, 0.4, 0.0, 0),
        "spider" => (0.0, 0.5, 0.0, 0),
        "creeper" => (0.0, 0.5, 0.0, 0),
        "player" => (170.0, 0.25, 0.2, 1),
        _ => return None,
    };
    if act == "step" {
        return Some(block_sound(if mob == "skeleton" { "wood" } else { "grass" }, "step", seed));
    }
    let f = f * (1.0 + v);
    Some(match (mob, act) {
        ("skeleton", _) => {
            let mut s = Synth::new(seed, dur);
            s.grains(0.0, dur * 0.8, if act == "death" { 30 } else { 14 }, 0.8, 0.8, 0.3);
            s.finish(0.7)
        }
        ("spider", _) | ("creeper", _) => {
            let mut s = Synth::new(seed, if act == "primed" { 1.4 } else { dur });
            let d = s.len() as f32 / RATE as f32;
            s.noise(0.0, d, 0.9, 0.95, 0.6, d * 0.3, d * 0.7);
            if mob == "spider" {
                s.grains(0.0, d, 10, 0.5, 0.7, 0.3);
            }
            s.finish(0.6)
        }
        ("chicken", "ambient") => {
            let mut s = Synth::new(seed, 0.35);
            for k in 0..2 {
                s.tone(k as f32 * 0.14, 0.1, 0.8, f, f * 1.3, 2, 0.005, 0.05, 0.0);
            }
            s.lowpass(0.5);
            s.finish(0.6)
        }
        (_, "hurt") => voice(seed, f * 1.3, dur.min(0.35), 0.75, 0.0, rough, wave),
        (_, "death") => voice(seed, f * 1.1, dur * 1.4, 0.5, 0.02, rough, wave),
        _ => voice(seed, f, dur, 0.92, if mob == "sheep" { 0.06 } else { 0.015 }, rough, wave),
    })
}

// ---------------------------------------------------------------- catalogue

/// Synthétise le son de l'évènement `event`, variante `variant` ; None = pas de son
/// original pour cet évènement (le client reste silencieux).
pub fn synth(event: &str, variant: u32) -> Option<Vec<u8>> {
    let seed = hash_name(event) ^ (variant as u64).wrapping_mul(0x9E37_79B9);
    let parts: Vec<&str> = event.split('.').collect();
    if parts.len() == 3 && parts[0] == "block" && matches!(parts[2], "break" | "place" | "step" | "hit" | "fall") {
        return Some(block_sound(material_of(parts[1]), parts[2], seed));
    }
    if parts.len() == 3 && parts[0] == "entity" {
        let act = match parts[2] {
            "ambient" | "hurt" | "death" | "step" | "primed" => parts[2],
            _ => "",
        };
        if !act.is_empty() {
            if let Some(s) = mob_sound(parts[1], act, seed) {
                return Some(s);
            }
        }
    }
    Some(match event {
        "ui.button.click" => {
            let mut s = Synth::new(seed, 0.06);
            s.tone(0.0, 0.05, 0.6, 1600.0, 1200.0, 2, 0.0005, 0.01, 0.0);
            s.noise(0.0, 0.02, 0.4, 0.9, 0.5, 0.0005, 0.004);
            s.finish(0.5)
        }
        "entity.generic.eat" | "entity.player.burp" | "entity.generic.drink" => {
            let mut s = Synth::new(seed, 0.4);
            if event.ends_with("burp") {
                s.tone(0.0, 0.4, 0.9, 120.0, 80.0, 1, 0.02, 0.15, 0.03);
                s.lowpass(0.25);
            } else if event.ends_with("drink") {
                for k in 0..3 {
                    s.tone(k as f32 * 0.12, 0.08, 0.6, 300.0, 520.0, 0, 0.005, 0.03, 0.0);
                }
            } else {
                s.grains(0.0, 0.3, 14, 1.0, 0.6, 0.1);
            }
            s.finish(0.6)
        }
        "entity.item.pickup" => {
            let mut s = Synth::new(seed, 0.09);
            s.tone(0.0, 0.09, 0.8, 600.0, 1400.0, 0, 0.002, 0.03, 0.0);
            s.finish(0.4)
        }
        "entity.experience_orb.pickup" => {
            let mut s = Synth::new(seed, 0.18);
            s.tone(0.0, 0.18, 0.8, 2100.0, 2150.0, 0, 0.001, 0.05, 0.0);
            s.tone(0.0, 0.18, 0.3, 4200.0, 4300.0, 0, 0.001, 0.03, 0.0);
            s.finish(0.35)
        }
        "entity.player.levelup" => {
            let mut s = Synth::new(seed, 0.8);
            for (k, f) in [523.0f32, 659.0, 784.0, 1046.0].iter().enumerate() {
                s.tone(k as f32 * 0.09, 0.8 - k as f32 * 0.09, 0.6, *f, *f, 0, 0.003, 0.25, 0.004);
            }
            s.finish(0.55)
        }
        "block.chest.open"
        | "block.chest.close"
        | "block.wooden_door.open"
        | "block.wooden_door.close"
        | "block.wooden_trapdoor.open"
        | "block.wooden_trapdoor.close"
        | "block.fence_gate.open"
        | "block.fence_gate.close" => {
            let close = event.ends_with("close");
            let mut s = Synth::new(seed, 0.45);
            s.tone(0.0, 0.35, 0.5, 180.0, if close { 140.0 } else { 240.0 }, 1, 0.03, 0.15, 0.08);
            s.noise(0.0, 0.3, 0.3, 0.4, 0.05, 0.02, 0.1);
            let t = if close { 0.3 } else { 0.0 };
            s.tone(t, 0.12, 0.8, 220.0, 160.0, 0, 0.001, 0.03, 0.0);
            s.lowpass(0.4);
            s.finish(0.6)
        }
        "block.iron_door.open" | "block.iron_door.close" | "block.iron_trapdoor.open" | "block.iron_trapdoor.close" => {
            block_sound("metal", "place", seed)
        }
        "block.wooden_button.click_on"
        | "block.wooden_button.click_off"
        | "block.stone_button.click_on"
        | "block.stone_button.click_off"
        | "block.lever.click"
        | "block.wooden_pressure_plate.click_on"
        | "block.stone_pressure_plate.click_on" => {
            let mut s = Synth::new(seed, 0.06);
            let f = if event.ends_with("_off") { 900.0 } else { 1200.0 };
            s.tone(0.0, 0.05, 0.7, f, f * 0.8, 2, 0.0005, 0.012, 0.0);
            s.lowpass(0.6);
            s.finish(0.4)
        }
        "entity.generic.explode" => {
            let mut s = Synth::new(seed, 1.6);
            s.noise(0.0, 1.6, 1.0, 0.12, 0.002, 0.005, 0.35);
            s.noise(0.0, 0.4, 0.6, 0.6, 0.05, 0.001, 0.06);
            s.tone(0.0, 1.2, 0.5, 60.0, 35.0, 0, 0.005, 0.4, 0.0);
            s.finish(0.95)
        }
        "entity.tnt.primed" => {
            let mut s = Synth::new(seed, 1.0);
            s.noise(0.0, 1.0, 0.8, 0.9, 0.5, 0.05, 0.6);
            s.finish(0.5)
        }
        "block.fire.ambient" | "block.furnace.fire_crackle" | "block.campfire.crackle" => {
            let mut s = Synth::new(seed, 1.2);
            s.noise(0.0, 1.2, 0.15, 0.2, 0.02, 0.2, 2.0);
            s.grains(0.0, 1.15, 22, 0.9, 0.7, 0.2);
            s.finish(0.4)
        }
        "block.fire.extinguish" => {
            let mut s = Synth::new(seed, 0.6);
            s.noise(0.0, 0.6, 1.0, 0.95, 0.6, 0.01, 0.25);
            s.finish(0.5)
        }
        "block.lava.pop" => {
            let mut s = Synth::new(seed, 0.12);
            s.tone(0.0, 0.1, 0.9, 180.0, 420.0, 0, 0.002, 0.03, 0.0);
            s.noise(0.0, 0.03, 0.3, 0.5, 0.1, 0.001, 0.01);
            s.finish(0.5)
        }
        "block.lava.ambient" => {
            let mut s = Synth::new(seed, 1.5);
            s.noise(0.0, 1.5, 0.8, 0.06, 0.004, 0.3, 2.0);
            s.finish(0.4)
        }
        "block.water.ambient" => {
            let mut s = Synth::new(seed, 1.5);
            s.noise(0.0, 1.5, 0.7, 0.25, 0.02, 0.3, 2.0);
            s.grains(0.0, 1.4, 8, 0.2, 0.5, 0.2);
            s.finish(0.35)
        }
        "entity.player.splash" | "entity.generic.splash" | "entity.player.swim" | "entity.generic.swim" => {
            let mut s = Synth::new(seed, 0.5);
            s.noise(0.0, 0.5, 1.0, 0.5, 0.1, 0.01, 0.15);
            s.finish(0.6)
        }
        "entity.player.attack.strong"
        | "entity.player.attack.weak"
        | "entity.player.attack.sweep"
        | "entity.player.attack.crit"
        | "entity.player.attack.knockback"
        | "entity.player.attack.nodamage"
        | "entity.player.small_fall"
        | "entity.player.big_fall"
        | "entity.generic.small_fall"
        | "entity.generic.big_fall"
        | "entity.generic.hurt" => {
            let mut s = Synth::new(seed, 0.2);
            s.noise(0.0, 0.2, 1.0, 0.35, 0.03, 0.002, 0.05);
            s.tone(0.0, 0.1, 0.4, 140.0, 90.0, 0, 0.001, 0.03, 0.0);
            s.finish(0.6)
        }
        "entity.item.break" => {
            let mut s = Synth::new(seed, 0.3);
            s.grains(0.0, 0.2, 10, 1.0, 0.8, 0.3);
            s.tone(0.0, 0.2, 0.3, 900.0, 600.0, 0, 0.001, 0.05, 0.0);
            s.finish(0.6)
        }
        "entity.arrow.shoot" | "entity.arrow.hit" | "entity.egg.throw" | "entity.snowball.throw" => {
            let mut s = Synth::new(seed, 0.25);
            s.noise(0.0, 0.25, 1.0, 0.7, 0.3, 0.01, 0.07);
            s.finish(0.5)
        }
        "item.bucket.fill" | "item.bucket.empty" | "item.bucket.fill_lava" | "item.bucket.empty_lava" => {
            let mut s = Synth::new(seed, 0.5);
            s.noise(0.0, 0.5, 1.0, if event.contains("lava") { 0.1 } else { 0.4 }, 0.05, 0.02, 0.15);
            s.finish(0.6)
        }
        "item.flintandsteel.use" => {
            let mut s = Synth::new(seed, 0.2);
            s.grains(0.0, 0.1, 6, 1.0, 0.95, 0.6);
            s.finish(0.5)
        }
        "item.hoe.till" | "item.shovel.flatten" => block_sound("gravel", "place", seed),
        "block.portal.ambient" | "block.portal.trigger" | "block.portal.travel" => {
            let mut s = Synth::new(seed, 2.0);
            s.tone(0.0, 2.0, 0.5, 110.0, 90.0, 1, 0.5, 1.5, 0.05);
            s.tone(0.0, 2.0, 0.3, 165.0, 180.0, 0, 0.6, 1.2, 0.03);
            s.lowpass(0.15);
            s.finish(0.4)
        }
        "ambient.cave" => {
            let mut s = Synth::new(seed, 2.5);
            let f = 70.0 + (seed % 6) as f32 * 12.0;
            s.tone(0.0, 2.5, 0.5, f, f * 0.8, 1, 0.6, 1.2, 0.02);
            s.noise(0.0, 2.5, 0.3, 0.03, 0.002, 0.8, 1.2);
            s.lowpass(0.1);
            s.finish(0.35)
        }
        "entity.chicken.egg" => voice(seed, 700.0, 0.12, 1.4, 0.0, 0.0, 2),
        "entity.sheep.shear" => {
            let mut s = Synth::new(seed, 0.2);
            s.noise(0.0, 0.08, 1.0, 0.95, 0.6, 0.001, 0.02);
            s.noise(0.1, 0.08, 1.0, 0.95, 0.6, 0.001, 0.02);
            s.finish(0.5)
        }
        _ => return None,
    })
}

/// Nombre de variantes synthétisées par évènement (vanilla en a souvent 3 à 6).
pub fn variant_count(event: &str) -> u32 {
    let frequent = [".step", ".break", ".hit", ".ambient", ".hurt"];
    if frequent.iter().any(|s| event.ends_with(s)) {
        3
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_valide() {
        let w = synth("block.stone.break", 0).unwrap();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), RATE);
        let data_len = u32::from_le_bytes([w[40], w[41], w[42], w[43]]) as usize;
        assert_eq!(w.len(), 44 + data_len);
        // Signal non nul et non saturé en permanence.
        let samples: Vec<i16> = w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 10000 && peak <= 32000);
    }

    #[test]
    fn evenements_principaux_couverts() {
        let names = event_names();
        assert!(names.len() > 900);
        for e in [
            "block.stone.break",
            "block.wood.step",
            "block.gravel.place",
            "block.grass.hit",
            "block.sand.step",
            "block.wool.break",
            "block.glass.break",
            "block.metal.place",
            "block.snow.step",
            "block.ladder.step",
            "entity.player.hurt",
            "entity.generic.eat",
            "entity.player.burp",
            "entity.item.pickup",
            "entity.player.levelup",
            "entity.experience_orb.pickup",
            "ui.button.click",
            "block.chest.open",
            "block.chest.close",
            "block.wooden_door.open",
            "block.wooden_door.close",
            "entity.generic.explode",
            "block.fire.ambient",
            "block.lava.pop",
            "ambient.cave",
            "entity.pig.ambient",
            "entity.cow.hurt",
            "entity.sheep.death",
            "entity.chicken.ambient",
            "entity.zombie.ambient",
            "entity.skeleton.hurt",
            "entity.creeper.primed",
            "entity.spider.ambient",
        ] {
            assert!(names.iter().any(|n| n == e), "{e} absent de sounds.json 1.16.5");
            assert!(synth(e, 0).is_some(), "{e} non synthétisé");
        }
        assert_ne!(synth("block.stone.step", 0), synth("block.stone.step", 1));
    }
}
