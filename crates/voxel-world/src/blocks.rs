//! Cache des états de blocs utilisés par la génération (IDs vanilla 1.16.5 via le registry).
use std::sync::OnceLock;
use voxel_core::registry::flags;
use voxel_core::{registry, BlockStateId};

/// État par défaut d'un bloc nommé (air si inconnu).
pub fn st(name: &str) -> BlockStateId {
    registry().default_state(name)
}
/// État avec propriétés (état par défaut si une propriété est invalide).
pub fn stp(name: &str, props: &[(&str, &str)]) -> BlockStateId {
    registry().state_with(name, props).unwrap_or_else(|| st(name))
}

macro_rules! blocks {
    ($($field:ident = $e:expr;)*) => {
        pub struct B { $(pub $field: BlockStateId,)* }
        fn build() -> B { B { $($field: $e,)* } }
    };
}

blocks! {
    air = 0;
    cave_air = st("cave_air");
    stone = st("stone");
    granite = st("granite");
    diorite = st("diorite");
    andesite = st("andesite");
    dirt = st("dirt");
    coarse_dirt = st("coarse_dirt");
    podzol = stp("podzol", &[("snowy", "false")]);
    grass_block = stp("grass_block", &[("snowy", "false")]);
    mycelium = stp("mycelium", &[("snowy", "false")]);
    sand = st("sand");
    red_sand = st("red_sand");
    sandstone = st("sandstone");
    red_sandstone = st("red_sandstone");
    gravel = st("gravel");
    clay = st("clay");
    water = stp("water", &[("level", "0")]);
    lava = stp("lava", &[("level", "0")]);
    ice = st("ice");
    packed_ice = st("packed_ice");
    blue_ice = st("blue_ice");
    snow = stp("snow", &[("layers", "1")]);
    snow_block = st("snow_block");
    bedrock = st("bedrock");
    obsidian = st("obsidian");
    terracotta = st("terracotta");
    white_terracotta = st("white_terracotta");
    orange_terracotta = st("orange_terracotta");
    yellow_terracotta = st("yellow_terracotta");
    brown_terracotta = st("brown_terracotta");
    red_terracotta = st("red_terracotta");
    light_gray_terracotta = st("light_gray_terracotta");
    netherrack = st("netherrack");
    soul_sand = st("soul_sand");
    soul_soil = st("soul_soil");
    basalt = stp("basalt", &[("axis", "y")]);
    blackstone = st("blackstone");
    magma_block = st("magma_block");
    crimson_nylium = st("crimson_nylium");
    warped_nylium = st("warped_nylium");
    nether_wart_block = st("nether_wart_block");
    warped_wart_block = st("warped_wart_block");
    glowstone = st("glowstone");
    end_stone = st("end_stone");
    mossy_cobblestone = st("mossy_cobblestone");
    grass = st("grass");
    fern = st("fern");
    dead_bush = st("dead_bush");
    seagrass = st("seagrass");
    kelp = st("kelp");
    kelp_plant = st("kelp_plant");
}

pub fn b() -> &'static B {
    static C: OnceLock<B> = OnceLock::new();
    C.get_or_init(build)
}

#[inline]
pub fn is_air(s: BlockStateId) -> bool {
    registry().is_air(s)
}
#[inline]
pub fn is_water(s: BlockStateId) -> bool {
    registry().has_flag(s, flags::WATER)
}
/// Bloc d'eau pure (pas une plante aquatique ni un bloc waterloggé).
#[inline]
pub fn is_water_block(s: BlockStateId) -> bool {
    registry().block_of(s).name == "water"
}
#[inline]
pub fn is_lava(s: BlockStateId) -> bool {
    registry().has_flag(s, flags::LAVA)
}
#[inline]
pub fn is_fluid(s: BlockStateId) -> bool {
    registry().has_flag(s, flags::FLUID)
}
#[inline]
pub fn name(s: BlockStateId) -> &'static str {
    registry().block_of(s).name.as_str()
}
/// `Material.blocksMotion` approché : forme de collision non vide.
#[inline]
pub fn blocks_motion(s: BlockStateId) -> bool {
    !registry().collision_shape(s).is_empty()
}
#[inline]
pub fn is_leaves(s: BlockStateId) -> bool {
    name(s).ends_with("_leaves")
}
#[inline]
pub fn is_log(s: BlockStateId) -> bool {
    let n = name(s);
    n.ends_with("_log") || n.ends_with("_wood") || n.ends_with("_stem") || n.ends_with("_hyphae")
}
/// `Material.isSolid` approché (bloc plein ou à collision, hors fluides et plantes).
#[inline]
pub fn is_solid(s: BlockStateId) -> bool {
    !is_air(s) && !is_fluid(s) && blocks_motion(s)
}
/// Plante remplaçable (`Material.REPLACEABLE_PLANT`) : herbes, fougères, buissons morts, lianes.
#[inline]
pub fn is_replaceable_plant(s: BlockStateId) -> bool {
    matches!(
        name(s),
        "grass" | "fern" | "dead_bush" | "vine" | "tall_grass" | "large_fern" | "crimson_roots" | "warped_roots" | "nether_sprouts"
    )
}
/// `Feature.isDirt` (dirt, coarse_dirt, podzol, grass_block, mycelium).
#[inline]
pub fn is_dirt(s: BlockStateId) -> bool {
    matches!(name(s), "dirt" | "coarse_dirt" | "podzol" | "grass_block" | "mycelium")
}
/// Sol accueillant un arbre (`isGrassOrDirtOrFarmland`).
#[inline]
pub fn is_soil(s: BlockStateId) -> bool {
    matches!(name(s), "dirt" | "coarse_dirt" | "podzol" | "grass_block" | "mycelium" | "farmland")
}
/// Pierres de base de l'Overworld (`BASE_STONE_OVERWORLD`).
#[inline]
pub fn is_base_stone(s: BlockStateId) -> bool {
    let c = b();
    s == c.stone || s == c.granite || s == c.diorite || s == c.andesite
}
/// Pierres de base du Nether (`BASE_STONE_NETHER`).
#[inline]
pub fn is_nether_stone(s: BlockStateId) -> bool {
    let c = b();
    s == c.netherrack || s == c.basalt || s == c.blackstone || name(s) == "basalt"
}
