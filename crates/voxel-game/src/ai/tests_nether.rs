//! Tests réels des mobs du Nether et des ajouts de l'Overworld (troc, colère, boules de feu, blaze,
//! divisions, chunks à slime, loup, apparition par biome, générateurs, coût du tick).
use crate::entity::EntityData;
use crate::level::Level;
use crate::mob::{self, Mob, MobKind, PlayerEffect, PlayerInfo, Src};
use crate::spawn;
use glam::DVec3;
use rustc_hash::FxHashSet;
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Difficulty, Dimension, GameMode, ItemStack};
use voxel_net::EntityId;

const PLAYER: EntityId = 1_000_000;

/// Monde plat : `floor` en 0..63 (surface y = 64), biome donné, chunks -r..=r.
fn world(dim: Dimension, r: i32, floor: &str, biome: &str) -> Level {
    let mut l = Level::new(dim, 7);
    let f = registry().default_state(floor);
    let bid = registry().biome_by_name(biome).map(|b| b.id).unwrap_or(0);
    for cx in -r..=r {
        for cz in -r..=r {
            let mut c = Chunk::new(ChunkPos::new(cx, cz));
            for x in 0..16 {
                for z in 0..16 {
                    for y in 0..64 {
                        c.set(x, y, z, f);
                    }
                }
            }
            c.biomes.iter_mut().for_each(|b| *b = bid);
            c.status = voxel_core::chunk::ChunkStatus::Full;
            l.chunks.insert(c.pos, Box::new(c));
        }
    }
    l.day_time = 18000;
    l.rules.do_mob_spawning = false;
    l.difficulty = Difficulty::Normal;
    l
}

fn player(l: &mut Level, pos: DVec3, look: DVec3) {
    l.players = vec![PlayerInfo {
        id: PLAYER,
        pos,
        eye: pos + DVec3::new(0.0, 1.62, 0.0),
        look,
        mode: GameMode::Survival,
        dead: false,
        sneaking: false,
        main_hand: 0,
        off_hand: 0,
        head: 0,
        gold_armor: false,
    }];
    l.player_positions = vec![(PLAYER, pos)];
}

fn ticking(l: &Level) -> FxHashSet<ChunkPos> {
    l.chunks.keys().copied().collect()
}

fn mobs(l: &Level, kind: MobKind) -> Vec<(EntityId, DVec3, Mob)> {
    l.entities
        .map
        .values()
        .filter_map(|e| match &e.data {
            EntityData::Mob(m) if m.kind == kind && !e.removed => Some((e.id, e.pos, (**m).clone())),
            _ => None,
        })
        .collect()
}

fn hurts(l: &Level) -> usize {
    l.player_effects.iter().filter(|e| matches!(e, PlayerEffect::Hurt { target, .. } if *target == PLAYER)).count()
}

fn items(l: &Level) -> Vec<ItemStack> {
    l.entities
        .map
        .values()
        .filter_map(|e| match &e.data {
            EntityData::Item { stack, .. } if !e.removed => Some(stack.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn barter_table_weights_and_items() {
    let total: i32 = crate::ai::nether::BARTER.iter().map(|b| b.1).sum();
    assert_eq!(total, 459);
    let mut rng = crate::rng::Rng::new(3);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..4000 {
        let s = crate::ai::nether::barter_loot(&mut rng);
        assert!(!s.is_empty());
        if s.name() == "enchanted_book" {
            assert!(!s.tag.as_ref().unwrap().stored_enchantments.is_empty());
        }
        seen.insert(s.name().to_string());
    }
    for n in ["obsidian", "ender_pearl", "iron_nugget", "enchanted_book", "iron_boots", "potion", "splash_potion", "blackstone"] {
        assert!(seen.contains(n), "{n} jamais tiré");
    }
}

#[test]
fn piglin_barters_thrown_gold_ingot() {
    let mut l = world(Dimension::Nether, 1, "netherrack", "nether_wastes");
    player(&mut l, DVec3::new(4.5, 64.0, 0.5), DVec3::X);
    l.players[0].gold_armor = true;
    let id = mob::spawn_mob(&mut l, MobKind::Piglin, DVec3::new(0.5, 64.0, 0.5), 0.0);
    l.entities.spawn_item(DVec3::new(2.5, 64.0, 0.5), DVec3::ZERO, ItemStack::of("gold_ingot", 1), 0);
    let t = ticking(&l);
    let mut admired_at = None;
    for i in 0..400 {
        l.tick(&t);
        let p = mobs(&l, MobKind::Piglin);
        let m = &p[0].2;
        if admired_at.is_none() && m.off_hand.name() == "gold_ingot" {
            admired_at = Some(i);
        }
        if admired_at.is_some() && m.off_hand.is_empty() {
            let d = i - admired_at.unwrap();
            assert!((115..=125).contains(&d), "admiration ~6 s : {d}");
            break;
        }
    }
    assert!(admired_at.is_some(), "le piglin a ramassé le lingot");
    let it = items(&l);
    assert!(!it.iter().any(|s| s.name() == "gold_ingot"), "lingot consommé");
    assert!(it.iter().any(|s| crate::ai::nether::BARTER.iter().any(|b| s.name() == b.0 || s.name() == "potion")), "butin de troc : {it:?}");
    assert!(mobs(&l, MobKind::Piglin).iter().all(|p| p.0 == id && p.2.target.is_none()), "neutre (or porté)");
}

#[test]
fn piglin_attacks_without_gold_and_zombifies_in_overworld() {
    let mut l = world(Dimension::Nether, 1, "netherrack", "nether_wastes");
    player(&mut l, DVec3::new(5.5, 64.0, 0.5), DVec3::X);
    let mut m = Mob::new(MobKind::Piglin);
    m.main_hand = ItemStack::of("golden_sword", 1);
    mob::spawn_with(&mut l, m, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    let mut hit = 0;
    for _ in 0..200 {
        l.tick(&t);
        hit += hurts(&l);
    }
    assert!(hit > 0, "piglin hostile sans armure en or");
    // Overworld : zombification après 300 ticks.
    let mut o = world(Dimension::Overworld, 1, "stone", "plains");
    mob::spawn_mob(&mut o, MobKind::Piglin, DVec3::new(0.5, 64.0, 0.5), 0.0);
    mob::spawn_mob(&mut o, MobKind::Hoglin, DVec3::new(4.5, 64.0, 0.5), 0.0);
    let t = ticking(&o);
    for _ in 0..299 {
        o.tick(&t);
    }
    assert_eq!(mobs(&o, MobKind::Piglin).len(), 1);
    for _ in 0..5 {
        o.tick(&t);
    }
    assert!(mobs(&o, MobKind::Piglin).is_empty() && mobs(&o, MobKind::ZombifiedPiglin).len() == 1);
    assert!(mobs(&o, MobKind::Hoglin).is_empty() && mobs(&o, MobKind::Zoglin).len() == 1);
}

#[test]
fn zombified_piglins_anger_as_a_group() {
    let mut l = world(Dimension::Nether, 2, "netherrack", "nether_wastes");
    player(&mut l, DVec3::new(10.5, 64.0, 0.5), DVec3::X);
    let ids: Vec<EntityId> =
        (0..4).map(|i| mob::spawn_mob(&mut l, MobKind::ZombifiedPiglin, DVec3::new(i as f64 * 2.0 - 3.0, 64.0, 4.5), 0.0)).collect();
    let far = mob::spawn_mob(&mut l, MobKind::ZombifiedPiglin, DVec3::new(42.5, 64.0, 44.5), 0.0);
    let t = ticking(&l);
    for _ in 0..40 {
        l.tick(&t);
    }
    assert!(mobs(&l, MobKind::ZombifiedPiglin).iter().all(|p| p.2.target.is_none()), "neutres");
    let mut e = l.entities.map.remove(&ids[0]).unwrap();
    mob::hurt_entity(&mut l, &mut e, 1.0, Src::Player { id: PLAYER, pos: DVec3::new(10.5, 64.0, 0.5), looting: 0 });
    l.entities.map.insert(ids[0], e);
    for _ in 0..3 {
        l.tick(&t);
    }
    let all = mobs(&l, MobKind::ZombifiedPiglin);
    for id in &ids {
        let m = &all.iter().find(|p| p.0 == *id).unwrap().2;
        assert_eq!(m.target, Some(PLAYER), "colère de groupe");
        assert!(m.anger > 0);
    }
    assert!(all.iter().find(|p| p.0 == far).unwrap().2.target.is_none(), "hors de portée : calme");
}

#[test]
fn ghast_fireball_explodes_and_can_be_deflected() {
    let mut l = world(Dimension::Nether, 3, "netherrack", "nether_wastes");
    l.rules.mob_griefing = true;
    player(&mut l, DVec3::new(0.5, 64.0, 0.5), DVec3::Z);
    let g = mob::spawn_mob(&mut l, MobKind::Ghast, DVec3::new(0.5, 66.0, 20.5), 180.0);
    let t = ticking(&l);
    let mut shot = None;
    for _ in 0..120 {
        l.tick(&t);
        if let Some(f) = mobs(&l, MobKind::Fireball).first() {
            shot = Some(f.0);
            break;
        }
    }
    let fb = shot.expect("le ghast tire");
    // Laisser voler : explosion (dégâts au joueur et cratère).
    let mut exploded = false;
    for _ in 0..80 {
        l.tick(&t);
        if hurts(&l) > 0 && !l.entities.map.contains_key(&fb) {
            exploded = true;
            break;
        }
        apply_none(&mut l);
    }
    assert!(exploded, "boule de feu explosée sur le joueur");
    // Renvoi : une boule tirée vers le joueur, frappée, repart vers le ghast et le tue (1000).
    let gpos = l.entities.map[&g].pos;
    let start = DVec3::new(0.5, 66.0, 4.0);
    let toward_ghast = (gpos + DVec3::new(0.0, 2.0, 0.0) - (DVec3::new(0.5, 65.62, 0.5))).normalize();
    player(&mut l, DVec3::new(0.5, 64.0, 0.5), toward_ghast);
    let id = crate::ai::nether::shoot_fireball(&mut l, MobKind::Fireball, start, DVec3::new(0.0, -0.3, -1.0), Some(g), false);
    let mut e = l.entities.map.remove(&id).unwrap();
    assert!(mob::hurt_entity(&mut l, &mut e, 1.0, Src::Player { id: PLAYER, pos: DVec3::new(0.5, 64.0, 0.5), looting: 0 }));
    l.entities.map.insert(id, e);
    let mut killed = false;
    for _ in 0..200 {
        l.tick(&t);
        if l.entities.map.get(&g).map(|e| matches!(&e.data, EntityData::Mob(m) if m.is_dead())).unwrap_or(true) {
            killed = true;
            break;
        }
    }
    assert!(killed, "ghast tué par sa boule renvoyée");
}

fn apply_none(l: &mut Level) {
    l.player_effects.clear();
}

#[test]
fn blaze_fires_volleys_of_three() {
    let mut l = world(Dimension::Nether, 2, "nether_bricks", "nether_wastes");
    player(&mut l, DVec3::new(0.5, 64.0, 0.5), DVec3::Z);
    mob::spawn_mob(&mut l, MobKind::Blaze, DVec3::new(0.5, 64.0, 10.5), 180.0);
    let t = ticking(&l);
    let mut seen = FxHashSet::default();
    let mut fire = 0;
    for _ in 0..200 {
        l.tick(&t);
        for f in mobs(&l, MobKind::SmallFireball) {
            seen.insert(f.0);
        }
        fire += l.player_effects.iter().filter(|e| matches!(e, PlayerEffect::Hurt { fire_ticks: 100, .. })).count();
        l.player_effects.clear();
    }
    assert!(seen.len() >= 3, "au moins une salve de 3 : {}", seen.len());
    assert!(fire > 0, "boules de feu touchent et enflamment");
    // Insensible au feu et à la lave.
    let b = mobs(&l, MobKind::Blaze)[0].0;
    let mut e = l.entities.map.remove(&b).unwrap();
    assert!(!mob::hurt_entity(&mut l, &mut e, 4.0, Src::Lava));
    l.entities.map.insert(b, e);
}

#[test]
fn magma_cube_splits_four_two_one() {
    let mut l = world(Dimension::Nether, 1, "netherrack", "basalt_deltas");
    player(&mut l, DVec3::new(30.5, 64.0, 0.5), DVec3::X);
    let mut m = Mob::new(MobKind::MagmaCube);
    m.set_slime_size(4);
    assert_eq!(m.max_health, 16.0);
    assert!((m.size().0 - 2.0808).abs() < 1e-3);
    let id = mob::spawn_with(&mut l, m, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    let mut e = l.entities.map.remove(&id).unwrap();
    mob::hurt_entity(&mut l, &mut e, 100.0, Src::Player { id: PLAYER, pos: DVec3::new(30.5, 64.0, 0.5), looting: 0 });
    l.entities.map.insert(id, e);
    for _ in 0..25 {
        l.tick(&t);
    }
    let kids = mobs(&l, MobKind::MagmaCube);
    assert!((2..=4).contains(&kids.len()), "{} cubes", kids.len());
    assert!(kids.iter().all(|k| k.2.slime_size() == 2 && k.2.max_health == 4.0));
    // Taille 1 : pas de division.
    let mut s = Mob::new(MobKind::Slime);
    s.set_slime_size(1);
    let id = mob::spawn_with(&mut l, s, DVec3::new(8.5, 64.0, 8.5), 0.0);
    let mut e = l.entities.map.remove(&id).unwrap();
    mob::hurt_entity(&mut l, &mut e, 10.0, Src::Generic);
    l.entities.map.insert(id, e);
    for _ in 0..25 {
        l.tick(&t);
    }
    assert!(mobs(&l, MobKind::Slime).is_empty());
    // Les cubes sautent (vitesse verticale > 0.42 pour la taille 2).
    let mut jumped = false;
    for _ in 0..200 {
        l.tick(&t);
        jumped |= l.entities.map.values().any(|e| matches!(&e.data, EntityData::Mob(m) if m.kind == MobKind::MagmaCube) && e.vel.y > 0.4);
    }
    assert!(jumped);
}

#[test]
fn slime_chunks_are_deterministic_and_one_in_ten() {
    let a: Vec<bool> = (0..2000).map(|i| spawn::is_slime_chunk(12345, i % 50 - 25, i / 50 - 20)).collect();
    let b: Vec<bool> = (0..2000).map(|i| spawn::is_slime_chunk(12345, i % 50 - 25, i / 50 - 20)).collect();
    assert_eq!(a, b);
    let n = a.iter().filter(|x| **x).count();
    assert!((140..=260).contains(&n), "≈10 % : {n}");
    let other: Vec<bool> = (0..2000).map(|i| spawn::is_slime_chunk(999, i % 50 - 25, i / 50 - 20)).collect();
    assert_ne!(a, other, "dépend de la graine");
    // Apparition : uniquement dans les chunks à slime sous y = 40.
    let mut l = world(Dimension::Overworld, 2, "stone", "plains");
    l.mobs.world_seed = 12345;
    for cx in -2..=2 {
        for cz in -2..=2 {
            let p = BlockPos::new(cx * 16 + 8, 20, cz * 16 + 8);
            l.set_block(p, registry().default_state("air"), 0);
            l.set_block(p.up(), registry().default_state("air"), 0);
            let mut any = false;
            for _ in 0..200 {
                any |= spawn::can_spawn_at(&mut l, MobKind::Slime, p, false);
            }
            assert_eq!(any, spawn::is_slime_chunk(12345, cx, cz), "chunk {cx},{cz}");
        }
    }
}

#[test]
fn tamed_wolf_follows_owner() {
    let mut l = world(Dimension::Overworld, 3, "grass_block", "forest");
    player(&mut l, DVec3::new(0.5, 64.0, 0.5), DVec3::X);
    let w = mob::spawn_mob(&mut l, MobKind::Wolf, DVec3::new(2.5, 64.0, 0.5), 0.0);
    // Apprivoisement par l'interaction avec des os (1 chance sur 3 par os).
    let mut p = crate::player::PlayerState::new(PLAYER, "P", crate::player::PlayerSave { pos: [0.5, 64.0, 0.5], ..Default::default() });
    *p.inv.held_mut() = ItemStack::of("bone", 64);
    let mut tries = 0;
    while mobs(&l, MobKind::Wolf)[0].2.owner.is_none() && tries < 60 {
        assert!(mob::interact(&mut l, &mut p, w));
        tries += 1;
    }
    let m = mobs(&l, MobKind::Wolf)[0].2.clone();
    assert_eq!(m.owner, Some(PLAYER));
    assert!(m.sitting && m.max_health == 20.0 && m.attack_damage() == 4.0);
    assert_eq!(p.inv.held().count as i32, 64 - tries);
    // Le maître se relève le loup (clic sans os) puis s'éloigne.
    *p.inv.held_mut() = ItemStack::EMPTY;
    assert!(mob::interact(&mut l, &mut p, w));
    assert!(!mobs(&l, MobKind::Wolf)[0].2.sitting);
    let t = ticking(&l);
    let goal = DVec3::new(30.5, 64.0, 20.5);
    player(&mut l, goal, DVec3::X);
    for _ in 0..200 {
        l.tick(&t);
    }
    let d = mobs(&l, MobKind::Wolf)[0].1.distance(goal);
    assert!(d < 12.0, "le loup a rejoint son maître : {d}");
    // Défense : le maître frappe un zombie, le loup l'attaque.
    let z = mob::spawn_mob(&mut l, MobKind::Zombie, goal + DVec3::new(3.0, 0.0, 0.0), 0.0);
    l.players[0].mode = GameMode::Creative;
    let mut e = l.entities.map.remove(&z).unwrap();
    mob::hurt_entity(&mut l, &mut e, 1.0, Src::Player { id: PLAYER, pos: goal, looting: 0 });
    l.entities.map.insert(z, e);
    let mut bitten = false;
    for _ in 0..200 {
        l.tick(&t);
        let h = l.entities.map.get(&z).map(|e| matches!(&e.data, EntityData::Mob(m) if m.health < 19.0 || m.is_dead())).unwrap_or(true);
        if h {
            bitten = true;
            break;
        }
    }
    assert!(bitten, "le loup attaque la cible de son maître");
}

/// Kinds apparus naturellement dans un biome du Nether (monstres + créatures).
fn nether_spawns(biome: &str, floor: &str) -> FxHashSet<MobKind> {
    let mut l = world(Dimension::Nether, 4, floor, biome);
    // Lave en surface d'un chunk pour les striders.
    // Mer de lave (y 40..63) dans la colonne de chunks x = 3.
    let lava = registry().default_state("lava");
    for x in 48..64 {
        for z in -64..80 {
            for y in 40..64 {
                l.set_block(BlockPos::new(x, y, z), lava, 0);
            }
        }
    }
    player(&mut l, DVec3::new(0.5, 64.0, 0.5), DVec3::X);
    l.players[0].mode = GameMode::Creative;
    let mut kinds = FxHashSet::default();
    for i in 0..3000 {
        let cp = ChunkPos::new(i % 9 - 4, (i / 9) % 9 - 4);
        if cp.x.abs() < 2 && cp.z.abs() < 2 && cp != ChunkPos::new(0, 0) {
            continue;
        }
        spawn::spawn_category(&mut l, cp, spawn::Category::Monster);
        spawn::spawn_category(&mut l, cp, spawn::Category::Creature);
        for e in l.entities.map.values() {
            if let EntityData::Mob(m) = &e.data {
                kinds.insert(m.kind);
            }
        }
        l.entities.map.clear();
    }
    kinds
}

#[test]
fn nether_biomes_spawn_their_vanilla_lists() {
    use MobKind::*;
    let check = |biome: &str, floor: &str, allowed: &[MobKind], must: &[MobKind]| {
        let k = nether_spawns(biome, floor);
        for x in &k {
            assert!(allowed.contains(x) || *x == Strider, "{biome} : {x:?} interdit");
        }
        for x in must {
            assert!(k.contains(x), "{biome} : {x:?} jamais apparu ({k:?})");
        }
    };
    check("crimson_forest", "crimson_nylium", &[ZombifiedPiglin, Hoglin, Piglin], &[Hoglin, Piglin, Strider]);
    check("nether_wastes", "netherrack", &[Ghast, ZombifiedPiglin, MagmaCube, Enderman, Piglin], &[ZombifiedPiglin, Piglin]);
    check("soul_sand_valley", "soul_soil", &[Skeleton, Ghast, Enderman], &[Skeleton]);
    check("basalt_deltas", "basalt", &[Ghast, MagmaCube], &[MagmaCube]);
    check("warped_forest", "warped_nylium", &[Enderman], &[]);
    // Forteresse : sol en briques du Nether → blazes et squelettes wither.
    check("nether_wastes", "nether_bricks", &[Blaze, ZombifiedPiglin, WitherSkeleton, Skeleton, MagmaCube], &[Blaze, WitherSkeleton]);
}

#[test]
fn strider_walks_on_lava_and_shivers_off_it() {
    let mut l = world(Dimension::Nether, 1, "netherrack", "nether_wastes");
    for x in -8..8 {
        for z in -8..8 {
            for y in 60..64 {
                l.set_block(BlockPos::new(x, y, z), registry().default_state("lava"), 0);
            }
        }
    }
    player(&mut l, DVec3::new(20.5, 64.0, 20.5), DVec3::X);
    let s = mob::spawn_mob(&mut l, MobKind::Strider, DVec3::new(0.5, 61.0, 0.5), 0.0);
    let o = mob::spawn_mob(&mut l, MobKind::Strider, DVec3::new(12.5, 64.0, 12.5), 0.0);
    let t = ticking(&l);
    for _ in 0..100 {
        l.tick(&t);
    }
    let st = mobs(&l, MobKind::Strider);
    let a = st.iter().find(|x| x.0 == s).unwrap();
    assert!(a.1.y > 63.5 && a.1.y < 64.3, "debout sur la lave : {}", a.1.y);
    assert!(!a.2.cold && a.2.health == a.2.max_health);
    assert!(st.iter().find(|x| x.0 == o).unwrap().2.cold, "frissonne hors de la lave");
}

#[test]
fn wither_skeleton_withers_and_cave_spider_poisons() {
    for (kind, effect) in [(MobKind::WitherSkeleton, "wither"), (MobKind::CaveSpider, "poison"), (MobKind::Husk, "hunger")] {
        let mut l = world(Dimension::Overworld, 1, "stone", "plains");
        player(&mut l, DVec3::new(0.5, 64.0, 0.5), DVec3::X);
        let id = mob::spawn_mob(&mut l, kind, DVec3::new(2.5, 64.0, 0.5), 90.0);
        if let Some(EntityData::Mob(m)) = l.entities.map.get_mut(&id).map(|e| &mut e.data) {
            m.target = Some(PLAYER);
        }
        let t = ticking(&l);
        let mut got = false;
        for _ in 0..100 {
            l.tick(&t);
            got |= l.player_effects.iter().any(|e| matches!(e, PlayerEffect::Effect { name, .. } if *name == effect));
            l.player_effects.clear();
        }
        assert!(got, "{kind:?} applique {effect}");
    }
}

#[test]
fn tick_cost_with_100_nether_mobs() {
    let mut l = world(Dimension::Nether, 4, "netherrack", "nether_wastes");
    player(&mut l, DVec3::new(0.5, 64.0, 0.5), DVec3::X);
    l.players[0].mode = GameMode::Creative;
    let kinds = [
        MobKind::Piglin,
        MobKind::ZombifiedPiglin,
        MobKind::Hoglin,
        MobKind::Strider,
        MobKind::Ghast,
        MobKind::Blaze,
        MobKind::MagmaCube,
        MobKind::WitherSkeleton,
    ];
    for i in 0..100 {
        let x = (i % 10) as f64 * 6.0 - 30.0;
        let z = (i / 10) as f64 * 6.0 - 30.0;
        let k = kinds[i % kinds.len()];
        let y = if k == MobKind::Ghast { 72.0 } else { 64.0 };
        mob::spawn_mob(&mut l, k, DVec3::new(x + 0.5, y, z + 0.5), 0.0);
    }
    let t = ticking(&l);
    for _ in 0..20 {
        l.tick(&t);
    }
    let n = 400;
    let start = std::time::Instant::now();
    let mut worst = std::time::Duration::ZERO;
    for _ in 0..n {
        let t0 = std::time::Instant::now();
        l.tick(&t);
        worst = worst.max(t0.elapsed());
    }
    let avg = start.elapsed() / n;
    let count = l.entities.map.values().filter(|e| matches!(&e.data, EntityData::Mob(m) if !m.kind.is_projectile())).count();
    println!("tick Nether avec {count} mobs : moyenne {avg:?}, pire {worst:?}");
    assert!(count >= 80);
}
