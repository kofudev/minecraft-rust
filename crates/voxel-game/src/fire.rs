//! Feu (`AbstractFireBlock`, `FireBlock`, `SoulFireBlock` 1.16.5) : placement orienté, survie, combustion,
//! propagation, extinction par la pluie, feu permanent (netherrack, magma, bedrock de l'End) et feu des âmes.
use crate::block_info::{info, Kind};
use crate::blocks::{can_survive, face_full};
use crate::level::{Level, UPDATE_NEIGHBORS};
use voxel_core::registry::AIR;
use voxel_core::{registry, BlockGetter, BlockPos, BlockStateId, Direction};

fn name(state: BlockStateId) -> &'static str {
    registry().block_of(state).name.as_str()
}

fn with(s: BlockStateId, p: &str, v: &str) -> BlockStateId {
    registry().set_prop(s, p, v)
}

fn with_bool(s: BlockStateId, p: &str, v: bool) -> BlockStateId {
    with(s, p, if v { "true" } else { "false" })
}

/// L'état est-il immergé (`waterlogged=true`) ? Un bloc immergé ne brûle pas.
fn waterlogged(s: BlockStateId) -> bool {
    registry().prop(s, "waterlogged") == Some("true")
}

/// `FireBlock.getFireSpreadSpeed` (encouragement de `setFireInfo`).
pub fn fire_encouragement(s: BlockStateId) -> i32 {
    if waterlogged(s) {
        0
    } else {
        info(s).fire.0 as i32
    }
}

/// `FireBlock.getFlammability`.
pub fn fire_flammability(s: BlockStateId) -> i32 {
    if waterlogged(s) {
        0
    } else {
        info(s).fire.1 as i32
    }
}

/// `FireBlock.canBurn`.
pub fn can_burn(s: BlockStateId) -> bool {
    fire_encouragement(s) > 0
}

/// Tag `soul_fire_base_blocks`.
pub(crate) fn is_soul_fire_base(s: BlockStateId) -> bool {
    matches!(name(s), "soul_sand" | "soul_soil")
}

/// `FireBlock.getStateForPlacement` : sans support plein ni bloc inflammable dessous, le feu s'accroche
/// aux faces inflammables voisines (propriétés north/east/south/west/up).
pub(crate) fn fire_shape<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos) -> BlockStateId {
    let fire = registry().default_state("fire");
    let below = w.get(pos.down());
    if can_burn(below) || face_full(below, Direction::Up) {
        return fire;
    }
    let mut s = fire;
    for d in [Direction::North, Direction::East, Direction::South, Direction::West, Direction::Up] {
        s = with_bool(s, d.name(), can_burn(w.get(pos.relative(d))));
    }
    s
}

/// `AbstractFireBlock.getFireForPlacement` : feu des âmes sur sable/terre des âmes, sinon feu orienté.
pub fn fire_state_for<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos) -> BlockStateId {
    if is_soul_fire_base(w.get(pos.down())) {
        return registry().default_state("soul_fire");
    }
    fire_shape(w, pos)
}

/// `AbstractFireBlock.canLightBlock` (briquet, boule de feu) hors portail : air et feu valide.
pub fn can_light_fire(level: &Level, pos: BlockPos) -> bool {
    registry().is_air(level.get(pos)) && can_survive(level, fire_state_for(level, pos), pos)
}

/// `AbstractFireBlock.onBlockAdded` + `FireBlock.onBlockAdded` : feu mal placé retiré, tick programmé
/// 30 + rand(10). Appelé par `Level::set_block` quand le bloc change.
pub fn on_block_set(level: &mut Level, pos: BlockPos, old: BlockStateId, new: BlockStateId) {
    let r = registry();
    if info(new).kind != Kind::Fire || r.block_id_of(old) == r.block_id_of(new) || level.get(pos) != new {
        return;
    }
    if !can_survive(level, new, pos) {
        level.set_block(pos, AIR, UPDATE_NEIGHBORS);
        return;
    }
    if name(new) == "fire" {
        let d = 30 + level.rng.next_int(10) as u32;
        level.schedule_tick(pos, d);
    }
}

/// `FireBlock.canDie` : pluie sur le feu ou sur l'un des 4 voisins horizontaux.
fn fire_can_die(level: &Level, pos: BlockPos) -> bool {
    use crate::mob::raining_at;
    raining_at(level, pos)
        || raining_at(level, pos.west())
        || raining_at(level, pos.east())
        || raining_at(level, pos.north())
        || raining_at(level, pos.south())
}

/// `World.isBlockinHighHumidity` : précipitations du biome > 0.85 (jungle...).
fn high_humidity(level: &Level, pos: BlockPos) -> bool {
    let Some(c) = level.chunks.get(&pos.chunk()) else { return false };
    let (lx, _, lz) = pos.local();
    let b = c.biome(lx, pos.y.clamp(0, 255), lz);
    registry().biome(b).map(|d| d.rainfall > 0.85).unwrap_or(false)
}

/// `FireBlock.getFireWithAge`.
fn fire_with_age(level: &Level, pos: BlockPos, age: i32) -> BlockStateId {
    let s = fire_state_for(level, pos);
    if name(s) == "fire" {
        with(s, "age", &age.to_string())
    } else {
        s
    }
}

/// `FireBlock.catchOnFire` : le bloc voisin brûle (remplacé par du feu ou détruit) ; la TNT s'amorce.
fn catch_on_fire(level: &mut Level, pos: BlockPos, chance: i32, age: i32) {
    let s = level.get(pos);
    let flam = fire_flammability(s);
    if level.rng.next_int(chance) >= flam {
        return;
    }
    let tnt = name(s) == "tnt";
    let ignite = level.rng.next_int(age + 10) < 5 && !crate::mob::raining_at(level, pos);
    if tnt {
        crate::explosion::prime_tnt(level, pos, crate::explosion::TNT_FUSE, true);
    }
    if ignite {
        let j = (age + level.rng.next_int(5) / 4).min(15);
        let fire = fire_with_age(level, pos, j);
        level.set_block(pos, fire, UPDATE_NEIGHBORS);
    } else if !tnt {
        level.set_block(pos, AIR, UPDATE_NEIGHBORS);
    }
}

/// `FireBlock.getNeighborEncouragement` : max des encouragements autour d'une case d'air.
fn neighbor_encouragement(level: &Level, pos: BlockPos) -> i32 {
    if !registry().is_air(level.get(pos)) {
        return 0;
    }
    Direction::ALL.iter().map(|d| fire_encouragement(level.get(pos.relative(*d)))).max().unwrap_or(0)
}

/// `FireBlock.tick` 1.16.5 : vieillissement, extinction (pluie, sans combustible), combustion des 6 voisins
/// (`catchOnFire`, 300/250 ou -50 en climat humide) et propagation dans la zone 3x6x3 (`getNeighborEncouragement`).
pub(crate) fn fire_tick(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    let r = registry();
    let d = 30 + level.rng.next_int(10) as u32;
    level.schedule_tick(pos, d);
    if !level.rules.do_fire_tick {
        return;
    }
    if !can_survive(level, state, pos) {
        level.set_block(pos, AIR, UPDATE_NEIGHBORS);
        return;
    }
    let below = level.get(pos.down());
    // Tags `infiniburn_overworld` / `_nether` (netherrack, magma) et `infiniburn_end` (+ bedrock).
    let infiniburn =
        matches!(name(below), "netherrack" | "magma_block") || (name(below) == "bedrock" && level.dimension == voxel_core::Dimension::End);
    let age = r.prop_int(state, "age").unwrap_or(0);
    if !infiniburn && level.raining && fire_can_die(level, pos) && level.rng.next_f32() < 0.2 + age as f32 * 0.03 {
        level.set_block(pos, AIR, UPDATE_NEIGHBORS);
        return;
    }
    let new_age = (age + level.rng.next_int(3) / 2).min(15);
    if new_age != age {
        level.set_block(pos, with(state, "age", &new_age.to_string()), 0);
    }
    if !infiniburn {
        if !Direction::ALL.iter().any(|d| can_burn(level.get(pos.relative(*d)))) {
            if !face_full(below, Direction::Up) || age > 3 {
                level.set_block(pos, AIR, UPDATE_NEIGHBORS);
            }
            return;
        }
        if age == 15 && level.rng.next_int(4) == 0 && !can_burn(below) {
            level.set_block(pos, AIR, UPDATE_NEIGHBORS);
            return;
        }
    }
    // L'âge utilisé pour la propagation est celui d'avant le vieillissement (variable `i` vanilla).
    let humid = high_humidity(level, pos);
    let k = if humid { -50 } else { 0 };
    catch_on_fire(level, pos.east(), 300 + k, age);
    catch_on_fire(level, pos.west(), 300 + k, age);
    catch_on_fire(level, pos.down(), 250 + k, age);
    catch_on_fire(level, pos.up(), 250 + k, age);
    catch_on_fire(level, pos.north(), 300 + k, age);
    catch_on_fire(level, pos.south(), 300 + k, age);
    let diff = level.difficulty as i32;
    for dx in -1..=1 {
        for dz in -1..=1 {
            for dy in -1..=4 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let k1 = if dy > 1 { 100 + (dy - 1) * 100 } else { 100 };
                let p = pos.offset(dx, dy, dz);
                let enc = neighbor_encouragement(level, p);
                if enc <= 0 {
                    continue;
                }
                let mut i2 = (enc + 40 + diff * 7) / (age + 30);
                if humid {
                    i2 /= 2;
                }
                if i2 > 0 && level.rng.next_int(k1) <= i2 && (!level.raining || !fire_can_die(level, p)) {
                    let j2 = (age + level.rng.next_int(5) / 4).min(15);
                    let fire = fire_with_age(level, p, j2);
                    level.set_block(p, fire, UPDATE_NEIGHBORS);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustc_hash::FxHashSet;
    use voxel_core::{Chunk, ChunkPos};

    /// Monde de pierre jusqu'à Y=63, chunks -1..=1.
    fn level() -> Level {
        let mut l = Level::new(voxel_core::Dimension::Overworld, 7);
        for cx in -1..=1 {
            for cz in -1..=1 {
                let mut c = Chunk::new(ChunkPos::new(cx, cz));
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..64 {
                            c.set(x, y, z, 1);
                        }
                    }
                }
                c.status = voxel_core::chunk::ChunkStatus::Full;
                l.chunks.insert(c.pos, Box::new(c));
            }
        }
        l
    }

    fn st(n: &str) -> BlockStateId {
        registry().default_state(n)
    }

    fn run(l: &mut Level, ticks: u32) {
        let ticking: FxHashSet<ChunkPos> = l.chunks.keys().copied().collect();
        for _ in 0..ticks {
            l.tick(&ticking);
        }
    }

    fn count(l: &Level, n: &str, min: BlockPos, max: BlockPos) -> usize {
        let mut c = 0;
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    if name(l.get(BlockPos::new(x, y, z))) == n {
                        c += 1;
                    }
                }
            }
        }
        c
    }

    #[test]
    fn fire_info_matches_set_fire_info() {
        let fi = |n: &str| (fire_encouragement(st(n)), fire_flammability(st(n)));
        assert_eq!(fi("oak_planks"), (5, 20));
        assert_eq!(fi("dark_oak_stairs"), (5, 20));
        assert_eq!(fi("oak_log"), (5, 5));
        assert_eq!(fi("stripped_spruce_wood"), (5, 5));
        assert_eq!(fi("oak_leaves"), (30, 60));
        assert_eq!(fi("white_wool"), (30, 60));
        assert_eq!(fi("tnt"), (15, 100));
        assert_eq!(fi("bookshelf"), (30, 20));
        assert_eq!(fi("bamboo"), (60, 60));
        assert_eq!(fi("bee_nest"), (30, 20));
        assert_eq!(fi("beehive"), (5, 20));
        assert_eq!(fi("hay_block"), (60, 20));
        assert_eq!(fi("grass"), (60, 100));
        assert_eq!(fi("crimson_planks"), (0, 0));
        assert_eq!(fi("stone"), (0, 0));
        // Dalle en bois immergée : ininflammable.
        let wet = registry().set_prop(st("oak_slab"), "waterlogged", "true");
        assert_eq!((fire_encouragement(wet), fire_flammability(wet)), (0, 0));
    }

    #[test]
    fn placement_state_soul_fire_and_faces() {
        let mut l = level();
        let p = BlockPos::new(0, 70, 0);
        // Sur la pierre : feu au sol, sans faces.
        assert_eq!(fire_state_for(&l, BlockPos::new(0, 64, 0)), st("fire"));
        // En l'air contre des planches au nord : feu accroché à la face nord.
        l.set_block(p.north(), st("oak_planks"), UPDATE_NEIGHBORS);
        let s = fire_state_for(&l, p);
        assert_eq!(registry().prop(s, "north"), Some("true"));
        assert_eq!(registry().prop(s, "south"), Some("false"));
        assert!(can_survive(&l, s, p));
        // Sable des âmes : feu des âmes.
        l.set_block(BlockPos::new(2, 63, 0), st("soul_sand"), UPDATE_NEIGHBORS);
        assert_eq!(fire_state_for(&l, BlockPos::new(2, 64, 0)), st("soul_fire"));
        // Sans support ni voisin inflammable : invalide (retiré dès la pose).
        l.set_block(BlockPos::new(5, 70, 5), st("fire"), UPDATE_NEIGHBORS);
        assert!(registry().is_air(l.get(BlockPos::new(5, 70, 5))));
    }

    #[test]
    fn fire_on_a_wall_goes_out_when_its_fuel_disappears() {
        let mut l = level();
        let p = BlockPos::new(0, 70, 0);
        l.set_block(p.north(), st("oak_planks"), UPDATE_NEIGHBORS);
        l.set_block(p, fire_state_for(&l, p), UPDATE_NEIGHBORS);
        assert_eq!(name(l.get(p)), "fire");
        l.set_block(p.north(), AIR, UPDATE_NEIGHBORS);
        assert!(registry().is_air(l.get(p)), "updatePostPlacement : plus de support");
        // Feu des âmes : retiré quand le sable des âmes disparaît.
        let q = BlockPos::new(3, 64, 3);
        l.set_block(q.down(), st("soul_soil"), UPDATE_NEIGHBORS);
        l.set_block(q, st("soul_fire"), UPDATE_NEIGHBORS);
        assert_eq!(name(l.get(q)), "soul_fire");
        l.set_block(q.down(), st("stone"), UPDATE_NEIGHBORS);
        assert!(registry().is_air(l.get(q)));
    }

    #[test]
    fn fire_without_fuel_dies_but_netherrack_and_soul_fire_burn_forever() {
        let mut l = level();
        let a = BlockPos::new(0, 64, 0);
        let b = BlockPos::new(8, 64, 8);
        let c = BlockPos::new(-8, 64, -8);
        l.set_block(b.down(), st("netherrack"), UPDATE_NEIGHBORS);
        l.set_block(c.down(), st("soul_sand"), UPDATE_NEIGHBORS);
        l.set_block(a, st("fire"), UPDATE_NEIGHBORS);
        l.set_block(b, st("fire"), UPDATE_NEIGHBORS);
        l.set_block(c, st("soul_fire"), UPDATE_NEIGHBORS);
        assert!(l.pending_ticks() >= 2, "onBlockAdded programme le tick du feu");
        run(&mut l, 3000);
        assert!(registry().is_air(l.get(a)), "pierre : le feu s'éteint après l'âge 3");
        assert_eq!(name(l.get(b)), "fire", "netherrack : feu permanent");
        assert_eq!(registry().prop_int(l.get(b), "age"), Some(15), "l'âge plafonne à 15");
        assert_eq!(name(l.get(c)), "soul_fire", "le feu des âmes ne s'éteint pas");
    }

    #[test]
    fn fire_spreads_through_planks_and_destroys_them() {
        let mut l = level();
        let (min, max) = (BlockPos::new(-3, 64, -3), BlockPos::new(3, 66, 3));
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    l.set_block(BlockPos::new(x, y, z), st("oak_planks"), 0);
                }
            }
        }
        let top = BlockPos::new(0, 67, 0);
        l.set_block(top, fire_state_for(&l, top), UPDATE_NEIGHBORS);
        let before = count(&l, "oak_planks", min, max);
        run(&mut l, 2400);
        let after = count(&l, "oak_planks", min, max);
        assert!(after < before / 2, "planches brûlées : {before} -> {after}");
    }

    #[test]
    fn do_fire_tick_false_freezes_fire() {
        let mut l = level();
        l.rules.do_fire_tick = false;
        let p = BlockPos::new(0, 64, 0);
        l.set_block(p.east(), st("oak_planks"), UPDATE_NEIGHBORS);
        l.set_block(p, st("fire"), UPDATE_NEIGHBORS);
        run(&mut l, 1500);
        assert_eq!(name(l.get(p)), "fire");
        assert_eq!(registry().prop_int(l.get(p), "age"), Some(0));
        assert_eq!(name(l.get(p.east())), "oak_planks");
    }

    #[test]
    fn fire_primes_adjacent_tnt() {
        let mut l = level();
        let p = BlockPos::new(0, 64, 0);
        l.set_block(p.down(), st("netherrack"), UPDATE_NEIGHBORS);
        l.set_block(p.east(), st("tnt"), UPDATE_NEIGHBORS);
        l.set_block(p, st("fire"), UPDATE_NEIGHBORS);
        let mut primed = false;
        let ticking: FxHashSet<ChunkPos> = l.chunks.keys().copied().collect();
        for _ in 0..2000 {
            l.tick(&ticking);
            if l.entities.map.values().any(|e| matches!(e.data, crate::entity::EntityData::Tnt { .. })) {
                primed = true;
                break;
            }
        }
        assert!(primed, "catchOnFire amorce la TNT");
        assert_ne!(name(l.get(p.east())), "tnt");
    }

    #[test]
    fn rain_puts_out_exposed_fire() {
        let mut l = level();
        l.raining = true;
        let p = BlockPos::new(0, 64, 0);
        assert!(crate::mob::raining_at(&l, p), "pluie au-dessus du sol");
        l.set_block(p.east(), st("oak_log"), UPDATE_NEIGHBORS);
        l.set_block(p, st("fire"), UPDATE_NEIGHBORS);
        run(&mut l, 1200);
        assert!(registry().is_air(l.get(p)), "canDie : la pluie éteint le feu");
        // Netherrack : jamais éteint par la pluie.
        let q = BlockPos::new(6, 64, 6);
        l.set_block(q.down(), st("netherrack"), UPDATE_NEIGHBORS);
        l.set_block(q, st("fire"), UPDATE_NEIGHBORS);
        run(&mut l, 1200);
        assert_eq!(name(l.get(q)), "fire");
    }
}
