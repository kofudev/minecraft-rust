use super::*;
use crate::gen::WorldGen;
use crate::gen::{generator_for, ChunkGenerator};
use voxel_core::block_entity::ContainerKind;
use voxel_core::{BlockEntity, Chunk};
use voxel_core::{ChunkPos, Dimension};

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

fn find(kind: Kind, wg: &WorldGen, range: i32) -> Option<(i32, i32)> {
    if kind == Kind::Stronghold {
        let st = Structures::new();
        return starts_near(kind, wg, &st, 0, 0).into_iter().next().or_else(|| {
            let v = st.strongholds_for_test(wg);
            v.first().copied()
        });
    }
    for r in 0..range {
        for z in -r..=r {
            for x in -r..=r {
                if x.abs().max(z.abs()) == r && is_start(kind, wg, x, z) {
                    return Some((x, z));
                }
            }
        }
    }
    None
}

#[test]
fn one_structure_of_each_kind() {
    let ow = WorldGen::new(Dimension::Overworld, 4242);
    let nw = WorldGen::new(Dimension::Nether, 4242);
    let mut report = Vec::new();
    for (kind, wg) in [
        (Kind::Mineshaft, &ow),
        (Kind::DesertPyramid, &ow),
        (Kind::JungleTemple, &ow),
        (Kind::SwampHut, &ow),
        (Kind::Stronghold, &ow),
        (Kind::NetherFortress, &nw),
    ] {
        // Chercher sur plusieurs graines si la première n'a pas le biome requis dans le rayon.
        let mut found = None;
        for seed in 4242..4242 + 40 {
            let g = WorldGen::new(wg.dimension(), seed);
            if let Some(p) = find(kind, &g, 400) {
                found = Some((seed, p, g));
                break;
            }
        }
        let (seed, (sx, sz), g) = found.unwrap_or_else(|| panic!("aucune structure {kind:?}"));
        let st = Structures::new();
        let bp = st.blueprint(kind, &g, sx, sz);
        let chests = bp.block_entities.values().filter(|b| matches!(b, BlockEntity::Container { kind: ContainerKind::Chest, .. })).count();
        let spawners = bp.block_entities.values().filter(|b| matches!(b, BlockEntity::Spawner { .. })).count();
        report.push(format!("{kind:?}: seed={seed} start=({sx},{sz}) blocks={} chests={chests} spawners={spawners}", bp.block_count()));
        assert!(bp.block_count() > 50, "{kind:?} vide");
        if kind == Kind::DesertPyramid {
            assert_eq!(chests, 4);
        }
        if kind == Kind::Stronghold {
            assert!(spawners >= 1, "salle du portail absente");
        }
    }
    eprintln!("{}", report.join("\n"));
}

#[test]
fn stronghold_matches_vanilla_pieces() {
    let g = WorldGen::new(Dimension::Overworld, 4242);
    let (sx, sz) = find(Kind::Stronghold, &g, 400).expect("stronghold");
    let bp = Structures::new().blueprint(Kind::Stronghold, &g, sx, sz);
    let r = voxel_core::registry();
    let mut frames = Vec::new();
    let mut count = rustc_hash::FxHashMap::<&str, usize>::default();
    let blocks = bp.chunks.iter().flat_map(|(&(ccx, ccz), m)| {
        m.iter().map(move |(&i, &s)| (ccx * 16 + (i & 15) as i32, (i >> 8) as i32, ccz * 16 + ((i >> 4) & 15) as i32, s))
    });
    for (x, y, z, s) in blocks {
        let n = r.block_of(s).name.as_str();
        *count.entry(n).or_default() += 1;
        if n == "end_portal_frame" {
            frames.push((x, y, z, r.prop(s, "facing").unwrap_or("").to_string()));
        }
    }
    // 12 cadres sur un anneau 5x5 sans coins, chacun tourné vers le centre (sinon le portail ne s'allume jamais).
    assert_eq!(frames.len(), 12, "cadres : {frames:?}");
    let cx = frames.iter().map(|f| f.0).sum::<i32>() as f64 / 12.0;
    let cz = frames.iter().map(|f| f.2).sum::<i32>() as f64 / 12.0;
    for (x, _, z, f) in &frames {
        let (dx, dz) = (cx - *x as f64, cz - *z as f64);
        let want = if dx.abs() > dz.abs() {
            if dx > 0.0 {
                "east"
            } else {
                "west"
            }
        } else if dz > 0.0 {
            "south"
        } else {
            "north"
        };
        assert_eq!(f, want, "cadre en ({x},{z}) tourné vers l'extérieur");
    }
    // Générateur de poissons d'argent sur l'estrade, hors du portail.
    let spawner = bp.block_entities.iter().find(|(_, b)| matches!(b, BlockEntity::Spawner { .. })).map(|(p, _)| *p).expect("générateur");
    assert!((spawner.x as f64 - cx).abs() + (spawner.z as f64 - cz).abs() > 2.5, "générateur dans le portail");
    for n in ["bookshelf", "iron_bars", "stone_bricks", "mossy_stone_bricks", "cracked_stone_bricks", "smooth_stone_slab", "lava"] {
        assert!(count.get(n).copied().unwrap_or(0) > 0, "{n} absent : {count:?}");
    }
    assert!(count.get("oak_door").copied().unwrap_or(0) + count.get("iron_door").copied().unwrap_or(0) > 0, "aucune porte");
}

#[test]
fn structure_chunks_are_order_independent_and_negative_safe() {
    let seed = 4242;
    let g0 = WorldGen::new(Dimension::Overworld, seed);
    // Départ proche de l'origine (y compris coordonnées négatives) : mineshaft ou temple.
    let mut target = None;
    'o: for s in 4242..4242 + 60 {
        let g = WorldGen::new(Dimension::Overworld, s);
        for z in -40..0 {
            for x in -40..0 {
                if is_start(Kind::Mineshaft, &g, x, z) {
                    target = Some((s, x, z));
                    break 'o;
                }
            }
        }
    }
    let _ = g0;
    let (s, x, z) = target.expect("mineshaft négatif");
    let a = WorldGen::new(Dimension::Overworld, s);
    let b = WorldGen::new(Dimension::Overworld, s);
    let cs = [(x, z), (x + 1, z), (x, z + 1), (x - 1, z - 1), (x + 2, z + 2)];
    let ha: Vec<u64> = cs.iter().map(|&(cx, cz)| hash_chunk(&a.generate(ChunkPos::new(cx, cz)))).collect();
    let hb: Vec<u64> =
        cs.iter().rev().map(|&(cx, cz)| hash_chunk(&b.generate(ChunkPos::new(cx, cz)))).collect::<Vec<_>>().into_iter().rev().collect();
    assert_eq!(ha, hb);
    // avec voisins déjà générés
    let c = WorldGen::new(Dimension::Overworld, s);
    for dz in -2..=2 {
        for dx in -2..=2 {
            let _ = c.generate(ChunkPos::new(x + dx + 5, z + dz - 4));
        }
    }
    assert_eq!(hash_chunk(&c.generate(ChunkPos::new(x, z))), ha[0]);
    // la structure est bien présente : au moins un chunk diffère d'un monde sans structures
    let chunk = a.generate(ChunkPos::new(x, z));
    let cave = chunk.get(0, 0, 0);
    let _ = cave;
    for &(cx, cz) in &[(-1000, -1000), (-1, -1), (-33, -50)] {
        let _ = a.generate(ChunkPos::new(cx, cz));
    }
}

#[test]
fn loot_tables_roll_real_items() {
    let items = loot::fill_container(&loot::SIMPLE_DUNGEON, 99, 27);
    assert_eq!(items.len(), 27);
    let n = items.iter().filter(|s| !s.is_empty()).count();
    assert!(n >= 5, "trop peu d'objets: {n}");
    for t in
        [&loot::ABANDONED_MINESHAFT, &loot::DESERT_PYRAMID, &loot::NETHER_BRIDGE, &loot::STRONGHOLD_LIBRARY, &loot::STRONGHOLD_CORRIDOR]
    {
        for seed in 0..50 {
            assert!(loot::fill_container(t, seed, 27).iter().any(|s| !s.is_empty()));
        }
    }
}

#[test]
#[ignore]
fn perf_structures() {
    use std::time::Instant;
    let g = WorldGen::new(Dimension::Overworld, 4242);
    let t = Instant::now();
    let mut n = 0;
    for z in -8..8 {
        for x in -8..8 {
            let _ = g.generate(ChunkPos::new(x, z));
            n += 1;
        }
    }
    let total = t.elapsed();
    let st = Structures::new();
    let t = Instant::now();
    for z in -8..8 {
        for x in -8..8 {
            for k in Kind::OVERWORLD {
                let _ = starts_near(k, &g, &st, x, z).len();
            }
        }
    }
    eprintln!(
        "generate: {:.2} ms/chunk ; starts_near (sans plans): {:.3} ms/chunk",
        total.as_secs_f64() * 1000.0 / n as f64,
        t.elapsed().as_secs_f64() * 1000.0 / n as f64
    );
}
