//! Fours, fumoirs et hauts-fourneaux (`AbstractFurnaceTileEntity` 1.16.5) : recettes de cuisson
//! (table écrite à la main, minecraft-data ne fournit pas les recettes de cuisson), combustibles
//! (`getBurnTimes`) et tick.
use voxel_core::block_entity::FurnaceKind;
use voxel_core::{registry, BlockEntity, ItemId, ItemStack};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FurnaceType {
    Furnace,
    Smoker,
    BlastFurnace,
}

impl From<FurnaceKind> for FurnaceType {
    fn from(k: FurnaceKind) -> Self {
        match k {
            FurnaceKind::Furnace => FurnaceType::Furnace,
            FurnaceKind::Smoker => FurnaceType::Smoker,
            FurnaceKind::BlastFurnace => FurnaceType::BlastFurnace,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cat {
    Ore,
    Food,
    Equipment,
    Other,
}

/// Recettes de cuisson (entrée, sortie, xp, catégorie).
const SMELTING: &[(&str, &str, f32, Cat)] = &[
    ("iron_ore", "iron_ingot", 0.7, Cat::Ore),
    ("gold_ore", "gold_ingot", 1.0, Cat::Ore),
    ("nether_gold_ore", "gold_ingot", 1.0, Cat::Ore),
    ("diamond_ore", "diamond", 1.0, Cat::Ore),
    ("emerald_ore", "emerald", 1.0, Cat::Ore),
    ("lapis_ore", "lapis_lazuli", 0.2, Cat::Ore),
    ("redstone_ore", "redstone", 0.7, Cat::Ore),
    ("coal_ore", "coal", 0.1, Cat::Ore),
    ("nether_quartz_ore", "quartz", 0.2, Cat::Ore),
    ("ancient_debris", "netherite_scrap", 2.0, Cat::Ore),
    ("beef", "cooked_beef", 0.35, Cat::Food),
    ("porkchop", "cooked_porkchop", 0.35, Cat::Food),
    ("chicken", "cooked_chicken", 0.35, Cat::Food),
    ("mutton", "cooked_mutton", 0.35, Cat::Food),
    ("rabbit", "cooked_rabbit", 0.35, Cat::Food),
    ("cod", "cooked_cod", 0.35, Cat::Food),
    ("salmon", "cooked_salmon", 0.35, Cat::Food),
    ("potato", "baked_potato", 0.35, Cat::Food),
    ("kelp", "dried_kelp", 0.1, Cat::Food),
    ("sand", "glass", 0.1, Cat::Other),
    ("red_sand", "glass", 0.1, Cat::Other),
    ("cobblestone", "stone", 0.1, Cat::Other),
    ("stone", "smooth_stone", 0.1, Cat::Other),
    ("sandstone", "smooth_sandstone", 0.1, Cat::Other),
    ("red_sandstone", "smooth_red_sandstone", 0.1, Cat::Other),
    ("quartz_block", "smooth_quartz", 0.1, Cat::Other),
    ("stone_bricks", "cracked_stone_bricks", 0.1, Cat::Other),
    ("nether_bricks", "cracked_nether_bricks", 0.1, Cat::Other),
    ("polished_blackstone_bricks", "cracked_polished_blackstone_bricks", 0.1, Cat::Other),
    ("clay_ball", "brick", 0.3, Cat::Other),
    ("clay", "terracotta", 0.35, Cat::Other),
    ("netherrack", "nether_brick", 0.1, Cat::Other),
    ("cactus", "green_dye", 1.0, Cat::Other),
    ("sea_pickle", "lime_dye", 0.1, Cat::Other),
    ("chorus_fruit", "popped_chorus_fruit", 0.1, Cat::Other),
    ("wet_sponge", "sponge", 0.15, Cat::Other),
];

const COLORS: &[&str] = &[
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
const OVERWORLD_WOODS: &[&str] = &["oak", "spruce", "birch", "jungle", "acacia", "dark_oak"];

/// Cuisson ajoutée par un mod de données (`smelting` / `blasting` / `smoking` 1.16.5).
#[derive(Clone, Debug)]
pub struct ExtraSmelt {
    /// Objets acceptés en entrée.
    pub input: Vec<ItemId>,
    /// Seul type de four qui accepte cette recette (comme les types de recette vanilla).
    pub furnace: FurnaceType,
    pub result: ItemStack,
    pub xp: f32,
}

/// Cuissons de mods, consultées après la table vanilla. État global au processus (voir
/// `crafting::set_extra_recipes`).
static EXTRA: std::sync::RwLock<Vec<ExtraSmelt>> = std::sync::RwLock::new(Vec::new());

/// Remplace les cuissons de mods (liste vide : retire tout).
pub fn set_extra_smelting(list: Vec<ExtraSmelt>) {
    *EXTRA.write().unwrap_or_else(|e| e.into_inner()) = list;
}

/// Résultat de cuisson : (sortie, xp) selon le type de four.
pub fn smelt_result(ty: FurnaceType, input: ItemId) -> Option<(ItemStack, f32)> {
    vanilla_smelt_result(ty, input).or_else(|| {
        let extra = EXTRA.read().unwrap_or_else(|e| e.into_inner());
        extra.iter().find(|e| e.furnace == ty && e.input.contains(&input)).map(|e| (e.result.clone(), e.xp))
    })
}

/// Résultat de cuisson selon la seule table vanilla.
pub fn vanilla_smelt_result(ty: FurnaceType, input: ItemId) -> Option<(ItemStack, f32)> {
    let name = registry().item(input)?.name.as_str();
    let (out, xp, cat): (String, f32, Cat) = if let Some((_, o, xp, c)) = SMELTING.iter().find(|(i, ..)| *i == name) {
        ((*o).to_string(), *xp, *c)
    } else if let Some(color) = name.strip_suffix("_terracotta").filter(|c| COLORS.contains(c)) {
        (format!("{color}_glazed_terracotta"), 0.1, Cat::Other)
    } else if OVERWORLD_WOODS.iter().any(|w| {
        let base = name.strip_prefix("stripped_").unwrap_or(name);
        base == format!("{w}_log") || base == format!("{w}_wood")
    }) {
        ("charcoal".to_string(), 0.15, Cat::Other)
    } else if let Some((mat, piece)) = name.rsplit_once('_') {
        let nugget = match mat {
            "iron" | "chainmail" => "iron_nugget",
            "golden" => "gold_nugget",
            _ => return None,
        };
        let ok = matches!(piece, "pickaxe" | "shovel" | "axe" | "hoe" | "sword" | "helmet" | "chestplate" | "leggings" | "boots")
            || name == "iron_horse_armor"
            || name == "golden_horse_armor";
        if !ok {
            return None;
        }
        (nugget.to_string(), 0.1, Cat::Equipment)
    } else {
        return None;
    };
    let allowed = match ty {
        FurnaceType::Furnace => true,
        FurnaceType::Smoker => cat == Cat::Food,
        FurnaceType::BlastFurnace => cat == Cat::Ore || cat == Cat::Equipment,
    };
    if !allowed {
        return None;
    }
    let st = ItemStack::of(&out, 1);
    (!st.is_empty()).then_some((st, xp))
}

/// Durée de cuisson (ticks).
pub fn cook_time(ty: FurnaceType) -> u16 {
    match ty {
        FurnaceType::Furnace => 200,
        _ => 100,
    }
}

/// Durée de combustion d'un combustible (ticks), 0 si non combustible.
pub fn burn_time(item: ItemId) -> u16 {
    let Some(def) = registry().item(item) else { return 0 };
    let n = def.name.as_str();
    if n.starts_with("crimson") || n.starts_with("warped") {
        return 0; // bois du Nether non inflammable
    }
    match n {
        "lava_bucket" => return 20000,
        "coal_block" => return 16000,
        "dried_kelp_block" => return 4001,
        "blaze_rod" => return 2400,
        "coal" | "charcoal" => return 1600,
        "scaffolding" => return 400,
        "note_block" | "bookshelf" | "lectern" | "jukebox" | "chest" | "trapped_chest" | "crafting_table" | "daylight_detector" | "bow"
        | "fishing_rod" | "ladder" | "crossbow" | "loom" | "barrel" | "cartography_table" | "fletching_table" | "smithing_table"
        | "composter" => return 300,
        "stick" | "bowl" | "dead_bush" => return 100,
        "bamboo" => return 50,
        _ => {}
    }
    let wooden = OVERWORLD_WOODS.iter().any(|w| n.starts_with(w)) || n.starts_with("stripped_");
    if n.ends_with("_boat") {
        return 1200;
    }
    if n.ends_with("_banner") {
        return 300;
    }
    if n.ends_with("_wool") || n.ends_with("_sapling") {
        return 100;
    }
    if n.ends_with("_carpet") {
        return 67;
    }
    if n.starts_with("wooden_") {
        return 200;
    }
    if wooden {
        if n.ends_with("_log") || n.ends_with("_wood") || n.ends_with("_planks") || n.ends_with("_stairs") || n.ends_with("_trapdoor") {
            return 300;
        }
        if n.ends_with("_pressure_plate") || n.ends_with("_fence") || n.ends_with("_fence_gate") {
            return 300;
        }
        if n.ends_with("_slab") {
            return 150;
        }
        if n.ends_with("_sign") || n.ends_with("_door") {
            return 200;
        }
        if n.ends_with("_button") {
            return 100;
        }
    }
    0
}

pub fn is_fuel(item: ItemId) -> bool {
    burn_time(item) > 0
}

/// Résultat d'un tick de four.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FurnaceTick {
    /// Contenu modifié (à sauvegarder / renvoyer aux spectateurs).
    pub changed: bool,
    /// Nouvel état `lit` si changé.
    pub lit_changed: Option<bool>,
}

fn can_smelt(items: &[ItemStack; 3], ty: FurnaceType) -> Option<(ItemStack, f32)> {
    if items[0].is_empty() {
        return None;
    }
    let (out, xp) = smelt_result(ty, items[0].item)?;
    let cur = &items[2];
    if cur.is_empty() {
        return Some((out, xp));
    }
    if !cur.can_stack_with(&out) {
        return None;
    }
    if cur.count as u32 + out.count as u32 <= cur.max_stack() as u32 {
        Some((out, xp))
    } else {
        None
    }
}

/// Avance un four d'un tick (`AbstractFurnaceTileEntity.tick`).
pub fn tick_furnace(be: &mut BlockEntity) -> FurnaceTick {
    let BlockEntity::Furnace { kind, items, burn_time: bt, burn_total, cook_time: ct, cook_total, xp } = be else {
        return FurnaceTick::default();
    };
    let ty = FurnaceType::from(*kind);
    let was_burning = *bt > 0;
    let mut changed = false;
    if *bt > 0 {
        *bt -= 1;
    }
    let total = cook_time(ty);
    if *cook_total == 0 {
        *cook_total = total;
    }
    if *bt > 0 || (!items[1].is_empty() && !items[0].is_empty()) {
        let recipe = can_smelt(items, ty);
        if *bt == 0 && recipe.is_some() {
            let fuel = burn_time(items[1].item);
            *bt = fuel;
            *burn_total = fuel;
            if *bt > 0 {
                changed = true;
                let rem = crate::crafting::container_item(items[1].item);
                items[1].shrink(1);
                if items[1].is_empty() {
                    items[1] = rem;
                }
            }
        }
        if let (true, Some((out, gain))) = (*bt > 0, recipe) {
            *ct += 1;
            if *ct >= *cook_total {
                *ct = 0;
                *cook_total = total;
                // Éponge mouillée + seau vide en combustible -> seau d'eau.
                if items[0].name() == "wet_sponge" && items[1].name() == "bucket" {
                    items[1] = ItemStack::of("water_bucket", 1);
                }
                if items[2].is_empty() {
                    items[2] = out;
                } else {
                    items[2].count += out.count;
                }
                items[0].shrink(1);
                *xp += gain;
                changed = true;
            }
        } else {
            *ct = 0;
        }
    } else if *bt == 0 && *ct > 0 {
        *ct = ct.saturating_sub(2).min(*cook_total);
    }
    let burning = *bt > 0;
    FurnaceTick { changed: changed || burning, lit_changed: (burning != was_burning).then_some(burning) }
}

/// Propriétés de fenêtre vanilla (0 burn, 1 burn_total, 2 cook, 3 cook_total).
pub fn window_properties(be: &BlockEntity) -> [i16; 4] {
    match be {
        BlockEntity::Furnace { burn_time, burn_total, cook_time, cook_total, .. } => {
            [*burn_time as i16, *burn_total as i16, *cook_time as i16, *cook_total as i16]
        }
        _ => [0; 4],
    }
}

/// Nouveau four vide.
pub fn new_furnace(kind: FurnaceKind) -> BlockEntity {
    BlockEntity::Furnace {
        kind,
        items: [ItemStack::EMPTY, ItemStack::EMPTY, ItemStack::EMPTY],
        burn_time: 0,
        burn_total: 0,
        cook_time: 0,
        cook_total: cook_time(FurnaceType::from(kind)),
        xp: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_smelt_in_simulated_ticks() {
        let mut be = new_furnace(FurnaceKind::Furnace);
        if let BlockEntity::Furnace { items, .. } = &mut be {
            items[0] = ItemStack::of("iron_ore", 2);
            items[1] = ItemStack::of("oak_planks", 1); // 300 ticks = 1.5 objets
        }
        let mut lit_on = None;
        for t in 0..200 {
            let r = tick_furnace(&mut be);
            if t == 0 {
                lit_on = r.lit_changed;
            }
        }
        assert_eq!(lit_on, Some(true));
        let BlockEntity::Furnace { items, xp, cook_time, burn_time, .. } = &be else { unreachable!() };
        assert_eq!(items[2].name(), "iron_ingot");
        assert_eq!(items[2].count, 1, "1 lingot après 200 ticks");
        assert_eq!(items[0].count, 1);
        assert!(items[1].is_empty(), "planche consommée");
        assert!((xp - 0.7).abs() < 1e-6);
        assert_eq!(*cook_time, 0);
        assert_eq!(*burn_time, 101, "1er tick : allumage sans décrément (vanilla)");
        // Le combustible s'épuise avant le second lingot : la progression régresse de 2/tick.
        let mut lit_off = None;
        for _ in 0..150 {
            if let Some(l) = tick_furnace(&mut be).lit_changed {
                lit_off = Some(l);
            }
        }
        assert_eq!(lit_off, Some(false));
        let BlockEntity::Furnace { items, cook_time, .. } = &be else { unreachable!() };
        assert_eq!(items[2].count, 1);
        assert_eq!(*cook_time, 0);
    }

    #[test]
    fn recipes_and_fuels() {
        let id = |n: &str| registry().item_id(n);
        assert_eq!(smelt_result(FurnaceType::Furnace, id("sand")).unwrap().0.name(), "glass");
        assert_eq!(smelt_result(FurnaceType::Furnace, id("oak_log")).unwrap().0.name(), "charcoal");
        assert_eq!(smelt_result(FurnaceType::Furnace, id("white_terracotta")).unwrap().0.name(), "white_glazed_terracotta");
        assert_eq!(smelt_result(FurnaceType::Furnace, id("iron_sword")).unwrap().0.name(), "iron_nugget");
        assert!(smelt_result(FurnaceType::Smoker, id("iron_ore")).is_none());
        assert!(smelt_result(FurnaceType::BlastFurnace, id("beef")).is_none());
        assert!(smelt_result(FurnaceType::BlastFurnace, id("gold_ore")).is_some());
        assert!(smelt_result(FurnaceType::Furnace, id("crimson_stem")).is_none());
        assert_eq!(burn_time(id("coal")), 1600);
        assert_eq!(burn_time(id("lava_bucket")), 20000);
        assert_eq!(burn_time(id("oak_slab")), 150);
        assert_eq!(burn_time(id("stick")), 100);
        assert_eq!(burn_time(id("crimson_planks")), 0);
        assert_eq!(burn_time(id("stone")), 0);
    }
}
