use super::*;
use crate::gen::{generator_for, ChunkGenerator};
use voxel_core::block_entity::ContainerKind;
use voxel_core::{BlockEntity, Chunk};

fn hash_chunk(c: &Chunk) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for y in 0..256 {
        for z in 0..16 {
            for x in 0..16 {
                h = (h ^ c.get(x, y, z) as u64).wrapping_mul(0x100000001b3);
            }
        }
    }
    for (p, be) in &c.block_entities {
        h = (h ^ (p.x as u64) ^ ((p.y as u64) << 20) ^ ((p.z as u64) << 40)).wrapping_mul(0x100000001b3);
        h = (h ^ format!("{be:?}").len() as u64).wrapping_mul(0x100000001b3);
    }
    h
}

#[test]
fn dungeon_chest_and_spawner() {
    let g = generator_for(Dimension::Overworld, 12345);
    let (mut chests, mut spawners, mut with_items) = (0, 0, 0);
    for cz in -6..6 {
        for cx in -6..6 {
            let c = g.generate(ChunkPos::new(cx, cz));
            for be in c.block_entities.values() {
                match be {
                    BlockEntity::Container { kind: ContainerKind::Chest, items, .. } => {
                        chests += 1;
                        assert_eq!(items.len(), 27);
                        if items.iter().any(|s| !s.is_empty()) {
                            with_items += 1;
                        }
                    }
                    BlockEntity::Spawner { .. } => spawners += 1,
                    _ => {}
                }
            }
        }
    }
    eprintln!("dungeons: chests={chests} spawners={spawners} with_items={with_items}");
    assert!(spawners >= 1 && chests >= 1 && with_items == chests);
}
use voxel_core::{ChunkPos, Dimension};
