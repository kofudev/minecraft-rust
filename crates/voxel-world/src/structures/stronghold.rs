//! Forteresse enterrée (`StrongholdPieces` 1.16.5) : positions en anneaux vanilla (`generatePositions`),
//! départ en escalier en colimaçon suivi d'un carrefour imposé, choix des pièces par poids et limites
//! (pièce précédente exclue, bibliothèque à profondeur > 4, salle du portail > 5, essai des pièces
//! suivantes de la liste quand la pièce tirée ne rentre pas), couloirs de liaison (`Corridor`),
//! portes (ouverture, bois, grilles, fer avec boutons) et contenu de chaque pièce repris de
//! `addComponentParts`. Recherche de biome des anneaux : échantillonnage réservoir sur le carré de
//! 112 blocs, biomes non océaniques (approximation de `findBiomeHorizontal`). Écart : les blocs des
//! pièces sont tirés avec un seul générateur pour toute la structure (vanilla : un par chunk).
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
    /// Escalier en colimaçon (`Stairs`, aussi la pièce de départ).
    Spiral,
    /// Carrefour à cinq sorties (`Crossing`).
    Five,
    ChestCorr,
    Library,
    Portal,
    /// Couloir de liaison sans issue (`Corridor`), longueur variable.
    Filler,
}

impl SK {
    /// (offX, offY, offZ, w, h, d) de `getComponentToAddBoundingBox` dans `createPiece`.
    fn dims(self) -> (i32, i32, i32, i32, i32, i32) {
        match self {
            SK::Straight | SK::ChestCorr => (-1, -1, 0, 5, 5, 7),
            SK::Prison => (-1, -1, 0, 9, 5, 11),
            SK::Left | SK::Right => (-1, -1, 0, 5, 5, 5),
            SK::Room => (-4, -1, 0, 11, 7, 11),
            SK::StraightStairs => (-1, -7, 0, 5, 11, 8),
            SK::Spiral => (-1, -7, 0, 5, 11, 5),
            SK::Five => (-4, -3, 0, 10, 9, 11),
            SK::Library => (-4, -1, 0, 14, 11, 15),
            SK::Portal => (-4, -1, 0, 11, 8, 16),
            SK::Filler => (-1, -1, 0, 5, 5, 4),
        }
    }
}

/// `Stronghold.Door`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Door {
    Opening,
    Wood,
    Grates,
    Iron,
}

/// `getRandomDoor` : ouverture 2 fois sur 5, sinon bois, grilles ou fer.
fn random_door(r: &mut JavaRandom) -> Door {
    match r.next_int_bounded(5) {
        2 => Door::Wood,
        3 => Door::Grates,
        4 => Door::Iron,
        _ => Door::Opening,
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
    door: Door,
    /// Drapeaux du constructeur : couloir droit (expandsX, expandsZ), carrefour (leftLow, leftHigh,
    /// rightLow, rightHigh), bibliothèque (grande salle).
    f: [bool; 4],
    /// Type de salle (`RoomCrossing.roomType`, 0..4).
    room: i32,
}

struct L {
    pieces: Vec<P>,
    pending: Vec<usize>,
    rng: JavaRandom,
    wts: Vec<Wt>,
    /// `strongComponentType` : pièce imposée au prochain ajout (carrefour après le départ).
    forced: Option<SK>,
    /// `lastPlaced` : la même pièce ne peut pas être tirée deux fois de suite.
    last: Option<SK>,
    portal: bool,
    sx: i32,
    sz: i32,
}

/// `canStrongholdGoDeeper` et absence de chevauchement.
fn fits(l: &L, bb: &BBox) -> bool {
    bb.y0 > 10 && !l.pieces.iter().any(|p| p.bb.intersects(bb))
}

/// `createPiece` de chaque pièce puis son constructeur (tirages aléatoires dans le même ordre).
fn create(l: &mut L, k: SK, x: i32, y: i32, z: i32, dir: Dir, depth: i32) -> Option<P> {
    let bb = if k == SK::Library {
        let big = BBox::orient(x, y, z, -4, -1, 0, 14, 11, 15, dir);
        if fits(l, &big) {
            big
        } else {
            let small = BBox::orient(x, y, z, -4, -1, 0, 14, 6, 15, dir);
            if !fits(l, &small) {
                return None;
            }
            small
        }
    } else {
        let (ox, oy, oz, w, h, d) = k.dims();
        let bb = BBox::orient(x, y, z, ox, oy, oz, w, h, d, dir);
        if !fits(l, &bb) {
            return None;
        }
        bb
    };
    let r = &mut l.rng;
    let door = if k == SK::Portal { Door::Grates } else { random_door(r) };
    let mut f = [false; 4];
    let mut room = 0;
    match k {
        SK::Straight => {
            f[0] = r.next_int_bounded(2) == 0;
            f[1] = r.next_int_bounded(2) == 0;
        }
        SK::Room => room = r.next_int_bounded(5),
        SK::Five => {
            f[0] = r.next_bool();
            f[1] = r.next_bool();
            f[2] = r.next_bool();
            f[3] = r.next_int_bounded(3) > 0;
        }
        SK::Library => f[0] = bb.yspan() > 6,
        _ => {}
    }
    Some(P { k, bb, dir, depth, door, f, room })
}

/// `Corridor.findPieceBox` : couloir raccourci jusqu'à la pièce qu'il touche (même niveau).
fn filler(l: &L, x: i32, y: i32, z: i32, dir: Dir, depth: i32) -> Option<P> {
    let bb = BBox::orient(x, y, z, -1, -1, 0, 5, 5, 4, dir);
    let hit = l.pieces.iter().find(|p| p.bb.intersects(&bb))?;
    if hit.bb.y0 != bb.y0 {
        return None;
    }
    for j in (1..=3).rev() {
        let shorter = BBox::orient(x, y, z, -1, -1, 0, 5, 5, j - 1, dir);
        if !hit.bb.intersects(&shorter) {
            let bb = BBox::orient(x, y, z, -1, -1, 0, 5, 5, j, dir);
            return (bb.y0 > 1).then_some(P { k: SK::Filler, bb, dir, depth, door: Door::Opening, f: [false; 4], room: 0 });
        }
    }
    None
}

/// `generatePieceFromSmallDoor`.
fn from_small_door(l: &mut L, x: i32, y: i32, z: i32, dir: Dir, depth: i32) -> Option<P> {
    // `canAddStructurePieces` : poids total de la liste et au moins une pièce limitée restante.
    let total: i32 = l.wts.iter().map(|w| w.weight).sum();
    if !l.wts.iter().any(|w| w.max > 0 && w.placed < w.max) {
        return None;
    }
    if let Some(k) = l.forced.take() {
        if let Some(p) = create(l, k, x, y, z, dir, depth) {
            return Some(p);
        }
    }
    for _ in 0..5 {
        let mut j = l.rng.next_int_bounded(total);
        let mut i = 0;
        while i < l.wts.len() {
            j -= l.wts[i].weight;
            if j < 0 {
                let w = &l.wts[i];
                let deep_enough = match w.k {
                    SK::Library => depth > 4,
                    SK::Portal => depth > 5,
                    _ => true,
                };
                if !(w.max == 0 || w.placed < w.max) || !deep_enough || l.last == Some(w.k) {
                    break;
                }
                let k = w.k;
                if let Some(p) = create(l, k, x, y, z, dir, depth) {
                    l.wts[i].placed += 1;
                    l.last = Some(k);
                    if l.wts[i].max != 0 && l.wts[i].placed >= l.wts[i].max {
                        l.wts.remove(i);
                    }
                    if k == SK::Portal {
                        l.portal = true;
                    }
                    return Some(p);
                }
                // Pièce tirée trop grande : vanilla essaie les suivantes de la liste (j reste négatif).
            }
            i += 1;
        }
    }
    filler(l, x, y, z, dir, depth)
}

/// `generateAndAddPiece`.
fn gen_add(l: &mut L, x: i32, y: i32, z: i32, dir: Dir, depth: i32) {
    if depth > 50 || (x - l.sx).abs() > 112 || (z - l.sz).abs() > 112 {
        return;
    }
    if let Some(p) = from_small_door(l, x, y, z, dir, depth + 1) {
        l.pieces.push(p);
        l.pending.push(l.pieces.len() - 1);
    }
}

/// `getNextComponentNormal` (droit devant).
fn fwd(l: &mut L, i: usize, ox: i32, oy: i32) {
    let (bb, d, dep) = (l.pieces[i].bb, l.pieces[i].dir, l.pieces[i].depth);
    match d {
        Dir::North => gen_add(l, bb.x0 + ox, bb.y0 + oy, bb.z0 - 1, d, dep),
        Dir::South => gen_add(l, bb.x0 + ox, bb.y0 + oy, bb.z1 + 1, d, dep),
        Dir::West => gen_add(l, bb.x0 - 1, bb.y0 + oy, bb.z0 + ox, d, dep),
        Dir::East => gen_add(l, bb.x1 + 1, bb.y0 + oy, bb.z0 + ox, d, dep),
    }
}
/// `getNextComponentX` (décalage vertical `oy`, latéral `o`).
fn left(l: &mut L, i: usize, oy: i32, o: i32) {
    let (bb, d, dep) = (l.pieces[i].bb, l.pieces[i].dir, l.pieces[i].depth);
    match d {
        Dir::North | Dir::South => gen_add(l, bb.x0 - 1, bb.y0 + oy, bb.z0 + o, Dir::West, dep),
        _ => gen_add(l, bb.x0 + o, bb.y0 + oy, bb.z0 - 1, Dir::North, dep),
    }
}
/// `getNextComponentZ`.
fn right(l: &mut L, i: usize, oy: i32, o: i32) {
    let (bb, d, dep) = (l.pieces[i].bb, l.pieces[i].dir, l.pieces[i].depth);
    match d {
        Dir::North | Dir::South => gen_add(l, bb.x1 + 1, bb.y0 + oy, bb.z0 + o, Dir::East, dep),
        _ => gen_add(l, bb.x0 + o, bb.y0 + oy, bb.z1 + 1, Dir::South, dep),
    }
}

/// `buildComponent` de chaque pièce.
fn children(l: &mut L, i: usize) {
    let p = &l.pieces[i];
    let (k, dir, f) = (p.k, p.dir, p.f);
    let ne = matches!(dir, Dir::North | Dir::East);
    match k {
        SK::Straight => {
            fwd(l, i, 1, 1);
            if f[0] {
                left(l, i, 1, 2);
            }
            if f[1] {
                right(l, i, 1, 2);
            }
        }
        SK::Left if ne => left(l, i, 1, 1),
        SK::Left => right(l, i, 1, 1),
        SK::Right if ne => right(l, i, 1, 1),
        SK::Right => left(l, i, 1, 1),
        SK::Room => {
            fwd(l, i, 4, 1);
            left(l, i, 1, 4);
            right(l, i, 1, 4);
        }
        SK::Spiral => {
            if i == 0 {
                l.forced = Some(SK::Five);
            }
            fwd(l, i, 1, 1);
        }
        SK::StraightStairs | SK::ChestCorr | SK::Prison => fwd(l, i, 1, 1),
        SK::Five => {
            // Décalages inversés vers l'ouest et le nord, comme vanilla (sorties parfois face à un mur).
            let (a, b) = if matches!(dir, Dir::West | Dir::North) { (5, 3) } else { (3, 5) };
            fwd(l, i, 5, 1);
            if f[0] {
                left(l, i, a, 1);
            }
            if f[1] {
                left(l, i, b, 7);
            }
            if f[2] {
                right(l, i, a, 1);
            }
            if f[3] {
                right(l, i, b, 7);
            }
        }
        SK::Library | SK::Portal | SK::Filler => {}
    }
}

/// `STRONGHOLD_STONES` : briques fissurées, moussues, infestées ou normales sur les parois ; air dedans.
fn stones(r: &mut JavaRandom, _x: i32, _y: i32, _z: i32, wall: bool) -> u16 {
    if !wall {
        return st("cave_air");
    }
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

fn bars(dirs: &[&str]) -> u16 {
    let t: Vec<(&str, &str)> = dirs.iter().map(|d| (*d, "true")).collect();
    stp("iron_bars", &t)
}

fn fence(dirs: &[&str]) -> u16 {
    let t: Vec<(&str, &str)> = dirs.iter().map(|d| (*d, "true")).collect();
    stp("oak_fence", &t)
}

/// `placeDoor` : ouverture de 3x3 ou encadrement de briques avec porte en bois, grilles ou porte en fer.
fn place_door(c: &mut Ctx, door: Door, x: i32, y: i32, z: i32) {
    let air = st("cave_air");
    let bricks = st("stone_bricks");
    let frame = |c: &mut Ctx| {
        for (dx, dy) in [(0, 0), (0, 1), (0, 2), (1, 2), (2, 2), (2, 1), (2, 0)] {
            c.place(bricks, x + dx, y + dy, z);
        }
    };
    match door {
        Door::Opening => c.fill(x, y, z, x + 2, y + 2, z, air),
        Door::Wood => {
            frame(c);
            c.place(st("oak_door"), x + 1, y, z);
            c.place(stp("oak_door", &[("half", "upper")]), x + 1, y + 1, z);
        }
        Door::Grates => {
            c.place(air, x + 1, y, z);
            c.place(air, x + 1, y + 1, z);
            c.place(bars(&["west"]), x, y, z);
            c.place(bars(&["west"]), x, y + 1, z);
            c.place(bars(&["east", "west"]), x, y + 2, z);
            c.place(bars(&["east", "west"]), x + 1, y + 2, z);
            c.place(bars(&["east", "west"]), x + 2, y + 2, z);
            c.place(bars(&["east"]), x + 2, y + 1, z);
            c.place(bars(&["east"]), x + 2, y, z);
        }
        Door::Iron => {
            frame(c);
            c.place(st("iron_door"), x + 1, y, z);
            c.place(stp("iron_door", &[("half", "upper")]), x + 1, y + 1, z);
            c.place(stp("stone_button", &[("facing", "north")]), x + 2, y + 1, z + 1);
            c.place(stp("stone_button", &[("facing", "south")]), x + 2, y + 1, z - 1);
        }
    }
}

fn shell(c: &mut Ctx, x1: i32, y1: i32, z1: i32, skip_air: bool) {
    c.boxed_sel(0, 0, 0, x1, y1, z1, skip_air, &mut stones);
}

#[allow(clippy::too_many_arguments)]
fn rand_fill(c: &mut Ctx, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
    c.boxed_sel(x0, y0, z0, x1, y1, z1, false, &mut stones);
}

/// `addComponentParts` de chaque pièce (coordonnées locales vanilla).
fn post(env: &dyn Env, bp: &mut Blueprint, rng: &mut JavaRandom, p: &P) {
    let mut c = Ctx { bp, env, bb: p.bb, dir: Some(p.dir), rng };
    let c = &mut c;
    let air = st("cave_air");
    let bricks = st("stone_bricks");
    let slab = st("smooth_stone_slab");
    let torch = |f: &str| stp("wall_torch", &[("facing", f)]);
    match p.k {
        SK::Straight => {
            shell(c, 4, 4, 6, true);
            place_door(c, p.door, 1, 1, 0);
            place_door(c, Door::Opening, 1, 1, 6);
            c.chance_place(0.1, torch("east"), 1, 2, 1);
            c.chance_place(0.1, torch("west"), 3, 2, 1);
            c.chance_place(0.1, torch("east"), 1, 2, 5);
            c.chance_place(0.1, torch("west"), 3, 2, 5);
            if p.f[0] {
                c.fill(0, 1, 2, 0, 3, 4, air);
            }
            if p.f[1] {
                c.fill(4, 1, 2, 4, 3, 4, air);
            }
        }
        SK::ChestCorr => {
            shell(c, 4, 4, 6, true);
            place_door(c, p.door, 1, 1, 0);
            place_door(c, Door::Opening, 1, 1, 6);
            c.fill(3, 1, 2, 3, 1, 4, bricks);
            let sslab = st("stone_brick_slab");
            for (x, y, z) in [(3, 1, 1), (3, 1, 5), (3, 2, 2), (3, 2, 4)] {
                c.place(sslab, x, y, z);
            }
            for z in 2..=4 {
                c.place(sslab, 2, 1, z);
            }
            c.chest(3, 2, 3, Dir::West, &STRONGHOLD_CORRIDOR);
        }
        SK::Prison => {
            shell(c, 8, 4, 10, true);
            place_door(c, p.door, 1, 1, 0);
            c.fill(1, 1, 10, 3, 3, 10, air);
            for z in [1, 3, 7, 9] {
                rand_fill(c, 4, 1, z, 4, 3, z);
            }
            let ns = bars(&["north", "south"]);
            let we = bars(&["west", "east"]);
            for y in 1..=3 {
                c.place(ns, 4, y, 4);
                c.place(bars(&["north", "south", "east"]), 4, y, 5);
                c.place(ns, 4, y, 6);
                for x in 5..=7 {
                    c.place(we, x, y, 5);
                }
            }
            c.place(ns, 4, 3, 2);
            c.place(ns, 4, 3, 8);
            let door = stp("iron_door", &[("facing", "west")]);
            let upper = stp("iron_door", &[("facing", "west"), ("half", "upper")]);
            for z in [2, 8] {
                c.place(door, 4, 1, z);
                c.place(upper, 4, 2, z);
            }
        }
        SK::Left | SK::Right => {
            shell(c, 4, 4, 4, true);
            place_door(c, p.door, 1, 1, 0);
            let ne = matches!(p.dir, Dir::North | Dir::East);
            if (p.k == SK::Left) == ne {
                c.fill(0, 1, 1, 0, 3, 3, air);
            } else {
                c.fill(4, 1, 1, 4, 3, 3, air);
            }
        }
        SK::Room => {
            shell(c, 10, 6, 10, true);
            place_door(c, p.door, 4, 1, 0);
            c.fill(4, 1, 10, 6, 3, 10, air);
            c.fill(0, 1, 4, 0, 3, 6, air);
            c.fill(10, 1, 4, 10, 3, 6, air);
            match p.room {
                0 => {
                    for y in 1..=3 {
                        c.place(bricks, 5, y, 5);
                    }
                    c.place(torch("west"), 4, 3, 5);
                    c.place(torch("east"), 6, 3, 5);
                    c.place(torch("south"), 5, 3, 4);
                    c.place(torch("north"), 5, 3, 6);
                    for (x, z) in [(4, 4), (4, 5), (4, 6), (6, 4), (6, 5), (6, 6), (5, 4), (5, 6)] {
                        c.place(slab, x, 1, z);
                    }
                }
                1 => {
                    for i in 0..5 {
                        c.place(bricks, 3, 1, 3 + i);
                        c.place(bricks, 7, 1, 3 + i);
                        c.place(bricks, 3 + i, 1, 3);
                        c.place(bricks, 3 + i, 1, 7);
                    }
                    for y in 1..=3 {
                        c.place(bricks, 5, y, 5);
                    }
                    c.place(st("water"), 5, 4, 5);
                }
                2 => {
                    let cobble = st("cobblestone");
                    for i in 1..=9 {
                        c.place(cobble, 1, 3, i);
                        c.place(cobble, 9, 3, i);
                        c.place(cobble, i, 3, 1);
                        c.place(cobble, i, 3, 9);
                    }
                    for (x, y, z) in [(5, 1, 4), (5, 1, 6), (5, 3, 4), (5, 3, 6), (4, 1, 5), (6, 1, 5), (4, 3, 5), (6, 3, 5)] {
                        c.place(cobble, x, y, z);
                    }
                    for y in 1..=3 {
                        for (x, z) in [(4, 4), (6, 4), (4, 6), (6, 6)] {
                            c.place(cobble, x, y, z);
                        }
                    }
                    c.place(st("torch"), 5, 3, 5);
                    let planks = st("oak_planks");
                    for z in 2..=8 {
                        c.place(planks, 2, 3, z);
                        c.place(planks, 3, 3, z);
                        if z <= 3 || z >= 7 {
                            for x in 4..=6 {
                                c.place(planks, x, 3, z);
                            }
                        }
                        c.place(planks, 7, 3, z);
                        c.place(planks, 8, 3, z);
                    }
                    let ladder = stp("ladder", &[("facing", "west")]);
                    for y in 1..=3 {
                        c.place(ladder, 9, y, 3);
                    }
                    c.chest(3, 4, 8, Dir::North, &STRONGHOLD_CROSSING);
                }
                _ => {}
            }
        }
        SK::StraightStairs => {
            shell(c, 4, 10, 7, true);
            place_door(c, p.door, 1, 7, 0);
            place_door(c, Door::Opening, 1, 1, 7);
            let stairs = stp("cobblestone_stairs", &[("facing", "south")]);
            for i in 0..6 {
                for x in 1..=3 {
                    c.place(stairs, x, 6 - i, 1 + i);
                    if i < 5 {
                        c.place(bricks, x, 5 - i, 1 + i);
                    }
                }
            }
        }
        SK::Spiral => {
            shell(c, 4, 10, 4, true);
            place_door(c, p.door, 1, 7, 0);
            place_door(c, Door::Opening, 1, 1, 4);
            for (s, x, y, z) in [
                (bricks, 2, 6, 1),
                (bricks, 1, 5, 1),
                (slab, 1, 6, 1),
                (bricks, 1, 5, 2),
                (bricks, 1, 4, 3),
                (slab, 1, 5, 3),
                (bricks, 2, 4, 3),
                (bricks, 3, 3, 3),
                (slab, 3, 4, 3),
                (bricks, 3, 3, 2),
                (bricks, 3, 2, 1),
                (slab, 3, 3, 1),
                (bricks, 2, 2, 1),
                (bricks, 1, 1, 1),
                (slab, 1, 2, 1),
                (bricks, 1, 1, 2),
                (slab, 1, 1, 3),
            ] {
                c.place(s, x, y, z);
            }
        }
        SK::Five => {
            shell(c, 9, 8, 10, true);
            place_door(c, p.door, 4, 3, 0);
            if p.f[0] {
                c.fill(0, 3, 1, 0, 5, 3, air);
            }
            if p.f[2] {
                c.fill(9, 3, 1, 9, 5, 3, air);
            }
            if p.f[1] {
                c.fill(0, 5, 7, 0, 7, 9, air);
            }
            if p.f[3] {
                c.fill(9, 5, 7, 9, 7, 9, air);
            }
            c.fill(5, 1, 10, 7, 3, 10, air);
            rand_fill(c, 1, 2, 1, 8, 2, 6);
            rand_fill(c, 4, 1, 5, 4, 4, 9);
            rand_fill(c, 8, 1, 5, 8, 4, 9);
            rand_fill(c, 1, 4, 7, 3, 4, 9);
            rand_fill(c, 1, 3, 5, 3, 3, 6);
            c.fill(1, 3, 4, 3, 3, 4, slab);
            c.fill(1, 4, 6, 3, 4, 6, slab);
            rand_fill(c, 5, 1, 7, 7, 1, 8);
            c.fill(5, 1, 9, 7, 1, 9, slab);
            c.fill(5, 2, 7, 7, 2, 7, slab);
            c.fill(4, 5, 7, 4, 5, 9, slab);
            c.fill(8, 5, 7, 8, 5, 9, slab);
            c.fill(5, 5, 7, 7, 5, 9, stp("smooth_stone_slab", &[("type", "double")]));
            c.place(torch("south"), 6, 5, 6);
        }
        SK::Library => library(c, p),
        SK::Portal => portal(c),
        SK::Filler => {
            let steps = if matches!(p.dir, Dir::North | Dir::South) { p.bb.zspan() } else { p.bb.xspan() };
            for z in 0..steps {
                for x in 0..=4 {
                    c.place(bricks, x, 0, z);
                    c.place(bricks, x, 4, z);
                }
                for y in 1..=3 {
                    c.place(bricks, 0, y, z);
                    c.place(air, 1, y, z);
                    c.place(air, 2, y, z);
                    c.place(air, 3, y, z);
                    c.place(bricks, 4, y, z);
                }
            }
        }
    }
}

/// `Library.addComponentParts` : rayonnages, colonnes de planches avec torches, toiles d'araignée ;
/// grande salle : mezzanine avec garde-corps, échelle et lustre.
fn library(c: &mut Ctx, p: &P) {
    let large = p.f[0];
    let h = if large { 11 } else { 6 };
    shell(c, 13, h - 1, 14, true);
    place_door(c, p.door, 4, 1, 0);
    let web = st("cobweb");
    c.maybe_box(2, 1, 1, 11, 4, 13, 0.07, web, web, false);
    let planks = st("oak_planks");
    let shelf = st("bookshelf");
    let torch = |f: &str| stp("wall_torch", &[("facing", f)]);
    for z in 1..=13 {
        let s = if (z - 1) % 4 == 0 { planks } else { shelf };
        c.fill(1, 1, z, 1, 4, z, s);
        c.fill(12, 1, z, 12, 4, z, s);
        if s == planks {
            c.place(torch("east"), 2, 3, z);
            c.place(torch("west"), 11, 3, z);
        }
        if large {
            c.fill(1, 6, z, 1, 9, z, s);
            c.fill(12, 6, z, 12, 9, z, s);
        }
    }
    for z in (3..12).step_by(2) {
        c.fill(3, 1, z, 4, 3, z, shelf);
        c.fill(6, 1, z, 7, 3, z, shelf);
        c.fill(9, 1, z, 10, 3, z, shelf);
    }
    if large {
        c.fill(1, 5, 1, 3, 5, 13, planks);
        c.fill(10, 5, 1, 12, 5, 13, planks);
        c.fill(4, 5, 1, 9, 5, 2, planks);
        c.fill(4, 5, 12, 9, 5, 13, planks);
        for (x, z) in [(9, 11), (8, 11), (9, 10)] {
            c.place(planks, x, 5, z);
        }
        let ns = fence(&["north", "south"]);
        let we = fence(&["west", "east"]);
        c.fill(3, 6, 3, 3, 6, 11, ns);
        c.fill(10, 6, 3, 10, 6, 9, ns);
        c.fill(4, 6, 2, 9, 6, 2, we);
        c.fill(4, 6, 12, 7, 6, 12, we);
        c.place(fence(&["north", "east"]), 3, 6, 2);
        c.place(fence(&["south", "east"]), 3, 6, 12);
        c.place(fence(&["north", "west"]), 10, 6, 2);
        for i in 0..=2 {
            c.place(fence(&["south", "west"]), 8 + i, 6, 12 - i);
            if i != 2 {
                c.place(fence(&["north", "east"]), 8 + i, 6, 11 - i);
            }
        }
        let ladder = stp("ladder", &[("facing", "south")]);
        for y in 1..=7 {
            c.place(ladder, 10, y, 13);
        }
        // Lustre : deux poteaux depuis le plafond, bras en croix portant six torches.
        let e = fence(&["east"]);
        let w = fence(&["west"]);
        c.place(e, 6, 9, 7);
        c.place(w, 7, 9, 7);
        c.place(e, 6, 8, 7);
        c.place(w, 7, 8, 7);
        let cross = fence(&["north", "south", "west", "east"]);
        c.place(cross, 6, 7, 7);
        c.place(cross, 7, 7, 7);
        c.place(e, 5, 7, 7);
        c.place(w, 8, 7, 7);
        c.place(fence(&["south"]), 6, 7, 6);
        c.place(fence(&["north"]), 6, 7, 8);
        c.place(fence(&["south"]), 7, 7, 6);
        c.place(fence(&["north"]), 7, 7, 8);
        let t = st("torch");
        for (x, z) in [(5, 7), (8, 7), (6, 6), (6, 8), (7, 6), (7, 8)] {
            c.place(t, x, 8, z);
        }
    }
    c.chest(3, 3, 5, Dir::West, &STRONGHOLD_LIBRARY);
    if large {
        c.place(st("cave_air"), 12, 9, 1);
        c.chest(12, 8, 1, Dir::South, &STRONGHOLD_LIBRARY);
    }
}

/// `PortalRoom.addComponentParts` : bassins de lave, grilles, escalier vers l'estrade, cadres tournés
/// vers le centre (10 % d'œil chacun ; portail allumé si les 12 en ont), générateur de poissons d'argent.
fn portal(c: &mut Ctx) {
    shell(c, 10, 7, 15, false);
    place_door(c, Door::Grates, 4, 1, 0);
    let y = 6;
    rand_fill(c, 1, y, 1, 1, y, 14);
    rand_fill(c, 9, y, 1, 9, y, 14);
    rand_fill(c, 2, y, 1, 8, y, 2);
    rand_fill(c, 2, y, 14, 8, y, 14);
    rand_fill(c, 1, 1, 1, 2, 1, 4);
    rand_fill(c, 8, 1, 1, 9, 1, 4);
    let lava = st("lava");
    c.fill(1, 1, 1, 1, 1, 3, lava);
    c.fill(9, 1, 1, 9, 1, 3, lava);
    rand_fill(c, 3, 1, 8, 7, 1, 12);
    c.fill(4, 1, 9, 6, 1, 11, lava);
    let ns = bars(&["north", "south"]);
    let we = bars(&["west", "east"]);
    for z in (3..14).step_by(2) {
        c.fill(0, 3, z, 0, 4, z, ns);
        c.fill(10, 3, z, 10, 4, z, ns);
    }
    for x in (2..9).step_by(2) {
        c.fill(x, 3, 15, x, 4, 15, we);
    }
    let stairs = stp("stone_brick_stairs", &[("facing", "north")]);
    rand_fill(c, 4, 1, 5, 6, 1, 7);
    rand_fill(c, 4, 2, 6, 6, 2, 7);
    rand_fill(c, 4, 3, 7, 6, 3, 7);
    for x in 4..=6 {
        c.place(stairs, x, 1, 4);
        c.place(stairs, x, 2, 5);
        c.place(stairs, x, 3, 6);
    }
    let mut eyes = [false; 12];
    for e in eyes.iter_mut() {
        *e = c.rng.next_float() > 0.9;
    }
    let fr = |f: &str, eye: bool| stp("end_portal_frame", &[("facing", f), ("eye", if eye { "true" } else { "false" })]);
    for (i, x) in (4..=6).enumerate() {
        c.place(fr("north", eyes[i]), x, 3, 8);
        c.place(fr("south", eyes[3 + i]), x, 3, 12);
    }
    for (i, z) in (9..=11).enumerate() {
        c.place(fr("east", eyes[6 + i]), 3, 3, z);
        c.place(fr("west", eyes[9 + i]), 7, 3, z);
    }
    if eyes.iter().all(|&e| e) {
        c.fill(4, 3, 9, 6, 3, 11, st("end_portal"));
    }
    c.spawner(5, 3, 6, "silverfish");
}

fn try_build(env: &dyn Env, cx: i32, cz: i32, attempt: i64) -> Option<(Vec<P>, JavaRandom)> {
    let seed = env.world_seed();
    let mut rng = JavaRandom::new(0);
    rng.set_large_feature_seed(seed + attempt, cx, cz);
    // `Stairs2` : escalier en colimaçon 5x11x5 de y=64 à 74, orientation aléatoire, entrée ouverte.
    let (x, z) = (cx * 16 + 2, cz * 16 + 2);
    let dir = Dir::random(&mut rng);
    let bb = BBox::new(x, 64, z, x + 4, 74, z + 4);
    let mut l = L {
        pieces: vec![P { k: SK::Spiral, bb, dir, depth: 0, door: Door::Opening, f: [false; 4], room: 0 }],
        pending: Vec::new(),
        rng,
        wts: vec![
            Wt { k: SK::Straight, weight: 40, max: 0, placed: 0 },
            Wt { k: SK::Prison, weight: 5, max: 5, placed: 0 },
            Wt { k: SK::Left, weight: 20, max: 0, placed: 0 },
            Wt { k: SK::Right, weight: 20, max: 0, placed: 0 },
            Wt { k: SK::Room, weight: 10, max: 6, placed: 0 },
            Wt { k: SK::StraightStairs, weight: 5, max: 5, placed: 0 },
            Wt { k: SK::Spiral, weight: 5, max: 5, placed: 0 },
            Wt { k: SK::Five, weight: 5, max: 4, placed: 0 },
            Wt { k: SK::ChestCorr, weight: 5, max: 4, placed: 0 },
            Wt { k: SK::Library, weight: 10, max: 2, placed: 0 },
            Wt { k: SK::Portal, weight: 20, max: 1, placed: 0 },
        ],
        forced: None,
        last: None,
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
    // `moveBelowSeaLevel(63, rng, 10)`.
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
