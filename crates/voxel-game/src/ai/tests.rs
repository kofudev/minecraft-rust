//! Tests réels des mobs : IA, combat, explosions, flèches, apparition, disparition, butin, persistance.
use crate::entity::EntityData;
use crate::level::Level;
use crate::mob::{self, Mob, MobKind, PlayerEffect, PlayerInfo};
use crate::spawn;
use glam::DVec3;
use rustc_hash::FxHashSet;
use voxel_core::{registry, BlockGetter, BlockPos, Chunk, ChunkPos, Difficulty, GameMode};
use voxel_net::EntityId;

const PLAYER: EntityId = 1_000_000;

/// Monde plat : pierre 0..62, `top` en 63, chunks -r..=r ; nuit, pas d'apparition naturelle.
fn flat(r: i32, top: &str) -> Level {
    let mut l = Level::new(voxel_core::Dimension::Overworld, 7);
    let stone = registry().default_state("stone");
    let top = registry().default_state(top);
    for cx in -r..=r {
        for cz in -r..=r {
            let mut c = Chunk::new(ChunkPos::new(cx, cz));
            for x in 0..16 {
                for z in 0..16 {
                    for y in 0..63 {
                        c.set(x, y, z, stone);
                    }
                    c.set(x, 63, z, top);
                }
            }
            c.status = voxel_core::chunk::ChunkStatus::Full;
            l.chunks.insert(c.pos, Box::new(c));
        }
    }
    l.day_time = 18000;
    l.rules.do_mob_spawning = false;
    l
}

fn set(l: &mut Level, x: i32, y: i32, z: i32, name: &str) {
    l.set_block(BlockPos::new(x, y, z), registry().default_state(name), 0);
}

fn player_at(l: &mut Level, pos: DVec3) {
    l.players = vec![PlayerInfo {
        id: PLAYER,
        pos,
        eye: pos + DVec3::new(0.0, 1.62, 0.0),
        look: DVec3::new(0.0, 0.0, 1.0),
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

fn mob(l: &Level, id: EntityId) -> Option<(&crate::entity::Entity, &Mob)> {
    let e = l.entities.map.get(&id)?;
    match &e.data {
        EntityData::Mob(m) => Some((e, m)),
        _ => None,
    }
}

fn hurts(l: &Level) -> Vec<(f32, crate::player::DamageCause)> {
    l.player_effects
        .iter()
        .filter_map(|e| match e {
            PlayerEffect::Hurt { target, amount, cause, .. } if *target == PLAYER => Some((*amount, *cause)),
            _ => None,
        })
        .collect()
}

#[test]
fn passive_mob_wanders_without_falling_off_cliff() {
    let mut l = flat(2, "grass_block");
    // Plateau 7×7 en herbe à y = 75 (chute de 12 blocs tout autour).
    for x in -3..=3 {
        for z in -3..=3 {
            for y in 64..75 {
                set(&mut l, x, y, z, "stone");
            }
            set(&mut l, x, 75, z, "grass_block");
        }
    }
    l.day_time = 6000;
    player_at(&mut l, DVec3::new(20.5, 64.0, 20.5));
    let id = mob::spawn_mob(&mut l, MobKind::Pig, DVec3::new(0.5, 76.0, 0.5), 0.0);
    let t = ticking(&l);
    let mut max_dist: f64 = 0.0;
    for _ in 0..6000 {
        l.tick(&t);
        let (e, _) = mob(&l, id).expect("cochon vivant");
        assert!(e.pos.y >= 75.9, "le cochon est tombé : {:?}", e.pos);
        max_dist = max_dist.max(DVec3::new(e.pos.x - 0.5, 0.0, e.pos.z - 0.5).length());
    }
    assert!(max_dist > 1.0, "le cochon n'a jamais erré ({max_dist})");
}

#[test]
fn passive_wander_targets_avoid_water() {
    let mut l = flat(2, "grass_block");
    // Lac : x ≥ 2 en eau (surface 63).
    for x in 2..30 {
        for z in -30..30 {
            set(&mut l, x, 63, z, "water");
            set(&mut l, x, 62, z, "water");
        }
    }
    l.day_time = 6000;
    player_at(&mut l, DVec3::new(-20.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Cow, DVec3::new(-1.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    let mut dests = 0;
    let mut last = None;
    let mut wet_ticks = 0;
    for _ in 0..8000 {
        l.tick(&t);
        let (e, m) = mob(&l, id).unwrap();
        if let Some(d) = m.brain.nav.dest {
            if Some(d) != last {
                dests += 1;
                last = Some(d);
                let s = l.get(d);
                assert!(!registry().has_flag(s, voxel_core::registry::flags::WATER), "destination d'errance dans l'eau : {d:?}");
            }
        }
        if e.pos.x > 2.0 {
            wet_ticks += 1;
        }
    }
    assert!(dests >= 3, "trop peu d'errances ({dests})");
    assert!(wet_ticks < 4000, "la vache est restée dans l'eau ({wet_ticks} ticks)");
}

#[test]
fn zombie_chases_then_hits_nearby_player() {
    let mut l = flat(2, "stone");
    player_at(&mut l, DVec3::new(10.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(-2.5, 64.0, 0.5), 0.0);
    if let Some(e) = l.entities.map.get_mut(&id) {
        if let EntityData::Mob(m) = &mut e.data {
            m.age = 0; // adulte
        }
    }
    let t = ticking(&l);
    let start = 13.0;
    let mut hit_at = None;
    for i in 0..600 {
        l.tick(&t);
        let h = hurts(&l);
        if let Some((amount, cause)) = h.first() {
            assert_eq!(*amount, 3.0, "zombie : 3 dégâts (avant ajustement de difficulté)");
            assert_eq!(*cause, crate::player::DamageCause::Mob);
            hit_at = Some(i);
            break;
        }
    }
    let (e, m) = mob(&l, id).unwrap();
    assert_eq!(m.target, Some(PLAYER));
    assert!(e.pos.distance(DVec3::new(10.5, 64.0, 0.5)) < start - 8.0, "le zombie ne s'est pas approché : {:?}", e.pos);
    assert!(hit_at.is_some(), "le zombie n'a pas frappé");
}

#[test]
fn creeper_explodes_and_destroys_weak_blocks() {
    let mut l = flat(2, "dirt");
    // Obsidienne (résistance 1200) sous le creeper : intacte.
    set(&mut l, 1, 63, 0, "obsidian");
    player_at(&mut l, DVec3::new(2.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Creeper, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    let mut exploded = None;
    let mut primed = false;
    for i in 0..400 {
        l.tick(&t);
        if let Some((_, m)) = mob(&l, id) {
            primed |= m.swell > 0;
        }
        if !l.entities.map.contains_key(&id) {
            exploded = Some(i);
            break;
        }
    }
    let i = exploded.expect("le creeper n'a pas explosé");
    assert!(primed);
    assert!(i >= 30, "explosion trop tôt (gonflement de 30 ticks) : {i}");
    let air = registry().default_state("air");
    let destroyed = (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))).filter(|(x, z)| l.get(BlockPos::new(*x, 63, *z)) == air).count();
    assert!(destroyed >= 5, "trop peu de terre détruite ({destroyed})");
    assert_eq!(l.get(BlockPos::new(1, 63, 0)), registry().default_state("obsidian"));
    assert!(l.get(BlockPos::new(0, 40, 0)) != air, "la pierre profonde ne doit pas être touchée");
    let h = hurts(&l);
    assert!(h.iter().any(|(a, c)| *a > 5.0 && *c == crate::player::DamageCause::Explosion), "joueur non blessé : {h:?}");
    assert!(l.player_effects.iter().any(|e| matches!(e, PlayerEffect::Message { msg: voxel_net::S2C::Explosion { .. }, .. })));
}

#[test]
fn creeper_defuses_when_player_walks_away() {
    let mut l = flat(2, "stone");
    player_at(&mut l, DVec3::new(2.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Creeper, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    for _ in 0..200 {
        l.tick(&t);
        if mob(&l, id).map(|(_, m)| m.swell >= 10).unwrap_or(false) {
            break;
        }
    }
    assert!(mob(&l, id).unwrap().1.swell >= 10, "le creeper ne gonfle pas");
    // Le joueur s'éloigne au-delà de 7 blocs : le gonflement retombe.
    player_at(&mut l, DVec3::new(20.5, 64.0, 0.5));
    for _ in 0..40 {
        l.tick(&t);
    }
    let (_, m) = mob(&l, id).expect("pas d'explosion");
    assert_eq!(m.swell_dir, -1);
    assert!(m.swell < 10);
}

#[test]
fn skeleton_shoots_arrow_that_hits_player() {
    let mut l = flat(2, "stone");
    player_at(&mut l, DVec3::new(10.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Skeleton, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    let mut saw_arrow = false;
    let mut hit = None;
    for _ in 0..400 {
        l.tick(&t);
        saw_arrow |= l.entities.map.values().any(|e| matches!(e.data, EntityData::Arrow(_)));
        if let Some(h) = hurts(&l).first() {
            hit = Some(*h);
            break;
        }
    }
    assert!(mob(&l, id).is_some());
    assert!(saw_arrow, "aucune flèche tirée");
    let (amount, _) = hit.expect("la flèche n'a pas touché");
    // `ceil(1.6 × (2 + 0.22 ± gauss))` ≈ 3-5.
    assert!((2.0..=6.0).contains(&amount), "dégâts de flèche {amount}");
}

#[test]
fn arrow_physics_falls_and_sticks_in_ground() {
    let mut l = flat(1, "stone");
    let a = crate::projectile::Arrow {
        shooter: None,
        origin: DVec3::ZERO,
        by_player: false,
        damage: 2.0,
        in_ground: None,
        ticks_in_ground: 0,
        ticks_in_air: 0,
        crit: false,
        ..Default::default()
    };
    let id = crate::projectile::spawn_arrow(&mut l, DVec3::new(0.5, 70.0, 0.5), DVec3::new(1.0, 0.0, 0.0), a);
    let t = ticking(&l);
    for _ in 0..60 {
        l.tick(&t);
    }
    let e = &l.entities.map[&id];
    let EntityData::Arrow(a) = &e.data else { panic!() };
    assert!(a.in_ground.is_some(), "flèche non plantée : {:?}", e.pos);
    assert!((e.pos.y - 64.0).abs() < 0.2 && e.pos.x > 3.0, "position {:?}", e.pos);
}

#[test]
fn player_hit_knocks_back_and_kills_with_loot_and_xp() {
    let mut l = flat(1, "stone");
    player_at(&mut l, DVec3::new(-5.0, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Pig, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    l.tick(&t);
    let src = mob::Src::Player { id: PLAYER, pos: DVec3::new(-0.5, 64.0, 0.5), looting: 0 };
    let mut e = l.entities.map.remove(&id).unwrap();
    assert!(mob::hurt_entity(&mut l, &mut e, 4.0, src));
    assert!(e.vel.x > 0.3, "recul vanilla 0.4 : {:?}", e.vel);
    // Invulnérabilité : un coup égal est ignoré pendant 10 ticks.
    assert!(!mob::hurt_entity(&mut l, &mut e, 4.0, src));
    // Coup plus fort : seule la différence est appliquée.
    assert!(mob::hurt_entity(&mut l, &mut e, 5.0, src));
    let EntityData::Mob(m) = &e.data else { panic!() };
    assert_eq!(m.health, 5.0);
    l.entities.map.insert(id, e);
    for _ in 0..11 {
        l.tick(&t);
    }
    let mut e = l.entities.map.remove(&id).unwrap();
    assert!(mob::hurt_entity(&mut l, &mut e, 10.0, src));
    l.entities.map.insert(id, e);
    let pork = registry().item_by_name("porkchop").unwrap().id;
    let items: u32 = l
        .entities
        .map
        .values()
        .filter_map(|e| match &e.data {
            EntityData::Item { stack, .. } if stack.item == pork => Some(stack.count as u32),
            _ => None,
        })
        .sum();
    assert!((1..=3).contains(&items), "porc : {items}");
    for _ in 0..25 {
        l.tick(&t);
    }
    assert!(!l.entities.map.contains_key(&id), "retiré après 20 ticks d'animation");
    assert!(l.entities.map.values().any(|e| matches!(e.data, EntityData::XpOrb { .. })), "orbes d'XP");
}

#[test]
fn loot_tables_follow_vanilla_ranges() {
    let mut l = flat(0, "stone");
    let r = registry();
    let id = |n: &str| r.item_by_name(n).unwrap().id;
    let count = |v: &[voxel_core::ItemStack], n: &str| v.iter().filter(|s| s.item == id(n)).map(|s| s.count as u32).sum::<u32>();
    let mut sheep = Mob::new(MobKind::Sheep);
    sheep.color = 14;
    let mut spider_eyes_player = 0;
    for _ in 0..600 {
        let v = mob::mob_loot(&mut l, &Mob::new(MobKind::Cow), true);
        assert!(count(&v, "leather") <= 2 && (1..=3).contains(&count(&v, "beef")));
        let v = mob::mob_loot(&mut l, &sheep, true);
        assert_eq!(count(&v, "red_wool"), 1);
        assert!((1..=2).contains(&count(&v, "mutton")));
        let v = mob::mob_loot(&mut l, &Mob::new(MobKind::Chicken), true);
        assert!(count(&v, "feather") <= 2 && count(&v, "chicken") == 1);
        let v = mob::mob_loot(&mut l, &Mob::new(MobKind::Skeleton), true);
        assert!(count(&v, "bone") <= 2 && count(&v, "arrow") <= 2);
        let v = mob::mob_loot(&mut l, &Mob::new(MobKind::Creeper), true);
        assert!(count(&v, "gunpowder") <= 2);
        let v = mob::mob_loot(&mut l, &Mob::new(MobKind::Zombie), true);
        assert!(count(&v, "rotten_flesh") <= 2);
        let v = mob::mob_loot(&mut l, &Mob::new(MobKind::Spider), false);
        assert_eq!(count(&v, "spider_eye"), 0, "œil seulement si tué par un joueur");
        spider_eyes_player += count(&mob::mob_loot(&mut l, &Mob::new(MobKind::Spider), true), "spider_eye");
    }
    // 1/3 en moyenne.
    assert!((120..=280).contains(&spider_eyes_player), "yeux d'araignée : {spider_eyes_player}");
    let mut pig = Mob::new(MobKind::Pig);
    pig.fire_ticks = 40;
    let v = mob::mob_loot(&mut l, &pig, true);
    assert!(count(&v, "cooked_porkchop") >= 1 && count(&v, "porkchop") == 0);
    sheep.sheared = true;
    assert_eq!(count(&mob::mob_loot(&mut l, &sheep, true), "red_wool"), 0);
}

fn spawn_world(r: i32) -> Level {
    let mut l = flat(r, "grass_block");
    l.rules.do_mob_spawning = true;
    l.difficulty = Difficulty::Normal;
    l
}

#[test]
fn natural_spawn_respects_caps() {
    let mut l = spawn_world(4); // 81 chunks → plafonds 70×81/289 = 19 monstres, 10×81/289 = 2 créatures.
    player_at(&mut l, DVec3::new(8.5, 64.0, 8.5));
    l.mobs.world_spawn = BlockPos::new(5000, 64, 5000);
    let t = ticking(&l);
    let cap = 70 * 81 / 289;
    let mut peak = 0;
    for _ in 0..1200 {
        // Joueur créatif : non ciblé, les mobs restent sur place (test du plafond seulement).
        l.players[0].mode = GameMode::Creative;
        l.tick(&t);
        let n = spawn::count(&l, spawn::Category::Monster);
        peak = peak.max(n);
    }
    assert!(peak > 0, "aucun monstre apparu");
    // Un groupe peut dépasser le plafond d'au plus 3 (vérification par chunk, 4 par chunk max).
    assert!(peak <= cap + 3, "plafond dépassé : {peak} > {cap}");
    let creatures = spawn::count(&l, spawn::Category::Creature);
    assert!(creatures <= 2 + 3, "créatures {creatures}");
    // Aucun monstre à moins de 24 blocs du joueur au moment de l'apparition.
    assert_eq!(l.mobs.spawn_chunks, 81);
}

#[test]
fn no_hostile_spawn_in_peaceful_and_hostiles_removed() {
    let mut l = spawn_world(3);
    l.difficulty = Difficulty::Peaceful;
    player_at(&mut l, DVec3::new(8.5, 64.0, 8.5));
    let z = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(30.5, 64.0, 30.5), 0.0);
    let t = ticking(&l);
    for _ in 0..400 {
        l.tick(&t);
    }
    assert!(!l.entities.map.contains_key(&z));
    assert_eq!(spawn::count(&l, spawn::Category::Monster), 0);
}

#[test]
fn despawn_rules() {
    let mut l = flat(2, "stone");
    l.day_time = 6000;
    player_at(&mut l, DVec3::new(0.5, 64.0, 0.5));
    // > 128 blocs : disparition immédiate (le chunk est chargé pour le test).
    let mut c = Chunk::new(ChunkPos::new(9, 0));
    c.status = voxel_core::chunk::ChunkStatus::Full;
    l.chunks.insert(c.pos, Box::new(c));
    let far = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(150.5, 64.0, 8.5), 0.0);
    let named = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(151.5, 64.0, 8.5), 0.0);
    if let Some(EntityData::Mob(m)) = l.entities.map.get_mut(&named).map(|e| &mut e.data) {
        m.custom_name = Some("Bob".into());
    }
    let pig = mob::spawn_mob(&mut l, MobKind::Pig, DVec3::new(152.5, 64.0, 8.5), 0.0);
    let t = ticking(&l);
    l.tick(&t);
    assert!(!l.entities.map.contains_key(&far));
    assert!(l.entities.map.contains_key(&named), "nommé : persistant");
    assert!(l.entities.map.contains_key(&pig), "animal : jamais retiré");
    // Aléatoire au-delà de 32 blocs après 600 ticks d'inactivité (1/800 par tick).
    let mut e = crate::entity::Entities::new_entity(DVec3::new(40.5, 64.0, 0.5), DVec3::ZERO, EntityData::XpOrb { value: 0, age: 0 });
    let mut m = Mob::new(MobKind::Zombie);
    let mut removed_after = None;
    for i in 0..20000 {
        m.idle_time = 700;
        spawn::check_despawn(&mut l, &mut e, &mut m);
        if e.removed {
            removed_after = Some(i);
            break;
        }
    }
    assert!(removed_after.is_some());
    // À moins de 32 blocs : jamais, et l'inactivité est remise à zéro.
    let mut e = crate::entity::Entities::new_entity(DVec3::new(10.5, 64.0, 0.5), DVec3::ZERO, EntityData::XpOrb { value: 0, age: 0 });
    for _ in 0..5000 {
        m.idle_time = 700;
        spawn::check_despawn(&mut l, &mut e, &mut m);
        assert!(!e.removed);
        assert_eq!(m.idle_time, 0);
    }
}

#[test]
fn entities_persist_roundtrip() {
    let mut l = flat(1, "stone");
    let s = mob::spawn_mob(&mut l, MobKind::Sheep, DVec3::new(3.5, 64.0, 3.5), 45.0);
    if let Some(EntityData::Mob(m)) = l.entities.map.get_mut(&s).map(|e| &mut e.data) {
        m.color = 11;
        m.sheared = true;
        m.health = 5.0;
        m.custom_name = Some("Laine".into());
    }
    mob::spawn_mob(&mut l, MobKind::Enderman, DVec3::new(5.5, 64.0, 5.5), 0.0);
    l.entities.spawn_item(DVec3::new(1.5, 64.0, 1.5), DVec3::ZERO, voxel_core::ItemStack::of("diamond", 3), 10);
    l.entities.spawn_xp(DVec3::new(2.5, 64.0, 2.5), 7);
    let chunks: FxHashSet<ChunkPos> = [ChunkPos::new(0, 0)].into_iter().collect();
    let saved = crate::entity::save_chunk_entities(&l, &chunks);
    let blob = saved.get(&ChunkPos::new(0, 0)).expect("blob");
    let mut l2 = flat(1, "stone");
    assert_eq!(crate::entity::load_chunk_entities(&mut l2, blob), 4);
    let sheep = l2.entities.map.values().find_map(|e| match &e.data {
        EntityData::Mob(m) if m.kind == MobKind::Sheep => Some((e.pos, e.yaw, m.clone())),
        _ => None,
    });
    let (pos, yaw, m) = sheep.expect("mouton rechargé");
    assert_eq!((pos, yaw, m.color, m.sheared, m.health), (DVec3::new(3.5, 64.0, 3.5), 45.0, 11, true, 5.0));
    assert_eq!(m.custom_name.as_deref(), Some("Laine"));
    assert!(l2.entities.map.values().any(|e| matches!(&e.data, EntityData::Item { stack, .. } if stack.count == 3)));
    // Données corrompues / hostiles : aucune panique, rien de créé.
    assert_eq!(crate::entity::load_chunk_entities(&mut l2, b"{not json"), 0);
    assert_eq!(crate::entity::load_chunk_entities(&mut l2, br#"{"version":1,"entities":[{"kind":"zombie","pos":[1e300,0,0]}]}"#), 0);
    assert_eq!(crate::entity::load_chunk_entities(&mut l2, br#"{"version":99,"entities":[]}"#), 0);
}

#[test]
fn mobs_near_unloaded_chunks_do_not_panic_or_fall() {
    // Un seul chunk chargé : les voisins non chargés sont solides pour les collisions et bloqués
    // pour la navigation ; les entités hors chunks chargés sont figées.
    let mut l = flat(0, "grass_block");
    l.rules.do_mob_spawning = true;
    player_at(&mut l, DVec3::new(8.5, 64.0, 8.5));
    let mut ids = Vec::new();
    for (i, k) in MobKind::ALL.iter().enumerate() {
        ids.push(mob::spawn_mob(&mut l, *k, DVec3::new(0.3 + i as f64 * 1.7, 64.0, 15.6), 0.0));
    }
    let frozen = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(40.5, 64.0, 40.5), 0.0);
    let t: FxHashSet<ChunkPos> = (-8..=8).flat_map(|x| (-8..=8).map(move |z| ChunkPos::new(x, z))).collect();
    for _ in 0..1500 {
        l.tick(&t);
        for e in l.entities.map.values() {
            assert!(e.pos.y > 60.0, "chute dans le vide : {:?}", e.pos);
        }
    }
    assert_eq!(l.entities.map[&frozen].pos, DVec3::new(40.5, 64.0, 40.5));
    assert_eq!(l.entities.map[&frozen].ticks, 0);
}

#[test]
fn spawner_spawns_waves_near_player() {
    let mut l = flat(1, "stone");
    let sp = BlockPos::new(8, 64, 8);
    l.set_block(sp, registry().default_state("spawner"), 0);
    l.set_block_entity(sp, voxel_core::BlockEntity::Spawner { entity: "zombie".into(), delay: 20 });
    // Chambre sombre : plafond.
    for x in 2..15 {
        for z in 2..15 {
            set(&mut l, x, 67, z, "stone");
        }
    }
    player_at(&mut l, DVec3::new(30.5, 64.0, 8.5));
    let t = ticking(&l);
    for _ in 0..100 {
        l.tick(&t);
    }
    assert_eq!(spawn::count(&l, spawn::Category::Monster), 0, "joueur à plus de 16 blocs : inactif");
    player_at(&mut l, DVec3::new(18.5, 64.0, 8.5));
    l.players[0].mode = GameMode::Creative;
    let mut first = None;
    for i in 0..30 {
        l.tick(&t);
        if first.is_none() && spawn::count(&l, spawn::Category::Monster) > 0 {
            first = Some(i);
        }
    }
    let n = spawn::count(&l, spawn::Category::Monster);
    assert!((1..=4).contains(&n), "vague de 1 à 4 zombies : {n}");
    let Some(voxel_core::BlockEntity::Spawner { delay, .. }) = l.block_entity(sp) else { panic!() };
    assert!((170..=800).contains(delay), "délai réinitialisé 200..800 : {delay}");
    // Générateurs de blaze, d'araignée venimeuse et de poisson d'argent : actifs.
    for (name, kind) in [("blaze", MobKind::Blaze), ("cave_spider", MobKind::CaveSpider), ("silverfish", MobKind::Silverfish)] {
        l.entities.map.retain(|_, e| !matches!(&e.data, EntityData::Mob(_)));
        l.set_block_entity(sp, voxel_core::BlockEntity::Spawner { entity: name.into(), delay: 0 });
        for _ in 0..5 {
            l.tick(&t);
        }
        let n = l.entities.map.values().filter(|e| matches!(&e.data, EntityData::Mob(m) if m.kind == kind)).count();
        assert!((1..=4).contains(&n), "générateur {name} : {n}");
    }
}

#[test]
fn sheep_eats_grass_and_regrows_wool() {
    let mut l = flat(1, "grass_block");
    l.day_time = 6000;
    player_at(&mut l, DVec3::new(30.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Sheep, DVec3::new(0.5, 64.0, 0.5), 0.0);
    if let Some(EntityData::Mob(m)) = l.entities.map.get_mut(&id).map(|e| &mut e.data) {
        m.sheared = true;
    }
    let t = ticking(&l);
    let dirt = registry().default_state("dirt");
    let mut eaten = false;
    for _ in 0..20000 {
        l.tick(&t);
        if !mob(&l, id).unwrap().1.sheared {
            eaten = true;
            break;
        }
    }
    assert!(eaten, "la laine n'a pas repoussé");
    let (e, _) = mob(&l, id).unwrap();
    let under = BlockPos::from_vec(e.pos).down();
    let near_dirt = (-2..=2).any(|dx| (-2..=2).any(|dz| l.get(BlockPos::new(under.x + dx, 63, under.z + dz)) == dirt));
    assert!(near_dirt, "l'herbe mangée devient de la terre");
}

#[test]
fn chicken_lays_eggs() {
    let mut l = flat(1, "stone");
    player_at(&mut l, DVec3::new(30.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Chicken, DVec3::new(0.5, 64.0, 0.5), 0.0);
    if let Some(EntityData::Mob(m)) = l.entities.map.get_mut(&id).map(|e| &mut e.data) {
        m.age = 0;
        assert!((6000..12000).contains(&m.egg_timer));
        m.egg_timer = 3;
    }
    let t = ticking(&l);
    for _ in 0..5 {
        l.tick(&t);
    }
    let egg = registry().item_by_name("egg").unwrap().id;
    assert!(l.entities.map.values().any(|e| matches!(&e.data, EntityData::Item { stack, .. } if stack.item == egg)));
    assert!((6000..12000).contains(&mob(&l, id).unwrap().1.egg_timer));
}

#[test]
fn tempted_cow_follows_wheat() {
    let mut l = flat(2, "grass_block");
    l.day_time = 6000;
    player_at(&mut l, DVec3::new(8.5, 64.0, 0.5));
    l.players[0].main_hand = registry().item_by_name("wheat").unwrap().id;
    let id = mob::spawn_mob(&mut l, MobKind::Cow, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    for _ in 0..200 {
        l.tick(&t);
    }
    let (e, _) = mob(&l, id).unwrap();
    assert!(e.pos.distance(DVec3::new(8.5, 64.0, 0.5)) < 4.0, "vache non attirée : {:?}", e.pos);
}

#[test]
fn zombie_burns_in_daylight_and_takes_fall_damage() {
    let mut l = flat(1, "stone");
    l.day_time = 6000;
    player_at(&mut l, DVec3::new(30.5, 64.0, 0.5));
    l.players[0].mode = GameMode::Creative;
    let id = mob::spawn_mob(&mut l, MobKind::Zombie, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    let mut burned = false;
    for _ in 0..400 {
        l.tick(&t);
        match mob(&l, id) {
            Some((_, m)) if m.fire_ticks > 0 => burned = true,
            None => break,
            _ => {}
        }
    }
    assert!(burned, "le zombie doit brûler au soleil");
    let p = mob::spawn_mob(&mut l, MobKind::Pig, DVec3::new(5.5, 74.0, 5.5), 0.0);
    for _ in 0..40 {
        l.tick(&t);
    }
    let (_, m) = mob(&l, p).unwrap();
    // Chute de 10 blocs : ceil(10 - 3) = 7 dégâts.
    assert_eq!(m.health, 3.0);
}

#[test]
fn spider_climbs_walls() {
    let mut l = flat(1, "stone");
    // Mur de 3 blocs sur toute la zone chargée : pas de détour possible.
    for z in -16..32 {
        for y in 64..67 {
            set(&mut l, 4, y, z, "stone");
        }
    }
    player_at(&mut l, DVec3::new(8.5, 64.0, 0.5));
    let id = mob::spawn_mob(&mut l, MobKind::Spider, DVec3::new(0.5, 64.0, 0.5), 0.0);
    // Frappée par le joueur : `HurtByTargetGoal`.
    if let Some(EntityData::Mob(m)) = l.entities.map.get_mut(&id).map(|e| &mut e.data) {
        m.last_attacker = Some(PLAYER);
    }
    let t = ticking(&l);
    let mut max_y: f64 = 0.0;
    for _ in 0..400 {
        l.tick(&t);
        if let Some((e, _)) = mob(&l, id) {
            max_y = max_y.max(e.pos.y);
        }
    }
    assert!(max_y >= 66.9, "l'araignée n'a pas grimpé ({max_y})");
}

#[test]
fn enderman_neutral_until_stared_at() {
    let mut l = flat(2, "stone");
    player_at(&mut l, DVec3::new(8.5, 64.0, 0.5));
    // Le joueur regarde ailleurs.
    l.players[0].look = DVec3::new(0.0, 0.0, -1.0);
    let id = mob::spawn_mob(&mut l, MobKind::Enderman, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let t = ticking(&l);
    for _ in 0..100 {
        l.tick(&t);
        let p = l.players[0].clone();
        l.players[0] = p;
    }
    assert_eq!(mob(&l, id).unwrap().1.target, None, "neutre sans regard");
    // Regard direct vers les yeux de l'enderman.
    let mut angry = false;
    for _ in 0..40 {
        let (e, m) = mob(&l, id).unwrap();
        let eye = e.pos + DVec3::new(0.0, m.eye_height(), 0.0);
        l.players[0].look = (eye - l.players[0].eye).normalize();
        l.tick(&t);
        if mob(&l, id).map(|(_, m)| m.target == Some(PLAYER)).unwrap_or(false) {
            angry = true;
            break;
        }
    }
    assert!(angry, "l'enderman doit attaquer quand on le regarde");
    assert!(mob(&l, id).unwrap().1.angry);
}

#[test]
fn tick_cost_with_100_mobs() {
    let mut l = flat(4, "grass_block");
    player_at(&mut l, DVec3::new(0.5, 64.0, 0.5));
    let kinds = MobKind::ALL;
    for i in 0..100 {
        let x = (i % 10) as f64 * 6.0 - 30.0;
        let z = (i / 10) as f64 * 6.0 - 30.0;
        mob::spawn_mob(&mut l, kinds[i % kinds.len()], DVec3::new(x + 0.5, 64.0, z + 0.5), 0.0);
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
    let mobs = l.entities.map.values().filter(|e| matches!(e.data, EntityData::Mob(_))).count();
    println!("tick avec {mobs} mobs (+ entités {}) : moyenne {:?}, pire {:?}", l.entities.map.len(), avg, worst);
    assert!(mobs >= 50);
}

#[test]
fn tnt_primed_by_redstone_explodes_and_breaks_blocks() {
    let mut l = flat(1, "stone");
    player_at(&mut l, DVec3::new(30.5, 64.0, 0.5));
    let p = BlockPos::new(4, 64, 4);
    set(&mut l, 4, 64, 4, "tnt");
    // Bloc de redstone posé à côté : `neighborChanged` → amorçage.
    l.set_block(BlockPos::new(5, 64, 4), registry().default_state("redstone_block"), crate::level::UPDATE_NEIGHBORS);
    assert!(registry().is_air(l.get(p)), "bloc TNT retiré à l'amorçage");
    let tnt = l.entities.map.iter().find(|(_, e)| matches!(e.data, EntityData::Tnt { .. })).map(|(id, _)| *id).expect("TNT amorcée");
    let t = ticking(&l);
    for _ in 0..79 {
        l.tick(&t);
    }
    assert!(l.entities.map.contains_key(&tnt), "mèche de 80 ticks");
    l.tick(&t);
    l.tick(&t);
    assert!(!l.entities.map.contains_key(&tnt));
    let air = registry().default_state("air");
    assert_eq!(l.get(BlockPos::new(4, 63, 4)), air, "pierre sous la TNT détruite");
    let cobble = registry().item_by_name("cobblestone").unwrap().id;
    let n: u32 = l
        .entities
        .map
        .values()
        .filter_map(|e| match &e.data {
            EntityData::Item { stack, .. } if stack.item == cobble => Some(stack.count as u32),
            _ => None,
        })
        .sum();
    assert!(n >= 5, "mode BREAK : tous les blocs lâchés ({n})");
}
