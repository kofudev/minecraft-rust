//! Passerelles de l'End (`EndGatewayTileEntity` 1.16.5) : recherche de la sortie à ~1024 blocs dans
//! la direction de la passerelle (chunks non vides, bloc de pierre de l'End le plus proche de
//! l'origine, île créée sinon), passerelle de retour, position d'arrivée et recharge de 40 ticks.
//! Les passerelles générées dans les hautes terres (sans données) ramènent exactement en (100, 50, 0).
//! Fruit de chorus : téléportation aléatoire (`ChorusFruitItem.onItemUseFinish`).
use super::fight::{place_gateway, GatewayData};
use crate::growth::LevelTrees;
use crate::level::Level;
use glam::DVec3;
use voxel_core::BlockGetter;
use voxel_core::{registry, Aabb, BlockPos, BlockStateId, ChunkPos};
use voxel_world::JavaRandom;

/// Sortie des passerelles générées (`ServerWorld.field_241108_a_`).
pub const MAIN_ISLAND_EXIT: BlockPos = BlockPos::new(100, 50, 0);
/// Recharge après une téléportation (`triggerCooldown`).
pub const COOLDOWN: i32 = 40;

/// Résultat d'une étape de téléportation par passerelle.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Chunks à charger avant de pouvoir conclure.
    Wait(Vec<ChunkPos>),
    /// Position d'arrivée (`None` : passerelle invalide ou en recharge).
    Done(Option<DVec3>),
}

/// Collision complète (`hasOpaqueCollisionShape`).
fn full(s: BlockStateId) -> bool {
    let shape = registry().collision_shape(s);
    shape.len() == 1 && shape[0] == Aabb::UNIT
}

fn chunk_of(v: DVec3) -> ChunkPos {
    ChunkPos::new((v.x / 16.0).floor() as i32, (v.z / 16.0).floor() as i32)
}

/// `Chunk.getTopFilledSegment` : base de la plus haute section non vide (0 si aucune).
fn top_filled(level: &Level, c: ChunkPos) -> i32 {
    let Some(ch) = level.chunks.get(&c) else { return 0 };
    (0..16).rev().find(|&i| ch.sections[i].as_ref().map(|s| !s.is_empty()).unwrap_or(false)).map(|i| i as i32 * 16).unwrap_or(0)
}

/// `findSpawnpointInChunk` : pierre de l'End libre au-dessus, la plus proche de l'origine.
fn spawnpoint_in_chunk(level: &Level, c: ChunkPos) -> Option<BlockPos> {
    let top = top_filled(level, c) + 16 - 1;
    let end_stone = registry().default_state("end_stone");
    let mut best: Option<(f64, BlockPos)> = None;
    for z in c.z * 16..=c.z * 16 + 15 {
        for y in 30..=top {
            for x in c.x * 16..=c.x * 16 + 15 {
                let p = BlockPos::new(x, y, z);
                if level.get(p) != end_stone || full(level.get(p.up())) || full(level.get(p.offset(0, 2, 0))) {
                    continue;
                }
                let d = (x as f64 + 0.5).powi(2) + (y as f64 + 0.5).powi(2) + (z as f64 + 0.5).powi(2);
                if best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, p));
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// `findHighestBlock`.
pub fn find_highest_block(level: &Level, pos: BlockPos, radius: i32, allow_bedrock: bool) -> BlockPos {
    let bedrock = registry().default_state("bedrock");
    let mut best: Option<BlockPos> = None;
    for i in -radius..=radius {
        for j in -radius..=radius {
            if i == 0 && j == 0 && !allow_bedrock {
                continue;
            }
            let floor = best.map(|b| b.y).unwrap_or(0);
            let mut k = 255;
            while k > floor {
                let p = BlockPos::new(pos.x + i, k, pos.z + j);
                let s = level.get(p);
                if full(s) && (allow_bedrock || s != bedrock) {
                    best = Some(p);
                    break;
                }
                k -= 1;
            }
        }
    }
    best.unwrap_or(pos)
}

fn missing(level: &Level, cs: impl IntoIterator<Item = ChunkPos>) -> Vec<ChunkPos> {
    let mut v: Vec<ChunkPos> = cs.into_iter().filter(|c| !level.chunks.contains_key(c)).collect();
    v.sort();
    v.dedup();
    v
}

fn around(p: BlockPos, r: i32) -> Vec<ChunkPos> {
    let c = p.chunk();
    (-r..=r).flat_map(|dx| (-r..=r).map(move |dz| c.offset(dx, dz))).collect()
}

/// `BlockPos.toLong` (26 bits x, 26 bits z, 12 bits y).
pub fn pos_long(p: BlockPos) -> i64 {
    (((p.x as i64) & 0x3FF_FFFF) << 38) | (((p.z as i64) & 0x3FF_FFFF) << 12) | ((p.y as i64) & 0xFFF)
}

/// Données de la passerelle `pos` : enregistrées, sinon passerelle générée (sortie exacte (100,50,0)).
fn data_for(level: &Level, pos: BlockPos) -> GatewayData {
    level.end_fight.as_ref().and_then(|f| f.gateway_data.get(&pos).cloned()).unwrap_or(GatewayData {
        exit: Some([MAIN_ISLAND_EXIT.x, MAIN_ISLAND_EXIT.y, MAIN_ISLAND_EXIT.z]),
        exact: true,
        cooldown: 0,
    })
}

/// Passerelle en recharge (`isCoolingDown`).
pub fn cooling_down(level: &Level, pos: BlockPos) -> bool {
    level.end_fight.as_ref().and_then(|f| f.gateway_data.get(&pos)).map(|g| g.cooldown > 0).unwrap_or(false)
}

/// `findExitPortal` : position de la passerelle de sortie, ou chunks à charger.
fn find_exit(level: &mut Level, from: BlockPos) -> Result<BlockPos, Vec<ChunkPos>> {
    let dir = DVec3::new(from.x as f64, 0.0, from.z as f64);
    let dir = if dir.length() < 1.0e-4 { DVec3::X } else { dir.normalize() };
    let base = dir * 1024.0;
    let line: Vec<ChunkPos> = (-16..=16).map(|k| chunk_of(base + dir * 16.0 * k as f64)).collect();
    let need = missing(level, line);
    if !need.is_empty() {
        return Err(need);
    }
    let mut v = base;
    let mut i = 16;
    while top_filled(level, chunk_of(v)) > 0 && i > 0 {
        i -= 1;
        v -= dir * 16.0;
    }
    let mut j = 16;
    while top_filled(level, chunk_of(v)) == 0 && j > 0 {
        j -= 1;
        v += dir * 16.0;
    }
    let need = missing(level, around(BlockPos::new(v.x.floor() as i32, 75, v.z.floor() as i32), 2));
    if !need.is_empty() {
        return Err(need);
    }
    let exit = match spawnpoint_in_chunk(level, chunk_of(v)) {
        Some(p) => p,
        None => {
            // Aucun bloc convenable : petite île (`END_ISLAND`) avec `new Random(pos.toLong())`.
            let p = BlockPos::new((v.x + 0.5).floor() as i32, 75, (v.z + 0.5).floor() as i32);
            let mut r = JavaRandom::new(pos_long(p));
            voxel_world::features::end::end_island(&mut LevelTrees(level), &mut r, p);
            p
        }
    };
    let exit = find_highest_block(level, exit, 16, true);
    Ok(exit.offset(0, 10, 0))
}

/// Étape de téléportation d'une entité entrée dans la passerelle `from` (`teleportEntity`).
pub fn teleport_step(level: &mut Level, from: BlockPos) -> Step {
    if registry().block_of(level.get(from)).name != "end_gateway" || cooling_down(level, from) {
        return Step::Done(None);
    }
    let mut data = data_for(level, from);
    if data.exit.is_none() {
        if level.end_fight.is_none() {
            return Step::Done(None);
        }
        match find_exit(level, from) {
            Err(need) => return Step::Wait(need),
            Ok(exit) => {
                // `createExitPortal` : passerelle de retour vers `from` (non exacte).
                place_gateway(level, exit);
                data.exit = Some([exit.x, exit.y, exit.z]);
                if let Some(f) = level.end_fight.as_mut() {
                    f.gateway_data.insert(exit, GatewayData { exit: Some([from.x, from.y, from.z]), exact: false, cooldown: 0 });
                    f.gateway_data.insert(from, data.clone());
                }
            }
        }
    }
    let Some(e) = data.exit else { return Step::Done(None) };
    let exit = BlockPos::new(e[0], e[1], e[2]);
    let need = missing(level, around(exit, 1));
    if !need.is_empty() {
        return Step::Wait(need);
    }
    let target = if data.exact { exit } else { find_highest_block(level, exit.offset(0, 2, 0), 5, false).up() };
    trigger_cooldown(level, from);
    Step::Done(Some(DVec3::new(target.x as f64 + 0.5, target.y as f64, target.z as f64 + 0.5)))
}

/// `triggerCooldown` : 40 ticks, évènement de bloc 1 (faisceau côté client).
pub fn trigger_cooldown(level: &mut Level, pos: BlockPos) {
    if let Some(f) = level.end_fight.as_mut() {
        let g = f.gateway_data.entry(pos).or_insert_with(|| GatewayData {
            exit: Some([MAIN_ISLAND_EXIT.x, MAIN_ISLAND_EXIT.y, MAIN_ISLAND_EXIT.z]),
            exact: true,
            cooldown: 0,
        });
        g.cooldown = COOLDOWN;
    }
    level.broadcast(pos.chunk(), None, voxel_net::S2C::BlockEvent { pos, kind: 1, param: 0 });
}

/// `ChorusFruitItem.onItemUseFinish` : 16 essais de téléportation à ±8 blocs (sol requis).
pub fn chorus_teleport(level: &mut Level, pos: DVec3, width: f64, height: f64) -> Option<DVec3> {
    for _ in 0..16 {
        let x = pos.x + (level.rng.next_f64() - 0.5) * 16.0;
        let y = (pos.y + (level.rng.next_int(16) - 8) as f64).clamp(0.0, 255.0);
        let z = pos.z + (level.rng.next_f64() - 0.5) * 16.0;
        if let Some(p) = attempt_teleport(level, DVec3::new(x, y, z), width, height) {
            return Some(p);
        }
    }
    None
}

/// `LivingEntity.attemptTeleport` : descend jusqu'à un bloc qui bloque le mouvement, place si libre.
pub fn attempt_teleport(level: &Level, at: DVec3, width: f64, height: f64) -> Option<DVec3> {
    let mut p = BlockPos::from_vec(at);
    if !level.is_loaded(p) {
        return None;
    }
    let mut y = at.y;
    let mut found = false;
    while p.y > 0 {
        let below = p.down();
        if !registry().collision_shape(level.get(below)).is_empty() {
            found = true;
            break;
        }
        y -= 1.0;
        p = below;
    }
    if !found {
        return None;
    }
    let dest = DVec3::new(at.x, y.floor(), at.z);
    let bb = Aabb::for_entity(dest, width, height);
    let liquid = crate::mob::fluid_depth(level, &bb, crate::physics::FluidKind::Water).0 > 0.0
        || crate::mob::fluid_depth(level, &bb, crate::physics::FluidKind::Lava).0 > 0.0;
    (crate::physics::no_collision(level, &bb) && !liquid).then_some(dest)
}
