//! Arbres 1.16.5 (`TreeFeature`) : trunk placers (straight, fancy, forking, dark oak, giant,
//! mega jungle), foliage placers (blob, fancy, spruce, pine, acacia, dark oak, mega jungle,
//! mega pine, bush), taille minimale (two/three layers), décorateurs (lianes de tronc et de
//! feuillage, cacao, sol en podzol), distance des feuilles, `persistent=false`. Champignons géants.
use super::{height, Heightmap, TreeWorld};
use crate::blocks::{b, is_air, is_dirt, is_leaves, is_log, is_replaceable_plant, is_soil, is_water_block, stp};
use crate::rng::{floor, mth_cos, mth_sin, JavaRandom};
use voxel_core::{registry, BlockPos, BlockStateId};

/// Essences d'arbres disponibles (configurations vanilla de `Features`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreeKind {
    Oak,
    FancyOak,
    Birch,
    /// `SUPER_BIRCH` (forêt de grands bouleaux).
    TallBirch,
    Spruce,
    Pine,
    MegaSpruce,
    MegaPine,
    /// Arbre de jungle avec cacao et lianes.
    Jungle,
    JungleNoVines,
    MegaJungle,
    JungleBush,
    Acacia,
    DarkOak,
    /// Chêne des marais (lianes, pied dans l'eau autorisé).
    Swamp,
}

#[derive(Clone, Copy)]
struct UniformInt(i32, i32);
impl UniformInt {
    fn sample(self, r: &mut JavaRandom) -> i32 {
        self.0 + if self.1 == 0 { 0 } else { r.next_int_bounded(self.1 + 1) }
    }
}

#[derive(Clone, Copy)]
enum Trunk {
    Straight(i32, i32, i32),
    Fancy(i32, i32, i32),
    Forking(i32, i32, i32),
    DarkOak(i32, i32, i32),
    Giant(i32, i32, i32),
    MegaJungle(i32, i32, i32),
}

impl Trunk {
    fn height(self, r: &mut JavaRandom) -> i32 {
        let (a, x, y) = match self {
            Trunk::Straight(a, x, y)
            | Trunk::Fancy(a, x, y)
            | Trunk::Forking(a, x, y)
            | Trunk::DarkOak(a, x, y)
            | Trunk::Giant(a, x, y)
            | Trunk::MegaJungle(a, x, y) => (a, x, y),
        };
        a + r.next_int_bounded(x + 1) + r.next_int_bounded(y + 1)
    }
}

#[derive(Clone, Copy)]
enum Foliage {
    Blob { radius: UniformInt, offset: UniformInt, height: i32 },
    Fancy { radius: UniformInt, offset: UniformInt, height: i32 },
    Bush { radius: UniformInt, offset: UniformInt, height: i32 },
    Spruce { radius: UniformInt, offset: UniformInt, trunk_height: UniformInt },
    Pine { radius: UniformInt, offset: UniformInt, height: UniformInt },
    Acacia { radius: UniformInt, offset: UniformInt },
    DarkOak { radius: UniformInt, offset: UniformInt },
    MegaJungle { radius: UniformInt, offset: UniformInt, height: i32 },
    MegaPine { radius: UniformInt, offset: UniformInt, crown: UniformInt },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Deco {
    TrunkVine,
    LeaveVine,
    Cocoa,
    Podzol,
}

#[derive(Clone, Copy)]
enum MinSize {
    Two(i32, i32, i32),
    Three(i32, i32, i32, i32, i32),
}

struct Config {
    log: &'static str,
    leaves: &'static str,
    trunk: Trunk,
    foliage: Foliage,
    size: MinSize,
    min_clipped: Option<i32>,
    decorators: &'static [Deco],
    max_water_depth: i32,
    heightmap: Heightmap,
    ignore_vines: bool,
}

fn config(kind: TreeKind) -> Config {
    use TreeKind::*;
    let u = |a, b| UniformInt(a, b);
    let base = |log, leaves, trunk, foliage| Config {
        log,
        leaves,
        trunk,
        foliage,
        size: MinSize::Two(1, 0, 1),
        min_clipped: None,
        decorators: &[],
        max_water_depth: 0,
        heightmap: Heightmap::OceanFloor,
        ignore_vines: true,
    };
    let blob = Foliage::Blob { radius: u(2, 0), offset: u(0, 0), height: 3 };
    match kind {
        Oak => base("oak_log", "oak_leaves", Trunk::Straight(4, 2, 0), blob),
        Birch => base("birch_log", "birch_leaves", Trunk::Straight(5, 2, 0), blob),
        TallBirch => base("birch_log", "birch_leaves", Trunk::Straight(5, 2, 6), blob),
        Spruce => Config {
            size: MinSize::Two(2, 0, 2),
            ..base(
                "spruce_log",
                "spruce_leaves",
                Trunk::Straight(5, 2, 1),
                Foliage::Spruce { radius: u(2, 1), offset: u(0, 2), trunk_height: u(1, 1) },
            )
        },
        Pine => Config {
            size: MinSize::Two(2, 0, 2),
            ..base(
                "spruce_log",
                "spruce_leaves",
                Trunk::Straight(6, 4, 0),
                Foliage::Pine { radius: u(1, 0), offset: u(1, 0), height: u(3, 1) },
            )
        },
        Jungle => Config {
            decorators: &[Deco::Cocoa, Deco::TrunkVine, Deco::LeaveVine],
            ..base("jungle_log", "jungle_leaves", Trunk::Straight(4, 8, 0), blob)
        },
        JungleNoVines => base("jungle_log", "jungle_leaves", Trunk::Straight(4, 8, 0), blob),
        MegaJungle => Config {
            size: MinSize::Two(1, 1, 2),
            decorators: &[Deco::TrunkVine, Deco::LeaveVine],
            ignore_vines: false,
            ..base(
                "jungle_log",
                "jungle_leaves",
                Trunk::MegaJungle(10, 2, 19),
                Foliage::MegaJungle { radius: u(2, 0), offset: u(0, 0), height: 2 },
            )
        },
        MegaSpruce => Config {
            size: MinSize::Two(1, 1, 2),
            decorators: &[Deco::Podzol],
            ignore_vines: false,
            ..base(
                "spruce_log",
                "spruce_leaves",
                Trunk::Giant(13, 2, 14),
                Foliage::MegaPine { radius: u(0, 0), offset: u(0, 0), crown: u(13, 4) },
            )
        },
        MegaPine => Config {
            size: MinSize::Two(1, 1, 2),
            decorators: &[Deco::Podzol],
            ignore_vines: false,
            ..base(
                "spruce_log",
                "spruce_leaves",
                Trunk::Giant(13, 2, 14),
                Foliage::MegaPine { radius: u(0, 0), offset: u(0, 0), crown: u(3, 4) },
            )
        },
        Acacia => Config {
            size: MinSize::Two(1, 0, 2),
            ..base("acacia_log", "acacia_leaves", Trunk::Forking(5, 2, 2), Foliage::Acacia { radius: u(2, 0), offset: u(0, 0) })
        },
        DarkOak => Config {
            size: MinSize::Three(1, 1, 0, 1, 2),
            heightmap: Heightmap::MotionBlocking,
            ..base("dark_oak_log", "dark_oak_leaves", Trunk::DarkOak(6, 2, 1), Foliage::DarkOak { radius: u(0, 0), offset: u(0, 0) })
        },
        FancyOak => Config {
            size: MinSize::Two(0, 0, 0),
            min_clipped: Some(4),
            heightmap: Heightmap::MotionBlocking,
            ..base("oak_log", "oak_leaves", Trunk::Fancy(3, 11, 0), Foliage::Fancy { radius: u(2, 0), offset: u(4, 0), height: 4 })
        },
        Swamp => Config {
            decorators: &[Deco::LeaveVine],
            max_water_depth: 1,
            ignore_vines: false,
            ..base("oak_log", "oak_leaves", Trunk::Straight(5, 3, 0), Foliage::Blob { radius: u(3, 0), offset: u(0, 0), height: 3 })
        },
        JungleBush => Config {
            size: MinSize::Two(0, 0, 0),
            heightmap: Heightmap::MotionBlockingNoLeaves,
            ..base("jungle_log", "oak_leaves", Trunk::Straight(1, 0, 0), Foliage::Bush { radius: u(2, 0), offset: u(1, 0), height: 2 })
        },
    }
}

struct Att {
    pos: BlockPos,
    radius_offset: i32,
    double_trunk: bool,
}

struct Ctx<'a> {
    w: &'a mut dyn TreeWorld,
    log: BlockStateId,
    leaves: BlockStateId,
    logs: Vec<BlockPos>,
    leaf_list: Vec<BlockPos>,
    from_sapling: bool,
}

/// `TreeFeature.validTreePos` : air, feuilles, plante remplaçable, eau.
pub fn valid_tree_pos(s: BlockStateId) -> bool {
    is_air(s) || is_leaves(s) || is_replaceable_plant(s) || is_water_block(s)
}
/// `TreeFeature.isFree` : position valide ou bûche.
pub fn is_free(s: BlockStateId) -> bool {
    valid_tree_pos(s) || is_log(s)
}

impl Ctx<'_> {
    fn get(&self, p: BlockPos) -> BlockStateId {
        self.w.get_block(p)
    }
    fn place_log(&mut self, p: BlockPos) -> bool {
        if valid_tree_pos(self.get(p)) {
            self.w.set_block(p, self.log);
            self.logs.push(p);
            true
        } else {
            false
        }
    }
    fn set_dirt_at(&mut self, p: BlockPos) {
        let s = self.get(p);
        let keep = is_dirt(s) && s != b().grass_block && crate::blocks::name(s) != "grass_block" && crate::blocks::name(s) != "mycelium";
        if !keep {
            self.w.set_block(p, b().dirt);
        }
    }
}

/// Place un arbre ; `from_sapling` : pas d'ajustement à la heightmap (pousse d'une pousse).
/// Renvoie `false` si l'emplacement ne convient pas (sol, espace libre, eau trop profonde).
pub fn place_tree(w: &mut dyn TreeWorld, pos: BlockPos, kind: TreeKind, r: &mut JavaRandom, from_sapling: bool) -> bool {
    let cfg = config(kind);
    let reg = registry();
    let log = reg.state_with(cfg.log, &[("axis", "y")]).unwrap_or_else(|| reg.default_state(cfg.log));
    let leaves = reg.state_with(cfg.leaves, &[("persistent", "false"), ("distance", "7")]).unwrap_or_else(|| reg.default_state(cfg.leaves));
    let i = cfg.trunk.height(r);
    let j = foliage_height(cfg.foliage, r, i);
    let k = i - j;
    let l = foliage_radius(cfg.foliage, r, k);
    let base = if !from_sapling {
        let m = height(w, Heightmap::OceanFloor, pos.x, pos.z);
        let n = height(w, Heightmap::WorldSurface, pos.x, pos.z);
        if n - m > cfg.max_water_depth {
            return false;
        }
        let o = match cfg.heightmap {
            Heightmap::OceanFloor => m,
            Heightmap::WorldSurface => n,
            hm => height(w, hm, pos.x, pos.z),
        };
        BlockPos::new(pos.x, o, pos.z)
    } else {
        pos
    };
    if base.y < 1 || base.y + i + 1 > 256 {
        return false;
    }
    if !is_soil(w.get_block(base.down())) {
        return false;
    }
    let m = max_free_height(w, i, base, &cfg);
    if !(m >= i || cfg.min_clipped.is_some_and(|c| m >= c)) {
        return false;
    }
    let mut ctx = Ctx { w, log, leaves, logs: Vec::new(), leaf_list: Vec::new(), from_sapling };
    let atts = place_trunk(&mut ctx, cfg.trunk, r, m, base);
    for att in &atts {
        create_foliage(&mut ctx, cfg.foliage, r, m, att, j, l);
    }
    if ctx.logs.is_empty() && ctx.leaf_list.is_empty() {
        return true;
    }
    if !cfg.decorators.is_empty() {
        ctx.logs.sort_by_key(|p| p.y);
        ctx.leaf_list.sort_by_key(|p| p.y);
        for d in cfg.decorators {
            decorate(&mut ctx, *d, r);
        }
    }
    update_leaves(&mut ctx);
    true
}

fn max_free_height(w: &dyn TreeWorld, h: i32, pos: BlockPos, cfg: &Config) -> i32 {
    for j in 0..=h + 1 {
        let k = match cfg.size {
            MinSize::Two(limit, lower, upper) => {
                if j < limit {
                    lower
                } else {
                    upper
                }
            }
            MinSize::Three(limit, upper_limit, lower, middle, upper) => {
                if j < limit {
                    lower
                } else if j >= h - upper_limit {
                    upper
                } else {
                    middle
                }
            }
        };
        for l in -k..=k {
            for m in -k..=k {
                let s = w.get_block(pos.offset(l, j, m));
                if !is_free(s) || (!cfg.ignore_vines && crate::blocks::name(s) == "vine") {
                    return j - 2;
                }
            }
        }
    }
    h
}

fn foliage_height(f: Foliage, r: &mut JavaRandom, trunk: i32) -> i32 {
    match f {
        Foliage::Blob { height, .. }
        | Foliage::Fancy { height, .. }
        | Foliage::Bush { height, .. }
        | Foliage::MegaJungle { height, .. } => height,
        Foliage::Spruce { trunk_height, .. } => 4.max(trunk - trunk_height.sample(r)),
        Foliage::Pine { height, .. } => height.sample(r),
        Foliage::Acacia { .. } => 0,
        Foliage::DarkOak { .. } => 4,
        Foliage::MegaPine { crown, .. } => crown.sample(r),
    }
}

fn foliage_radius(f: Foliage, r: &mut JavaRandom, k: i32) -> i32 {
    match f {
        Foliage::Pine { radius, .. } => {
            let base = radius.sample(r);
            base + r.next_int_bounded((k + 1).max(1))
        }
        Foliage::Blob { radius, .. }
        | Foliage::Fancy { radius, .. }
        | Foliage::Bush { radius, .. }
        | Foliage::Spruce { radius, .. }
        | Foliage::Acacia { radius, .. }
        | Foliage::DarkOak { radius, .. }
        | Foliage::MegaJungle { radius, .. }
        | Foliage::MegaPine { radius, .. } => radius.sample(r),
    }
}

const HORIZONTAL: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)]; // N, E, S, W

fn place_trunk(c: &mut Ctx, t: Trunk, r: &mut JavaRandom, h: i32, pos: BlockPos) -> Vec<Att> {
    match t {
        Trunk::Straight(..) => {
            c.set_dirt_at(pos.down());
            for j in 0..h {
                c.place_log(pos.offset(0, j, 0));
            }
            vec![Att { pos: pos.offset(0, h, 0), radius_offset: 0, double_trunk: false }]
        }
        Trunk::Forking(..) => {
            c.set_dirt_at(pos.down());
            let mut out = Vec::new();
            let dir = HORIZONTAL[r.next_int_bounded(4) as usize];
            let i = h - r.next_int_bounded(4) - 1;
            let mut j = 3 - r.next_int_bounded(3);
            let (mut k, mut l) = (pos.x, pos.z);
            let mut m = 0;
            for n in 0..h {
                let o = pos.y + n;
                if n >= i && j > 0 {
                    k += dir.0;
                    l += dir.1;
                    j -= 1;
                }
                if c.place_log(BlockPos::new(k, o, l)) {
                    m = o + 1;
                }
            }
            out.push(Att { pos: BlockPos::new(k, m, l), radius_offset: 1, double_trunk: false });
            let (mut k, mut l) = (pos.x, pos.z);
            let dir2 = HORIZONTAL[r.next_int_bounded(4) as usize];
            if dir2 != dir {
                let o = i - r.next_int_bounded(2) - 1;
                let mut p = 1 + r.next_int_bounded(3);
                m = 0;
                let mut q = o;
                while q < h && p > 0 {
                    if q >= 1 {
                        let ry = pos.y + q;
                        k += dir2.0;
                        l += dir2.1;
                        if c.place_log(BlockPos::new(k, ry, l)) {
                            m = ry + 1;
                        }
                    }
                    q += 1;
                    p -= 1;
                }
                if m > 1 {
                    out.push(Att { pos: BlockPos::new(k, m, l), radius_offset: 0, double_trunk: false });
                }
            }
            out
        }
        Trunk::DarkOak(..) => {
            let below = pos.down();
            c.set_dirt_at(below);
            c.set_dirt_at(below.east());
            c.set_dirt_at(below.south());
            c.set_dirt_at(below.south().east());
            let dir = HORIZONTAL[r.next_int_bounded(4) as usize];
            let i = h - r.next_int_bounded(4);
            let mut j = 2 - r.next_int_bounded(3);
            let (k, l, m) = (pos.x, pos.y, pos.z);
            let (mut n, mut o) = (k, m);
            let p = l + h - 1;
            for q in 0..h {
                if q >= i && j > 0 {
                    n += dir.0;
                    o += dir.1;
                    j -= 1;
                }
                let bp = BlockPos::new(n, l + q, o);
                let s = c.get(bp);
                if is_air(s) || is_leaves(s) {
                    c.place_log(bp);
                    c.place_log(bp.east());
                    c.place_log(bp.south());
                    c.place_log(bp.east().south());
                }
            }
            let mut out = vec![Att { pos: BlockPos::new(n, p, o), radius_offset: 0, double_trunk: true }];
            for q in -1..=2 {
                for rr in -1..=2 {
                    if (!(0..=1).contains(&q) || !(0..=1).contains(&rr)) && r.next_int_bounded(3) <= 0 {
                        let s = r.next_int_bounded(3) + 2;
                        for t in 0..s {
                            c.place_log(BlockPos::new(k + q, p - t - 1, m + rr));
                        }
                        out.push(Att { pos: BlockPos::new(n + q, p, o + rr), radius_offset: 0, double_trunk: false });
                    }
                }
            }
            out
        }
        Trunk::Giant(..) | Trunk::MegaJungle(..) => {
            let below = pos.down();
            c.set_dirt_at(below);
            c.set_dirt_at(below.east());
            c.set_dirt_at(below.south());
            c.set_dirt_at(below.south().east());
            for i in 0..h {
                let try_log = |c: &mut Ctx, dx, dz| {
                    let p = pos.offset(dx, i, dz);
                    if is_free(c.get(p)) {
                        c.place_log(p);
                    }
                };
                try_log(c, 0, 0);
                if i < h - 1 {
                    try_log(c, 1, 0);
                    try_log(c, 1, 1);
                    try_log(c, 0, 1);
                }
            }
            let mut out = vec![Att { pos: pos.offset(0, h, 0), radius_offset: 0, double_trunk: true }];
            if matches!(t, Trunk::MegaJungle(..)) {
                let mut i = h - 2 - r.next_int_bounded(4);
                while i > h / 2 {
                    let f = r.next_float() * std::f32::consts::PI * 2.0;
                    let (mut j, mut k) = (0, 0);
                    for l in 0..5 {
                        j = (1.5 + mth_cos(f) * l as f32) as i32;
                        k = (1.5 + mth_sin(f) * l as f32) as i32;
                        c.place_log(pos.offset(j, i - 3 + l / 2, k));
                    }
                    out.push(Att { pos: pos.offset(j, i, k), radius_offset: -2, double_trunk: false });
                    i -= 2 + r.next_int_bounded(4);
                }
            }
            out
        }
        Trunk::Fancy(..) => fancy_trunk(c, r, h, pos),
    }
}

fn fancy_trunk(c: &mut Ctx, r: &mut JavaRandom, height: i32, pos: BlockPos) -> Vec<Att> {
    let j = height + 2;
    let k = floor(j as f64 * 0.618);
    if !c.from_sapling {
        c.set_dirt_at(pos.down());
    }
    let l = 1.min(floor(1.382 + (j as f64 / 13.0).powi(2)));
    let m = pos.y + k;
    let mut n = j - 5;
    let mut list: Vec<(BlockPos, i32)> = vec![(pos.offset(0, n, 0), m)];
    while n >= 0 {
        let f = tree_shape(j, n);
        if f >= 0.0 {
            for _ in 0..l {
                let g = f as f64 * (r.next_float() as f64 + 0.328);
                let h = (r.next_float() * 2.0) as f64 * std::f64::consts::PI;
                let p = g * h.sin() + 0.5;
                let q = g * h.cos() + 0.5;
                let bp = BlockPos::new(floor(pos.x as f64 + p), pos.y + n - 1, floor(pos.z as f64 + q));
                let bp2 = bp.offset(0, 5, 0);
                if make_limb(c, bp, bp2, false) {
                    let rx = pos.x - bp.x;
                    let s = pos.z - bp.z;
                    let t = bp.y as f64 - ((rx * rx + s * s) as f64).sqrt() * 0.381;
                    let u = if t > m as f64 { m } else { t as i32 };
                    let bp3 = BlockPos::new(pos.x, u, pos.z);
                    if make_limb(c, bp3, bp, false) {
                        list.push((bp, bp3.y));
                    }
                }
            }
        }
        n -= 1;
    }
    make_limb(c, pos, pos.offset(0, k, 0), true);
    for &(fp, base_y) in &list {
        let bp = BlockPos::new(pos.x, base_y, pos.z);
        if bp != fp && trim_branches(j, base_y - pos.y) {
            make_limb(c, bp, fp, true);
        }
    }
    list.into_iter()
        .filter(|(_, by)| trim_branches(j, by - pos.y))
        .map(|(p, _)| Att { pos: p, radius_offset: 0, double_trunk: false })
        .collect()
}

fn trim_branches(h: i32, y: i32) -> bool {
    y as f64 >= h as f64 * 0.2
}

fn tree_shape(h: i32, y: i32) -> f32 {
    if (y as f32) < h as f32 * 0.3 {
        return -1.0;
    }
    let f = h as f32 / 2.0;
    let g = f - y as f32;
    let mut r = (f * f - g * g).sqrt();
    if g == 0.0 {
        r = f;
    } else if g.abs() >= f {
        return 0.0;
    }
    r * 0.5
}

fn make_limb(c: &mut Ctx, a: BlockPos, bpos: BlockPos, place: bool) -> bool {
    if !place && a == bpos {
        return true;
    }
    let d = BlockPos::new(bpos.x - a.x, bpos.y - a.y, bpos.z - a.z);
    let i = d.x.abs().max(d.y.abs()).max(d.z.abs());
    if i == 0 {
        if place {
            c.w.set_block(a, c.log);
            c.logs.push(a);
        }
        return true;
    }
    let f = d.x as f32 / i as f32;
    let g = d.y as f32 / i as f32;
    let h = d.z as f32 / i as f32;
    for j in 0..=i {
        let p = BlockPos::new(
            floor(a.x as f64 + (0.5 + j as f32 * f) as f64),
            floor(a.y as f64 + (0.5 + j as f32 * g) as f64),
            floor(a.z as f64 + (0.5 + j as f32 * h) as f64),
        );
        if place {
            let dx = (p.x - a.x).abs();
            let dz = (p.z - a.z).abs();
            let mx = dx.max(dz);
            let axis = if mx > 0 {
                if dx == mx {
                    "x"
                } else {
                    "z"
                }
            } else {
                "y"
            };
            let s = registry().set_prop(c.log, "axis", axis);
            c.w.set_block(p, s);
            c.logs.push(p);
        } else if !is_free(c.get(p)) {
            return false;
        }
    }
    true
}

fn skip(f: Foliage, r: &mut JavaRandom, dx: i32, y: i32, dz: i32, radius: i32, dt: bool) -> bool {
    match f {
        Foliage::Blob { .. } => dx == radius && dz == radius && (r.next_int_bounded(2) == 0 || y == 0),
        Foliage::Fancy { .. } => (dx as f32 + 0.5).powi(2) + (dz as f32 + 0.5).powi(2) > (radius * radius) as f32,
        Foliage::Bush { .. } => dx == radius && dz == radius && r.next_int_bounded(2) == 0,
        Foliage::Spruce { .. } | Foliage::Pine { .. } => dx == radius && dz == radius && radius > 0,
        Foliage::Acacia { .. } => {
            if y == 0 {
                (dx > 1 || dz > 1) && dx != 0 && dz != 0
            } else {
                dx == radius && dz == radius && radius > 0
            }
        }
        Foliage::DarkOak { .. } => {
            if y == -1 && !dt {
                dx == radius && dz == radius
            } else if y == 1 {
                dx + dz > radius * 2 - 2
            } else {
                false
            }
        }
        Foliage::MegaJungle { .. } | Foliage::MegaPine { .. } => dx + dz >= 7 || dx * dx + dz * dz > radius * radius,
    }
}

fn skip_signed(f: Foliage, r: &mut JavaRandom, dx: i32, y: i32, dz: i32, radius: i32, dt: bool) -> bool {
    if let Foliage::DarkOak { .. } = f {
        if y == 0 && dt && (dx == -radius || dx >= radius) && (dz == -radius || dz >= radius) {
            return true;
        }
    }
    let (i, j) = if dt { (dx.abs().min((dx - 1).abs()), dz.abs().min((dz - 1).abs())) } else { (dx.abs(), dz.abs()) };
    skip(f, r, i, y, j, radius, dt)
}

#[allow(clippy::too_many_arguments)]
fn leaves_row(c: &mut Ctx, f: Foliage, r: &mut JavaRandom, center: BlockPos, radius: i32, y: i32, dt: bool) {
    let i = if dt { 1 } else { 0 };
    for j in -radius..=radius + i {
        for k in -radius..=radius + i {
            if !skip_signed(f, r, j, y, k, radius, dt) {
                let p = center.offset(j, y, k);
                if valid_tree_pos(c.get(p)) {
                    c.w.set_block(p, c.leaves);
                    c.leaf_list.push(p);
                }
            }
        }
    }
}

fn create_foliage(c: &mut Ctx, f: Foliage, r: &mut JavaRandom, trunk_h: i32, att: &Att, fh: i32, radius: i32) {
    let offset = match f {
        Foliage::Blob { offset, .. }
        | Foliage::Fancy { offset, .. }
        | Foliage::Bush { offset, .. }
        | Foliage::Spruce { offset, .. }
        | Foliage::Pine { offset, .. }
        | Foliage::Acacia { offset, .. }
        | Foliage::DarkOak { offset, .. }
        | Foliage::MegaJungle { offset, .. }
        | Foliage::MegaPine { offset, .. } => offset.sample(r),
    };
    let fp = att.pos;
    let dt = att.double_trunk;
    let ro = att.radius_offset;
    match f {
        Foliage::Blob { .. } => {
            let mut l = offset;
            while l >= offset - fh {
                let m = (radius + ro - 1 - l / 2).max(0);
                leaves_row(c, f, r, fp, m, l, dt);
                l -= 1;
            }
        }
        Foliage::Fancy { .. } => {
            let mut l = offset;
            while l >= offset - fh {
                let m = radius + if l != offset && l != offset - fh { 1 } else { 0 };
                leaves_row(c, f, r, fp, m, l, dt);
                l -= 1;
            }
        }
        Foliage::Bush { .. } => {
            let mut l = offset;
            while l >= offset - fh {
                let m = radius + ro - 1 - l;
                leaves_row(c, f, r, fp, m, l, dt);
                l -= 1;
            }
        }
        Foliage::Spruce { .. } => {
            let mut i = r.next_int_bounded(2);
            let mut j = 1;
            let mut k = 0;
            let mut l = offset;
            while l >= -fh {
                leaves_row(c, f, r, fp, i, l, dt);
                if i >= j {
                    i = k;
                    k = 1;
                    j = (j + 1).min(radius + ro);
                } else {
                    i += 1;
                }
                l -= 1;
            }
        }
        Foliage::Pine { .. } => {
            let mut i = 0;
            let mut j = offset;
            while j >= offset - fh {
                leaves_row(c, f, r, fp, i, j, dt);
                if i >= 1 && j == offset - fh + 1 {
                    i -= 1;
                } else if i < radius + ro {
                    i += 1;
                }
                j -= 1;
            }
        }
        Foliage::Acacia { .. } => {
            let p = fp.offset(0, offset, 0);
            leaves_row(c, f, r, p, radius + ro, -1 - fh, dt);
            leaves_row(c, f, r, p, radius - 1, -fh, dt);
            leaves_row(c, f, r, p, radius + ro - 1, 0, dt);
        }
        Foliage::DarkOak { .. } => {
            let p = fp.offset(0, offset, 0);
            if dt {
                leaves_row(c, f, r, p, radius + 2, -1, dt);
                leaves_row(c, f, r, p, radius + 3, 0, dt);
                leaves_row(c, f, r, p, radius + 2, 1, dt);
                if r.next_bool() {
                    leaves_row(c, f, r, p, radius, 2, dt);
                }
            } else {
                leaves_row(c, f, r, p, radius + 2, -1, dt);
                leaves_row(c, f, r, p, radius + 1, 0, dt);
            }
        }
        Foliage::MegaJungle { .. } => {
            let l = if dt { fh } else { 1 + r.next_int_bounded(2) };
            let mut m = offset;
            while m >= offset - l {
                let n = radius + ro + 1 - m;
                leaves_row(c, f, r, fp, n, m, dt);
                m -= 1;
            }
        }
        Foliage::MegaPine { .. } => {
            let mut l = 0;
            let mut m = fp.y - fh + offset;
            while m <= fp.y + offset {
                let n = fp.y - m;
                let o = radius + ro + (n as f32 / fh.max(1) as f32 * 3.5).floor() as i32;
                let p = if n > 0 && o == l && (m & 1) == 0 { o + 1 } else { o };
                leaves_row(c, f, r, BlockPos::new(fp.x, m, fp.z), p, 0, dt);
                l = o;
                m += 1;
            }
        }
    }
    let _ = trunk_h;
}

fn vine(dir_prop: &str) -> BlockStateId {
    stp("vine", &[(dir_prop, "true")])
}

fn decorate(c: &mut Ctx, d: Deco, r: &mut JavaRandom) {
    // Face portant la liane : la liane à l'ouest d'un bloc s'accroche à sa face est, etc.
    const SIDES: [((i32, i32), &str); 4] = [((-1, 0), "east"), ((1, 0), "west"), ((0, -1), "south"), ((0, 1), "north")];
    match d {
        Deco::TrunkVine => {
            let logs = c.logs.clone();
            for p in logs {
                for ((dx, dz), prop) in SIDES {
                    if r.next_int_bounded(3) > 0 {
                        let bp = p.offset(dx, 0, dz);
                        if is_air(c.get(bp)) {
                            c.w.set_block(bp, vine(prop));
                        }
                    }
                }
            }
        }
        Deco::LeaveVine => {
            let leaves = c.leaf_list.clone();
            for p in leaves {
                for ((dx, dz), prop) in SIDES {
                    if r.next_int_bounded(4) == 0 {
                        let mut bp = p.offset(dx, 0, dz);
                        if is_air(c.get(bp)) {
                            let v = vine(prop);
                            c.w.set_block(bp, v);
                            let mut i = 4;
                            bp = bp.down();
                            while is_air(c.get(bp)) && i > 0 {
                                c.w.set_block(bp, v);
                                bp = bp.down();
                                i -= 1;
                            }
                        }
                    }
                }
            }
        }
        Deco::Cocoa => {
            if c.logs.is_empty() || r.next_float() >= 0.2 {
                return;
            }
            let base_y = c.logs[0].y;
            let logs: Vec<BlockPos> = c.logs.iter().copied().filter(|p| p.y - base_y <= 2).collect();
            // Direction.Plane.HORIZONTAL : nord, est, sud, ouest ; le cacao regarde vers le tronc.
            const DIRS: [((i32, i32), &str); 4] = [((0, -1), "north"), ((1, 0), "east"), ((0, 1), "south"), ((-1, 0), "west")];
            for p in logs {
                for ((dx, dz), facing) in DIRS {
                    if r.next_float() <= 0.25 {
                        let bp = p.offset(-dx, 0, -dz);
                        if is_air(c.get(bp)) {
                            let age = r.next_int_bounded(3).to_string();
                            let s = stp("cocoa", &[("age", &age), ("facing", facing)]);
                            c.w.set_block(bp, s);
                        }
                    }
                }
            }
        }
        Deco::Podzol => {
            if c.logs.is_empty() {
                return;
            }
            let i = c.logs[0].y;
            let base: Vec<BlockPos> = c.logs.iter().copied().filter(|p| p.y == i).collect();
            for p in base {
                podzol_circle(c, p.offset(-1, 0, -1));
                podzol_circle(c, p.offset(2, 0, -1));
                podzol_circle(c, p.offset(-1, 0, 2));
                podzol_circle(c, p.offset(2, 0, 2));
                for _ in 0..5 {
                    let k = r.next_int_bounded(64);
                    let (l, m) = (k % 8, k / 8);
                    if l == 0 || l == 7 || m == 0 || m == 7 {
                        podzol_circle(c, p.offset(-3 + l, 0, -3 + m));
                    }
                }
            }
        }
    }
}

fn podzol_circle(c: &mut Ctx, pos: BlockPos) {
    for i in -2..=2i32 {
        for j in -2..=2i32 {
            if i.abs() != 2 || j.abs() != 2 {
                let p = pos.offset(i, 0, j);
                for dy in (-3..=2).rev() {
                    let bp = p.offset(0, dy, 0);
                    let s = c.get(bp);
                    if crate::blocks::name(s) == "grass_block" || crate::blocks::name(s) == "dirt" {
                        c.w.set_block(bp, b().podzol);
                        break;
                    }
                    if !is_air(s) && dy < 0 {
                        break;
                    }
                }
            }
        }
    }
}

/// Calcule `distance` (1..7) des feuilles posées par l'arbre (BFS depuis ses bûches).
fn update_leaves(c: &mut Ctx) {
    use rustc_hash::FxHashMap;
    let mut dist: FxHashMap<BlockPos, u8> = FxHashMap::default();
    let leafset: rustc_hash::FxHashSet<BlockPos> = c.leaf_list.iter().copied().collect();
    let mut frontier: Vec<BlockPos> = c.logs.clone();
    for d in 1..=6u8 {
        let mut next = Vec::new();
        for p in frontier {
            for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                let q = p.offset(dx, dy, dz);
                if leafset.contains(&q) && !dist.contains_key(&q) {
                    dist.insert(q, d);
                    next.push(q);
                }
            }
        }
        frontier = next;
    }
    let reg = registry();
    let leaves = c.leaf_list.clone();
    for p in leaves {
        let s = c.get(p);
        if !is_leaves(s) {
            continue;
        }
        let d = dist.get(&p).copied().unwrap_or(7);
        let ds = d.to_string();
        let ns = reg.set_prop(s, "distance", &ds);
        if ns != s {
            c.w.set_block(p, ns);
        }
    }
}

/// Champignon géant (`HugeRedMushroomFeature` / `HugeBrownMushroomFeature`).
pub fn place_huge_mushroom(w: &mut dyn TreeWorld, pos: BlockPos, red: bool, r: &mut JavaRandom) -> bool {
    let mut i = r.next_int_bounded(3) + 4;
    if r.next_int_bounded(12) == 0 {
        i *= 2;
    }
    let radius = if red { 2 } else { 3 };
    if pos.y < 1 || pos.y + i + 1 >= 256 {
        return false;
    }
    let below = w.get_block(pos.down());
    if !is_dirt(below) {
        return false;
    }
    for j in 0..=i {
        // getTreeRadiusForHeight(-1, -1, r, j) : rouge = 0 (colonne seule), brun = r au-dessus de 3.
        let k = if red || j <= 3 { 0 } else { radius };
        for l in -k..=k {
            for m in -k..=k {
                let s = w.get_block(pos.offset(l, j, m));
                if !is_air(s) && !is_leaves(s) {
                    return false;
                }
            }
        }
    }
    let reg = registry();
    if red {
        let cap = reg.state_with("red_mushroom_block", &[("down", "false")]).unwrap_or(0);
        for j in i - 3..=i {
            let k = if j < i { radius } else { radius - 1 };
            let l = radius - 2;
            for m in -k..=k {
                for n in -k..=k {
                    let bl5 = m == -k || m == k;
                    let bl6 = n == -k || n == k;
                    if j >= i || bl5 != bl6 {
                        let p = pos.offset(m, j, n);
                        if !reg.is_opaque(w.get_block(p)) {
                            let t = |v: bool| if v { "true" } else { "false" };
                            let s = reg
                                .state_with(
                                    "red_mushroom_block",
                                    &[
                                        ("down", "false"),
                                        ("up", t(j >= i - 1)),
                                        ("west", t(m < -l)),
                                        ("east", t(m > l)),
                                        ("north", t(n < -l)),
                                        ("south", t(n > l)),
                                    ],
                                )
                                .unwrap_or(cap);
                            w.set_block(p, s);
                        }
                    }
                }
            }
        }
    } else {
        let j = radius;
        for k in -j..=j {
            for l in -j..=j {
                let (bl, bl2, bl3, bl4) = (k == -j, k == j, l == -j, l == j);
                let bl5 = bl || bl2;
                let bl6 = bl3 || bl4;
                if !bl5 || !bl6 {
                    let p = pos.offset(k, i, l);
                    if !reg.is_opaque(w.get_block(p)) {
                        let t = |v: bool| if v { "true" } else { "false" };
                        let s = reg
                            .state_with(
                                "brown_mushroom_block",
                                &[
                                    ("up", "true"),
                                    ("down", "false"),
                                    ("west", t(bl || (bl6 && k == 1 - j))),
                                    ("east", t(bl2 || (bl6 && k == j - 1))),
                                    ("north", t(bl3 || (bl5 && l == 1 - j))),
                                    ("south", t(bl4 || (bl5 && l == j - 1))),
                                ],
                            )
                            .unwrap_or(0);
                        w.set_block(p, s);
                    }
                }
            }
        }
    }
    let stem = reg.state_with("mushroom_stem", &[("up", "false"), ("down", "false")]).unwrap_or(0);
    for j in 0..i {
        let p = pos.offset(0, j, 0);
        if !reg.is_opaque(w.get_block(p)) {
            w.set_block(p, stem);
        }
    }
    true
}
