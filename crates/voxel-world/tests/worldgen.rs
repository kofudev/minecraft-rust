//! Tests d'intégration de la génération (déterminisme, coutures, spawn, coordonnées négatives).
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Dimension};
use voxel_world::{generator_for, ChunkGenerator, WorldGen};

fn chunk_hash(c: &Chunk) -> u64 {
    let mut h = DefaultHasher::new();
    for y in 0..256 {
        for z in 0..16 {
            for x in 0..16 {
                c.get(x, y, z).hash(&mut h);
            }
        }
    }
    c.biomes[..].hash(&mut h);
    c.heightmap[..].hash(&mut h);
    h.finish()
}

fn count(c: &Chunk, pred: impl Fn(&str) -> bool) -> usize {
    let r = registry();
    let mut n = 0;
    for y in 0..256 {
        for z in 0..16 {
            for x in 0..16 {
                if pred(&r.block_of(c.get(x, y, z)).name) {
                    n += 1;
                }
            }
        }
    }
    n
}

#[test]
fn deterministic_and_order_independent() {
    let seed = 1234567;
    let positions: Vec<ChunkPos> = (-2..=2).flat_map(|x| (-2..=2).map(move |z| ChunkPos::new(x, z))).collect();
    let a = WorldGen::with_cache_capacity(Dimension::Overworld, seed, 64);
    let ha: Vec<u64> = positions.iter().map(|p| chunk_hash(&a.generate(*p))).collect();
    // Ordre inverse, générateur neuf, petit cache (force les recalculs).
    let b = WorldGen::with_cache_capacity(Dimension::Overworld, seed, 16);
    let mut hb: Vec<u64> = positions.iter().rev().map(|p| chunk_hash(&b.generate(*p))).collect();
    hb.reverse();
    assert_eq!(ha, hb);
    // Chunk isolé sur un générateur neuf (aucun voisin généré auparavant).
    let c = generator_for(Dimension::Overworld, seed);
    assert_eq!(chunk_hash(&c.generate(positions[7])), ha[7]);
    // Autre graine : terrain différent.
    let d = generator_for(Dimension::Overworld, seed + 1);
    assert_ne!(chunk_hash(&d.generate(positions[7])), ha[7]);
}

#[test]
fn trees_cross_chunk_borders_consistently() {
    // Cherche une forêt : les feuilles débordent forcément entre chunks voisins.
    // Graine 1 : forêt / collines boisées autour des chunks (4..8, 12..16).
    let g = WorldGen::new(Dimension::Overworld, 1);
    let mut checked = 0;
    'outer: for cx in 4..8 {
        for cz in 12..16 {
            let p = ChunkPos::new(cx, cz);
            let c = g.generate(p);
            if count(&c, |n| n.ends_with("_log")) < 20 {
                continue;
            }
            // Les blocs d'un même arbre de part et d'autre de la frontière est (x=15 | x=16).
            let e = g.generate(p.offset(1, 0));
            let mut spans = 0;
            for y in 60..200 {
                for z in 0..16 {
                    let l = registry().block_of(c.get(15, y, z)).name.ends_with("_leaves");
                    let rr = registry().block_of(e.get(0, y, z)).name.ends_with("_leaves");
                    if l && rr {
                        spans += 1;
                    }
                }
            }
            // Régénération du voisin seul : identique.
            let fresh = WorldGen::with_cache_capacity(Dimension::Overworld, 1, 16);
            assert_eq!(chunk_hash(&fresh.generate(p.offset(1, 0))), chunk_hash(&e));
            if spans > 0 {
                checked += 1;
                if checked >= 2 {
                    break 'outer;
                }
            }
        }
    }
    assert!(checked >= 1, "aucun feuillage traversant une frontière trouvé");
}

#[test]
fn terrain_is_continuous_across_borders() {
    let g = WorldGen::new(Dimension::Overworld, 99);
    let mut inside = (0i64, 0i64);
    let mut border = (0i64, 0i64);
    for cx in -2..2 {
        for cz in -2..2 {
            let c = g.generate(ChunkPos::new(cx, cz));
            let e = g.generate(ChunkPos::new(cx + 1, cz));
            for z in 0..16 {
                for x in 0..15 {
                    inside.0 += (c.height(x, z) - c.height(x + 1, z)).abs() as i64;
                    inside.1 += 1;
                }
                border.0 += (c.height(15, z) - e.height(0, z)).abs() as i64;
                border.1 += 1;
            }
        }
    }
    let (ai, ab) = (inside.0 as f64 / inside.1 as f64, border.0 as f64 / border.1 as f64);
    assert!(ab < ai * 2.0 + 1.0, "discontinuité aux frontières : intérieur {ai:.2}, frontière {ab:.2}");
}

#[test]
fn overworld_structure_is_vanilla_like() {
    let g = WorldGen::new(Dimension::Overworld, 7);
    let r = registry();
    let mut water = 0;
    let mut ores = 0;
    let mut caves = 0;
    for cx in -2..2 {
        for cz in -2..2 {
            let c = g.generate(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    assert_eq!(r.block_of(c.get(x, 0, z)).name, "bedrock", "bedrock à y=0");
                    for y in 5..256 {
                        assert_ne!(r.block_of(c.get(x, y, z)).name, "bedrock", "pas de bedrock au-dessus de y=4");
                    }
                    if r.block_of(c.get(x, 62, z)).name == "water" {
                        water += 1;
                    }
                    assert!(
                        !r.block_of(c.get(x, 63, z)).name.eq("water") || r.prop(c.get(x, 63, z), "level") != Some("0"),
                        "eau au-dessus du niveau de la mer"
                    );
                }
            }
            ores += count(&c, |n| n.ends_with("_ore"));
            caves += count(&c, |n| n == "cave_air");
        }
    }
    assert!(ores > 100, "minerais : {ores}");
    assert!(caves > 0, "aucune grotte");
    let _ = water;
}

#[test]
fn spawn_is_safe() {
    for seed in [1i64, 42, -7] {
        let g = WorldGen::new(Dimension::Overworld, seed);
        let s = g.find_spawn();
        let c = g.generate(s.chunk());
        let (x, _, z) = s.local();
        let r = registry();
        let below = c.get(x, s.y - 1, z);
        assert!(r.is_full_cube(below) && !r.has_flag(below, voxel_core::registry::flags::FLUID), "sol {}", r.state_to_string(below));
        assert!(r.is_air(c.get(x, s.y, z)) && r.is_air(c.get(x, s.y + 1, z)), "2 blocs d'air au spawn {s}");
        assert!(s.x.abs() < 1200 && s.z.abs() < 1200, "spawn proche de l'origine : {s}");
    }
}

#[test]
fn negative_coordinates_generate() {
    let g = WorldGen::new(Dimension::Overworld, 5);
    for p in [ChunkPos::new(-1, -1), ChunkPos::new(-17, 3), ChunkPos::new(4, -33)] {
        let c = g.generate(p);
        assert_eq!(c.pos, p);
        assert!(c.height(0, 0) > 40 && c.height(15, 15) > 40);
        assert_eq!(registry().block_of(c.get(3, 0, 3)).name, "bedrock");
    }
    // Bloc monde négatif : même résultat via la position monde.
    let c = g.generate(ChunkPos::new(-1, -1));
    let bp = BlockPos::new(-1, 0, -1);
    assert_eq!(c.get_at(bp), registry().default_state("bedrock"));
}

#[test]
fn nether_and_end_generate() {
    let r = registry();
    let n = WorldGen::new(Dimension::Nether, 3);
    let c = n.generate(ChunkPos::new(0, 0));
    assert_eq!(r.block_of(c.get(0, 0, 0)).name, "bedrock");
    assert_eq!(r.block_of(c.get(0, 127, 0)).name, "bedrock");
    assert!(count(&c, |b| b == "netherrack") > 5000);
    let mut lava = 0;
    for cx in -2..2 {
        let c = n.generate(ChunkPos::new(cx, 1));
        lava += count(&c, |b| b == "lava");
        for z in 0..16 {
            for x in 0..16 {
                for y in 128..256 {
                    assert!(r.is_air(c.get(x, y, z)));
                }
            }
        }
    }
    assert!(lava > 0, "mer de lave");
    let e = WorldGen::new(Dimension::End, 3);
    let c = e.generate(ChunkPos::new(0, 0));
    assert!(count(&c, |b| b == "end_stone") > 1000, "île principale");
    let far = e.generate(ChunkPos::new(200, 0));
    let _ = far;
    let s = e.find_spawn();
    let c = e.generate(s.chunk());
    let (x, _, z) = s.local();
    assert!(r.is_air(c.get(x, s.y, z)));
}

/// Aperçu ASCII des biomes/hauteurs (diagnostic) : `cargo test -p voxel-world --release -- --ignored overview --nocapture`.
#[test]
#[ignore]
fn overview() {
    let g = WorldGen::new(Dimension::Overworld, 1);
    let r = registry();
    for qz in (-64..64).step_by(2) {
        let mut line = String::new();
        for qx in (-96..96).step_by(1) {
            let b = g.noise_biome(qx, qz);
            let name = r.biome(b as u8).map(|d| d.name.as_str()).unwrap_or("?");
            line.push(match name {
                n if n.contains("deep") => '~',
                n if n.contains("ocean") => '-',
                n if n.contains("river") => '=',
                n if n.contains("beach") || n.contains("shore") => '.',
                n if n.contains("desert") => 'd',
                n if n.contains("badlands") => 'B',
                n if n.contains("savanna") => 's',
                n if n.contains("jungle") => 'J',
                n if n.contains("dark") => 'D',
                n if n.contains("birch") => 'b',
                n if n.contains("forest") || n == "wooded_hills" => 'F',
                n if n.contains("snowy") || n.contains("ice") || n.contains("frozen") => '*',
                n if n.contains("taiga") => 'T',
                n if n.contains("mountain") => 'M',
                n if n.contains("swamp") => 'w',
                n if n.contains("mushroom") => 'm',
                n if n.contains("plains") => 'p',
                _ => '?',
            });
        }
        println!("{line}");
    }
}

/// Temps moyen de génération (`--release --ignored --nocapture gen_timing`).
#[test]
#[ignore]
fn gen_timing() {
    for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
        let g = WorldGen::new(dim, 2024);
        let t = std::time::Instant::now();
        let mut n = 0;
        for cx in 0..12 {
            for cz in 0..12 {
                std::hint::black_box(g.generate(ChunkPos::new(cx, cz)));
                n += 1;
            }
        }
        let dt = t.elapsed();
        println!(
            "{dim:?} : {n} chunks en {:.0} ms => {:.2} ms/chunk (cache chaud, voisins amortis)",
            dt.as_secs_f64() * 1000.0,
            dt.as_secs_f64() * 1000.0 / n as f64
        );
        let fresh = WorldGen::new(dim, 77);
        let t = std::time::Instant::now();
        std::hint::black_box(fresh.generate(ChunkPos::new(50, 50)));
        println!("{dim:?} : chunk isolé (cache froid, 25 terrains + 9 décorations) {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
}

/// Statistiques de blocs (diagnostic) : `WG_SEED=1 WG_X=0 WG_Z=0 cargo test -p voxel-world --release -- --ignored stats --nocapture`.
#[test]
#[ignore]
fn stats() {
    let env = |k: &str, d: i64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (seed, x0, z0) = (env("WG_SEED", 1), env("WG_X", 0) as i32, env("WG_Z", 0) as i32);
    let dim = match env("WG_DIM", 0) {
        1 => Dimension::Nether,
        2 => Dimension::End,
        _ => Dimension::Overworld,
    };
    let g = WorldGen::new(dim, seed);
    let r = registry();
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    let mut biomes: std::collections::BTreeMap<String, usize> = Default::default();
    for cx in x0..x0 + 4 {
        for cz in z0..z0 + 4 {
            let c = g.generate(ChunkPos::new(cx, cz));
            *biomes.entry(voxel_world::gen::overworld_biome_name(c.biome(8, 64, 8) as i32)).or_default() += 1;
            for y in 0..256 {
                for z in 0..16 {
                    for x in 0..16 {
                        *counts.entry(r.block_of(c.get(x, y, z)).name.clone()).or_default() += 1;
                    }
                }
            }
        }
    }
    println!("biomes : {biomes:?}");
    for (k, v) in counts {
        println!("{k:>28} {v}");
    }
}

/// Décomposition du temps (terrain seul) : `--release --ignored --nocapture terrain_timing`.
#[test]
#[ignore]
fn terrain_timing() {
    let g = WorldGen::new(Dimension::Overworld, 2024);
    let t = std::time::Instant::now();
    for cx in 0..8 {
        for cz in 0..8 {
            std::hint::black_box(g.build_terrain(ChunkPos::new(cx, cz)));
        }
    }
    println!("terrain seul : {:.2} ms/chunk", t.elapsed().as_secs_f64() * 1000.0 / 64.0);
}

/// Décomposition du temps des décorations : `--release --ignored --nocapture deco_timing`.
#[test]
#[ignore]
fn deco_timing() {
    use voxel_world::features::{ore, overworld, vegetation as veg, GenRegion};
    let g = WorldGen::new(Dimension::Overworld, 1);
    let center = ChunkPos::new(5, 13);
    let ts: Vec<_> =
        (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))).map(|(dx, dz)| g.build_terrain(center.offset(dx, dz))).collect();
    let refs: [&voxel_world::features::Terrain; 9] = std::array::from_fn(|i| &ts[i]);
    let n = 20;
    let time = |label: &str, f: &dyn Fn(&mut GenRegion, &mut voxel_world::JavaRandom)| {
        let t = std::time::Instant::now();
        for i in 0..n {
            let mut reg = GenRegion::new(center, refs, 0);
            let mut r = voxel_world::JavaRandom::new(i);
            f(&mut reg, &mut r);
        }
        println!("{label:>12} : {:.3} ms", t.elapsed().as_secs_f64() * 1000.0 / n as f64);
    };
    let origin = BlockPos::new(center.x * 16, 0, center.z * 16);
    time("tout", &|w, _| overworld::decorate(w, 1));
    time("minerais", &|w, r| {
        for s in ore::UNDERGROUND_VARIETY.iter().chain(ore::DEFAULT_ORES.iter()) {
            ore::run_ore(w, r, origin, s);
        }
    });
    time("herbe", &|w, r| veg::grass(w, r, origin, 10, 0, false));
    time("fleurs", &|w, r| veg::flowers(w, r, origin, 4, 2));
    time("champignons", &|w, r| veg::mushrooms(w, r, origin, 1, 1));
    time("canne", &|w, r| veg::sugar_cane(w, r, origin, 10));
    time("disques", &|w, r| veg::disk(w, r, origin, voxel_core::registry().default_state("sand"), (2, 4), 2, &["dirt", "grass_block"], 3));
    time("arbres x10", &|w, r| {
        for i in 0..10 {
            let p = BlockPos::new(origin.x + i, 0, origin.z + (i * 7) % 16);
            let y = voxel_world::features::height(w, voxel_world::features::Heightmap::MotionBlocking, p.x, p.z);
            voxel_world::place_tree(w, BlockPos::new(p.x, y, p.z), voxel_world::TreeKind::Oak, r, false);
        }
    });
}

/// Carte des blocs de surface : `WG_SEED=1 WG_X=0 WG_Z=0 ... --ignored surface_map --nocapture`.
#[test]
#[ignore]
fn surface_map() {
    let env = |k: &str, d: i64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (seed, x0, z0) = (env("WG_SEED", 1), env("WG_X", 0) as i32, env("WG_Z", 0) as i32);
    let g = WorldGen::new(Dimension::Overworld, seed);
    let r = registry();
    let (w, h) = (10, 5);
    let chunks: Vec<Vec<Chunk>> = (0..h).map(|cz| (0..w).map(|cx| g.generate(ChunkPos::new(x0 + cx, z0 + cz))).collect()).collect();
    let mut hist = [0u32; 26];
    for row in chunks.iter() {
        for lz in (0..16).step_by(2) {
            let mut line = String::new();
            for c in row {
                for lx in 0..16 {
                    let y = c.height(lx, lz) - 1;
                    let s = c.get(lx, y.max(0), lz);
                    let above = c.get(lx, y + 1, lz);
                    let n = r.block_of(s).name.as_str();
                    hist[(y / 10).clamp(0, 25) as usize] += 1;
                    let ch = match n {
                        "water" => '~',
                        "grass_block" => {
                            if r.block_of(above).name == "snow" {
                                '*'
                            } else {
                                ','
                            }
                        }
                        "sand" | "red_sand" => ':',
                        "stone" | "andesite" | "granite" | "diorite" => '#',
                        "gravel" => '%',
                        "ice" | "packed_ice" => 'I',
                        "snow_block" => '*',
                        n if n.ends_with("_leaves") => '@',
                        n if n.ends_with("_log") => 'L',
                        n if n.contains("terracotta") => 'T',
                        "podzol" | "coarse_dirt" | "dirt" | "mycelium" => 'd',
                        "cactus" => 'c',
                        "sugar_cane" => '|',
                        _ => '?',
                    };
                    line.push(ch);
                }
            }
            println!("{line}");
        }
    }
    println!("histogramme hauteurs (par 10) : {hist:?}");
}
