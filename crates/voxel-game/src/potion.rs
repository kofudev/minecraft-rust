//! Potions et effets (vanilla 1.16.5) : table des potions, effets actifs du joueur.
//!
//! Absent volontairement (pas d'API correspondante) : potions jetables/persistantes, flèches
//! tippées, effets de balise, invisibilité visible par les autres joueurs.

use voxel_core::item::ItemTag;
use voxel_core::registry::registry;
use voxel_core::ItemStack;

/// Effet actif (durée en ticks, amplificateur 0-based).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveEffect {
    pub id: u16,
    pub amp: u8,
    pub duration: i32,
}

/// Identifiant d'effet par nom (insensible à la casse et aux `_`).
pub fn effect_id(name: &str) -> Option<u16> {
    let norm = |s: &str| s.chars().filter(|c| *c != '_').flat_map(|c| c.to_lowercase()).collect::<String>();
    let n = norm(name);
    registry().effects.iter().find(|e| norm(&e.name) == n).map(|e| e.id)
}

pub fn effect_name(id: u16) -> &'static str {
    // Noms snake_case des effets vanilla 1.16.5 par id (palette du protocole).
    const N: [&str; 32] = [
        "speed",
        "slowness",
        "haste",
        "mining_fatigue",
        "strength",
        "instant_health",
        "instant_damage",
        "jump_boost",
        "nausea",
        "regeneration",
        "resistance",
        "fire_resistance",
        "water_breathing",
        "invisibility",
        "blindness",
        "night_vision",
        "hunger",
        "weakness",
        "poison",
        "wither",
        "health_boost",
        "absorption",
        "saturation",
        "glowing",
        "levitation",
        "luck",
        "unluck",
        "slow_falling",
        "conduit_power",
        "dolphins_grace",
        "bad_omen",
        "hero_of_the_village",
    ];
    // Les ids du registry minecraft-data sont 1-based pour ces effets.
    N.get((id as usize).wrapping_sub(1)).copied().unwrap_or("")
}

/// Effets d'une potion : `(effet, durée en ticks, amplificateur)`. Durées vanilla 1.16.5.
pub fn potion_effects(potion: &str) -> Vec<(&'static str, i32, u8)> {
    let p = potion.strip_prefix("minecraft:").unwrap_or(potion);
    let (base, long, strong) = match p.strip_prefix("long_") {
        Some(b) => (b, true, false),
        None => match p.strip_prefix("strong_") {
            Some(b) => (b, false, true),
            None => (p, false, false),
        },
    };
    let t = |normal: i32, lng: i32, str_: i32| {
        if long {
            lng
        } else if strong {
            str_
        } else {
            normal
        }
    };
    let a = strong as u8;
    match base {
        "night_vision" => vec![("night_vision", t(3600, 9600, 0), 0)],
        "invisibility" => vec![("invisibility", t(3600, 9600, 0), 0)],
        "leaping" => vec![("jump_boost", t(3600, 9600, 1800), a)],
        "fire_resistance" => vec![("fire_resistance", t(3600, 9600, 0), 0)],
        "swiftness" => vec![("speed", t(3600, 9600, 1800), a)],
        "slowness" => vec![("slowness", t(1800, 4800, 400), if strong { 3 } else { 0 })],
        "water_breathing" => vec![("water_breathing", t(3600, 9600, 0), 0)],
        "healing" => vec![("instant_health", 1, a)],
        "harming" => vec![("instant_damage", 1, a)],
        "poison" => vec![("poison", t(900, 1800, 432), a)],
        "regeneration" => vec![("regeneration", t(900, 1800, 450), a)],
        "strength" => vec![("strength", t(3600, 9600, 1800), a)],
        "weakness" => vec![("weakness", t(1800, 4800, 0), 0)],
        "slow_falling" => vec![("slow_falling", t(1800, 4800, 0), 0)],
        _ => Vec::new(),
    }
}

/// Potions de base (sans effet) valides.
pub fn is_known_potion(p: &str) -> bool {
    let p = p.strip_prefix("minecraft:").unwrap_or(p);
    matches!(p, "water" | "mundane" | "thick" | "awkward") || !potion_effects(p).is_empty()
}

/// Nom de la potion d'une pile (`minecraft:...`).
pub fn potion_of(s: &ItemStack) -> Option<&str> {
    s.tag.as_ref().and_then(|t| t.potion.as_deref()).map(|p| p.strip_prefix("minecraft:").unwrap_or(p))
}

pub fn make_potion(item: &str, potion: &str) -> ItemStack {
    let mut s = ItemStack::of(item, 1);
    let mut tag = ItemTag::default();
    tag.potion = Some(format!("minecraft:{potion}"));
    s.tag = Some(Box::new(tag));
    s
}

pub fn is_potion_item(s: &ItemStack) -> bool {
    s.name() == "potion"
}

/// Nom lisible d'une potion pour les infobulles.
pub fn display_name(s: &ItemStack) -> String {
    let Some(p) = potion_of(s) else { return "Uncraftable Potion".into() };
    match p {
        "water" => return "Water Bottle".into(),
        "mundane" => return "Mundane Potion".into(),
        "thick" => return "Thick Potion".into(),
        "awkward" => return "Awkward Potion".into(),
        _ => {}
    }
    let (base, prefix) = if let Some(b) = p.strip_prefix("long_") {
        (b, "")
    } else if let Some(b) = p.strip_prefix("strong_") {
        (b, "")
    } else {
        (p, "")
    };
    let nice = match base {
        "swiftness" => "Swiftness",
        "leaping" => "Leaping",
        "slowness" => "Slowness",
        "healing" => "Healing",
        "harming" => "Harming",
        "night_vision" => "Night Vision",
        "fire_resistance" => "Fire Resistance",
        "water_breathing" => "Water Breathing",
        "slow_falling" => "Slow Falling",
        "invisibility" => "Invisibility",
        "poison" => "Poison",
        "regeneration" => "Regeneration",
        "strength" => "Strength",
        "weakness" => "Weakness",
        _ => base,
    };
    format!("{prefix}Potion of {nice}")
}

/// Description des effets (`Speed II (1:30)`) pour l'infobulle.
pub fn effect_lines(s: &ItemStack) -> Vec<String> {
    let Some(p) = potion_of(s) else { return Vec::new() };
    potion_effects(p)
        .into_iter()
        .map(|(n, d, a)| {
            let title: String = n.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect::<Vec<_>>().join(" ");
            let lvl = ["", " II", " III", " IV"].get(a as usize).copied().unwrap_or("");
            if d > 1 {
                format!("{title}{lvl} ({}:{:02})", d / 1200, (d / 20) % 60)
            } else {
                format!("{title}{lvl}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_names_resolve_and_match_ids() {
        for (i, n) in
            ["speed", "slowness", "strength", "instant_health", "jump_boost", "regeneration", "night_vision", "poison", "slow_falling"]
                .iter()
                .enumerate()
        {
            let id = effect_id(n).unwrap_or_else(|| panic!("{n} ({i})"));
            assert_eq!(effect_name(id), *n);
        }
    }

    #[test]
    fn vanilla_durations() {
        assert_eq!(potion_effects("minecraft:swiftness"), vec![("speed", 3600, 0)]);
        assert_eq!(potion_effects("long_swiftness"), vec![("speed", 9600, 0)]);
        assert_eq!(potion_effects("strong_swiftness"), vec![("speed", 1800, 1)]);
        assert_eq!(potion_effects("strong_poison"), vec![("poison", 432, 1)]);
        assert_eq!(potion_effects("strong_slowness"), vec![("slowness", 400, 3)]);
        assert!(potion_effects("awkward").is_empty() && is_known_potion("awkward"));
    }
}
