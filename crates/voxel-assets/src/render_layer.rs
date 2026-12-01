//! Couches de rendu (`RenderTypeLookup` 1.16.5) et décalages aléatoires (`AbstractBlock.OffsetType`).
use crate::model::{OffsetType, RenderLayer};

const WOODS: [&str; 8] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "crimson", "warped"];

fn is_coral_plant(n: &str) -> bool {
    (n.ends_with("_coral") || n.ends_with("_coral_fan") || n.ends_with("_coral_wall_fan")) && !n.ends_with("_block")
}

/// Couche de rendu d'un bloc (nom sans namespace), d'après `RenderTypeLookup.TYPES_BY_BLOCK`
/// (feuilles : mode « fancy » → cutout_mipped) et `TYPES_BY_FLUID` (eau translucide, lave solide).
pub fn block_layer(n: &str) -> RenderLayer {
    use RenderLayer::*;
    // cutout_mipped
    if n == "grass_block"
        || n == "iron_bars"
        || n == "glass_pane"
        || n == "tripwire_hook"
        || n == "hopper"
        || n == "chain"
        || (n.ends_with("_leaves"))
    {
        return CutoutMipped;
    }
    // translucent
    if n == "ice"
        || n == "nether_portal"
        || n.ends_with("_stained_glass")
        || n.ends_with("_stained_glass_pane")
        || n == "slime_block"
        || n == "honey_block"
        || n == "frosted_ice"
        || n == "bubble_column"
        || n == "water"
        || n == "tripwire"
    {
        return Translucent;
    }
    // cutout
    let cutout = n.ends_with("_sapling")
        || n == "glass"
        || n.ends_with("_bed")
        || n.ends_with("_rail")
        || n == "rail"
        || matches!(
            n,
            "cobweb"
                | "grass"
                | "fern"
                | "dead_bush"
                | "seagrass"
                | "tall_seagrass"
                | "dandelion"
                | "poppy"
                | "blue_orchid"
                | "allium"
                | "azure_bluet"
                | "red_tulip"
                | "orange_tulip"
                | "white_tulip"
                | "pink_tulip"
                | "oxeye_daisy"
                | "cornflower"
                | "wither_rose"
                | "lily_of_the_valley"
                | "brown_mushroom"
                | "red_mushroom"
                | "torch"
                | "wall_torch"
                | "soul_torch"
                | "soul_wall_torch"
                | "fire"
                | "soul_fire"
                | "spawner"
                | "redstone_wire"
                | "wheat"
                | "ladder"
                | "redstone_torch"
                | "redstone_wall_torch"
                | "cactus"
                | "sugar_cane"
                | "repeater"
                | "attached_pumpkin_stem"
                | "attached_melon_stem"
                | "pumpkin_stem"
                | "melon_stem"
                | "vine"
                | "lily_pad"
                | "nether_wart"
                | "brewing_stand"
                | "cocoa"
                | "beacon"
                | "flower_pot"
                | "carrots"
                | "potatoes"
                | "comparator"
                | "sunflower"
                | "lilac"
                | "rose_bush"
                | "peony"
                | "tall_grass"
                | "large_fern"
                | "end_rod"
                | "chorus_plant"
                | "chorus_flower"
                | "beetroots"
                | "kelp"
                | "kelp_plant"
                | "turtle_egg"
                | "sea_pickle"
                | "conduit"
                | "bamboo_sapling"
                | "bamboo"
                | "scaffolding"
                | "stonecutter"
                | "lantern"
                | "soul_lantern"
                | "campfire"
                | "soul_campfire"
                | "sweet_berry_bush"
                | "weeping_vines"
                | "weeping_vines_plant"
                | "twisting_vines"
                | "twisting_vines_plant"
                | "nether_sprouts"
                | "crimson_fungus"
                | "warped_fungus"
                | "crimson_roots"
                | "warped_roots"
                | "iron_door"
                | "iron_trapdoor"
        )
        || n.starts_with("potted_")
        || is_coral_plant(n)
        || WOODS.iter().any(|w| n.strip_prefix(w).is_some_and(|r| r == "_door" || r == "_trapdoor"));
    if cutout {
        return Cutout;
    }
    Solid
}

/// Décalage aléatoire de rendu/sélection (`getOffsetType` 1.16.5) :
/// XYZ pour `TallGrassBlock` (grass, fern) ; XZ pour `FlowerBlock`, `DoublePlantBlock`
/// (fleurs hautes, tall_grass, large_fern), bambou, pousse de bambou, racines et pousses du Nether.
pub fn block_offset(n: &str) -> OffsetType {
    match n {
        "grass" | "fern" => OffsetType::XYZ,
        "dandelion" | "poppy" | "blue_orchid" | "allium" | "azure_bluet" | "red_tulip" | "orange_tulip" | "white_tulip"
        | "pink_tulip" | "oxeye_daisy" | "cornflower" | "wither_rose" | "lily_of_the_valley" | "sunflower" | "lilac"
        | "rose_bush" | "peony" | "tall_grass" | "large_fern" | "bamboo" | "bamboo_sapling" | "crimson_roots" | "warped_roots"
        | "nether_sprouts" => OffsetType::XZ,
        _ => OffsetType::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layers_follow_render_type_lookup() {
        assert_eq!(block_layer("stone"), RenderLayer::Solid);
        assert_eq!(block_layer("grass_block"), RenderLayer::CutoutMipped);
        assert_eq!(block_layer("oak_leaves"), RenderLayer::CutoutMipped);
        assert_eq!(block_layer("glass"), RenderLayer::Cutout);
        assert_eq!(block_layer("glass_pane"), RenderLayer::CutoutMipped);
        assert_eq!(block_layer("red_stained_glass"), RenderLayer::Translucent);
        assert_eq!(block_layer("water"), RenderLayer::Translucent);
        assert_eq!(block_layer("lava"), RenderLayer::Solid);
        assert_eq!(block_layer("dark_oak_door"), RenderLayer::Cutout);
        assert_eq!(block_layer("potted_poppy"), RenderLayer::Cutout);
        assert_eq!(block_layer("dead_brain_coral_wall_fan"), RenderLayer::Cutout);
        assert_eq!(block_layer("brain_coral_block"), RenderLayer::Solid);
        assert_eq!(block_layer("oak_planks"), RenderLayer::Solid);
        assert_eq!(block_offset("grass"), OffsetType::XYZ);
        assert_eq!(block_offset("poppy"), OffsetType::XZ);
        assert_eq!(block_offset("dead_bush"), OffsetType::None);
    }
}
