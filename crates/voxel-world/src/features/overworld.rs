//! Décorations de l'Overworld par biome (listes 1.16.5 de `BiomeDefaultFeatures`, ordre par
//! étape de génération ; graine par feature = `setFeatureSeed(decorationSeed, index, step)`).
use super::ore::{self, run_ore};
use super::tree::{place_huge_mushroom, place_tree, TreeKind};
use super::vegetation as veg;
use super::{height, GenRegion, Heightmap};
use crate::biome::{self, id::*};
use crate::blocks::{b, st};
use crate::rng::JavaRandom;
use voxel_core::BlockPos;

const STEP_LAKES: i32 = 1;
const STEP_LOCAL: i32 = 2;
const STEP_ORES: i32 = 6;
const STEP_VEGETAL: i32 = 8;

/// Sélecteur d'arbres (`RANDOM_SELECTOR` vanilla : poids successifs, sinon défaut).
struct Trees {
    pick: &'static [(TreeKind, f32)],
    default: TreeKind,
    count: i32,
    extra_chance: f32,
}

fn trees_for(bio: i32) -> Option<Trees> {
    use TreeKind::*;
    let t = |pick, default, count, extra_chance| Some(Trees { pick, default, count, extra_chance });
    match bio {
        PLAINS | SUNFLOWER_PLAINS => t(&[(FancyOak, 0.33333334)], Oak, 0, 0.05),
        FOREST | WOODED_HILLS => t(&[(Birch, 0.2), (FancyOak, 0.1)], Oak, 10, 0.1),
        FLOWER_FOREST => t(&[(Birch, 0.2), (FancyOak, 0.1)], Oak, 6, 0.1),
        BIRCH_FOREST | BIRCH_FOREST_HILLS => t(&[], Birch, 10, 0.1),
        TALL_BIRCH_FOREST | TALL_BIRCH_HILLS => t(&[(TallBirch, 0.5)], Birch, 10, 0.1),
        TAIGA | TAIGA_HILLS | TAIGA_MOUNTAINS | SNOWY_TAIGA | SNOWY_TAIGA_HILLS | SNOWY_TAIGA_MOUNTAINS => {
            t(&[(Pine, 0.33333334)], Spruce, 10, 0.1)
        }
        GIANT_TREE_TAIGA | GIANT_TREE_TAIGA_HILLS => {
            t(&[(MegaSpruce, 0.025641026), (MegaPine, 0.30769232), (Pine, 0.33333334)], Spruce, 10, 0.1)
        }
        GIANT_SPRUCE_TAIGA | GIANT_SPRUCE_TAIGA_HILLS => t(&[(MegaSpruce, 0.33333334), (Pine, 0.33333334)], Spruce, 10, 0.1),
        MOUNTAINS | GRAVELLY_MOUNTAINS | MOUNTAIN_EDGE => t(&[(Spruce, 0.666), (FancyOak, 0.1)], Oak, 0, 0.1),
        WOODED_MOUNTAINS | MODIFIED_GRAVELLY_MOUNTAINS => t(&[(Spruce, 0.666), (FancyOak, 0.1)], Oak, 3, 0.1),
        SAVANNA | SAVANNA_PLATEAU => t(&[(Acacia, 0.8)], Oak, 1, 0.1),
        SHATTERED_SAVANNA | SHATTERED_SAVANNA_PLATEAU => t(&[(Acacia, 0.8)], Oak, 2, 0.1),
        JUNGLE | JUNGLE_HILLS | MODIFIED_JUNGLE => t(&[(FancyOak, 0.1), (JungleBush, 0.5), (MegaJungle, 0.33333334)], Jungle, 50, 0.1),
        JUNGLE_EDGE | MODIFIED_JUNGLE_EDGE => t(&[(FancyOak, 0.1), (JungleBush, 0.5)], Jungle, 2, 0.1),
        BAMBOO_JUNGLE | BAMBOO_JUNGLE_HILLS => t(&[(FancyOak, 0.05), (JungleBush, 0.15), (MegaJungle, 0.7)], JungleNoVines, 30, 0.1),
        SWAMP | SWAMP_HILLS => t(&[], Swamp, 2, 0.1),
        WOODED_BADLANDS_PLATEAU | MODIFIED_WOODED_BADLANDS_PLATEAU => t(&[], Oak, 5, 0.1),
        SNOWY_TUNDRA | SNOWY_MOUNTAINS => t(&[], Spruce, 0, 0.1),
        _ => None,
    }
}

fn place_trees(w: &mut GenRegion, r: &mut JavaRandom, origin: BlockPos, t: &Trees) {
    let n = t.count + if r.next_float() < t.extra_chance { 1 } else { 0 };
    for _ in 0..n {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let y = height(w, Heightmap::MotionBlocking, x, z);
        let mut kind = t.default;
        for (k, chance) in t.pick {
            if r.next_float() < *chance {
                kind = *k;
                break;
            }
        }
        place_tree(w, BlockPos::new(x, y, z), kind, r, false);
    }
}

/// Forêt noire : grille 4x4 (`DARK_OAK_TREE` decorator) de chênes noirs/champignons géants.
fn dark_forest(w: &mut GenRegion, r: &mut JavaRandom, origin: BlockPos) {
    for i in 0..16 {
        let (j, k) = (i / 4, i % 4);
        let x = origin.x + j * 4 + 1 + r.next_int_bounded(3);
        let z = origin.z + k * 4 + 1 + r.next_int_bounded(3);
        let y = height(w, Heightmap::MotionBlocking, x, z);
        let p = BlockPos::new(x, y, z);
        if r.next_float() < 0.025 {
            place_huge_mushroom(w, p, false, r);
        } else if r.next_float() < 0.05 {
            place_huge_mushroom(w, p, true, r);
        } else if r.next_float() < 0.6666667 {
            place_tree(w, p, TreeKind::DarkOak, r, false);
        } else if r.next_float() < 0.2 {
            place_tree(w, p, TreeKind::Birch, r, false);
        } else if r.next_float() < 0.1 {
            place_tree(w, p, TreeKind::FancyOak, r, false);
        } else {
            place_tree(w, p, TreeKind::Oak, r, false);
        }
    }
}

/// Applique toutes les décorations du chunk `region.center` (biome bruit au centre du chunk).
pub fn decorate(w: &mut GenRegion, seed: i64) {
    let d = w.center;
    let origin = BlockPos::new(d.x * 16, 0, d.z * 16);
    let mut r = JavaRandom::new(0);
    let dseed = r.set_decoration_seed(seed, origin.x, origin.z);
    let bio = w.terrain[4].noise_biome(d.x * 4 + 2, d.z * 4 + 2).unwrap_or(PLAINS);
    let ocean = biome::is_ocean(bio);
    let river = bio == RIVER || bio == FROZEN_RIVER;
    let c = b();

    // --- LAKES ---
    let mut idx = 0;
    let feature = |r: &mut JavaRandom, idx: &mut i32, step: i32| {
        r.set_feature_seed(dseed, *idx, step);
        *idx += 1;
    };
    if !ocean && !river && bio != DESERT && bio != DESERT_HILLS {
        feature(&mut r, &mut idx, STEP_LAKES);
        if r.next_int_bounded(4) == 0 {
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let y = r.next_int_bounded(256);
            lake(w, &mut r, BlockPos::new(x, y, z), c.water, bio);
        }
    }
    if !ocean {
        feature(&mut r, &mut idx, STEP_LAKES);
        if r.next_int_bounded(8) == 0 {
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let t = r.next_int_bounded(256 - 8);
            let y = r.next_int_bounded(t + 8);
            if y < 63 || r.next_int_bounded(10) == 0 {
                lake(w, &mut r, BlockPos::new(x, y, z), c.lava, bio);
            }
        }
    }

    // --- LOCAL_MODIFICATIONS ---
    idx = 0;
    if matches!(bio, GIANT_TREE_TAIGA | GIANT_TREE_TAIGA_HILLS | GIANT_SPRUCE_TAIGA | GIANT_SPRUCE_TAIGA_HILLS) {
        feature(&mut r, &mut idx, STEP_LOCAL);
        let n = r.next_int_bounded(3);
        for _ in 0..n {
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let y = height(w, Heightmap::MotionBlocking, x, z);
            veg::forest_rock(w, &mut r, BlockPos::new(x, y, z));
        }
    }

    // --- UNDERGROUND_STRUCTURES : donjons (monster_room) ---
    r.set_feature_seed(dseed, 0, crate::structures::dungeon::STEP_UNDERGROUND_STRUCTURES);
    crate::structures::dungeon::place_dungeons(w, &mut r, origin);

    // --- UNDERGROUND_ORES ---
    idx = 0;
    for spec in ore::UNDERGROUND_VARIETY.iter().chain(ore::DEFAULT_ORES.iter()) {
        feature(&mut r, &mut idx, STEP_ORES);
        run_ore(w, &mut r, origin, spec);
    }
    if matches!(
        bio,
        BADLANDS
            | BADLANDS_PLATEAU
            | WOODED_BADLANDS_PLATEAU
            | ERODED_BADLANDS
            | MODIFIED_BADLANDS_PLATEAU
            | MODIFIED_WOODED_BADLANDS_PLATEAU
    ) {
        feature(&mut r, &mut idx, STEP_ORES);
        run_ore(w, &mut r, origin, &ore::BADLANDS_GOLD);
    }
    if matches!(bio, MOUNTAINS | WOODED_MOUNTAINS | GRAVELLY_MOUNTAINS | MODIFIED_GRAVELLY_MOUNTAINS | MOUNTAIN_EDGE) {
        feature(&mut r, &mut idx, STEP_ORES);
        ore::emeralds(w, &mut r, origin);
        feature(&mut r, &mut idx, STEP_ORES);
        run_ore(w, &mut r, origin, &ore::INFESTED);
    }
    if !matches!(bio, DESERT | DESERT_HILLS | DESERT_LAKES) {
        feature(&mut r, &mut idx, STEP_ORES);
        veg::disk(w, &mut r, origin, c.sand, (2, 4), 2, &["dirt", "grass_block"], 3);
        feature(&mut r, &mut idx, STEP_ORES);
        veg::disk(w, &mut r, origin, c.clay, (2, 1), 1, &["dirt", "clay"], 1);
        feature(&mut r, &mut idx, STEP_ORES);
        veg::disk(w, &mut r, origin, c.gravel, (2, 3), 2, &["dirt", "grass_block"], 1);
    }

    // --- VEGETAL_DECORATION ---
    idx = 0;
    let mut f = |r: &mut JavaRandom| {
        r.set_feature_seed(dseed, idx, STEP_VEGETAL);
        idx += 1;
    };
    match bio {
        ICE_SPIKES => {
            f(&mut r);
            for _ in 0..3 {
                let x = origin.x + r.next_int_bounded(16);
                let z = origin.z + r.next_int_bounded(16);
                let y = height(w, Heightmap::MotionBlocking, x, z);
                veg::ice_spike(w, &mut r, BlockPos::new(x, y, z));
            }
            f(&mut r);
            for _ in 0..2 {
                let x = origin.x + r.next_int_bounded(16);
                let z = origin.z + r.next_int_bounded(16);
                let y = height(w, Heightmap::MotionBlocking, x, z);
                veg::ice_patch(w, &mut r, BlockPos::new(x, y, z), 2);
            }
        }
        DARK_FOREST | DARK_FOREST_HILLS => {
            f(&mut r);
            dark_forest(w, &mut r, origin);
        }
        MUSHROOM_FIELDS | MUSHROOM_FIELD_SHORE => {
            f(&mut r);
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let y = height(w, Heightmap::MotionBlocking, x, z);
            let red = r.next_bool();
            place_huge_mushroom(w, BlockPos::new(x, y, z), red, &mut r);
        }
        _ => {}
    }
    if bio == BAMBOO_JUNGLE || bio == BAMBOO_JUNGLE_HILLS {
        f(&mut r);
        let n = 16;
        for _ in 0..n {
            let x = origin.x + r.next_int_bounded(16);
            let z = origin.z + r.next_int_bounded(16);
            let y = height(w, Heightmap::WorldSurface, x, z);
            veg::bamboo(w, &mut r, BlockPos::new(x, y, z), 0.2);
        }
    }
    if let Some(t) = trees_for(bio) {
        f(&mut r);
        place_trees(w, &mut r, origin, &t);
    }
    // Fleurs.
    let (flower_count, tall_flowers) = match bio {
        PLAINS | SUNFLOWER_PLAINS => (2, 0),
        FLOWER_FOREST => (10, 4),
        FOREST | WOODED_HILLS => (2, 1),
        BIRCH_FOREST | BIRCH_FOREST_HILLS | TALL_BIRCH_FOREST | TALL_BIRCH_HILLS | DARK_FOREST | DARK_FOREST_HILLS => (2, 1),
        SWAMP | SWAMP_HILLS => (1, 0),
        SAVANNA
        | SAVANNA_PLATEAU
        | SHATTERED_SAVANNA
        | SHATTERED_SAVANNA_PLATEAU
        | JUNGLE
        | JUNGLE_HILLS
        | MODIFIED_JUNGLE
        | BAMBOO_JUNGLE => (4, 0),
        _ if ocean || river || matches!(bio, DESERT | DESERT_HILLS | DESERT_LAKES | BEACH | SNOWY_BEACH | STONE_SHORE) => (0, 0),
        _ if biome::category(bio) == biome::category(BADLANDS) || biome::category(bio) == biome::category(MUSHROOM_FIELDS) => (0, 0),
        _ => (2, 0),
    };
    if tall_flowers > 0 {
        f(&mut r);
        veg::tall_flowers(w, &mut r, origin, tall_flowers);
    }
    if flower_count > 0 {
        f(&mut r);
        veg::flowers(w, &mut r, origin, bio, flower_count);
    }
    if bio == SUNFLOWER_PLAINS {
        f(&mut r);
        veg::double_plants(w, &mut r, origin, "sunflower", 10);
    }
    // Herbes : (nombre de patchs, 1 fougère sur n, fougères dominantes).
    let plains_noise = biome::biome_info_noise((origin.x + 8) as f64 / 200.0, (origin.z + 8) as f64 / 200.0) < -0.8;
    let grass = match bio {
        PLAINS | SUNFLOWER_PLAINS => (if plains_noise { 5 } else { 10 }, 0, false),
        FOREST | WOODED_HILLS | FLOWER_FOREST | BIRCH_FOREST | BIRCH_FOREST_HILLS | TALL_BIRCH_FOREST | TALL_BIRCH_HILLS | DARK_FOREST
        | DARK_FOREST_HILLS => (2, 0, false),
        TAIGA | TAIGA_HILLS | TAIGA_MOUNTAINS | SNOWY_TAIGA | SNOWY_TAIGA_HILLS | SNOWY_TAIGA_MOUNTAINS => (7, 5, true),
        GIANT_TREE_TAIGA | GIANT_TREE_TAIGA_HILLS | GIANT_SPRUCE_TAIGA | GIANT_SPRUCE_TAIGA_HILLS => (7, 5, true),
        JUNGLE | JUNGLE_HILLS | MODIFIED_JUNGLE | JUNGLE_EDGE | MODIFIED_JUNGLE_EDGE | BAMBOO_JUNGLE | BAMBOO_JUNGLE_HILLS => {
            (25, 4, false)
        }
        SAVANNA | SAVANNA_PLATEAU | SHATTERED_SAVANNA | SHATTERED_SAVANNA_PLATEAU => (20, 0, false),
        SWAMP | SWAMP_HILLS => (5, 0, false),
        BADLANDS
        | BADLANDS_PLATEAU
        | ERODED_BADLANDS
        | WOODED_BADLANDS_PLATEAU
        | MODIFIED_BADLANDS_PLATEAU
        | MODIFIED_WOODED_BADLANDS_PLATEAU => (0, 0, false),
        _ if ocean
            || matches!(
                bio,
                DESERT | DESERT_HILLS | DESERT_LAKES | BEACH | SNOWY_BEACH | STONE_SHORE | MUSHROOM_FIELDS | MUSHROOM_FIELD_SHORE
            ) =>
        {
            (0, 0, false)
        }
        _ => (1, 0, false),
    };
    if grass.0 > 0 {
        f(&mut r);
        veg::grass(w, &mut r, origin, grass.0, grass.1, grass.2);
    }
    match bio {
        PLAINS | SUNFLOWER_PLAINS => {
            f(&mut r);
            if !plains_noise {
                veg::double_plants(w, &mut r, origin, "tall_grass", 7);
            }
        }
        SAVANNA | SAVANNA_PLATEAU | SHATTERED_SAVANNA | SHATTERED_SAVANNA_PLATEAU => {
            f(&mut r);
            veg::double_plants(w, &mut r, origin, "tall_grass", 7);
        }
        TAIGA | TAIGA_HILLS | GIANT_TREE_TAIGA | GIANT_TREE_TAIGA_HILLS | GIANT_SPRUCE_TAIGA | GIANT_SPRUCE_TAIGA_HILLS | SNOWY_TAIGA => {
            f(&mut r);
            veg::double_plants(w, &mut r, origin, "large_fern", 1);
            f(&mut r);
            veg::sweet_berries(w, &mut r, origin, if matches!(bio, TAIGA | SNOWY_TAIGA) { 12 } else { 24 });
        }
        JUNGLE | JUNGLE_HILLS | MODIFIED_JUNGLE | BAMBOO_JUNGLE | BAMBOO_JUNGLE_HILLS => {
            f(&mut r);
            veg::gourds(w, &mut r, origin, "melon", 1);
            f(&mut r);
            veg::jungle_vines(w, &mut r, origin, 50);
        }
        _ => {}
    }
    // Buissons morts / cactus.
    match bio {
        DESERT | DESERT_HILLS | DESERT_LAKES => {
            f(&mut r);
            veg::dead_bushes(w, &mut r, origin, 2);
            f(&mut r);
            veg::cactus(w, &mut r, origin, 10);
        }
        BADLANDS
        | BADLANDS_PLATEAU
        | ERODED_BADLANDS
        | WOODED_BADLANDS_PLATEAU
        | MODIFIED_BADLANDS_PLATEAU
        | MODIFIED_WOODED_BADLANDS_PLATEAU => {
            f(&mut r);
            veg::dead_bushes(w, &mut r, origin, 20);
            f(&mut r);
            veg::cactus(w, &mut r, origin, 5);
        }
        SWAMP | SWAMP_HILLS | GIANT_TREE_TAIGA | GIANT_TREE_TAIGA_HILLS | GIANT_SPRUCE_TAIGA => {
            f(&mut r);
            veg::dead_bushes(w, &mut r, origin, 1);
        }
        _ => {}
    }
    // Champignons, canne à sucre, citrouilles (addDefaultMushrooms / addDefaultExtraVegetation).
    let (brown, red) = match bio {
        SWAMP | SWAMP_HILLS => (1, 1),
        MUSHROOM_FIELDS | MUSHROOM_FIELD_SHORE => (1, 2),
        GIANT_TREE_TAIGA | GIANT_TREE_TAIGA_HILLS | GIANT_SPRUCE_TAIGA | GIANT_SPRUCE_TAIGA_HILLS => (1, 4),
        _ => (4, 8),
    };
    f(&mut r);
    veg::mushrooms(w, &mut r, origin, brown, red);
    if bio == SWAMP || bio == SWAMP_HILLS {
        f(&mut r);
        veg::lily_pads(w, &mut r, origin, 4);
    }
    let cane = match bio {
        SWAMP | SWAMP_HILLS => 20,
        DESERT | DESERT_HILLS | DESERT_LAKES => 60,
        BADLANDS | BADLANDS_PLATEAU | ERODED_BADLANDS => 13,
        _ if ocean => 0,
        _ => 10,
    };
    if cane > 0 {
        f(&mut r);
        veg::sugar_cane(w, &mut r, origin, cane);
    }
    if !ocean && !matches!(bio, DESERT | DESERT_HILLS | DESERT_LAKES) {
        f(&mut r);
        veg::gourds(w, &mut r, origin, "pumpkin", 32);
    }
    // Plantes aquatiques.
    let sea = match bio {
        OCEAN | COLD_OCEAN => Some((48, 0.3, 32)),
        DEEP_OCEAN | DEEP_COLD_OCEAN | DEEP_FROZEN_OCEAN => Some((48, 0.8, 0)),
        LUKEWARM_OCEAN => Some((80, 0.3, 0)),
        DEEP_LUKEWARM_OCEAN => Some((80, 0.8, 0)),
        WARM_OCEAN | DEEP_WARM_OCEAN => Some((80, 0.3, 0)),
        RIVER => Some((48, 0.4, 0)),
        SWAMP | SWAMP_HILLS => Some((64, 0.6, 0)),
        _ => None,
    };
    if let Some((count, prob, _)) = sea {
        f(&mut r);
        veg::seagrass(w, &mut r, origin, count, prob);
    }
    match bio {
        OCEAN | DEEP_OCEAN | COLD_OCEAN | DEEP_COLD_OCEAN => {
            f(&mut r);
            veg::kelp(w, &mut r, origin, 120.0, 80.0);
        }
        LUKEWARM_OCEAN | DEEP_LUKEWARM_OCEAN => {
            f(&mut r);
            veg::kelp(w, &mut r, origin, 80.0, 80.0);
        }
        WARM_OCEAN | DEEP_WARM_OCEAN => {
            f(&mut r);
            sea_pickles(w, &mut r, origin);
        }
        _ => {}
    }
    let _ = st;
}

fn lake(w: &mut GenRegion, r: &mut JavaRandom, p: BlockPos, fluid: voxel_core::BlockStateId, fallback: i32) {
    // Les biomes du lac sont lus dans la grille du chunk décoré (approximation documentée).
    let t = w.terrain[4];
    let zoom = w.zoom_seed;
    let ba = move |x: i32, z: i32| crate::terrain::fuzzy_biome(zoom, x, 0, z, &|qx, _, qz| t.noise_biome(qx, qz).unwrap_or(fallback));
    super::lake::place_lake(w, r, p, fluid, &ba);
}

/// Cornichons de mer (océan chaud) : petits groupes sur le fond.
fn sea_pickles(w: &mut GenRegion, r: &mut JavaRandom, origin: BlockPos) {
    use super::TreeWorld;
    let reg = voxel_core::registry();
    for _ in 0..r.next_int_bounded(4) {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let y = height(w, Heightmap::OceanFloor, x, z);
        let p = BlockPos::new(x, y, z);
        if crate::blocks::is_water_block(w.get_block(p)) && reg.is_full_cube(w.get_block(p.down())) {
            let n = (r.next_int_bounded(4) + 1).to_string();
            if let Some(s) = reg.state_with("sea_pickle", &[("pickles", &n), ("waterlogged", "true")]) {
                w.set_block(p, s);
            }
        }
    }
}
