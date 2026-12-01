//! `MineshaftPieces` 1.16.5 : salle, couloirs, croisements, escaliers ; variante badlands (chêne noir).
//! Disposition (`addChildren`) fidèle à vanilla ; contenu des pièces repris de `postProcess`.
//! Écarts : « intérieur » = sous la surface du terrain ; coffres-wagonnets remplacés par des coffres
//! posés au sol (pas d'entités dans les chunks) ; test de liquide sur toute la boîte de la pièce.
use super::loot::ABANDONED_MINESHAFT;
use super::piece::*;
use crate::blocks::{b, is_air, is_fluid, st, stp};
use crate::rng::JavaRandom;
use voxel_core::{registry, BlockEntity};

enum PK {
    Room { entrances: Vec<BBox> },
    Corridor { rails: bool, spider: bool, sections: i32 },
    Crossing { two: bool },
    Stairs,
}

struct P {
    bb: BBox,
    dir: Option<Dir>,
    k: PK,
}

struct Layout {
    pieces: Vec<P>,
    rng: JavaRandom,
    sx: i32,
    sz: i32,
}

fn collides(l: &Layout, bb: &BBox) -> bool {
    l.pieces.iter().any(|p| p.bb.intersects(bb))
}

fn gen_add(l: &mut Layout, x: i32, y: i32, z: i32, dir: Dir, depth: i32) -> Option<usize> {
    if depth > 8 {
        return None;
    }
    if (x - l.sx).abs() > 80 || (z - l.sz).abs() > 80 {
        return None;
    }
    let depth = depth + 1;
    let i = l.rng.next_int_bounded(100);
    let piece = if i >= 80 {
        let mut bb = BBox::new(x, y, z, x, y + 2, z);
        if l.rng.next_int_bounded(4) == 0 {
            bb.y1 += 4;
        }
        match dir {
            Dir::North => {
                bb.x0 = x - 1;
                bb.x1 = x + 3;
                bb.z0 = z - 4;
            }
            Dir::South => {
                bb.x0 = x - 1;
                bb.x1 = x + 3;
                bb.z1 = z + 4;
            }
            Dir::West => {
                bb.x0 = x - 4;
                bb.z0 = z - 1;
                bb.z1 = z + 3;
            }
            Dir::East => {
                bb.x1 = x + 4;
                bb.z0 = z - 1;
                bb.z1 = z + 3;
            }
        }
        if collides(l, &bb) {
            None
        } else {
            Some(P { bb, dir: Some(dir), k: PK::Crossing { two: bb.yspan() > 3 } })
        }
    } else if i >= 70 {
        let mut bb = BBox::new(x, y - 5, z, x, y + 2, z);
        match dir {
            Dir::North => {
                bb.x1 = x + 2;
                bb.z0 = z - 8;
            }
            Dir::South => {
                bb.x1 = x + 2;
                bb.z1 = z + 8;
            }
            Dir::West => {
                bb.x0 = x - 8;
                bb.z1 = z + 2;
            }
            Dir::East => {
                bb.x1 = x + 8;
                bb.z1 = z + 2;
            }
        }
        if collides(l, &bb) {
            None
        } else {
            Some(P { bb, dir: Some(dir), k: PK::Stairs })
        }
    } else {
        let mut bb = BBox::new(x, y, z, x, y + 2, z);
        let mut n = l.rng.next_int_bounded(3) + 2;
        while n > 0 {
            let j = n * 5;
            match dir {
                Dir::North => {
                    bb.x1 = x + 2;
                    bb.z0 = z - (j - 1);
                }
                Dir::South => {
                    bb.x1 = x + 2;
                    bb.z1 = z + (j - 1);
                }
                Dir::West => {
                    bb.x0 = x - (j - 1);
                    bb.z1 = z + 2;
                }
                Dir::East => {
                    bb.x1 = x + (j - 1);
                    bb.z1 = z + 2;
                }
            }
            if !collides(l, &bb) {
                break;
            }
            n -= 1;
        }
        if n > 0 {
            let rails = l.rng.next_int_bounded(3) == 0;
            let spider = !rails && l.rng.next_int_bounded(23) == 0;
            let len = if matches!(dir, Dir::North | Dir::South) { bb.zspan() } else { bb.xspan() };
            Some(P { bb, dir: Some(dir), k: PK::Corridor { rails, spider, sections: len / 5 } })
        } else {
            None
        }
    };
    let p = piece?;
    l.pieces.push(p);
    let idx = l.pieces.len() - 1;
    add_children(l, idx, depth);
    Some(idx)
}

fn add_children(l: &mut Layout, idx: usize, depth: i32) {
    let bb = l.pieces[idx].bb;
    let dir = l.pieces[idx].dir;
    match &l.pieces[idx].k {
        PK::Room { .. } => {
            let mut i = bb.yspan() - 3 - 1;
            if i <= 0 {
                i = 1;
            }
            let mut ent: Vec<BBox> = Vec::new();
            let mut j = 0;
            while j < bb.xspan() {
                j += l.rng.next_int_bounded(bb.xspan());
                if j + 3 > bb.xspan() {
                    break;
                }
                let y = bb.y0 + l.rng.next_int_bounded(i) + 1;
                if let Some(c) = gen_add(l, bb.x0 + j, y, bb.z0 - 1, Dir::North, depth) {
                    let cb = l.pieces[c].bb;
                    ent.push(BBox::new(cb.x0, cb.y0, bb.z0, cb.x1, cb.y1, bb.z0 + 1));
                }
                j += 4;
            }
            j = 0;
            while j < bb.xspan() {
                j += l.rng.next_int_bounded(bb.xspan());
                if j + 3 > bb.xspan() {
                    break;
                }
                let y = bb.y0 + l.rng.next_int_bounded(i) + 1;
                if let Some(c) = gen_add(l, bb.x0 + j, y, bb.z1 + 1, Dir::South, depth) {
                    let cb = l.pieces[c].bb;
                    ent.push(BBox::new(cb.x0, cb.y0, bb.z1 - 1, cb.x1, cb.y1, bb.z1));
                }
                j += 4;
            }
            j = 0;
            while j < bb.zspan() {
                j += l.rng.next_int_bounded(bb.zspan());
                if j + 3 > bb.zspan() {
                    break;
                }
                let y = bb.y0 + l.rng.next_int_bounded(i) + 1;
                if let Some(c) = gen_add(l, bb.x0 - 1, y, bb.z0 + j, Dir::West, depth) {
                    let cb = l.pieces[c].bb;
                    ent.push(BBox::new(bb.x0, cb.y0, cb.z0, bb.x0 + 1, cb.y1, cb.z1));
                }
                j += 4;
            }
            j = 0;
            while j < bb.zspan() {
                j += l.rng.next_int_bounded(bb.zspan());
                if j + 3 > bb.zspan() {
                    break;
                }
                let y = bb.y0 + l.rng.next_int_bounded(i) + 1;
                if let Some(c) = gen_add(l, bb.x1 + 1, y, bb.z0 + j, Dir::East, depth) {
                    let cb = l.pieces[c].bb;
                    ent.push(BBox::new(bb.x1 - 1, cb.y0, cb.z0, bb.x1, cb.y1, cb.z1));
                }
                j += 4;
            }
            if let PK::Room { entrances } = &mut l.pieces[idx].k {
                *entrances = ent;
            }
        }
        PK::Corridor { .. } => {
            let d = dir.unwrap_or(Dir::North);
            let i = l.rng.next_int_bounded(4);
            let yy = |l: &mut Layout| bb.y0 - 1 + l.rng.next_int_bounded(3);
            match d {
                Dir::North => {
                    if i <= 1 {
                        let y = yy(l);
                        gen_add(l, bb.x0, y, bb.z0 - 1, d, depth);
                    } else if i == 2 {
                        let y = yy(l);
                        gen_add(l, bb.x0 - 1, y, bb.z0, Dir::West, depth);
                    } else {
                        let y = yy(l);
                        gen_add(l, bb.x1 + 1, y, bb.z0, Dir::East, depth);
                    }
                }
                Dir::South => {
                    if i <= 1 {
                        let y = yy(l);
                        gen_add(l, bb.x0, y, bb.z1 + 1, d, depth);
                    } else if i == 2 {
                        let y = yy(l);
                        gen_add(l, bb.x0 - 1, y, bb.z1 - 3, Dir::West, depth);
                    } else {
                        let y = yy(l);
                        gen_add(l, bb.x1 + 1, y, bb.z1 - 3, Dir::East, depth);
                    }
                }
                Dir::West => {
                    if i <= 1 {
                        let y = yy(l);
                        gen_add(l, bb.x0 - 1, y, bb.z0, d, depth);
                    } else if i == 2 {
                        let y = yy(l);
                        gen_add(l, bb.x0, y, bb.z0 - 1, Dir::North, depth);
                    } else {
                        let y = yy(l);
                        gen_add(l, bb.x0, y, bb.z1 + 1, Dir::South, depth);
                    }
                }
                Dir::East => {
                    if i <= 1 {
                        let y = yy(l);
                        gen_add(l, bb.x1 + 1, y, bb.z0, d, depth);
                    } else if i == 2 {
                        let y = yy(l);
                        gen_add(l, bb.x1 - 3, y, bb.z0 - 1, Dir::North, depth);
                    } else {
                        let y = yy(l);
                        gen_add(l, bb.x1 - 3, y, bb.z1 + 1, Dir::South, depth);
                    }
                }
            }
            if depth < 8 {
                if matches!(d, Dir::North | Dir::South) {
                    let mut k = bb.z0 + 3;
                    while k + 3 <= bb.z1 {
                        let m = l.rng.next_int_bounded(5);
                        if m == 0 {
                            gen_add(l, bb.x0 - 1, bb.y0, k, Dir::West, depth + 1);
                        } else if m == 1 {
                            gen_add(l, bb.x1 + 1, bb.y0, k, Dir::East, depth + 1);
                        }
                        k += 5;
                    }
                } else {
                    let mut k = bb.x0 + 3;
                    while k + 3 <= bb.x1 {
                        let m = l.rng.next_int_bounded(5);
                        if m == 0 {
                            gen_add(l, k, bb.y0, bb.z0 - 1, Dir::North, depth + 1);
                        } else if m == 1 {
                            gen_add(l, k, bb.y0, bb.z1 + 1, Dir::South, depth + 1);
                        }
                        k += 5;
                    }
                }
            }
        }
        PK::Crossing { two } => {
            let two = *two;
            let d = dir.unwrap_or(Dir::North);
            match d {
                Dir::North => {
                    gen_add(l, bb.x0 + 1, bb.y0, bb.z0 - 1, Dir::North, depth);
                    gen_add(l, bb.x0 - 1, bb.y0, bb.z0 + 1, Dir::West, depth);
                    gen_add(l, bb.x1 + 1, bb.y0, bb.z0 + 1, Dir::East, depth);
                }
                Dir::South => {
                    gen_add(l, bb.x0 + 1, bb.y0, bb.z1 + 1, Dir::South, depth);
                    gen_add(l, bb.x0 - 1, bb.y0, bb.z0 + 1, Dir::West, depth);
                    gen_add(l, bb.x1 + 1, bb.y0, bb.z0 + 1, Dir::East, depth);
                }
                Dir::West => {
                    gen_add(l, bb.x0 + 1, bb.y0, bb.z0 - 1, Dir::North, depth);
                    gen_add(l, bb.x0 + 1, bb.y0, bb.z1 + 1, Dir::South, depth);
                    gen_add(l, bb.x0 - 1, bb.y0, bb.z0 + 1, Dir::West, depth);
                }
                Dir::East => {
                    gen_add(l, bb.x0 + 1, bb.y0, bb.z0 - 1, Dir::North, depth);
                    gen_add(l, bb.x0 + 1, bb.y0, bb.z1 + 1, Dir::South, depth);
                    gen_add(l, bb.x1 + 1, bb.y0, bb.z0 + 1, Dir::East, depth);
                }
            }
            if two {
                if l.rng.next_bool() {
                    gen_add(l, bb.x0 + 1, bb.y0 + 3 + 1, bb.z0 - 1, Dir::North, depth);
                }
                if l.rng.next_bool() {
                    gen_add(l, bb.x0 - 1, bb.y0 + 3 + 1, bb.z0 + 1, Dir::West, depth);
                }
                if l.rng.next_bool() {
                    gen_add(l, bb.x1 + 1, bb.y0 + 3 + 1, bb.z0 + 1, Dir::East, depth);
                }
                if l.rng.next_bool() {
                    gen_add(l, bb.x0 + 1, bb.y0 + 3 + 1, bb.z1 + 1, Dir::South, depth);
                }
            }
        }
        PK::Stairs => match dir.unwrap_or(Dir::North) {
            Dir::North => {
                gen_add(l, bb.x0, bb.y0, bb.z0 - 1, Dir::North, depth);
            }
            Dir::South => {
                gen_add(l, bb.x0, bb.y0, bb.z1 + 1, Dir::South, depth);
            }
            Dir::West => {
                gen_add(l, bb.x0 - 1, bb.y0, bb.z0, Dir::West, depth);
            }
            Dir::East => {
                gen_add(l, bb.x1 + 1, bb.y0, bb.z0, Dir::East, depth);
            }
        },
    }
}

fn edges_liquid(env: &dyn Env, bb: &BBox) -> bool {
    let (x0, y0, z0, x1, y1, z1) = (bb.x0 - 1, bb.y0 - 1, bb.z0 - 1, bb.x1 + 1, bb.y1 + 1, bb.z1 + 1);
    for x in x0..=x1 {
        for z in z0..=z1 {
            if is_fluid(env.terrain_block(x, y0, z)) || is_fluid(env.terrain_block(x, y1, z)) {
                return true;
            }
        }
    }
    for x in x0..=x1 {
        for y in y0..=y1 {
            if is_fluid(env.terrain_block(x, y, z0)) || is_fluid(env.terrain_block(x, y, z1)) {
                return true;
            }
        }
    }
    for z in z0..=z1 {
        for y in y0..=y1 {
            if is_fluid(env.terrain_block(x0, y, z)) || is_fluid(env.terrain_block(x1, y, z)) {
                return true;
            }
        }
    }
    false
}

struct Mat {
    planks: u16,
    fence: u16,
    cave_air: u16,
    cobweb: u16,
}

fn interior(c: &Ctx, x: i32, y: i32, z: i32) -> bool {
    let p = c.pos(x, y, z);
    c.env.terrain_top(p.x, p.z) > p.y
}

fn sturdy_neighbours(c: &Ctx, x: i32, y: i32, z: i32, count: i32) -> bool {
    let p = c.pos(x, y, z);
    let mut n = 0;
    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
        let (qx, qy, qz) = (p.x + dx, p.y + dy, p.z + dz);
        let s = c.bp.get(qx, qy, qz).unwrap_or_else(|| c.env.terrain_block(qx, qy, qz));
        if registry().is_full_cube(s) {
            n += 1;
            if n >= count {
                return true;
            }
        }
    }
    false
}

fn cobweb(c: &mut Ctx, m: &Mat, chance: f32, x: i32, y: i32, z: i32) {
    if interior(c, x, y, z) && c.rng.next_float() < chance && sturdy_neighbours(c, x, y, z, 2) {
        c.place(m.cobweb, x, y, z);
    }
}

fn support(c: &mut Ctx, m: &Mat, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32) {
    for x in x0..=x1 {
        if is_air(c.get(x, y1 + 1, z0)) {
            return;
        }
    }
    c.fill(x0, y0, z0, x0, y1 - 1, z0, m.fence);
    c.fill(x1, y0, z0, x1, y1 - 1, z0, m.fence);
    if c.rng.next_int_bounded(4) == 0 {
        c.fill(x0, y1, z0, x0, y1, z0, m.planks);
        c.fill(x1, y1, z0, x1, y1, z0, m.planks);
    } else {
        c.fill(x0, y1, z0, x1, y1, z0, m.planks);
        let t = stp("wall_torch", &[("facing", "south")]);
        c.chance_place(0.05, t, x0 + 1, y1, z0 - 1);
        let t = stp("wall_torch", &[("facing", "north")]);
        c.chance_place(0.05, t, x0 + 1, y1, z0 + 1);
    }
}

fn mine_chest(c: &mut Ctx, x: i32, z: i32) {
    let p = c.pos(x, 0, z);
    let cur = c.get(x, 0, z);
    let below = c.get(x, -1, z);
    if is_air(cur) && !is_air(below) {
        let f = Dir::random(c.rng);
        let s = stp("chest", &[("facing", f.name()), ("type", "single"), ("waterlogged", "false")]);
        c.bp.set(p.x, p.y, p.z, s);
        let seed = c.rng.next_long();
        let items = super::loot::fill_container(&ABANDONED_MINESHAFT, seed, 27);
        c.bp.block_entities.insert(
            p,
            BlockEntity::Container { kind: voxel_core::block_entity::ContainerKind::Chest, items, custom_name: None },
        );
    }
}

fn upper_half_sphere(c: &mut Ctx, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, s: u16) {
    let (xs, ys, zs) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32, (z1 - z0 + 1) as f32);
    let (cx, cz) = (x0 as f32 + xs / 2.0, z0 as f32 + zs / 2.0);
    for y in y0..=y1 {
        let f1 = (y - y0) as f32 / ys;
        for x in x0..=x1 {
            let f2 = (x as f32 - cx) / (xs * 0.5);
            for z in z0..=z1 {
                let f3 = (z as f32 - cz) / (zs * 0.5);
                if f2 * f2 + f1 * f1 + f3 * f3 <= 1.05 {
                    c.place(s, x, y, z);
                }
            }
        }
    }
}

fn post(env: &dyn Env, bp: &mut Blueprint, rng: &mut JavaRandom, p: &P, m: &Mat) {
    if edges_liquid(env, &p.bb) {
        return;
    }
    let bb = p.bb;
    let mut c = Ctx { bp, env, bb, dir: p.dir, rng };
    let ca = m.cave_air;
    match &p.k {
        PK::Room { entrances } => {
            c.fill(bb.x0, bb.y0, bb.z0, bb.x1, bb.y0, bb.z1, st("dirt"));
            c.fill(bb.x0, bb.y0 + 1, bb.z0, bb.x1, (bb.y0 + 3).min(bb.y1), bb.z1, ca);
            for e in entrances {
                c.fill(e.x0, e.y1 - 2, e.z0, e.x1, e.y1, e.z1, ca);
            }
            upper_half_sphere(&mut c, bb.x0, bb.y0 + 4, bb.z0, bb.x1, bb.y1, bb.z1, ca);
        }
        PK::Corridor { rails, spider, sections } => {
            let len = sections * 5 - 1;
            c.fill(0, 0, 0, 2, 1, len, ca);
            c.maybe_box(0, 2, 0, 2, 2, len, 0.8, ca, ca, false);
            if *spider {
                c.maybe_box(0, 0, 0, 2, 1, len, 0.6, m.cobweb, ca, false);
            }
            let mut placed_spider = false;
            for i in 0..*sections {
                let j = 2 + i * 5;
                support(&mut c, m, 0, 0, j, 2, 2);
                cobweb(&mut c, m, 0.1, 0, 2, j - 1);
                cobweb(&mut c, m, 0.1, 2, 2, j - 1);
                cobweb(&mut c, m, 0.1, 0, 2, j + 1);
                cobweb(&mut c, m, 0.1, 2, 2, j + 1);
                cobweb(&mut c, m, 0.05, 0, 2, j - 2);
                cobweb(&mut c, m, 0.05, 2, 2, j - 2);
                cobweb(&mut c, m, 0.05, 0, 2, j + 2);
                cobweb(&mut c, m, 0.05, 2, 2, j + 2);
                if c.rng.next_int_bounded(100) == 0 {
                    mine_chest(&mut c, 2, j - 1);
                }
                if c.rng.next_int_bounded(100) == 0 {
                    mine_chest(&mut c, 0, j + 1);
                }
                if *spider && !placed_spider {
                    let l = j - 1 + c.rng.next_int_bounded(3);
                    if interior(&c, 1, 1, l) {
                        placed_spider = true;
                        c.spawner(1, 1, l, "cave_spider");
                    }
                }
            }
            for x in 0..=2 {
                for z in 0..=len {
                    if is_air(c.get(x, -1, z)) && interior(&c, x, -1, z) {
                        c.place(m.planks, x, -1, z);
                    }
                }
            }
            if *rails {
                let rail = stp("rail", &[("shape", "north_south"), ("waterlogged", "false")]);
                for z in 0..=len {
                    let below = c.get(1, -1, z);
                    if !is_air(below) && registry().is_full_cube(below) {
                        let f = if interior(&c, 1, 0, z) { 0.7 } else { 0.9 };
                        c.chance_place(f, rail, 1, 0, z);
                    }
                }
            }
        }
        PK::Crossing { two } => {
            let pl = m.planks;
            if *two {
                c.fill(bb.x0 + 1, bb.y0, bb.z0, bb.x1 - 1, bb.y0 + 2, bb.z1, ca);
                c.fill(bb.x0, bb.y0, bb.z0 + 1, bb.x1, bb.y0 + 2, bb.z1 - 1, ca);
                c.fill(bb.x0 + 1, bb.y1 - 2, bb.z0, bb.x1 - 1, bb.y1, bb.z1, ca);
                c.fill(bb.x0, bb.y1 - 2, bb.z0 + 1, bb.x1, bb.y1, bb.z1 - 1, ca);
                c.fill(bb.x0 + 1, bb.y0 + 3, bb.z0 + 1, bb.x1 - 1, bb.y0 + 3, bb.z1 - 1, pl);
            } else {
                c.fill(bb.x0 + 1, bb.y0, bb.z0, bb.x1 - 1, bb.y1, bb.z1, ca);
                c.fill(bb.x0, bb.y0, bb.z0 + 1, bb.x1, bb.y1, bb.z1 - 1, ca);
            }
            for (px, pz) in [(bb.x0 + 1, bb.z0 + 1), (bb.x0 + 1, bb.z1 - 1), (bb.x1 - 1, bb.z0 + 1), (bb.x1 - 1, bb.z1 - 1)] {
                if !is_air(c.get(px, bb.y1 + 1, pz)) {
                    c.fill(px, bb.y0, pz, px, bb.y1, pz, pl);
                }
            }
            for x in bb.x0..=bb.x1 {
                for z in bb.z0..=bb.z1 {
                    if is_air(c.get(x, bb.y0 - 1, z)) && interior(&c, x, bb.y0 - 1, z) {
                        c.place(pl, x, bb.y0 - 1, z);
                    }
                }
            }
        }
        PK::Stairs => {
            c.fill(0, 5, 0, 2, 7, 1, ca);
            c.fill(0, 0, 7, 2, 2, 8, ca);
            for i in 0..5 {
                c.fill(0, 5 - i - if i < 4 { 1 } else { 0 }, 2 + i, 2, 7 - i, 2 + i, ca);
            }
        }
    }
}

/// Plan complet du puits de mine démarrant au chunk (cx, cz).
pub fn build(env: &dyn Env, cx: i32, cz: i32, mesa: bool) -> Blueprint {
    let seed = env.world_seed();
    let mut rng = JavaRandom::new(0);
    rng.set_large_feature_seed(seed, cx, cz);
    let (x, z) = (cx * 16 + 2, cz * 16 + 2);
    let x1 = x + 7 + rng.next_int_bounded(6);
    let y1 = 54 + rng.next_int_bounded(6);
    let z1 = z + 7 + rng.next_int_bounded(6);
    let room = P { bb: BBox::new(x, 50, z, x1, y1, z1), dir: None, k: PK::Room { entrances: Vec::new() } };
    let mut l = Layout { pieces: vec![room], rng, sx: x, sz: z };
    add_children(&mut l, 0, 0);
    // calculateBoundingBox + décalage vertical.
    let mut all = l.pieces[0].bb;
    for p in &l.pieces {
        all.encapsulate(&p.bb);
    }
    let dy = if mesa {
        63 - all.y1 + all.yspan() / 2 + 5
    } else {
        let i = 63 - 10;
        let mut j = all.yspan() + 1;
        if j < i {
            j += l.rng.next_int_bounded(i - j);
        }
        j - all.y1
    };
    for p in l.pieces.iter_mut() {
        p.bb = p.bb.moved(0, dy, 0);
        if let PK::Room { entrances } = &mut p.k {
            for e in entrances.iter_mut() {
                *e = e.moved(0, dy, 0);
            }
        }
    }
    let (pl, fe) = if mesa { ("dark_oak_planks", "dark_oak_fence") } else { ("oak_planks", "oak_fence") };
    let m = Mat {
        planks: st(pl),
        fence: stp(fe, &[("north", "false"), ("east", "false"), ("south", "false"), ("west", "false"), ("waterlogged", "false")]),
        cave_air: b().cave_air,
        cobweb: st("cobweb"),
    };
    let mut bp = Blueprint::default();
    let mut prng = JavaRandom::new(seed ^ (cx as i64).wrapping_mul(341873128712) ^ (cz as i64).wrapping_mul(132897987541) ^ 0x4d49_4e45);
    for p in &l.pieces {
        post(env, &mut bp, &mut prng, p, &m);
    }
    bp
}
