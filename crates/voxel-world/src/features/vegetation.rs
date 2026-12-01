//! Végétation 1.16.5 : `RandomPatchFeature` (herbes, fleurs, plantes hautes, cactus, canne à
//! sucre, citrouilles, champignons, nénuphars, buissons morts, baies), fleurs par biome,
//! herbes marines, kelp, lianes de jungle, pics de glace, disques sous-marins, rochers moussus.
use super::{height, Heightmap, TreeWorld};
use crate::biome;
use crate::blocks::{b, blocks_motion, is_air, is_dirt, is_water_block, name, st, stp};
use crate::rng::JavaRandom;
use voxel_core::{registry, BlockPos, BlockStateId};

/// Façon de poser la plante.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placer {
    Simple,
    /// Plante haute (moitiés lower/upper).
    Double,
    /// Colonne (cactus, canne à sucre) : min + nextInt(nextInt(extra + 1) + 1).
    Column(i32, i32),
}

/// Configuration `RandomPatchConfiguration`.
#[derive(Clone, Copy)]
pub struct Patch {
    pub tries: i32,
    pub xs: i32,
    pub ys: i32,
    pub zs: i32,
    pub project: bool,
    pub need_water: bool,
    pub can_replace: bool,
    /// Bloc requis sous la plante (vide = aucun filtre).
    pub whitelist: &'static [&'static str],
}

impl Patch {
    pub const fn new(tries: i32) -> Self {
        Self { tries, xs: 7, ys: 3, zs: 7, project: true, need_water: false, can_replace: false, whitelist: &[] }
    }
    pub const fn no_projection(mut self) -> Self {
        self.project = false;
        self
    }
    pub const fn spread(mut self, xs: i32, ys: i32, zs: i32) -> Self {
        self.xs = xs;
        self.ys = ys;
        self.zs = zs;
        self
    }
    pub const fn need_water(mut self) -> Self {
        self.need_water = true;
        self
    }
    pub const fn whitelist(mut self, w: &'static [&'static str]) -> Self {
        self.whitelist = w;
        self
    }
}

/// `canSurvive` simplifié selon le type de plante.
pub fn can_survive(w: &dyn TreeWorld, s: BlockStateId, p: BlockPos) -> bool {
    let below = w.get_block(p.down());
    let bn = name(below);
    let n = name(s);
    match n {
        "cactus" => {
            if !(bn == "sand" || bn == "red_sand" || bn == "cactus") {
                return false;
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let q = w.get_block(p.offset(dx, 0, dz));
                if blocks_motion(q) || crate::blocks::is_lava(q) {
                    return false;
                }
            }
            true
        }
        "sugar_cane" => {
            if bn == "sugar_cane" {
                return true;
            }
            if !(is_dirt(below) || bn == "sand" || bn == "red_sand") {
                return false;
            }
            [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dz)| {
                let q = w.get_block(p.down().offset(dx, 0, dz));
                crate::blocks::is_water(q) || name(q) == "frosted_ice"
            })
        }
        "dead_bush" => {
            bn == "sand" || bn == "red_sand" || bn.ends_with("terracotta") || bn == "dirt" || bn == "coarse_dirt" || bn == "podzol"
        }
        "lily_pad" => is_water_block(below) || bn == "ice",
        "brown_mushroom" | "red_mushroom" => {
            if bn == "mycelium" || bn == "podzol" {
                return true;
            }
            // Lumière < 13 : approximée par un couvert opaque au-dessus (grottes, sous-bois).
            registry().is_opaque(below)
                && (1..=24).any(|dy| registry().is_opaque(w.get_block(p.offset(0, dy, 0))) || is_leafy(w.get_block(p.offset(0, dy, 0))))
        }
        "pumpkin" | "melon" => !is_air(below) && blocks_motion(below),
        "crimson_fungus" | "warped_fungus" | "crimson_roots" | "warped_roots" | "nether_sprouts" => {
            matches!(bn, "crimson_nylium" | "warped_nylium" | "soul_soil" | "netherrack" | "mycelium" | "grass_block" | "dirt" | "podzol")
        }
        "chorus_flower" | "chorus_plant" => bn == "end_stone",
        _ => matches!(bn, "grass_block" | "dirt" | "coarse_dirt" | "podzol" | "farmland"),
    }
}

fn is_leafy(s: BlockStateId) -> bool {
    crate::blocks::is_leaves(s)
}

/// `RandomPatchFeature.place`.
pub fn random_patch(
    w: &mut dyn TreeWorld,
    r: &mut JavaRandom,
    pos: BlockPos,
    state: &dyn Fn(&mut JavaRandom, BlockPos) -> BlockStateId,
    cfg: &Patch,
    placer: Placer,
) -> bool {
    let s = state(r, pos);
    let bp = if cfg.project { BlockPos::new(pos.x, height(w, Heightmap::WorldSurface, pos.x, pos.z), pos.z) } else { pos };
    let mut placed = 0;
    for _ in 0..cfg.tries {
        let dx = r.next_int_bounded(cfg.xs + 1) - r.next_int_bounded(cfg.xs + 1);
        let dy = r.next_int_bounded(cfg.ys + 1) - r.next_int_bounded(cfg.ys + 1);
        let dz = r.next_int_bounded(cfg.zs + 1) - r.next_int_bounded(cfg.zs + 1);
        let p = bp.offset(dx, dy, dz);
        if !(1..255).contains(&p.y) {
            continue;
        }
        let cur = w.get_block(p);
        let below = w.get_block(p.down());
        let free = is_air(cur) || (cfg.can_replace && registry().has_flag(cur, voxel_core::registry::flags::REPLACEABLE));
        if !free || !can_survive(w, s, p) {
            continue;
        }
        if !cfg.whitelist.is_empty() && !cfg.whitelist.contains(&name(below)) {
            continue;
        }
        if cfg.need_water {
            let d = p.down();
            let wet = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(a, c)| crate::blocks::is_water(w.get_block(d.offset(a, 0, c))));
            if !wet {
                continue;
            }
        }
        match placer {
            Placer::Simple => w.set_block(p, s),
            Placer::Double => {
                if is_air(w.get_block(p.up())) {
                    let reg = registry();
                    w.set_block(p, reg.set_prop(s, "half", "lower"));
                    w.set_block(p.up(), reg.set_prop(s, "half", "upper"));
                } else {
                    continue;
                }
            }
            Placer::Column(min, extra) => {
                let t = r.next_int_bounded(extra + 1);
                let n = min + r.next_int_bounded(t + 1);
                for j in 0..n {
                    w.set_block(p.offset(0, j, 0), s);
                }
            }
        }
        placed += 1;
    }
    placed > 0
}

/// Fleurs selon le biome (`DEFAULT`, `PLAIN`, `FOREST_FLOWER`, marais, savane...).
pub fn flower_for(bio: i32, r: &mut JavaRandom, p: BlockPos) -> BlockStateId {
    use biome::id::*;
    match bio {
        PLAINS | SUNFLOWER_PLAINS => {
            let d = biome::biome_info_noise(p.x as f64 / 200.0, p.z as f64 / 200.0);
            if d < -0.8 {
                st(["orange_tulip", "red_tulip", "pink_tulip", "white_tulip"][r.next_int_bounded(4) as usize])
            } else if r.next_int_bounded(3) > 0 {
                st(["poppy", "azure_bluet", "oxeye_daisy", "cornflower"][r.next_int_bounded(4) as usize])
            } else {
                st("dandelion")
            }
        }
        FLOWER_FOREST => {
            const F: [&str; 11] = [
                "dandelion",
                "poppy",
                "allium",
                "azure_bluet",
                "red_tulip",
                "orange_tulip",
                "white_tulip",
                "pink_tulip",
                "oxeye_daisy",
                "cornflower",
                "lily_of_the_valley",
            ];
            let d = ((1.0 + biome::biome_info_noise(p.x as f64 / 48.0, p.z as f64 / 48.0)) / 2.0).clamp(0.0, 0.9999);
            st(F[(d * F.len() as f64) as usize])
        }
        SWAMP | SWAMP_HILLS => st("blue_orchid"),
        FOREST | WOODED_HILLS | BIRCH_FOREST | BIRCH_FOREST_HILLS | TALL_BIRCH_FOREST | TALL_BIRCH_HILLS | DARK_FOREST
        | DARK_FOREST_HILLS => {
            // DEFAULT + muguet / bleuet des forêts (1.14+).
            match r.next_int_bounded(5) {
                0 => st("lily_of_the_valley"),
                1 => st("dandelion"),
                _ => st("poppy"),
            }
        }
        _ => {
            if r.next_int_bounded(3) == 0 {
                st("dandelion")
            } else {
                st("poppy")
            }
        }
    }
}

/// Fleurs : origine y = nextInt(h + 32) (ADD_32 + HEIGHTMAP_SQUARE), 64 essais ±7/±3/±7.
pub fn flowers(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, bio: i32, count: i32) {
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let h = height(w, Heightmap::MotionBlocking, x, z);
        let y = r.next_int_bounded(h + 32);
        let cfg = Patch::new(64).no_projection();
        random_patch(w, r, BlockPos::new(x, y, z), &|r, p| flower_for(bio, r, p), &cfg, Placer::Simple);
    }
}

/// Plantes hautes de forêt (lilas, rosier, pivoine) : `FOREST_FLOWER_VEGETATION`.
pub fn tall_flowers(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32) {
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let h = height(w, Heightmap::MotionBlocking, x, z);
        let y = r.next_int_bounded(h + 32);
        let which = ["lilac", "rose_bush", "peony"][r.next_int_bounded(3) as usize];
        let s = st(which);
        let cfg = Patch::new(64).no_projection();
        random_patch(w, r, BlockPos::new(x, y, z), &|_, _| s, &cfg, Placer::Double);
    }
}

/// Patchs d'herbe projetés sur la surface (HEIGHTMAP_DOUBLE_SQUARE puis projection).
/// `fern_weight` : probabilité de fougère sur 4 (taïga : 4/5, jungle : 1/4).
pub fn grass(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32, fern_one_in: i32, ferns_dominant: bool) {
    let c = b();
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let h = height(w, Heightmap::MotionBlocking, x, z);
        let y = if h > 0 { r.next_int_bounded(h * 2) } else { 0 };
        let cfg = Patch::new(32);
        let (g, f) = (c.grass, c.fern);
        let pick = move |r: &mut JavaRandom, _p: BlockPos| {
            if fern_one_in <= 0 {
                g
            } else if ferns_dominant {
                if r.next_int_bounded(fern_one_in) == 0 {
                    g
                } else {
                    f
                }
            } else if r.next_int_bounded(fern_one_in) == 0 {
                f
            } else {
                g
            }
        };
        random_patch(w, r, BlockPos::new(x, y, z), &pick, &cfg, Placer::Simple);
    }
}

/// Plantes doubles (hautes herbes, grandes fougères, tournesols) : ADD_32 + HEIGHTMAP_SQUARE.
pub fn double_plants(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, plant: &str, count: i32) {
    let s = st(plant);
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let h = height(w, Heightmap::MotionBlocking, x, z);
        let y = r.next_int_bounded(h + 32);
        let cfg = Patch::new(64).no_projection();
        random_patch(w, r, BlockPos::new(x, y, z), &|_, _| s, &cfg, Placer::Double);
    }
}

/// Patch générique avec origine `HEIGHTMAP_DOUBLE_SQUARE` (y = nextInt(2h)).
pub fn patch_double_square(
    w: &mut dyn TreeWorld,
    r: &mut JavaRandom,
    origin: BlockPos,
    s: BlockStateId,
    cfg: &Patch,
    placer: Placer,
    count: i32,
) {
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let h = height(w, Heightmap::MotionBlocking, x, z);
        if h == 0 {
            continue;
        }
        let y = r.next_int_bounded(h * 2);
        random_patch(w, r, BlockPos::new(x, y, z), &|_, _| s, cfg, placer);
    }
}

/// Champignons : `BROWN_MUSHROOM_NORMAL` (1/4) et `RED_MUSHROOM_NORMAL` (1/8).
pub fn mushrooms(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, brown_chance: i32, red_chance: i32) {
    let cfg = Patch::new(64).no_projection();
    if brown_chance > 0 && r.next_int_bounded(brown_chance) == 0 {
        patch_double_square(w, r, origin, st("brown_mushroom"), &cfg, Placer::Simple, 1);
    }
    if red_chance > 0 && r.next_int_bounded(red_chance) == 0 {
        patch_double_square(w, r, origin, st("red_mushroom"), &cfg, Placer::Simple, 1);
    }
}

pub fn sugar_cane(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32) {
    let cfg = Patch::new(20).spread(4, 0, 4).no_projection().need_water();
    patch_double_square(w, r, origin, st("sugar_cane"), &cfg, Placer::Column(2, 2), count);
}

pub fn cactus(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32) {
    let cfg = Patch::new(10).no_projection();
    patch_double_square(w, r, origin, st("cactus"), &cfg, Placer::Column(1, 2), count);
}

pub fn dead_bushes(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32) {
    let cfg = Patch::new(4);
    patch_double_square(w, r, origin, b().dead_bush, &cfg, Placer::Simple, count);
}

/// Citrouilles (`PATCH_PUMPKIN`, chance 1/32) ou pastèques (jungle).
pub fn gourds(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, block: &str, chance: i32) {
    if r.next_int_bounded(chance) != 0 {
        return;
    }
    let cfg = Patch::new(64).no_projection().whitelist(&["grass_block"]);
    patch_double_square(w, r, origin, st(block), &cfg, Placer::Simple, 1);
}

pub fn sweet_berries(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, chance: i32) {
    if r.next_int_bounded(chance) != 0 {
        return;
    }
    let s = stp("sweet_berry_bush", &[("age", "3")]);
    let cfg = Patch::new(64).no_projection().whitelist(&["grass_block"]);
    let x = origin.x + r.next_int_bounded(16);
    let z = origin.z + r.next_int_bounded(16);
    let y = height(w, Heightmap::WorldSurface, x, z);
    random_patch(w, r, BlockPos::new(x, y, z), &|_, _| s, &cfg, Placer::Simple);
}

pub fn lily_pads(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32) {
    let cfg = Patch::new(10);
    patch_double_square(w, r, origin, st("lily_pad"), &cfg, Placer::Simple, count);
}

/// `SeagrassFeature` (count positions, probabilité d'herbe haute).
pub fn seagrass(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32, tall_prob: f64) {
    let reg = registry();
    let short = b().seagrass;
    let tall_lower = stp("tall_seagrass", &[("half", "lower")]);
    let tall_upper = stp("tall_seagrass", &[("half", "upper")]);
    for _ in 0..count {
        let ox = origin.x + r.next_int_bounded(16);
        let oz = origin.z + r.next_int_bounded(16);
        let i = r.next_int_bounded(8) - r.next_int_bounded(8);
        let j = r.next_int_bounded(8) - r.next_int_bounded(8);
        let k = height(w, Heightmap::OceanFloor, ox + i, oz + j);
        let p = BlockPos::new(ox + i, k, oz + j);
        if is_water_block(w.get_block(p)) {
            let tall = r.next_double() < tall_prob;
            let below = w.get_block(p.down());
            if !reg.is_full_cube(below) || name(below) == "magma_block" {
                continue;
            }
            if tall {
                if is_water_block(w.get_block(p.up())) {
                    w.set_block(p, tall_lower);
                    w.set_block(p.up(), tall_upper);
                }
            } else {
                w.set_block(p, short);
            }
        }
    }
}

/// `KelpFeature` avec décorateur `COUNT_NOISE_BIASED` (ratio, facteur).
pub fn kelp(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, ratio: f64, factor: f64) {
    let d = biome::biome_info_noise(origin.x as f64 / factor, origin.z as f64 / factor);
    let count = (d * ratio).ceil().max(0.0) as i32;
    let reg = registry();
    let plant = b().kelp_plant;
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let j = height(w, Heightmap::OceanFloor, x, z);
        let mut p = BlockPos::new(x, j, z);
        if !is_water_block(w.get_block(p)) {
            continue;
        }
        let k = 1 + r.next_int_bounded(10);
        for l in 0..=k {
            let ok = is_water_block(w.get_block(p)) && is_water_block(w.get_block(p.up())) && {
                let below = w.get_block(p.down());
                let bn = name(below);
                (reg.is_full_cube(below) && bn != "magma_block") || bn == "kelp_plant" || bn == "kelp"
            };
            if ok {
                if l == k {
                    let age = (r.next_int_bounded(4) + 20).to_string();
                    w.set_block(p, stp("kelp", &[("age", &age)]));
                } else {
                    w.set_block(p, plant);
                }
            } else if l > 0 {
                let below = p.down();
                if name(w.get_block(below)) == "kelp_plant" && name(w.get_block(below.down())) != "kelp" {
                    let age = (r.next_int_bounded(4) + 20).to_string();
                    w.set_block(below, stp("kelp", &[("age", &age)]));
                }
                break;
            }
            p = p.up();
        }
    }
}

/// `VinesFeature` (jungle) : lianes accrochées entre y=64 et 255.
pub fn jungle_vines(w: &mut dyn TreeWorld, r: &mut JavaRandom, origin: BlockPos, count: i32) {
    let reg = registry();
    for _ in 0..count {
        let bx = origin.x + r.next_int_bounded(16);
        let bz = origin.z + r.next_int_bounded(16);
        let top = w.top_hint(bx, bz).max(64);
        for y in 64..256 {
            let dx = r.next_int_bounded(4) - r.next_int_bounded(4);
            let dz = r.next_int_bounded(4) - r.next_int_bounded(4);
            if y > top + 1 {
                continue;
            }
            let p = BlockPos::new(bx + dx, y, bz + dz);
            if !is_air(w.get_block(p)) {
                continue;
            }
            // Directions vanilla (hors DOWN) : up, north, south, west, east.
            for (d, prop) in [((0, 1, 0), "up"), ((0, 0, -1), "north"), ((0, 0, 1), "south"), ((-1, 0, 0), "west"), ((1, 0, 0), "east")] {
                let n = w.get_block(p.offset(d.0, d.1, d.2));
                if reg.is_full_cube(n) && !is_air(n) {
                    w.set_block(p, stp("vine", &[(prop, "true")]));
                    break;
                }
            }
        }
    }
}

/// `IceSpikeFeature`.
pub fn ice_spike(w: &mut dyn TreeWorld, r: &mut JavaRandom, mut pos: BlockPos) -> bool {
    let c = b();
    while is_air(w.get_block(pos)) && pos.y > 2 {
        pos = pos.down();
    }
    if w.get_block(pos) != c.snow_block {
        return false;
    }
    pos = pos.offset(0, r.next_int_bounded(4), 0);
    let i = r.next_int_bounded(4) + 7;
    let j = i / 4 + r.next_int_bounded(2);
    if j > 1 && r.next_int_bounded(60) == 0 {
        pos = pos.offset(0, 10 + r.next_int_bounded(30), 0);
    }
    let ok = |s: BlockStateId| is_air(s) || is_dirt(s) || s == c.snow_block || s == c.ice;
    for k in 0..i {
        let f = (1.0 - k as f32 / i as f32) * j as f32;
        let l = f.ceil() as i32;
        for m in -l..=l {
            let g = m.abs() as f32 - 0.25;
            for n in -l..=l {
                let h = n.abs() as f32 - 0.25;
                if ((m == 0 && n == 0) || g * g + h * h <= f * f) && ((m != -l && m != l && n != -l && n != l) || r.next_float() <= 0.75) {
                    let p = pos.offset(m, k, n);
                    if ok(w.get_block(p)) {
                        w.set_block(p, c.packed_ice);
                    }
                    if k != 0 && l > 1 {
                        let p = pos.offset(m, -k, n);
                        if ok(w.get_block(p)) {
                            w.set_block(p, c.packed_ice);
                        }
                    }
                }
            }
        }
    }
    let k = (j - 1).clamp(0, 1);
    for l in -k..=k {
        for m in -k..=k {
            let mut p = pos.offset(l, -1, m);
            let mut n = 50;
            if l.abs() == 1 && m.abs() == 1 {
                n = r.next_int_bounded(5);
            }
            while p.y > 50 {
                let s = w.get_block(p);
                if !ok(s) && s != c.packed_ice {
                    break;
                }
                w.set_block(p, c.packed_ice);
                p = p.down();
                n -= 1;
                if n <= 0 {
                    p = p.offset(0, -(r.next_int_bounded(5) + 1), 0);
                    n = r.next_int_bounded(5);
                }
            }
        }
    }
    true
}

/// `IcePatchFeature` (rayon 2) : glace compactée en surface.
pub fn ice_patch(w: &mut dyn TreeWorld, r: &mut JavaRandom, mut pos: BlockPos, radius: i32) -> bool {
    let c = b();
    while is_air(w.get_block(pos)) && pos.y > 2 {
        pos = pos.down();
    }
    if w.get_block(pos) != c.snow_block {
        return false;
    }
    let i = r.next_int_bounded(radius) + 2;
    for j in pos.x - i..=pos.x + i {
        for k in pos.z - i..=pos.z + i {
            let (l, m) = (j - pos.x, k - pos.z);
            if l * l + m * m <= i * i {
                for n in pos.y - 1..=pos.y + 1 {
                    let p = BlockPos::new(j, n, k);
                    let s = w.get_block(p);
                    if is_dirt(s) || s == c.snow_block || s == c.ice {
                        w.set_block(p, c.packed_ice);
                    }
                }
            }
        }
    }
    true
}

/// `DiskReplaceFeature` (sable, argile, gravier sous l'eau).
#[allow(clippy::too_many_arguments)]
pub fn disk(
    w: &mut dyn TreeWorld,
    r: &mut JavaRandom,
    origin: BlockPos,
    state: BlockStateId,
    radius: (i32, i32),
    half: i32,
    targets: &[&str],
    count: i32,
) {
    for _ in 0..count {
        let x = origin.x + r.next_int_bounded(16);
        let z = origin.z + r.next_int_bounded(16);
        let y = height(w, Heightmap::OceanFloor, x, z);
        let pos = BlockPos::new(x, y, z);
        if !crate::blocks::is_water(w.get_block(pos)) {
            continue;
        }
        let i = radius.0 + if radius.1 == 0 { 0 } else { r.next_int_bounded(radius.1 + 1) };
        for j in pos.x - i..=pos.x + i {
            for k in pos.z - i..=pos.z + i {
                let (l, m) = (j - pos.x, k - pos.z);
                if l * l + m * m <= i * i {
                    for n in pos.y - half..=pos.y + half {
                        let p = BlockPos::new(j, n, k);
                        if targets.contains(&name(w.get_block(p))) {
                            w.set_block(p, state);
                        }
                    }
                }
            }
        }
    }
}

/// `ForestRockFeature` (blocs de pierre moussue, taïga géante).
pub fn forest_rock(w: &mut dyn TreeWorld, r: &mut JavaRandom, mut pos: BlockPos) -> bool {
    let c = b();
    while pos.y > 3 {
        let below = w.get_block(pos.down());
        if !is_air(below) && (is_dirt(below) || crate::blocks::is_base_stone(below)) {
            break;
        }
        pos = pos.down();
    }
    if pos.y <= 3 {
        return false;
    }
    for _ in 0..3 {
        let j = r.next_int_bounded(2);
        let k = r.next_int_bounded(2);
        let l = r.next_int_bounded(2);
        let f = (j + k + l) as f32 * 0.333 + 0.5;
        for x in -j..=j {
            for y in -k..=k {
                for z in -l..=l {
                    if ((x * x + y * y + z * z) as f64) <= (f * f) as f64 {
                        w.set_block(pos.offset(x, y, z), c.mossy_cobblestone);
                    }
                }
            }
        }
        pos = pos.offset(-1 + r.next_int_bounded(2), -r.next_int_bounded(2), -1 + r.next_int_bounded(2));
    }
    true
}

/// Bambous (jungle de bambous) : tiges de 5 à 16 avec podzol au pied.
pub fn bamboo(w: &mut dyn TreeWorld, r: &mut JavaRandom, pos: BlockPos, podzol_chance: f32) -> bool {
    let reg = registry();
    if !is_air(w.get_block(pos)) || !matches!(name(w.get_block(pos.down())), "grass_block" | "dirt" | "podzol" | "coarse_dirt") {
        return false;
    }
    let i = r.next_int_bounded(12) + 5;
    if r.next_float() < podzol_chance {
        let j = r.next_int_bounded(4) + 1;
        for k in pos.x - j..=pos.x + j {
            for l in pos.z - j..=pos.z + j {
                let (m, n) = (k - pos.x, l - pos.z);
                if m * m + n * n <= j * j {
                    let yy = height(w, Heightmap::WorldSurface, k, l) - 1;
                    let p = BlockPos::new(k, yy, l);
                    if is_dirt(w.get_block(p)) {
                        w.set_block(p, b().podzol);
                    }
                }
            }
        }
    }
    let base = reg.state_with("bamboo", &[("age", "1"), ("leaves", "none"), ("stage", "0")]).unwrap_or(0);
    let mut top = 0;
    for j in 0..i {
        let p = pos.offset(0, j, 0);
        if !is_air(w.get_block(p)) {
            break;
        }
        w.set_block(p, base);
        top = j;
    }
    if top >= 1 {
        let p = pos.offset(0, top, 0);
        w.set_block(p, reg.set_prop(base, "leaves", "large"));
        w.set_block(p.down(), reg.set_prop(base, "leaves", "large"));
        if top >= 2 {
            w.set_block(p.offset(0, -2, 0), reg.set_prop(base, "leaves", "small"));
        }
    }
    true
}
