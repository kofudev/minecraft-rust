//! Pistons et pistons collants (`PistonBlock`, `PistonBlockStructureHelper`) 1.16.5.
//!
//! Écart documenté : pas de bloc `moving_piston` (36) ni d'animation de 2 ticks : le déplacement des blocs
//! est IMMÉDIAT au moment de l'évènement de bloc (traité à la fin du tick, comme `addBlockEvent`), puis les
//! voisins sont notifiés. Pas de poussée d'entités. Pas de ramification des blocs de slime/miel (ils sont
//! poussés comme des blocs normaux, sans coller les voisins).
use super::{p, pb, with, withb};
use crate::level::{Level, UPDATE_NEIGHBORS};
use voxel_core::registry::AIR;
use voxel_core::{registry, BlockGetter, BlockPos, BlockStateId, Direction};
use voxel_net::SoundCategory;

const MAX_PUSH: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Push {
    Normal,
    Destroy,
    Block,
    PushOnly,
}

fn facing(s: BlockStateId) -> Direction {
    Direction::from_name(p(s, "facing")).unwrap_or(Direction::North)
}

fn is_piston(s: BlockStateId) -> bool {
    matches!(super::rk(s), super::Rk::Piston | super::Rk::StickyPiston)
}

fn has_block_entity(s: BlockStateId) -> bool {
    if crate::level::default_block_entity(s).is_some() {
        return true;
    }
    let n = registry().block_of(s).name.as_str();
    matches!(
        n,
        "dispenser"
            | "dropper"
            | "hopper"
            | "ender_chest"
            | "enchanting_table"
            | "beacon"
            | "brewing_stand"
            | "jukebox"
            | "lectern"
            | "bell"
            | "campfire"
            | "soul_campfire"
            | "comparator"
            | "daylight_detector"
            | "spawner"
            | "conduit"
            | "beehive"
            | "bee_nest"
            | "end_gateway"
            | "command_block"
            | "chain_command_block"
            | "repeating_command_block"
            | "structure_block"
            | "jigsaw"
            | "barrel"
            | "player_head"
            | "player_wall_head"
    ) || n.ends_with("_banner")
        || n.ends_with("_shulker_box")
        || n == "shulker_box"
        || n.ends_with("_skull")
        || n.ends_with("_head")
}

/// `getPushReaction` (matériaux 1.16.5, approché par le nom de bloc).
pub fn push_reaction(s: BlockStateId) -> Push {
    use crate::block_info::Kind;
    let r = registry();
    let n = r.block_of(s).name.as_str();
    if n.ends_with("_glazed_terracotta") {
        return Push::PushOnly;
    }
    if matches!(n, "obsidian" | "crying_obsidian" | "respawn_anchor" | "piston_head" | "moving_piston" | "nether_portal" | "end_portal") {
        return Push::Block;
    }
    if r.block_of(s).hardness < 0.0 {
        return Push::Block;
    }
    if r.has_flag(s, voxel_core::registry::flags::FLUID) {
        return Push::Destroy;
    }
    let k = crate::block_info::info(s).kind;
    if matches!(
        k,
        Kind::Plant
            | Kind::TallPlant
            | Kind::Sapling
            | Kind::Crop
            | Kind::SugarCane
            | Kind::Cactus
            | Kind::DeadBush
            | Kind::Mushroom
            | Kind::LilyPad
            | Kind::NetherWart
            | Kind::Leaves
            | Kind::SnowLayer
            | Kind::Fire
            | Kind::Torch
            | Kind::WallTorch
            | Kind::Door { .. }
            | Kind::Bed
            | Kind::Button { .. }
            | Kind::Lever
            | Kind::PressurePlate
            | Kind::RedstoneWire
            | Kind::Ladder
            | Kind::Rail
    ) {
        return Push::Destroy;
    }
    if matches!(
        n,
        "repeater"
            | "tripwire"
            | "tripwire_hook"
            | "cake"
            | "melon"
            | "pumpkin"
            | "carved_pumpkin"
            | "jack_o_lantern"
            | "cobweb"
            | "dragon_egg"
            | "turtle_egg"
            | "vine"
            | "grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "kelp"
            | "kelp_plant"
            | "seagrass"
            | "tall_seagrass"
            | "chorus_plant"
            | "chorus_flower"
            | "flower_pot"
            | "bubble_column"
            | "weeping_vines"
            | "twisting_vines"
            | "weeping_vines_plant"
            | "twisting_vines_plant"
            | "nether_sprouts"
            | "crimson_roots"
            | "warped_roots"
            | "crimson_fungus"
            | "warped_fungus"
            | "sweet_berry_bush"
            | "cocoa"
            | "bamboo"
            | "bamboo_sapling"
    ) || n.starts_with("potted_")
    {
        return Push::Destroy;
    }
    Push::Normal
}

/// `PistonBlock.canPush`.
pub fn can_push(level: &Level, s: BlockStateId, pos: BlockPos, dir: Direction, destroy: bool, piston_dir: Direction) -> bool {
    if !pos.in_height() || !level.is_loaded(pos) {
        return false;
    }
    if registry().is_air(s) {
        return true;
    }
    if dir == Direction::Down && pos.y == 0 || dir == Direction::Up && pos.y == 255 {
        return false;
    }
    if is_piston(s) {
        if pb(s, "extended") {
            return false;
        }
    } else {
        match push_reaction(s) {
            Push::Block => return false,
            Push::Destroy => return destroy,
            Push::PushOnly => {
                if dir != piston_dir {
                    return false;
                }
            }
            Push::Normal => {}
        }
    }
    !has_block_entity(s)
}

/// `PistonBlockStructureHelper.canMove` : (blocs à déplacer, blocs à détruire).
pub fn structure(level: &Level, piston: BlockPos, facing: Direction, extending: bool) -> Option<(Vec<BlockPos>, Vec<BlockPos>)> {
    let move_dir = if extending { facing } else { facing.opposite() };
    let start = if extending { piston.relative(facing) } else { piston.relative_n(facing, 2) };
    let bs = level.get(start);
    let mut to_move: Vec<BlockPos> = Vec::new();
    let mut to_destroy: Vec<BlockPos> = Vec::new();
    if !can_push(level, bs, start, move_dir, false, facing) {
        if extending && push_reaction(bs) == Push::Destroy && !registry().is_air(bs) {
            to_destroy.push(start);
            return Some((to_move, to_destroy));
        }
        return None;
    }
    if registry().is_air(bs) {
        return Some((to_move, to_destroy));
    }
    to_move.push(start);
    let mut j = 1;
    loop {
        let bp = start.relative_n(move_dir, j);
        let s = level.get(bp);
        if registry().is_air(s) {
            break;
        }
        if !can_push(level, s, bp, move_dir, true, move_dir) || bp == piston {
            return None;
        }
        if push_reaction(s) == Push::Destroy {
            to_destroy.push(bp);
            break;
        }
        if to_move.len() >= MAX_PUSH {
            return None;
        }
        to_move.push(bp);
        j += 1;
    }
    Some((to_move, to_destroy))
}

/// `PistonBlock.shouldBeExtended` (y compris la quasi-connectivité).
pub fn should_be_extended(level: &Level, pos: BlockPos, facing: Direction) -> bool {
    for d in Direction::ALL {
        if d != facing && super::is_side_powered(level, pos.relative(d), d) {
            return true;
        }
    }
    if super::is_side_powered(level, pos, Direction::Down) {
        return true;
    }
    let up = pos.up();
    for d in Direction::ALL {
        if d != Direction::Down && super::is_side_powered(level, up.relative(d), d) {
            return true;
        }
    }
    false
}

/// `PistonBlock.checkForMove` : met en file un évènement de bloc.
pub fn check_for_move(level: &mut Level, pos: BlockPos, s: BlockStateId) {
    let f = facing(s);
    let should = should_be_extended(level, pos, f);
    let ext = pb(s, "extended");
    if should && !ext {
        if structure(level, pos, f, true).is_some() {
            level.redstone.block_events.push((pos, 0, f.index() as u8));
        }
    } else if !should && ext {
        level.redstone.block_events.push((pos, 1, f.index() as u8));
    }
}

/// Quand la tête est retirée, le piston de base étendu est détruit (`PistonHeadBlock.onReplaced`).
pub fn head_removed(level: &mut Level, pos: BlockPos, old: BlockStateId) {
    let base = pos.relative(facing(old).opposite());
    let bs = level.get(base);
    if is_piston(bs) && pb(bs, "extended") && facing(bs) == facing(old) {
        level.destroy_block(base, true, None);
    }
}

/// `PistonBlock.doMove`.
fn do_move(level: &mut Level, pos: BlockPos, f: Direction, extending: bool) -> bool {
    let head_pos = pos.relative(f);
    if !extending && matches!(super::rk(level.get(head_pos)), super::Rk::PistonHead) {
        level.set_block(head_pos, AIR, 0);
    }
    let Some((to_move, to_destroy)) = structure(level, pos, f, extending) else { return false };
    let dir = if extending { f } else { f.opposite() };
    // Blocs détruits (avec objets).
    for bp in to_destroy.iter().rev() {
        let s = level.get(*bp);
        if level.rules.do_tile_drops {
            let items = crate::loot::block_drops(s, &voxel_core::ItemStack::EMPTY, &mut level.rng);
            level.spawn_drops(*bp, items);
        }
        let after = crate::blocks::state_after_removal(level, *bp, s);
        level.set_block(*bp, after, 0);
    }
    let states: Vec<BlockStateId> = to_move.iter().map(|q| level.get(*q)).collect();
    for q in &to_move {
        level.set_block(*q, AIR, 0);
    }
    for (i, q) in to_move.iter().enumerate().rev() {
        level.set_block(q.relative(dir), states[i], 0);
    }
    if extending {
        let sticky = registry().block_of(level.get(pos)).name == "sticky_piston";
        let head = registry()
            .state_with("piston_head", &[("facing", f.name()), ("type", if sticky { "sticky" } else { "normal" }), ("short", "false")])
            .unwrap_or(AIR);
        level.set_block(head_pos, head, 0);
    }
    // Notifications (ordre déterministe : blocs détruits, déplacés en sens inverse, tête).
    let mut touched: Vec<BlockPos> = to_destroy.clone();
    for q in to_move.iter().rev() {
        touched.push(q.relative(dir));
    }
    for q in &to_move {
        touched.push(*q);
    }
    if extending {
        touched.push(head_pos);
    }
    let mut seen = rustc_hash::FxHashSet::default();
    for q in touched {
        if seen.insert(q) {
            let s = level.get(q);
            level.update_neighbors(q, s);
        }
    }
    true
}

/// `PistonBlock.eventReceived` (id 0 = extension, 1/2 = rétraction).
pub fn block_event(level: &mut Level, pos: BlockPos, id: u8, param: u8) {
    let s = level.get(pos);
    if !is_piston(s) {
        return;
    }
    let f = Direction::from_index((param & 7) as usize);
    let f = if f == facing(s) { f } else { facing(s) };
    let should = should_be_extended(level, pos, f);
    if should && (id == 1 || id == 2) {
        level.set_block(pos, withb(s, "extended", true), 0);
        return;
    }
    if !should && id == 0 {
        return;
    }
    let sticky = registry().block_of(s).name == "sticky_piston";
    let r = &mut level.rng;
    if id == 0 {
        if !do_move(level, pos, f, true) {
            return;
        }
        let s = level.get(pos);
        level.set_block(pos, withb(s, "extended", true), UPDATE_NEIGHBORS);
        let pitch = r_pitch(level, 0.25, 0.6);
        level.play_sound(pos.center(), "block.piston.extend", SoundCategory::Blocks, 0.5, pitch, None);
    } else {
        let _ = r;
        // Retrait : la base se rétracte d'abord (la tête ne la détruit pas), puis la tête disparaît.
        level.set_block(pos, withb(s, "extended", false), UPDATE_NEIGHBORS);
        let head = pos.relative(f);
        if matches!(super::rk(level.get(head)), super::Rk::PistonHead) {
            level.set_block(head, AIR, 0);
        }
        if sticky {
            let bp = pos.relative_n(f, 2);
            let bs = level.get(bp);
            let ok = !registry().is_air(bs)
                && can_push(level, bs, bp, f.opposite(), false, f)
                && (push_reaction(bs) == Push::Normal || is_piston(bs));
            if ok && id == 1 {
                do_move(level, pos, f, false);
            } else {
                level.update_neighbors(head, AIR);
            }
        } else {
            level.update_neighbors(head, AIR);
        }
        let pitch = r_pitch(level, 0.15, 0.6);
        level.play_sound(pos.center(), "block.piston.contract", SoundCategory::Blocks, 0.5, pitch, None);
    }
    let _ = (with, registry);
}

fn r_pitch(level: &mut Level, scale: f32, base: f32) -> f32 {
    level.rng.next_f32() * scale + base
}
