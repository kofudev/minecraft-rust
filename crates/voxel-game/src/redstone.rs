//! Redstone (1.16.5) : puissance réelle (faible/forte), poussière, sources, composants.
//!
//! Modèle vanilla : `power_at` = `World.getRedstonePower`, `strong_at` = `getStrongPower`. La poussière
//! suit `RedstoneWireBlock.calculateCurrentChanges` (voisins de voisins notifiés dans un ordre fixe).
//! Les notifications (`notify_around` = `notifyNeighborsOfStateChange`) sont itératives au-delà de
//! `MAX_DEPTH` (file FIFO) pour borner la pile. Pistons : `piston.rs`. Distributeurs : `dispenser.rs`.
//!
//! Écarts : priorités de ticks ignorées (ordre d'insertion), TNT inerte, pas de blocs 36 (déplacement
//! immédiat des pistons), pas de rail détecteur actif (aucune wagonnet), pas de blocs de notes.
use crate::blocks;
use crate::level::{Level, UPDATE_NEIGHBORS};
use glam::DVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::sync::OnceLock;
use voxel_core::{registry, Aabb, BlockEntity, BlockGetter, BlockPos, BlockStateId, Direction};
use voxel_net::{ParticleKind, SoundCategory, S2C};

pub mod dispenser;
pub mod piston;

const MAX_DEPTH: u32 = 48;

/// État redstone d'un monde (champ `Level::redstone`).
#[derive(Default)]
pub struct RedstoneState {
    depth: u32,
    deferred: VecDeque<BlockPos>,
    /// Basculements récents des torches (`BURNED_TORCHES`) : (position, tick).
    burned: Vec<(BlockPos, u64)>,
    /// Évènements de bloc (pistons) : (position, type, donnée).
    pub(crate) block_events: Vec<(BlockPos, u8, u8)>,
    comparator_out: FxHashMap<BlockPos, u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rk {
    None,
    Wire,
    Torch,
    WallTorch,
    RedstoneBlock,
    Lever,
    Button,
    /// 0 bois (tout), 1 pierre (êtres vivants), 2 pondérée légère, 3 pondérée lourde.
    Plate(u8),
    Repeater,
    Comparator,
    Observer,
    Lamp,
    Door,
    Trapdoor,
    Gate,
    Piston,
    StickyPiston,
    PistonHead,
    Dispenser,
    Dropper,
    PoweredRail,
    ActivatorRail,
    DetectorRail,
}

fn table() -> &'static Vec<Rk> {
    static T: OnceLock<Vec<Rk>> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        let n = r.blocks.len();
        (0..n as u16)
            .map(|id| {
                let b = r.block(id);
                let nm = b.name.as_str();
                match nm {
                    "redstone_wire" => Rk::Wire,
                    "redstone_torch" => Rk::Torch,
                    "redstone_wall_torch" => Rk::WallTorch,
                    "redstone_block" => Rk::RedstoneBlock,
                    "lever" => Rk::Lever,
                    "repeater" => Rk::Repeater,
                    "comparator" => Rk::Comparator,
                    "observer" => Rk::Observer,
                    "redstone_lamp" => Rk::Lamp,
                    "piston" => Rk::Piston,
                    "sticky_piston" => Rk::StickyPiston,
                    "piston_head" => Rk::PistonHead,
                    "dispenser" => Rk::Dispenser,
                    "dropper" => Rk::Dropper,
                    "powered_rail" => Rk::PoweredRail,
                    "activator_rail" => Rk::ActivatorRail,
                    "detector_rail" => Rk::DetectorRail,
                    "light_weighted_pressure_plate" => Rk::Plate(2),
                    "heavy_weighted_pressure_plate" => Rk::Plate(3),
                    "stone_pressure_plate" | "polished_blackstone_pressure_plate" => Rk::Plate(1),
                    _ if nm.ends_with("_pressure_plate") => Rk::Plate(0),
                    _ if nm.ends_with("_button") => Rk::Button,
                    "iron_door" => Rk::Door,
                    _ if nm.ends_with("_door") => Rk::Door,
                    _ if nm.ends_with("_trapdoor") => Rk::Trapdoor,
                    _ if nm.ends_with("_fence_gate") => Rk::Gate,
                    _ => Rk::None,
                }
            })
            .collect()
    })
}

/// Catégorie redstone d'un état.
#[inline]
pub fn rk(s: BlockStateId) -> Rk {
    table().get(registry().block_id_of(s) as usize).copied().unwrap_or(Rk::None)
}

fn p(s: BlockStateId, n: &str) -> &'static str {
    registry().prop(s, n).unwrap_or("")
}
fn pb(s: BlockStateId, n: &str) -> bool {
    p(s, n) == "true"
}
fn with(s: BlockStateId, n: &str, v: &str) -> BlockStateId {
    registry().set_prop(s, n, v)
}
fn withb(s: BlockStateId, n: &str, v: bool) -> BlockStateId {
    with(s, n, if v { "true" } else { "false" })
}
fn dirp(s: BlockStateId, n: &str) -> Direction {
    Direction::from_name(p(s, n)).unwrap_or(Direction::North)
}
fn is_air(s: BlockStateId) -> bool {
    registry().is_air(s)
}

/// `BlockState.isNormalCube` (bloc plein opaque).
pub fn is_normal_cube(s: BlockStateId) -> bool {
    let r = registry();
    r.is_opaque(s) && r.is_full_cube(s)
}

/// Direction vers laquelle un levier/bouton est attaché (`getFacing`) : sens support -> source.
fn attach_dir(s: BlockStateId) -> Direction {
    match p(s, "face") {
        "floor" => Direction::Up,
        "ceiling" => Direction::Down,
        _ => dirp(s, "facing"),
    }
}

/// Puissance de sortie d'un comparateur (`ComparatorTileEntity.getOutputSignal`).
fn comparator_signal(level: &Level, pos: BlockPos, s: BlockStateId) -> u8 {
    match level.redstone.comparator_out.get(&pos) {
        Some(v) => *v,
        None => comparator_output(level, pos, s),
    }
}

// ------------------------------------------------------------------ puissance

/// `getWeakPower(state, world, pos, side)` ; `side` = direction de l'interrogateur vers le bloc.
/// `w` : les poussières fournissent-elles du courant (faux pendant leur propre calcul).
pub fn weak(level: &Level, pos: BlockPos, s: BlockStateId, side: Direction, w: bool) -> u8 {
    match rk(s) {
        Rk::Wire => {
            if !w || side == Direction::Down {
                return 0;
            }
            let pw = registry().prop_int(s, "power").unwrap_or(0) as u8;
            if pw == 0 {
                0
            } else if side == Direction::Up || p(s, side.opposite().name()) != "none" {
                pw
            } else {
                0
            }
        }
        Rk::Torch => (pb(s, "lit") && side != Direction::Up) as u8 * 15,
        Rk::WallTorch => (pb(s, "lit") && dirp(s, "facing") != side) as u8 * 15,
        Rk::RedstoneBlock => 15,
        Rk::Lever | Rk::Button => pb(s, "powered") as u8 * 15,
        Rk::Plate(k) => {
            if k >= 2 {
                registry().prop_int(s, "power").unwrap_or(0) as u8
            } else {
                pb(s, "powered") as u8 * 15
            }
        }
        Rk::Repeater => (pb(s, "powered") && dirp(s, "facing") == side) as u8 * 15,
        Rk::Comparator => {
            if pb(s, "powered") && dirp(s, "facing") == side {
                comparator_signal(level, pos, s)
            } else {
                0
            }
        }
        Rk::Observer => (pb(s, "powered") && dirp(s, "facing") == side) as u8 * 15,
        Rk::DetectorRail => pb(s, "powered") as u8 * 15,
        _ => 0,
    }
}

/// `getStrongPower`.
pub fn strong(level: &Level, pos: BlockPos, s: BlockStateId, side: Direction, w: bool) -> u8 {
    match rk(s) {
        Rk::Wire => weak(level, pos, s, side, w),
        Rk::Torch | Rk::WallTorch => {
            if side == Direction::Down {
                weak(level, pos, s, side, w)
            } else {
                0
            }
        }
        Rk::Lever | Rk::Button => {
            if pb(s, "powered") && attach_dir(s) == side {
                15
            } else {
                0
            }
        }
        Rk::Plate(_) | Rk::DetectorRail => {
            if side == Direction::Up {
                weak(level, pos, s, side, w)
            } else {
                0
            }
        }
        Rk::Repeater | Rk::Comparator | Rk::Observer => weak(level, pos, s, side, w),
        _ => 0,
    }
}

/// `World.getStrongPower(pos)`.
pub fn strong_at(level: &Level, pos: BlockPos, w: bool) -> u8 {
    let mut m = 0;
    for d in Direction::ALL {
        let np = pos.relative(d);
        m = m.max(strong(level, np, level.get(np), d, w));
        if m >= 15 {
            return 15;
        }
    }
    m
}

/// `World.getRedstonePower(pos, facing)`.
pub fn power_at(level: &Level, pos: BlockPos, side: Direction, w: bool) -> u8 {
    let s = level.get(pos);
    let i = weak(level, pos, s, side, w);
    if is_normal_cube(s) {
        i.max(strong_at(level, pos, w))
    } else {
        i
    }
}

/// `getRedstonePower(pos.offset(d), d)`.
pub fn power_from(level: &Level, pos: BlockPos, d: Direction, w: bool) -> u8 {
    power_at(level, pos.relative(d), d, w)
}

/// `World.getRedstonePowerFromNeighbors`.
pub fn power_from_neighbors(level: &Level, pos: BlockPos, w: bool) -> u8 {
    Direction::ALL.iter().map(|d| power_from(level, pos, *d, w)).max().unwrap_or(0)
}

/// `World.isBlockPowered`.
pub fn is_block_powered(level: &Level, pos: BlockPos) -> bool {
    Direction::ALL.iter().any(|d| power_from(level, pos, *d, true) > 0)
}

/// `World.isSidePowered(pos, side)` (puissance AU bloc `pos` vu du côté `side`).
pub fn is_side_powered(level: &Level, pos: BlockPos, side: Direction) -> bool {
    power_at(level, pos, side, true) > 0
}

// ------------------------------------------------------------------ notifications

fn notify_one(level: &mut Level, np: BlockPos, from: BlockPos) {
    if !np.in_height() || !level.is_loaded(np) {
        return;
    }
    let s = level.get(np);
    if is_air(s) {
        return;
    }
    blocks::neighbor_changed(level, np, s, from);
}

fn do_notify(level: &mut Level, pos: BlockPos) {
    for d in Direction::ALL {
        notify_one(level, pos.relative(d), pos);
    }
}

/// `notifyNeighborsOfStateChange(pos, block)` : `neighborChanged` sur les 6 voisins (sans mise à jour de forme).
pub fn notify_neighbors(level: &mut Level, pos: BlockPos) {
    notify_around(level, pos);
}

/// Alias explicite de [`notify_neighbors`].
pub fn notify_around(level: &mut Level, pos: BlockPos) {
    if level.redstone.depth >= MAX_DEPTH {
        level.redstone.deferred.push_back(pos);
        return;
    }
    level.redstone.depth += 1;
    do_notify(level, pos);
    level.redstone.depth -= 1;
    if level.redstone.depth == 0 {
        let mut guard = 0;
        while let Some(q) = level.redstone.deferred.pop_front() {
            level.redstone.depth += 1;
            do_notify(level, q);
            level.redstone.depth -= 1;
            guard += 1;
            if guard > 200_000 {
                level.redstone.deferred.clear();
                break;
            }
        }
    }
}

/// `notifyNeighborsOfStateChangeExcept(pos, block, skip)`.
fn notify_except(level: &mut Level, pos: BlockPos, skip: Direction) {
    for d in Direction::ALL {
        if d != skip {
            notify_one(level, pos.relative(d), pos);
        }
    }
}

/// `updateNeighborsInFront` des répéteurs / comparateurs / observateurs.
fn update_in_front(level: &mut Level, pos: BlockPos, facing: Direction) {
    let bp = pos.relative(facing.opposite());
    notify_one(level, bp, pos);
    notify_except(level, bp, facing);
}

// ------------------------------------------------------------------ poussière

fn wire_power_of(s: BlockStateId) -> i32 {
    if rk(s) == Rk::Wire {
        registry().prop_int(s, "power").unwrap_or(0)
    } else {
        0
    }
}

/// `calculateCurrentChanges` : met à jour `power` de la poussière en `pos`.
fn wire_update(level: &mut Level, pos: BlockPos) {
    let state = level.get(pos);
    if rk(state) != Rk::Wire {
        return;
    }
    let cur = registry().prop_int(state, "power").unwrap_or(0);
    let j = power_from_neighbors(level, pos, false) as i32;
    let mut k = 0;
    if j < 15 {
        for d in Direction::HORIZONTAL {
            let bp = pos.relative(d);
            let bs = level.get(bp);
            k = k.max(wire_power_of(bs));
            let up = pos.up();
            if is_normal_cube(bs) && !is_normal_cube(level.get(up)) {
                k = k.max(wire_power_of(level.get(bp.up())));
            } else if !is_normal_cube(bs) {
                k = k.max(wire_power_of(level.get(bp.down())));
            }
        }
    }
    let l = (k - 1).max(j);
    if cur != l {
        level.set_block(pos, with(state, "power", &l.to_string()), 0);
        // pos puis ses 6 voisins, ordre déterministe.
        notify_around(level, pos);
        for d in Direction::ALL {
            notify_around(level, pos.relative(d));
        }
    }
}

/// `notifyWireNeighborsOfStateChange`.
fn wire_notify(level: &mut Level, pos: BlockPos) {
    if rk(level.get(pos)) == Rk::Wire {
        notify_around(level, pos);
        for d in Direction::ALL {
            notify_around(level, pos.relative(d));
        }
    }
}

fn wire_notify_horizontals(level: &mut Level, pos: BlockPos) {
    for d in Direction::HORIZONTAL {
        wire_notify(level, pos.relative(d));
    }
    for d in Direction::HORIZONTAL {
        let bp = pos.relative(d);
        if is_normal_cube(level.get(bp)) {
            wire_notify(level, bp.up());
        } else {
            wire_notify(level, bp.down());
        }
    }
}

// ------------------------------------------------------------------ diodes (répéteur, comparateur)

fn is_diode(s: BlockStateId) -> bool {
    matches!(rk(s), Rk::Repeater | Rk::Comparator)
}

/// `canProvidePower` approximé (entrée alternative d'un comparateur).
fn provides_power(s: BlockStateId) -> bool {
    !matches!(rk(s), Rk::None | Rk::Lamp | Rk::Door | Rk::Trapdoor | Rk::Gate | Rk::Piston | Rk::StickyPiston | Rk::PistonHead)
        && !matches!(rk(s), Rk::Dispenser | Rk::Dropper | Rk::PoweredRail | Rk::ActivatorRail)
}

fn power_on_side(level: &Level, pos: BlockPos, side: Direction, repeater: bool) -> u8 {
    let s = level.get(pos);
    let alt = if repeater { is_diode(s) } else { provides_power(s) };
    if !alt {
        return 0;
    }
    match rk(s) {
        Rk::RedstoneBlock => 15,
        Rk::Wire => wire_power_of(s) as u8,
        _ => strong(level, pos, s, side, true),
    }
}

fn power_on_sides(level: &Level, pos: BlockPos, s: BlockStateId) -> u8 {
    let f = dirp(s, "facing");
    let rep = rk(s) == Rk::Repeater;
    let (d1, d2) = (f.rotate_y_cw(), f.rotate_y_ccw());
    power_on_side(level, pos.relative(d1), d1, rep).max(power_on_side(level, pos.relative(d2), d2, rep))
}

fn diode_input(level: &Level, pos: BlockPos, s: BlockStateId) -> u8 {
    let d = dirp(s, "facing");
    let bp = pos.relative(d);
    let i = power_at(level, bp, d, true);
    if i >= 15 {
        return i;
    }
    i.max(wire_power_of(level.get(bp)) as u8)
}

/// `calcRedstoneFromInventory` (comparateur sur conteneur).
fn container_signal(level: &Level, pos: BlockPos) -> Option<u8> {
    let items: Vec<(u8, u8)> = match level.block_entity(pos)? {
        BlockEntity::Container { items, .. } => items.iter().map(|i| (i.count, i.max_stack())).collect(),
        BlockEntity::Furnace { items, .. } => items.iter().map(|i| (i.count, i.max_stack())).collect(),
        _ => return None,
    };
    let n = items.len().max(1) as f32;
    let mut f = 0.0f32;
    let mut used = 0;
    for (c, m) in &items {
        if *c > 0 {
            f += *c as f32 / (*m).min(64) as f32;
            used += 1;
        }
    }
    f /= n;
    Some((f * 14.0).floor() as u8 + if used > 0 { 1 } else { 0 })
}

fn comparator_input(level: &Level, pos: BlockPos, s: BlockStateId) -> u8 {
    let mut i = diode_input(level, pos, s);
    let d = dirp(s, "facing");
    let bp = pos.relative(d);
    let bs = level.get(bp);
    if let Some(v) = container_signal(level, bp) {
        i = v;
    } else if i < 15 && is_normal_cube(bs) {
        if let Some(v) = container_signal(level, bp.relative(d)) {
            i = v;
        }
    }
    i
}

fn comparator_output(level: &Level, pos: BlockPos, s: BlockStateId) -> u8 {
    let i = comparator_input(level, pos, s);
    if i == 0 {
        return 0;
    }
    let j = power_on_sides(level, pos, s);
    if j > i {
        0
    } else if p(s, "mode") == "subtract" {
        i - j
    } else {
        i
    }
}

fn comparator_should_power(level: &Level, pos: BlockPos, s: BlockStateId) -> bool {
    let i = comparator_input(level, pos, s);
    if i == 0 {
        return false;
    }
    let j = power_on_sides(level, pos, s);
    i > j || (i == j && p(s, "mode") == "compare")
}

fn diode_update_state(level: &mut Level, pos: BlockPos, s: BlockStateId) {
    match rk(s) {
        Rk::Repeater => {
            let locked = power_on_sides(level, pos, s) > 0;
            let mut s = s;
            if locked != pb(s, "locked") {
                s = withb(s, "locked", locked);
                level.set_block(pos, s, 0);
            }
            if !locked {
                let should = diode_input(level, pos, s) > 0;
                if should != pb(s, "powered") {
                    let delay = registry().prop_int(s, "delay").unwrap_or(1) as u32 * 2;
                    level.schedule_tick(pos, delay);
                }
            }
        }
        Rk::Comparator => {
            let out = comparator_output(level, pos, s);
            let cur = comparator_signal(level, pos, s);
            if out != cur || pb(s, "powered") != comparator_should_power(level, pos, s) {
                level.schedule_tick(pos, 2);
            }
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ torches

fn torch_should_be_off(level: &Level, pos: BlockPos, s: BlockStateId) -> bool {
    if rk(s) == Rk::WallTorch {
        let d = dirp(s, "facing").opposite();
        is_side_powered(level, pos.relative(d), d)
    } else {
        is_side_powered(level, pos.down(), Direction::Down)
    }
}

fn is_burned_out(level: &mut Level, pos: BlockPos, store: bool) -> bool {
    let t = level.time;
    if store {
        level.redstone.burned.push((pos, t));
    }
    level.redstone.burned.iter().filter(|(p, _)| *p == pos).count() >= 8
}

fn torch_tick(level: &mut Level, pos: BlockPos, s: BlockStateId) {
    let t = level.time;
    level.redstone.burned.retain(|(_, time)| t.saturating_sub(*time) <= 60);
    let off = torch_should_be_off(level, pos, s);
    if pb(s, "lit") {
        if off {
            level.set_block(pos, withb(s, "lit", false), UPDATE_NEIGHBORS);
            if is_burned_out(level, pos, true) {
                let pitch = 2.6 + (level.rng.next_f32() - level.rng.next_f32()) * 0.8;
                level.play_sound(pos.center(), "block.redstone_torch.burnout", SoundCategory::Blocks, 0.5, pitch, None);
                level.broadcast(
                    pos.chunk(),
                    None,
                    S2C::Particles { kind: ParticleKind::Smoke, pos: pos.center(), spread: glam::Vec3::splat(0.3), speed: 0.0, count: 5 },
                );
                level.schedule_tick(pos, 160);
            }
        }
    } else if !off && !is_burned_out(level, pos, false) {
        level.set_block(pos, withb(s, "lit", true), UPDATE_NEIGHBORS);
    }
}

// ------------------------------------------------------------------ plaques de pression

fn plate_box(pos: BlockPos) -> Aabb {
    let b = pos.as_dvec3();
    Aabb::new(b + DVec3::new(0.125, 0.0, 0.125), b + DVec3::new(0.875, 0.25, 0.875))
}

/// Entités (joueurs inclus) sur une plaque. `living_only` : êtres vivants seulement (pierre).
pub fn entities_on_plate(level: &Level, pos: BlockPos, living_only: bool) -> usize {
    let bx = plate_box(pos);
    let mut n = 0;
    for (_, pp) in &level.player_positions {
        if Aabb::for_entity(*pp, 0.6, 1.8).intersects(&bx) {
            n += 1;
        }
    }
    for e in level.entities.map.values() {
        if e.removed {
            continue;
        }
        if living_only && !matches!(e.data, crate::entity::EntityData::Mob(_)) {
            continue;
        }
        if e.aabb().intersects(&bx) {
            n += 1;
        }
    }
    n
}

fn plate_strength(level: &Level, pos: BlockPos, kind: u8) -> u8 {
    match kind {
        0 => (entities_on_plate(level, pos, false) > 0) as u8 * 15,
        1 => (entities_on_plate(level, pos, true) > 0) as u8 * 15,
        k => {
            let max = if k == 2 { 15 } else { 150 };
            let i = entities_on_plate(level, pos, false).min(max);
            if i > 0 {
                ((i as f32 / max as f32) * 15.0).ceil() as u8
            } else {
                0
            }
        }
    }
}

fn plate_current(s: BlockStateId, kind: u8) -> u8 {
    if kind >= 2 {
        registry().prop_int(s, "power").unwrap_or(0) as u8
    } else {
        pb(s, "powered") as u8 * 15
    }
}

fn plate_update(level: &mut Level, pos: BlockPos) {
    let s = level.get(pos);
    let Rk::Plate(kind) = rk(s) else { return };
    let old = plate_current(s, kind);
    let new = plate_strength(level, pos, kind);
    if old != new {
        let ns = if kind >= 2 { with(s, "power", &new.to_string()) } else { withb(s, "powered", new > 0) };
        level.set_block(pos, ns, 0);
    }
    let (sound_on, sound_off, pon, poff) = if kind >= 2 {
        ("block.metal_pressure_plate.click_on", "block.metal_pressure_plate.click_off", 0.9, 0.75)
    } else if kind == 1 {
        ("block.stone_pressure_plate.click_on", "block.stone_pressure_plate.click_off", 0.6, 0.5)
    } else {
        ("block.wooden_pressure_plate.click_on", "block.wooden_pressure_plate.click_off", 0.8, 0.7)
    };
    if new == 0 && old > 0 {
        level.play_sound(pos.center(), sound_off, SoundCategory::Blocks, 0.3, poff, None);
    } else if new > 0 && old == 0 {
        level.play_sound(pos.center(), sound_on, SoundCategory::Blocks, 0.3, pon, None);
    }
    if new > 0 {
        level.schedule_tick(pos, 20);
    }
}

/// Appelé chaque tick serveur : plaques actionnées par des entités, évènements de blocs (pistons).
pub fn tick(level: &mut Level) {
    // Plaques : une entité dont les pieds touchent une plaque éteinte l'allume.
    let mut touched: Vec<BlockPos> = Vec::new();
    let mut check = |level: &Level, aabb: Aabb| {
        let y = aabb.min.y.floor() as i32;
        for x in aabb.min.x.floor() as i32..=aabb.max.x.floor() as i32 {
            for z in aabb.min.z.floor() as i32..=aabb.max.z.floor() as i32 {
                let bp = BlockPos::new(x, y, z);
                if let Rk::Plate(_) = rk(level.get(bp)) {
                    touched.push(bp);
                }
            }
        }
    };
    for (_, pp) in &level.player_positions {
        check(level, Aabb::for_entity(*pp, 0.6, 1.8));
    }
    for e in level.entities.map.values() {
        if !e.removed {
            check(level, e.aabb());
        }
    }
    touched.sort_by_key(|p| (p.x, p.y, p.z));
    touched.dedup();
    for bp in touched {
        let s = level.get(bp);
        if let Rk::Plate(k) = rk(s) {
            if plate_current(s, k) == 0 {
                plate_update(level, bp);
            }
        }
    }
    // Évènements de bloc (pistons), après les ticks programmés.
    let mut guard = 0;
    while !level.redstone.block_events.is_empty() && guard < 4096 {
        let evs = std::mem::take(&mut level.redstone.block_events);
        for (pos, id, param) in evs {
            piston::block_event(level, pos, id, param);
            guard += 1;
        }
    }
    if level.redstone.comparator_out.len() > 100_000 {
        level.redstone.comparator_out.clear();
    }
}

// ------------------------------------------------------------------ portes, trappes, lampes

fn door_sound(level: &mut Level, pos: BlockPos, s: BlockStateId, open: bool) {
    let n = registry().block_of(s).name.as_str();
    let iron = n.starts_with("iron_");
    let name = match (rk(s), iron, open) {
        (Rk::Door, true, true) => "block.iron_door.open",
        (Rk::Door, true, false) => "block.iron_door.close",
        (Rk::Door, false, true) => "block.wooden_door.open",
        (Rk::Door, false, false) => "block.wooden_door.close",
        (Rk::Trapdoor, true, true) => "block.iron_trapdoor.open",
        (Rk::Trapdoor, true, false) => "block.iron_trapdoor.close",
        (Rk::Trapdoor, false, true) => "block.wooden_trapdoor.open",
        (Rk::Trapdoor, false, false) => "block.wooden_trapdoor.close",
        (_, _, true) => "block.fence_gate.open",
        _ => "block.fence_gate.close",
    };
    let pitch = level.rng.next_f32() * 0.1 + 0.9;
    level.play_sound(pos.center(), name, SoundCategory::Blocks, 1.0, pitch, None);
}

fn powered_receiver(level: &mut Level, pos: BlockPos, s: BlockStateId) {
    match rk(s) {
        Rk::Door => {
            let other = if p(s, "half") == "lower" { pos.up() } else { pos.down() };
            let flag = is_block_powered(level, pos) || is_block_powered(level, other);
            if flag != pb(s, "powered") {
                if flag != pb(s, "open") {
                    door_sound(level, pos, s, flag);
                }
                level.set_block(pos, withb(withb(s, "powered", flag), "open", flag), 0);
            }
        }
        Rk::Trapdoor => {
            let flag = is_block_powered(level, pos);
            if flag != pb(s, "powered") {
                let mut ns = s;
                if pb(s, "open") != flag {
                    ns = withb(ns, "open", flag);
                    door_sound(level, pos, s, flag);
                }
                level.set_block(pos, withb(ns, "powered", flag), 0);
            }
        }
        Rk::Gate => {
            let flag = is_block_powered(level, pos);
            if flag != pb(s, "powered") {
                level.set_block(pos, withb(withb(s, "powered", flag), "open", flag), 0);
                if pb(s, "open") != flag {
                    door_sound(level, pos, s, flag);
                }
            }
        }
        Rk::Lamp => {
            let lit = pb(s, "lit");
            let powered = is_block_powered(level, pos);
            if lit != powered {
                if lit {
                    level.schedule_tick(pos, 4);
                } else {
                    level.set_block(pos, withb(s, "lit", true), 0);
                }
            }
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ rails alimentés

fn rail_ascending(shape: &str) -> bool {
    shape.starts_with("ascending")
}

fn rail_same_powered(level: &Level, pos: BlockPos, forward: bool, dist: i32, shape: &str, me: voxel_core::BlockId) -> bool {
    let bs = level.get(pos);
    if registry().block_id_of(bs) != me {
        return false;
    }
    let rs = p(bs, "shape");
    let ns = matches!(rs, "north_south" | "ascending_north" | "ascending_south");
    let ew = matches!(rs, "east_west" | "ascending_east" | "ascending_west");
    if (shape == "east_west" && ns) || (shape == "north_south" && ew) {
        return false;
    }
    if !pb(bs, "powered") {
        return false;
    }
    is_block_powered(level, pos) || rail_search(level, pos, bs, forward, dist + 1)
}

fn rail_search(level: &Level, pos: BlockPos, s: BlockStateId, forward: bool, dist: i32) -> bool {
    if dist >= 8 {
        return false;
    }
    let (mut i, mut j, mut k) = (pos.x, pos.y, pos.z);
    let mut flag = true;
    let mut shape = p(s, "shape");
    match shape {
        "north_south" => k += if forward { 1 } else { -1 },
        "east_west" => i += if forward { -1 } else { 1 },
        "ascending_east" => {
            if forward {
                i -= 1;
            } else {
                i += 1;
                j += 1;
                flag = false;
            }
            shape = "east_west";
        }
        "ascending_west" => {
            if forward {
                i -= 1;
                j += 1;
                flag = false;
            } else {
                i += 1;
            }
            shape = "east_west";
        }
        "ascending_north" => {
            if forward {
                k += 1;
            } else {
                k -= 1;
                j += 1;
                flag = false;
            }
            shape = "north_south";
        }
        "ascending_south" => {
            if forward {
                k += 1;
                j += 1;
                flag = false;
            } else {
                k -= 1;
            }
            shape = "north_south";
        }
        _ => return false,
    }
    let me = registry().block_id_of(s);
    rail_same_powered(level, BlockPos::new(i, j, k), forward, dist, shape, me)
        || (flag && rail_same_powered(level, BlockPos::new(i, j - 1, k), forward, dist, shape, me))
}

fn rail_update(level: &mut Level, pos: BlockPos, s: BlockStateId) {
    let was = pb(s, "powered");
    let now = is_block_powered(level, pos) || rail_search(level, pos, s, true, 0) || rail_search(level, pos, s, false, 0);
    if now != was {
        level.set_block(pos, withb(s, "powered", now), UPDATE_NEIGHBORS);
        notify_around(level, pos.down());
        if rail_ascending(p(s, "shape")) {
            notify_around(level, pos.up());
        }
    }
}

// ------------------------------------------------------------------ points d'accroche

/// `neighborChanged` des composants redstone.
pub fn neighbor_changed(level: &mut Level, pos: BlockPos, s: BlockStateId, _from: BlockPos) {
    match rk(s) {
        Rk::None => {}
        Rk::Wire => wire_update(level, pos),
        Rk::Torch | Rk::WallTorch => {
            if pb(s, "lit") == torch_should_be_off(level, pos, s) {
                level.schedule_tick(pos, 2);
            }
        }
        Rk::Repeater | Rk::Comparator => diode_update_state(level, pos, s),
        Rk::Door | Rk::Trapdoor | Rk::Gate | Rk::Lamp => powered_receiver(level, pos, s),
        Rk::Piston | Rk::StickyPiston => piston::check_for_move(level, pos, s),
        Rk::Dispenser | Rk::Dropper => dispenser::neighbor_changed(level, pos, s),
        Rk::PoweredRail | Rk::ActivatorRail => rail_update(level, pos, s),
        _ => {}
    }
}

/// Tick programmé des composants redstone. Renvoie vrai si traité.
pub fn scheduled_tick(level: &mut Level, pos: BlockPos, s: BlockStateId) -> bool {
    match rk(s) {
        Rk::None => false,
        Rk::Torch | Rk::WallTorch => {
            torch_tick(level, pos, s);
            true
        }
        Rk::Repeater => {
            if !pb(s, "locked") {
                let powered = pb(s, "powered");
                let should = diode_input(level, pos, s) > 0;
                if powered && !should {
                    level.set_block(pos, withb(s, "powered", false), 0);
                } else if !powered {
                    level.set_block(pos, withb(s, "powered", true), 0);
                    if !should {
                        let d = registry().prop_int(s, "delay").unwrap_or(1) as u32 * 2;
                        level.schedule_tick(pos, d);
                    }
                }
            }
            true
        }
        Rk::Comparator => {
            let out = comparator_output(level, pos, s);
            let old = comparator_signal(level, pos, s);
            level.redstone.comparator_out.insert(pos, out);
            if old != out || p(s, "mode") == "compare" {
                let should = comparator_should_power(level, pos, s);
                let powered = pb(s, "powered");
                if powered && !should {
                    level.set_block(pos, withb(s, "powered", false), 0);
                } else if !powered && should {
                    level.set_block(pos, withb(s, "powered", true), 0);
                }
                update_in_front(level, pos, dirp(s, "facing"));
            }
            true
        }
        Rk::Observer => {
            let f = dirp(s, "facing");
            if pb(s, "powered") {
                level.set_block(pos, withb(s, "powered", false), 0);
            } else {
                level.set_block(pos, withb(s, "powered", true), 0);
                level.schedule_tick(pos, 2);
            }
            update_in_front(level, pos, f);
            true
        }
        Rk::Lamp => {
            if pb(s, "lit") && !is_block_powered(level, pos) {
                level.set_block(pos, withb(s, "lit", false), 0);
            }
            true
        }
        Rk::Plate(k) => {
            if plate_current(s, k) > 0 {
                plate_update(level, pos);
            }
            true
        }
        Rk::Dispenser | Rk::Dropper => {
            dispenser::tick(level, pos, s);
            true
        }
        _ => false,
    }
}

/// Appelé par `Level::set_block` après un changement d'état à `pos` (équivalent de `onBlockAdded` /
/// `onReplaced` / `updatePostPlacement` pour les observateurs).
pub fn on_block_set(level: &mut Level, pos: BlockPos, old: BlockStateId, new: BlockStateId) {
    let r = registry();
    let changed_block = r.block_id_of(old) != r.block_id_of(new);
    // Observateurs qui regardent ce bloc.
    for d in Direction::ALL {
        let o = pos.relative(d);
        let os = level.get(o);
        if rk(os) == Rk::Observer && dirp(os, "facing") == d.opposite() && !pb(os, "powered") {
            level.schedule_tick(o, 2);
        }
    }
    let (ok, nk) = (rk(old), rk(new));
    if ok == Rk::None && nk == Rk::None {
        return;
    }
    // Retrait / remplacement d'un composant (`onReplaced`).
    if changed_block {
        match ok {
            Rk::Wire => {
                for d in Direction::ALL {
                    notify_around(level, pos.relative(d));
                }
                wire_notify_horizontals(level, pos);
            }
            Rk::Torch | Rk::WallTorch => {
                for d in Direction::ALL {
                    notify_around(level, pos.relative(d));
                }
            }
            Rk::Lever | Rk::Button if pb(old, "powered") => notify_around(level, pos.relative(attach_dir(old).opposite())),
            Rk::Plate(k) if plate_current(old, k) > 0 => {
                notify_around(level, pos);
                notify_around(level, pos.down());
            }
            Rk::Repeater | Rk::Comparator => {
                update_in_front(level, pos, dirp(old, "facing"));
                level.redstone.comparator_out.remove(&pos);
            }
            Rk::Observer if pb(old, "powered") => update_in_front(level, pos, dirp(old, "facing")),
            Rk::PistonHead => piston::head_removed(level, pos, old),
            _ => {}
        }
    }
    // Ajout / changement d'état (`onBlockAdded`).
    match nk {
        Rk::Wire if changed_block => {
            wire_update(level, pos);
            notify_around(level, pos.up());
            notify_around(level, pos.down());
            wire_notify_horizontals(level, pos);
        }
        Rk::Torch | Rk::WallTorch => {
            for d in Direction::ALL {
                notify_around(level, pos.relative(d));
            }
        }
        Rk::Lever | Rk::Button if !changed_block && pb(old, "powered") != pb(new, "powered") => {
            // Le bloc support (voisins du support) : pos est déjà notifié par `set_block`.
            notify_around(level, pos.relative(attach_dir(new).opposite()));
        }
        Rk::Plate(k) if !changed_block && plate_current(old, k) != plate_current(new, k) => {
            notify_around(level, pos);
            notify_around(level, pos.down());
        }
        Rk::Repeater | Rk::Comparator => {
            update_in_front(level, pos, dirp(new, "facing"));
            if changed_block {
                // onBlockPlacedBy
                if nk == Rk::Repeater {
                    if diode_input(level, pos, new) > 0 {
                        level.schedule_tick(pos, 1);
                    }
                } else {
                    diode_update_state(level, pos, new);
                }
            }
        }
        Rk::Observer if changed_block => {
            if pb(new, "powered") {
                let ns = withb(new, "powered", false);
                level.set_block(pos, ns, 0);
                update_in_front(level, pos, dirp(ns, "facing"));
            }
        }
        Rk::Door | Rk::Trapdoor | Rk::Gate | Rk::Lamp if changed_block => powered_receiver(level, pos, new),
        Rk::Piston | Rk::StickyPiston if changed_block => piston::check_for_move(level, pos, new),
        Rk::PoweredRail | Rk::ActivatorRail if changed_block => rail_update(level, pos, new),
        _ => {}
    }
}

/// Positions des composants redstone chargés (utilitaire de test).
#[allow(dead_code)]
pub(crate) fn _unused(_: &FxHashSet<BlockPos>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fluid::tests_support::{flat_level, run};
    use voxel_core::registry::AIR;
    use voxel_core::Dimension;

    fn st(n: &str, props: &[(&str, &str)]) -> BlockStateId {
        registry().state_with(n, props).unwrap_or_else(|| panic!("état {n}"))
    }

    /// Pose de la poussière avec ses connexions (comme `placement_state`).
    fn place_wire(level: &mut Level, p: BlockPos) {
        let base = registry().default_state("redstone_wire");
        let cross = Direction::HORIZONTAL.iter().fold(base, |s, d| with(s, d.name(), "side"));
        let s = blocks::update_shape(level, cross, p, Direction::North, AIR, p);
        level.set_block(p, s, UPDATE_NEIGHBORS);
    }

    fn lit(level: &Level, p: BlockPos) -> bool {
        pb(level.get(p), "lit")
    }

    #[test]
    fn lever_wire_15_lamp_on_then_off() {
        let mut level = flat_level(Dimension::Overworld);
        let lever = st("lever", &[("face", "floor"), ("facing", "north"), ("powered", "false")]);
        level.set_block(BlockPos::new(0, 60, 0), lever, UPDATE_NEIGHBORS);
        for x in 1..=15 {
            place_wire(&mut level, BlockPos::new(x, 60, 0));
        }
        // Les connexions de la dernière poussière dépendent de la lampe : posée avant un dernier recalcul.
        level.set_block(BlockPos::new(16, 60, 0), registry().default_state("redstone_lamp"), UPDATE_NEIGHBORS);
        place_wire(&mut level, BlockPos::new(15, 60, 0));
        place_wire(&mut level, BlockPos::new(1, 60, 0));
        assert!(!lit(&level, BlockPos::new(16, 60, 0)));
        level.set_block(BlockPos::new(0, 60, 0), with(lever, "powered", "true"), UPDATE_NEIGHBORS);
        run(&mut level, 2);
        fn pw(l: &Level, x: i32) -> i32 {
            registry().prop_int(l.get(BlockPos::new(x, 60, 0)), "power").unwrap()
        }
        assert_eq!((pw(&level, 1), pw(&level, 8), pw(&level, 15)), (15, 8, 1), "décroissance de la puissance");
        assert!(lit(&level, BlockPos::new(16, 60, 0)), "lampe allumée");
        level.set_block(BlockPos::new(0, 60, 0), lever, UPDATE_NEIGHBORS);
        run(&mut level, 2);
        assert_eq!(pw(&level, 1), 0);
        assert!(lit(&level, BlockPos::new(16, 60, 0)), "la lampe attend 4 ticks");
        run(&mut level, 4);
        assert!(!lit(&level, BlockPos::new(16, 60, 0)), "lampe éteinte");
    }

    #[test]
    fn torch_inverts() {
        let mut level = flat_level(Dimension::Overworld);
        let b = BlockPos::new(3, 60, 0);
        level.set_block(b, registry().default_state("stone"), UPDATE_NEIGHBORS);
        let lever = st("lever", &[("face", "wall"), ("facing", "west"), ("powered", "false")]);
        level.set_block(BlockPos::new(2, 60, 0), lever, UPDATE_NEIGHBORS);
        let torch = st("redstone_torch", &[("lit", "true")]);
        level.set_block(b.up(), torch, UPDATE_NEIGHBORS);
        level.set_block(b.up().up(), registry().default_state("redstone_lamp"), UPDATE_NEIGHBORS);
        run(&mut level, 4);
        assert!(lit(&level, b.up()) && lit(&level, b.up().up()), "torche allumée alimente la lampe");
        level.set_block(BlockPos::new(2, 60, 0), with(lever, "powered", "true"), UPDATE_NEIGHBORS);
        run(&mut level, 3);
        assert!(!lit(&level, b.up()), "torche éteinte par le bloc alimenté");
        run(&mut level, 6);
        assert!(!lit(&level, b.up().up()), "lampe éteinte");
        level.set_block(BlockPos::new(2, 60, 0), lever, UPDATE_NEIGHBORS);
        run(&mut level, 3);
        assert!(lit(&level, b.up()), "torche rallumée");
    }

    #[test]
    fn repeater_delay_4() {
        let mut level = flat_level(Dimension::Overworld);
        let rep = st("repeater", &[("facing", "west"), ("delay", "4")]);
        level.set_block(BlockPos::new(1, 60, 0), rep, UPDATE_NEIGHBORS);
        level.set_block(BlockPos::new(2, 60, 0), registry().default_state("redstone_lamp"), UPDATE_NEIGHBORS);
        level.set_block(BlockPos::new(0, 60, 0), registry().default_state("redstone_block"), UPDATE_NEIGHBORS);
        let powered = |l: &Level| pb(l.get(BlockPos::new(1, 60, 0)), "powered");
        run(&mut level, 7);
        assert!(!powered(&level), "pas encore après 7 ticks");
        run(&mut level, 1);
        assert!(powered(&level), "alimenté après 8 ticks (délai 4)");
        assert!(lit(&level, BlockPos::new(2, 60, 0)), "lampe en sortie");
        level.set_block(BlockPos::new(0, 60, 0), AIR, UPDATE_NEIGHBORS);
        run(&mut level, 7);
        assert!(powered(&level));
        run(&mut level, 1);
        assert!(!powered(&level), "éteint après 8 ticks");
    }

    fn piston_setup(level: &mut Level, n_blocks: i32, sticky: bool) {
        let name = if sticky { "sticky_piston" } else { "piston" };
        level.set_block(BlockPos::new(0, 60, 0), st(name, &[("facing", "east"), ("extended", "false")]), UPDATE_NEIGHBORS);
        for x in 1..=n_blocks {
            level.set_block(BlockPos::new(x, 60, 0), registry().default_state("stone"), 0);
        }
        level.set_block(BlockPos::new(0, 61, 0), registry().default_state("redstone_block"), UPDATE_NEIGHBORS);
    }

    #[test]
    fn piston_pushes_12_and_refuses_13() {
        let r = registry();
        let stone = r.default_state("stone");
        let mut level = flat_level(Dimension::Overworld);
        piston_setup(&mut level, 12, false);
        run(&mut level, 2);
        assert!(pb(level.get(BlockPos::new(0, 60, 0)), "extended"));
        assert_eq!(r.block_of(level.get(BlockPos::new(1, 60, 0))).name, "piston_head");
        for x in 2..=13 {
            assert_eq!(level.get(BlockPos::new(x, 60, 0)), stone, "bloc poussé en x={x}");
        }
        let mut level = flat_level(Dimension::Overworld);
        piston_setup(&mut level, 13, false);
        run(&mut level, 2);
        assert!(!pb(level.get(BlockPos::new(0, 60, 0)), "extended"), "13 blocs : refusé");
        assert_eq!(level.get(BlockPos::new(1, 60, 0)), stone);
        assert!(r.is_air(level.get(BlockPos::new(14, 60, 0))));
        // Obsidienne : jamais poussée.
        let mut level = flat_level(Dimension::Overworld);
        piston_setup(&mut level, 2, false);
        level.set_block(BlockPos::new(3, 60, 0), r.default_state("obsidian"), 0);
        run(&mut level, 2);
        assert!(!pb(level.get(BlockPos::new(0, 60, 0)), "extended"));
    }

    #[test]
    fn sticky_piston_pulls() {
        let r = registry();
        let mut level = flat_level(Dimension::Overworld);
        level.set_block(BlockPos::new(0, 60, 0), st("sticky_piston", &[("facing", "east"), ("extended", "true")]), 0);
        level.set_block(BlockPos::new(1, 60, 0), st("piston_head", &[("facing", "east"), ("type", "sticky"), ("short", "false")]), 0);
        level.set_block(BlockPos::new(2, 60, 0), r.default_state("stone"), 0);
        run(&mut level, 2);
        assert!(!pb(level.get(BlockPos::new(0, 60, 0)), "extended"));
        assert_eq!(level.get(BlockPos::new(1, 60, 0)), r.default_state("stone"), "bloc tiré");
        assert!(r.is_air(level.get(BlockPos::new(2, 60, 0))));
    }

    #[test]
    fn pressure_plate_and_observer() {
        let r = registry();
        let mut level = flat_level(Dimension::Overworld);
        let plate = BlockPos::new(0, 60, 0);
        level.set_block(plate, r.default_state("stone_pressure_plate"), UPDATE_NEIGHBORS);
        level.player_positions.push((1, DVec3::new(0.5, 60.0, 0.5)));
        run(&mut level, 1);
        assert!(pb(level.get(plate), "powered"));
        level.player_positions.clear();
        run(&mut level, 25);
        assert!(!pb(level.get(plate), "powered"));
        // Observateur : regarde vers l'est, sortie à l'ouest.
        let obs = st("observer", &[("facing", "east"), ("powered", "false")]);
        level.set_block(BlockPos::new(10, 60, 0), obs, UPDATE_NEIGHBORS);
        level.set_block(BlockPos::new(11, 60, 0), r.default_state("stone"), UPDATE_NEIGHBORS);
        run(&mut level, 2);
        assert!(pb(level.get(BlockPos::new(10, 60, 0)), "powered"), "observateur déclenché");
        run(&mut level, 2);
        assert!(!pb(level.get(BlockPos::new(10, 60, 0)), "powered"));
    }
}
