//! Données de biomes 1.16.5 utiles à la génération : profondeur/échelle (`depth`/`scale`),
//! catégorie, précipitations, température (avec ajustement d'altitude et modificateur
//! `FROZEN` des océans gelés), surface builder. Les IDs sont ceux de vanilla (registry).
use crate::noise::PerlinSimplexNoise;
use crate::rng::JavaRandom;
use std::sync::OnceLock;
use voxel_core::{registry, BiomeId};

pub mod id {
    pub const OCEAN: i32 = 0;
    pub const PLAINS: i32 = 1;
    pub const DESERT: i32 = 2;
    pub const MOUNTAINS: i32 = 3;
    pub const FOREST: i32 = 4;
    pub const TAIGA: i32 = 5;
    pub const SWAMP: i32 = 6;
    pub const RIVER: i32 = 7;
    pub const NETHER_WASTES: i32 = 8;
    pub const THE_END: i32 = 9;
    pub const FROZEN_OCEAN: i32 = 10;
    pub const FROZEN_RIVER: i32 = 11;
    pub const SNOWY_TUNDRA: i32 = 12;
    pub const SNOWY_MOUNTAINS: i32 = 13;
    pub const MUSHROOM_FIELDS: i32 = 14;
    pub const MUSHROOM_FIELD_SHORE: i32 = 15;
    pub const BEACH: i32 = 16;
    pub const DESERT_HILLS: i32 = 17;
    pub const WOODED_HILLS: i32 = 18;
    pub const TAIGA_HILLS: i32 = 19;
    pub const MOUNTAIN_EDGE: i32 = 20;
    pub const JUNGLE: i32 = 21;
    pub const JUNGLE_HILLS: i32 = 22;
    pub const JUNGLE_EDGE: i32 = 23;
    pub const DEEP_OCEAN: i32 = 24;
    pub const STONE_SHORE: i32 = 25;
    pub const SNOWY_BEACH: i32 = 26;
    pub const BIRCH_FOREST: i32 = 27;
    pub const BIRCH_FOREST_HILLS: i32 = 28;
    pub const DARK_FOREST: i32 = 29;
    pub const SNOWY_TAIGA: i32 = 30;
    pub const SNOWY_TAIGA_HILLS: i32 = 31;
    pub const GIANT_TREE_TAIGA: i32 = 32;
    pub const GIANT_TREE_TAIGA_HILLS: i32 = 33;
    pub const WOODED_MOUNTAINS: i32 = 34;
    pub const SAVANNA: i32 = 35;
    pub const SAVANNA_PLATEAU: i32 = 36;
    pub const BADLANDS: i32 = 37;
    pub const WOODED_BADLANDS_PLATEAU: i32 = 38;
    pub const BADLANDS_PLATEAU: i32 = 39;
    pub const SMALL_END_ISLANDS: i32 = 40;
    pub const END_MIDLANDS: i32 = 41;
    pub const END_HIGHLANDS: i32 = 42;
    pub const END_BARRENS: i32 = 43;
    pub const WARM_OCEAN: i32 = 44;
    pub const LUKEWARM_OCEAN: i32 = 45;
    pub const COLD_OCEAN: i32 = 46;
    pub const DEEP_WARM_OCEAN: i32 = 47;
    pub const DEEP_LUKEWARM_OCEAN: i32 = 48;
    pub const DEEP_COLD_OCEAN: i32 = 49;
    pub const DEEP_FROZEN_OCEAN: i32 = 50;
    pub const SUNFLOWER_PLAINS: i32 = 129;
    pub const DESERT_LAKES: i32 = 130;
    pub const GRAVELLY_MOUNTAINS: i32 = 131;
    pub const FLOWER_FOREST: i32 = 132;
    pub const TAIGA_MOUNTAINS: i32 = 133;
    pub const SWAMP_HILLS: i32 = 134;
    pub const ICE_SPIKES: i32 = 140;
    pub const MODIFIED_JUNGLE: i32 = 149;
    pub const MODIFIED_JUNGLE_EDGE: i32 = 151;
    pub const TALL_BIRCH_FOREST: i32 = 155;
    pub const TALL_BIRCH_HILLS: i32 = 156;
    pub const DARK_FOREST_HILLS: i32 = 157;
    pub const SNOWY_TAIGA_MOUNTAINS: i32 = 158;
    pub const GIANT_SPRUCE_TAIGA: i32 = 160;
    pub const GIANT_SPRUCE_TAIGA_HILLS: i32 = 161;
    pub const MODIFIED_GRAVELLY_MOUNTAINS: i32 = 162;
    pub const SHATTERED_SAVANNA: i32 = 163;
    pub const SHATTERED_SAVANNA_PLATEAU: i32 = 164;
    pub const ERODED_BADLANDS: i32 = 165;
    pub const MODIFIED_WOODED_BADLANDS_PLATEAU: i32 = 166;
    pub const MODIFIED_BADLANDS_PLATEAU: i32 = 167;
    pub const BAMBOO_JUNGLE: i32 = 168;
    pub const BAMBOO_JUNGLE_HILLS: i32 = 169;
    pub const SOUL_SAND_VALLEY: i32 = 170;
    pub const CRIMSON_FOREST: i32 = 171;
    pub const WARPED_FOREST: i32 = 172;
    pub const BASALT_DELTAS: i32 = 173;
}
use id::*;

/// Surface builder vanilla associé au biome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// DEFAULT (top, under, underwater).
    Default(&'static str, &'static str, &'static str),
    Mountain,
    GravellyMountain,
    ShatteredSavanna,
    GiantTreeTaiga,
    Swamp,
    Badlands,
    WoodedBadlands,
    ErodedBadlands,
    FrozenOcean,
    Nether,
    SoulSandValley,
    BasaltDeltas,
    NetherForest(&'static str, &'static str, &'static str),
}

const GRASS: Surface = Surface::Default("grass_block", "dirt", "gravel");

/// Catégorie de biome (`Biome.BiomeCategory`), utilisée par `Layers.isSame`.
pub fn category(b: i32) -> u8 {
    static T: OnceLock<[u8; 256]> = OnceLock::new();
    let t = T.get_or_init(|| {
        let cats = [
            "none",
            "taiga",
            "extreme_hills",
            "jungle",
            "mesa",
            "plains",
            "savanna",
            "icy",
            "the_end",
            "beach",
            "forest",
            "ocean",
            "desert",
            "river",
            "swamp",
            "mushroom",
            "nether",
        ];
        let mut t = [255u8; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            if let Some(bd) = registry().biome(i as BiomeId) {
                *slot = cats.iter().position(|c| *c == bd.category).unwrap_or(0) as u8;
            }
        }
        t
    });
    t[(b & 255) as usize]
}
pub const CAT_JUNGLE: u8 = 3;
pub const CAT_OCEAN: u8 = 11;

/// Échelle (`scale`) vanilla 1.16.5 ; la profondeur vient du registry.
pub fn depth_scale(b: i32) -> (f32, f32) {
    let depth = registry().biome(b as BiomeId).map(|d| d.depth).unwrap_or(0.1);
    let scale = match b {
        OCEAN | DEEP_OCEAN | WARM_OCEAN | LUKEWARM_OCEAN | COLD_OCEAN | FROZEN_OCEAN | DEEP_WARM_OCEAN | DEEP_LUKEWARM_OCEAN
        | DEEP_COLD_OCEAN | DEEP_FROZEN_OCEAN => 0.1,
        PLAINS | SUNFLOWER_PLAINS | DESERT | SNOWY_TUNDRA | SAVANNA => 0.05,
        DESERT_HILLS
        | WOODED_HILLS
        | TAIGA_HILLS
        | SNOWY_MOUNTAINS
        | JUNGLE_HILLS
        | BIRCH_FOREST_HILLS
        | SNOWY_TAIGA_HILLS
        | GIANT_TREE_TAIGA_HILLS
        | BAMBOO_JUNGLE_HILLS
        | MODIFIED_WOODED_BADLANDS_PLATEAU
        | MODIFIED_BADLANDS_PLATEAU => 0.3,
        DESERT_LAKES => 0.25,
        MOUNTAINS | WOODED_MOUNTAINS | GRAVELLY_MOUNTAINS | MODIFIED_GRAVELLY_MOUNTAINS => 0.5,
        MOUNTAIN_EDGE => 0.3,
        FLOWER_FOREST
        | TAIGA_MOUNTAINS
        | MODIFIED_JUNGLE
        | MODIFIED_JUNGLE_EDGE
        | TALL_BIRCH_FOREST
        | DARK_FOREST_HILLS
        | SNOWY_TAIGA_MOUNTAINS => 0.4,
        SWAMP => 0.1,
        SWAMP_HILLS => 0.3,
        RIVER | FROZEN_RIVER => 0.0,
        ICE_SPIKES => 0.45,
        MUSHROOM_FIELDS => 0.3,
        MUSHROOM_FIELD_SHORE | BEACH | SNOWY_BEACH => 0.025,
        STONE_SHORE => 0.8,
        TALL_BIRCH_HILLS => 0.5,
        SAVANNA_PLATEAU | WOODED_BADLANDS_PLATEAU | BADLANDS_PLATEAU => 0.025,
        SHATTERED_SAVANNA => 1.225,
        SHATTERED_SAVANNA_PLATEAU => 1.2125,
        _ => 0.2,
    };
    (depth, scale)
}

pub fn base_temperature(b: i32) -> f32 {
    registry().biome(b as BiomeId).map(|d| d.temperature).unwrap_or(0.5)
}

pub fn is_snowy_precipitation(b: i32) -> bool {
    registry().biome(b as BiomeId).map(|d| d.precipitation == "snow").unwrap_or(false)
}

struct ClimateNoises {
    temperature: PerlinSimplexNoise,
    frozen: PerlinSimplexNoise,
    info: PerlinSimplexNoise,
}

fn climate() -> &'static ClimateNoises {
    static N: OnceLock<ClimateNoises> = OnceLock::new();
    N.get_or_init(|| ClimateNoises {
        temperature: PerlinSimplexNoise::new(&mut JavaRandom::new(1234), &[0]),
        frozen: PerlinSimplexNoise::new(&mut JavaRandom::new(3456), &[-2, -1, 0]),
        info: PerlinSimplexNoise::new(&mut JavaRandom::new(2345), &[0]),
    })
}

/// `Biome.BIOME_INFO_NOISE` (marais, fleurs...).
pub fn biome_info_noise(x: f64, z: f64) -> f64 {
    climate().info.get_value(x, z, false)
}

/// `Biome.getTemperature(pos)` : modificateur FROZEN + refroidissement au-dessus de y=64.
pub fn temperature_at(b: i32, x: i32, y: i32, z: i32) -> f32 {
    let mut f = base_temperature(b);
    if b == FROZEN_OCEAN || b == DEEP_FROZEN_OCEAN {
        let c = climate();
        let d = c.frozen.get_value(x as f64 * 0.05, z as f64 * 0.05, false) * 7.0;
        let e = c.info.get_value(x as f64 * 0.2, z as f64 * 0.2, false);
        if d + e < 0.3 {
            let h = c.info.get_value(x as f64 * 0.09, z as f64 * 0.09, false);
            if h < 0.8 {
                f = 0.2;
            }
        }
    }
    if y > 64 {
        let g = (climate().temperature.get_value((x as f32 / 8.0) as f64, (z as f32 / 8.0) as f64, false) * 4.0) as f32;
        f - (g + y as f32 - 64.0) * 0.05 / 30.0
    } else {
        f
    }
}

/// Neige/glace possibles (`getTemperature < 0.15`).
#[inline]
pub fn is_cold_at(b: i32, x: i32, y: i32, z: i32) -> bool {
    temperature_at(b, x, y, z) < 0.15
}

pub fn surface(b: i32) -> Surface {
    match b {
        DESERT | DESERT_HILLS | DESERT_LAKES | BEACH | SNOWY_BEACH => Surface::Default("sand", "sand", "gravel"),
        STONE_SHORE => Surface::Default("stone", "stone", "gravel"),
        MOUNTAINS | WOODED_MOUNTAINS => Surface::Mountain,
        GRAVELLY_MOUNTAINS | MODIFIED_GRAVELLY_MOUNTAINS => Surface::GravellyMountain,
        SHATTERED_SAVANNA | SHATTERED_SAVANNA_PLATEAU => Surface::ShatteredSavanna,
        GIANT_TREE_TAIGA | GIANT_TREE_TAIGA_HILLS | GIANT_SPRUCE_TAIGA | GIANT_SPRUCE_TAIGA_HILLS => Surface::GiantTreeTaiga,
        SWAMP | SWAMP_HILLS => Surface::Swamp,
        BADLANDS | BADLANDS_PLATEAU | MODIFIED_BADLANDS_PLATEAU => Surface::Badlands,
        WOODED_BADLANDS_PLATEAU | MODIFIED_WOODED_BADLANDS_PLATEAU => Surface::WoodedBadlands,
        ERODED_BADLANDS => Surface::ErodedBadlands,
        FROZEN_OCEAN | DEEP_FROZEN_OCEAN => Surface::FrozenOcean,
        LUKEWARM_OCEAN | DEEP_LUKEWARM_OCEAN => Surface::Default("grass_block", "dirt", "sand"),
        WARM_OCEAN | DEEP_WARM_OCEAN => Surface::Default("sand", "sand", "sand"),
        MUSHROOM_FIELDS | MUSHROOM_FIELD_SHORE => Surface::Default("mycelium", "dirt", "gravel"),
        ICE_SPIKES => Surface::Default("snow_block", "dirt", "gravel"),
        NETHER_WASTES => Surface::Nether,
        SOUL_SAND_VALLEY => Surface::SoulSandValley,
        BASALT_DELTAS => Surface::BasaltDeltas,
        CRIMSON_FOREST => Surface::NetherForest("crimson_nylium", "netherrack", "nether_wart_block"),
        WARPED_FOREST => Surface::NetherForest("warped_nylium", "netherrack", "warped_wart_block"),
        THE_END | SMALL_END_ISLANDS | END_MIDLANDS | END_HIGHLANDS | END_BARRENS => Surface::Default("end_stone", "end_stone", "end_stone"),
        _ => GRASS,
    }
}

/// Matériau de surface « top » du biome (carvers, lacs, spawn).
pub fn top_material(b: i32) -> &'static str {
    match surface(b) {
        Surface::Default(t, _, _) => t,
        Surface::Badlands | Surface::WoodedBadlands | Surface::ErodedBadlands => "red_sand",
        Surface::Nether => "netherrack",
        Surface::SoulSandValley => "soul_sand",
        Surface::BasaltDeltas => "blackstone",
        Surface::NetherForest(t, _, _) => t,
        _ => "grass_block",
    }
}

#[inline]
pub fn is_shallow_ocean(b: i32) -> bool {
    matches!(b, WARM_OCEAN | LUKEWARM_OCEAN | OCEAN | COLD_OCEAN | FROZEN_OCEAN)
}
#[inline]
pub fn is_ocean(b: i32) -> bool {
    matches!(
        b,
        WARM_OCEAN
            | LUKEWARM_OCEAN
            | OCEAN
            | COLD_OCEAN
            | FROZEN_OCEAN
            | DEEP_WARM_OCEAN
            | DEEP_LUKEWARM_OCEAN
            | DEEP_OCEAN
            | DEEP_COLD_OCEAN
            | DEEP_FROZEN_OCEAN
    )
}

/// Variante « mutée » (`Biomes` id + 128).
pub fn mutation(b: i32) -> Option<i32> {
    Some(match b {
        PLAINS => SUNFLOWER_PLAINS,
        DESERT => DESERT_LAKES,
        MOUNTAINS => GRAVELLY_MOUNTAINS,
        FOREST => FLOWER_FOREST,
        TAIGA => TAIGA_MOUNTAINS,
        SWAMP => SWAMP_HILLS,
        SNOWY_TUNDRA => ICE_SPIKES,
        JUNGLE => MODIFIED_JUNGLE,
        JUNGLE_EDGE => MODIFIED_JUNGLE_EDGE,
        BIRCH_FOREST => TALL_BIRCH_FOREST,
        BIRCH_FOREST_HILLS => TALL_BIRCH_HILLS,
        DARK_FOREST => DARK_FOREST_HILLS,
        SNOWY_TAIGA => SNOWY_TAIGA_MOUNTAINS,
        GIANT_TREE_TAIGA => GIANT_SPRUCE_TAIGA,
        GIANT_TREE_TAIGA_HILLS => GIANT_SPRUCE_TAIGA_HILLS,
        WOODED_MOUNTAINS => MODIFIED_GRAVELLY_MOUNTAINS,
        SAVANNA => SHATTERED_SAVANNA,
        SAVANNA_PLATEAU => SHATTERED_SAVANNA_PLATEAU,
        BADLANDS => ERODED_BADLANDS,
        WOODED_BADLANDS_PLATEAU => MODIFIED_WOODED_BADLANDS_PLATEAU,
        BADLANDS_PLATEAU => MODIFIED_BADLANDS_PLATEAU,
        _ => return None,
    })
}

/// Biomes d'apparition du joueur (`playerSpawnFriendly`).
pub fn is_spawn_biome(b: i32) -> bool {
    matches!(b, FOREST | PLAINS | TAIGA | TAIGA_HILLS | WOODED_HILLS | JUNGLE | JUNGLE_HILLS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biome_ids_match_registry() {
        let r = registry();
        for (name, b) in
            [("plains", PLAINS), ("deep_frozen_ocean", DEEP_FROZEN_OCEAN), ("ice_spikes", ICE_SPIKES), ("basalt_deltas", BASALT_DELTAS)]
        {
            assert_eq!(r.biome_id(name) as i32, b, "{name}");
        }
        assert_eq!(category(DEEP_OCEAN), CAT_OCEAN);
        assert_eq!(category(BAMBOO_JUNGLE), CAT_JUNGLE);
        assert_ne!(category(PLAINS), category(FOREST));
        assert!(is_cold_at(SNOWY_TUNDRA, 0, 70, 0));
        assert!(!is_cold_at(DESERT, 0, 70, 0));
    }
}
