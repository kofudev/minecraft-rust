//! `monster_room` (DungeonsFeature) 1.16.5 : salle de cobblestone avec générateur et coffres.
//! Placement `range(256).squared().count(8)` (8 tentatives par chunk de décoration).
use super::loot::{fill_container, SIMPLE_DUNGEON};
use crate::blocks::{b, is_air, is_solid, name, st, stp};
use crate::features::{GenRegion, TreeWorld};
use crate::rng::JavaRandom;
use voxel_core::block_entity::ContainerKind;
use voxel_core::{BlockEntity, BlockPos};

/// Étape de génération `UNDERGROUND_STRUCTURES`.
pub const STEP_UNDERGROUND_STRUCTURES: i32 = 3;

/// Tentatives de salles pour le chunk de décoration `origin` (coin du chunk).
pub fn place_dungeons(w: &mut GenRegion, r: &mut JavaRandom, origin: BlockPos) {
    for _ in 0..8 {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let y = r.next_int_bounded(256);
        place_one(w, r, BlockPos::new(x, y, z));
    }
}

fn solid(w: &GenRegion, p: BlockPos) -> bool {
    is_solid(w.get_block(p))
}

/// `DungeonsFeature.place` ; renvoie vrai si une salle a été générée.
pub fn place_one(w: &mut GenRegion, r: &mut JavaRandom, pos: BlockPos) -> bool {
    let xr = r.next_int_bounded(2) + 2;
    let (x0, x1) = (-xr - 1, xr + 1);
    let zr = r.next_int_bounded(2) + 2;
    let (z0, z1) = (-zr - 1, zr + 1);
    let mut count = 0;
    for dx in x0..=x1 {
        for dy in -1..=4 {
            for dz in z0..=z1 {
                let p = pos.offset(dx, dy, dz);
                let s = solid(w, p);
                if (dy == -1 || dy == 4) && !s {
                    return false;
                }
                if (dx == x0 || dx == x1 || dz == z0 || dz == z1) && dy == 0 && is_air(w.get_block(p)) && is_air(w.get_block(p.up())) {
                    count += 1;
                }
            }
        }
    }
    if !(1..=5).contains(&count) {
        return false;
    }
    let c = b();
    let cobble = st("cobblestone");
    for dx in x0..=x1 {
        for dy in (-1..=3).rev() {
            for dz in z0..=z1 {
                let p = pos.offset(dx, dy, dz);
                let cur = w.get_block(p);
                if dx != x0 && dy != -1 && dz != z0 && dx != x1 && dy != 4 && dz != z1 {
                    if name(cur) != "chest" && name(cur) != "spawner" {
                        w.set_block(p, c.cave_air);
                    }
                } else if p.y >= 0 && !solid(w, p.offset(0, -1, 0)) {
                    w.set_block(p, c.cave_air);
                } else if is_solid(cur) && name(cur) != "chest" {
                    if dy == -1 && r.next_int_bounded(4) != 0 {
                        w.set_block(p, c.mossy_cobblestone);
                    } else {
                        w.set_block(p, cobble);
                    }
                }
            }
        }
    }
    'chests: for _ in 0..2 {
        for _ in 0..3 {
            let x = pos.x + r.next_int_bounded(xr * 2 + 1) - xr;
            let z = pos.z + r.next_int_bounded(zr * 2 + 1) - zr;
            let p = BlockPos::new(x, pos.y, z);
            if !is_air(w.get_block(p)) {
                continue;
            }
            let mut walls = 0;
            let mut facing = "north";
            // Ordre horizontal vanilla N, E, S, W ; la face est l'opposé du mur.
            for (dx, dz, opp) in [(0, -1, "south"), (1, 0, "west"), (0, 1, "north"), (-1, 0, "east")] {
                if solid(w, p.offset(dx, 0, dz)) {
                    walls += 1;
                    facing = opp;
                }
            }
            if walls == 1 {
                w.set_block(p, stp("chest", &[("facing", facing), ("type", "single"), ("waterlogged", "false")]));
                let items = fill_container(&SIMPLE_DUNGEON, r.next_long(), 27);
                w.block_entities.push((p, BlockEntity::Container { kind: ContainerKind::Chest, items, custom_name: None }));
                continue 'chests;
            }
        }
    }
    w.set_block(pos, st("spawner"));
    const MOBS: [&str; 4] = ["skeleton", "zombie", "zombie", "spider"];
    let m = MOBS[r.next_int_bounded(4) as usize];
    w.block_entities.push((pos, BlockEntity::Spawner { entity: m.to_string(), delay: 20 }));
    true
}
