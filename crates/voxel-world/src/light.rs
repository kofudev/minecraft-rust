//! Moteur de lumière (ciel + blocs, 0..15) avec propagation inter-chunks.
//!
//! Règles (vanilla) : un bloc émet `registry().light_emission(state)` ; la lumière perd
//! `max(1, opacité)` par bloc traversé (opacité 0, 1 ou 15). Le ciel (15) descend sans perte
//! à travers l'opacité 0. Les chunks non chargés, ou chargés sans lumière calculée (statut
//! < `Full`), sont ignorés. Toute modification d'éclairage d'un bloc reste à moins de 15 blocs
//! horizontalement : on travaille sur une fenêtre de 3x3 chunks, empruntés au monde par
//! échange (`mem::swap`) pour un accès direct sans hachage, puis rendus.
use rustc_hash::FxHashSet;
use std::collections::VecDeque;
use voxel_core::chunk::ChunkStatus;
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Registry, SectionPos};

/// Accès aux chunks chargés pour la propagation inter-chunks.
pub trait LightWorld {
    fn chunk(&self, pos: ChunkPos) -> Option<&Chunk>;
    fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk>;
    /// La dimension a-t-elle une lumière du ciel ?
    fn has_skylight(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sky,
    Block,
}

const DIRS: [(i32, i32, i32); 6] = [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)];

struct Win {
    center: ChunkPos,
    chunks: [Option<Chunk>; 9],
    active: [bool; 9],
    changed: FxHashSet<(u8, u8)>,
    reg: &'static Registry,
}

#[inline]
fn pack(x: i32, y: i32, z: i32) -> u32 {
    ((y as u32) << 12) | ((z as u32) << 6) | x as u32
}
#[inline]
fn unpack(p: u32) -> (i32, i32, i32) {
    ((p & 63) as i32, (p >> 12) as i32, ((p >> 6) & 63) as i32)
}

impl Win {
    fn take<W: LightWorld + ?Sized>(w: &mut W, center: ChunkPos) -> Win {
        let mut chunks: [Option<Chunk>; 9] = Default::default();
        let mut active = [false; 9];
        for i in 0..9 {
            let p = center.offset(i as i32 % 3 - 1, i as i32 / 3 - 1);
            if let Some(c) = w.chunk_mut(p) {
                let mut ph = Chunk::new(p);
                std::mem::swap(c, &mut ph);
                active[i] = i == 4 || ph.status == ChunkStatus::Full;
                chunks[i] = Some(ph);
            }
        }
        Win { center, chunks, active, changed: FxHashSet::default(), reg: registry() }
    }
    fn restore<W: LightWorld + ?Sized>(self, w: &mut W) -> Vec<SectionPos> {
        let mut out: Vec<SectionPos> = self
            .changed
            .iter()
            .map(|&(ci, sy)| SectionPos::new(self.center.x + ci as i32 % 3 - 1, sy as i32, self.center.z + ci as i32 / 3 - 1))
            .collect();
        out.sort();
        for (i, c) in self.chunks.into_iter().enumerate() {
            if let Some(c) = c {
                if let Some(slot) = w.chunk_mut(c.pos) {
                    *slot = c;
                } else {
                    log::warn!("lumière : chunk {} disparu pendant le calcul (ignoré, fenêtre {i})", c.pos);
                }
            }
        }
        out
    }
    #[inline]
    fn ci(x: i32, z: i32) -> Option<usize> {
        if (0..48).contains(&x) && (0..48).contains(&z) {
            Some(((z >> 4) * 3 + (x >> 4)) as usize)
        } else {
            None
        }
    }
    #[inline]
    fn chunk(&self, x: i32, z: i32) -> Option<&Chunk> {
        let i = Self::ci(x, z)?;
        if self.active[i] {
            self.chunks[i].as_ref()
        } else {
            None
        }
    }
    #[inline]
    fn light(&self, k: Kind, x: i32, y: i32, z: i32) -> Option<u8> {
        let c = self.chunk(x, z)?;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        Some(match k {
            Kind::Sky => c.sky_light(lx, y, lz),
            Kind::Block => c.block_light(lx, y, lz),
        })
    }
    #[inline]
    fn set(&mut self, k: Kind, x: i32, y: i32, z: i32, v: u8) {
        let Some(i) = Self::ci(x, z) else { return };
        if !self.active[i] {
            return;
        }
        let Some(c) = self.chunks[i].as_mut() else { return };
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let old = match k {
            Kind::Sky => c.sky_light(lx, y, lz),
            Kind::Block => c.block_light(lx, y, lz),
        };
        if old != v {
            match k {
                Kind::Sky => c.set_sky_light(lx, y, lz, v),
                Kind::Block => c.set_block_light(lx, y, lz, v),
            }
            self.changed.insert((i as u8, (y >> 4) as u8));
        }
    }
    #[inline]
    fn state(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        self.chunk(x, z).map(|c| c.get((x & 15) as usize, y, (z & 15) as usize))
    }
    #[inline]
    fn opacity(&self, x: i32, y: i32, z: i32) -> u8 {
        self.state(x, y, z).map(|s| self.reg.light_opacity(s)).unwrap_or(15)
    }
    #[inline]
    fn emission(&self, x: i32, y: i32, z: i32) -> u8 {
        self.state(x, y, z).map(|s| self.reg.light_emission(s)).unwrap_or(0)
    }

    /// Propagation croissante (BFS) depuis les cellules de la file.
    fn propagate(&mut self, k: Kind, q: &mut VecDeque<u32>) {
        while let Some(p) = q.pop_front() {
            let (x, y, z) = unpack(p);
            let Some(l) = self.light(k, x, y, z) else { continue };
            if l <= 1 {
                continue;
            }
            for (i, &(dx, dy, dz)) in DIRS.iter().enumerate() {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if !(0..256).contains(&ny) {
                    continue;
                }
                let Some(cur) = self.light(k, nx, ny, nz) else { continue };
                let op = self.opacity(nx, ny, nz);
                let nl = if k == Kind::Sky && i == 0 && l == 15 && op == 0 { 15 } else { l.saturating_sub(op.max(1)) };
                if nl > cur {
                    self.set(k, nx, ny, nz, nl);
                    q.push_back(pack(nx, ny, nz));
                }
            }
        }
    }

    /// Retrait (BFS) : met à 0 les cellules dépendant des sources retirées, remplit `add`
    /// avec les cellules frontières à repropager.
    fn remove(&mut self, k: Kind, rq: &mut VecDeque<(u32, u8)>, add: &mut VecDeque<u32>) {
        while let Some((p, l)) = rq.pop_front() {
            let (x, y, z) = unpack(p);
            for (i, &(dx, dy, dz)) in DIRS.iter().enumerate() {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if !(0..256).contains(&ny) {
                    continue;
                }
                let Some(nl) = self.light(k, nx, ny, nz) else { continue };
                if nl == 0 {
                    continue;
                }
                let dependent = nl < l || (k == Kind::Sky && i == 0 && l == 15 && nl == 15);
                if dependent {
                    self.set(k, nx, ny, nz, 0);
                    rq.push_back((pack(nx, ny, nz), nl));
                    if k == Kind::Block {
                        let e = self.emission(nx, ny, nz);
                        if e > 0 {
                            self.set(k, nx, ny, nz, e);
                            add.push_back(pack(nx, ny, nz));
                        }
                    }
                } else {
                    add.push_back(pack(nx, ny, nz));
                }
            }
        }
    }

    /// Lumière du ciel « directe » d'une cellule du sommet du monde (y = 255).
    fn top_sky(&self, x: i32, z: i32) -> u8 {
        let op = self.opacity(x, 255, z);
        if op == 0 {
            15
        } else {
            15u8.saturating_sub(op.max(1))
        }
    }
}

/// Calcule la lumière initiale d'un chunk nouvellement généré/chargé et la propage vers
/// les voisins chargés (et depuis eux). Renvoie les sections modifiées ; statut -> `Full`.
pub fn light_new_chunk<W: LightWorld + ?Sized>(world: &mut W, pos: ChunkPos) -> Vec<SectionPos> {
    let sky = world.has_skylight();
    let mut win = Win::take(world, pos);
    if win.chunks[4].is_none() {
        return win.restore(world);
    }
    let reg = win.reg;
    // Hauteur maximale utile (sections non vides de la fenêtre).
    let mut h_max = 0;
    for c in win.chunks.iter().flatten() {
        for (i, s) in c.sections.iter().enumerate() {
            if s.is_some() {
                h_max = h_max.max(i as i32 * 16 + 16);
            }
        }
    }
    let h_max = h_max.min(255);
    {
        let c = win.chunks[4].as_mut().expect("centre présent");
        for a in c.block_light.iter_mut() {
            a.fill(0);
        }
        for a in c.sky_light.iter_mut() {
            a.fill(if sky { 15 } else { 0 });
        }
        if sky {
            // Passe verticale : 15 sans perte à travers l'opacité 0, puis atténuation.
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let mut level = 15u8;
                    let mut y = h_max;
                    while y >= 0 {
                        let op = reg.light_opacity(c.get(lx, y, lz));
                        level = if level == 15 && op == 0 { 15 } else { level.saturating_sub(op.max(1)) };
                        c.set_sky_light(lx, y, lz, level);
                        if level == 0 {
                            let mut yy = y - 1;
                            while yy >= 0 {
                                c.set_sky_light(lx, yy, lz, 0);
                                yy -= 1;
                            }
                            break;
                        }
                        y -= 1;
                    }
                }
            }
            for a in c.sky_light.iter_mut() {
                a.compact();
            }
        }
    }
    for sy in 0..16u8 {
        win.changed.insert((4, sy));
    }
    // Lumière de blocs : émetteurs du centre + bordures des voisins.
    let mut q = VecDeque::new();
    {
        let c = win.chunks[4].as_ref().expect("centre présent");
        let mut seeds = Vec::new();
        for (si, s) in c.sections.iter().enumerate() {
            let Some(s) = s else { continue };
            for i in 0..4096usize {
                let st = s.get_index(i);
                let e = reg.light_emission(st);
                if e > 0 {
                    let (x, y, z) = (i & 15, (si << 4) | (i >> 8), (i >> 4) & 15);
                    seeds.push((x as i32 + 16, y as i32, z as i32 + 16, e));
                }
            }
        }
        for (x, y, z, e) in seeds {
            win.set(Kind::Block, x, y, z, e);
            q.push_back(pack(x, y, z));
        }
    }
    border_seeds(&win, Kind::Block, 255, &mut q);
    win.propagate(Kind::Block, &mut q);
    if sky {
        let mut q = VecDeque::new();
        for z in 16..32 {
            for x in 16..32 {
                for y in 0..=h_max {
                    if win.light(Kind::Sky, x, y, z).unwrap_or(0) > 1 {
                        q.push_back(pack(x, y, z));
                    }
                }
            }
        }
        border_seeds(&win, Kind::Sky, h_max, &mut q);
        win.propagate(Kind::Sky, &mut q);
    }
    if let Some(c) = win.chunks[4].as_mut() {
        c.status = ChunkStatus::Full;
    }
    win.restore(world)
}

/// Cellules des voisins adjacentes au centre, sources potentielles vers le centre.
fn border_seeds(win: &Win, k: Kind, h_max: i32, q: &mut VecDeque<u32>) {
    for y in 0..=h_max.min(255) {
        for i in 16..32 {
            for (x, z) in [(15, i), (32, i), (i, 15), (i, 32)] {
                if win.light(k, x, y, z).unwrap_or(0) > 1 {
                    q.push_back(pack(x, y, z));
                }
            }
        }
    }
}

/// Met à jour la lumière après le changement d'un bloc. Renvoie les sections modifiées.
pub fn update_block<W: LightWorld + ?Sized>(world: &mut W, pos: BlockPos) -> Vec<SectionPos> {
    if !(0..256).contains(&pos.y) {
        return Vec::new();
    }
    let sky = world.has_skylight();
    let center = pos.chunk();
    let mut win = Win::take(world, center);
    if win.chunks[4].is_none() {
        return win.restore(world);
    }
    let (x, y, z) = (pos.x.rem_euclid(16) + 16, pos.y, pos.z.rem_euclid(16) + 16);
    let kinds: &[Kind] = if sky { &[Kind::Block, Kind::Sky] } else { &[Kind::Block] };
    for &k in kinds {
        let old = win.light(k, x, y, z).unwrap_or(0);
        let mut rq = VecDeque::new();
        let mut add = VecDeque::new();
        win.set(k, x, y, z, 0);
        rq.push_back((pack(x, y, z), old));
        win.remove(k, &mut rq, &mut add);
        match k {
            Kind::Block => {
                let e = win.emission(x, y, z);
                if e > 0 {
                    win.set(k, x, y, z, e);
                    add.push_back(pack(x, y, z));
                }
            }
            Kind::Sky => {
                if y == 255 {
                    let t = win.top_sky(x, z);
                    win.set(k, x, y, z, t);
                    add.push_back(pack(x, y, z));
                }
            }
        }
        for &(dx, dy, dz) in DIRS.iter() {
            let ny = y + dy;
            if (0..256).contains(&ny) {
                add.push_back(pack(x + dx, ny, z + dz));
            }
        }
        win.propagate(k, &mut add);
    }
    win.restore(world)
}
