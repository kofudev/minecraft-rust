//! Table de propriétés de gameplay par bloc (physique, sons, catégorie de comportement),
//! précalculée une fois depuis le registry 1.16.5. Les valeurs reprennent les constantes
//! vanilla 1.16.5 (`Block.Properties` : slipperiness, speedFactor, jumpFactor, SoundType).
use std::sync::OnceLock;
use voxel_core::glam::DVec3;
use voxel_core::{registry, BlockId, BlockStateId};

/// Comportement à l'atterrissage (`Block.onLanded` / `onFallenUpon`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Normal,
    /// Rebond total, aucun dégât (sauf accroupi).
    Slime,
    /// Rebond 0.66, dégâts x0.5.
    Bed,
    /// Dégâts x0.2 (botte de foin).
    Hay,
    /// Dégâts x0.2 (bloc de miel).
    Honey,
}

/// Groupe sonore vanilla (`SoundType`) : noms d'évènements 1.16.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundGroup {
    pub break_sound: &'static str,
    pub step: &'static str,
    pub place: &'static str,
    pub hit: &'static str,
    pub fall: &'static str,
    pub volume: f32,
    pub pitch: f32,
}

macro_rules! group {
    ($n:literal) => {
        group!($n, 1.0, 1.0)
    };
    ($n:literal, $v:expr, $p:expr) => {
        SoundGroup {
            break_sound: concat!("block.", $n, ".break"),
            step: concat!("block.", $n, ".step"),
            place: concat!("block.", $n, ".place"),
            hit: concat!("block.", $n, ".hit"),
            fall: concat!("block.", $n, ".fall"),
            volume: $v,
            pitch: $p,
        }
    };
}

pub mod sounds {
    use super::SoundGroup;
    pub const STONE: SoundGroup = group!("stone");
    pub const WOOD: SoundGroup = group!("wood");
    pub const GRAVEL: SoundGroup = group!("gravel");
    pub const GRASS: SoundGroup = group!("grass");
    pub const METAL: SoundGroup = group!("metal", 1.0, 1.5);
    pub const GLASS: SoundGroup = group!("glass");
    pub const WOOL: SoundGroup = group!("wool");
    pub const SAND: SoundGroup = group!("sand");
    pub const SNOW: SoundGroup = group!("snow");
    pub const LADDER: SoundGroup = group!("ladder");
    pub const ANVIL: SoundGroup = group!("anvil", 0.3, 1.0);
    pub const SLIME: SoundGroup = group!("slime_block");
    pub const HONEY: SoundGroup = group!("honey_block");
    pub const WET_GRASS: SoundGroup = group!("wet_grass");
    pub const CORAL: SoundGroup = group!("coral_block");
    pub const BAMBOO: SoundGroup = group!("bamboo");
    pub const SCAFFOLDING: SoundGroup = group!("scaffolding");
    pub const LANTERN: SoundGroup = group!("lantern");
    pub const STEM: SoundGroup = group!("stem");
    pub const NYLIUM: SoundGroup = group!("nylium");
    pub const FUNGUS: SoundGroup = group!("fungus");
    pub const ROOTS: SoundGroup = group!("roots");
    pub const SHROOMLIGHT: SoundGroup = group!("shroomlight");
    pub const WEEPING_VINES: SoundGroup = group!("weeping_vines");
    pub const SOUL_SAND: SoundGroup = group!("soul_sand");
    pub const SOUL_SOIL: SoundGroup = group!("soul_soil");
    pub const BASALT: SoundGroup = group!("basalt");
    pub const WART_BLOCK: SoundGroup = group!("wart_block");
    pub const NETHERRACK: SoundGroup = group!("netherrack");
    pub const NETHER_BRICKS: SoundGroup = group!("nether_bricks");
    pub const NETHER_SPROUTS: SoundGroup = group!("nether_sprouts");
    pub const NETHER_ORE: SoundGroup = group!("nether_ore");
    pub const BONE_BLOCK: SoundGroup = group!("bone_block");
    pub const NETHERITE: SoundGroup = group!("netherite_block");
    pub const ANCIENT_DEBRIS: SoundGroup = group!("ancient_debris");
    pub const LODESTONE: SoundGroup = group!("lodestone");
    pub const CHAIN: SoundGroup = group!("chain");
    pub const NETHER_GOLD_ORE: SoundGroup = group!("nether_gold_ore");
    pub const GILDED_BLACKSTONE: SoundGroup = group!("gilded_blackstone");
    pub const SWEET_BERRY_BUSH: SoundGroup = SoundGroup {
        break_sound: "block.sweet_berry_bush.break",
        step: "block.grass.step",
        place: "block.sweet_berry_bush.place",
        hit: "block.grass.hit",
        fall: "block.grass.fall",
        volume: 1.0,
        pitch: 1.0,
    };
    /// Cultures : casse spécifique, pas d'herbe, pose « item.crop.plant ».
    pub const CROP: SoundGroup = SoundGroup {
        break_sound: "block.crop.break",
        step: "block.grass.step",
        place: "item.crop.plant",
        hit: "block.grass.hit",
        fall: "block.grass.fall",
        volume: 1.0,
        pitch: 1.0,
    };
    pub const NETHER_WART: SoundGroup = SoundGroup {
        break_sound: "block.nether_wart.break",
        step: "block.stone.step",
        place: "item.nether_wart.plant",
        hit: "block.stone.hit",
        fall: "block.stone.fall",
        volume: 1.0,
        pitch: 1.0,
    };
}

/// Catégorie de comportement (placement, mises à jour de voisinage, interactions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Air,
    Water,
    Lava,
    Stairs,
    Slab,
    /// Bloc à propriété `axis` (bûches, piliers, foin...).
    Pillar,
    Torch,
    WallTorch,
    Door {
        iron: bool,
    },
    Trapdoor {
        iron: bool,
    },
    FenceGate,
    Fence,
    /// Vitres et barreaux de fer.
    Pane,
    Wall,
    Bed,
    /// Plantes de deux blocs (tournesol, hautes herbes...).
    TallPlant,
    /// Plante posée sur terre/herbe (fleurs, herbes, pousses, champignons...).
    Plant,
    Sapling,
    Crop,
    SugarCane,
    Cactus,
    DeadBush,
    Mushroom,
    LilyPad,
    NetherWart,
    Leaves,
    /// Herbe/podzol/mycélium (propriété `snowy`).
    SnowyDirt,
    SnowLayer,
    Ice,
    /// Sable, gravier, poudre de béton (tombent).
    Falling,
    Ladder,
    Button {
        wooden: bool,
    },
    Lever,
    PressurePlate,
    Sign,
    WallSign,
    Chest,
    Furnace,
    CraftingTable,
    Barrel,
    Rail,
    RedstoneWire,
    Carpet,
    Fire,
    Farmland,
    /// Bloc orienté horizontalement face au joueur (citrouille, four...).
    FacingHorizontal,
    /// Bloc orienté dans 6 directions (piston, distributeur...).
    FacingAll,
    Other,
}

/// Propriétés de gameplay d'un bloc.
#[derive(Clone, Copy, Debug)]
pub struct BlockInfo {
    pub slipperiness: f32,
    pub speed_factor: f32,
    pub jump_factor: f32,
    pub climbable: bool,
    /// Multiplicateur de mouvement (toile d'araignée, buisson de baies).
    pub stuck: Option<DVec3>,
    pub landing: Landing,
    pub sound: SoundGroup,
    pub kind: Kind,
    /// (encouragement, inflammabilité) vanilla `FireBlock.setFireInfo`.
    pub fire: (u8, u8),
    /// Remplaçable lors d'un placement (herbe, neige 1 couche, fluides...).
    pub replaceable: bool,
    /// Le bloc subit des ticks aléatoires.
    pub random_ticks: bool,
}

static TABLE: OnceLock<Vec<BlockInfo>> = OnceLock::new();

/// Informations de gameplay d'un bloc.
pub fn block_info(block: BlockId) -> &'static BlockInfo {
    let t = TABLE.get_or_init(build);
    &t[(block as usize).min(t.len() - 1)]
}

/// Informations de gameplay du bloc d'un état.
#[inline]
pub fn info(state: BlockStateId) -> &'static BlockInfo {
    block_info(registry().block_id_of(state))
}

fn is_wool_like(n: &str) -> bool {
    n.ends_with("_wool") || (n.ends_with("_carpet") && n != "moss_carpet") || n == "cactus" || n == "cake" || n.ends_with("_banner")
}

fn sound_for(n: &str, material: Option<&str>) -> SoundGroup {
    use sounds::*;
    let has = |s: &str| n.contains(s);
    match n {
        "ladder" => return LADDER,
        "slime_block" => return SLIME,
        "honey_block" => return HONEY,
        "scaffolding" => return SCAFFOLDING,
        "lantern" | "soul_lantern" => return LANTERN,
        "chain" => return CHAIN,
        "lodestone" => return LODESTONE,
        "bone_block" => return BONE_BLOCK,
        "netherite_block" => return NETHERITE,
        "ancient_debris" => return ANCIENT_DEBRIS,
        "nether_gold_ore" => return NETHER_GOLD_ORE,
        "nether_quartz_ore" => return NETHER_ORE,
        "gilded_blackstone" => return GILDED_BLACKSTONE,
        "netherrack" => return NETHERRACK,
        "soul_sand" => return SOUL_SAND,
        "soul_soil" => return SOUL_SOIL,
        "basalt" | "polished_basalt" => return BASALT,
        "nether_wart_block" | "warped_wart_block" => return WART_BLOCK,
        "shroomlight" => return SHROOMLIGHT,
        "crimson_nylium" | "warped_nylium" => return NYLIUM,
        "crimson_fungus" | "warped_fungus" => return FUNGUS,
        "crimson_roots" | "warped_roots" => return ROOTS,
        "nether_sprouts" => return NETHER_SPROUTS,
        "weeping_vines" | "weeping_vines_plant" | "twisting_vines" | "twisting_vines_plant" => return WEEPING_VINES,
        "nether_wart" => return NETHER_WART,
        "sweet_berry_bush" => return SWEET_BERRY_BUSH,
        "bamboo" => return BAMBOO,
        "bamboo_sapling" => {
            return SoundGroup {
                break_sound: "block.bamboo_sapling.break",
                step: "block.bamboo.step",
                place: "block.bamboo_sapling.place",
                hit: "block.bamboo_sapling.hit",
                fall: "block.bamboo.fall",
                volume: 0.8,
                pitch: 1.0,
            }
        }
        // VineBlock : SoundType.PLANT en 1.16 (block.vine.* n'existe qu'à partir de 1.17).
        "vine" => return GRASS,
        "wheat" | "carrots" | "potatoes" | "beetroots" => return CROP,
        "pumpkin_stem" | "melon_stem" | "attached_pumpkin_stem" | "attached_melon_stem" => return WOOD,
        "seagrass" | "tall_seagrass" | "kelp" | "kelp_plant" => return WET_GRASS,
        "snow" | "snow_block" | "powder_snow" => return SNOW,
        "sand" | "red_sand" => return SAND,
        "gravel" | "dirt" | "coarse_dirt" | "farmland" | "clay" | "podzol" | "grass_path" => return GRAVEL,
        "grass_block" | "mycelium" | "hay_block" | "sponge" | "wet_sponge" | "tnt" | "lily_pad" | "sugar_cane" | "dried_kelp_block" => {
            return GRASS
        }
        "glowstone" | "sea_lantern" | "beacon" | "redstone_lamp" | "conduit" => return GLASS,
        "anvil" | "chipped_anvil" | "damaged_anvil" => return ANVIL,
        "iron_bars"
        | "iron_door"
        | "iron_trapdoor"
        | "hopper"
        | "cauldron"
        | "bell"
        | "iron_block"
        | "gold_block"
        | "diamond_block"
        | "emerald_block"
        | "lapis_block"
        | "redstone_block"
        | "heavy_weighted_pressure_plate"
        | "light_weighted_pressure_plate"
        | "rail"
        | "powered_rail"
        | "detector_rail"
        | "activator_rail"
        | "spawner"
        | "brewing_stand" => return METAL,
        "crimson_stem"
        | "warped_stem"
        | "stripped_crimson_stem"
        | "stripped_warped_stem"
        | "crimson_hyphae"
        | "warped_hyphae"
        | "stripped_crimson_hyphae"
        | "stripped_warped_hyphae" => return STEM,
        _ => {}
    }
    if has("concrete_powder") {
        return SAND;
    }
    if has("glass") || n == "ice" || n == "packed_ice" || n == "blue_ice" || n == "frosted_ice" {
        return GLASS;
    }
    if is_wool_like(n) {
        return WOOL;
    }
    if has("coral") {
        return if has("_block") { CORAL } else { WET_GRASS };
    }
    if has("nether_brick") || n == "chiseled_nether_bricks" || n == "cracked_nether_bricks" {
        return NETHER_BRICKS;
    }
    if has("shulker_box") {
        return STONE;
    }
    if n.ends_with("_leaves")
        || n.ends_with("_sapling")
        || n.starts_with("potted_")
        || matches!(n, "grass" | "fern" | "tall_grass" | "large_fern" | "dead_bush" | "brown_mushroom" | "red_mushroom")
        || matches!(
            n,
            "dandelion"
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
                | "lily_of_the_valley"
                | "wither_rose"
                | "sunflower"
                | "lilac"
                | "rose_bush"
                | "peony"
        )
        || n.ends_with("_mushroom_block")
        || n == "mushroom_stem"
    {
        // Les blocs de champignon géants sonnent bois en vanilla.
        if n.ends_with("_mushroom_block") || n == "mushroom_stem" {
            return WOOD;
        }
        if n.starts_with("potted_") {
            return STONE;
        }
        return GRASS;
    }
    match material {
        Some("wood") => WOOD,
        Some("plant") | Some("leaves") => GRASS,
        Some("dirt") => GRAVEL,
        Some("wool") => WOOL,
        _ => {
            if has("planks") || has("_log") || has("_wood") || n.starts_with("oak_") || n.starts_with("spruce_") || n.starts_with("birch_")
            {
                WOOD
            } else {
                STONE
            }
        }
    }
}

const FLOWERS: &[&str] = &[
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
    "lily_of_the_valley",
    "wither_rose",
];

pub fn is_flower(n: &str) -> bool {
    FLOWERS.contains(&n)
}

const WOOD_TYPES: &[&str] = &["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "crimson", "warped"];

/// Bloc d'une essence de bois (`oak_slab`, `stripped_birch_log`, `crimson_button`...).
pub fn is_wood_type(n: &str) -> bool {
    let n = n.strip_prefix("stripped_").unwrap_or(n);
    WOOD_TYPES.iter().any(|w| n.strip_prefix(w).is_some_and(|rest| rest.starts_with('_')))
}

fn kind_for(n: &str, has_axis: bool, facing_values: usize, has_face: bool) -> Kind {
    match n {
        "air" | "cave_air" | "void_air" => return Kind::Air,
        "water" => return Kind::Water,
        "lava" => return Kind::Lava,
        "torch" | "soul_torch" | "redstone_torch" => return Kind::Torch,
        "wall_torch" | "soul_wall_torch" | "redstone_wall_torch" => return Kind::WallTorch,
        "iron_door" => return Kind::Door { iron: true },
        "iron_trapdoor" => return Kind::Trapdoor { iron: true },
        "sunflower" | "lilac" | "rose_bush" | "peony" | "tall_grass" | "large_fern" => return Kind::TallPlant,
        "wheat" | "carrots" | "potatoes" | "beetroots" => return Kind::Crop,
        "sugar_cane" => return Kind::SugarCane,
        "cactus" => return Kind::Cactus,
        "dead_bush" => return Kind::DeadBush,
        "brown_mushroom" | "red_mushroom" => return Kind::Mushroom,
        "lily_pad" => return Kind::LilyPad,
        "nether_wart" => return Kind::NetherWart,
        "grass_block" | "podzol" | "mycelium" => return Kind::SnowyDirt,
        "snow" => return Kind::SnowLayer,
        "ice" => return Kind::Ice,
        "sand" | "red_sand" | "gravel" => return Kind::Falling,
        "ladder" => return Kind::Ladder,
        "lever" => return Kind::Lever,
        "chest" | "trapped_chest" => return Kind::Chest,
        "furnace" | "smoker" | "blast_furnace" => return Kind::Furnace,
        "crafting_table" => return Kind::CraftingTable,
        "barrel" => return Kind::Barrel,
        "rail" | "powered_rail" | "detector_rail" | "activator_rail" => return Kind::Rail,
        "redstone_wire" => return Kind::RedstoneWire,
        "fire" | "soul_fire" => return Kind::Fire,
        "farmland" => return Kind::Farmland,
        "iron_bars" => return Kind::Pane,
        "grass" | "fern" | "crimson_roots" | "warped_roots" | "nether_sprouts" | "crimson_fungus" | "warped_fungus" => return Kind::Plant,
        _ => {}
    }
    if n.ends_with("_concrete_powder") {
        return Kind::Falling;
    }
    if n.ends_with("_stairs") {
        return Kind::Stairs;
    }
    if n.ends_with("_slab") {
        return Kind::Slab;
    }
    if n.ends_with("_trapdoor") {
        return Kind::Trapdoor { iron: false };
    }
    if n.ends_with("_door") {
        return Kind::Door { iron: false };
    }
    if n.ends_with("_fence_gate") {
        return Kind::FenceGate;
    }
    if n.ends_with("_fence") {
        return Kind::Fence;
    }
    if n.ends_with("_wall") && !n.ends_with("_wall_sign") && !n.ends_with("_wall_torch") && !n.ends_with("_wall_banner") {
        return Kind::Wall;
    }
    if n == "glass_pane" || n.ends_with("_stained_glass_pane") {
        return Kind::Pane;
    }
    if n.ends_with("_bed") {
        return Kind::Bed;
    }
    if n.ends_with("_sapling") {
        return Kind::Sapling;
    }
    if is_flower(n) {
        return Kind::Plant;
    }
    if n.ends_with("_leaves") {
        return Kind::Leaves;
    }
    if n.ends_with("_button") {
        return Kind::Button { wooden: WOOD_TYPES.iter().any(|w| n.starts_with(w)) };
    }
    if n.ends_with("_pressure_plate") {
        return Kind::PressurePlate;
    }
    if n.ends_with("_wall_sign") {
        return Kind::WallSign;
    }
    if n.ends_with("_sign") {
        return Kind::Sign;
    }
    if n.ends_with("_carpet") {
        return Kind::Carpet;
    }
    if has_axis {
        return Kind::Pillar;
    }
    if has_face {
        return Kind::Other;
    }
    match facing_values {
        4 => Kind::FacingHorizontal,
        6 => Kind::FacingAll,
        _ => Kind::Other,
    }
}

/// (encouragement, inflammabilité) de `FireBlock.init` (1.16.5).
fn fire_for(n: &str) -> (u8, u8) {
    let nether_wood = n.starts_with("crimson") || n.starts_with("warped");
    if nether_wood {
        return (0, 0);
    }
    let wooden = WOOD_TYPES.iter().any(|w| n.starts_with(w));
    if wooden
        && (n.ends_with("_planks") || n.ends_with("_slab") || n.ends_with("_fence_gate") || n.ends_with("_fence") || n.ends_with("_stairs"))
    {
        return (5, 20);
    }
    if n.ends_with("_log") || n.ends_with("_wood") {
        return (5, 5);
    }
    if n.ends_with("_leaves") {
        return (30, 60);
    }
    if n.ends_with("_wool") {
        return (30, 60);
    }
    if n.ends_with("_carpet") {
        return (60, 20);
    }
    if is_flower(n)
        || matches!(n, "grass" | "fern" | "dead_bush" | "sunflower" | "lilac" | "rose_bush" | "peony" | "tall_grass" | "large_fern")
    {
        return (60, 100);
    }
    match n {
        "bookshelf" => (30, 20),
        "tnt" => (15, 100),
        "vine" => (15, 100),
        "coal_block" => (5, 5),
        "hay_block" => (60, 20),
        "target" => (15, 20),
        "dried_kelp_block" => (30, 60),
        "scaffolding" => (60, 60),
        "lectern" => (30, 20),
        "composter" => (5, 20),
        "sweet_berry_bush" => (60, 100),
        "beehive" => (5, 20),
        "bee_nest" => (30, 20),
        "bamboo" => (60, 60),
        _ => (0, 0),
    }
}

fn build() -> Vec<BlockInfo> {
    let r = registry();
    r.blocks
        .iter()
        .map(|b| {
            let n = b.name.as_str();
            let slipperiness = match n {
                "ice" | "packed_ice" | "frosted_ice" => 0.98,
                "blue_ice" => 0.989,
                "slime_block" => 0.8,
                _ => 0.6,
            };
            let speed_factor = match n {
                "soul_sand" | "honey_block" => 0.4,
                _ => 1.0,
            };
            let jump_factor = if n == "honey_block" { 0.5 } else { 1.0 };
            let climbable = matches!(
                n,
                "ladder" | "vine" | "scaffolding" | "weeping_vines" | "weeping_vines_plant" | "twisting_vines" | "twisting_vines_plant"
            );
            let stuck = match n {
                "cobweb" => Some(DVec3::new(0.25, 0.05f32 as f64, 0.25)),
                "sweet_berry_bush" => Some(DVec3::new(0.8f32 as f64, 0.75, 0.8f32 as f64)),
                _ => None,
            };
            let landing = match n {
                "slime_block" => Landing::Slime,
                "hay_block" => Landing::Hay,
                "honey_block" => Landing::Honey,
                _ if n.ends_with("_bed") => Landing::Bed,
                _ => Landing::Normal,
            };
            let has_axis = b.property_index("axis").is_some();
            let facing_values = b.property_index("facing").map(|i| b.properties[i].values.len()).unwrap_or(0);
            let has_face = b.property_index("face").is_some();
            let kind = kind_for(n, has_axis, facing_values, has_face);
            let replaceable = matches!(
                n,
                "air"
                    | "cave_air"
                    | "void_air"
                    | "water"
                    | "lava"
                    | "grass"
                    | "fern"
                    | "dead_bush"
                    | "vine"
                    | "seagrass"
                    | "tall_seagrass"
                    | "tall_grass"
                    | "large_fern"
                    | "fire"
                    | "soul_fire"
                    | "structure_void"
                    | "crimson_roots"
                    | "warped_roots"
                    | "nether_sprouts"
                    | "snow"
            );
            let random_ticks = matches!(
                kind,
                Kind::SnowyDirt
                    | Kind::Leaves
                    | Kind::Crop
                    | Kind::SugarCane
                    | Kind::Cactus
                    | Kind::Ice
                    | Kind::SnowLayer
                    | Kind::Farmland
                    | Kind::NetherWart
                    | Kind::Fire
                    | Kind::Sapling
            );
            BlockInfo {
                slipperiness,
                speed_factor,
                jump_factor,
                climbable,
                stuck,
                landing,
                sound: sound_for(n, crate::items::vanilla_material(n, b.material.as_deref())),
                kind,
                fire: fire_for(n),
                replaceable,
                random_ticks,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_constants() {
        let r = registry();
        let id = |n: &str| r.block_by_name(n).unwrap().id;
        assert_eq!(block_info(id("ice")).slipperiness, 0.98);
        assert_eq!(block_info(id("blue_ice")).slipperiness, 0.989);
        assert_eq!(block_info(id("slime_block")).slipperiness, 0.8);
        assert_eq!(block_info(id("stone")).slipperiness, 0.6);
        assert_eq!(block_info(id("soul_sand")).speed_factor, 0.4);
        assert!(block_info(id("ladder")).climbable);
        assert_eq!(block_info(id("oak_stairs")).kind, Kind::Stairs);
        assert_eq!(block_info(id("oak_log")).kind, Kind::Pillar);
        assert_eq!(block_info(id("oak_door")).kind, Kind::Door { iron: false });
        assert_eq!(block_info(id("stone")).sound.break_sound, "block.stone.break");
        assert_eq!(block_info(id("oak_planks")).sound.place, "block.wood.place");
        assert_eq!(block_info(id("grass_block")).sound.step, "block.grass.step");
        assert_eq!(block_info(id("glass")).sound.break_sound, "block.glass.break");
        assert_eq!(block_info(id("furnace")).kind, Kind::Furnace);
        assert_eq!(block_info(id("pumpkin")).kind, Kind::Other);
        assert_eq!(block_info(id("carved_pumpkin")).kind, Kind::FacingHorizontal);
        assert_eq!(block_info(id("piston")).kind, Kind::FacingAll);
        assert_eq!(block_info(id("cobblestone_wall")).kind, Kind::Wall);
        assert_eq!(block_info(id("oak_planks")).fire, (5, 20));
    }

    #[test]
    fn all_sound_events_exist_in_116_sound_list() {
        let list: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../voxel-core/data/mc1165/sounds.json")).unwrap();
        let names: std::collections::HashSet<&str> = list.iter().filter_map(|v| v["name"].as_str()).collect();
        for b in &registry().blocks {
            let s = block_info(b.id).sound;
            for e in [s.break_sound, s.step, s.place, s.hit, s.fall] {
                assert!(names.contains(e), "son inconnu {e} pour {}", b.name);
            }
        }
    }
}
