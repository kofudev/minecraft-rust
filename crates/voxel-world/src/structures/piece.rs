//! Primitives communes aux pièces de structures : boîtes englobantes, orientation, écriture
//! dans un `Blueprint` (blocs d'une structure complète, indexés par chunk).
//!
//! Orientation : reproduit `StructurePiece` 1.16.5 (`setOrientation` -> rotation/miroir ;
//! `getWorldX/Z` ; `placeBlock` applique miroir puis rotation à l'état).
use crate::rng::JavaRandom;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use voxel_core::{registry, BlockEntity, BlockPos, BlockStateId};

/// Direction horizontale, dans l'ordre `Direction.Plane.HORIZONTAL` (N, E, S, W).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    North,
    East,
    South,
    West,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];
    pub fn from_index(i: i32) -> Dir {
        Dir::ALL[i.rem_euclid(4) as usize]
    }
    pub fn random(r: &mut JavaRandom) -> Dir {
        Dir::from_index(r.next_int_bounded(4))
    }
    pub fn dx(self) -> i32 {
        match self {
            Dir::East => 1,
            Dir::West => -1,
            _ => 0,
        }
    }
    pub fn dz(self) -> i32 {
        match self {
            Dir::South => 1,
            Dir::North => -1,
            _ => 0,
        }
    }
    pub fn opposite(self) -> Dir {
        Dir::from_index(self as i32 + 2)
    }
    pub fn cw(self) -> Dir {
        Dir::from_index(self as i32 + 1)
    }
    pub fn ccw(self) -> Dir {
        Dir::from_index(self as i32 + 3)
    }
    pub fn name(self) -> &'static str {
        ["north", "east", "south", "west"][self as usize]
    }
}

/// Boîte englobante inclusive (`BoundingBox`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BBox {
    pub x0: i32,
    pub y0: i32,
    pub z0: i32,
    pub x1: i32,
    pub y1: i32,
    pub z1: i32,
}

impl BBox {
    pub fn new(x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) -> Self {
        Self { x0, y0, z0, x1, y1, z1 }
    }
    /// `BoundingBox.orientBox`.
    #[allow(clippy::too_many_arguments)]
    pub fn orient(x: i32, y: i32, z: i32, ox: i32, oy: i32, oz: i32, w: i32, h: i32, d: i32, dir: Dir) -> Self {
        match dir {
            Dir::North => Self::new(x + ox, y + oy, z + oz - d + 1, x + w - 1 + ox, y + h - 1 + oy, z + oz),
            Dir::South => Self::new(x + ox, y + oy, z + oz, x + w - 1 + ox, y + h - 1 + oy, z + d - 1 + oz),
            Dir::West => Self::new(x + oz - d + 1, y + oy, z + ox, x + oz, y + h - 1 + oy, z + w - 1 + ox),
            Dir::East => Self::new(x + oz, y + oy, z + ox, x + d - 1 + oz, y + h - 1 + oy, z + w - 1 + ox),
        }
    }
    pub fn intersects(&self, o: &BBox) -> bool {
        self.x1 >= o.x0 && self.x0 <= o.x1 && self.z1 >= o.z0 && self.z0 <= o.z1 && self.y1 >= o.y0 && self.y0 <= o.y1
    }
    pub fn intersects_xz(&self, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
        self.x1 >= x0 && self.x0 <= x1 && self.z1 >= z0 && self.z0 <= z1
    }
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1 && z >= self.z0 && z <= self.z1
    }
    pub fn encapsulate(&mut self, o: &BBox) {
        self.x0 = self.x0.min(o.x0);
        self.y0 = self.y0.min(o.y0);
        self.z0 = self.z0.min(o.z0);
        self.x1 = self.x1.max(o.x1);
        self.y1 = self.y1.max(o.y1);
        self.z1 = self.z1.max(o.z1);
    }
    pub fn moved(&self, dx: i32, dy: i32, dz: i32) -> BBox {
        BBox::new(self.x0 + dx, self.y0 + dy, self.z0 + dz, self.x1 + dx, self.y1 + dy, self.z1 + dz)
    }
    pub fn xspan(&self) -> i32 {
        self.x1 - self.x0 + 1
    }
    pub fn yspan(&self) -> i32 {
        self.y1 - self.y0 + 1
    }
    pub fn zspan(&self) -> i32 {
        self.z1 - self.z0 + 1
    }
    pub fn center(&self) -> (i32, i32, i32) {
        (self.x0 + self.xspan() / 2, self.y0 + self.yspan() / 2, self.z0 + self.zspan() / 2)
    }
}

/// Blocs et entités de bloc d'une structure complète (coordonnées monde).
#[derive(Default)]
pub struct Blueprint {
    /// Par chunk (cx, cz) : index local `y<<8 | z<<4 | x` -> état.
    pub chunks: FxHashMap<(i32, i32), FxHashMap<u32, BlockStateId>>,
    pub block_entities: BTreeMap<BlockPos, BlockEntity>,
    xform_cache: FxHashMap<(BlockStateId, u8), BlockStateId>,
}

impl Blueprint {
    pub fn set(&mut self, x: i32, y: i32, z: i32, s: BlockStateId) {
        if !(0..256).contains(&y) {
            return;
        }
        let m = self.chunks.entry((x >> 4, z >> 4)).or_default();
        m.insert(((y as u32) << 8) | (((z & 15) as u32) << 4) | (x & 15) as u32, s);
    }
    pub fn get(&self, x: i32, y: i32, z: i32) -> Option<BlockStateId> {
        self.chunks.get(&(x >> 4, z >> 4))?.get(&(((y as u32) << 8) | (((z & 15) as u32) << 4) | (x & 15) as u32)).copied()
    }
    pub fn block_count(&self) -> usize {
        self.chunks.values().map(|m| m.len()).sum()
    }
}

#[inline]
fn flip_dir(s: &str) -> &str {
    match s {
        "north" => "south",
        "south" => "north",
        o => o,
    }
}
#[inline]
fn rot_dir(s: &str) -> &str {
    match s {
        "north" => "east",
        "east" => "south",
        "south" => "west",
        "west" => "north",
        o => o,
    }
}
fn swap_lr(s: &str) -> String {
    if s.ends_with("_left") {
        format!("{}_right", &s[..s.len() - 5])
    } else if s.ends_with("_right") {
        format!("{}_left", &s[..s.len() - 6])
    } else {
        s.to_string()
    }
}
fn mirror_rail(s: &str) -> String {
    match s {
        "ascending_north" => "ascending_south".into(),
        "ascending_south" => "ascending_north".into(),
        "south_east" => "north_east".into(),
        "north_east" => "south_east".into(),
        "south_west" => "north_west".into(),
        "north_west" => "south_west".into(),
        o => o.into(),
    }
}
fn rot_rail(s: &str) -> String {
    match s {
        "north_south" => "east_west".into(),
        "east_west" => "north_south".into(),
        "ascending_north" => "ascending_east".into(),
        "ascending_east" => "ascending_south".into(),
        "ascending_south" => "ascending_west".into(),
        "ascending_west" => "ascending_north".into(),
        "north_east" => "south_east".into(),
        "south_east" => "south_west".into(),
        "south_west" => "north_west".into(),
        "north_west" => "north_east".into(),
        o => o.into(),
    }
}

/// Applique miroir gauche/droite (inversion de z) puis rotation de `rot` quarts de tour horaires.
pub fn transform_state(s: BlockStateId, mirror: bool, rot: u8) -> BlockStateId {
    if !mirror && rot == 0 {
        return s;
    }
    let reg = registry();
    let props = reg.props_of(s);
    if props.is_empty() {
        return s;
    }
    let is_rail = reg.block_of(s).name.ends_with("rail");
    let mut out: Vec<(String, String)> = props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let lookup = |out: &Vec<(String, String)>, k: &str| out.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
    let apply = |out: &mut Vec<(String, String)>, f: &dyn Fn(&Vec<(String, String)>, &str, &str) -> Option<(String, String)>| {
        let old = out.clone();
        for (k, v) in old.iter() {
            if let Some((nk, nv)) = f(&old, k, v) {
                if let Some(e) = out.iter_mut().find(|(a, _)| *a == nk) {
                    e.1 = nv;
                }
            }
        }
    };
    let has_conn = lookup(&out, "north").is_some() && lookup(&out, "south").is_some();
    if mirror {
        apply(&mut out, &|_, k, v| match k {
            "facing" => Some((k.into(), flip_dir(v).into())),
            "shape" => Some((k.into(), if is_rail { mirror_rail(v) } else { swap_lr(v) })),
            "type" | "hinge" => Some((k.into(), swap_lr(v))),
            "rotation" => v.parse::<i32>().ok().map(|r| (k.into(), ((8 - r + 16) % 16).to_string())),
            "north" | "south" if has_conn => Some((flip_dir(k).into(), v.into())),
            _ => None,
        });
    }
    for _ in 0..rot {
        apply(&mut out, &|_, k, v| match k {
            "facing" => Some((k.into(), rot_dir(v).into())),
            "axis" => Some((
                k.into(),
                match v {
                    "x" => "z",
                    "z" => "x",
                    o => o,
                }
                .into(),
            )),
            "shape" => Some((k.into(), if is_rail { rot_rail(v) } else { v.into() })),
            "rotation" => v.parse::<i32>().ok().map(|r| (k.into(), ((r + 4) % 16).to_string())),
            "north" | "east" | "south" | "west" if has_conn => Some((rot_dir(k).into(), v.into())),
            _ => None,
        });
    }
    let mut st = s;
    for (k, v) in out {
        if let Some(n) = reg.with_prop(st, &k, &v) {
            st = n;
        }
    }
    st
}

/// Environnement de génération lu par les structures (terrain pur, biomes).
pub trait Env {
    fn world_seed(&self) -> i64;
    fn env_dim(&self) -> voxel_core::Dimension;
    /// Biome bruit (coordonnées quart).
    fn noise_biome(&self, qx: i32, qz: i32) -> i32;
    /// y du plus haut bloc non-air du terrain pur + 1 (0 si colonne vide).
    fn terrain_top(&self, x: i32, z: i32) -> i32;
    /// Bloc du terrain pur (avant décorations) ; air hors des limites.
    fn terrain_block(&self, x: i32, y: i32, z: i32) -> BlockStateId;
    /// Région de biomes bruit (row-major z puis x), coordonnées quart.
    fn biome_region(&self, q0x: i32, q0z: i32, w: usize, h: usize) -> Vec<i32>;
}

/// Contexte d'écriture d'une pièce (équivalent des méthodes protégées de `StructurePiece`).
pub struct Ctx<'a> {
    pub bp: &'a mut Blueprint,
    pub env: &'a dyn Env,
    pub bb: BBox,
    pub dir: Option<Dir>,
    pub rng: &'a mut JavaRandom,
}

impl<'a> Ctx<'a> {
    fn mirror(&self) -> bool {
        matches!(self.dir, Some(Dir::South) | Some(Dir::West))
    }
    fn rot(&self) -> u8 {
        match self.dir {
            Some(Dir::West) | Some(Dir::East) => 1,
            _ => 0,
        }
    }
    pub fn wx(&self, x: i32, z: i32) -> i32 {
        match self.dir {
            Some(Dir::North) | Some(Dir::South) => self.bb.x0 + x,
            Some(Dir::West) => self.bb.x1 - z,
            Some(Dir::East) => self.bb.x0 + z,
            None => x,
        }
    }
    pub fn wy(&self, y: i32) -> i32 {
        if self.dir.is_none() {
            y
        } else {
            self.bb.y0 + y
        }
    }
    pub fn wz(&self, x: i32, z: i32) -> i32 {
        match self.dir {
            Some(Dir::North) => self.bb.z1 - z,
            Some(Dir::South) => self.bb.z0 + z,
            Some(Dir::West) | Some(Dir::East) => self.bb.z0 + x,
            None => z,
        }
    }
    pub fn pos(&self, x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::new(self.wx(x, z), self.wy(y), self.wz(x, z))
    }
    fn xf(&mut self, s: BlockStateId) -> BlockStateId {
        let (m, r) = (self.mirror(), self.rot());
        if !m && r == 0 {
            return s;
        }
        let key = (s, (m as u8) | (r << 1));
        if let Some(&v) = self.bp.xform_cache.get(&key) {
            return v;
        }
        let v = transform_state(s, m, r);
        self.bp.xform_cache.insert(key, v);
        v
    }
    /// `placeBlock` (coordonnées locales de la pièce).
    pub fn place(&mut self, s: BlockStateId, x: i32, y: i32, z: i32) {
        let s = self.xf(s);
        let p = self.pos(x, y, z);
        self.bp.set(p.x, p.y, p.z, s);
    }
    /// `getBlock` : blueprint puis terrain pur.
    pub fn get(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        let p = self.pos(x, y, z);
        self.bp.get(p.x, p.y, p.z).unwrap_or_else(|| self.env.terrain_block(p.x, p.y, p.z))
    }
    /// `generateBox` (bords/remplissage ; `skip_air` : ne remplace que les blocs non air existants).
    #[allow(clippy::too_many_arguments)]
    pub fn boxed(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, edge: BlockStateId, fill: BlockStateId, skip_air: bool) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if skip_air && crate::blocks::is_air(self.get(x, y, z)) {
                        continue;
                    }
                    let e = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    self.place(if e { edge } else { fill }, x, y, z);
                }
            }
        }
    }
    /// Boîte pleine d'un seul état.
    pub fn fill(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, s: BlockStateId) {
        self.boxed(x0, y0, z0, x1, y1, z1, s, s, false);
    }
    /// `generateBox` avec sélecteur aléatoire (`BlockSelector`).
    #[allow(clippy::too_many_arguments)]
    pub fn boxed_sel(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        skip_air: bool,
        sel: &mut dyn FnMut(&mut JavaRandom, i32, i32, i32, bool) -> BlockStateId,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if skip_air && crate::blocks::is_air(self.get(x, y, z)) {
                        continue;
                    }
                    let e = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    let s = sel(self.rng, x, y, z, e);
                    self.place(s, x, y, z);
                }
            }
        }
    }
    /// `generateMaybeBox` : chaque bloc intérieur remplacé avec probabilité `chance`.
    #[allow(clippy::too_many_arguments)]
    pub fn maybe_box(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        chance: f32,
        edge: BlockStateId,
        fill: BlockStateId,
        skip_air: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if self.rng.next_float() > chance {
                        continue;
                    }
                    if skip_air && crate::blocks::is_air(self.get(x, y, z)) {
                        continue;
                    }
                    let e = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    self.place(if e { edge } else { fill }, x, y, z);
                }
            }
        }
    }
    /// `placeBlock` avec probabilité.
    pub fn chance_place(&mut self, chance: f32, s: BlockStateId, x: i32, y: i32, z: i32) {
        if self.rng.next_float() < chance {
            self.place(s, x, y, z);
        }
    }
    /// `fillColumnDown` : remplit vers le bas jusqu'au premier bloc solide du terrain.
    pub fn column_down(&mut self, s: BlockStateId, x: i32, y: i32, z: i32) {
        let mut yy = y;
        while yy > 1 {
            let cur = self.get(x, yy, z);
            if !(crate::blocks::is_air(cur) || crate::blocks::is_fluid(cur) || crate::blocks::name(cur) == "cave_air") {
                break;
            }
            self.place(s, x, yy, z);
            yy -= 1;
        }
    }
    /// Entité de bloc à la position locale.
    pub fn block_entity(&mut self, x: i32, y: i32, z: i32, be: BlockEntity) {
        let p = self.pos(x, y, z);
        self.bp.block_entities.insert(p, be);
    }
    /// `createChest` : coffre orienté + contenu tiré de la table avec une graine propre.
    pub fn chest(&mut self, x: i32, y: i32, z: i32, facing: Dir, table: &super::loot::Table) -> bool {
        let p = self.pos(x, y, z);
        let cur = self.bp.get(p.x, p.y, p.z);
        if cur.map(|c| crate::blocks::name(c) == "chest").unwrap_or(false) {
            return false;
        }
        let s = crate::blocks::stp("chest", &[("facing", facing.name()), ("type", "single"), ("waterlogged", "false")]);
        self.place(s, x, y, z);
        let seed = self.rng.next_long();
        let items = super::loot::fill_container(table, seed, 27);
        let p = self.pos(x, y, z);
        self.bp
            .block_entities
            .insert(p, BlockEntity::Container { kind: voxel_core::block_entity::ContainerKind::Chest, items, custom_name: None });
        true
    }
    pub fn spawner(&mut self, x: i32, y: i32, z: i32, entity: &str) {
        self.place(crate::blocks::st("spawner"), x, y, z);
        self.block_entity(x, y, z, BlockEntity::Spawner { entity: entity.to_string(), delay: 20 });
    }
}
