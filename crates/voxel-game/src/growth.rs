//! Croissance : pousses d'arbres (`SaplingBlock`, `Tree.attemptGrowTree`) et poudre d'os
//! (`BoneMealItem`, `IGrowable`). Les arbres utilisent `voxel_world::features::place_tree`.
//!
//! Écarts : pas de nids d'abeilles sur les arbres près des fleurs (pas d'abeilles) ; les fleurs de la poudre
//! d'os sur l'herbe sont pissenlit/coquelicot (pas de table de fleurs par biome) ; ni coraux, ni bambou,
//! ni varech, ni vignes du Nether, ni champignons géants du Nether (fungus).
use crate::block_info::{info, Kind};
use crate::blocks::can_survive;
use crate::level::{Level, UPDATE_NEIGHBORS};
use voxel_core::registry::AIR;
use voxel_core::{registry, BlockGetter, BlockPos, BlockStateId, ItemStack};
use voxel_net::{ParticleKind, S2C};
use voxel_world::features::{place_huge_mushroom, place_tree, TreeKind, TreeWorld};
use voxel_world::JavaRandom;

/// Adaptateur `TreeWorld` sur le monde serveur (les changements sont diffusés aux clients).
pub struct LevelTrees<'a>(pub &'a mut Level);

impl TreeWorld for LevelTrees<'_> {
    fn get_block(&self, pos: BlockPos) -> BlockStateId {
        self.0.get(pos)
    }
    fn set_block(&mut self, pos: BlockPos, state: BlockStateId) {
        if self.0.is_loaded(pos) {
            self.0.set_block(pos, state, UPDATE_NEIGHBORS);
        }
    }
}

fn prop<'a>(s: BlockStateId, n: &str) -> &'a str {
    registry().prop(s, n).unwrap_or("")
}

fn jrand(level: &mut Level) -> JavaRandom {
    JavaRandom::new(level.rng.next_u64() as i64)
}

/// `Tree.attemptGrowTree` : renvoie vrai si un arbre a poussé.
pub fn grow_tree(level: &mut Level, pos: BlockPos, state: BlockStateId) -> bool {
    let r = registry();
    let name = r.block_of(state).name.clone();
    let kind = name.trim_end_matches("_sapling").to_string();
    let mut rng = jrand(level);
    // Grands arbres 2x2 (sapin, jungle, chêne noir).
    if matches!(kind.as_str(), "spruce" | "jungle" | "dark_oak") {
        for (i, j) in [(0, 0), (0, -1), (-1, 0), (-1, -1)] {
            let cells = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)];
            if cells
                .iter()
                .all(|(dx, dz)| level.get(pos.offset(*dx, 0, *dz)) == state || r.block_of(level.get(pos.offset(*dx, 0, *dz))).name == name)
            {
                let tk = match kind.as_str() {
                    "spruce" => {
                        if rng.next_int_bounded(2) == 0 {
                            TreeKind::MegaSpruce
                        } else {
                            TreeKind::MegaPine
                        }
                    }
                    "jungle" => TreeKind::MegaJungle,
                    _ => TreeKind::DarkOak,
                };
                let saved: Vec<(BlockPos, BlockStateId)> = cells
                    .iter()
                    .map(|(dx, dz)| {
                        let q = pos.offset(*dx, 0, *dz);
                        (q, level.get(q))
                    })
                    .collect();
                for (q, _) in &saved {
                    level.set_block(*q, AIR, 0);
                }
                let corner = pos.offset(i, 0, j);
                if place_tree(&mut LevelTrees(level), corner, tk, &mut rng, true) {
                    return true;
                }
                for (q, s) in saved {
                    level.set_block(q, s, 0);
                }
                return false;
            }
        }
        if kind == "dark_oak" {
            return false;
        }
    }
    let tk = match kind.as_str() {
        "oak" => {
            if rng.next_int_bounded(10) == 0 {
                TreeKind::FancyOak
            } else {
                TreeKind::Oak
            }
        }
        "spruce" => TreeKind::Spruce,
        "birch" => TreeKind::Birch,
        "jungle" => TreeKind::JungleNoVines,
        "acacia" => TreeKind::Acacia,
        _ => return false,
    };
    level.set_block(pos, AIR, 0);
    if place_tree(&mut LevelTrees(level), pos, tk, &mut rng, true) {
        true
    } else {
        level.set_block(pos, state, 0);
        false
    }
}

/// `SaplingBlock.grow` : stade 0 -> 1, puis arbre.
pub fn sapling_grow(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    if prop(state, "stage") == "0" {
        level.set_block(pos, registry().set_prop(state, "stage", "1"), 0);
    } else {
        grow_tree(level, pos, state);
    }
}

/// `SaplingBlock.randomTick`.
pub fn random_tick(level: &mut Level, pos: BlockPos, state: BlockStateId) -> bool {
    if info(state).kind != Kind::Sapling {
        return false;
    }
    if level.light_at(pos.up(), 0) >= 9 && level.rng.next_int(7) == 0 {
        sapling_grow(level, pos, state);
    }
    true
}

fn set_age(level: &mut Level, pos: BlockPos, state: BlockStateId, age: i32) {
    level.set_block(pos, registry().set_prop(state, "age", &age.to_string()), UPDATE_NEIGHBORS);
}

/// `GrassBlock.grow` : herbe et fleurs autour.
fn grow_grass_block(level: &mut Level, pos: BlockPos) {
    let r = registry();
    let up = pos.up();
    let grass = r.default_state("grass");
    'outer: for i in 0..128 {
        let mut bp = up;
        for _ in 0..i / 16 {
            let dx = level.rng.next_int(3) - 1;
            let dy = (level.rng.next_int(3) - 1) * level.rng.next_int(3) / 2;
            let dz = level.rng.next_int(3) - 1;
            bp = bp.offset(dx, dy, dz);
            if r.block_of(level.get(bp.down())).name != "grass_block" || r.is_opaque(level.get(bp)) {
                continue 'outer;
            }
        }
        let b1 = level.get(bp);
        if b1 == grass && level.rng.next_int(10) == 0 {
            grow_plant(level, bp, b1);
        }
        if r.is_air(level.get(bp)) {
            let s =
                if level.rng.next_int(8) == 0 { r.default_state(if level.rng.next_bool() { "dandelion" } else { "poppy" }) } else { grass };
            if can_survive(level, s, bp) {
                level.set_block(bp, s, UPDATE_NEIGHBORS);
            }
        }
    }
}

/// Herbe / fougère -> plante haute.
fn grow_plant(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    let r = registry();
    let tall = if r.block_of(state).name == "fern" { "large_fern" } else { "tall_grass" };
    let low = r.state_with(tall, &[("half", "lower")]).unwrap_or(AIR);
    if can_survive(level, low, pos) && r.is_air(level.get(pos.up())) {
        let hi = r.state_with(tall, &[("half", "upper")]).unwrap_or(AIR);
        level.set_block(pos, low, UPDATE_NEIGHBORS);
        level.set_block(pos.up(), hi, UPDATE_NEIGHBORS);
    }
}

/// `BoneMealItem.applyBonemeal` : renvoie vrai si le bloc est « croissable » (la poudre est consommée).
pub fn bone_meal(level: &mut Level, pos: BlockPos, state: BlockStateId) -> bool {
    let r = registry();
    let name = r.block_of(state).name.as_str();
    let grew = match info(state).kind {
        Kind::Sapling => {
            if level.rng.next_f32() < 0.45 {
                sapling_grow(level, pos, state);
            }
            true
        }
        Kind::Crop => {
            let age = r.prop_int(state, "age").unwrap_or(0);
            let max = if name == "beetroots" { 3 } else { 7 };
            if age >= max {
                return false;
            }
            if name == "beetroots" {
                if level.rng.next_f32() < 0.75 {
                    set_age(level, pos, state, age + 1);
                }
            } else {
                let n = level.rng.range(2, 5);
                set_age(level, pos, state, (age + n).min(max));
            }
            true
        }
        _ => match name {
            "melon_stem" | "pumpkin_stem" => {
                let age = r.prop_int(state, "age").unwrap_or(0);
                if age >= 7 {
                    return false;
                }
                let n = level.rng.range(2, 5);
                set_age(level, pos, state, (age + n).min(7));
                true
            }
            "cocoa" => {
                let age = r.prop_int(state, "age").unwrap_or(0);
                if age >= 2 {
                    return false;
                }
                set_age(level, pos, state, age + 1);
                true
            }
            "sweet_berry_bush" => {
                let age = r.prop_int(state, "age").unwrap_or(0);
                if age >= 3 {
                    return false;
                }
                set_age(level, pos, state, age + 1);
                true
            }
            "grass_block" => {
                if !r.is_air(level.get(pos.up())) {
                    return false;
                }
                grow_grass_block(level, pos);
                true
            }
            "grass" | "fern" => {
                grow_plant(level, pos, state);
                true
            }
            "brown_mushroom" | "red_mushroom" => {
                if level.rng.next_f32() < 0.4 {
                    let mut rng = jrand(level);
                    level.set_block(pos, AIR, 0);
                    if !place_huge_mushroom(&mut LevelTrees(level), pos, name == "red_mushroom", &mut rng) {
                        level.set_block(pos, state, 0);
                    }
                }
                true
            }
            "sunflower" | "lilac" | "rose_bush" | "peony" => {
                let lower = if prop(state, "half") == "upper" { pos.down() } else { pos };
                level.spawn_drops(lower, vec![ItemStack::of(name, 1)]);
                true
            }
            _ => false,
        },
    };
    if grew {
        level.broadcast(
            pos.chunk(),
            None,
            S2C::Particles {
                kind: ParticleKind::HappyVillager,
                pos: pos.center(),
                spread: glam::Vec3::new(0.4, 0.4, 0.4),
                speed: 0.0,
                count: 15,
            },
        );
    }
    grew
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fluid::tests_support::flat_level;
    use voxel_core::Dimension;

    #[test]
    fn sapling_stage_then_tree() {
        let r = registry();
        let mut level = flat_level(Dimension::Overworld);
        level.set_block(BlockPos::new(0, 59, 0), r.default_state("grass_block"), 0);
        let sap = r.default_state("oak_sapling");
        let p = BlockPos::new(0, 60, 0);
        level.set_block(p, sap, 0);
        sapling_grow(&mut level, p, sap);
        assert_eq!(prop(level.get(p), "stage"), "1");
        let s1 = level.get(p);
        sapling_grow(&mut level, p, s1);
        let log = (60..75).filter(|y| r.block_of(level.get(BlockPos::new(0, *y, 0))).name.ends_with("_log")).count();
        assert!(log >= 4, "tronc attendu, {log} bûches");
        let leaves = (60..80).any(|y| r.block_of(level.get(BlockPos::new(1, y, 1))).name.ends_with("_leaves"));
        assert!(leaves, "feuillage attendu");
    }

    #[test]
    fn bone_meal_grows_wheat_and_grass() {
        let r = registry();
        let mut level = flat_level(Dimension::Overworld);
        level.set_block(BlockPos::new(0, 59, 0), r.default_state("farmland"), 0);
        let w = r.default_state("wheat");
        level.set_block(BlockPos::new(0, 60, 0), w, 0);
        assert!(bone_meal(&mut level, BlockPos::new(0, 60, 0), w));
        assert!(r.prop_int(level.get(BlockPos::new(0, 60, 0)), "age").unwrap() >= 2);
        for x in -3..=3 {
            for z in -3..=3 {
                level.set_block(BlockPos::new(x + 10, 59, z), r.default_state("grass_block"), 0);
            }
        }
        assert!(bone_meal(&mut level, BlockPos::new(10, 59, 0), r.default_state("grass_block")));
        let n = (-3..=3)
            .flat_map(|x| (-3..=3).map(move |z| (x, z)))
            .filter(|(x, z)| !r.is_air(level.get(BlockPos::new(x + 10, 60, *z))))
            .count();
        assert!(n > 3, "herbes/fleurs attendues, {n}");
    }
}
