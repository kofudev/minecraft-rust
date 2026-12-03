//! Tests du combat de l'End sur un vrai terrain généré (graine fixe) : île, cristaux, portail,
//! phases du dragon, soin, mort (portail, œuf, passerelle, XP), sauvegarde et passerelles.
use super::crystal::{spawn_cloud, spawn_crystal, spawn_fireball, CloudKind};
use super::dragon::{spawn_dragon, Ctx, Dragon, MAX_HEALTH, NEIGHBORS};
use super::fight::{gateway_pos, shuffled_gateways, DragonFight, FightSave};
use super::gateway::{teleport_step, Step};
use super::phase::{self, PhaseType};
use super::EndEntity;
use crate::entity::EntityData;
use crate::level::Level;
use crate::mob::{PlayerEffect, PlayerInfo, Src};
use crate::player::DamageCause;
use glam::DVec3;
use rustc_hash::FxHashSet;
use std::sync::OnceLock;
use voxel_core::BlockGetter;
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Dimension, GameMode};
use voxel_net::{EntityId, S2C};

const SEED: i64 = 20_201_216;

/// Chunks -8..8 de l'End générés une fois pour tous les tests.
fn origin_chunks() -> &'static Vec<Chunk> {
    static C: OnceLock<Vec<Chunk>> = OnceLock::new();
    C.get_or_init(|| {
        let g = voxel_world::generator_for(Dimension::End, SEED);
        DragonFight::origin_chunks().into_iter().map(|c| g.generate(c)).collect()
    })
}

fn end_level() -> Level {
    let mut l = Level::new(Dimension::End, SEED);
    for c in origin_chunks() {
        l.insert_chunk(Box::new(c.clone()));
    }
    l
}

fn load_chunks(l: &mut Level, cs: &[ChunkPos]) {
    let g = voxel_world::generator_for(Dimension::End, SEED);
    for c in cs {
        if !l.chunks.contains_key(c) {
            l.insert_chunk(Box::new(g.generate(*c)));
        }
    }
}

fn player(id: EntityId, pos: DVec3, mode: GameMode) -> PlayerInfo {
    PlayerInfo {
        id,
        pos,
        eye: pos + DVec3::new(0.0, 1.62, 0.0),
        look: DVec3::Z,
        mode,
        dead: false,
        sneaking: false,
        main_hand: 0,
        off_hand: 0,
        head: 0,
        gold_armor: false,
    }
}

/// `n` ticks ; renvoie les effets produits pour les joueurs.
fn run(l: &mut Level, n: u32) -> Vec<PlayerEffect> {
    let mut out = Vec::new();
    let ticking = FxHashSet::default();
    for _ in 0..n {
        l.tick(&ticking);
        out.append(&mut l.player_effects);
    }
    out
}

fn name_at(l: &Level, p: BlockPos) -> String {
    registry().block_of(l.get(p)).name.clone()
}

fn dragon(l: &Level) -> Option<(EntityId, &Dragon)> {
    l.entities.map.iter().find_map(|(id, e)| match &e.data {
        EntityData::End(EndEntity::Dragon(d)) if !e.removed => Some((*id, &**d)),
        _ => None,
    })
}

fn crystals(l: &Level) -> Vec<DVec3> {
    l.entities.map.values().filter(|e| !e.removed && matches!(&e.data, EntityData::End(EndEntity::Crystal(_)))).map(|e| e.pos).collect()
}

/// Niveau avec un joueur de survie sur la plateforme et le combat initialisé (25 ticks).
fn started_fight() -> Level {
    let mut l = end_level();
    l.players = vec![player(9001, DVec3::new(100.5, 50.0, 0.5), GameMode::Survival)];
    run(&mut l, 25);
    l
}

#[test]
fn spikes_by_seed_are_generated_with_cages_and_bedrock() {
    let l = end_level();
    let spikes = voxel_world::features::end::spikes(SEED);
    assert_eq!(spikes, voxel_world::features::end::spikes(SEED), "déterministe");
    assert_ne!(spikes, voxel_world::features::end::spikes(SEED + 1), "dépend de la graine");
    let mut heights: Vec<i32> = spikes.iter().map(|s| s.height).collect();
    heights.sort_unstable();
    assert_eq!(heights, (0..10).map(|k| 76 + 3 * k).collect::<Vec<_>>());
    for s in &spikes {
        // Colonne d'obsidienne jusqu'à h-1, bedrock au sommet, rayon 2 + k/3.
        assert_eq!(name_at(&l, BlockPos::new(s.x, s.height - 1, s.z)), "obsidian", "{s:?}");
        assert_eq!(name_at(&l, BlockPos::new(s.x, s.height, s.z)), "bedrock", "{s:?}");
        assert_eq!(name_at(&l, BlockPos::new(s.x + s.radius, s.height - 1, s.z)), "obsidian", "{s:?}");
        assert_ne!(name_at(&l, BlockPos::new(s.x + s.radius + 1, s.height - 1, s.z)), "obsidian", "{s:?}");
        let k = (s.height - 76) / 3;
        assert_eq!(s.radius, 2 + k / 3);
        assert_eq!(s.guarded, k == 1 || k == 2);
        let bars = name_at(&l, BlockPos::new(s.x + 2, s.height + 1, s.z));
        assert_eq!(bars == "iron_bars", s.guarded, "cage de barreaux {s:?}");
        if s.guarded {
            assert_eq!(name_at(&l, BlockPos::new(s.x, s.height + 3, s.z)), "iron_bars", "toit de la cage");
        }
    }
    assert_eq!(spikes.iter().filter(|s| s.guarded).count(), 2);
}

#[test]
fn first_load_places_crystals_podium_and_dragon() {
    let mut l = started_fight();
    let f = l.end_fight.as_ref().unwrap();
    assert_eq!(f.bar_players, vec![9001]);
    assert!(!f.dragon_killed && !f.previously_killed);
    // Un cristal au-dessus de chaque pilier, sur du bedrock, feu à sa position.
    let cs = crystals(&l);
    assert_eq!(cs.len(), 10);
    for s in &f.spikes {
        let at = DVec3::new(s.x as f64 + 0.5, (s.height + 1) as f64, s.z as f64 + 0.5);
        assert!(cs.iter().any(|c| c.distance(at) < 1e-6), "cristal sur {s:?}");
        assert_eq!(name_at(&l, BlockPos::new(s.x, s.height + 1, s.z)), "fire");
    }
    // Portail de sortie inactif : bedrock, sans bloc de portail, torches.
    let p = f.exit_portal.expect("portail de sortie");
    assert_eq!((p.x, p.z), (0, 0));
    for k in 0..4 {
        assert_eq!(name_at(&l, p.offset(0, k, 0)), "bedrock");
    }
    assert_eq!(name_at(&l, p.offset(2, 0, 0)), "bedrock");
    assert_eq!(name_at(&l, p.offset(-3, 0, 0)), "bedrock");
    assert_eq!(name_at(&l, p.offset(1, 0, 0)), "air");
    assert_eq!(name_at(&l, p.offset(1, 2, 0)), "wall_torch");
    assert_eq!(name_at(&l, p.offset(1, -1, 0)), "bedrock");
    // Dragon en (0, 128, 0), 200 PV, vol d'attente, 8 parties.
    let (_, d) = dragon(&l).expect("dragon");
    assert_eq!(d.health, MAX_HEALTH);
    assert_eq!(d.phase, PhaseType::HoldingPattern);
    let parts = l.entities.map.values().filter(|e| matches!(&e.data, EntityData::End(EndEntity::Part { .. }))).count();
    assert_eq!(parts, 8);
    // Comptage des cristaux après 100 ticks.
    run(&mut l, 100);
    assert_eq!(l.end_fight.as_ref().unwrap().alive_crystals, 10);
    // Barre de boss envoyée au joueur.
    let mut l2 = end_level();
    l2.players = vec![player(9001, DVec3::new(100.5, 50.0, 0.5), GameMode::Survival)];
    let fx = run(&mut l2, 25);
    assert!(fx.iter().any(|e| matches!(e, PlayerEffect::Message { target: 9001, msg: S2C::BossBar { remove: false, .. } })));
}

#[test]
fn path_nodes_and_astar() {
    let mut l = started_fight();
    let (id, _) = dragon(&l).unwrap();
    let mut e = l.entities.map.remove(&id).unwrap();
    let EntityData::End(EndEntity::Dragon(mut d)) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else {
        panic!()
    };
    d.init_path_points(&l, DVec3::new(0.0, 128.0, 0.0));
    let nodes = **d.nodes.as_ref().unwrap();
    // Cercles de rayon 60 (12), 40 (8) et 20 (4).
    for (i, n) in nodes.iter().enumerate() {
        let r = ((n[0] * n[0] + n[2] * n[2]) as f64).sqrt();
        let want = if i < 12 {
            60.0
        } else if i < 20 {
            40.0
        } else {
            20.0
        };
        assert!((r - want).abs() < 1.5, "nœud {i} : {r}");
        assert!(n[1] >= 10);
    }
    // Voisinage symétrique.
    for (a, na) in NEIGHBORS.iter().enumerate() {
        for (b, nb) in NEIGHBORS.iter().enumerate() {
            assert_eq!(na >> b & 1, nb >> a & 1, "{a} {b}");
        }
    }
    let p = d.find_path(0, 6, None, 10).expect("chemin");
    assert_eq!(p.points.first(), Some(&nodes[0]));
    assert_eq!(p.points.last(), Some(&nodes[6]));
    for w in p.points.windows(2) {
        let ia = nodes.iter().position(|n| *n == w[0]).unwrap();
        let ib = nodes.iter().position(|n| *n == w[1]).unwrap();
        assert!(NEIGHBORS[ia] & (1 << ib) != 0, "{ia} -> {ib} voisins");
    }
    // Sans cristaux : seuls les cercles intérieurs.
    assert!(d.nearest_node(DVec3::new(60.0, 70.0, 0.0), 0) >= 12);
    let inner = d.find_path(12, 20, Some([0, 70, 0]), 0).unwrap();
    assert!(inner.points.iter().take(inner.points.len() - 1).all(|n| nodes.iter().position(|m| m == n).unwrap() >= 12));
    assert_eq!(inner.points.last(), Some(&[0, 70, 0]));
    e.data = EntityData::End(EndEntity::Dragon(d));
    l.entities.map.insert(id, e);
}

/// Change la phase du dragon (`PhaseManager.setPhase`).
fn force_phase(l: &mut Level, p: PhaseType) {
    let (id, _) = dragon(l).unwrap();
    let mut e = l.entities.map.remove(&id).unwrap();
    let EntityData::End(EndEntity::Dragon(mut d)) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else {
        panic!()
    };
    {
        let mut c = Ctx { level: l, e: &mut e, d: &mut d, removed_clouds: Vec::new() };
        phase::set_phase(&mut c, p);
    }
    e.data = EntityData::End(EndEntity::Dragon(d));
    l.entities.map.insert(id, e);
}

fn phase_of(l: &Level) -> PhaseType {
    dragon(l).unwrap().1.phase
}

#[test]
fn landing_perching_breath_and_takeoff() {
    let mut l = started_fight();
    force_phase(&mut l, PhaseType::LandingApproach);
    let top = l.height_at(0, 0);
    // Joueur de survie au sol à 6 blocs du portail : vu par le dragon perché.
    l.players = vec![player(9001, DVec3::new(6.5, top as f64 - 4.0, 0.5), GameMode::Survival)];
    let ground = (top - 10..top + 4).rev().find(|y| name_at(&l, BlockPos::new(6, *y - 1, 0)) != "air").unwrap();
    l.players[0].pos.y = ground as f64;
    l.players[0].eye.y = ground as f64 + 1.62;
    let mut seen = vec![phase_of(&l)];
    let mut cloud_seen = false;
    let mut breath_hit = false;
    for _ in 0..6000 {
        let fx = run(&mut l, 1);
        let p = phase_of(&l);
        if seen.last() != Some(&p) {
            seen.push(p);
        }
        if let Some(c) = l.entities.map.values().find(|e| matches!(&e.data, EntityData::End(EndEntity::Cloud(_)))) {
            cloud_seen = true;
            // Le joueur se place dans le souffle.
            let cp = c.pos;
            l.players[0].pos = cp;
            l.players[0].eye = cp + DVec3::new(0.0, 1.62, 0.0);
        }
        breath_hit |=
            fx.iter().any(|e| matches!(e, PlayerEffect::Hurt { target: 9001, cause: DamageCause::Magic, amount, .. } if *amount == 3.0));
        if p == PhaseType::HoldingPattern && seen.contains(&PhaseType::Takeoff) {
            break;
        }
    }
    let idx = |p: PhaseType| seen.iter().position(|x| *x == p).unwrap_or_else(|| panic!("{p:?} absente de {seen:?}"));
    assert!(idx(PhaseType::LandingApproach) < idx(PhaseType::Landing));
    assert!(idx(PhaseType::Landing) < idx(PhaseType::SittingScanning));
    assert!(idx(PhaseType::SittingScanning) < idx(PhaseType::SittingAttacking));
    assert!(idx(PhaseType::SittingAttacking) < idx(PhaseType::SittingFlaming));
    assert!(seen.contains(&PhaseType::Takeoff), "{seen:?}");
    assert!(cloud_seen, "nuage de souffle");
    assert!(breath_hit, "dégâts instantanés du souffle (3)");
    // Le nuage a disparu avec la fin de la phase de souffle.
    assert!(!l.entities.map.values().any(|e| matches!(&e.data, EntityData::End(EndEntity::Cloud(c)) if c.radius == 5.0)));
}

#[test]
fn sitting_damage_over_a_quarter_triggers_takeoff_and_arrows_bounce() {
    let mut l = started_fight();
    force_phase(&mut l, PhaseType::SittingScanning);
    let (id, d) = dragon(&l).unwrap();
    let head = d.parts[0];
    let body = d.parts[2];
    let mut map = std::mem::take(&mut l.entities.map);
    // Flèche sur un dragon perché : aucun dégât.
    let arrow = Src::Arrow { shooter: Some(9001), from: None, by_player: true };
    assert!(!super::hurt(&mut l, &mut map, body, 20.0, arrow));
    // Coups au corps : ×¼ + min(dégâts, 1).
    assert!(super::hurt(&mut l, &mut map, body, 20.0, Src::Player { id: 9001, pos: DVec3::ZERO, looting: 0 }));
    let hp = |m: &rustc_hash::FxHashMap<EntityId, crate::entity::Entity>| match &m[&id].data {
        EntityData::End(EndEntity::Dragon(d)) => (d.health, d.phase),
        _ => panic!(),
    };
    assert_eq!(hp(&map).0, 200.0 - 6.0);
    // Tête : dégâts entiers (au-delà de l'invulnérabilité : seul l'excédent compte).
    assert!(super::hurt(&mut l, &mut map, head, 60.0, Src::Player { id: 9001, pos: DVec3::ZERO, looting: 0 }));
    assert_eq!(hp(&map).0, 200.0 - 60.0);
    assert_eq!(hp(&map).1, PhaseType::Takeoff, "plus de 50 PV perdus perché");
    l.entities.map = map;
}

#[test]
fn crystal_heals_and_its_destruction_hurts_the_dragon() {
    let mut l = started_fight();
    // Dragon placé près d'un cristal, blessé.
    let s = l.end_fight.as_ref().unwrap().spikes[0];
    let (id, _) = dragon(&l).unwrap();
    {
        let e = l.entities.map.get_mut(&id).unwrap();
        e.pos = DVec3::new(s.x as f64, s.height as f64 + 12.0, s.z as f64);
        if let EntityData::End(EndEntity::Dragon(d)) = &mut e.data {
            d.health = 100.0;
        }
    }
    force_phase(&mut l, PhaseType::Hover);
    let mut healed = 0.0;
    let mut beam = None;
    for _ in 0..200 {
        run(&mut l, 1);
        let (_, d) = dragon(&l).unwrap();
        healed = d.health - 100.0;
        beam = beam.or(d.closest_crystal);
    }
    let cid = beam.expect("cristal de soin");
    assert!(healed >= 10.0, "soin de 1 PV / 10 ticks : {healed}");
    // Le joueur détruit le cristal qui soigne : explosion (6) et 10 dégâts d'explosion à la tête.
    let before = dragon(&l).unwrap().1.health;
    let cpos = l.entities.map[&cid].pos;
    assert!(super::player_attack(&mut l, cid, 1.0, 9001, DVec3::new(100.5, 50.0, 0.5)));
    assert!(!l.entities.map.contains_key(&cid), "cristal retiré");
    let (_, d) = dragon(&l).unwrap();
    assert!(d.health <= before - 10.0 + 1e-3, "{} -> {}", before, d.health);
    assert!(name_at(&l, BlockPos::from_vec(cpos)) == "air" || name_at(&l, BlockPos::from_vec(cpos)) == "fire");
    assert_eq!(l.end_fight.as_ref().unwrap().alive_crystals, 9);
    // Phase d'attente (pas en vol stationnaire) : le dragon part mitrailler le joueur.
    force_phase(&mut l, PhaseType::HoldingPattern);
    let cid2 = crystals(&l).len();
    assert_eq!(cid2, 9);
    let other = l.entities.map.iter().find(|(_, e)| matches!(&e.data, EntityData::End(EndEntity::Crystal(_)))).map(|(i, _)| *i).unwrap();
    super::player_attack(&mut l, other, 1.0, 9001, DVec3::new(100.5, 50.0, 0.5));
    assert_eq!(phase_of(&l), PhaseType::StrafePlayer);
}

#[test]
fn fireball_makes_growing_breath_cloud() {
    let mut l = started_fight();
    let (id, _) = dragon(&l).unwrap();
    let top = l.height_at(20, 10);
    spawn_fireball(&mut l, DVec3::new(20.5, top as f64 + 10.0, 10.5), DVec3::new(0.0, -1.0, 0.0), id);
    let mut radius = Vec::new();
    for _ in 0..80 {
        run(&mut l, 1);
        if let Some(EntityData::End(EndEntity::Cloud(c))) =
            l.entities.map.values().map(|e| &e.data).find(|d| matches!(d, EntityData::End(EndEntity::Cloud(_))))
        {
            radius.push(c.radius);
        }
    }
    assert!(!radius.is_empty(), "nuage créé à l'impact");
    assert_eq!(radius[0], 3.0);
    assert!(radius.last().unwrap() > &3.0, "le nuage grandit (3 → 7 en 600 ticks)");
    // Dégâts instantanés II : 6 par application.
    let top = l.height_at(-20, -10);
    let cid = spawn_cloud(&mut l, DVec3::new(-19.5, top as f64, -9.5), CloudKind::Fireball, Some(id));
    let cp = l.entities.map[&cid].pos;
    l.players = vec![player(9001, cp, GameMode::Survival)];
    let fx = run(&mut l, 40);
    assert!(fx.iter().any(|e| matches!(e, PlayerEffect::Hurt { target: 9001, cause: DamageCause::Magic, amount, .. } if *amount == 6.0)));
}

/// Tue le dragon (coup du joueur) et laisse se dérouler la mort ; renvoie l'XP produite.
fn kill_dragon(l: &mut Level) -> u32 {
    let (id, d) = dragon(l).unwrap();
    let head = d.parts[0];
    let _ = id;
    let mut map = std::mem::take(&mut l.entities.map);
    assert!(super::hurt(l, &mut map, head, 1000.0, Src::Player { id: 9001, pos: DVec3::ZERO, looting: 0 }));
    l.entities.map = map;
    assert_eq!(phase_of(l), PhaseType::Dying);
    for _ in 0..4000 {
        run(l, 1);
        if dragon(l).is_none() {
            break;
        }
    }
    assert!(dragon(l).is_none(), "dragon retiré après l'animation de mort");
    l.entities.map.values().filter_map(|e| if let EntityData::XpOrb { value, .. } = e.data { Some(value as u32) } else { None }).sum()
}

#[test]
fn death_opens_portal_places_egg_gateway_and_saves() {
    let mut l = started_fight();
    let next_gateway = *shuffled_gateways(SEED).last().unwrap();
    let xp = kill_dragon(&mut l);
    assert_eq!(xp, 12000, "premier dragon : 12 000 XP");
    let f = l.end_fight.as_ref().unwrap();
    assert!(f.dragon_killed && f.previously_killed);
    let p = f.exit_portal.unwrap();
    // Portail de sortie activé.
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (-2, -1), (1, -2)] {
        assert_eq!(name_at(&l, p.offset(dx, 0, dz)), "end_portal", "{dx},{dz}");
    }
    // Œuf au sommet du pilier central.
    assert_eq!(name_at(&l, p.offset(0, 4, 0)), "dragon_egg");
    // Passerelle à 96 blocs, y = 75, entourée de bedrock.
    let g = gateway_pos(next_gateway);
    assert_eq!(g.y, 75);
    let r = ((g.x * g.x + g.z * g.z) as f64).sqrt();
    assert!((94.0..=97.0).contains(&r), "{g:?}");
    assert_eq!(name_at(&l, g), "end_gateway");
    assert_eq!(name_at(&l, g.offset(0, 2, 0)), "bedrock");
    assert_eq!(name_at(&l, g.offset(1, 1, 0)), "bedrock");
    assert_eq!(f.gateways.len(), 19);
    // Sauvegarde JSON et rechargement.
    let save = f.to_save();
    let json = serde_json::to_string(&save).unwrap();
    let back: FightSave = serde_json::from_str(&json).unwrap();
    assert_eq!(back, save);
    let mut g2 = DragonFight::from_save(SEED, &back);
    assert!(g2.dragon_killed && g2.previously_killed && g2.exit_portal == Some(p) && g2.gateways == f.gateways);
    // Nouvelle session : la recherche héritée voit le portail actif, pas de nouveau dragon.
    let mut l2 = Level::new(Dimension::End, SEED);
    for c in l.chunks.values() {
        l2.insert_chunk(c.clone());
    }
    g2.bar_players.clear();
    l2.end_fight = Some(Box::new(g2));
    l2.players = vec![player(9001, DVec3::new(100.5, 50.0, 0.5), GameMode::Survival)];
    run(&mut l2, 30);
    assert!(dragon(&l2).is_none());
    let f2 = l2.end_fight.as_ref().unwrap();
    assert!(f2.previously_killed && f2.dragon_killed);
    // Deuxième dragon (réapparition hors cristaux) : 500 XP et pas de second œuf.
    l2.set_block(p.offset(0, 4, 0), voxel_core::registry::AIR, 0);
    let id = spawn_dragon(&mut l2, DVec3::new(0.0, 100.0, 0.0), 0.0, PhaseType::HoldingPattern);
    let uuid = match &l2.entities.map[&id].data {
        EntityData::End(EndEntity::Dragon(d)) => d.uuid,
        _ => panic!(),
    };
    l2.end_fight.as_mut().unwrap().dragon_uuid = Some(uuid);
    l2.entities.map.retain(|_, e| !matches!(e.data, EntityData::XpOrb { .. }));
    let xp2 = kill_dragon(&mut l2);
    assert_eq!(xp2, 500);
    assert_eq!(name_at(&l2, p.offset(0, 4, 0)), "air", "œuf déjà placé une fois");
    assert_eq!(l2.end_fight.as_ref().unwrap().gateways.len(), 18, "nouvelle passerelle");
}

#[test]
fn gateway_teleports_to_outer_islands_and_back() {
    let mut l = started_fight();
    kill_dragon(&mut l);
    let g = gateway_pos(*shuffled_gateways(SEED).last().unwrap());
    let mut arrive = None;
    for _ in 0..20 {
        match teleport_step(&mut l, g) {
            Step::Wait(cs) => load_chunks(&mut l, &cs),
            Step::Done(p) => {
                arrive = p;
                break;
            }
        }
    }
    let to = arrive.expect("arrivée");
    let d = (to.x * to.x + to.z * to.z).sqrt();
    assert!(d > 700.0, "îles extérieures : {to:?}");
    // Même direction que la passerelle.
    assert!(to.x * g.x as f64 + to.z * g.z as f64 > 0.0);
    let data = l.end_fight.as_ref().unwrap().gateway_data.get(&g).cloned().unwrap();
    let e = data.exit.unwrap();
    let exit = BlockPos::new(e[0], e[1], e[2]);
    assert_eq!(name_at(&l, exit), "end_gateway", "passerelle de sortie créée");
    let back = l.end_fight.as_ref().unwrap().gateway_data.get(&exit).cloned().unwrap();
    assert_eq!(back.exit, Some([g.x, g.y, g.z]));
    assert!(!back.exact);
    // Arrivée au-dessus d'un bloc solide, à proximité de la sortie.
    assert!((to.y - exit.y as f64).abs() < 40.0);
    assert!(!registry().collision_shape(l.get(BlockPos::from_vec(to).down())).is_empty());
    // En recharge (40 ticks) puis retour vers la passerelle principale.
    assert_eq!(teleport_step(&mut l, g), Step::Done(None));
    run(&mut l, 41);
    let mut ret = None;
    for _ in 0..10 {
        match teleport_step(&mut l, exit) {
            Step::Wait(cs) => load_chunks(&mut l, &cs),
            Step::Done(p) => {
                ret = p;
                break;
            }
        }
    }
    let ret = ret.expect("retour");
    // `findHighestBlock(sortie + 2, 5)` : colonne voisine la plus haute (hors bedrock), +1.
    assert!((ret.x - g.x as f64 - 0.5).abs() <= 5.0 && (ret.z - g.z as f64 - 0.5).abs() <= 5.0, "{ret:?}");
}

#[test]
fn generated_gateway_goes_to_main_island_and_chorus_fruit_teleports() {
    let mut l = end_level();
    // Passerelle sans données (générée dans les hautes terres) : sortie exacte (100, 50, 0).
    let p = BlockPos::new(20, 90, 20);
    super::fight::place_gateway(&mut l, p);
    assert_eq!(teleport_step(&mut l, p), Step::Done(Some(DVec3::new(100.5, 50.0, 0.5))));
    // Fruit de chorus : arrivée à ±8 blocs, sur un bloc solide.
    let top = l.height_at(10, 10);
    let from = DVec3::new(10.5, top as f64, 10.5);
    let mut ok = 0;
    for _ in 0..20 {
        if let Some(to) = super::gateway::chorus_teleport(&mut l, from, 0.6, 1.8) {
            assert!((to.x - from.x).abs() <= 8.0 && (to.z - from.z).abs() <= 8.0);
            assert!(!registry().collision_shape(l.get(BlockPos::from_vec(to).down())).is_empty());
            ok += 1;
        }
    }
    assert!(ok > 10);
}

#[test]
fn crystal_and_dragon_survive_save_and_reload() {
    let mut l = started_fight();
    spawn_crystal(&mut l, DVec3::new(5.5, 80.0, 5.5), false);
    let chunks: FxHashSet<ChunkPos> = l.chunks.keys().copied().collect();
    let saved = crate::entity::save_chunk_entities(&l, &chunks);
    let mut l2 = Level::new(Dimension::End, SEED);
    for data in saved.values() {
        crate::entity::load_chunk_entities(&mut l2, data);
    }
    assert_eq!(crystals(&l2).len(), 11);
    assert!(l2.entities.map.values().any(|e| matches!(&e.data, EntityData::End(EndEntity::Crystal(c)) if !c.show_bottom)));
    let (_, d) = dragon(&l).unwrap();
    let (uuid, hp) = (d.uuid, d.health);
    let (_, d2) = dragon(&l2).expect("dragon rechargé");
    assert_eq!((d2.uuid, d2.health), (uuid, hp));
    // Parties recréées, non sauvegardées.
    assert_eq!(l2.entities.map.values().filter(|e| matches!(&e.data, EntityData::End(EndEntity::Part { .. }))).count(), 8);
}
