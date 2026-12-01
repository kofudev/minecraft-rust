//! Apparition et disparition des mobs (`WorldEntitySpawner` / `MobEntity.checkDespawn` 1.16.5) :
//! cycles naturels par chunk (monstres chaque tick, créatures tous les 400 ticks), plafonds
//! `cap × chunks / 289`, règles de placement et de lumière, apparition à la génération, despawn,
//! générateurs de monstres (`AbstractSpawner`).
use crate::block_info::{info, Kind};
use crate::entity::{Entity, EntityData};
use crate::level::Level;
use crate::mob::{brightness, Mob, MobKind};
use glam::DVec3;
use rustc_hash::FxHashSet;
use voxel_core::{registry, BlockEntity, BlockGetter, BlockPos, ChunkPos, Difficulty, Direction, GameMode};
use voxel_net::{ParticleKind, S2C};

/// État par niveau.
#[derive(Clone, Debug)]
pub struct MobWorldState {
    /// Nœuds A* restants pour ce tick.
    pub nav_budget: u32,
    /// Point d'apparition du monde (pas d'apparition naturelle à moins de 24 blocs).
    pub world_spawn: BlockPos,
    /// `spawn-animals` / `spawn-monsters` (propriétés serveur).
    pub spawn_animals: bool,
    pub spawn_monsters: bool,
    /// Nombre de chunks d'apparition au dernier cycle (diagnostic).
    pub spawn_chunks: usize,
}

impl Default for MobWorldState {
    fn default() -> Self {
        Self {
            nav_budget: crate::ai::nav::NODES_PER_TICK,
            world_spawn: BlockPos::new(0, 64, 0),
            spawn_animals: true,
            spawn_monsters: true,
            spawn_chunks: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Monster,
    Creature,
}

impl Category {
    /// `EntityClassification.maxNumberOfCreature`.
    pub fn cap(self) -> usize {
        match self {
            Category::Monster => 70,
            Category::Creature => 10,
        }
    }
}

/// Entrée de liste d'apparition (`MobSpawnInfo.Spawners`) : nom, poids, min, max.
type E = (&'static str, i32, i32, i32);

const PASSIVE: [E; 4] = [("sheep", 12, 4, 4), ("pig", 10, 4, 4), ("chicken", 10, 4, 4), ("cow", 8, 4, 4)];

/// `DefaultBiomeFeatures.withHostileMobs(builder, zombie, villager, skeleton)`.
fn hostiles(zombie: i32, zv: i32, skeleton: i32) -> Vec<E> {
    vec![
        ("spider", 100, 4, 4),
        ("zombie", zombie, 4, 4),
        ("zombie_villager", zv, 1, 1),
        ("skeleton", skeleton, 4, 4),
        ("creeper", 100, 4, 4),
        ("slime", 100, 4, 4),
        ("enderman", 10, 1, 4),
        ("witch", 5, 1, 1),
    ]
}

/// Listes d'apparition 1.16.5 par biome (`BiomeMaker`). Les types non implémentés gardent leur
/// poids (le tirage n'engendre alors rien) pour conserver les fréquences relatives vanilla.
pub fn spawners(biome: &str, category: &str, cat: Category) -> Vec<E> {
    match cat {
        Category::Creature => {
            let mut v = PASSIVE.to_vec();
            match category {
                "plains" => v.extend([("horse", 5, 2, 6), ("donkey", 1, 1, 3)]),
                "forest" => {
                    if biome == "flower_forest" {
                        v.push(("rabbit", 4, 2, 3));
                    } else if biome.starts_with("forest") || biome == "wooded_hills" {
                        v.push(("wolf", 5, 4, 4));
                    }
                }
                "taiga" => v.extend([("wolf", 8, 4, 4), ("rabbit", 4, 2, 3), ("fox", 8, 2, 4)]),
                "extreme_hills" => v.push(("llama", 5, 4, 6)),
                "jungle" => v.extend([("parrot", 40, 1, 2), ("panda", 1, 1, 2), ("chicken", 10, 4, 4), ("ocelot", 2, 1, 3)]),
                "savanna" => v.extend([("horse", 1, 2, 6), ("donkey", 1, 1, 1)]),
                "swamp" => {}
                "desert" => v = vec![("rabbit", 4, 2, 3)],
                "icy" => v = vec![("rabbit", 10, 2, 3), ("polar_bear", 1, 1, 2)],
                "mushroom" => v = vec![("mooshroom", 8, 4, 8)],
                "beach" => v = if biome == "beach" { vec![("turtle", 5, 2, 5)] } else { vec![] },
                _ => v = vec![],
            }
            v
        }
        Category::Monster => match category {
            "desert" => {
                let mut v = hostiles(19, 1, 100);
                v.push(("husk", 80, 4, 4));
                v
            }
            "icy" => {
                let mut v = hostiles(95, 5, 20);
                v.push(("stray", 80, 4, 4));
                v
            }
            "swamp" => {
                let mut v = hostiles(95, 5, 100);
                v.push(("slime", 1, 1, 1));
                v
            }
            "ocean" | "river" => {
                let mut v = hostiles(95, 5, 100);
                v.push(("drowned", 100, 1, 1));
                v
            }
            "mushroom" | "none" => vec![],
            "the_end" => vec![("enderman", 10, 4, 4)],
            "nether" => match biome {
                "soul_sand_valley" => vec![("skeleton", 20, 5, 5), ("ghast", 50, 4, 4), ("enderman", 1, 4, 4)],
                "crimson_forest" => vec![("zombified_piglin", 1, 2, 4), ("hoglin", 9, 3, 4), ("piglin", 5, 3, 4)],
                "warped_forest" => vec![("enderman", 1, 4, 4)],
                "basalt_deltas" => vec![("ghast", 40, 1, 1), ("magma_cube", 100, 2, 5)],
                _ => vec![
                    ("ghast", 50, 4, 4),
                    ("zombified_piglin", 100, 4, 4),
                    ("magma_cube", 2, 4, 4),
                    ("enderman", 1, 4, 4),
                    ("piglin", 15, 4, 4),
                ],
            },
            _ => hostiles(95, 5, 100),
        },
    }
}

fn biome_at(level: &Level, p: BlockPos) -> Option<(&'static str, &'static str)> {
    let c = level.chunks.get(&p.chunk())?;
    let (lx, _, lz) = p.local();
    let id = c.biome(lx, p.y.clamp(0, 255), lz);
    let b = registry().biome(id)?;
    Some((b.name.as_str(), b.category.as_str()))
}

fn pick(level: &mut Level, list: &[E]) -> Option<E> {
    let total: i32 = list.iter().map(|e| e.1).sum();
    if total <= 0 {
        return None;
    }
    let mut r = level.rng.next_int(total);
    for e in list {
        r -= e.1;
        if r < 0 {
            return Some(*e);
        }
    }
    None
}

// ------------------------------------------------------------------ règles de placement

fn is_normal_cube(s: voxel_core::BlockStateId) -> bool {
    registry().has_flag(s, voxel_core::registry::flags::FULL_CUBE) && registry().has_flag(s, voxel_core::registry::flags::OPAQUE)
}

/// `AbstractBlock.canEntitySpawn` (bloc sous le mob).
fn can_spawn_on(level: &Level, below: BlockPos) -> bool {
    let s = level.get(below);
    let r = registry();
    let n = r.block_of(s).name.as_str();
    if matches!(n, "bedrock" | "barrier" | "magma_block" | "ice") || n.ends_with("glass") || info(s).kind == Kind::Leaves {
        return false;
    }
    crate::blocks::face_full(s, Direction::Up) && r.light_emission(s) < 14
}

/// `WorldEntitySpawner.isSpawnableSpace`.
fn spawnable_space(level: &Level, p: BlockPos) -> bool {
    let s = level.get(p);
    let r = registry();
    if r.has_flag(s, voxel_core::registry::flags::FULL_CUBE) || r.has_flag(s, voxel_core::registry::flags::FLUID) {
        return false;
    }
    let n = r.block_of(s).name.as_str();
    !matches!(
        info(s).kind,
        Kind::Rail | Kind::Button { .. } | Kind::Lever | Kind::PressurePlate | Kind::RedstoneWire | Kind::Fire | Kind::Lava | Kind::Cactus
    ) && !matches!(n, "redstone_torch" | "redstone_wall_torch" | "wither_rose" | "sweet_berry_bush" | "campfire" | "soul_campfire")
}

/// `isValidLightLevel` (1.16.5) : ciel ≤ random(32) puis lumière ≤ random(8).
fn valid_monster_light(level: &mut Level, p: BlockPos) -> bool {
    let Some(c) = level.chunks.get(&p.chunk()) else { return false };
    let (x, y, z) = p.local();
    let sky = if level.dimension.has_skylight() && (0..256).contains(&y) { c.sky_light(x, y, z) } else { 0 };
    if sky as i32 > level.rng.next_int(32) {
        return false;
    }
    let dark = crate::blocks::sky_darken(level.day_time, level.raining);
    let l = level.light_at(p, dark) as i32;
    l <= level.rng.next_int(8)
}

/// Prédicats d'apparition (`EntitySpawnPlacementRegistry` + `canSpawn` + `isNotColliding`).
pub fn can_spawn_at(level: &mut Level, kind: MobKind, p: BlockPos, gen: bool) -> bool {
    if !level.is_loaded(p) || !(1..255).contains(&p.y) {
        return false;
    }
    let below = p.down();
    if !can_spawn_on(level, below) || !spawnable_space(level, p) || !spawnable_space(level, p.up()) {
        return false;
    }
    if kind.hostile() {
        if level.difficulty == Difficulty::Peaceful || (!gen && !valid_monster_light(level, p)) {
            return false;
        }
        // `MonsterEntity.getBlockPathWeight` ≥ 0.
        if 0.5 - brightness(level, p) < 0.0 {
            return false;
        }
    } else {
        // `AnimalEntity.canAnimalSpawn` : herbe dessous et lumière brute > 8.
        if registry().block_of(level.get(below)).name != "grass_block" {
            return false;
        }
        let Some(c) = level.chunks.get(&p.chunk()) else { return false };
        let (x, y, z) = p.local();
        if c.sky_light(x, y, z).max(c.block_light(x, y, z)) <= 8 {
            return false;
        }
    }
    let m = Mob::new(kind);
    let bb = m.aabb(DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5));
    crate::physics::no_collision(level, &bb) && crate::mob::fluid_depth(level, &bb, crate::physics::FluidKind::Water).0 <= 0.0
}

// ------------------------------------------------------------------ cycle naturel

fn counted(m: &Mob) -> bool {
    !(m.persistent || m.custom_name.is_some())
}

/// Nombre de mobs (non persistants) par catégorie.
pub fn count(level: &Level, cat: Category) -> usize {
    level
        .entities
        .map
        .values()
        .filter(|e| !e.removed)
        .filter(|e| matches!(&e.data, EntityData::Mob(m) if counted(m) && m.kind.hostile() == (cat == Category::Monster)))
        .count()
}

fn closest_player_dist_sq(level: &Level, p: DVec3) -> Option<f64> {
    level.players.iter().filter(|pl| pl.mode != GameMode::Spectator).map(|pl| pl.pos.distance_squared(p)).min_by(|a, b| a.total_cmp(b))
}

/// Début de tick : budget de navigation, effets non réclamés, apparitions, générateurs.
pub fn tick(level: &mut Level, ticking: &FxHashSet<ChunkPos>) {
    level.mobs.nav_budget = crate::ai::nav::NODES_PER_TICK;
    level.player_effects.clear();
    tick_spawners(level, ticking);
    if !level.rules.do_mob_spawning || level.players.is_empty() {
        return;
    }
    let hostile = level.difficulty != Difficulty::Peaceful && level.mobs.spawn_monsters;
    let animals = level.mobs.spawn_animals && level.time.is_multiple_of(400);
    let mut chunks: Vec<ChunkPos> = ticking
        .iter()
        .copied()
        .filter(|c| level.chunks.contains_key(c))
        .filter(|c| {
            let center = DVec3::new(c.x as f64 * 16.0 + 8.0, 0.0, c.z as f64 * 16.0 + 8.0);
            level.players.iter().any(|p| {
                p.mode != GameMode::Spectator && {
                    let d = DVec3::new(p.pos.x, 0.0, p.pos.z);
                    d.distance_squared(center) < 16384.0
                }
            })
        })
        .collect();
    chunks.sort();
    level.mobs.spawn_chunks = chunks.len();
    if !hostile && !animals {
        return;
    }
    let n = chunks.len();
    let mut cm = count(level, Category::Monster);
    let mut cc = count(level, Category::Creature);
    for cp in chunks {
        if hostile && cm < Category::Monster.cap() * n / 289 {
            cm += spawn_category(level, cp, Category::Monster);
        }
        if animals && cc < Category::Creature.cap() * n / 289 {
            cc += spawn_category(level, cp, Category::Creature);
        }
    }
}

/// `func_234967_a_` + `func_234966_a_` : un essai de groupe dans un chunk ; renvoie le nombre créé.
pub fn spawn_category(level: &mut Level, cp: ChunkPos, cat: Category) -> usize {
    let x = cp.x * 16 + level.rng.next_int(16);
    let z = cp.z * 16 + level.rng.next_int(16);
    let top = level.height_at(x, z) + 1;
    let y = level.rng.next_int(top + 1);
    if y < 1 {
        return 0;
    }
    let base = BlockPos::new(x, y, z);
    if is_normal_cube(level.get(base)) {
        return 0;
    }
    let mut total = 0;
    for _ in 0..3 {
        let (mut l, mut i1) = (x, z);
        let mut chosen: Option<E> = None;
        let mut k1 = (level.rng.next_f32() * 4.0).ceil() as i32;
        let mut i2 = 0;
        while i2 < k1 {
            i2 += 1;
            l += level.rng.next_int(6) - level.rng.next_int(6);
            i1 += level.rng.next_int(6) - level.rng.next_int(6);
            let p = BlockPos::new(l, y, i1);
            let c = DVec3::new(l as f64 + 0.5, y as f64, i1 as f64 + 0.5);
            let Some(d2) = closest_player_dist_sq(level, c) else { continue };
            let ws = level.mobs.world_spawn;
            let near_spawn = DVec3::new(ws.x as f64 + 0.5, ws.y as f64, ws.z as f64 + 0.5).distance_squared(c) < 576.0;
            if d2 <= 576.0 || near_spawn || !level.is_loaded(p) {
                continue;
            }
            if chosen.is_none() {
                let Some((bn, bc)) = biome_at(level, p) else { break };
                let list = spawners(bn, bc, cat);
                let Some(e) = pick(level, &list) else { break };
                k1 = e.2 + level.rng.next_int(1 + e.3 - e.2);
                chosen = Some(e);
            }
            let e = chosen.unwrap();
            let Some(kind) = MobKind::from_name(e.0) else { continue };
            // Hors de la distance de disparition instantanée : refusé.
            if d2 > 16384.0 || !can_spawn_at(level, kind, p, false) {
                continue;
            }
            let yaw = level.rng.next_f32() * 360.0;
            let m = crate::mob::new_mob(level, kind, total as u32);
            crate::mob::spawn_with(level, m, c, yaw);
            total += 1;
            if total >= 4 {
                return total;
            }
        }
    }
    total
}

/// Sommet solide ou liquide hors feuilles (`getTopSolidOrLiquidBlock`, MOTION_BLOCKING_NO_LEAVES).
fn top_no_leaves(level: &Level, x: i32, z: i32) -> i32 {
    let mut y = level.height_at(x, z);
    while y > 0 {
        let s = level.get(BlockPos::new(x, y - 1, z));
        let solid = !registry().collision_shape(s).is_empty() || registry().has_flag(s, voxel_core::registry::flags::FLUID);
        if solid && info(s).kind != Kind::Leaves {
            break;
        }
        y -= 1;
    }
    y
}

/// `performWorldGenSpawning` : groupes de créatures à la génération d'un chunk neuf.
pub fn populate_chunk(level: &mut Level, cp: ChunkPos) -> usize {
    if !level.chunks.contains_key(&cp) || !level.mobs.spawn_animals {
        return 0;
    }
    let center = cp.block(8, 64, 8);
    let Some((bn, bc)) = biome_at(level, center) else { return 0 };
    let list = spawners(bn, bc, Category::Creature);
    if list.is_empty() {
        return 0;
    }
    // `creatureSpawnProbability` : 0.1 (0.07 pour les biomes glacés).
    let prob = if bc == "icy" { 0.07 } else { 0.1 };
    let (i, j) = (cp.x * 16, cp.z * 16);
    let mut spawned = 0;
    while level.rng.next_f32() < prob {
        let Some(e) = pick(level, &list) else { break };
        let k = e.2 + level.rng.next_int(1 + e.3 - e.2);
        let mut l = i + level.rng.next_int(16);
        let mut i1 = j + level.rng.next_int(16);
        let (j1, k1) = (l, i1);
        let kind = MobKind::from_name(e.0);
        let mut index = 0;
        for _ in 0..k {
            let mut ok = false;
            let mut tries = 0;
            while !ok && tries < 4 {
                tries += 1;
                let y = top_no_leaves(level, l, i1);
                if let Some(kind) = kind {
                    let w = Mob::new(kind).size().0;
                    let d0 = (l as f64).clamp(i as f64 + w, i as f64 + 16.0 - w);
                    let d1 = (i1 as f64).clamp(j as f64 + w, j as f64 + 16.0 - w);
                    let p = BlockPos::new(d0.floor() as i32, y, d1.floor() as i32);
                    if can_spawn_at(level, kind, p, true) {
                        let yaw = level.rng.next_f32() * 360.0;
                        let m = crate::mob::new_mob(level, kind, index);
                        crate::mob::spawn_with(level, m, DVec3::new(d0, y as f64, d1), yaw);
                        index += 1;
                        spawned += 1;
                        ok = true;
                    }
                }
                l += level.rng.next_int(5) - level.rng.next_int(5);
                i1 += level.rng.next_int(5) - level.rng.next_int(5);
                while l < i || l >= i + 16 || i1 < j || i1 >= j + 16 {
                    l = j1 + level.rng.next_int(5) - level.rng.next_int(5);
                    i1 = k1 + level.rng.next_int(5) - level.rng.next_int(5);
                }
            }
        }
    }
    spawned
}

// ------------------------------------------------------------------ disparition

/// `MobEntity.checkDespawn`.
pub fn check_despawn(level: &mut Level, e: &mut Entity, m: &mut Mob) {
    if level.difficulty == Difficulty::Peaceful && m.kind.hostile() {
        e.removed = true;
        return;
    }
    if !m.can_despawn() {
        m.idle_time = 0;
        return;
    }
    let Some(d) = closest_player_dist_sq(level, e.pos) else { return };
    if d > 128.0 * 128.0 {
        e.removed = true;
        return;
    }
    if m.idle_time > 600 && level.rng.next_int(800) == 0 && d > 32.0 * 32.0 {
        e.removed = true;
    } else if d < 32.0 * 32.0 {
        m.idle_time = 0;
    }
}

// ------------------------------------------------------------------ générateurs de monstres

/// `AbstractSpawner.tick` pour les générateurs des chunks actifs (types implémentés seulement).
pub fn tick_spawners(level: &mut Level, ticking: &FxHashSet<ChunkPos>) {
    let mut list: Vec<(BlockPos, String, i16)> = Vec::new();
    for cp in ticking {
        if let Some(c) = level.chunks.get(cp) {
            for (p, be) in &c.block_entities {
                if let BlockEntity::Spawner { entity, delay } = be {
                    list.push((*p, entity.clone(), *delay));
                }
            }
        }
    }
    if list.is_empty() {
        return;
    }
    list.sort_by_key(|x| x.0);
    for (pos, name, delay) in list {
        let Some(kind) = MobKind::from_name(&name) else { continue };
        // Joueur (non spectateur) à moins de 16 blocs.
        let center = pos.center();
        if !level.players.iter().any(|p| p.mode != GameMode::Spectator && p.pos.distance_squared(center) < 256.0) {
            continue;
        }
        let mut delay = delay;
        if delay == -1 {
            delay = 200 + level.rng.next_int(600) as i16;
        }
        if delay > 0 {
            set_spawner_delay(level, pos, delay - 1);
            continue;
        }
        let mut spawned = false;
        let mut reset = false;
        for _ in 0..4 {
            let x = pos.x as f64 + (level.rng.next_f64() - level.rng.next_f64()) * 4.0 + 0.5;
            let y = (pos.y + level.rng.next_int(3) - 1) as f64;
            let z = pos.z as f64 + (level.rng.next_f64() - level.rng.next_f64()) * 4.0 + 0.5;
            let m = Mob::new(kind);
            let bb = m.aabb(DVec3::new(x, y, z));
            if !crate::physics::no_collision(level, &bb) {
                continue;
            }
            let bp = BlockPos::from_vec(DVec3::new(x, y, z));
            // `canSpawnEntity(SPAWNER)` : lumière et sol pour les monstres (`canMonsterSpawnInLight`).
            let placement_ok = level.difficulty != Difficulty::Peaceful && valid_monster_light(level, bp) && can_spawn_on(level, bp.down());
            if !placement_ok {
                continue;
            }
            let area = voxel_core::Aabb::UNIT.offset(pos.as_dvec3()).inflate(4.0, 4.0, 4.0);
            let near = level
                .entities
                .map
                .values()
                .filter(|e| matches!(&e.data, EntityData::Mob(om) if om.kind == kind) && e.aabb().intersects(&area))
                .count();
            if near >= 6 {
                reset = true;
                break;
            }
            let ok = 0.5 - brightness(level, bp) >= 0.0
                && crate::mob::fluid_depth(level, &bb, crate::physics::FluidKind::Water).0 <= 0.0
                && crate::mob::fluid_depth(level, &bb, crate::physics::FluidKind::Lava).0 <= 0.0;
            if !ok {
                continue;
            }
            let yaw = level.rng.next_f32() * 360.0;
            let m = crate::mob::new_mob(level, kind, 0);
            crate::mob::spawn_with(level, m, DVec3::new(x, y, z), yaw);
            level.broadcast(
                pos.chunk(),
                None,
                S2C::Particles { kind: ParticleKind::Flame, pos: center, spread: glam::Vec3::splat(0.5), speed: 0.0, count: 20 },
            );
            spawned = true;
        }
        if spawned || reset {
            let d = 200 + level.rng.next_int(600) as i16;
            set_spawner_delay(level, pos, d);
        }
    }
}

fn set_spawner_delay(level: &mut Level, pos: BlockPos, d: i16) {
    if let Some(c) = level.chunks.get_mut(&pos.chunk()) {
        if let Some(BlockEntity::Spawner { delay, .. }) = c.block_entities.get_mut(&pos) {
            *delay = d;
            c.dirty = true;
        }
    }
}
