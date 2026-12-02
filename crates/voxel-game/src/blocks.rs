//! Comportements de blocs (handlers par catégorie `Kind`) : état de placement
//! (`getStateForPlacement`), mises à jour de forme (`updatePostPlacement`), survie
//! (`isValidPosition`), interactions (`onBlockActivated`), ticks programmés et aléatoires.
//! Reproduit la logique vanilla 1.16.5 pour les cas courants ; voir les commentaires des écarts.
use crate::block_info::{block_info, info, Kind};
use crate::entity;
use crate::fire::{can_burn, fire_shape, fire_tick, is_soul_fire_base};
pub use crate::fire::{can_light_fire, fire_state_for};
use crate::inventory::WindowType;
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::physics::{fluid_at, FluidKind};
use glam::DVec3;
use voxel_core::registry::{flags, AIR};
use voxel_core::{registry, BlockGetter, BlockId, BlockPos, BlockStateId, Direction, ItemId};
use voxel_net::SoundCategory;

// ------------------------------------------------------------------ formes de faces

const E: f64 = 1.0e-6;

/// Le point (u, v) de la face `dir` (coordonnées 0..1 dans le plan de la face) est-il couvert ?
fn face_covers(state: BlockStateId, dir: Direction, u: f64, v: f64) -> bool {
    registry().collision_shape(state).iter().any(|b| {
        let (lo, hi, a0, a1, b0, b1) = match dir {
            Direction::Up => (b.min.y < 1.0 - E, b.max.y >= 1.0 - E, b.min.x, b.max.x, b.min.z, b.max.z),
            Direction::Down => (b.min.y <= E, b.max.y > E, b.min.x, b.max.x, b.min.z, b.max.z),
            Direction::North => (b.min.z <= E, b.max.z > E, b.min.x, b.max.x, b.min.y, b.max.y),
            Direction::South => (b.min.z < 1.0 - E, b.max.z >= 1.0 - E, b.min.x, b.max.x, b.min.y, b.max.y),
            Direction::West => (b.min.x <= E, b.max.x > E, b.min.z, b.max.z, b.min.y, b.max.y),
            Direction::East => (b.min.x < 1.0 - E, b.max.x >= 1.0 - E, b.min.z, b.max.z, b.min.y, b.max.y),
        };
        lo && hi && a0 <= u + E && a1 >= u - E && b0 <= v + E && b1 >= v - E
    })
}

/// Face pleine et solide (`isSolidSide` / `Block.hasSolidSide` approximé par la forme de collision).
pub fn face_full(state: BlockStateId, dir: Direction) -> bool {
    if registry().is_full_cube(state) {
        return true;
    }
    const S: [f64; 4] = [0.02, 0.35, 0.65, 0.98];
    S.iter().all(|&u| S.iter().all(|&v| face_covers(state, dir, u, v)))
}

/// Support central (`hasEnoughSolidSide`) : torches, boutons, plaques de pression.
pub fn face_center(state: BlockStateId, dir: Direction) -> bool {
    if registry().is_full_cube(state) {
        return true;
    }
    [(0.4375, 0.4375), (0.5625, 0.5625), (0.4375, 0.5625), (0.5625, 0.4375), (0.5, 0.5)].iter().all(|&(u, v)| face_covers(state, dir, u, v))
}

fn name(state: BlockStateId) -> &'static str {
    registry().block_of(state).name.as_str()
}

fn is_solid(state: BlockStateId) -> bool {
    !registry().collision_shape(state).is_empty()
}

fn is_water_source<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos) -> bool {
    matches!(fluid_at(w, pos), Some(f) if f.kind == FluidKind::Water && f.source)
}

fn prop<'a>(s: BlockStateId, p: &str) -> &'a str {
    registry().prop(s, p).unwrap_or("")
}

fn dir_prop(s: BlockStateId, p: &str) -> Direction {
    Direction::from_name(prop(s, p)).unwrap_or(Direction::North)
}

fn with(s: BlockStateId, p: &str, v: &str) -> BlockStateId {
    registry().set_prop(s, p, v)
}

fn with_bool(s: BlockStateId, p: &str, v: bool) -> BlockStateId {
    with(s, p, if v { "true" } else { "false" })
}

/// Bloc de base du sol pour les plantes (`BushBlock.isValidGround`).
fn plant_ground(s: BlockStateId) -> bool {
    matches!(name(s), "grass_block" | "dirt" | "coarse_dirt" | "podzol" | "farmland")
}

// ------------------------------------------------------------------ survie

/// `isValidPosition` des blocs dépendant d'un support.
pub fn can_survive<W: BlockGetter + ?Sized>(w: &W, state: BlockStateId, pos: BlockPos) -> bool {
    let below = w.get(pos.down());
    let n = name(state);
    match info(state).kind {
        Kind::Torch => face_center(below, Direction::Up),
        Kind::WallTorch | Kind::Ladder | Kind::WallSign => {
            let f = dir_prop(state, "facing");
            let att = w.get(pos.relative(f.opposite()));
            if info(state).kind == Kind::WallSign {
                is_solid(att)
            } else {
                face_full(att, f)
            }
        }
        Kind::Sign => is_solid(below),
        Kind::Plant => match n {
            "crimson_roots" | "warped_roots" | "nether_sprouts" | "crimson_fungus" | "warped_fungus" => {
                matches!(name(below), "crimson_nylium" | "warped_nylium" | "soul_soil" | "mycelium") || plant_ground(below)
            }
            _ => plant_ground(below),
        },
        Kind::Sapling => plant_ground(below),
        Kind::TallPlant => {
            if prop(state, "half") == "upper" {
                let b = w.get(pos.down());
                registry().block_id_of(b) == registry().block_id_of(state) && prop(b, "half") == "lower"
            } else {
                plant_ground(below)
            }
        }
        Kind::Crop => name(below) == "farmland",
        Kind::DeadBush => {
            matches!(name(below), "sand" | "red_sand" | "dirt" | "coarse_dirt" | "podzol") || name(below).ends_with("terracotta")
        }
        Kind::Mushroom => matches!(name(below), "mycelium" | "podzol" | "crimson_nylium" | "warped_nylium") || registry().is_opaque(below),
        Kind::SugarCane => {
            if name(below) == "sugar_cane" {
                return true;
            }
            if !matches!(name(below), "grass_block" | "dirt" | "coarse_dirt" | "podzol" | "sand" | "red_sand") {
                return false;
            }
            Direction::HORIZONTAL.iter().any(|d| {
                let p = pos.down().relative(*d);
                matches!(fluid_at(w, p), Some(f) if f.kind == FluidKind::Water) || name(w.get(p)) == "frosted_ice"
            })
        }
        Kind::Cactus => {
            for d in Direction::HORIZONTAL {
                let s = w.get(pos.relative(d));
                if is_solid(s) || info(s).kind == Kind::Lava {
                    return false;
                }
            }
            matches!(name(below), "cactus" | "sand" | "red_sand") && fluid_at(w, pos.up()).is_none()
        }
        Kind::LilyPad => matches!(fluid_at(w, pos.down()), Some(f) if f.kind == FluidKind::Water && f.source) || name(below) == "ice",
        Kind::NetherWart => name(below) == "soul_sand",
        Kind::SnowLayer => {
            let bn = name(below);
            if matches!(bn, "ice" | "packed_ice" | "barrier") {
                return false;
            }
            matches!(bn, "honey_block" | "soul_sand")
                || face_full(below, Direction::Up)
                || bn.ends_with("_leaves")
                || (bn == "snow" && prop(below, "layers") == "8")
        }
        Kind::Carpet => !registry().is_air(below),
        Kind::PressurePlate => face_center(below, Direction::Up) || matches!(info(below).kind, Kind::Fence | Kind::Wall),
        Kind::Rail | Kind::RedstoneWire => face_full(below, Direction::Up) || name(below) == "hopper",
        Kind::Door { .. } => {
            if prop(state, "half") == "upper" {
                let b = w.get(pos.down());
                registry().block_id_of(b) == registry().block_id_of(state) && prop(b, "half") == "lower"
            } else {
                face_full(below, Direction::Up)
            }
        }
        Kind::Button { .. } | Kind::Lever => {
            let attach = match prop(state, "face") {
                "floor" => Direction::Down,
                "ceiling" => Direction::Up,
                _ => dir_prop(state, "facing").opposite(),
            };
            face_center(w.get(pos.relative(attach)), attach.opposite())
        }
        // `SoulFireBlock.isValidPosition` : sable/terre des âmes dessous.
        Kind::Fire if n == "soul_fire" => is_soul_fire_base(below),
        // `FireBlock.isValidPosition` : face supérieure pleine dessous, ou un voisin inflammable.
        Kind::Fire => face_full(below, Direction::Up) || Direction::ALL.iter().any(|d| can_burn(w.get(pos.relative(*d)))),
        _ => can_survive_named(w, state, pos, n, below),
    }
}

/// `isValidPosition` des blocs repérés par leur nom (support vanilla 1.16.5 manquant jusqu'ici).
fn can_survive_named<W: BlockGetter + ?Sized>(w: &W, state: BlockStateId, pos: BlockPos, n: &str, below: BlockStateId) -> bool {
    let above = || w.get(pos.up());
    match n {
        // `RedstoneDiodeBlock.isValidPosition` : face supérieure pleine dessous.
        "repeater" | "comparator" => face_full(below, Direction::Up),
        // `LanternBlock` : accrochée (support central dessus) ou posée (dessous).
        "lantern" | "soul_lantern" => {
            if prop(state, "hanging") == "true" {
                face_center(above(), Direction::Down)
            } else {
                face_center(below, Direction::Up)
            }
        }
        // `VineBlock` : au moins une face encore accrochée.
        "vine" => vine_has_faces(vine_supported(w, state, pos)),
        // `CocoaBlock` : bûche de jungle du côté `facing`.
        "cocoa" => {
            let att = name(w.get(pos.relative(dir_prop(state, "facing"))));
            matches!(att, "jungle_log" | "stripped_jungle_log" | "jungle_wood" | "stripped_jungle_wood")
        }
        // `SweetBerryBushBlock` (BushBlock) : herbe, terres, ferme.
        "sweet_berry_bush" => matches!(name(below), "grass_block" | "dirt" | "coarse_dirt" | "podzol" | "farmland"),
        // Tag `bamboo_plantable_on`.
        "bamboo" | "bamboo_sapling" => matches!(
            name(below),
            "sand" | "red_sand" | "dirt" | "grass_block" | "podzol" | "coarse_dirt" | "mycelium" | "gravel" | "bamboo" | "bamboo_sapling"
        ),
        // `AbstractTopPlantBlock` / `AbstractBodyPlantBlock` : tige ou face pleine du côté d'origine.
        "kelp" | "kelp_plant" => {
            let b = name(below);
            matches!(b, "kelp" | "kelp_plant") || (b != "magma_block" && face_full(below, Direction::Up))
        }
        "twisting_vines" | "twisting_vines_plant" => {
            matches!(name(below), "twisting_vines" | "twisting_vines_plant") || face_full(below, Direction::Up)
        }
        "weeping_vines" | "weeping_vines_plant" => {
            let a = above();
            matches!(name(a), "weeping_vines" | "weeping_vines_plant") || face_full(a, Direction::Down)
        }
        // `SeaGrassBlock.isValidGround` : face pleine dessous, pas de magma.
        "seagrass" => name(below) != "magma_block" && face_full(below, Direction::Up),
        "tall_seagrass" => {
            if prop(state, "half") == "upper" {
                name(below) == "tall_seagrass" && prop(below, "half") == "lower"
            } else {
                name(below) != "magma_block" && face_full(below, Direction::Up)
            }
        }
        // `BannerBlock` / `WallBannerBlock` : matériau solide dessous / derrière.
        _ if n.ends_with("_wall_banner") => is_solid(w.get(pos.relative(dir_prop(state, "facing").opposite()))),
        _ if n.ends_with("_banner") => is_solid(below),
        _ => true,
    }
}

/// `VineBlock.func_196541_a` : la liane peut-elle tenir sur la face `d` ?
fn vine_attach<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos, d: Direction) -> bool {
    if d == Direction::Down {
        return false;
    }
    if face_full(w.get(pos.relative(d)), d.opposite()) {
        return true;
    }
    if d == Direction::Up {
        return false;
    }
    let above = w.get(pos.up());
    name(above) == "vine" && prop(above, d.name()) == "true"
}

/// `VineBlock.func_196545_h` : faces sans support retirées.
fn vine_supported<W: BlockGetter + ?Sized>(w: &W, state: BlockStateId, pos: BlockPos) -> BlockStateId {
    let mut s = state;
    if prop(s, "up") == "true" {
        s = with_bool(s, "up", face_full(w.get(pos.up()), Direction::Down));
    }
    for d in Direction::HORIZONTAL {
        if prop(s, d.name()) == "true" {
            s = with_bool(s, d.name(), vine_attach(w, pos, d));
        }
    }
    s
}

fn vine_has_faces(s: BlockStateId) -> bool {
    ["north", "east", "south", "west", "up"].iter().any(|k| prop(s, k) == "true")
}

/// Bloc soumis à la gravité (`FallingBlock` : sable, gravier, poudre de béton, enclumes, œuf de dragon).
pub fn falls(state: BlockStateId) -> bool {
    info(state).kind == Kind::Falling || matches!(name(state), "anvil" | "chipped_anvil" | "damaged_anvil" | "dragon_egg")
}

// ------------------------------------------------------------------ formes dépendantes des voisins

fn is_stairs(s: BlockStateId) -> bool {
    info(s).kind == Kind::Stairs
}

/// `StairsBlock.getShapeProperty`.
pub fn stairs_shape<W: BlockGetter + ?Sized>(w: &W, state: BlockStateId, pos: BlockPos) -> &'static str {
    let facing = dir_prop(state, "facing");
    let half = prop(state, "half");
    let front = w.get(pos.relative(facing));
    let different = |face: Direction| {
        let s = w.get(pos.relative(face));
        !is_stairs(s) || dir_prop(s, "facing") != facing || prop(s, "half") != half
    };
    if is_stairs(front) && prop(front, "half") == half {
        let d1 = dir_prop(front, "facing");
        if d1.axis() != facing.axis() && different(d1.opposite()) {
            return if d1 == facing.rotate_y_ccw() { "outer_left" } else { "outer_right" };
        }
    }
    let back = w.get(pos.relative(facing.opposite()));
    if is_stairs(back) && prop(back, "half") == half {
        let d2 = dir_prop(back, "facing");
        if d2.axis() != facing.axis() && different(d2) {
            return if d2 == facing.rotate_y_ccw() { "inner_left" } else { "inner_right" };
        }
    }
    "straight"
}

/// Blocs auxquels clôtures/vitres ne se connectent jamais (`cannotAttach`).
fn cannot_attach(s: BlockStateId) -> bool {
    let n = name(s);
    n.ends_with("_leaves")
        || n == "barrier"
        || n == "carved_pumpkin"
        || n == "jack_o_lantern"
        || n == "melon"
        || n == "pumpkin"
        || n.ends_with("shulker_box")
}

fn gate_parallel(s: BlockStateId, dir: Direction) -> bool {
    info(s).kind == Kind::FenceGate && dir_prop(s, "facing").axis() == dir.rotate_y_cw().axis()
}

fn fence_connects(me: BlockStateId, other: BlockStateId, dir: Direction) -> bool {
    let k = info(other).kind;
    if k == Kind::Fence {
        // Les clôtures en bois se connectent entre elles, la clôture en briques du Nether seulement à elle-même.
        return (name(me) == "nether_brick_fence") == (name(other) == "nether_brick_fence");
    }
    gate_parallel(other, dir) || (!cannot_attach(other) && face_full(other, dir.opposite()))
}

fn pane_connects(other: BlockStateId, dir: Direction) -> bool {
    let k = info(other).kind;
    k == Kind::Pane || k == Kind::Wall || (!cannot_attach(other) && face_full(other, dir.opposite()))
}

fn wall_connects(other: BlockStateId, dir: Direction) -> bool {
    let k = info(other).kind;
    k == Kind::Wall || k == Kind::Pane || gate_parallel(other, dir) || (!cannot_attach(other) && face_full(other, dir.opposite()))
}

/// Connexions horizontales recalculées (clôtures, vitres, murets).
fn connections<W: BlockGetter + ?Sized>(w: &W, state: BlockStateId, pos: BlockPos) -> BlockStateId {
    let k = info(state).kind;
    let mut s = state;
    let above = w.get(pos.up());
    let mut conn = [false; 4];
    for (i, d) in Direction::HORIZONTAL.iter().enumerate() {
        let o = w.get(pos.relative(*d));
        let c = match k {
            Kind::Fence => fence_connects(state, o, *d),
            Kind::Pane => pane_connects(o, *d),
            Kind::Wall => wall_connects(o, *d),
            _ => false,
        };
        conn[i] = c;
        if k == Kind::Wall {
            let tall = c && (face_full(above, Direction::Down) || info(above).kind == Kind::Wall);
            s = with(
                s,
                d.name(),
                if !c {
                    "none"
                } else if tall {
                    "tall"
                } else {
                    "low"
                },
            );
        } else {
            s = with_bool(s, d.name(), c);
        }
    }
    if k == Kind::Wall {
        // south, west, north, east
        let (so, we, no, ea) = (conn[0], conn[1], conn[2], conn[3]);
        let straight = (no && so && !ea && !we) || (ea && we && !no && !so);
        let up = !straight || info(above).kind == Kind::Wall || face_center(above, Direction::Down) && !registry().is_air(above);
        s = with_bool(s, "up", up);
    }
    s
}

fn powers(s: BlockStateId) -> bool {
    let n = name(s);
    matches!(
        n,
        "redstone_torch"
            | "redstone_wall_torch"
            | "redstone_block"
            | "lever"
            | "observer"
            | "daylight_detector"
            | "detector_rail"
            | "trapped_chest"
            | "tripwire_hook"
            | "target"
            | "lectern"
            | "comparator"
            | "repeater"
    ) || n.ends_with("_button")
        || n.ends_with("_pressure_plate")
}

fn wire_can_connect(s: BlockStateId, dir: Direction) -> bool {
    match name(s) {
        "redstone_wire" => true,
        "repeater" => dir_prop(s, "facing").axis() == dir.axis(),
        "observer" => dir_prop(s, "facing") == dir,
        _ => powers(s),
    }
}

/// Connexions du fil de redstone (`RedstoneWireBlock.getUpdatedState` 1.16.2+, sans puissance).
fn wire_state<W: BlockGetter + ?Sized>(w: &W, state: BlockStateId, pos: BlockPos) -> BlockStateId {
    let was_dot = Direction::HORIZONTAL.iter().all(|d| prop(state, d.name()) == "none");
    let above_open = !registry().is_opaque(w.get(pos.up()));
    let mut s = state;
    let mut connected = [false; 4];
    for (i, d) in Direction::HORIZONTAL.iter().enumerate() {
        let np = pos.relative(*d);
        let ns = w.get(np);
        let mut side = "none";
        if above_open && (face_full(ns, Direction::Up) || name(ns) == "hopper") && name(w.get(np.up())) == "redstone_wire" {
            side = if face_full(ns, d.opposite()) { "up" } else { "side" };
        } else if wire_can_connect(ns, d.opposite()) || (!registry().is_opaque(ns) && name(w.get(np.down())) == "redstone_wire") {
            side = "side";
        }
        connected[i] = side != "none";
        s = with(s, d.name(), side);
    }
    if was_dot && connected.iter().all(|c| !c) {
        return s;
    }
    // south, west, north, east
    let (so, we, no, ea) = (connected[0], connected[1], connected[2], connected[3]);
    let ns_none = !no && !so;
    let ew_none = !ea && !we;
    if !we && ns_none {
        s = with(s, "west", "side");
    }
    if !ea && ns_none {
        s = with(s, "east", "side");
    }
    if !no && ew_none {
        s = with(s, "north", "side");
    }
    if !so && ew_none {
        s = with(s, "south", "side");
    }
    s
}

fn chest_attached_dir(s: BlockStateId) -> Direction {
    let f = dir_prop(s, "facing");
    if prop(s, "type") == "left" {
        f.rotate_y_cw()
    } else {
        f.rotate_y_ccw()
    }
}

/// Mise à jour de forme d'un bloc quand son voisin `dir` change (`updatePostPlacement`).
/// Renvoie l'air si le bloc ne peut plus exister (il sera détruit avec ses objets).
pub fn update_shape(
    level: &Level,
    state: BlockStateId,
    pos: BlockPos,
    dir: Direction,
    nstate: BlockStateId,
    _npos: BlockPos,
) -> BlockStateId {
    let r = registry();
    let k = info(state).kind;
    let same_block = r.block_id_of(nstate) == r.block_id_of(state);
    if crate::portal::is_nether_portal(state) {
        return crate::portal::update_shape(level, state, pos, dir, nstate);
    }
    match k {
        // `VineBlock.updatePostPlacement` (le dessous n'est pas un support).
        _ if name(state) == "vine" => {
            if dir == Direction::Down {
                return state;
            }
            let s = vine_supported(level, state, pos);
            return if vine_has_faces(s) { s } else { AIR };
        }
        // `FarmlandBlock` / `GrassPathBlock` : un bloc solide posé dessus les change en terre.
        Kind::Farmland if dir == Direction::Up && is_solid(nstate) && info(nstate).kind != Kind::FenceGate => {
            return registry().default_state("dirt");
        }
        _ if dir == Direction::Up && name(state) == "grass_path" && is_solid(nstate) && info(nstate).kind != Kind::FenceGate => {
            return registry().default_state("dirt");
        }
        Kind::Door { .. } => {
            let lower = prop(state, "half") == "lower";
            if dir.axis() == voxel_core::Axis::Y && lower == (dir == Direction::Up) {
                if same_block && prop(nstate, "half") != prop(state, "half") {
                    let mut s = with(state, "facing", prop(nstate, "facing"));
                    s = with(s, "open", prop(nstate, "open"));
                    s = with(s, "hinge", prop(nstate, "hinge"));
                    return with(s, "powered", prop(nstate, "powered"));
                }
                return AIR;
            }
            if lower && dir == Direction::Down && !can_survive(level, state, pos) {
                return AIR;
            }
            return state;
        }
        Kind::TallPlant => {
            let lower = prop(state, "half") == "lower";
            if dir.axis() == voxel_core::Axis::Y && lower == (dir == Direction::Up) {
                return if same_block && prop(nstate, "half") != prop(state, "half") { state } else { AIR };
            }
            if lower && dir == Direction::Down && !can_survive(level, state, pos) {
                return AIR;
            }
            return state;
        }
        Kind::Bed => {
            let facing = dir_prop(state, "facing");
            let toward_other = if prop(state, "part") == "foot" { facing } else { facing.opposite() };
            if dir == toward_other {
                return if same_block && prop(nstate, "part") != prop(state, "part") {
                    with(state, "occupied", prop(nstate, "occupied"))
                } else {
                    AIR
                };
            }
            return state;
        }
        Kind::Stairs if dir.is_horizontal() => return with(state, "shape", stairs_shape(level, state, pos)),
        Kind::Fence | Kind::Pane | Kind::Wall => return connections(level, state, pos),
        Kind::RedstoneWire => {
            if !can_survive(level, state, pos) {
                return AIR;
            }
            return wire_state(level, state, pos);
        }
        Kind::SnowyDirt if dir == Direction::Up => {
            let snowy = matches!(name(nstate), "snow" | "snow_block");
            return with_bool(state, "snowy", snowy);
        }
        Kind::Chest if dir.is_horizontal() => {
            if same_block {
                let t = prop(nstate, "type");
                if prop(state, "type") == "single"
                    && t != "single"
                    && prop(state, "facing") == prop(nstate, "facing")
                    && chest_attached_dir(nstate) == dir.opposite()
                {
                    return with(state, "type", if t == "left" { "right" } else { "left" });
                }
            } else if prop(state, "type") != "single" && chest_attached_dir(state) == dir {
                return with(state, "type", "single");
            }
            return state;
        }
        // `FireBlock.updatePostPlacement` : faces recalculées (âge conservé) ou extinction sans support.
        Kind::Fire => {
            if !can_survive(level, state, pos) {
                return AIR;
            }
            if name(state) == "soul_fire" {
                return state;
            }
            let age = prop(state, "age");
            return with(fire_shape(level, pos), "age", age);
        }
        Kind::FenceGate if dir.is_horizontal() => {
            let facing = dir_prop(state, "facing");
            if facing.rotate_y_cw().axis() == dir.axis() {
                let a = level.get(pos.relative(facing.rotate_y_cw()));
                let b = level.get(pos.relative(facing.rotate_y_ccw()));
                return with_bool(state, "in_wall", info(a).kind == Kind::Wall || info(b).kind == Kind::Wall);
            }
            return state;
        }
        _ => {}
    }
    if !can_survive(level, state, pos) {
        return AIR;
    }
    state
}

/// `neighborChanged` : programme les ticks (chute, feuilles, feu...).
pub fn neighbor_changed(level: &mut Level, pos: BlockPos, state: BlockStateId, from: BlockPos) {
    crate::fluid::neighbor_changed(level, pos, state);
    crate::redstone::neighbor_changed(level, pos, state, from);
    crate::explosion::tnt_redstone_check(level, pos, state);
    match info(state).kind {
        _ if falls(state) => level.schedule_tick(pos, 2),
        Kind::Leaves => level.schedule_tick(pos, 1),
        _ => {}
    }
}

/// État laissé après retrait (glace → eau si support, bloc immergé → eau).
pub fn state_after_removal(level: &Level, pos: BlockPos, state: BlockStateId) -> BlockStateId {
    let r = registry();
    if info(state).kind == Kind::Ice && level.dimension != voxel_core::Dimension::Nether {
        let below = level.get(pos.down());
        if is_solid(below) || fluid_at(level, pos.down()).is_some() {
            return r.default_state("water");
        }
    }
    if r.has_flag(state, flags::WATER) && r.prop(state, "waterlogged") == Some("true") {
        return r.default_state("water");
    }
    AIR
}

// ------------------------------------------------------------------ placement

/// Contexte de placement (`BlockItemUseContext`).
#[derive(Clone, Copy, Debug)]
pub struct PlaceCtx {
    pub clicked: BlockPos,
    pub face: Direction,
    /// Point cliqué relatif au bloc cliqué (0..1).
    pub cursor: DVec3,
    /// Position de placement.
    pub pos: BlockPos,
    pub replace_clicked: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub sneaking: bool,
    pub item: ItemId,
}

impl PlaceCtx {
    pub fn horizontal_facing(&self) -> Direction {
        Direction::from_yaw(self.yaw)
    }
    /// Point cliqué absolu.
    pub fn hit(&self) -> DVec3 {
        self.clicked.as_dvec3() + self.cursor
    }
    /// Hauteur du clic relative à la position de placement.
    pub fn hit_y_rel(&self) -> f64 {
        self.hit().y - self.pos.y as f64
    }
    /// `getNearestLookingDirections` (la face visée en premier, inversée).
    pub fn nearest_looking(&self) -> [Direction; 6] {
        let mut a = facing_directions(self.yaw, self.pitch);
        if !self.replace_clicked {
            let want = self.face.opposite();
            if let Some(i) = a.iter().position(|d| *d == want) {
                a[..=i].rotate_right(1);
            }
        }
        a
    }
}

/// `Direction.getFacingDirections(entity)`.
pub fn facing_directions(yaw: f32, pitch: f32) -> [Direction; 6] {
    let f = pitch.to_radians();
    let f1 = -yaw.to_radians();
    let (f2, f3) = (f.sin(), f.cos());
    let (f4, f5) = (f1.sin(), f1.cos());
    let (flag, flag1, flag2) = (f4 > 0.0, f2 < 0.0, f5 > 0.0);
    let f6 = if flag { f4 } else { -f4 };
    let f7 = if flag1 { -f2 } else { f2 };
    let f8 = if flag2 { f5 } else { -f5 };
    let f9 = f6 * f3;
    let f10 = f8 * f3;
    let d = if flag { Direction::East } else { Direction::West };
    let d1 = if flag1 { Direction::Up } else { Direction::Down };
    let d2 = if flag2 { Direction::South } else { Direction::North };
    let c = |a: Direction, b: Direction, c: Direction| [a, b, c, c.opposite(), b.opposite(), a.opposite()];
    if f6 > f8 {
        if f7 > f9 {
            c(d1, d, d2)
        } else if f10 > f7 {
            c(d, d2, d1)
        } else {
            c(d, d1, d2)
        }
    } else if f7 > f10 {
        c(d1, d2, d)
    } else if f9 > f7 {
        c(d2, d, d1)
    } else {
        c(d2, d1, d)
    }
}

/// Le bloc `state` peut-il être remplacé par le placement de `block` (`isReplaceable(ctx)`) ?
pub fn can_be_replaced(state: BlockStateId, block: BlockId, ctx: &PlaceCtx, replacing_clicked: bool) -> bool {
    let r = registry();
    let k = info(state).kind;
    let same = r.block_id_of(state) == block;
    match k {
        Kind::Slab if same && prop(state, "type") != "double" => {
            if !replacing_clicked {
                return true;
            }
            let upper_half = ctx.cursor.y > 0.5;
            if prop(state, "type") == "bottom" {
                ctx.face == Direction::Up || (upper_half && ctx.face.is_horizontal())
            } else {
                ctx.face == Direction::Down || (!upper_half && ctx.face.is_horizontal())
            }
        }
        Kind::SnowLayer => {
            let layers = r.prop_int(state, "layers").unwrap_or(1);
            if same && layers < 8 {
                return !replacing_clicked || ctx.face == Direction::Up;
            }
            layers == 1
        }
        _ => info(state).replaceable && !same,
    }
}

fn waterlog<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos, s: BlockStateId) -> BlockStateId {
    if registry().prop(s, "waterlogged").is_some() {
        with_bool(s, "waterlogged", is_water_source(w, pos))
    } else {
        s
    }
}

/// Variante murale d'un bloc posé au sol (torches, panneaux).
fn wall_variant(block_name: &str) -> Option<String> {
    match block_name {
        "torch" => Some("wall_torch".into()),
        "soul_torch" => Some("soul_wall_torch".into()),
        "redstone_torch" => Some("redstone_wall_torch".into()),
        n if n.ends_with("_sign") => Some(n.replace("_sign", "_wall_sign")),
        _ => None,
    }
}

/// `getStateForPlacement` du bloc `block` (None = placement impossible).
pub fn placement_state(level: &Level, block: BlockId, ctx: &PlaceCtx) -> Option<BlockStateId> {
    let r = registry();
    let def = r.block(block);
    let base = def.default_state;
    let pos = ctx.pos;
    let hf = ctx.horizontal_facing();
    let existing = level.get(pos);
    let n = def.name.as_str();
    if let Some(special) = named_placement(level, n, base, ctx) {
        return special;
    }
    let s = match block_info(block).kind {
        Kind::Stairs => {
            let top = ctx.face == Direction::Down || (ctx.face != Direction::Up && ctx.hit_y_rel() > 0.5);
            let s = with(with(base, "facing", hf.name()), "half", if top { "top" } else { "bottom" });
            let s = waterlog(level, pos, s);
            with(s, "shape", stairs_shape(level, s, pos))
        }
        Kind::Slab => {
            if r.block_id_of(existing) == block {
                with_bool(with(existing, "type", "double"), "waterlogged", false)
            } else {
                let top = ctx.face == Direction::Down || (ctx.face != Direction::Up && ctx.hit_y_rel() > 0.5);
                waterlog(level, pos, with(base, "type", if top { "top" } else { "bottom" }))
            }
        }
        Kind::Pillar => with(base, "axis", ctx.face.axis().name()),
        Kind::Torch | Kind::Sign => {
            let wall = wall_variant(n).and_then(|w| r.block_by_name(&w)).map(|b| b.default_state);
            let mut found = None;
            for d in ctx.nearest_looking() {
                if d == Direction::Up {
                    continue;
                }
                let cand = if d == Direction::Down {
                    let mut s = base;
                    if r.prop(s, "rotation").is_some() {
                        let rot = (((180.0 + ctx.yaw) * 16.0 / 360.0) as f64 + 0.5).floor() as i32 & 15;
                        s = with(s, "rotation", &rot.to_string());
                    }
                    Some(s)
                } else {
                    wall.map(|w| with(w, "facing", d.opposite().name()))
                };
                if let Some(c) = cand {
                    let c = waterlog(level, pos, c);
                    if can_survive(level, c, pos) {
                        found = Some(c);
                        break;
                    }
                }
            }
            found?
        }
        Kind::Door { .. } => {
            if pos.y >= 255 || !can_be_replaced(level.get(pos.up()), block, ctx, false) {
                return None;
            }
            let s = with(with(base, "facing", hf.name()), "half", "lower");
            with(s, "hinge", door_hinge(level, ctx, hf, block))
        }
        Kind::Bed => {
            let head = pos.relative(hf);
            if !can_be_replaced(level.get(head), block, ctx, false) || !level.is_loaded(head) {
                return None;
            }
            with(with(base, "facing", hf.name()), "part", "foot")
        }
        Kind::TallPlant => {
            if pos.y >= 255 || !can_be_replaced(level.get(pos.up()), block, ctx, false) {
                return None;
            }
            with(base, "half", "lower")
        }
        Kind::FenceGate => {
            let s = with(base, "facing", hf.name());
            let a = level.get(pos.relative(hf.rotate_y_cw()));
            let b = level.get(pos.relative(hf.rotate_y_ccw()));
            with_bool(s, "in_wall", info(a).kind == Kind::Wall || info(b).kind == Kind::Wall)
        }
        Kind::Fence | Kind::Pane | Kind::Wall => connections(level, waterlog(level, pos, base), pos),
        Kind::Ladder => {
            if !ctx.replace_clicked {
                let behind = level.get(ctx.pos.relative(ctx.face.opposite()));
                if info(behind).kind == Kind::Ladder && dir_prop(behind, "facing") == ctx.face {
                    return None;
                }
            }
            let mut found = None;
            for d in ctx.nearest_looking() {
                if d.is_horizontal() {
                    let c = waterlog(level, pos, with(base, "facing", d.opposite().name()));
                    if can_survive(level, c, pos) {
                        found = Some(c);
                        break;
                    }
                }
            }
            found?
        }
        Kind::Button { .. } | Kind::Lever => {
            let mut found = None;
            for d in ctx.nearest_looking() {
                let c = match d {
                    Direction::Up => with(with(base, "face", "ceiling"), "facing", hf.name()),
                    Direction::Down => with(with(base, "face", "floor"), "facing", hf.name()),
                    _ => with(with(base, "face", "wall"), "facing", d.opposite().name()),
                };
                if can_survive(level, c, pos) {
                    found = Some(c);
                    break;
                }
            }
            found?
        }
        Kind::Trapdoor { .. } => {
            let s = if !ctx.replace_clicked && ctx.face.is_horizontal() {
                with(with(base, "facing", ctx.face.name()), "half", if ctx.hit_y_rel() > 0.5 { "top" } else { "bottom" })
            } else {
                with(with(base, "facing", hf.opposite().name()), "half", if ctx.face == Direction::Up { "bottom" } else { "top" })
            };
            waterlog(level, pos, s)
        }
        Kind::Chest => chest_placement(level, block, ctx),
        Kind::SnowLayer => {
            if r.block_id_of(existing) == block {
                let l = r.prop_int(existing, "layers").unwrap_or(1);
                with(existing, "layers", &(l + 1).min(8).to_string())
            } else {
                base
            }
        }
        Kind::Leaves => with_bool(base, "persistent", true),
        Kind::RedstoneWire => {
            let cross = Direction::HORIZONTAL.iter().fold(base, |s, d| with(s, d.name(), "side"));
            wire_state(level, cross, pos)
        }
        Kind::Rail => {
            if r.prop(base, "shape").is_some() {
                with(base, "shape", if hf.axis() == voxel_core::Axis::X { "east_west" } else { "north_south" })
            } else {
                base
            }
        }
        Kind::FacingHorizontal | Kind::Furnace => {
            let f = match n {
                "campfire" | "soul_campfire" => hf,
                n if n.ends_with("anvil") => hf.rotate_y_cw(),
                _ => hf.opposite(),
            };
            waterlog(level, pos, with(base, "facing", f.name()))
        }
        Kind::FacingAll | Kind::Barrel => {
            let look = ctx.nearest_looking()[0];
            let f = match n {
                "observer" => look,
                "end_rod" | "shulker_box" => ctx.face,
                n if n.ends_with("_shulker_box") => ctx.face,
                "hopper" => {
                    let d = ctx.face.opposite();
                    if d == Direction::Up {
                        Direction::Down
                    } else {
                        d
                    }
                }
                _ => look.opposite(),
            };
            with(base, "facing", f.name())
        }
        _ => {
            let mut s = waterlog(level, pos, base);
            if r.prop(s, "rotation").is_some() {
                let rot = (((180.0 + ctx.yaw) * 16.0 / 360.0) as f64 + 0.5).floor() as i32 & 15;
                s = with(s, "rotation", &rot.to_string());
            }
            if r.prop(s, "facing").is_some() && r.prop(s, "face").is_some() {
                // Meule : attachée comme un levier.
                s = with(with(s, "face", "floor"), "facing", hf.name());
            }
            s
        }
    };
    if !can_survive(level, s, pos) {
        return None;
    }
    Some(s)
}

/// Placements vanilla repérés par nom : `LanternBlock` (accrochée si le plafond est visé) et `VineBlock`
/// (première face visée qui tient, ajoutée à une liane existante).
fn named_placement(level: &Level, n: &str, base: BlockStateId, ctx: &PlaceCtx) -> Option<Option<BlockStateId>> {
    let pos = ctx.pos;
    match n {
        "lantern" | "soul_lantern" => {
            for d in ctx.nearest_looking() {
                if d.axis() == voxel_core::Axis::Y {
                    let s = waterlog(level, pos, with_bool(base, "hanging", d == Direction::Up));
                    if can_survive(level, s, pos) {
                        return Some(Some(s));
                    }
                }
            }
            Some(None)
        }
        "vine" => {
            let existing = level.get(pos);
            let is_vine = name(existing) == "vine";
            let cur = if is_vine { existing } else { base };
            for d in ctx.nearest_looking() {
                if d == Direction::Down {
                    continue;
                }
                let has = is_vine && prop(existing, d.name()) == "true";
                if !has && vine_attach(level, pos, d) {
                    return Some(Some(with_bool(cur, d.name(), true)));
                }
            }
            Some(if is_vine { Some(cur) } else { None })
        }
        _ => None,
    }
}

/// `DoorBlock.getHingeSide`.
fn door_hinge(level: &Level, ctx: &PlaceCtx, facing: Direction, block: BlockId) -> &'static str {
    let pos = ctx.pos;
    let up = pos.up();
    let ccw = facing.rotate_y_ccw();
    let cw = facing.rotate_y_cw();
    let solid = |p: BlockPos| registry().is_full_cube(level.get(p)) as i32;
    let i = -solid(pos.relative(ccw)) - solid(up.relative(ccw)) + solid(pos.relative(cw)) + solid(up.relative(cw));
    let is_lower_door = |p: BlockPos| {
        let s = level.get(p);
        registry().block_id_of(s) == block && prop(s, "half") == "lower"
    };
    let flag = is_lower_door(pos.relative(ccw));
    let flag1 = is_lower_door(pos.relative(cw));
    if (!flag || flag1) && i <= 0 {
        if (!flag1 || flag) && i >= 0 {
            let (j, k) = {
                let (x, _, z) = facing.offset();
                (x, z)
            };
            let hit = ctx.hit();
            let d0 = hit.x - pos.x as f64;
            let d1 = hit.z - pos.z as f64;
            let left = (j >= 0 || d1 >= 0.5) && (j <= 0 || d1 <= 0.5) && (k >= 0 || d0 <= 0.5) && (k <= 0 || d0 >= 0.5);
            if left {
                "left"
            } else {
                "right"
            }
        } else {
            "left"
        }
    } else {
        "right"
    }
}

/// `ChestBlock.getStateForPlacement` (association automatique en coffre double).
fn chest_placement(level: &Level, block: BlockId, ctx: &PlaceCtx) -> BlockStateId {
    let base = registry().block(block).default_state;
    let mut facing = ctx.horizontal_facing().opposite();
    let mut ty = "single";
    let attach_dir = |d: Direction| -> Option<Direction> {
        let s = level.get(ctx.pos.relative(d));
        (registry().block_id_of(s) == block && prop(s, "type") == "single").then(|| dir_prop(s, "facing"))
    };
    let face = ctx.face;
    if face.is_horizontal() && ctx.sneaking {
        if let Some(d2) = attach_dir(face.opposite()) {
            if d2.axis() != face.axis() {
                facing = d2;
                ty = if d2.rotate_y_ccw() == face.opposite() { "right" } else { "left" };
            }
        }
    }
    if ty == "single" && !ctx.sneaking {
        if attach_dir(facing.rotate_y_cw()) == Some(facing) {
            ty = "left";
        } else if attach_dir(facing.rotate_y_ccw()) == Some(facing) {
            ty = "right";
        }
    }
    waterlog(level, ctx.pos, with(with(base, "facing", facing.name()), "type", ty))
}

/// Actions après placement (`onBlockPlacedBy`) : seconde moitié des portes, lits, plantes hautes.
pub fn on_placed(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    crate::explosion::tnt_redstone_check(level, pos, state);
    match info(state).kind {
        Kind::Door { .. } | Kind::TallPlant => {
            let up = waterlog(level, pos.up(), with(state, "half", "upper"));
            level.set_block(pos.up(), up, UPDATE_NEIGHBORS);
        }
        Kind::Bed => {
            let f = dir_prop(state, "facing");
            level.set_block(pos.relative(f), with(state, "part", "head"), UPDATE_NEIGHBORS);
        }
        _ if falls(state) => level.schedule_tick(pos, 2),
        _ => {}
    }
}

// ------------------------------------------------------------------ interactions

/// Résultat d'un clic droit sur un bloc.
#[derive(Clone, Debug, PartialEq)]
pub enum Interaction {
    /// Pas d'interaction : l'objet tenu est utilisé.
    Pass,
    /// Interaction effectuée.
    Consumed,
    /// Ouvrir une fenêtre sur ces positions de conteneur.
    Open { ty: WindowType, title: String, positions: Vec<BlockPos> },
    /// Se coucher dans le lit (position du pied).
    Sleep(BlockPos),
}

fn toggle_sound(level: &mut Level, pos: BlockPos, opening: bool, wooden: bool, kind: &str) {
    let name = match (kind, wooden, opening) {
        ("door", true, true) => "block.wooden_door.open",
        ("door", true, false) => "block.wooden_door.close",
        ("door", false, true) => "block.iron_door.open",
        ("door", false, false) => "block.iron_door.close",
        ("trapdoor", true, true) => "block.wooden_trapdoor.open",
        ("trapdoor", true, false) => "block.wooden_trapdoor.close",
        ("gate", _, true) => "block.fence_gate.open",
        _ => "block.fence_gate.close",
    };
    let pitch = level.rng.next_f32() * 0.1 + 0.9;
    level.play_sound(pos.center(), name, SoundCategory::Blocks, 1.0, pitch, None);
}

/// `onBlockActivated`.
pub fn use_block(level: &mut Level, pos: BlockPos, state: BlockStateId, player_facing: Direction) -> Interaction {
    let r = registry();
    // Postes de travail : table d'enchantement, enclumes, alambic.
    match r.block_of(state).name.as_str() {
        "enchanting_table" => return Interaction::Open { ty: WindowType::Enchanting, title: "Enchant".into(), positions: vec![pos] },
        "anvil" | "chipped_anvil" | "damaged_anvil" => {
            return Interaction::Open { ty: WindowType::Anvil, title: "Repair & Name".into(), positions: vec![pos] }
        }
        "brewing_stand" => {
            if level.block_entity(pos).is_none() {
                level.set_block_entity(pos, crate::brewing::new_brewing());
            }
            return Interaction::Open { ty: WindowType::Brewing, title: "Brewing Stand".into(), positions: vec![pos] };
        }
        _ => {}
    }
    match info(state).kind {
        Kind::Door { iron: false } => {
            let open = prop(state, "open") != "true";
            level.set_block(pos, with_bool(state, "open", open), UPDATE_NEIGHBORS);
            toggle_sound(level, pos, open, true, "door");
            Interaction::Consumed
        }
        Kind::Trapdoor { iron: false } => {
            let open = prop(state, "open") != "true";
            level.set_block(pos, with_bool(state, "open", open), UPDATE_NEIGHBORS);
            toggle_sound(level, pos, open, true, "trapdoor");
            Interaction::Consumed
        }
        Kind::FenceGate => {
            let s = if prop(state, "open") == "true" {
                with_bool(state, "open", false)
            } else {
                let mut s = state;
                if dir_prop(s, "facing") == player_facing.opposite() {
                    s = with(s, "facing", player_facing.name());
                }
                with_bool(s, "open", true)
            };
            let open = prop(s, "open") == "true";
            level.set_block(pos, s, UPDATE_NEIGHBORS);
            toggle_sound(level, pos, open, true, "gate");
            Interaction::Consumed
        }
        Kind::Lever => {
            let on = prop(state, "powered") != "true";
            level.set_block(pos, with_bool(state, "powered", on), UPDATE_NEIGHBORS);
            level.play_sound(pos.center(), "block.lever.click", SoundCategory::Blocks, 0.3, if on { 0.6 } else { 0.5 }, None);
            Interaction::Consumed
        }
        Kind::Button { wooden } => {
            if prop(state, "powered") == "true" {
                return Interaction::Consumed;
            }
            level.set_block(pos, with_bool(state, "powered", true), UPDATE_NEIGHBORS);
            level.schedule_tick(pos, if wooden { 30 } else { 20 });
            let snd = if wooden { "block.wooden_button.click_on" } else { "block.stone_button.click_on" };
            level.play_sound(pos.center(), snd, SoundCategory::Blocks, 0.3, 0.6, None);
            Interaction::Consumed
        }
        Kind::CraftingTable => Interaction::Open { ty: WindowType::Crafting, title: "Crafting".into(), positions: vec![pos] },
        Kind::Furnace => {
            let title = r.block_of(state).display_name.clone();
            Interaction::Open { ty: WindowType::Furnace, title, positions: vec![pos] }
        }
        Kind::Barrel => Interaction::Open { ty: WindowType::Chest { rows: 3 }, title: "Barrel".into(), positions: vec![pos] },
        Kind::Chest => {
            // Bloqué par un bloc opaque au-dessus (`isChestBlockedAt`).
            if r.is_opaque(level.get(pos.up())) {
                return Interaction::Consumed;
            }
            if prop(state, "type") != "single" {
                let other = pos.relative(chest_attached_dir(state));
                let os = level.get(other);
                if r.block_id_of(os) == r.block_id_of(state) && !r.is_opaque(level.get(other.up())) {
                    // Le coffre de type « right » est la moitié supérieure (TileEntityMerger FIRST).
                    let (first, second) = if prop(state, "type") == "right" { (pos, other) } else { (other, pos) };
                    return Interaction::Open {
                        ty: WindowType::Chest { rows: 6 },
                        title: "Large Chest".into(),
                        positions: vec![first, second],
                    };
                }
                if r.is_opaque(level.get(other.up())) {
                    return Interaction::Consumed;
                }
            }
            Interaction::Open { ty: WindowType::Chest { rows: 3 }, title: "Chest".into(), positions: vec![pos] }
        }
        Kind::Bed => {
            let foot = if prop(state, "part") == "head" { pos.relative(dir_prop(state, "facing").opposite()) } else { pos };
            Interaction::Sleep(foot)
        }
        _ => Interaction::Pass,
    }
}

// ------------------------------------------------------------------ ticks

fn ctx_free(state: BlockStateId) -> bool {
    crate::entity::can_fall_through(state)
}

/// Tick programmé (`Block.tick`).
pub fn scheduled_tick(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    if crate::fluid::scheduled_tick(level, pos, state) || crate::redstone::scheduled_tick(level, pos, state) {
        return;
    }
    match info(state).kind {
        _ if falls(state) => {
            if pos.y > 0 && ctx_free(level.get(pos.down())) {
                entity::start_falling(level, pos, state);
            }
        }
        Kind::Button { wooden } => {
            if prop(state, "powered") == "true" {
                level.set_block(pos, with_bool(state, "powered", false), UPDATE_NEIGHBORS);
                let snd = if wooden { "block.wooden_button.click_off" } else { "block.stone_button.click_off" };
                level.play_sound(pos.center(), snd, SoundCategory::Blocks, 0.3, 0.5, None);
            }
        }
        Kind::Leaves => {
            let d = leaves_distance(level, pos);
            let ns = with(state, "distance", &d.to_string());
            if ns != state {
                level.set_block(pos, ns, UPDATE_NEIGHBORS);
            }
        }
        Kind::Fire if name(state) == "fire" => fire_tick(level, pos, state),
        _ => {}
    }
}

fn is_log(s: BlockStateId) -> bool {
    let n = name(s);
    n.ends_with("_log") || n.ends_with("_wood") || n.ends_with("_stem") || n.ends_with("_hyphae")
}

/// `LeavesBlock.updateDistance` : min des voisins + 1 (bûches = 0).
fn leaves_distance(level: &Level, pos: BlockPos) -> i32 {
    let mut d = 7;
    for dir in Direction::ALL {
        let s = level.get(pos.relative(dir));
        let nd = if is_log(s) {
            0
        } else if info(s).kind == Kind::Leaves {
            registry().prop_int(s, "distance").unwrap_or(7)
        } else {
            7
        };
        d = d.min(nd + 1);
        if d == 1 {
            break;
        }
    }
    d
}

/// Distance réelle (BFS ≤ 6) à une bûche à travers les feuilles : protège les feuilles générées
/// sans distance renseignée d'un déclin erroné.
fn leaves_true_distance(level: &Level, pos: BlockPos) -> i32 {
    let mut frontier = vec![pos];
    let mut seen = rustc_hash::FxHashSet::default();
    seen.insert(pos);
    for dist in 1..=6 {
        let mut next = Vec::new();
        for p in frontier {
            for d in Direction::ALL {
                let q = p.relative(d);
                if !seen.insert(q) {
                    continue;
                }
                let s = level.get(q);
                if is_log(s) {
                    return dist;
                }
                if info(s).kind == Kind::Leaves {
                    next.push(q);
                }
            }
        }
        frontier = next;
    }
    7
}

/// Assombrissement du ciel selon l'heure (`calculateSkylightSubtracted`).
pub fn sky_darken(day_time: u64, raining: bool) -> u8 {
    let d0 = ((day_time % 24000) as f64 / 24000.0 - 0.25).rem_euclid(1.0);
    let d1 = 0.5 - (d0 * std::f64::consts::PI).cos() / 2.0;
    let angle = ((d0 * 2.0 + d1) / 3.0) as f32;
    let mut f1 = 1.0 - ((angle * std::f32::consts::TAU).cos() * 2.0 + 0.5);
    f1 = f1.clamp(0.0, 1.0);
    f1 = 1.0 - f1;
    if raining {
        f1 *= 1.0 - 5.0 / 16.0;
    }
    ((1.0 - f1) * 11.0) as u8
}

/// Tick aléatoire (`randomTick`).
pub fn random_tick(level: &mut Level, pos: BlockPos, state: BlockStateId) {
    if crate::fluid::random_tick(level, pos, state) || crate::growth::random_tick(level, pos, state) {
        return;
    }
    let r = registry();
    match info(state).kind {
        Kind::SnowyDirt => {
            let up = level.get(pos.up());
            let snowy_ok = |s: BlockStateId, w: &Level, p: BlockPos| {
                if name(s) == "snow" && prop(s, "layers") == "1" {
                    return true;
                }
                if matches!(fluid_at(w, p), Some(f) if f.amount == 8) {
                    return false;
                }
                r.light_opacity(s) < 15
            };
            if !snowy_ok(up, level, pos.up()) {
                if name(state) != "podzol" {
                    level.set_block(pos, r.default_state("dirt"), UPDATE_NEIGHBORS);
                }
                return;
            }
            let darken = sky_darken(level.day_time, level.raining);
            if level.light_at(pos.up(), darken) >= 9 && name(state) != "podzol" {
                for _ in 0..4 {
                    let p = pos.offset(level.rng.next_int(3) - 1, level.rng.next_int(5) - 3, level.rng.next_int(3) - 1);
                    if name(level.get(p)) == "dirt" {
                        let pu = level.get(p.up());
                        if snowy_ok(pu, level, p.up()) && !matches!(fluid_at(level, p.up()), Some(f) if f.kind == FluidKind::Water) {
                            let ns = with_bool(r.block_of(state).default_state, "snowy", name(pu) == "snow");
                            level.set_block(p, ns, UPDATE_NEIGHBORS);
                        }
                    }
                }
            }
        }
        Kind::Leaves => {
            if prop(state, "persistent") == "true" || prop(state, "distance") != "7" {
                return;
            }
            let d = leaves_true_distance(level, pos);
            if d < 7 {
                level.set_block(pos, with(state, "distance", &d.to_string()), UPDATE_NEIGHBORS);
            } else {
                level.destroy_block(pos, true, None);
            }
        }
        Kind::Crop => {
            let raw_light = level.light_at(pos, 0);
            if raw_light < 9 {
                return;
            }
            let age = r.prop_int(state, "age").unwrap_or(0);
            let max = if name(state) == "beetroots" { 3 } else { 7 };
            if age < max {
                if name(state) == "beetroots" && level.rng.next_int(3) != 0 {
                    return;
                }
                let f = growth_chance(level, pos, r.block_id_of(state));
                if level.rng.next_int((25.0 / f) as i32 + 1) == 0 {
                    level.set_block(pos, with(state, "age", &(age + 1).to_string()), UPDATE_NEIGHBORS);
                }
            }
        }
        Kind::SugarCane | Kind::Cactus => {
            if !r.is_air(level.get(pos.up())) {
                return;
            }
            let mut i = 1;
            while r.block_id_of(level.get(pos.offset(0, -i, 0))) == r.block_id_of(state) {
                i += 1;
            }
            if i < 3 {
                let age = r.prop_int(state, "age").unwrap_or(0);
                if age == 15 {
                    let base = r.block_of(state).default_state;
                    if can_survive(level, base, pos.up()) {
                        level.set_block(pos.up(), base, UPDATE_NEIGHBORS);
                    } else if info(state).kind == Kind::Cactus {
                        // Cactus qui pousse contre un bloc : casse immédiate (vanilla).
                        level.set_block(pos.up(), base, 0);
                        level.destroy_block(pos.up(), true, None);
                    }
                    level.set_block(pos, with(state, "age", "0"), 0);
                } else {
                    level.set_block(pos, with(state, "age", &(age + 1).to_string()), 0);
                }
            }
        }
        Kind::NetherWart => {
            let age = r.prop_int(state, "age").unwrap_or(0);
            if age < 3 && level.rng.next_int(10) == 0 {
                level.set_block(pos, with(state, "age", &(age + 1).to_string()), UPDATE_NEIGHBORS);
            }
        }
        Kind::Ice => {
            let bl = level.chunks.get(&pos.chunk()).map(|c| {
                let (x, y, z) = pos.local();
                c.block_light(x, y, z)
            });
            if bl.unwrap_or(0) as i32 > 11 - r.light_opacity(state) as i32 {
                let ns = if level.dimension == voxel_core::Dimension::Nether { AIR } else { r.default_state("water") };
                level.set_block(pos, ns, UPDATE_NEIGHBORS);
            }
        }
        Kind::SnowLayer => {
            let bl = level.chunks.get(&pos.chunk()).map(|c| {
                let (x, y, z) = pos.local();
                c.block_light(x, y, z)
            });
            if bl.unwrap_or(0) > 11 {
                level.set_block(pos, AIR, UPDATE_NEIGHBORS);
            }
        }
        Kind::Farmland => {
            let wet = (-4..=4).any(|dx| {
                (-4..=4)
                    .any(|dz| (0..=1).any(|dy| matches!(fluid_at(level, pos.offset(dx, dy, dz)), Some(f) if f.kind == FluidKind::Water)))
            });
            let m = r.prop_int(state, "moisture").unwrap_or(0);
            if wet || level.raining && level.height_at(pos.x, pos.z) <= pos.y + 1 {
                if m < 7 {
                    level.set_block(pos, with(state, "moisture", "7"), 0);
                }
            } else if m > 0 {
                level.set_block(pos, with(state, "moisture", &(m - 1).to_string()), 0);
            } else if info(level.get(pos.up())).kind != Kind::Crop {
                level.set_block(pos, r.default_state("dirt"), UPDATE_NEIGHBORS);
            }
        }
        Kind::Fire if name(state) == "fire" => {
            // Les ticks programmés ne sont pas sauvegardés : un tick aléatoire relance le feu.
            let d = 30 + level.rng.next_int(10) as u32;
            level.schedule_tick(pos, d);
        }
        _ => {}
    }
}

/// `CropsBlock.getGrowthChance`.
fn growth_chance(level: &Level, pos: BlockPos, block: BlockId) -> f32 {
    let r = registry();
    let mut f = 1.0f32;
    let below = pos.down();
    for i in -1..=1 {
        for j in -1..=1 {
            let s = level.get(below.offset(i, 0, j));
            let mut f1 = 0.0;
            if name(s) == "farmland" {
                f1 = if r.prop_int(s, "moisture").unwrap_or(0) > 0 { 3.0 } else { 1.0 };
            }
            if i != 0 || j != 0 {
                f1 /= 4.0;
            }
            f += f1;
        }
    }
    let is = |p: BlockPos| r.block_id_of(level.get(p)) == block;
    let (n, s, w, e) = (pos.north(), pos.south(), pos.west(), pos.east());
    let flag = is(w) || is(e);
    let flag1 = is(n) || is(s);
    let diagonal = is(w.north()) || is(e.north()) || is(e.south()) || is(w.south());
    if (flag && flag1) || diagonal {
        f /= 2.0;
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_core::{Chunk, ChunkPos};

    pub fn test_level() -> Level {
        let mut l = Level::new(voxel_core::Dimension::Overworld, 1);
        for cx in -2..=2 {
            for cz in -2..=2 {
                let mut c = Chunk::new(ChunkPos::new(cx, cz));
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..64 {
                            c.set(x, y, z, 1);
                        }
                    }
                }
                c.status = voxel_core::chunk::ChunkStatus::Full;
                l.chunks.insert(c.pos, Box::new(c));
            }
        }
        l
    }

    fn ctx(clicked: BlockPos, face: Direction, cursor: DVec3, yaw: f32, item: &str) -> PlaceCtx {
        PlaceCtx {
            clicked,
            face,
            cursor,
            pos: clicked.relative(face),
            replace_clicked: false,
            yaw,
            pitch: 0.0,
            sneaking: false,
            item: registry().item_id(item),
        }
    }

    fn place(l: &mut Level, c: &PlaceCtx, block: &str) -> Option<BlockStateId> {
        let b = registry().block_by_name(block).unwrap().id;
        let s = placement_state(l, b, c)?;
        l.set_block(c.pos, s, UPDATE_NEIGHBORS);
        on_placed(l, c.pos, s);
        Some(l.get(c.pos))
    }

    #[test]
    fn stairs_facing_half_and_shape() {
        let mut l = test_level();
        let r = registry();
        // Regard vers le nord (yaw 180), clic sur le dessus : marche « bottom » orientée nord.
        let c = ctx(BlockPos::new(0, 63, 0), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 180.0, "oak_stairs");
        let s = place(&mut l, &c, "oak_stairs").unwrap();
        assert_eq!(r.prop(s, "facing"), Some("north"));
        assert_eq!(r.prop(s, "half"), Some("bottom"));
        // Clic sur la moitié haute d'une face latérale : « top ».
        let c = ctx(BlockPos::new(3, 64, 0), Direction::West, DVec3::new(0.0, 0.8, 0.5), 90.0, "oak_stairs");
        l.set_block(BlockPos::new(3, 64, 0), 1, 0);
        let s = place(&mut l, &c, "oak_stairs").unwrap();
        assert_eq!(r.prop(s, "half"), Some("top"));
        assert_eq!(r.prop(s, "facing"), Some("west"));
        // Coin : escalier nord + escalier est devant -> forme extérieure.
        let a = r.state_with("oak_stairs", &[("facing", "north")]).unwrap();
        l.set_block(BlockPos::new(10, 64, 10), a, UPDATE_NEIGHBORS);
        let b = r.state_with("oak_stairs", &[("facing", "east")]).unwrap();
        l.set_block(BlockPos::new(10, 64, 9), b, UPDATE_NEIGHBORS);
        assert_eq!(r.prop(l.get(BlockPos::new(10, 64, 10)), "shape"), Some("outer_right"));
    }

    #[test]
    fn slabs_top_bottom_double() {
        let mut l = test_level();
        let r = registry();
        let c = ctx(BlockPos::new(0, 63, 0), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "oak_slab");
        let s = place(&mut l, &c, "oak_slab").unwrap();
        assert_eq!(r.prop(s, "type"), Some("bottom"));
        // Clic sur le dessus de la dalle basse avec la même dalle : double.
        let slab = l.get(BlockPos::new(0, 64, 0));
        let mut c2 = ctx(BlockPos::new(0, 64, 0), Direction::Up, DVec3::new(0.5, 0.5, 0.5), 0.0, "oak_slab");
        assert!(can_be_replaced(slab, r.block_by_name("oak_slab").unwrap().id, &c2, true));
        c2.pos = c2.clicked;
        c2.replace_clicked = true;
        let s = place(&mut l, &c2, "oak_slab").unwrap();
        assert_eq!(r.prop(s, "type"), Some("double"));
        // Face latérale, moitié haute : dalle haute.
        l.set_block(BlockPos::new(5, 64, 5), 1, 0);
        let c3 = ctx(BlockPos::new(5, 64, 5), Direction::East, DVec3::new(1.0, 0.75, 0.5), 90.0, "oak_slab");
        assert_eq!(r.prop(place(&mut l, &c3, "oak_slab").unwrap(), "type"), Some("top"));
    }

    #[test]
    fn log_axis_and_wall_torch() {
        let mut l = test_level();
        let r = registry();
        l.set_block(BlockPos::new(0, 64, 0), 1, 0);
        let c = ctx(BlockPos::new(0, 64, 0), Direction::East, DVec3::new(1.0, 0.5, 0.5), 90.0, "oak_log");
        assert_eq!(r.prop(place(&mut l, &c, "oak_log").unwrap(), "axis"), Some("x"));
        let c = ctx(BlockPos::new(0, 63, 3), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "oak_log");
        assert_eq!(r.prop(place(&mut l, &c, "oak_log").unwrap(), "axis"), Some("y"));
        // Torche sur la face sud d'un mur : torche murale orientée sud.
        l.set_block(BlockPos::new(4, 65, 4), 1, 0);
        let c = ctx(BlockPos::new(4, 65, 4), Direction::South, DVec3::new(0.5, 0.5, 1.0), 180.0, "torch");
        let s = place(&mut l, &c, "torch").unwrap();
        assert_eq!(r.block_of(s).name, "wall_torch");
        assert_eq!(r.prop(s, "facing"), Some("south"));
        // Torche au sol.
        let c = ctx(BlockPos::new(6, 63, 6), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "torch");
        assert_eq!(r.block_of(place(&mut l, &c, "torch").unwrap()).name, "torch");
        // Retirer le support : la torche murale tombe (objet torche lâché).
        l.set_block(BlockPos::new(4, 65, 4), AIR, UPDATE_NEIGHBORS);
        assert!(r.is_air(l.get(BlockPos::new(4, 65, 5))));
        assert!(l.entities.map.values().any(|e| matches!(&e.data, entity::EntityData::Item { stack, .. } if stack.name() == "torch")));
    }

    #[test]
    fn doors_beds_and_plants() {
        let mut l = test_level();
        let r = registry();
        let c = ctx(BlockPos::new(0, 63, 0), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "oak_door");
        let s = place(&mut l, &c, "oak_door").unwrap();
        assert_eq!(r.prop(s, "half"), Some("lower"));
        let up = l.get(BlockPos::new(0, 65, 0));
        assert_eq!(r.prop(up, "half"), Some("upper"));
        // Ouvrir la porte synchronise la moitié haute.
        use_block(&mut l, BlockPos::new(0, 64, 0), s, Direction::South);
        assert_eq!(r.prop(l.get(BlockPos::new(0, 65, 0)), "open"), Some("true"));
        // Casser le bas retire le haut.
        l.destroy_block(BlockPos::new(0, 64, 0), true, None);
        assert!(r.is_air(l.get(BlockPos::new(0, 65, 0))));
        // Lit : 2 blocs.
        let c = ctx(BlockPos::new(5, 63, 5), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "red_bed");
        place(&mut l, &c, "red_bed").unwrap();
        assert_eq!(r.prop(l.get(BlockPos::new(5, 64, 6)), "part"), Some("head"));
        // Fleur : pas sur la pierre, oui sur l'herbe.
        let c = ctx(BlockPos::new(8, 63, 8), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "poppy");
        assert!(placement_state(&l, r.block_by_name("poppy").unwrap().id, &c).is_none());
        l.set_block(BlockPos::new(8, 63, 8), r.default_state("grass_block"), 0);
        assert!(placement_state(&l, r.block_by_name("poppy").unwrap().id, &c).is_some());
    }

    #[test]
    fn fences_connect_and_chests_pair() {
        let mut l = test_level();
        let r = registry();
        let f = r.block_by_name("oak_fence").unwrap().id;
        let c = ctx(BlockPos::new(0, 63, 0), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "oak_fence");
        let s = placement_state(&l, f, &c).unwrap();
        l.set_block(c.pos, s, UPDATE_NEIGHBORS);
        let c = ctx(BlockPos::new(1, 63, 0), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "oak_fence");
        let s2 = placement_state(&l, f, &c).unwrap();
        l.set_block(c.pos, s2, UPDATE_NEIGHBORS);
        assert_eq!(r.prop(l.get(BlockPos::new(0, 64, 0)), "east"), Some("true"));
        assert_eq!(r.prop(l.get(BlockPos::new(1, 64, 0)), "west"), Some("true"));
        // Coffres côte à côte -> coffre double.
        let ch = r.block_by_name("chest").unwrap().id;
        let c = ctx(BlockPos::new(5, 63, 5), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "chest");
        let a = placement_state(&l, ch, &c).unwrap();
        l.set_block(c.pos, a, UPDATE_NEIGHBORS);
        let c = ctx(BlockPos::new(6, 63, 5), Direction::Up, DVec3::new(0.5, 1.0, 0.5), 0.0, "chest");
        let b = placement_state(&l, ch, &c).unwrap();
        l.set_block(c.pos, b, UPDATE_NEIGHBORS);
        let ta = r.prop(l.get(BlockPos::new(5, 64, 5)), "type").unwrap();
        let tb = r.prop(l.get(BlockPos::new(6, 64, 5)), "type").unwrap();
        assert!(ta != "single" && tb != "single" && ta != tb, "{ta} {tb}");
        let cs = l.get(BlockPos::new(5, 64, 5));
        assert!(matches!(
            use_block(&mut l, BlockPos::new(5, 64, 5), cs, Direction::North),
            Interaction::Open { ty: WindowType::Chest { rows: 6 }, .. }
        ));
    }

    #[test]
    fn sand_falls_and_lands() {
        let mut l = test_level();
        let r = registry();
        let sand = r.default_state("sand");
        l.set_block(BlockPos::new(0, 70, 0), sand, UPDATE_NEIGHBORS);
        on_placed(&mut l, BlockPos::new(0, 70, 0), sand);
        let ticking: rustc_hash::FxHashSet<ChunkPos> = [ChunkPos::new(0, 0)].into_iter().collect();
        for _ in 0..80 {
            l.tick(&ticking);
        }
        assert!(r.is_air(l.get(BlockPos::new(0, 70, 0))));
        assert_eq!(l.get(BlockPos::new(0, 64, 0)), sand);
    }
    #[test]
    fn anvil_and_dragon_egg_fall() {
        let mut l = test_level();
        let r = registry();
        let ticking: rustc_hash::FxHashSet<ChunkPos> = [ChunkPos::new(0, 0)].into_iter().collect();
        for (x, n) in [(0, "anvil"), (2, "dragon_egg")] {
            let s = r.default_state(n);
            l.set_block(BlockPos::new(x, 70, 0), s, UPDATE_NEIGHBORS);
            on_placed(&mut l, BlockPos::new(x, 70, 0), s);
        }
        for _ in 0..80 {
            l.tick(&ticking);
        }
        assert_eq!(name(l.get(BlockPos::new(0, 64, 0))), "anvil");
        assert_eq!(name(l.get(BlockPos::new(2, 64, 0))), "dragon_egg");
        assert!(r.is_air(l.get(BlockPos::new(0, 70, 0))));
    }

    #[test]
    fn unsupported_blocks_pop_off() {
        let mut l = test_level();
        let r = registry();
        // Répéteur : retiré quand la pierre dessous disparaît.
        let rep = BlockPos::new(0, 64, 0);
        l.set_block(rep, r.default_state("repeater"), UPDATE_NEIGHBORS);
        l.set_block(rep.down(), AIR, UPDATE_NEIGHBORS);
        assert!(r.is_air(l.get(rep)));
        // Liane accrochée au nord : retirée avec son support.
        let v = BlockPos::new(4, 66, 4);
        l.set_block(v.north(), r.default_state("oak_planks"), 0);
        let c = PlaceCtx { pos: v, ..ctx(v.north(), Direction::South, DVec3::new(0.5, 0.5, 1.0), 180.0, "vine") };
        let s = place(&mut l, &c, "vine").expect("liane posée contre les planches");
        assert_eq!(r.prop(s, "north"), Some("true"));
        l.set_block(v.north(), AIR, UPDATE_NEIGHBORS);
        assert!(r.is_air(l.get(v)), "liane sans support");
        // Lanterne visée par dessous : accrochée ; tombe si le plafond disparaît.
        let ceil = BlockPos::new(6, 67, 6);
        l.set_block(ceil, r.default_state("stone"), 0);
        let mut c = ctx(ceil, Direction::Down, DVec3::new(0.5, 0.0, 0.5), 0.0, "lantern");
        c.pitch = -60.0;
        let s = place(&mut l, &c, "lantern").expect("lanterne accrochée");
        assert_eq!(r.prop(s, "hanging"), Some("true"));
        l.set_block(ceil, AIR, UPDATE_NEIGHBORS);
        assert!(r.is_air(l.get(ceil.down())));
        // Terre labourée : redevient terre sous un bloc solide.
        let f = BlockPos::new(8, 63, 8);
        l.set_block(f, r.default_state("farmland"), 0);
        l.set_block(f.up(), r.default_state("stone"), UPDATE_NEIGHBORS);
        assert_eq!(name(l.get(f)), "dirt");
    }
}
