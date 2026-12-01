//! Navigation locale bornée (`WalkNodeProcessor` + `PathFinder` simplifiés) : A* sur les blocs,
//! 8 directions, marche/saut d'un bloc/chute ≤ `max_fall`, eau (malus 8), portes en bois (casseurs),
//! portée ≤ 32 blocs et budget de nœuds partagé par tick (pas de recherche globale).
use crate::block_info::{info, Kind};
use crate::level::Level;
use glam::DVec3;
use rustc_hash::FxHashMap;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use voxel_core::{registry, BlockGetter, BlockPos, BlockStateId};

/// Portée maximale d'une recherche (blocs).
pub const MAX_RANGE: f64 = 32.0;
/// Budget global de nœuds visités par tick et par niveau.
pub const NODES_PER_TICK: u32 = 6000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavParams {
    /// Empreinte en blocs (`floor(largeur + 1)`, `floor(hauteur + 1)`).
    pub w: i32,
    pub h: i32,
    pub max_fall: i32,
    pub break_doors: bool,
    /// Feu infranchissable (animaux : `DAMAGE_FIRE = -1`).
    pub fire_blocked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Blocked,
    /// Vide sans sol (chute).
    Open,
    Walkable,
    Water,
    /// Porte en bois fermée (cassable).
    Door,
    /// Feu.
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Raw {
    Blocked,
    Fence,
    Lava,
    Fire,
    Water,
    DoorWood,
    /// Collision basse (≤ 0.5 : dalle, tapis, neige) : le mob monte dessus.
    Low,
    Open,
}

fn classify(s: BlockStateId) -> Raw {
    let r = registry();
    if r.is_air(s) {
        return Raw::Open;
    }
    let inf = info(s);
    match inf.kind {
        Kind::Water => return Raw::Water,
        Kind::Lava => return Raw::Lava,
        Kind::Fire => return Raw::Fire,
        Kind::Cactus | Kind::Leaves => return Raw::Blocked,
        Kind::Door { iron } => {
            return if r.prop(s, "open") == Some("true") {
                Raw::Open
            } else if iron {
                Raw::Blocked
            } else {
                Raw::DoorWood
            }
        }
        Kind::Fence | Kind::Wall => return Raw::Fence,
        Kind::FenceGate => return if r.prop(s, "open") == Some("true") { Raw::Open } else { Raw::Fence },
        _ => {}
    }
    let shape = r.collision_shape(s);
    if shape.is_empty() {
        let n = r.block_of(s).name.as_str();
        if r.has_flag(s, voxel_core::registry::flags::WATER) {
            Raw::Water
        } else if n == "cobweb" || n == "sweet_berry_bush" || n == "magma_block" {
            Raw::Blocked
        } else {
            Raw::Open
        }
    } else if shape.iter().map(|b| b.max.y).fold(0.0, f64::max) <= 0.5 {
        Raw::Low
    } else {
        Raw::Blocked
    }
}

fn raw(level: &Level, p: BlockPos) -> Raw {
    if p.y < 0 {
        return Raw::Blocked;
    }
    if p.y > 255 {
        return Raw::Open;
    }
    match level.block_state(p) {
        None => Raw::Blocked,
        Some(s) => classify(s),
    }
}

/// Type de nœud pour l'empreinte ancrée en (x, y, z).
pub fn node_at(level: &Level, p: &NavParams, x: i32, y: i32, z: i32) -> Node {
    let (mut water, mut door, mut fire, mut low) = (false, false, false, false);
    for dx in 0..p.w {
        for dz in 0..p.w {
            for dy in 0..p.h {
                match raw(level, BlockPos::new(x + dx, y + dy, z + dz)) {
                    Raw::Blocked | Raw::Fence | Raw::Lava => return Node::Blocked,
                    Raw::DoorWood => door = true,
                    Raw::Water => water = true,
                    Raw::Fire => fire = true,
                    Raw::Low if dy == 0 => low = true,
                    Raw::Low => return Node::Blocked,
                    Raw::Open => {}
                }
            }
        }
    }
    if door {
        return if p.break_doors { Node::Door } else { Node::Blocked };
    }
    if fire {
        return if p.fire_blocked { Node::Blocked } else { Node::Danger };
    }
    if water {
        return Node::Water;
    }
    if low {
        return Node::Walkable;
    }
    match raw(level, BlockPos::new(x, y - 1, z)) {
        Raw::Blocked | Raw::Low | Raw::DoorWood => Node::Walkable,
        Raw::Fence | Raw::Lava | Raw::Fire => Node::Blocked,
        Raw::Water | Raw::Open => Node::Open,
    }
}

fn malus(n: Node) -> f32 {
    match n {
        Node::Water => 8.0,
        Node::Danger => 16.0,
        _ => 0.0,
    }
}

fn safe_point(level: &Level, p: &NavParams, x: i32, y: i32, z: i32, jump_ok: bool) -> Option<(BlockPos, Node)> {
    match node_at(level, p, x, y, z) {
        t @ (Node::Walkable | Node::Water | Node::Door | Node::Danger) => Some((BlockPos::new(x, y, z), t)),
        Node::Blocked => {
            if jump_ok {
                let t = node_at(level, p, x, y + 1, z);
                if matches!(t, Node::Walkable | Node::Water) {
                    return Some((BlockPos::new(x, y + 1, z), t));
                }
            }
            None
        }
        Node::Open => {
            for k in 1..=p.max_fall + 1 {
                match node_at(level, p, x, y - k, z) {
                    t @ Node::Water => return Some((BlockPos::new(x, y - k, z), t)),
                    t @ Node::Walkable if k <= p.max_fall => return Some((BlockPos::new(x, y - k, z), t)),
                    Node::Open if y - k > 0 => {}
                    _ => return None,
                }
            }
            None
        }
    }
}

struct Rec {
    pos: BlockPos,
    g: f32,
    h: f32,
    parent: u32,
    closed: bool,
}

fn dist(a: BlockPos, b: BlockPos) -> f32 {
    let (dx, dy, dz) = ((a.x - b.x) as f32, (a.y - b.y) as f32, (a.z - b.z) as f32);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// A* borné. Renvoie le chemin (sans le départ) vers la cible ou, à défaut, vers le nœud visité
/// le plus proche (`Path.reachesTarget` faux), comme `PathFinder`. `budget` est décrémenté.
pub fn find_path(
    level: &Level,
    p: &NavParams,
    start: BlockPos,
    target: BlockPos,
    max_range: f64,
    budget: &mut u32,
) -> Option<Vec<BlockPos>> {
    let max_range = max_range.min(MAX_RANGE) as f32;
    let max_nodes = ((max_range * 16.0) as u32).min(*budget);
    if max_nodes == 0 || dist(start, target) > max_range * 2.0 {
        return None;
    }
    let mut recs: Vec<Rec> = Vec::with_capacity(256);
    let mut index: FxHashMap<BlockPos, u32> = FxHashMap::default();
    let mut open: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    let h0 = dist(start, target);
    recs.push(Rec { pos: start, g: 0.0, h: h0, parent: u32::MAX, closed: false });
    index.insert(start, 0);
    open.push(Reverse((h0.to_bits(), 0)));
    let mut best = 0u32;
    let mut visited = 0u32;
    let mut reached = None;
    while let Some(Reverse((_, i))) = open.pop() {
        if recs[i as usize].closed {
            continue;
        }
        recs[i as usize].closed = true;
        visited += 1;
        let pos = recs[i as usize].pos;
        if pos == target {
            reached = Some(i);
            break;
        }
        if recs[i as usize].h < recs[best as usize].h {
            best = i;
        }
        if visited >= max_nodes {
            break;
        }
        let g = recs[i as usize].g;
        let jump_ok = node_at(level, p, pos.x, pos.y + 1, pos.z) != Node::Blocked;
        let mut card: [Option<(BlockPos, Node)>; 4] = [None; 4];
        const C: [(i32, i32); 4] = [(0, 1), (-1, 0), (1, 0), (0, -1)];
        for (k, (dx, dz)) in C.iter().enumerate() {
            card[k] = safe_point(level, p, pos.x + dx, pos.y, pos.z + dz, jump_ok);
        }
        let mut cands: Vec<(BlockPos, Node)> = card.iter().flatten().copied().collect();
        // Diagonales : seulement si les deux voisins orthogonaux sont praticables au même niveau.
        for (a, b, dx, dz) in [(0usize, 1usize, -1, 1), (0, 2, 1, 1), (3, 1, -1, -1), (3, 2, 1, -1)] {
            if let (Some((pa, ta)), Some((pb, tb))) = (card[a], card[b]) {
                if pa.y == pos.y && pb.y == pos.y && ta == Node::Walkable && tb == Node::Walkable {
                    if let Some(d) = safe_point(level, p, pos.x + dx, pos.y, pos.z + dz, false) {
                        if d.0.y <= pos.y && d.1 == Node::Walkable {
                            cands.push(d);
                        }
                    }
                }
            }
        }
        for (np, t) in cands {
            if dist(np, start) >= max_range {
                continue;
            }
            let ng = g + dist(np, pos) + malus(t);
            match index.get(&np) {
                Some(&j) => {
                    let r = &mut recs[j as usize];
                    if !r.closed && ng < r.g {
                        r.g = ng;
                        r.parent = i;
                        open.push(Reverse(((ng + r.h).to_bits(), j)));
                    }
                }
                None => {
                    let j = recs.len() as u32;
                    let h = dist(np, target);
                    recs.push(Rec { pos: np, g: ng, h, parent: i, closed: false });
                    index.insert(np, j);
                    open.push(Reverse(((ng + h).to_bits(), j)));
                }
            }
        }
    }
    *budget = budget.saturating_sub(visited);
    let end = reached.unwrap_or(best);
    if end == 0 {
        return None;
    }
    let mut out = Vec::new();
    let mut i = end;
    while i != 0 && i != u32::MAX {
        out.push(recs[i as usize].pos);
        i = recs[i as usize].parent;
    }
    out.reverse();
    Some(out)
}

/// Suivi de chemin (`PathNavigator`).
#[derive(Clone, Debug, Default)]
pub struct Navigator {
    pub path: Vec<BlockPos>,
    pub idx: usize,
    pub speed: f64,
    /// Destination du chemin courant (cache `targetPos`).
    pub dest: Option<BlockPos>,
    /// Destination directe (araignée : `ClimberPathNavigator` sans chemin).
    pub direct: Option<DVec3>,
    pub avoid_sun: bool,
    check_tick: u32,
    check_pos: DVec3,
    ticks: u32,
}

impl Navigator {
    pub fn is_done(&self) -> bool {
        self.idx >= self.path.len() && self.direct.is_none()
    }
    pub fn stop(&mut self) {
        self.path.clear();
        self.idx = 0;
        self.dest = None;
        self.direct = None;
    }
    pub fn set_path(&mut self, path: Vec<BlockPos>, dest: BlockPos, speed: f64, pos: DVec3) {
        self.path = path;
        self.idx = 0;
        self.dest = Some(dest);
        self.direct = None;
        self.speed = speed;
        self.check_tick = self.ticks;
        self.check_pos = pos;
    }
    /// Point courant à atteindre (centre de l'empreinte).
    pub fn waypoint(&self, w: i32) -> Option<DVec3> {
        let n = self.path.get(self.idx)?;
        let o = w as f64 * 0.5;
        Some(DVec3::new(n.x as f64 + o, n.y as f64, n.z as f64 + o))
    }
    /// Avance le long du chemin ; renvoie le point visé.
    pub fn tick(&mut self, pos: DVec3, width: f64, w: i32) -> Option<DVec3> {
        self.ticks += 1;
        if self.idx >= self.path.len() {
            if let Some(d) = self.direct {
                let hd = DVec3::new(d.x - pos.x, 0.0, d.z - pos.z).length();
                if hd < width.max(0.5) || (pos.y > d.y && hd < width.max(0.5) + 0.5) {
                    self.direct = None;
                    return None;
                }
                return Some(d);
            }
            return None;
        }
        let maxd = if width > 0.75 { width / 2.0 } else { 0.75 - width / 2.0 };
        if let Some(wp) = self.waypoint(w) {
            if (pos.x - wp.x).abs() < maxd && (pos.z - wp.z).abs() < maxd && (pos.y - wp.y).abs() < 1.0 {
                self.idx += 1;
            }
        }
        // `checkForStuck` : moins de 1.5 bloc en 100 ticks → abandon.
        if self.ticks - self.check_tick > 100 {
            if pos.distance_squared(self.check_pos) < 2.25 {
                self.stop();
                return None;
            }
            self.check_tick = self.ticks;
            self.check_pos = pos;
        }
        self.waypoint(w)
    }
}
