//! Forteresse enterrée (`StrongholdPieces`) : positions en anneaux vanilla (`generatePositions`),
//! disposition par poids/limites (`generatePiece`), salle du portail (cadres, lave, générateur de
//! poissons d'argent), bibliothèque, couloirs avec coffres. Contenu des pièces simplifié ;
//! ouvertures percées par les pièces enfants. Recherche de biome des anneaux : échantillonnage
//! réservoir sur le carré de 112 blocs, biomes non océaniques (approximation de `findBiomeHorizontal`).
use super::loot::*;
use super::piece::*;
use crate::biome;
use crate::blocks::{st, stp};
use crate::rng::JavaRandom;

/// Positions (chunks) calculées paresseusement, anneau par anneau.
pub struct Rings {
    seed: Option<i64>,
    rng: JavaRandom,
    angle: f64,
    in_ring: i32,
    ring: i32,
    spread: i32,
    pub pos: Vec<(i32, i32)>,
}

impl Default for Rings {
    fn default() -> Self {
        Self { seed: None, rng: JavaRandom::new(0), angle: 0.0, in_ring: 0, ring: 0, spread: 3, pos: Vec::new() }
    }
}

const COUNT: usize = 128;
const DISTANCE: f64 = 32.0;

impl Rings {
    fn init(&mut self, seed: i64) {
        self.seed = Some(seed);
        self.rng = JavaRandom::new(seed);
        self.angle = self.rng.next_double() * std::f64::consts::PI * 2.0;
        self.pos.clear();
        self.in_ring = 0;
        self.ring = 0;
        self.spread = 3;
    }

    fn next(&mut self, env: &dyn Env) {
        let i = self.pos.len();
        let d1 = 4.0 * DISTANCE + DISTANCE * self.ring as f64 * 6.0 + (self.rng.next_double() - 0.5) * DISTANCE * 2.5;
        let mut x = (self.angle.cos() * d1).round() as i32;
        let mut z = (self.angle.sin() * d1).round() as i32;
        // findBiomeHorizontal((x<<4)+8, 0, (z<<4)+8, 112, ...) : sélection réservoir.
        let (qx, qz) = (((x << 4) + 8) >> 2, ((z << 4) + 8) >> 2);
        let r = 112 >> 2;
        let grid = env.biome_region(qx - r, qz - r, (2 * r + 1) as usize, (2 * r + 1) as usize);
        let mut found: Option<(i32, i32)> = None;
        let mut n = 0;
        for (k, &b) in grid.iter().enumerate() {
            if !biome::is_ocean(b) {
                if found.is_none() || self.rng.next_int_bounded(n + 1) == 0 {
                    let (gx, gz) = ((k as i32) % (2 * r + 1), (k as i32) / (2 * r + 1));
                    found = Some(((qx - r + gx) << 2, (qz - r + gz) << 2));
                }
                n += 1;
            }
        }
        if let Some((bx, bz)) = found {
            x = bx >> 4;
            z = bz >> 4;
        }
        self.pos.push((x, z));
        self.angle += std::f64::consts::PI * 2.0 / self.spread as f64;
        self.in_ring += 1;
        if self.in_ring == self.spread {
            self.ring += 1;
            self.in_ring = 0;
            self.spread += 2 * self.spread / (self.ring + 1);
            self.spread = self.spread.min((COUNT - i) as i32).max(1);
            self.angle += self.rng.next_double() * std::f64::consts::PI * 2.0;
        }
    }

    /// Départs de strongholds à moins de `rad` chunks de (cx, cz).
    pub fn near(&mut self, env: &dyn Env, cx: i32, cz: i32, rad: i32) -> Vec<(i32, i32)> {
        if self.seed != Some(env.world_seed()) {
            self.init(env.world_seed());
        }
        let dist = cx.abs().max(cz.abs()) + rad + 8;
        // anneau k : distance >= 128 + 192k - 40 chunks ; calculer jusqu'à dépasser `dist`.
        loop {
            let ring_min = 128 + 192 * self.ring - 40;
            if self.pos.len() >= COUNT || ring_min > dist && self.in_ring == 0 {
                break;
            }
            self.next(env);
        }
        self.pos.iter().copied().filter(|&(x, z)| (x - cx).abs() <= rad && (z - cz).abs() <= rad).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SK {
    Straight,
    Prison,
    Left,
    Right,
    Room,
    StraightStairs,
    StairsDown,
    Five,
    ChestCorr,
    Library,
    Portal,
}

impl SK {
    /// (offX, offY, offZ, w, h, d)
    fn dims(self) -> (i32, i32, i32, i32, i32, i32) {
        match self {
            SK::Straight | SK::ChestCorr => (-1, -1, 0, 5, 5, 7),
            SK::Prison => (-1, -1, 0, 9, 5, 11),
            SK::Left | SK::Right => (-1, -1, 0, 5, 5, 5),
            SK::Room => (-4, -1, 0, 11, 7, 11),
            SK::StraightStairs | SK::StairsDown => (-1, -7, 0, 5, 11, 8),
            SK::Five => (-4, -3, 0, 10, 9, 11),
            SK::Library => (-4, -1, 0, 14, 11, 15),
            SK::Portal => (-4, -1, 0, 11, 8, 16),
        }
    }
}

struct Wt {
    k: SK,
    weight: i32,
    max: i32,
    placed: i32,
}

struct P {
    k: SK,
    bb: BBox,
    dir: Dir,
    depth: i32,
    kind: i32,
}

struct L {
    pieces: Vec<P>,
    pending: Vec<usize>,
    rng: JavaRandom,
    wts: Vec<Wt>,
    portal: bool,
    sx: i32,
    sz: i32,
}

fn gen_add(l: &mut L, x: i32, y: i32, z: i32, dir: Dir, depth: i32) {
    if (x - l.sx).abs() > 112 || (z - l.sz).abs() > 112 || depth > 50 {
        return;
    }
    let depth = depth + 1;
    for _ in 0..5 {
        let total: i32 = l.wts.iter().filter(|w| w.max == 0 || w.placed < w.max).map(|w| w.weight).sum();
        if total <= 0 {
            break;
        }
        let mut j = l.rng.next_int_bounded(total);
        let mut pick = None;
        for (i, w) in l.wts.iter().enumerate() {
            if w.max != 0 && w.placed >= w.max {
                continue;
            }
            j -= w.weight;
            if j < 0 {
                pick = Some(i);
                break;
            }
        }
        let Some(i) = pick else { continue };
        let k = l.wts[i].k;
        if k == SK::Portal && depth <= 3 {
            continue;
        }
        let (ox, oy, oz, w, h, d) = k.dims();
        let bb = BBox::orient(x, y, z, ox, oy, oz, w, h, d, dir);
        if bb.y0 > 10 && !l.pieces.iter().any(|p| p.bb.intersects(&bb)) {
            l.wts[i].placed += 1;
            if k == SK::Portal {
                l.portal = true;
            }
            let kind = l.rng.next_int_bounded(3);
            l.pieces.push(P { k, bb, dir, depth, kind });
            l.pending.push(l.pieces.len() - 1);
            return;
        }
    }
}

fn fwd(l: &mut L, i: usize, ox: i32, oy: i32) {
    let (bb, d, dep) = (l.pieces[i].bb, l.pieces[i].dir, l.pieces[i].depth);
    match d {
        Dir::North => gen_add(l, bb.x0 + ox, bb.y0 + oy, bb.z0 - 1, d, dep),
        Dir::South => gen_add(l, bb.x0 + ox, bb.y0 + oy, bb.z1 + 1, d, dep),
        Dir::West => gen_add(l, bb.x0 - 1, bb.y0 + oy, bb.z0 + ox, d, dep),
        Dir::East => gen_add(l, bb.x1 + 1, bb.y0 + oy, bb.z0 + ox, d, dep),
    }
}
fn left(l: &mut L, i: usize, oy: i32, o: i32) {
    let (bb, d, dep) = (l.pieces[i].bb, l.pieces[i].dir, l.pieces[i].depth);
    match d {
        Dir::North | Dir::South => gen_add(l, bb.x0 - 1, bb.y0 + oy, bb.z0 + o, Dir::West, dep),
        _ => gen_add(l, bb.x0 + o, bb.y0 + oy, bb.z0 - 1, Dir::North, dep),
    }
}
fn right(l: &mut L, i: usize, oy: i32, o: i32) {
    let (bb, d, dep) = (l.pieces[i].bb, l.pieces[i].dir, l.pieces[i].depth);
    match d {
        Dir::North | Dir::South => gen_add(l, bb.x1 + 1, bb.y0 + oy, bb.z0 + o, Dir::East, dep),
        _ => gen_add(l, bb.x0 + o, bb.y0 + oy, bb.z1 + 1, Dir::South, dep),
    }
}

fn children(l: &mut L, i: usize) {
    match l.pieces[i].k {
        SK::Straight => {
            fwd(l, i, 1, 1);
            if l.rng.next_int_bounded(2) == 0 {
                left(l, i, 1, 2);
            }
            if l.rng.next_int_bounded(2) == 0 {
                right(l, i, 1, 2);
            }
        }
        SK::Left => left(l, i, 1, 1),
        SK::Right => right(l, i, 1, 1),
        SK::Room => {
            fwd(l, i, 4, 1);
            left(l, i, 1, 4);
            right(l, i, 1, 4);
        }
        SK::StraightStairs | SK::StairsDown | SK::ChestCorr | SK::Prison => fwd(l, i, 1, 1),
        SK::Five => {
            fwd(l, i, 5, 1);
            if l.rng.next_bool() {
                left(l, i, 3, 1);
            }
            if l.rng.next_bool() {
                right(l, i, 3, 1);
            }
        }
        SK::Library | SK::Portal => {}
    }
}

fn brick_sel(r: &mut JavaRandom, _x: i32, _y: i32, _z: i32, _e: bool) -> u16 {
    let f = r.next_float();
    if f < 0.2 {
        st("cracked_stone_bricks")
    } else if f < 0.5 {
        st("mossy_stone_bricks")
    } else if f < 0.55 {
        st("infested_stone_bricks")
    } else {
        st("stone_bricks")
    }
}

fn post(env: &dyn Env, bp: &mut Blueprint, rng: &mut JavaRandom, p: &P) {
    let (ox, _, _, w, h, d) = p.k.dims();
    let mut c = Ctx { bp, env, bb: p.bb, dir: Some(p.dir), rng };
    let air = 0;
    c.boxed_sel(0, 0, 0, w - 1, h - 1, d - 1, false, &mut |r, x, y, z, e| if e { brick_sel(r, x, y, z, e) } else { 0 });
    let torch = |f: &str| stp("wall_torch", &[("facing", f)]);
    match p.k {
        SK::ChestCorr => {
            c.fill(1, 1, 1, 3, 3, 5, air);
            c.fill(2, 1, 2, 2, 1, 4, st("stone_bricks"));
            c.chest(3, 2, 3, Dir::North, &STRONGHOLD_CORRIDOR);
            c.place(st("stone_bricks"), 3, 1, 3);
        }
        SK::Room => {
            c.boxed(0, 0, 0, w - 1, h - 1, d - 1, st("stone_bricks"), air, false);
            c.fill(1, 1, 1, w - 2, h - 2, d - 2, air);
            match p.kind {
                0 => {
                    c.fill(5, 1, 5, 5, 4, 5, st("stone_bricks"));
                    c.place(torch("north"), 5, 3, 4);
                    c.place(torch("south"), 5, 3, 6);
                    c.place(torch("west"), 4, 3, 5);
                    c.place(torch("east"), 6, 3, 5);
                }
                1 => {
                    c.fill(3, 1, 3, 7, 1, 7, st("cobblestone"));
                    c.fill(4, 2, 4, 6, 2, 6, st("stone_brick_slab"));
                    c.place(st("water"), 5, 2, 5);
                }
                _ => {
                    c.fill(4, 1, 4, 6, 1, 6, st("stone_bricks"));
                    c.chest(5, 2, 5, Dir::North, &STRONGHOLD_CROSSING);
                }
            }
        }
        SK::Library => {
            c.boxed(0, 0, 0, w - 1, h - 1, d - 1, st("stone_bricks"), air, false);
            c.fill(1, 1, 1, w - 2, 9, d - 2, air);
            let shelf = st("bookshelf");
            c.fill(1, 1, 1, 1, 5, d - 2, shelf);
            c.fill(w - 2, 1, 1, w - 2, 5, d - 2, shelf);
            c.fill(1, 1, d - 2, w - 2, 5, d - 2, shelf);
            c.fill(1, 1, 1, 3, 1, 1, air);
            c.fill(1, 1, 1, 3, 3, 1, air);
            c.maybe_box(2, 1, 2, w - 3, 6, d - 3, 0.1, st("cobweb"), st("cobweb"), true);
            c.chest(w - 3, 1, d - 3, Dir::West, &STRONGHOLD_LIBRARY);
        }
        SK::Portal => {
            c.boxed(0, 0, 0, w - 1, h - 1, d - 1, st("stone_bricks"), air, false);
            c.fill(1, 1, 1, w - 2, h - 2, d - 2, air);
            c.fill(1, 1, 8, 9, 2, 14, st("lava"));
            c.fill(1, 1, 8, 9, 1, 14, st("lava"));
            c.fill(3, 1, 8, 7, 1, 12, st("stone_bricks"));
            c.fill(3, 2, 8, 7, 3, 12, air);
            let fr = |f: &str, eye: bool| stp("end_portal_frame", &[("facing", f), ("eye", if eye { "true" } else { "false" })]);
            for x in 4..=6 {
                let e = c.rng.next_float() > 0.9;
                c.place(fr("south", e), x, 3, 8);
                let e = c.rng.next_float() > 0.9;
                c.place(fr("north", e), x, 3, 12);
            }
            for z in 9..=11 {
                let e = c.rng.next_float() > 0.9;
                c.place(fr("east", e), 3, 3, z);
                let e = c.rng.next_float() > 0.9;
                c.place(fr("west", e), 7, 3, z);
            }
            c.spawner(5, 3, 10, "silverfish");
            c.fill(4, 1, 5, 6, 1, 7, st("stone_bricks"));
        }
        SK::Prison => {
            c.fill(1, 1, 1, 7, 3, 9, air);
            for z in [3, 6] {
                c.fill(1, 1, z, 7, 2, z, st("iron_bars"));
            }
        }
        SK::StairsDown | SK::StraightStairs => {
            c.fill(1, 1, 1, 3, 9, 6, air);
            for i in 0..6 {
                let (y, z) = (8 - i, 1 + i);
                c.fill(
                    1,
                    y,
                    z,
                    3,
                    y,
                    z,
                    stp("stone_brick_stairs", &[("facing", "south"), ("half", "bottom"), ("shape", "straight"), ("waterlogged", "false")]),
                );
                c.fill(1, 1, z, 3, y - 1, z, st("stone_bricks"));
            }
        }
        _ => {
            c.fill(1, 1, 1, w - 2, h - 2, d - 2, air);
            if p.k == SK::Five {
                c.fill(4, 1, 4, 5, 3, 6, st("stone_bricks"));
            }
            c.place(torch("south"), 1, 3, 1);
            c.place(torch("south"), w - 2, 3, 1);
        }
    }
    // Entrée (percée aussi dans la paroi du parent).
    c.fill(-ox, 1, -1, -ox + 2, 3, 0, air);
    c.fill(-ox, 0, -1, -ox + 2, 0, -1, st("stone_bricks"));
}

fn try_build(env: &dyn Env, cx: i32, cz: i32, attempt: i64) -> Option<(Vec<P>, JavaRandom)> {
    let seed = env.world_seed();
    let mut rng = JavaRandom::new(0);
    rng.set_large_feature_seed(seed + attempt, cx, cz);
    let (x, z) = (cx * 16 + 2, cz * 16 + 2);
    let dir = Dir::random(&mut rng);
    let (ox, oy, oz, w, h, d) = SK::StairsDown.dims();
    let bb = BBox::orient(x, 64, z, ox, oy, oz, w, h, d, dir);
    let mut l = L {
        pieces: vec![P { k: SK::StairsDown, bb, dir, depth: 0, kind: 0 }],
        pending: Vec::new(),
        rng,
        wts: vec![
            Wt { k: SK::Straight, weight: 40, max: 0, placed: 0 },
            Wt { k: SK::Prison, weight: 5, max: 5, placed: 0 },
            Wt { k: SK::Left, weight: 20, max: 0, placed: 0 },
            Wt { k: SK::Right, weight: 20, max: 0, placed: 0 },
            Wt { k: SK::Room, weight: 10, max: 6, placed: 0 },
            Wt { k: SK::StraightStairs, weight: 5, max: 5, placed: 0 },
            Wt { k: SK::StairsDown, weight: 5, max: 5, placed: 0 },
            Wt { k: SK::Five, weight: 5, max: 4, placed: 0 },
            Wt { k: SK::ChestCorr, weight: 5, max: 4, placed: 0 },
            Wt { k: SK::Library, weight: 10, max: 2, placed: 0 },
            Wt { k: SK::Portal, weight: 20, max: 1, placed: 0 },
        ],
        portal: false,
        sx: bb.x0,
        sz: bb.z0,
    };
    children(&mut l, 0);
    while !l.pending.is_empty() {
        let k = l.rng.next_int_bounded(l.pending.len() as i32) as usize;
        let i = l.pending.remove(k);
        children(&mut l, i);
    }
    if !l.portal {
        return None;
    }
    let mut all = l.pieces[0].bb;
    for p in &l.pieces {
        all.encapsulate(&p.bb);
    }
    let i = 63 - 10;
    let mut j = all.yspan() + 1;
    if j < i {
        j += l.rng.next_int_bounded(i - j);
    }
    let dy = j - all.y1;
    for p in l.pieces.iter_mut() {
        p.bb = p.bb.moved(0, dy, 0);
    }
    Some((l.pieces, l.rng))
}

pub fn build(env: &dyn Env, cx: i32, cz: i32) -> Blueprint {
    let mut bp = Blueprint::default();
    for attempt in 0..40 {
        if let Some((pieces, _)) = try_build(env, cx, cz, attempt) {
            let seed = env.world_seed();
            let mut r = JavaRandom::new(seed ^ (cx as i64).wrapping_mul(341873128712) ^ (cz as i64).wrapping_mul(132897987541) ^ 0x5348);
            for p in &pieces {
                post(env, &mut bp, &mut r, p);
            }
            break;
        }
    }
    bp
}
