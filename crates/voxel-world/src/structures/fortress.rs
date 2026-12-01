//! `NetherFortressPieces` 1.16.5 : disposition fidèle (poids, limites, `generatePiece`, rayon de 112,
//! `moveInsideHeights(48, 70)`) ; contenu des pièces simplifié mais volumétriquement cohérent
//! (ponts, couloirs, croisements, salle du trône avec générateur de blazes, verrues du Nether).
//! Les ouvertures sont percées par les pièces enfants dans la paroi du parent.
use super::loot::NETHER_BRIDGE;
use super::piece::*;
use crate::blocks::{st, stp};
use crate::rng::JavaRandom;
use voxel_core::registry;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FK {
    BridgeStraight,
    BridgeCrossing,
    RoomCrossing,
    StairsRoom,
    Throne,
    CastleEntrance,
    BridgeEnd,
    CorridorSmall,
    CorridorCross,
    CorridorRight,
    CorridorLeft,
    CorridorStairs,
    TBalcony,
    StalkRoom,
}

impl FK {
    /// (décalages x, y, z, largeur, hauteur, profondeur) de `createPiece`.
    fn dims(self) -> (i32, i32, i32, i32, i32, i32) {
        match self {
            FK::BridgeStraight => (-1, -3, 0, 5, 10, 19),
            FK::BridgeCrossing => (-8, -3, 0, 19, 10, 19),
            FK::RoomCrossing => (-2, 0, 0, 7, 9, 7),
            FK::StairsRoom => (-2, 0, 0, 7, 11, 7),
            FK::Throne => (-2, 0, 0, 7, 8, 9),
            FK::CastleEntrance => (-5, -3, 0, 13, 14, 13),
            FK::BridgeEnd => (-1, -3, 0, 5, 10, 8),
            FK::CorridorSmall | FK::CorridorCross | FK::CorridorRight | FK::CorridorLeft => (-1, 0, 0, 5, 7, 5),
            FK::CorridorStairs => (-1, -7, 0, 5, 14, 10),
            FK::TBalcony => (-3, 0, 0, 9, 7, 9),
            FK::StalkRoom => (-5, -3, 0, 13, 14, 13),
        }
    }
    /// Hauteur locale du sol praticable (sol = 2 couches).
    fn walk_y(self) -> i32 {
        match self {
            FK::BridgeStraight | FK::BridgeCrossing | FK::BridgeEnd | FK::CastleEntrance | FK::StalkRoom => 5,
            FK::CorridorStairs => 9,
            _ => 2,
        }
    }
}

#[derive(Clone)]
struct W {
    k: FK,
    weight: i32,
    max: i32,
    placed: i32,
    in_row: bool,
}

struct Piece {
    k: FK,
    bb: BBox,
    dir: Dir,
    chest: bool,
}

struct L {
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    rng: JavaRandom,
    bridge: Vec<W>,
    castle: Vec<W>,
    prev: Option<FK>,
    sx: i32,
    sz: i32,
}

fn w(k: FK, weight: i32, max: i32, in_row: bool) -> W {
    W { k, weight, max, placed: 0, in_row }
}

fn total_weight(list: &[W]) -> i32 {
    let mut flag = false;
    let mut t = 0;
    for p in list {
        if p.max > 0 && p.placed < p.max {
            flag = true;
        }
        t += p.weight;
    }
    if flag {
        t
    } else {
        -1
    }
}

fn create(l: &L, k: FK, x: i32, y: i32, z: i32, dir: Dir) -> Option<BBox> {
    let (ox, oy, oz, bw, bh, bd) = k.dims();
    let bb = BBox::orient(x, y, z, ox, oy, oz, bw, bh, bd, dir);
    if bb.y0 > 10 && !l.pieces.iter().any(|p| p.bb.intersects(&bb)) {
        Some(bb)
    } else {
        None
    }
}

fn gen_add(l: &mut L, x: i32, y: i32, z: i32, dir: Dir, depth: i32, castle: bool) {
    if (x - l.sx).abs() > 112 || (z - l.sz).abs() > 112 {
        return;
    }
    let depth = depth + 1;
    let list = if castle { &l.castle } else { &l.bridge };
    let total = total_weight(list);
    let mut found: Option<(FK, BBox)> = None;
    let mut tries = 0;
    let ok = total > 0 && depth <= 30;
    while tries < 5 && ok && found.is_none() {
        tries += 1;
        let mut j = l.rng.next_int_bounded(total);
        let n = if castle { l.castle.len() } else { l.bridge.len() };
        for idx in 0..n {
            let wp = if castle { l.castle[idx].clone() } else { l.bridge[idx].clone() };
            j -= wp.weight;
            if j < 0 {
                if !(wp.max == 0 || wp.placed < wp.max) || (Some(wp.k) == l.prev && !wp.in_row) {
                    break;
                }
                if let Some(bb) = create(l, wp.k, x, y, z, dir) {
                    let wl = if castle { &mut l.castle } else { &mut l.bridge };
                    wl[idx].placed += 1;
                    l.prev = Some(wp.k);
                    if !(wl[idx].max == 0 || wl[idx].placed < wl[idx].max) {
                        wl.remove(idx);
                    }
                    found = Some((wp.k, bb));
                }
                break;
            }
        }
    }
    let (k, bb) = match found {
        Some(f) => f,
        None => match create(l, FK::BridgeEnd, x, y, z, dir) {
            Some(bb) => (FK::BridgeEnd, bb),
            None => return,
        },
    };
    let chest = matches!(k, FK::CorridorLeft | FK::CorridorRight) && l.rng.next_int_bounded(3) == 0;
    l.pieces.push(Piece { k, bb, dir, chest });
    l.pending.push(l.pieces.len() - 1);
}

fn child_fwd(l: &mut L, i: usize, ox: i32, oy: i32, castle: bool) {
    let (bb, d, depth) = (l.pieces[i].bb, l.pieces[i].dir, 0);
    let _ = depth;
    let g = l.pieces[i].k as i32; // profondeur approchée : le vanilla suit genDepth ; on la porte via `depth_of`
    let _ = g;
    let dep = DEPTH.with(|c| c.borrow().get(i).copied().unwrap_or(0));
    match d {
        Dir::North => gen_add(l, bb.x0 + ox, bb.y0 + oy, bb.z0 - 1, d, dep, castle),
        Dir::South => gen_add(l, bb.x0 + ox, bb.y0 + oy, bb.z1 + 1, d, dep, castle),
        Dir::West => gen_add(l, bb.x0 - 1, bb.y0 + oy, bb.z0 + ox, d, dep, castle),
        Dir::East => gen_add(l, bb.x1 + 1, bb.y0 + oy, bb.z0 + ox, d, dep, castle),
    }
}
fn child_left(l: &mut L, i: usize, oy: i32, oxz: i32, castle: bool) {
    let (bb, d) = (l.pieces[i].bb, l.pieces[i].dir);
    let dep = DEPTH.with(|c| c.borrow().get(i).copied().unwrap_or(0));
    match d {
        Dir::North | Dir::South => gen_add(l, bb.x0 - 1, bb.y0 + oy, bb.z0 + oxz, Dir::West, dep, castle),
        _ => gen_add(l, bb.x0 + oxz, bb.y0 + oy, bb.z0 - 1, Dir::North, dep, castle),
    }
}
fn child_right(l: &mut L, i: usize, oy: i32, oxz: i32, castle: bool) {
    let (bb, d) = (l.pieces[i].bb, l.pieces[i].dir);
    let dep = DEPTH.with(|c| c.borrow().get(i).copied().unwrap_or(0));
    match d {
        Dir::North | Dir::South => gen_add(l, bb.x1 + 1, bb.y0 + oy, bb.z0 + oxz, Dir::East, dep, castle),
        _ => gen_add(l, bb.x0 + oxz, bb.y0 + oy, bb.z1 + 1, Dir::South, dep, castle),
    }
}

thread_local! {
    /// genDepth des pièces (indexées comme `L::pieces`), local au thread pendant `build`.
    static DEPTH: std::cell::RefCell<Vec<i32>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn add_children(l: &mut L, i: usize) {
    match l.pieces[i].k {
        FK::BridgeStraight => child_fwd(l, i, 1, 3, false),
        FK::BridgeCrossing => {
            child_fwd(l, i, 8, 3, false);
            child_left(l, i, 3, 8, false);
            child_right(l, i, 3, 8, false);
        }
        FK::RoomCrossing => {
            child_fwd(l, i, 2, 0, false);
            child_left(l, i, 0, 2, false);
            child_right(l, i, 0, 2, false);
        }
        FK::StairsRoom => child_right(l, i, 6, 2, false),
        FK::CastleEntrance => child_fwd(l, i, 5, 3, true),
        FK::CorridorSmall => child_fwd(l, i, 1, 0, true),
        FK::CorridorCross => {
            child_fwd(l, i, 1, 0, true);
            child_left(l, i, 0, 1, true);
            child_right(l, i, 0, 1, true);
        }
        FK::CorridorRight => child_right(l, i, 0, 1, true),
        FK::CorridorLeft => child_left(l, i, 0, 1, true),
        FK::CorridorStairs => child_fwd(l, i, 1, 0, true),
        FK::TBalcony => {
            let o = if matches!(l.pieces[i].dir, Dir::West | Dir::North) { 5 } else { 1 };
            let a = l.rng.next_int_bounded(8) > 0;
            child_left(l, i, 0, o, a);
            let b = l.rng.next_int_bounded(8) > 0;
            child_right(l, i, 0, o, b);
        }
        FK::StalkRoom => child_fwd(l, i, 5, 3, true),
        FK::Throne | FK::BridgeEnd => {}
    }
}

struct M {
    brick: u16,
    air: u16,
}

fn fence(ns: bool) -> u16 {
    let (n, e) = if ns { ("true", "false") } else { ("false", "true") };
    stp("nether_brick_fence", &[("north", n), ("south", n), ("east", e), ("west", e), ("waterlogged", "false")])
}

fn stair(f: &str) -> u16 {
    stp("nether_brick_stairs", &[("facing", f), ("half", "bottom"), ("shape", "straight"), ("waterlogged", "false")])
}

fn hollow(c: &mut Ctx, m: &M, w: i32, h: i32, d: i32, floor_top: i32) {
    c.boxed(0, 0, 0, w - 1, h - 1, d - 1, m.brick, m.air, false);
    // sol de `floor_top` couches épaisses (jusqu'à `floor_top`) sous le niveau praticable
    c.fill(0, 0, 0, w - 1, floor_top - 1, d - 1, m.brick);
}

fn post(env: &dyn Env, bp: &mut Blueprint, rng: &mut JavaRandom, p: &Piece, m: &M) {
    let (_, _, _, bw, bh, bd) = p.k.dims();
    let mut c = Ctx { bp, env, bb: p.bb, dir: Some(p.dir), rng };
    let (b, air) = (m.brick, m.air);
    let wy = p.k.walk_y();
    let cx = (bw - 1) / 2;
    match p.k {
        FK::BridgeStraight | FK::BridgeEnd => {
            let len = bd - 1;
            c.fill(0, 3, 0, 4, 4, len, b);
            c.fill(1, 5, 0, 3, 8, len, air);
            for z in 0..=len {
                c.place(fence(true), 0, 5, z);
                c.place(fence(true), 4, 5, z);
                c.place(fence(true), 0, 6, z);
                c.place(fence(true), 4, 6, z);
            }
            let zs: Vec<i32> = if p.k == FK::BridgeEnd { vec![0, len] } else { vec![0, 1, len - 1, len] };
            for z in zs {
                for x in 0..5 {
                    c.column_down(b, x, 2, z);
                }
            }
            if p.k == FK::BridgeEnd {
                c.fill(0, 5, len, 4, 7, len, b);
            }
        }
        FK::BridgeCrossing => {
            c.fill(7, 3, 0, 11, 4, 18, b);
            c.fill(0, 3, 7, 18, 4, 11, b);
            c.fill(8, 5, 0, 10, 8, 18, air);
            c.fill(0, 5, 8, 18, 8, 10, air);
            for (x, z) in [(7, 7), (11, 7), (7, 11), (11, 11)] {
                c.fill(x, 5, z, x, 8, z, b);
                for y in 5..=6 {
                    let _ = y;
                }
            }
            for i in 0..=18 {
                for (x, z) in [(7, i), (11, i), (i, 7), (i, 11)] {
                    let in_arm = (x == 7 || x == 11) && !(7..=11).contains(&z) || (z == 7 || z == 11) && !(7..=11).contains(&x);
                    if in_arm {
                        c.place(fence(x == 7 || x == 11), x, 5, z);
                    }
                }
            }
            for (x, z) in [(8, 8), (10, 8), (8, 10), (10, 10), (9, 9)] {
                c.column_down(b, x, 2, z);
            }
            for z in [0, 18] {
                for x in 7..=11 {
                    c.column_down(b, x, 2, z);
                }
            }
            for x in [0, 18] {
                for z in 7..=11 {
                    c.column_down(b, x, 2, z);
                }
            }
        }
        FK::RoomCrossing | FK::StairsRoom | FK::Throne => {
            hollow(&mut c, m, bw, bh - 1, bd, 2);
            for (x, z) in [(0, 0), (bw - 1, 0), (0, bd - 1), (bw - 1, bd - 1)] {
                c.column_down(b, x, -1, z);
            }
            if p.k == FK::StairsRoom {
                for i in 0..5 {
                    c.fill(2, 2 + i, 5 - i, 4, 2 + i, 5 - i, b);
                    c.fill(2, 3 + i, 5 - i, 4, 3 + i, 5 - i, stair("north"));
                }
                c.fill(5, 7, 2, 6, 7, 4, b);
            }
            if p.k == FK::Throne {
                c.fill(1, 2, 5, 5, 3, 7, b);
                c.fill(2, 4, 4, 4, 5, 6, b);
                c.fill(3, 4, 5, 3, 4, 5, b);
                for (x, z) in [(2, 4), (3, 4), (4, 4), (2, 5), (4, 5), (2, 6), (3, 6), (4, 6)] {
                    c.place(fence(true), x, 5, z);
                    c.place(fence(false), x, 6, z);
                }
                c.spawner(3, 5, 5, "blaze");
                c.place(stair("south"), 3, 2, 4);
            }
        }
        FK::CastleEntrance | FK::StalkRoom => {
            c.boxed(0, 0, 0, bw - 1, bh - 1, bd - 1, b, air, false);
            c.fill(0, 0, 0, bw - 1, 4, bd - 1, b);
            for (x, z) in [(3, 3), (9, 3), (3, 9), (9, 9)] {
                c.fill(x, 5, z, x, bh - 2, z, b);
            }
            if p.k == FK::StalkRoom {
                let sand = st("soul_sand");
                for x in (2..=4).chain(8..=10) {
                    for z in 2..=10 {
                        c.place(sand, x, 5, z);
                        let age = c.rng.next_int_bounded(4).to_string();
                        c.place(stp("nether_wart", &[("age", &age)]), x, 6, z);
                    }
                }
            } else {
                c.fill(4, 5, 4, 8, 5, 8, st("lava"));
            }
        }
        FK::CorridorSmall | FK::CorridorCross | FK::CorridorRight | FK::CorridorLeft | FK::CorridorStairs | FK::TBalcony => {
            if p.k == FK::CorridorStairs {
                c.boxed(0, 0, 0, 4, bh - 1, bd - 1, b, air, false);
                c.fill(0, 0, 0, 4, 1, bd - 1, b);
                for z in 0..bd {
                    let y = (7 - (z * 7 / (bd - 1))).max(0) + 2;
                    c.fill(1, 2, z, 3, y - 1, z, b);
                    c.fill(1, y, z, 3, y, z, stair("north"));
                    c.fill(1, y + 1, z, 3, y + 5, z, air);
                }
            } else {
                hollow(&mut c, m, bw, bh, bd, 2);
                c.fill(1, 2, 1, bw - 2, bh - 2, bd - 2, air);
                if p.k == FK::TBalcony {
                    c.fill(0, 4, 3, 0, 5, 5, air);
                    c.fill(bw - 1, 4, 3, bw - 1, 5, 5, air);
                    c.fill(0, 3, 3, 0, 3, 5, fence(true));
                }
                // fenêtres à barreaux de briques du Nether
                for z in 1..bd - 1 {
                    c.place(fence(true), 0, 3, z);
                    c.place(fence(true), bw - 1, 3, z);
                }
                if p.chest && p.k != FK::TBalcony {
                    c.chest(bw / 2, 2, bd / 2, Dir::North, &NETHER_BRIDGE);
                }
            }
            for (x, z) in [(0, 0), (bw - 1, 0), (0, bd - 1), (bw - 1, bd - 1)] {
                c.column_down(b, x, -1, z);
            }
        }
    }
    // Ouverture d'entrée (dans la paroi du parent comprise), au niveau praticable.
    let w2 = if matches!(p.k, FK::BridgeStraight | FK::BridgeEnd) { 5 } else { bw };
    let cxx = (w2 - 1) / 2;
    let _ = cx;
    c.fill(cxx - 1, wy, -1, cxx + 1, wy + 3, 0, air);
    if matches!(p.k, FK::BridgeStraight | FK::BridgeCrossing | FK::BridgeEnd) {
        // le parent est un pont : pas de paroi à percer, le sol reste continu
        c.fill(cxx - 1, wy - 1, -1, cxx + 1, wy - 1, -1, b);
    }
    // Certaines sorties de pièces closes : percées par les enfants via leur entrée.
    let _ = registry();
}

/// Plan complet de la forteresse démarrant au chunk (cx, cz).
pub fn build(env: &dyn Env, cx: i32, cz: i32) -> Blueprint {
    let seed = env.world_seed();
    let mut rng = JavaRandom::new(0);
    rng.set_large_feature_seed(seed, cx, cz);
    let (x, z) = (cx * 16 + 2, cz * 16 + 2);
    let dir = Dir::random(&mut rng);
    let start = Piece { k: FK::BridgeCrossing, bb: BBox::new(x, 64, z, x + 18, 73, z + 18), dir, chest: false };
    let mut l = L {
        pieces: vec![start],
        pending: Vec::new(),
        rng,
        bridge: vec![
            w(FK::BridgeStraight, 30, 0, true),
            w(FK::BridgeCrossing, 10, 4, false),
            w(FK::RoomCrossing, 10, 4, false),
            w(FK::StairsRoom, 10, 3, false),
            w(FK::Throne, 5, 2, false),
            w(FK::CastleEntrance, 5, 1, false),
        ],
        castle: vec![
            w(FK::CorridorSmall, 25, 0, true),
            w(FK::CorridorCross, 15, 5, false),
            w(FK::CorridorRight, 5, 10, false),
            w(FK::CorridorLeft, 5, 10, false),
            w(FK::CorridorStairs, 10, 3, true),
            w(FK::TBalcony, 7, 2, false),
            w(FK::StalkRoom, 5, 2, false),
        ],
        prev: None,
        sx: x,
        sz: z,
    };
    // genDepth par pièce (le départ est à 0, chaque enfant = profondeur du parent + 1 via gen_add).
    DEPTH.with(|d| {
        let mut d = d.borrow_mut();
        d.clear();
        d.push(0);
    });
    add_children(&mut l, 0);
    let mut processed = 1usize;
    // Chaque pièce créée reçoit genDepth = (profondeur de génération + 1).
    loop {
        // enregistrer les profondeurs des pièces créées depuis le dernier passage
        DEPTH.with(|d| {
            let mut d = d.borrow_mut();
            while d.len() < l.pieces.len() {
                let parent_depth = *d.get(processed.saturating_sub(1)).unwrap_or(&0);
                d.push(parent_depth + 1);
            }
        });
        if l.pending.is_empty() {
            break;
        }
        let k = l.rng.next_int_bounded(l.pending.len() as i32) as usize;
        let idx = l.pending.remove(k);
        processed = idx + 1;
        add_children(&mut l, idx);
    }
    // moveInsideHeights(48, 70)
    let mut all = l.pieces[0].bb;
    for p in &l.pieces {
        all.encapsulate(&p.bb);
    }
    let i = 70 - 48 + 1 - all.yspan();
    let j = if i > 1 { 48 + l.rng.next_int_bounded(i) } else { 48 };
    let dy = j - all.y0;
    for p in l.pieces.iter_mut() {
        p.bb = p.bb.moved(0, dy, 0);
    }
    let m = M { brick: st("nether_bricks"), air: 0 };
    let mut bp = Blueprint::default();
    let mut prng = JavaRandom::new(seed ^ (cx as i64).wrapping_mul(341873128712) ^ (cz as i64).wrapping_mul(132897987541) ^ 0x4e46);
    for p in &l.pieces {
        post(env, &mut bp, &mut prng, p, &m);
    }
    bp
}
