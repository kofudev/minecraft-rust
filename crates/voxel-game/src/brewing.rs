//! Alambic (vanilla 1.16.5) : recettes (`PotionBrewing`) et tick (`BrewingStandTileEntity`).
//!
//! Slots : 0..=2 bouteilles, 3 ingrédient, 4 poudre de blaze. Absent : potions jetables /
//! persistantes (poudre à canon, souffle de dragon), potion de maîtrise de la tortue, chance.

use crate::potion::{make_potion, potion_of};
use voxel_core::registry::registry;
use voxel_core::{BlockEntity, ItemStack};

pub const BREW_TIME: u16 = 400;
pub const FUEL_USES: u8 = 20;

pub fn new_brewing() -> BlockEntity {
    BlockEntity::Brewing { items: Default::default(), brew_time: 0, fuel: 0 }
}

/// Table de réactions `(potion d'entrée, ingrédient, potion de sortie)`.
fn mixes() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        // Bases (eau).
        ("water", "nether_wart", "awkward"),
        ("water", "glowstone_dust", "thick"),
        ("water", "redstone", "mundane"),
        ("water", "sugar", "mundane"),
        ("water", "ghast_tear", "mundane"),
        ("water", "spider_eye", "mundane"),
        ("water", "blaze_powder", "mundane"),
        ("water", "magma_cream", "mundane"),
        ("water", "glistering_melon_slice", "mundane"),
        ("water", "rabbit_foot", "mundane"),
        ("water", "fermented_spider_eye", "weakness"),
        ("weakness", "redstone", "long_weakness"),
        // Depuis la potion étrange.
        ("awkward", "golden_carrot", "night_vision"),
        ("night_vision", "redstone", "long_night_vision"),
        ("night_vision", "fermented_spider_eye", "invisibility"),
        ("long_night_vision", "fermented_spider_eye", "long_invisibility"),
        ("invisibility", "redstone", "long_invisibility"),
        ("awkward", "magma_cream", "fire_resistance"),
        ("fire_resistance", "redstone", "long_fire_resistance"),
        ("awkward", "rabbit_foot", "leaping"),
        ("leaping", "redstone", "long_leaping"),
        ("leaping", "glowstone_dust", "strong_leaping"),
        ("leaping", "fermented_spider_eye", "slowness"),
        ("long_leaping", "fermented_spider_eye", "long_slowness"),
        ("awkward", "sugar", "swiftness"),
        ("swiftness", "redstone", "long_swiftness"),
        ("swiftness", "glowstone_dust", "strong_swiftness"),
        ("swiftness", "fermented_spider_eye", "slowness"),
        ("long_swiftness", "fermented_spider_eye", "long_slowness"),
        ("slowness", "redstone", "long_slowness"),
        ("slowness", "glowstone_dust", "strong_slowness"),
        ("awkward", "pufferfish", "water_breathing"),
        ("water_breathing", "redstone", "long_water_breathing"),
        ("awkward", "glistering_melon_slice", "healing"),
        ("healing", "glowstone_dust", "strong_healing"),
        ("healing", "fermented_spider_eye", "harming"),
        ("strong_healing", "fermented_spider_eye", "strong_harming"),
        ("harming", "glowstone_dust", "strong_harming"),
        ("awkward", "spider_eye", "poison"),
        ("poison", "redstone", "long_poison"),
        ("poison", "glowstone_dust", "strong_poison"),
        ("poison", "fermented_spider_eye", "harming"),
        ("long_poison", "fermented_spider_eye", "harming"),
        ("strong_poison", "fermented_spider_eye", "strong_harming"),
        ("awkward", "ghast_tear", "regeneration"),
        ("regeneration", "redstone", "long_regeneration"),
        ("regeneration", "glowstone_dust", "strong_regeneration"),
        ("awkward", "blaze_powder", "strength"),
        ("strength", "redstone", "long_strength"),
        ("strength", "glowstone_dust", "strong_strength"),
        ("awkward", "phantom_membrane", "slow_falling"),
        ("slow_falling", "redstone", "long_slow_falling"),
    ]
}

/// L'objet est-il un réactif (ingrédient valide) ?
pub fn is_reagent(item: &str) -> bool {
    mixes().iter().any(|m| m.1 == item)
}

/// `PotionBrewing.doReaction` : potion obtenue en versant `ingredient` sur `bottle`.
pub fn react(ingredient: &ItemStack, bottle: &ItemStack) -> Option<ItemStack> {
    if ingredient.is_empty() || bottle.name() != "potion" {
        return None;
    }
    let from = potion_of(bottle)?;
    mixes().iter().find(|m| m.0 == from && m.1 == ingredient.name()).map(|m| make_potion("potion", m.2))
}

/// Seuls potions et bouteilles vides se posent dans les slots de bouteille.
pub fn is_bottle(s: &ItemStack) -> bool {
    matches!(s.name(), "potion" | "splash_potion" | "lingering_potion" | "glass_bottle")
}

fn can_brew(items: &[ItemStack; 5]) -> bool {
    !items[3].is_empty() && is_reagent(items[3].name()) && items[..3].iter().any(|b| react(&items[3], b).is_some())
}

/// Résultat d'un tick d'alambic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BrewTick {
    pub changed: bool,
    /// Le contenu des slots a changé (la fenêtre doit être renvoyée).
    pub items_changed: bool,
    /// Une préparation vient de se terminer (son).
    pub finished: bool,
}

/// `BrewingStandTileEntity.tick` (sans le suivi d'ingrédient, géré à la modification du slot).
pub fn tick_brewing(be: &mut BlockEntity) -> BrewTick {
    let BlockEntity::Brewing { items, brew_time, fuel } = be else { return BrewTick::default() };
    let mut r = BrewTick::default();
    if *fuel == 0 && items[4].name() == "blaze_powder" && !items[4].is_empty() {
        *fuel = FUEL_USES;
        items[4].shrink(1);
        r.changed = true;
        r.items_changed = true;
    }
    let can = can_brew(items);
    if *brew_time > 0 {
        *brew_time -= 1;
        if *brew_time == 0 && can {
            let ing = items[3].clone();
            for b in items[..3].iter_mut() {
                if let Some(p) = react(&ing, b) {
                    *b = p;
                }
            }
            items[3].shrink(1);
            r.finished = true;
            r.items_changed = true;
        } else if !can {
            *brew_time = 0;
        }
        r.changed = true;
    } else if can && *fuel > 0 {
        *fuel -= 1;
        *brew_time = BREW_TIME;
        r.changed = true;
    }
    r
}

/// Propriétés de fenêtre vanilla : 0 = temps de préparation, 1 = utilisations de carburant.
pub fn window_properties(be: &BlockEntity) -> [i16; 2] {
    match be {
        BlockEntity::Brewing { brew_time, fuel, .. } => [*brew_time as i16, *fuel as i16],
        _ => [0, 0],
    }
}

/// Bouteilles présentes (propriétés `has_bottle_0..2`).
pub fn bottles(be: &BlockEntity) -> [bool; 3] {
    match be {
        BlockEntity::Brewing { items, .. } => [!items[0].is_empty(), !items[1].is_empty(), !items[2].is_empty()],
        _ => [false; 3],
    }
}

pub fn ingredient_item_valid(s: &ItemStack) -> bool {
    is_reagent(s.name())
}

#[allow(dead_code)]
fn _registry_touch() {
    let _ = registry();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::potion::{potion_effects, potion_of};

    fn stand(items: [ItemStack; 5]) -> BlockEntity {
        BlockEntity::Brewing { items, brew_time: 0, fuel: 0 }
    }
    fn slots(bottle: ItemStack, ing: &str, fuel: u8) -> [ItemStack; 5] {
        [bottle, ItemStack::EMPTY, ItemStack::EMPTY, ItemStack::of(ing, 1), ItemStack::of("blaze_powder", fuel)]
    }
    fn run(be: &mut BlockEntity, ticks: u32) {
        for _ in 0..ticks {
            tick_brewing(be);
        }
    }

    #[test]
    fn awkward_then_speed_in_400_ticks_with_fuel() {
        let mut be = stand(slots(make_potion("potion", "water"), "nether_wart", 1));
        run(&mut be, 1);
        assert_eq!(window_properties(&be), [400, 19], "carburant pris (20) puis une utilisation consommée");
        run(&mut be, 400);
        let BlockEntity::Brewing { items, brew_time, .. } = &be else { unreachable!() };
        assert_eq!(*brew_time, 0);
        assert_eq!(potion_of(&items[0]), Some("awkward"));
        assert!(items[3].is_empty());
        // Deuxième étape : sucre → vitesse.
        let BlockEntity::Brewing { items, .. } = &mut be else { unreachable!() };
        items[3] = ItemStack::of("sugar", 1);
        run(&mut be, 1);
        run(&mut be, 400);
        let BlockEntity::Brewing { items, fuel, .. } = &be else { unreachable!() };
        assert_eq!(potion_of(&items[0]), Some("swiftness"));
        assert_eq!(*fuel, 18);
        assert_eq!(potion_effects(potion_of(&items[0]).unwrap()), vec![("speed", 3600, 0)]);
    }

    #[test]
    fn no_fuel_no_brew_and_invalid_ingredient() {
        let mut be = stand(slots(make_potion("potion", "water"), "nether_wart", 0));
        run(&mut be, 500);
        assert_eq!(
            potion_of(&match &be {
                BlockEntity::Brewing { items, .. } => items[0].clone(),
                _ => unreachable!(),
            }),
            Some("water")
        );
        let mut be = stand(slots(make_potion("potion", "water"), "stick", 1));
        run(&mut be, 10);
        assert_eq!(window_properties(&be)[0], 0);
        // Redstone sur potion de vitesse prolonge ; poudre de blaze seule ne fait rien.
        assert_eq!(
            react(&ItemStack::of("redstone", 1), &make_potion("potion", "swiftness")).and_then(|p| potion_of(&p).map(String::from)),
            Some("long_swiftness".into())
        );
        assert!(react(&ItemStack::of("blaze_powder", 1), &make_potion("potion", "swiftness")).is_none());
    }

    #[test]
    fn fuel_is_20_uses() {
        let mut be = stand(slots(make_potion("potion", "water"), "nether_wart", 1));
        run(&mut be, 1);
        let BlockEntity::Brewing { items, fuel, .. } = &be else { unreachable!() };
        assert_eq!(*fuel, 19);
        assert!(items[4].is_empty());
    }
}
