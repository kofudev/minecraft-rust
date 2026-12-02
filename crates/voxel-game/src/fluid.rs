//! Fluides (`FlowingFluid` / `WaterFluid` / `LavaFluid` / `FlowingFluidBlock` 1.16.5).
//!
//! Les fluides sont des blocs `water` / `lava` (propriété `level` 0..15 : 0 = source, 1..7 = coulant,
//! 8 ou plus = chute) ou l'eau d'un bloc `waterlogged`. Un « tick de fluide » vanilla est ici un tick de bloc
//! programmé (`Level::schedule_tick`) : la file est dédupliquée par (position, bloc) et bornée par
//! `Level::tick` (65536 ticks par tick serveur) et par `MAX_SCHEDULED` à l'insertion.
//!
//! Points d'entrée (appelés depuis `blocks.rs` / `level.rs`) : [`on_block_set`], [`neighbor_changed`],
//! [`scheduled_tick`], [`random_tick`].
use crate::block_info::{info, Kind};
use crate::blocks::face_full;
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::physics::{fluid_at, Fluid, FluidKind};
use std::sync::OnceLock;
use voxel_core::registry::{flags, AIR};
use voxel_core::{registry, BlockGetter, BlockPos, BlockStateId, Dimension, Direction, ItemStack};
use voxel_net::{ParticleKind, SoundCategory, S2C};

/// Ordre `Direction.Plane.HORIZONTAL` vanilla.
const HORIZ: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

struct Ids {
    water: [BlockStateId; 16],
    lava: [BlockStateId; 16],
}

fn ids() -> &'static Ids {
    static IDS: OnceLock<Ids> = OnceLock::new();
    IDS.get_or_init(|| {
        let r = registry();
        let mk = |n: &str| {
            let mut a = [AIR; 16];
            for (l, slot) in a.iter_mut().enumerate() {
                *slot = r.state_with(n, &[("level", &l.to_string())]).unwrap_or_else(|| r.default_state(n));
            }
            a
        };
        Ids { water: mk("water"), lava: mk("lava") }
    })
}

/// Bloc d'un fluide (`FluidState.getBlockState`) : source -> level 0, coulant -> 8 - quantité, chute -> 8.
pub fn fluid_block_state(f: &Fluid) -> BlockStateId {
    let level = if f.source {
        0
    } else if f.falling {
        8
    } else {
        8 - f.amount.min(8) as usize
    };
    match f.kind {
        FluidKind::Water => ids().water[level],
        FluidKind::Lava => ids().lava[level],
    }
}

fn source_of(kind: FluidKind) -> Fluid {
    Fluid { kind, amount: 8, falling: false, source: true }
}
fn flowing_of(kind: FluidKind, amount: u8, falling: bool) -> Fluid {
    Fluid { kind, amount, falling, source: false }
}

fn ultrawarm(level: &Level) -> bool {
    level.dimension == Dimension::Nether
}
/// `getTickDelay` : eau 5, lave 30 (Overworld) / 10 (Nether).
pub fn tick_rate(level: &Level, kind: FluidKind) -> u32 {
    match kind {
        FluidKind::Water => 5,
        FluidKind::Lava => {
            if ultrawarm(level) {
                10
            } else {
                30
            }
        }
    }
}
/// `getLevelDecreasePerBlock` : eau 1, lave 2 (1 dans le Nether) => portée 7 / 3 / 7.
fn level_decrease(level: &Level, kind: FluidKind) -> i32 {
    match kind {
        FluidKind::Water => 1,
        FluidKind::Lava => {
            if ultrawarm(level) {
                1
            } else {
                2
            }
        }
    }
}
/// `getSlopeFindDistance` : eau 4, lave 2 (4 dans le Nether).
fn slope_find_distance(level: &Level, kind: FluidKind) -> i32 {
    match kind {
        FluidKind::Water => 4,
        FluidKind::Lava => {
            if ultrawarm(level) {
                4
            } else {
                2
            }
        }
    }
}

fn is_solid(s: BlockStateId) -> bool {
    !registry().collision_shape(s).is_empty()
}

fn has_waterlogged(s: BlockStateId) -> bool {
    registry().prop(s, "waterlogged").is_some()
}

/// `canPassThroughWall` : les deux faces en contact ne doivent pas fermer le carré.
fn can_pass_wall(dir: Direction, from: BlockStateId, to: BlockStateId) -> bool {
    !(face_full(from, dir) || face_full(to, dir.opposite()))
}

/// `canFillWithFluid` (`FlowingFluid`) : blocs immergeables, `ILiquidContainer`, sinon non-bloquants.
pub fn can_fill(s: BlockStateId, kind: FluidKind) -> bool {
    let r = registry();
    if has_waterlogged(s) {
        return kind == FluidKind::Water && r.prop(s, "waterlogged") == Some("false");
    }
    if matches!(info(s).kind, Kind::Door { .. } | Kind::Sign | Kind::WallSign | Kind::Ladder | Kind::SugarCane) {
        return false;
    }
    let n = r.block_of(s).name.as_str();
    if matches!(
        n,
        "bubble_column"
            | "nether_portal"
            | "end_portal"
            | "end_gateway"
            | "structure_void"
            | "kelp"
            | "kelp_plant"
            | "seagrass"
            | "tall_seagrass"
    ) {
        return false;
    }
    !is_solid(s)
}

/// `Fluid.canBeReplacedWith(fluidState, world, pos, fluidIn, direction)` du fluide cible.
fn can_be_replaced_with(target: Option<Fluid>, incoming: FluidKind, dir: Direction) -> bool {
    match target {
        None => true,
        Some(t) => match t.kind {
            // WaterFluid : seulement vers le bas et par un fluide qui n'est pas de l'eau (lave -> pierre).
            FluidKind::Water => dir == Direction::Down && incoming != FluidKind::Water,
            // LavaFluid : hauteur >= 4/9 et eau entrante.
            FluidKind::Lava => t.amount >= 4 && incoming == FluidKind::Water,
        },
    }
}

fn matching_and_still(f: Option<Fluid>, kind: FluidKind) -> bool {
    matches!(f, Some(f) if f.kind == kind && f.source)
}

/// `isWaterHole` : le bloc sous `pos` accepte le fluide.
fn is_hole(level: &Level, state: BlockStateId, pos: BlockPos, kind: FluidKind) -> bool {
    let below = pos.down();
    let bs = level.get(below);
    if !can_pass_wall(Direction::Down, state, bs) {
        return false;
    }
    match fluid_at(level, below) {
        Some(f) if f.kind == kind => true,
        _ => can_fill(bs, kind),
    }
}

/// `calculateCorrectFluidState` : état que doit avoir la cellule `pos` pour le fluide `kind` (None = vide).
pub fn calculate_correct(level: &Level, pos: BlockPos, kind: FluidKind) -> Option<Fluid> {
    let state = level.get(pos);
    let (mut best, mut sources) = (0i32, 0);
    for d in HORIZ {
        let np = pos.relative(d);
        let ns = level.get(np);
        if let Some(f) = fluid_at(level, np) {
            if f.kind == kind && can_pass_wall(d, state, ns) {
                if f.source {
                    sources += 1;
                }
                best = best.max(f.amount as i32);
            }
        }
    }
    // Sources infinies (eau seulement) : 2 sources adjacentes sur sol solide ou source d'eau en dessous.
    if kind == FluidKind::Water && sources >= 2 {
        let below = level.get(pos.down());
        if is_solid(below) || matches!(fluid_at(level, pos.down()), Some(f) if f.kind == kind && f.source) {
            return Some(source_of(kind));
        }
    }
    let up = pos.up();
    let us = level.get(up);
    if matches!(fluid_at(level, up), Some(f) if f.kind == kind) && can_pass_wall(Direction::Up, state, us) {
        return Some(flowing_of(kind, 8, true));
    }
    let k = best - level_decrease(level, kind);
    if k <= 0 {
        None
    } else {
        Some(flowing_of(kind, k as u8, false))
    }
}

fn can_flow(level: &Level, pos: BlockPos, state: BlockStateId, dir: Direction, np: BlockPos, ns: BlockStateId, kind: FluidKind) -> bool {
    level.is_loaded(np) && can_be_replaced_with(fluid_at(level, np), kind, dir) && can_pass_wall(dir, state, ns) && can_fill(ns, kind) && {
        let _ = pos;
        true
    }
}

/// `getSlopeDistance` : distance (<= profondeur max) au prochain trou, 1000 si aucun.
fn slope_distance(level: &Level, pos: BlockPos, depth: i32, from: Direction, state: BlockStateId, kind: FluidKind) -> i32 {
    let mut best = 1000;
    for d in HORIZ {
        if d == from {
            continue;
        }
        let np = pos.relative(d);
        if !level.is_loaded(np) {
            continue;
        }
        let ns = level.get(np);
        if !matching_and_still(fluid_at(level, np), kind) && can_pass_wall(d, state, ns) && can_fill(ns, kind) {
            if is_hole(level, ns, np, kind) {
                return depth;
            }
            if depth < slope_find_distance(level, kind) {
                let j = slope_distance(level, np, depth + 1, d.opposite(), ns, kind);
                if j < best {
                    best = j;
                }
            }
        }
    }
    best
}

/// `getPossibleFlowDirections` : directions horizontales à plus faible distance de pente.
fn possible_flow_directions(level: &Level, pos: BlockPos, state: BlockStateId, kind: FluidKind) -> Vec<(Direction, Fluid)> {
    let mut best = 1000;
    let mut out: Vec<(Direction, Fluid)> = Vec::with_capacity(4);
    for d in HORIZ {
        let np = pos.relative(d);
        if !level.is_loaded(np) {
            continue;
        }
        let ns = level.get(np);
        if matching_and_still(fluid_at(level, np), kind) || !can_pass_wall(d, state, ns) || !can_fill(ns, kind) {
            continue;
        }
        let Some(nf) = calculate_correct(level, np, kind) else { continue };
        let j = if is_hole(level, ns, np, kind) { 0 } else { slope_distance(level, np, 1, d.opposite(), ns, kind) };
        if j < best {
            out.clear();
        }
        if j <= best {
            out.push((d, nf));
            best = j;
        }
    }
    out
}

fn source_neighbors(level: &Level, pos: BlockPos, kind: FluidKind) -> i32 {
    HORIZ.iter().filter(|d| matches!(fluid_at(level, pos.relative(**d)), Some(f) if f.kind == kind && f.source)).count() as i32
}

/// Effets de mélange lave/eau (`triggerMixEffects` : `block.lava.extinguish` + 8 fumées).
pub fn mix_effects(level: &mut Level, pos: BlockPos) {
    let pitch = 2.6 + (level.rng.next_f32() - level.rng.next_f32()) * 0.8;
    level.play_sound(pos.center(), "block.lava.extinguish", SoundCategory::Blocks, 0.5, pitch, None);
    level.broadcast(
        pos.chunk(),
        None,
        S2C::Particles {
            kind: ParticleKind::LargeSmoke,
            pos: pos.center() + glam::DVec3::new(0.0, 0.25, 0.0),
            spread: glam::Vec3::new(0.4, 0.2, 0.4),
            speed: 0.0,
            count: 8,
        },
    );
}

/// `FlowingFluid.flowInto` (+ surcharge de `LavaFluid`).
fn flow_into(level: &mut Level, pos: BlockPos, state: BlockStateId, dir: Direction, f: Fluid) {
    let r = registry();
    if has_waterlogged(state) {
        // ILiquidContainer.receiveFluid : l'eau immerge le bloc.
        if f.kind == FluidKind::Water && r.prop(state, "waterlogged") == Some("false") {
            level.set_block(pos, r.set_prop(state, "waterlogged", "true"), UPDATE_NEIGHBORS);
            let d = tick_rate(level, FluidKind::Water);
            level.schedule_tick(pos, d);
        }
        return;
    }
    if f.kind == FluidKind::Lava && dir == Direction::Down {
        if let Some(t) = fluid_at(level, pos) {
            if t.kind == FluidKind::Water {
                // La lave qui tombe dans l'eau : pierre.
                if r.has_flag(state, flags::FLUID) && r.block_of(state).name == "water" {
                    level.set_block(pos, r.default_state("stone"), UPDATE_NEIGHBORS);
                }
                mix_effects(level, pos);
                return;
            }
        }
    }
    if !r.is_air(state) {
        // beforeReplacingBlock : l'eau lâche les objets, la lave fait des effets.
        if f.kind == FluidKind::Water {
            if level.rules.do_tile_drops {
                let items = crate::loot::block_drops(state, &ItemStack::EMPTY, &mut level.rng);
                level.spawn_drops(pos, items);
            }
        } else {
            mix_effects(level, pos);
        }
    }
    level.set_block(pos, fluid_block_state(&f), UPDATE_NEIGHBORS);
}

fn flow_sides(level: &mut Level, pos: BlockPos, state: BlockStateId, f: Fluid) {
    let mut i = f.amount as i32 - level_decrease(level, f.kind);
    if f.falling {
        i = 7;
    }
    if i <= 0 {
        return;
    }
    for (d, nf) in possible_flow_directions(level, pos, state, f.kind) {
        let np = pos.relative(d);
        let ns = level.get(np);
        if can_flow(level, pos, state, d, np, ns, f.kind) {
            flow_into(level, np, ns, d, nf);
        }
    }
}

/// `FlowingFluid.flowAround` : écoulement vers le bas prioritaire puis latéral.
fn flow_around(level: &mut Level, pos: BlockPos, f: Fluid) {
    let state = level.get(pos);
    let below = pos.down();
    if !below.in_height() {
        return;
    }
    let bs = level.get(below);
    let correct = calculate_correct(level, below, f.kind);
    let down_fluid = fluid_at(level, below);
    if let Some(correct) = correct.filter(|_| level.is_loaded(below) && can_flow_down(level, state, below, bs, down_fluid, f.kind)) {
        flow_into(level, below, bs, Direction::Down, correct);
        if source_neighbors(level, pos, f.kind) >= 3 {
            flow_sides(level, pos, state, f);
        }
    } else if f.source || !is_hole(level, state, pos, f.kind) {
        flow_sides(level, pos, state, f);
    }
}

fn can_flow_down(level: &Level, state: BlockStateId, below: BlockPos, bs: BlockStateId, bf: Option<Fluid>, kind: FluidKind) -> bool {
    let _ = level;
    let _ = below;
    can_be_replaced_with(bf, kind, Direction::Down) && can_pass_wall(Direction::Down, state, bs) && can_fill(bs, kind)
}

/// `FlowingFluid.tick`.
fn fluid_tick(level: &mut Level, pos: BlockPos) {
    let Some(mut f) = fluid_at(level, pos) else { return };
    if !f.source {
        match calculate_correct(level, pos, f.kind) {
            None => {
                level.set_block(pos, AIR, UPDATE_NEIGHBORS);
                return;
            }
            Some(c) if c != f => {
                f = c;
                let st = fluid_block_state(&c);
                level.set_block(pos, st, 0);
                let d = tick_rate(level, c.kind);
                level.schedule_tick(pos, d);
                crate::redstone::notify_neighbors(level, pos);
            }
            Some(_) => {}
        }
    }
    flow_around(level, pos, f);
}

// ------------------------------------------------------------------ réactions lave / eau

/// `FlowingFluidBlock.reactWithNeighbors` pour un bloc de lave. Renvoie vrai si la lave s'est transformée.
fn lava_react(level: &mut Level, pos: BlockPos, state: BlockStateId) -> bool {
    let r = registry();
    if !(r.has_flag(state, flags::LAVA) && r.block_of(state).name == "lava") {
        return false;
    }
    let soul_below = r.block_of(level.get(pos.down())).name == "soul_soil";
    // POSSIBLE_FLOW_DIRECTIONS opposées : haut, nord, sud, ouest, est (pas le bas).
    for d in [Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East] {
        let np = pos.relative(d);
        if matches!(fluid_at(level, np), Some(f) if f.kind == FluidKind::Water) {
            let is_source = matches!(fluid_at(level, pos), Some(f) if f.source);
            let b = if is_source { "obsidian" } else { "cobblestone" };
            level.set_block(pos, r.default_state(b), UPDATE_NEIGHBORS);
            mix_effects(level, pos);
            return true;
        }
        if soul_below && r.block_of(level.get(np)).name == "blue_ice" {
            level.set_block(pos, r.default_state("basalt"), UPDATE_NEIGHBORS);
            mix_effects(level, pos);
            return true;
        }
    }
    false
}

// ------------------------------------------------------------------ éponge

/// `SpongeBlock.removeWaterBreadthFirstSearch` : absorbe l'eau (rayon 6, >64 blocs => arrêt).
fn absorb_water(level: &mut Level, origin: BlockPos) -> bool {
    use std::collections::VecDeque;
    let r = registry();
    let mut q: VecDeque<(BlockPos, u32)> = VecDeque::new();
    q.push_back((origin, 0));
    let mut n = 0;
    while let Some((p, dist)) = q.pop_front() {
        for d in Direction::ALL {
            let np = p.relative(d);
            if !level.is_loaded(np) || !np.in_height() {
                continue;
            }
            let ns = level.get(np);
            let Some(f) = fluid_at(level, np) else { continue };
            if f.kind != FluidKind::Water {
                continue;
            }
            let handled = if has_waterlogged(ns) {
                level.set_block(np, r.set_prop(ns, "waterlogged", "false"), UPDATE_NEIGHBORS);
                true
            } else if matches!(r.block_of(ns).name.as_str(), "water") {
                // Source ou coulant : retiré.
                level.set_block(np, AIR, UPDATE_NEIGHBORS);
                true
            } else if matches!(r.block_of(ns).name.as_str(), "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass") {
                if level.rules.do_tile_drops {
                    let items = crate::loot::block_drops(ns, &ItemStack::EMPTY, &mut level.rng);
                    level.spawn_drops(np, items);
                }
                level.set_block(np, AIR, UPDATE_NEIGHBORS);
                true
            } else {
                false
            };
            if handled {
                n += 1;
                if dist < 6 {
                    q.push_back((np, dist + 1));
                }
            }
        }
        if n > 64 {
            break;
        }
    }
    n > 0
}

fn sponge_try_absorb(level: &mut Level, pos: BlockPos) {
    if absorb_water(level, pos) {
        let r = registry();
        level.set_block(pos, r.default_state("wet_sponge"), 0);
        level.broadcast(
            pos.chunk(),
            None,
            S2C::Particles {
                kind: ParticleKind::Block(r.default_state("water")),
                pos: pos.center(),
                spread: glam::Vec3::splat(0.25),
                speed: 0.0,
                count: 32,
            },
        );
    }
}

// ------------------------------------------------------------------ points d'accroche

/// Appelé par `Level::set_block` après un changement d'état (`onBlockAdded`).
pub fn on_block_set(level: &mut Level, pos: BlockPos, old: BlockStateId, new: BlockStateId) {
    let r = registry();
    let (ob, nb) = (r.block_id_of(old), r.block_id_of(new));
    if r.has_flag(new, flags::FLUID) {
        let was_fluid = r.has_flag(old, flags::FLUID);
        if !was_fluid || ob != nb || fluid_at(level, pos) != fluid_at_state(old) {
            if lava_react(level, pos, new) {
                return;
            }
            if let Some(f) = fluid_at(level, pos) {
                let d = tick_rate(level, f.kind);
                level.schedule_tick(pos, d);
            }
        }
        return;
    }
    if ob != nb {
        match r.block_of(new).name.as_str() {
            "sponge" => sponge_try_absorb(level, pos),
            "wet_sponge" if ultrawarm(level) => {
                // WetSpongeBlock : sèche dans le Nether.
                level.set_block(pos, r.default_state("sponge"), UPDATE_NEIGHBORS);
                level.play_sound(pos.center(), "block.fire.extinguish", SoundCategory::Blocks, 0.5, 2.6, None);
            }
            _ => {}
        }
    }
}

/// `Fluid` d'un état isolé (sans monde).
fn fluid_at_state(s: BlockStateId) -> Option<Fluid> {
    let r = registry();
    if !r.has_flag(s, flags::FLUID) {
        return None;
    }
    let kind = if r.has_flag(s, flags::WATER) { FluidKind::Water } else { FluidKind::Lava };
    match r.prop_int(s, "level") {
        Some(l) if matches!(r.block_of(s).name.as_str(), "water" | "lava") => Some(if l == 0 {
            source_of(kind)
        } else if l >= 8 {
            flowing_of(kind, 8, true)
        } else {
            flowing_of(kind, (8 - l) as u8, false)
        }),
        _ => Some(source_of(kind)),
    }
}

/// `neighborChanged` d'un bloc : fluides (reprogrammation), éponges.
pub fn neighbor_changed(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    let r = registry();
    if r.has_flag(state, flags::FLUID) {
        if lava_react(level, pos, state) {
            return;
        }
        if let Some(f) = fluid_at(level, pos) {
            let d = tick_rate(level, f.kind);
            level.schedule_tick(pos, d);
        }
    } else if r.block_of(state).name == "sponge" {
        sponge_try_absorb(level, pos);
    }
}

/// Tick programmé d'un bloc contenant un fluide. Renvoie vrai si le tick a été traité ici.
pub fn scheduled_tick(level: &mut Level, pos: BlockPos, state: BlockStateId) -> bool {
    if !registry().has_flag(state, flags::FLUID) {
        return false;
    }
    fluid_tick(level, pos);
    true
}

/// `LavaFluid.randomTick` : propagation du feu autour de la lave.
pub fn random_tick(level: &mut Level, pos: BlockPos, state: BlockStateId) -> bool {
    let r = registry();
    if !(r.has_flag(state, flags::LAVA) && r.block_of(state).name == "lava") {
        return false;
    }
    if !level.rules.do_fire_tick {
        return true;
    }
    let flammable = |level: &Level, p: BlockPos| p.in_height() && level.is_loaded(p) && info(level.get(p)).fire.1 > 0;
    let i = level.rng.next_int(3);
    if i > 0 {
        let mut bp = pos;
        for _ in 0..i {
            bp = bp.offset(level.rng.next_int(3) - 1, 1, level.rng.next_int(3) - 1);
            if !level.is_loaded(bp) || !bp.in_height() {
                return true;
            }
            let bs = level.get(bp);
            if r.is_air(bs) {
                if Direction::ALL.iter().any(|d| flammable(level, bp.relative(*d))) {
                    level.set_block(bp, crate::blocks::fire_state_for(level, bp), UPDATE_NEIGHBORS);
                    return true;
                }
            } else if is_solid(bs) {
                return true;
            }
        }
    } else {
        for _ in 0..3 {
            let bp = pos.offset(level.rng.next_int(3) - 1, 0, level.rng.next_int(3) - 1);
            if !level.is_loaded(bp) {
                return true;
            }
            if r.is_air(level.get(bp.up())) && flammable(level, bp) {
                level.set_block(bp.up(), crate::blocks::fire_state_for(level, bp.up()), UPDATE_NEIGHBORS);
            }
        }
    }
    true
}

/// Le bloc doit-il recevoir des ticks aléatoires pour cette fonctionnalité (lave) ?
pub fn random_ticks(state: BlockStateId) -> bool {
    let r = registry();
    r.has_flag(state, flags::LAVA) && r.block_of(state).name == "lava"
}

/// Ramasse le fluide d'un bloc (seau vide). Renvoie le fluide s'il s'agissait d'une source.
pub fn pickup_fluid(level: &mut Level, pos: BlockPos) -> Option<FluidKind> {
    let r = registry();
    let s = level.get(pos);
    let f = fluid_at(level, pos)?;
    if !f.source {
        return None;
    }
    if has_waterlogged(s) {
        if r.prop(s, "waterlogged") != Some("true") {
            return None;
        }
        level.set_block(pos, r.set_prop(s, "waterlogged", "false"), UPDATE_NEIGHBORS);
    } else if matches!(r.block_of(s).name.as_str(), "water" | "lava") {
        level.set_block(pos, AIR, UPDATE_NEIGHBORS);
    } else {
        return None;
    }
    Some(f.kind)
}

#[cfg(test)]
#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) use super::tests::{flat_level, run};
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use voxel_core::{Chunk, ChunkPos};

    /// Monde de test : 3x3 chunks (Overworld) avec un sol de pierre en y = 59.
    pub(crate) fn flat_level(dim: Dimension) -> Level {
        let mut level = Level::new(dim, 1);
        let stone = registry().default_state("stone");
        for cx in -2..=2 {
            for cz in -2..=2 {
                let mut c = Box::new(Chunk::new(ChunkPos::new(cx, cz)));
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..60 {
                            c.set_at(BlockPos::new(cx * 16 + x, y, cz * 16 + z), stone);
                        }
                    }
                }
                level.insert_chunk(c);
            }
        }
        level
    }

    pub(crate) fn run(level: &mut Level, ticks: u32) {
        let ticking = rustc_hash::FxHashSet::default();
        for _ in 0..ticks {
            level.tick(&ticking);
        }
    }

    fn name(level: &Level, p: BlockPos) -> String {
        registry().state_to_string(level.get(p))
    }

    #[test]
    fn water_spreads_in_diamond_range_7() {
        let mut level = flat_level(Dimension::Overworld);
        let src = BlockPos::new(0, 60, 0);
        level.set_block(src, registry().default_state("water"), UPDATE_NEIGHBORS);
        run(&mut level, 200);
        for dx in -9i32..=9 {
            for dz in -9i32..=9 {
                let d = dx.abs() + dz.abs();
                let p = BlockPos::new(dx, 60, dz);
                let f = fluid_at(&level, p);
                if d <= 7 {
                    let f = f.unwrap_or_else(|| panic!("pas d'eau à {dx},{dz}"));
                    assert_eq!(f.amount as i32, if d == 0 { 8 } else { 8 - d }, "niveau à {dx},{dz}");
                } else {
                    assert!(f.is_none(), "eau hors portée à {dx},{dz}");
                }
            }
        }
    }

    #[test]
    fn water_falls_down_a_column() {
        let mut level = flat_level(Dimension::Overworld);
        // Colonne creusée de 10 blocs, source au sommet.
        for y in 50..60 {
            level.set_block(BlockPos::new(0, y, 0), AIR, 0);
        }
        level.set_block(BlockPos::new(0, 60, 0), registry().default_state("water"), UPDATE_NEIGHBORS);
        run(&mut level, 80);
        for y in 50..60 {
            let f = fluid_at(&level, BlockPos::new(0, y, 0)).expect("eau dans la colonne");
            assert!(f.falling, "chute en y={y}");
        }
    }

    #[test]
    fn infinite_water_source() {
        let mut level = flat_level(Dimension::Overworld);
        let w = registry().default_state("water");
        // Deux sources séparées par une cellule vide sur sol solide.
        level.set_block(BlockPos::new(-1, 60, 0), w, UPDATE_NEIGHBORS);
        level.set_block(BlockPos::new(1, 60, 0), w, UPDATE_NEIGHBORS);
        run(&mut level, 60);
        let f = fluid_at(&level, BlockPos::new(0, 60, 0)).unwrap();
        assert!(f.source, "la cellule centrale doit devenir une source: {}", name(&level, BlockPos::new(0, 60, 0)));
    }

    #[test]
    fn lava_reaction_obsidian_cobble_stone() {
        let r = registry();
        // Source de lave + eau au-dessus => obsidienne.
        let mut level = flat_level(Dimension::Overworld);
        level.set_block(BlockPos::new(0, 60, 0), r.default_state("lava"), UPDATE_NEIGHBORS);
        level.set_block(BlockPos::new(0, 61, 0), r.default_state("water"), UPDATE_NEIGHBORS);
        run(&mut level, 20);
        assert_eq!(level.get(BlockPos::new(0, 60, 0)), r.default_state("obsidian"));
        // Lave qui coule + eau => cobblestone.
        let mut level = flat_level(Dimension::Overworld);
        level.set_block(BlockPos::new(0, 60, 0), r.default_state("lava"), UPDATE_NEIGHBORS);
        run(&mut level, 100);
        assert!(fluid_at(&level, BlockPos::new(1, 60, 0)).is_some(), "la lave coule");
        level.set_block(BlockPos::new(3, 60, 0), r.default_state("water"), UPDATE_NEIGHBORS);
        run(&mut level, 100);
        let found = (0..=3).any(|x| level.get(BlockPos::new(x, 60, 0)) == r.default_state("cobblestone"));
        assert!(found, "cobblestone attendu");
        // Lave qui tombe dans l'eau => pierre.
        let mut level = flat_level(Dimension::Overworld);
        level.set_block(BlockPos::new(0, 60, 0), r.default_state("water"), UPDATE_NEIGHBORS);
        level.set_block(BlockPos::new(0, 61, 0), r.default_state("lava"), UPDATE_NEIGHBORS);
        run(&mut level, 100);
        assert_eq!(level.get(BlockPos::new(0, 60, 0)), r.default_state("stone"));
    }

    #[test]
    fn nether_lava_is_faster_and_farther() {
        let r = registry();
        let reach = |dim: Dimension, ticks: u32| {
            let mut level = flat_level(dim);
            level.set_block(BlockPos::new(0, 60, 0), r.default_state("lava"), UPDATE_NEIGHBORS);
            run(&mut level, ticks);
            (1..10).filter(|x| fluid_at(&level, BlockPos::new(*x, 60, 0)).is_some()).count()
        };
        assert_eq!(reach(Dimension::Overworld, 400), 3, "portée lave Overworld");
        assert_eq!(reach(Dimension::Nether, 400), 7, "portée lave Nether");
        // Vitesse : après 25 ticks le Nether a déjà coulé de 2 blocs, l'Overworld pas.
        assert!(reach(Dimension::Nether, 25) >= 2);
        assert_eq!(reach(Dimension::Overworld, 25), 0);
    }

    #[test]
    fn flower_is_destroyed_and_waterlogged_slab_is_source() {
        let r = registry();
        let mut level = flat_level(Dimension::Overworld);
        level.set_block(BlockPos::new(1, 60, 0), r.default_state("dandelion"), 0);
        level.set_block(BlockPos::new(0, 60, 0), r.default_state("water"), UPDATE_NEIGHBORS);
        run(&mut level, 20);
        assert!(fluid_at(&level, BlockPos::new(1, 60, 0)).is_some(), "la fleur est remplacée");
        assert!(!level.entities.is_empty(), "la fleur lâche un objet");
        // Dalle immergée par l'eau qui coule.
        let slab = r.state_with("stone_slab", &[("type", "bottom"), ("waterlogged", "false")]).unwrap();
        level.set_block(BlockPos::new(2, 60, 0), slab, 0);
        run(&mut level, 40);
        let s = level.get(BlockPos::new(2, 60, 0));
        assert_eq!(r.prop(s, "waterlogged"), Some("true"));
    }

    #[test]
    fn sponge_absorbs_and_dries_in_nether() {
        let r = registry();
        let mut level = flat_level(Dimension::Overworld);
        for x in -3..=3 {
            for z in -3..=3 {
                level.set_block(BlockPos::new(x, 60, z), r.default_state("water"), 0);
            }
        }
        level.set_block(BlockPos::new(0, 61, 0), r.default_state("sponge"), UPDATE_NEIGHBORS);
        assert_eq!(level.get(BlockPos::new(0, 61, 0)), r.default_state("wet_sponge"));
        assert!(fluid_at(&level, BlockPos::new(0, 60, 0)).is_none());
        let mut nether = flat_level(Dimension::Nether);
        nether.set_block(BlockPos::new(0, 61, 0), r.default_state("wet_sponge"), UPDATE_NEIGHBORS);
        assert_eq!(nether.get(BlockPos::new(0, 61, 0)), r.default_state("sponge"));
    }

    #[test]
    fn basalt_generator() {
        let r = registry();
        let mut level = flat_level(Dimension::Nether);
        level.set_block(BlockPos::new(0, 59, 0), r.default_state("soul_soil"), 0);
        level.set_block(BlockPos::new(1, 60, 0), r.default_state("blue_ice"), 0);
        level.set_block(BlockPos::new(0, 60, 0), r.default_state("lava"), UPDATE_NEIGHBORS);
        assert_eq!(level.get(BlockPos::new(0, 60, 0)), r.default_state("basalt"));
    }

    /// Mesure (lancer en release : `cargo test -p voxel-game --release fluid_tick_cost -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn fluid_tick_cost() {
        let r = registry();
        let mut level = flat_level(Dimension::Overworld);
        let ticking = rustc_hash::FxHashSet::default();
        // Nappe de 64x64 sources au-dessus d'un vide d'un bloc : cascade d'écoulements massive.
        for x in -32..32 {
            for z in -32..32 {
                level.set_block(BlockPos::new(x, 61, z), r.default_state("water"), 0);
            }
        }
        // Une bordure de pierre en y=60 retient l'eau sauf un côté ouvert.
        let mut max = std::time::Duration::ZERO;
        let mut total = std::time::Duration::ZERO;
        let mut peak_pending = 0;
        for i in 0..300 {
            if i == 0 {
                for x in -32..32 {
                    for z in -32..32 {
                        level.schedule_tick(BlockPos::new(x, 61, z), 1);
                    }
                }
            }
            let t = std::time::Instant::now();
            level.tick(&ticking);
            let d = t.elapsed();
            max = max.max(d);
            total += d;
            peak_pending = peak_pending.max(level.pending_ticks());
        }
        let water = (-40..40)
            .flat_map(|x| (-40..40).map(move |z| (x, z)))
            .flat_map(|(x, z)| (58..63).map(move |y| BlockPos::new(x, y, z)))
            .filter(|p| fluid_at(&level, *p).is_some())
            .count();
        println!(
            "fluid_tick_cost: 300 ticks, moyenne {:?}, max {:?}, ticks en attente max {}, blocs d'eau {}",
            total / 300,
            max,
            peak_pending,
            water
        );
    }
}
