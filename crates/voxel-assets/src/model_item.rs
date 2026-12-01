//! Modèles d'items : modèles intégrés `item/<nom>` (équivalents vanilla 1.16.5) et résolution
//! en `ItemModel` (plat à calques, bloc 3D, rendu spécial `builtin/entity`).

use crate::model_bake::{ModelBank, ResolvedModel, Root};
use crate::model_builtin::Gen;
use crate::model_def::{ModelDef, Part};
use std::sync::Arc;
use voxel_core::registry;

/// Résultat de planification d'un item (avant atlas).
#[derive(Clone, Debug, PartialEq)]
pub enum ItemPlan {
    /// Calques (texture, tintindex vanilla ou -1).
    Flat(Vec<(String, i8)>),
    /// Bloc : état rendu + modèle 3D exact de l'item (inventaire) s'il est résolu.
    Block { state: u16, model: Option<String> },
    /// `builtin/entity` : sprite de secours.
    Special(String),
}

/// Items à rendu spécial (`builtin/entity` en 1.16.5) avec leur sprite de particule.
fn special_particle(n: &str) -> Option<String> {
    Some(match n {
        "chest" | "trapped_chest" => "block/oak_planks".into(),
        "ender_chest" => "block/obsidian".into(),
        "shield" => "block/dark_oak_planks".into(),
        "trident" => "item/trident".into(),
        "conduit" => "block/conduit".into(),
        "shulker_box" => "block/shulker_box".into(),
        n if n.ends_with("_shulker_box") => format!("block/{n}"),
        n if n.ends_with("_bed") => format!("block/{}_wool", n.trim_end_matches("_bed")),
        n if n.ends_with("_banner") && !n.ends_with("_banner_pattern") => format!("block/{}_wool", n.trim_end_matches("_banner")),
        "skeleton_skull" | "wither_skeleton_skull" | "zombie_head" | "player_head" | "creeper_head" | "dragon_head" => {
            "block/soul_sand".into()
        }
        _ => return None,
    })
}

/// Items-blocs rendus à plat en vanilla (`item/generated`) : texture du calque 0.
fn flat_block_item(n: &str) -> Option<String> {
    const FLOWERS: [&str; 13] = [
        "dandelion",
        "poppy",
        "blue_orchid",
        "allium",
        "azure_bluet",
        "red_tulip",
        "orange_tulip",
        "white_tulip",
        "pink_tulip",
        "oxeye_daisy",
        "cornflower",
        "wither_rose",
        "lily_of_the_valley",
    ];
    let b = |s: &str| Some(format!("block/{s}"));
    let i = |s: &str| Some(format!("item/{s}"));
    match n {
        n if n.ends_with("_sapling") && n != "bamboo_sapling" => b(n),
        n if FLOWERS.contains(&n) => b(n),
        "brown_mushroom" | "red_mushroom" | "crimson_fungus" | "warped_fungus" | "crimson_roots" | "warped_roots" | "grass" | "fern"
        | "dead_bush" | "cobweb" | "seagrass" | "lily_pad" | "vine" | "torch" | "soul_torch" | "redstone_torch" | "lever"
        | "tripwire_hook" | "ladder" | "rail" | "powered_rail" | "detector_rail" | "activator_rail" | "iron_bars" | "weeping_vines"
        | "twisting_vines" => b(n),
        "sunflower" => b("sunflower_front"),
        "lilac" | "rose_bush" | "peony" | "tall_grass" | "large_fern" => b(&format!("{n}_top")),
        "glass_pane" => b("glass"),
        n if n.ends_with("_stained_glass_pane") => b(n.trim_end_matches("_pane")),
        n if n.ends_with("_coral") || n.ends_with("_coral_fan") => b(n),
        n if n.ends_with("_door") || n.ends_with("_sign") => i(n),
        "nether_sprouts" | "sea_pickle" | "kelp" | "sugar_cane" | "bamboo" | "chain" | "lantern" | "soul_lantern" | "cake" | "repeater"
        | "comparator" | "hopper" | "cauldron" | "brewing_stand" | "flower_pot" | "bell" | "campfire" | "soul_campfire" | "turtle_egg"
        | "barrier" | "structure_void" | "nether_wart" => i(n),
        _ => None,
    }
}

/// Calques d'un item plat (textures vanilla 1.16.5).
fn flat_layers(n: &str) -> Vec<String> {
    let i = |s: &str| format!("item/{s}");
    match n {
        "compass" => vec![i("compass_16")],
        "clock" => vec![i("clock_00")],
        "crossbow" => vec![i("crossbow_standby")],
        "potion" | "splash_potion" | "lingering_potion" => vec![i("potion_overlay"), i(n)],
        "tipped_arrow" => vec![i("tipped_arrow_head"), i("tipped_arrow_base")],
        "leather_helmet" | "leather_chestplate" | "leather_leggings" | "leather_boots" => vec![i(n), i(&format!("{n}_overlay"))],
        "firework_star" => vec![i(n), i("firework_star_overlay")],
        "filled_map" => vec![i(n), i("filled_map_markings")],
        "debug_stick" => vec![i("stick")],
        "enchanted_golden_apple" => vec![i("golden_apple")],
        n if n.ends_with("_spawn_egg") => vec![i("spawn_egg"), i("spawn_egg_overlay")],
        n if n.ends_with("_banner_pattern") => vec![i("banner_pattern")],
        _ => vec![i(n)],
    }
}

/// Calques teintés par `ItemColors` 1.16.5 (le client choisit la couleur selon l'item).
pub fn layer_tint(n: &str, layer: usize) -> i8 {
    let tinted = match n {
        "leather_helmet" | "leather_chestplate" | "leather_leggings" | "leather_boots" | "leather_horse_armor" => layer == 0,
        "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow" => layer == 0,
        "firework_star" | "filled_map" => layer == 1,
        "grass" | "fern" | "tall_grass" | "large_fern" | "vine" | "lily_pad" => layer == 0,
        n if n.ends_with("_spawn_egg") => layer <= 1,
        _ => false,
    };
    if tinted {
        layer as i8
    } else {
        -1
    }
}

fn md(parent: &str, tex: &[(&str, String)]) -> Arc<ModelDef> {
    Arc::new(ModelDef {
        parent: Some(parent.to_string()),
        ao: None,
        textures: tex.iter().map(|(a, b)| (a.to_string(), b.clone())).collect(),
        elements: None,
    })
}

/// Enregistre les modèles d'items intégrés (`item/generated`, `item/<nom>`...) dans `gen`.
/// `block_parts(state)` donne les parties intégrées de l'état par défaut d'un bloc.
pub fn register_builtin_items(gen: &mut Gen, block_parts: &dyn Fn(u16) -> Vec<Part>) {
    let reg = registry();
    gen.models.insert("item/generated".into(), md("builtin/generated", &[]));
    gen.models.insert("item/handheld".into(), md("item/generated", &[]));
    gen.models.insert("item/handheld_rod".into(), md("item/handheld", &[]));
    for it in reg.items.iter().flatten() {
        let n = it.name.as_str();
        if n == "air" {
            continue;
        }
        let name = format!("item/{n}");
        if let Some(pt) = special_particle(n) {
            gen.models.insert(name, md("builtin/entity", &[("particle", pt)]));
            continue;
        }
        if let Some(t) = flat_block_item(n) {
            gen.models.insert(name, md("item/generated", &[("layer0", t)]));
            continue;
        }
        if let Some(b) = reg.block_by_name(n) {
            let inv = format!("block/{n}_inventory");
            let parent = if gen.models.contains_key(&inv) {
                inv
            } else if n == "snow" {
                "block/snow_height2".to_string()
            } else {
                let parts = block_parts(b.default_state);
                match parts.first().and_then(|p| p.first()) {
                    Some(v) => v.model.clone(),
                    None => {
                        gen.models.insert(name, md("item/generated", &[("layer0", format!("item/{n}"))]));
                        continue;
                    }
                }
            };
            gen.models.insert(name, md(&parent, &[]));
            continue;
        }
        let layers = flat_layers(n);
        let tex: Vec<(String, String)> = layers.into_iter().enumerate().map(|(i, t)| (format!("layer{i}"), t)).collect();
        let tex_ref: Vec<(&str, String)> = tex.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
        gen.models.insert(name, md("item/generated", &tex_ref));
    }
}

fn layers_of(m: &ResolvedModel, n: &str) -> Vec<(String, i8)> {
    let mut out = Vec::new();
    for i in 0..16 {
        match m.texture(&format!("layer{i}")) {
            Some(t) => out.push((t, layer_tint(n, i))),
            None => break,
        }
    }
    out
}

/// Planifie le modèle d'un item à partir de la banque (pack importé prioritaire).
pub fn plan_item(bank: &ModelBank, item_name: &str) -> ItemPlan {
    let reg = registry();
    let block_state = reg.block_by_name(item_name).map(|b| b.default_state);
    let model_name = format!("item/{item_name}");
    let resolved = bank.resolve(&model_name);
    let fallback_flat = || ItemPlan::Flat(vec![(format!("item/{item_name}"), -1)]);
    match resolved {
        Ok(m) => match m.root {
            Root::Generated => {
                let l = layers_of(&m, item_name);
                if l.is_empty() {
                    fallback_flat()
                } else {
                    ItemPlan::Flat(l)
                }
            }
            Root::Entity => ItemPlan::Special(m.texture("particle").unwrap_or_else(|| "missingno".into())),
            Root::Normal => match block_state {
                Some(s) => ItemPlan::Block { state: s, model: (!m.elements.is_empty()).then_some(model_name) },
                None => match m.texture("particle") {
                    Some(t) => ItemPlan::Flat(vec![(t, -1)]),
                    None => fallback_flat(),
                },
            },
        },
        Err(e) => {
            log::debug!("modèle d'item '{model_name}' : {e}");
            match block_state {
                Some(s) => ItemPlan::Block { state: s, model: None },
                None => fallback_flat(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustc_hash::FxHashMap;

    fn bank() -> ModelBank {
        let mut gen = Gen::new();
        let reg = registry();
        for s in 0..reg.state_count() as u16 {
            gen.parts(s);
        }
        let mut cache: FxHashMap<u16, Vec<Part>> = FxHashMap::default();
        for b in &reg.blocks {
            cache.insert(b.default_state, gen.parts(b.default_state));
        }
        register_builtin_items(&mut gen, &|s| cache.get(&s).cloned().unwrap_or_default());
        ModelBank::new(&gen.models, &FxHashMap::default())
    }

    #[test]
    fn vanilla_item_kinds() {
        let b = bank();
        assert_eq!(plan_item(&b, "stick"), ItemPlan::Flat(vec![("item/stick".into(), -1)]));
        assert!(matches!(plan_item(&b, "stone"), ItemPlan::Block { model: Some(_), .. }));
        assert_eq!(plan_item(&b, "poppy"), ItemPlan::Flat(vec![("block/poppy".into(), -1)]));
        assert_eq!(plan_item(&b, "oak_door"), ItemPlan::Flat(vec![("item/oak_door".into(), -1)]));
        assert!(matches!(plan_item(&b, "chest"), ItemPlan::Special(_)));
        assert_eq!(plan_item(&b, "potion"), ItemPlan::Flat(vec![("item/potion_overlay".into(), 0), ("item/potion".into(), -1)]));
        assert_eq!(
            plan_item(&b, "pig_spawn_egg"),
            ItemPlan::Flat(vec![("item/spawn_egg".into(), 0), ("item/spawn_egg_overlay".into(), 1)])
        );
        assert_eq!(plan_item(&b, "grass"), ItemPlan::Flat(vec![("block/grass".into(), 0)]));
        match plan_item(&b, "oak_fence") {
            ItemPlan::Block { model: Some(m), .. } => assert_eq!(m, "item/oak_fence"),
            other => panic!("{other:?}"),
        }
        assert_eq!(b.resolve("item/oak_fence").unwrap().name, "item/oak_fence");
        assert_eq!(b.get("item/oak_fence").unwrap().parent.as_deref(), Some("block/oak_fence_inventory"));
    }
}
