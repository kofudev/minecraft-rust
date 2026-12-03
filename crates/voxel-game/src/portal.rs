//! Portails et changement de dimension (logique de jeu, sans E/S).
//!
//! * Nether : `PortalSize` (cadre d'obsidienne 2x3..21x21, coins non requis), `NetherPortalBlock`
//!   (allumage par le feu, rupture sur mise à jour de voisinage), `PortalForcer` (recherche via l'index
//!   POI puis création d'un portail 4x5), temps d'attente et recharge du joueur.
//! * End : `EnderEyeItem` + motif de 12 cadres (`EndPortalFrameBlock`), plateforme d'obsidienne
//!   d'arrivée (100,48,0).
//! * `PortalIndex` : index des blocs `nether_portal` par chunk (équivalent simplifié du POI vanilla).
//!
//! Le transfert effectif (chargement des chunks de destination, Respawn, PlayerPosition) est fait par
//! le serveur (`voxel-server::dimension`) à partir de `PlayerState::portal.request`.
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::player::PlayerState;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::OnceLock;
use voxel_core::glam::DVec3;
use voxel_core::{registry, Aabb, Axis, BlockGetter, BlockId, BlockPos, BlockStateId, ChunkPos, Dimension, Direction};

/// Taille maximale du cadre intérieur (`PortalSize`).
pub const MAX_SIZE: i32 = 21;
/// Délai de recharge du joueur après un transfert (`Entity.getPortalCooldown`).
pub const PLAYER_COOLDOWN: i32 = 10;
/// Délai de recharge des autres entités (non utilisé : les entités ne traversent pas encore).
pub const ENTITY_COOLDOWN: i32 = 300;
/// Ticks passés dans le portail avant transfert (survie) / créatif.
pub const WAIT_SURVIVAL: i32 = 80;
pub const WAIT_CREATIVE: i32 = 1;
/// Rayon de recherche d'un portail existant (blocs) selon la dimension de destination.
pub const SEARCH_RADIUS_OVERWORLD: i32 = 128;
pub const SEARCH_RADIUS_NETHER: i32 = 16;
/// `ServerWorld.field_241108_a_` : centre de la plateforme de l'End.
pub const END_SPAWN: BlockPos = BlockPos::new(100, 50, 0);

struct Ids {
    obsidian: BlockId,
    fire: BlockId,
    soul_fire: BlockId,
    portal: BlockId,
    end_frame: BlockId,
    end_portal: BlockId,
    end_gateway: BlockId,
}

fn ids() -> &'static Ids {
    static IDS: OnceLock<Ids> = OnceLock::new();
    IDS.get_or_init(|| {
        let r = registry();
        let id = |n: &str| r.block_by_name(n).unwrap_or_else(|| panic!("bloc {n} absent du registry")).id;
        Ids {
            obsidian: id("obsidian"),
            fire: id("fire"),
            soul_fire: id("soul_fire"),
            portal: id("nether_portal"),
            end_frame: id("end_portal_frame"),
            end_portal: id("end_portal"),
            end_gateway: id("end_gateway"),
        }
    })
}

fn bid(s: BlockStateId) -> BlockId {
    registry().block_id_of(s)
}
fn is_obsidian(s: BlockStateId) -> bool {
    bid(s) == ids().obsidian
}
pub fn is_nether_portal(s: BlockStateId) -> bool {
    bid(s) == ids().portal
}
pub fn is_end_portal(s: BlockStateId) -> bool {
    bid(s) == ids().end_portal
}
fn is_fire(s: BlockStateId) -> bool {
    let b = bid(s);
    b == ids().fire || b == ids().soul_fire
}
/// `PortalSize.canConnect` : air, feu ou portail.
fn can_connect(s: BlockStateId) -> bool {
    registry().is_air(s) || is_fire(s) || is_nether_portal(s)
}

fn right_dir(axis: Axis) -> Direction {
    if axis == Axis::X {
        Direction::West
    } else {
        Direction::South
    }
}

fn axis_name(axis: Axis) -> &'static str {
    if axis == Axis::X {
        "x"
    } else {
        "z"
    }
}

pub fn portal_state(axis: Axis) -> BlockStateId {
    registry().state_with("nether_portal", &[("axis", axis_name(axis))]).unwrap_or_else(|| registry().default_state("nether_portal"))
}

fn portal_axis(s: BlockStateId) -> Axis {
    if registry().prop(s, "axis") == Some("z") {
        Axis::Z
    } else {
        Axis::X
    }
}

// ------------------------------------------------------------------ PortalSize

/// Cadre de portail du Nether détecté autour d'une position (`PortalSize`, 1.16.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalSize {
    pub axis: Axis,
    pub bottom_left: Option<BlockPos>,
    pub width: i32,
    pub height: i32,
    /// Nombre de blocs `nether_portal` déjà présents dans l'intérieur.
    pub portal_count: i32,
}

impl PortalSize {
    pub fn new<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos, axis: Axis) -> Self {
        let mut s = PortalSize { axis, bottom_left: None, width: 1, height: 1, portal_count: 0 };
        s.bottom_left = Self::compute_bottom_left(w, pos, axis);
        if let Some(bl) = s.bottom_left {
            s.width = Self::compute_width(w, bl, axis);
            if s.width > 0 {
                s.height = s.compute_height(w);
            }
        }
        s
    }

    fn compute_bottom_left<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos, axis: Axis) -> Option<BlockPos> {
        let lim = (pos.y - 21).max(0);
        let mut p = pos;
        while p.y > lim && can_connect(w.get(p.down())) {
            p = p.down();
        }
        let d = right_dir(axis).opposite();
        let j = Self::distance_until_edge(w, p, d) - 1;
        if j < 0 {
            None
        } else {
            Some(p.relative_n(d, j))
        }
    }

    fn distance_until_edge<W: BlockGetter + ?Sized>(w: &W, pos: BlockPos, dir: Direction) -> i32 {
        let mut i = 0;
        while i < 22 {
            let p = pos.relative_n(dir, i);
            if !can_connect(w.get(p)) || !is_obsidian(w.get(p.down())) {
                break;
            }
            i += 1;
        }
        if is_obsidian(w.get(pos.relative_n(dir, i))) {
            i
        } else {
            0
        }
    }

    fn compute_width<W: BlockGetter + ?Sized>(w: &W, bl: BlockPos, axis: Axis) -> i32 {
        let i = Self::distance_until_edge(w, bl, right_dir(axis));
        if (2..=MAX_SIZE).contains(&i) {
            i
        } else {
            0
        }
    }

    fn compute_height<W: BlockGetter + ?Sized>(&mut self, w: &W) -> i32 {
        let bl = self.bottom_left.expect("bottom_left");
        let right = right_dir(self.axis);
        let left = right.opposite();
        let mut h = 0;
        'rows: while h < MAX_SIZE {
            for i in 0..self.width {
                let p = bl.relative_n(right, i).offset(0, h, 0);
                let s = w.get(p);
                if !can_connect(s) {
                    break 'rows;
                }
                if is_nether_portal(s) {
                    self.portal_count += 1;
                }
                if i == 0 {
                    if !is_obsidian(w.get(p.relative(left))) {
                        break 'rows;
                    }
                } else if i == self.width - 1 && !is_obsidian(w.get(p.relative(right))) {
                    break 'rows;
                }
            }
            h += 1;
        }
        for j in 0..self.width {
            if !is_obsidian(w.get(bl.relative_n(right, j).offset(0, h, 0))) {
                h = 0;
                break;
            }
        }
        if (3..=MAX_SIZE).contains(&h) {
            h
        } else {
            self.bottom_left = None;
            self.width = 0;
            0
        }
    }

    pub fn is_valid(&self) -> bool {
        self.bottom_left.is_some() && (2..=MAX_SIZE).contains(&self.width) && (3..=MAX_SIZE).contains(&self.height)
    }
    /// `validatePortal` : cadre valide et entièrement rempli de blocs portail.
    pub fn is_complete(&self) -> bool {
        self.is_valid() && self.portal_count == self.width * self.height
    }

    /// Remplit l'intérieur de blocs portail (flag 18 vanilla : sans mise à jour de voisinage).
    pub fn place_portal_blocks(&self, level: &mut Level) {
        let Some(bl) = self.bottom_left else { return };
        let state = portal_state(self.axis);
        let right = right_dir(self.axis);
        for i in 0..self.width {
            for j in 0..self.height {
                level.set_block(bl.relative_n(right, i).offset(0, j, 0), state, 0);
            }
        }
    }
}

/// `NetherPortalBlock.trySpawnPortal` : tente d'allumer un portail à partir de `pos` (feu posé).
pub fn try_spawn_portal(level: &mut Level, pos: BlockPos) -> bool {
    for axis in [Axis::X, Axis::Z] {
        let size = PortalSize::new(level, pos, axis);
        if size.is_valid() && size.portal_count == 0 {
            size.place_portal_blocks(level);
            return true;
        }
    }
    false
}

/// `NetherPortalBlock.updatePostPlacement` : le portail disparaît si le cadre n'est plus valide.
pub fn update_shape(level: &Level, state: BlockStateId, pos: BlockPos, dir: Direction, nstate: BlockStateId) -> BlockStateId {
    let axis = portal_axis(state);
    let facing_axis = dir.axis();
    // Voisin sur l'axe mince du portail : ignoré.
    let ignored = axis != facing_axis && facing_axis != Axis::Y;
    if !ignored && !is_nether_portal(nstate) && !PortalSize::new(level, pos, axis).is_complete() {
        return voxel_core::registry::AIR;
    }
    state
}

/// Boîte de sélection du portail (entre 6/16 et 10/16 sur l'axe mince) et de l'End (hauteur 12/16).
fn portal_box(axis: Axis) -> (f64, f64, f64, f64, f64, f64) {
    if axis == Axis::X {
        (0.0, 0.0, 0.375, 1.0, 1.0, 0.625)
    } else {
        (0.375, 0.0, 0.0, 0.625, 1.0, 1.0)
    }
}

/// Hook appelé par `Level::set_block` : index POI, allumage du portail par le feu.
pub fn on_block_set(level: &mut Level, pos: BlockPos, old: BlockStateId, new: BlockStateId) {
    let (ob, nb) = (bid(old), bid(new));
    if ob == nb {
        return;
    }
    let i = ids();
    if nb == i.portal {
        level.portals.add(pos);
    } else if ob == i.portal {
        level.portals.remove(pos);
    }
    // `FireBlock.onBlockAdded` : seulement Overworld et Nether.
    if (nb == i.fire) && matches!(level.dimension, Dimension::Overworld | Dimension::Nether) {
        try_spawn_portal(level, pos);
    }
}

// ------------------------------------------------------------------ End

/// `EnderEyeItem.onItemUse` : place l'œil dans le cadre ; ouvre le portail si le motif est complet.
/// Renvoie vrai si l'œil a été posé (l'objet est consommé).
pub fn use_ender_eye(level: &mut Level, pos: BlockPos) -> bool {
    let s = level.get(pos);
    if bid(s) != ids().end_frame || level.get(pos) == registry().set_prop(s, "eye", "true") || registry().prop(s, "eye") == Some("true") {
        return false;
    }
    let with_eye = registry().set_prop(s, "eye", "true");
    level.set_block(pos, with_eye, UPDATE_NEIGHBORS);
    level.play_sound(pos.center(), "block.end_portal_frame.fill", voxel_net::SoundCategory::Blocks, 1.0, 1.0, None);
    if let Some(origin) = find_end_portal_origin(level, pos) {
        let portal = registry().default_state("end_portal");
        for i in 1..4 {
            for j in 1..4 {
                level.set_block(origin.offset(i, 0, j), portal, 0);
            }
        }
        level.play_sound(origin.offset(2, 0, 2).center(), "block.end_portal.spawn", voxel_net::SoundCategory::Blocks, 1.0, 1.0, None);
    }
    true
}

/// Motif `EndPortalFrameBlock.getOrCreatePortalShape` : anneau 5x5 sans coins, 12 cadres avec œil,
/// orientés vers l'intérieur. Renvoie le coin minimal (x, z) de l'anneau (à la hauteur des cadres).
pub fn find_end_portal_origin(level: &Level, pos: BlockPos) -> Option<BlockPos> {
    for ox in pos.x - 4..=pos.x {
        for oz in pos.z - 4..=pos.z {
            let origin = BlockPos::new(ox, pos.y, oz);
            if ring_cells().iter().any(|(dx, dz, _)| (ox + dx, oz + dz) == (pos.x, pos.z)) && end_ring_complete(level, origin) {
                return Some(origin);
            }
        }
    }
    None
}

/// (dx, dz, orientation attendue) des 12 cadres de l'anneau.
fn ring_cells() -> &'static [(i32, i32, &'static str)] {
    static CELLS: OnceLock<Vec<(i32, i32, &'static str)>> = OnceLock::new();
    CELLS.get_or_init(|| {
        let mut v = Vec::new();
        for k in 1..4 {
            v.push((k, 0, "south"));
            v.push((k, 4, "north"));
            v.push((0, k, "east"));
            v.push((4, k, "west"));
        }
        v
    })
}

fn end_ring_complete<W: BlockGetter + ?Sized>(w: &W, origin: BlockPos) -> bool {
    let r = registry();
    ring_cells().iter().all(|(dx, dz, facing)| {
        let s = w.get(origin.offset(*dx, 0, *dz));
        bid(s) == ids().end_frame && r.prop(s, "eye") == Some("true") && r.prop(s, "facing") == Some(*facing)
    })
}

/// Arrivée d'un joueur dans l'End (`ServerPlayerEntity.func_242110_a`) : obsidienne en (100, 49, 0)
/// ±2 et 3 blocs d'air au-dessus, posés sans butin (`setBlockState`) ; le joueur arrive en
/// (100.5, 50, 0.5). (`ServerWorld.func_241121_a_`, une couche plus bas, ne concerne que les autres
/// entités.)
pub fn make_end_platform(level: &mut Level) {
    let obs = registry().default_state("obsidian");
    for i in -2..=2 {
        for j in -2..=2 {
            for k in -1..3 {
                let s = if k == -1 { obs } else { voxel_core::registry::AIR };
                level.set_block(END_SPAWN.offset(j, k, i), s, UPDATE_NEIGHBORS);
            }
        }
    }
}

// ------------------------------------------------------------------ index POI

/// Index des blocs `nether_portal` par chunk (équivalent de la POI `nether_portal` vanilla).
#[derive(Default, Clone, Debug)]
pub struct PortalIndex {
    by_chunk: FxHashMap<ChunkPos, FxHashSet<BlockPos>>,
}

impl PortalIndex {
    pub fn add(&mut self, p: BlockPos) {
        self.by_chunk.entry(p.chunk()).or_default().insert(p);
    }
    pub fn remove(&mut self, p: BlockPos) {
        if let Some(set) = self.by_chunk.get_mut(&p.chunk()) {
            set.remove(&p);
            if set.is_empty() {
                self.by_chunk.remove(&p.chunk());
            }
        }
    }
    pub fn len(&self) -> usize {
        self.by_chunk.values().map(|s| s.len()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.by_chunk.is_empty()
    }
    pub fn to_list(&self) -> Vec<[i32; 3]> {
        let mut v: Vec<[i32; 3]> = self.by_chunk.values().flat_map(|s| s.iter().map(|p| [p.x, p.y, p.z])).collect();
        v.sort_unstable();
        v
    }
    pub fn from_list(list: &[[i32; 3]]) -> Self {
        let mut i = Self::default();
        for p in list {
            let b = BlockPos::new(p[0], p[1], p[2]);
            if b.is_sane() {
                i.add(b);
            }
        }
        i
    }
    /// `PortalForcer.func_242957_a` : portail le plus proche dans le carré de rayon `radius`
    /// (distance², puis y le plus bas).
    pub fn nearest(&self, center: BlockPos, radius: i32) -> Option<BlockPos> {
        let (c0, c1) = (
            BlockPos::new(center.x - radius, 0, center.z - radius).chunk(),
            BlockPos::new(center.x + radius, 0, center.z + radius).chunk(),
        );
        let mut best: Option<(i64, i32, BlockPos)> = None;
        for cx in c0.x..=c1.x {
            for cz in c0.z..=c1.z {
                let Some(set) = self.by_chunk.get(&ChunkPos::new(cx, cz)) else { continue };
                for &p in set {
                    if (p.x - center.x).abs() > radius || (p.z - center.z).abs() > radius {
                        continue;
                    }
                    let key = (p.dist_sq(center), p.y);
                    if best.map(|(d, y, _)| key < (d, y)).unwrap_or(true) {
                        best = Some((key.0, key.1, p));
                    }
                }
            }
        }
        best.map(|b| b.2)
    }
}

// ------------------------------------------------------------------ PortalForcer

/// Rectangle de blocs portail identiques (`TeleportationRepositioner.Result`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalRect {
    pub min: BlockPos,
    pub axis: Axis,
    pub width: i32,
    pub height: i32,
}

impl PortalRect {
    /// Position d'arrivée : centre du portail (axe large), pieds au bas du rectangle.
    pub fn arrival(&self) -> DVec3 {
        let half = self.width as f64 / 2.0;
        if self.axis == Axis::X {
            DVec3::new(self.min.x as f64 + half, self.min.y as f64, self.min.z as f64 + 0.5)
        } else {
            DVec3::new(self.min.x as f64 + 0.5, self.min.y as f64, self.min.z as f64 + half)
        }
    }
}

/// Rectangle de portail contenant `p` (chunks requis chargés). `None` si `p` n'est plus un portail.
pub fn rect_around(level: &Level, p: BlockPos) -> Option<PortalRect> {
    let s = level.get(p);
    if !is_nether_portal(s) {
        return None;
    }
    let axis = portal_axis(s);
    let dir = right_dir(axis);
    let mut b = p;
    let mut n = 0;
    while n < MAX_SIZE && level.get(b.down()) == s {
        b = b.down();
        n += 1;
    }
    let (mut lo, mut hi) = (b, b);
    let mut n = 0;
    while n < MAX_SIZE && level.get(lo.relative(dir.opposite())) == s {
        lo = lo.relative(dir.opposite());
        n += 1;
    }
    let mut n = 0;
    while n < MAX_SIZE && level.get(hi.relative(dir)) == s {
        hi = hi.relative(dir);
        n += 1;
    }
    let width = (lo.x - hi.x).abs() + (lo.z - hi.z).abs() + 1;
    let (mut height, mut y) = (0, lo.y);
    while height < MAX_SIZE && level.get(BlockPos::new(lo.x, y, lo.z)) == s {
        height += 1;
        y += 1;
    }
    // Coin « minimal » : coordonnée la plus petite sur l'axe large.
    let min = BlockPos::new(lo.x.min(hi.x), lo.y, lo.z.min(hi.z));
    Some(PortalRect { min, axis, width, height })
}

fn is_solid(s: BlockStateId) -> bool {
    let r = registry();
    !r.collision_shape(s).is_empty() && !r.has_flag(s, voxel_core::registry::flags::FLUID)
}

/// `PortalForcer.func_242953_a` : gabarit 4 (longueur) x 5 (hauteur) libre, sol solide.
fn fits(level: &Level, pos: BlockPos, dir: Direction, offset: i32) -> bool {
    let d1 = rotate_y(dir);
    for i in -1..3 {
        for j in -1..4 {
            let (ax, ay, az) = (dir.offset().0 * i + d1.offset().0 * offset, j, dir.offset().2 * i + d1.offset().2 * offset);
            let p = pos.offset(ax, ay, az);
            let s = level.get(p);
            if j < 0 && !is_solid(s) {
                return false;
            }
            if j >= 0 && !registry().is_air(s) {
                return false;
            }
        }
    }
    true
}

fn rotate_y(d: Direction) -> Direction {
    match d {
        Direction::North => Direction::East,
        Direction::East => Direction::South,
        Direction::South => Direction::West,
        Direction::West => Direction::North,
        o => o,
    }
}

/// Chunks que `create_portal(target)` lit/écrit (carré de 16 + marge de 4 blocs).
pub fn creation_chunks(target: BlockPos) -> Vec<ChunkPos> {
    chunk_box(target, 20)
}

pub fn chunk_box(center: BlockPos, radius: i32) -> Vec<ChunkPos> {
    let (a, b) =
        (BlockPos::new(center.x - radius, 0, center.z - radius).chunk(), BlockPos::new(center.x + radius, 0, center.z + radius).chunk());
    let mut v = Vec::new();
    for x in a.x..=b.x {
        for z in a.z..=b.z {
            v.push(ChunkPos::new(x, z));
        }
    }
    v
}

/// `PortalForcer.func_242956_a` : crée un portail 2x3 près de `target` (plateforme si besoin).
/// Renvoie le rectangle des blocs portail, ou `None` si impossible.
pub fn create_portal(level: &mut Level, target: BlockPos, axis: Axis) -> Option<PortalRect> {
    let dir = if axis == Axis::X { Direction::East } else { Direction::South };
    let dir1 = rotate_y(dir);
    let top = if level.dimension == Dimension::Nether { 127 } else { 255 };
    let mut best: Option<(i64, BlockPos)> = None;
    let mut fallback: Option<(i64, BlockPos)> = None;
    for (dx, dz) in spiral(16) {
        let (x, z) = (target.x + dx, target.z + dz);
        let h = top.min(level.height_at(x, z));
        let mut l = h;
        while l >= 0 {
            let p = BlockPos::new(x, l, z);
            if registry().is_air(level.get(p)) {
                let i1 = l;
                while l > 0 && registry().is_air(level.get(BlockPos::new(x, l - 1, z))) {
                    l -= 1;
                }
                if l + 4 <= top {
                    let j1 = i1 - l;
                    if j1 <= 0 || j1 >= 3 {
                        let q = BlockPos::new(x, l, z);
                        if fits(level, q, dir, 0) {
                            let d2 = target.dist_sq(q);
                            if fits(level, q, dir, -1) && fits(level, q, dir, 1) && best.map(|b| b.0 > d2).unwrap_or(true) {
                                best = Some((d2, q));
                            }
                            if best.is_none() && fallback.map(|b| b.0 > d2).unwrap_or(true) {
                                fallback = Some((d2, q));
                            }
                        }
                    }
                }
            }
            l -= 1;
        }
    }
    let base = match best.or(fallback) {
        Some((_, p)) => p,
        None => {
            // Pas d'emplacement : plateforme d'obsidienne dans le vide / la lave.
            let p = BlockPos::new(target.x, target.y.clamp(70, top + 1 - 10), target.z);
            let obs = registry().default_state("obsidian");
            for l1 in -1..2 {
                for k2 in 0..2 {
                    for i3 in -1..3 {
                        let q = p.offset(k2 * dir.offset().0 + l1 * dir1.offset().0, i3, k2 * dir.offset().2 + l1 * dir1.offset().2);
                        level.set_block(q, if i3 < 0 { obs } else { voxel_core::registry::AIR }, UPDATE_NEIGHBORS);
                    }
                }
            }
            p
        }
    };
    let obs = registry().default_state("obsidian");
    for k1 in -1..3 {
        for i2 in -1..4 {
            if k1 == -1 || k1 == 2 || i2 == -1 || i2 == 3 {
                let q = base.offset(k1 * dir.offset().0, i2, k1 * dir.offset().2);
                level.set_block(q, obs, UPDATE_NEIGHBORS);
            }
        }
    }
    let portal = portal_state(axis);
    for j2 in 0..2 {
        for l2 in 0..3 {
            level.set_block(base.offset(j2 * dir.offset().0, l2, j2 * dir.offset().2), portal, 0);
        }
    }
    let min = BlockPos::new(base.x, base.y, base.z);
    Some(PortalRect { min, axis, width: 2, height: 3 })
}

/// Décalages (dx, dz) en anneaux croissants autour de (0,0), rayon inclus.
pub fn spiral(radius: i32) -> Vec<(i32, i32)> {
    let mut v = vec![(0, 0)];
    for r in 1..=radius {
        for x in -r..=r {
            v.push((x, -r));
            v.push((x, r));
        }
        for z in -r + 1..r {
            v.push((-r, z));
            v.push((r, z));
        }
    }
    v
}

/// Position cible dans la dimension de destination (`Entity.func_241829_a`) : coordonnées x/z
/// multipliées par `échelle source / échelle destination` (Overworld → Nether : 1/8), y inchangé.
pub fn convert_coords(from: Dimension, to: Dimension, pos: DVec3) -> BlockPos {
    let k = from.coordinate_scale() / to.coordinate_scale();
    let lim = 29_999_872.0 - 16.0;
    BlockPos::new((pos.x * k).clamp(-lim, lim).floor() as i32, pos.y.floor() as i32, (pos.z * k).clamp(-lim, lim).floor() as i32)
}

pub fn search_radius(dest: Dimension) -> i32 {
    if dest == Dimension::Nether {
        SEARCH_RADIUS_NETHER
    } else {
        SEARCH_RADIUS_OVERWORLD
    }
}

// ------------------------------------------------------------------ état du joueur

/// Type de transfert demandé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalKind {
    /// Portail du Nether (Overworld <-> Nether).
    Nether,
    /// Portail de l'End : Overworld -> End (plateforme) ou End -> Overworld (point d'apparition).
    End,
    /// Réapparition après mort hors Overworld.
    Respawn,
    /// Commande `/dimension` : comme un portail, sans en exiger un.
    Command,
    /// Passerelle de l'End (`EndGatewayTileEntity`) touchée en cette position : même dimension.
    Gateway(BlockPos),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalRequest {
    pub dest: Dimension,
    pub kind: PortalKind,
    /// Axe du portail source (`X` par défaut), repris pour le portail créé.
    pub axis: Axis,
}

#[derive(Clone, Debug, Default)]
pub struct PortalState {
    pub counter: i32,
    pub cooldown: i32,
    in_portal: bool,
    pub last_axis: Option<Axis>,
    /// Transfert demandé, traité par le serveur.
    pub request: Option<PortalRequest>,
}

/// Portail traversé par la boîte du joueur : (Nether, axe) ou End.
fn touching(level: &Level, bb: &Aabb) -> Option<(PortalKind, Axis)> {
    let r = bb.inflate(-1.0e-3, -1.0e-3, -1.0e-3);
    let (x0, x1) = (r.min.x.floor() as i32, r.max.x.floor() as i32);
    let (y0, y1) = (r.min.y.floor() as i32, r.max.y.floor() as i32);
    let (z0, z1) = (r.min.z.floor() as i32, r.max.z.floor() as i32);
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let p = BlockPos::new(x, y, z);
                let s = level.get(p);
                let (kind, axis, b) = if is_nether_portal(s) {
                    let a = portal_axis(s);
                    (PortalKind::Nether, a, portal_box(a))
                } else if is_end_portal(s) {
                    (PortalKind::End, Axis::X, (0.0, 0.0, 0.0, 1.0, 0.75, 1.0))
                } else if bid(s) == ids().end_gateway {
                    // `getEntitiesWithinAABB(new AxisAlignedBB(pos))` : cube entier.
                    (PortalKind::Gateway(p), Axis::X, (0.0, 0.0, 0.0, 1.0, 1.0, 1.0))
                } else {
                    continue;
                };
                let (fx, fy, fz) = (x as f64, y as f64, z as f64);
                let blk = Aabb::from_coords(fx + b.0, fy + b.1, fz + b.2, fx + b.3, fy + b.4, fz + b.5);
                if blk.intersects(&r) {
                    return Some((kind, axis));
                }
            }
        }
    }
    None
}

/// Destination d'un portail selon la dimension courante.
pub fn destination(from: Dimension, kind: PortalKind) -> Dimension {
    match (kind, from) {
        (PortalKind::Nether, Dimension::Nether) => Dimension::Overworld,
        (PortalKind::Nether, _) => Dimension::Nether,
        (PortalKind::End, Dimension::End) => Dimension::Overworld,
        (PortalKind::End, _) => Dimension::End,
        (_, _) => Dimension::Overworld,
    }
}

/// Tick du joueur dans un portail (`Entity.handleNetherPortal` + `EndPortalBlock.onEntityCollision`).
pub fn tick_player(p: &mut PlayerState, level: &Level) {
    let hit = if p.sleeping.is_some() { None } else { touching(level, &p.aabb()) };
    let st = &mut p.portal;
    match hit {
        Some((PortalKind::Nether, axis)) => {
            if st.cooldown > 0 {
                st.cooldown = PLAYER_COOLDOWN;
            } else {
                st.in_portal = true;
                st.last_axis = Some(axis);
            }
        }
        Some((PortalKind::End, _)) if st.request.is_none() && st.cooldown <= 0 => {
            st.request = Some(PortalRequest { dest: destination(p.dimension, PortalKind::End), kind: PortalKind::End, axis: Axis::X });
            st.cooldown = PLAYER_COOLDOWN;
        }
        Some((PortalKind::Gateway(g), _)) if st.request.is_none() && st.cooldown <= 0 => {
            st.request = Some(PortalRequest { dest: p.dimension, kind: PortalKind::Gateway(g), axis: Axis::X });
            st.cooldown = PLAYER_COOLDOWN;
        }
        _ => {}
    }
    if st.in_portal {
        let max =
            if matches!(p.mode, voxel_core::GameMode::Creative | voxel_core::GameMode::Spectator) { WAIT_CREATIVE } else { WAIT_SURVIVAL };
        let c = st.counter;
        st.counter += 1;
        if c >= max {
            st.counter = max;
            st.cooldown = PLAYER_COOLDOWN;
            if st.request.is_none() {
                st.request = Some(PortalRequest {
                    dest: destination(p.dimension, PortalKind::Nether),
                    kind: PortalKind::Nether,
                    axis: st.last_axis.unwrap_or(Axis::X),
                });
            }
        }
        st.in_portal = false;
    } else if st.counter > 0 {
        st.counter = (st.counter - 4).max(0);
    }
    if st.cooldown > 0 {
        st.cooldown -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_core::Chunk;

    fn flat_level(dim: Dimension) -> Level {
        let mut l = Level::new(dim, 1);
        for cx in -3..=3 {
            for cz in -3..=3 {
                let mut c = Chunk::new(ChunkPos::new(cx, cz));
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..60 {
                            c.set(x, y, z, 1);
                        }
                    }
                }
                l.insert_chunk(Box::new(c));
            }
        }
        l
    }

    fn obs() -> BlockStateId {
        registry().default_state("obsidian")
    }

    /// Cadre intérieur `w` x `h` dont le coin bas-gauche (axe X, vers l'ouest = droite) est en `bl`.
    /// Pour l'axe X, `right` = Ouest : l'intérieur occupe x in (bl.x - w + 1 ..= bl.x).
    fn build_frame(l: &mut Level, axis: Axis, base: BlockPos, w: i32, h: i32, corners: bool) {
        let o = obs();
        let right = right_dir(axis);
        for i in -1..=w {
            for j in -1..=h {
                let edge_x = i == -1 || i == w;
                let edge_y = j == -1 || j == h;
                if !(edge_x || edge_y) {
                    continue;
                }
                if edge_x && edge_y && !corners {
                    continue;
                }
                l.set_block(base.relative_n(right, i).offset(0, j, 0), o, 0);
            }
        }
    }

    #[test]
    fn detects_min_and_max_sizes_and_ignites() {
        for (w, h) in [(2, 3), (4, 5), (21, 21), (3, 21), (21, 3)] {
            for axis in [Axis::X, Axis::Z] {
                let mut l = flat_level(dimension_for(0));
                let base = BlockPos::new(0, 60, 0);
                build_frame(&mut l, axis, base, w, h, false);
                let fire = registry().default_state("fire");
                assert!(l.set_block(base, fire, 0));
                // Le feu a allumé le portail : tout l'intérieur est rempli.
                let right = right_dir(axis);
                for i in 0..w {
                    for j in 0..h {
                        let s = l.get(base.relative_n(right, i).offset(0, j, 0));
                        assert!(is_nether_portal(s), "{w}x{h} {axis:?} ({i},{j})");
                        assert_eq!(portal_axis(s), axis);
                    }
                }
                assert!(l.portals.len() as i32 == w * h);
            }
        }
    }

    fn dimension_for(_: i32) -> Dimension {
        Dimension::Overworld
    }

    #[test]
    fn rejects_too_small_too_big_and_incomplete() {
        let fire = registry().default_state("fire");
        for (w, h, ok) in [(1, 3, false), (2, 2, false), (22, 5, false), (4, 22, false), (2, 3, true)] {
            let mut l = flat_level(Dimension::Overworld);
            let base = BlockPos::new(0, 60, 0);
            build_frame(&mut l, Axis::X, base, w, h, true);
            l.set_block(base, fire, 0);
            assert_eq!(is_nether_portal(l.get(base)), ok, "{w}x{h}");
        }
        // Cadre incomplet : une obsidienne manquante en haut.
        let mut l = flat_level(Dimension::Overworld);
        let base = BlockPos::new(0, 60, 0);
        build_frame(&mut l, Axis::X, base, 2, 3, true);
        l.set_block(base.relative_n(Direction::West, 1).offset(0, 3, 0), voxel_core::registry::AIR, 0);
        l.set_block(base, fire, 0);
        assert!(!is_nether_portal(l.get(base)));
        // Pas d'allumage dans l'End.
        let mut l = flat_level(Dimension::End);
        build_frame(&mut l, Axis::X, base, 2, 3, true);
        l.set_block(base, fire, 0);
        assert!(!is_nether_portal(l.get(base)));
    }

    #[test]
    fn breaking_frame_removes_portal() {
        let mut l = flat_level(Dimension::Overworld);
        let base = BlockPos::new(0, 60, 0);
        build_frame(&mut l, Axis::X, base, 3, 4, false);
        l.set_block(base, registry().default_state("fire"), 0);
        assert!(is_nether_portal(l.get(base.offset(0, 3, 0))));
        // On casse l'obsidienne du sommet.
        l.destroy_block(base.offset(-1, 4, 0), false, None);
        for i in 0..3 {
            for j in 0..4 {
                assert!(!is_nether_portal(l.get(base.relative_n(Direction::West, i).offset(0, j, 0))), "({i},{j})");
            }
        }
        assert!(l.portals.is_empty());
    }

    #[test]
    fn conversion_of_coordinates() {
        let p = DVec3::new(-81.5, 70.0, 800.0);
        assert_eq!(convert_coords(Dimension::Overworld, Dimension::Nether, p), BlockPos::new(-11, 70, 100));
        assert_eq!(convert_coords(Dimension::Nether, Dimension::Overworld, DVec3::new(-11.5, 64.0, 100.0)), BlockPos::new(-92, 64, 800));
    }

    #[test]
    fn finds_nearest_portal_in_radius() {
        let mut idx = PortalIndex::default();
        idx.add(BlockPos::new(100, 70, 0));
        idx.add(BlockPos::new(10, 90, 10));
        idx.add(BlockPos::new(10, 80, 10));
        idx.add(BlockPos::new(200, 70, 0));
        assert_eq!(idx.nearest(BlockPos::new(0, 70, 0), 128), Some(BlockPos::new(10, 80, 10)));
        assert_eq!(idx.nearest(BlockPos::new(0, 70, 0), 5), None);
        assert_eq!(idx.nearest(BlockPos::new(190, 70, 0), 16), Some(BlockPos::new(200, 70, 0)));
        let idx2 = PortalIndex::from_list(&idx.to_list());
        assert_eq!(idx2.len(), 4);
    }

    #[test]
    fn creates_portal_on_flat_ground_and_finds_it() {
        let mut l = flat_level(Dimension::Overworld);
        let rect = create_portal(&mut l, BlockPos::new(5, 61, 5), Axis::X).expect("portail");
        assert_eq!((rect.width, rect.height), (2, 3));
        let p = rect.min;
        assert!(is_nether_portal(l.get(p)) && is_nether_portal(l.get(p.offset(1, 2, 0))));
        assert!(is_obsidian(l.get(p.down())) || is_solid(l.get(p.down())));
        assert!(is_obsidian(l.get(p.offset(-1, 0, 0))) && is_obsidian(l.get(p.offset(2, 0, 0))));
        assert!(is_obsidian(l.get(p.offset(0, 3, 0))));
        // Le portail créé est valide et retrouvé par l'index.
        let found = l.portals.nearest(BlockPos::new(0, 61, 0), 128).expect("index");
        let r2 = rect_around(&l, found).expect("rect");
        assert_eq!((r2.min, r2.width, r2.height), (rect.min, 2, 3));
        assert!(PortalSize::new(&l, found, Axis::X).is_complete());
    }

    #[test]
    fn creates_platform_over_void() {
        let mut l = Level::new(Dimension::Overworld, 1);
        for cx in -3..=3 {
            for cz in -3..=3 {
                l.insert_chunk(Box::new(Chunk::new(ChunkPos::new(cx, cz))));
            }
        }
        let rect = create_portal(&mut l, BlockPos::new(0, 40, 0), Axis::Z).expect("portail");
        assert_eq!(rect.axis, Axis::Z);
        // Plateforme sous le portail (y clampé à >= 70).
        assert!(rect.min.y >= 70);
        assert!(is_obsidian(l.get(rect.min.down())));
        assert!(is_nether_portal(l.get(rect.min)));
    }

    #[test]
    fn end_platform_and_portal_pattern() {
        let mut l = Level::new(Dimension::End, 1);
        for cx in 0..=8 {
            for cz in -2..=2 {
                l.insert_chunk(Box::new(Chunk::new(ChunkPos::new(cx, cz))));
            }
        }
        // Un bloc gênant au-dessus de la plateforme est remplacé par de l'air.
        l.set_block(BlockPos::new(100, 50, 0), registry().default_state("stone"), 0);
        make_end_platform(&mut l);
        for x in 98..=102 {
            for z in -2..=2 {
                assert!(is_obsidian(l.get(BlockPos::new(x, 49, z))), "{x},{z}");
                for y in 50..=52 {
                    assert!(registry().is_air(l.get(BlockPos::new(x, y, z))));
                }
            }
        }
        assert!(registry().is_air(l.get(BlockPos::new(100, 50, 0))));

        // Cadre de l'End : 12 cadres, œil posé un à un ; le portail s'ouvre au dernier.
        let r = registry();
        let o = BlockPos::new(10, 60, 10);
        for (dx, dz, f) in ring_cells() {
            let s = r.state_with("end_portal_frame", &[("facing", f), ("eye", "false")]).unwrap();
            l.set_block(o.offset(*dx, 0, *dz), s, 0);
        }
        let cells = ring_cells();
        for (n, (dx, dz, _)) in cells.iter().enumerate() {
            assert!(use_ender_eye(&mut l, o.offset(*dx, 0, *dz)), "{n}");
            let opened = is_end_portal(l.get(o.offset(2, 0, 2)));
            assert_eq!(opened, n == cells.len() - 1, "{n}");
        }
        for i in 1..4 {
            for j in 1..4 {
                assert!(is_end_portal(l.get(o.offset(i, 0, j))));
            }
        }
        // Un œil déjà posé n'est pas consommé.
        assert!(!use_ender_eye(&mut l, o.offset(1, 0, 0)));
        // Un cadre mal orienté empêche l'ouverture.
        let mut l2 = Level::new(Dimension::End, 1);
        l2.insert_chunk(Box::new(Chunk::new(ChunkPos::new(0, 0))));
        l2.insert_chunk(Box::new(Chunk::new(ChunkPos::new(1, 0))));
        let o2 = BlockPos::new(4, 60, 4);
        for (n, (dx, dz, f)) in cells.iter().enumerate() {
            let f = if n == 0 { "north" } else { f };
            let s = r.state_with("end_portal_frame", &[("facing", f), ("eye", "true")]).unwrap();
            l2.set_block(o2.offset(*dx, 0, *dz), s, 0);
        }
        assert!(find_end_portal_origin(&l2, o2.offset(2, 0, 4)).is_none());
    }
}
