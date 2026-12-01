use crate::direction::Direction;
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Position entière d'un bloc dans le monde.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const ZERO: BlockPos = BlockPos { x: 0, y: 0, z: 0 };

    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
    /// Bloc contenant la position (floor sur chaque axe).
    #[inline]
    pub fn from_vec(v: DVec3) -> Self {
        Self::new(v.x.floor() as i32, v.y.floor() as i32, v.z.floor() as i32)
    }
    #[inline]
    pub const fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        // Arithmétique enveloppante : une position hostile (i32::MAX) ne doit jamais faire paniquer.
        Self::new(self.x.wrapping_add(dx), self.y.wrapping_add(dy), self.z.wrapping_add(dz))
    }
    /// Position plausible venant du réseau (bordure du monde vanilla ±30 000 000, y raisonnable).
    #[inline]
    pub const fn is_sane(self) -> bool {
        self.x > -30_000_000 && self.x < 30_000_000 && self.z > -30_000_000 && self.z < 30_000_000 && self.y > -1024 && self.y < 1024
    }
    #[inline]
    pub fn relative(self, dir: Direction) -> Self {
        let (dx, dy, dz) = dir.offset();
        self.offset(dx, dy, dz)
    }
    #[inline]
    pub fn relative_n(self, dir: Direction, n: i32) -> Self {
        let (dx, dy, dz) = dir.offset();
        self.offset(dx.wrapping_mul(n), dy.wrapping_mul(n), dz.wrapping_mul(n))
    }
    #[inline]
    pub const fn up(self) -> Self {
        self.offset(0, 1, 0)
    }
    #[inline]
    pub const fn down(self) -> Self {
        self.offset(0, -1, 0)
    }
    #[inline]
    pub const fn north(self) -> Self {
        self.offset(0, 0, -1)
    }
    #[inline]
    pub const fn south(self) -> Self {
        self.offset(0, 0, 1)
    }
    #[inline]
    pub const fn west(self) -> Self {
        self.offset(-1, 0, 0)
    }
    #[inline]
    pub const fn east(self) -> Self {
        self.offset(1, 0, 0)
    }
    #[inline]
    pub fn chunk(self) -> ChunkPos {
        ChunkPos::new(self.x.div_euclid(16), self.z.div_euclid(16))
    }
    /// Index de section verticale (0..16 dans un monde de 256 de haut).
    #[inline]
    pub fn section_y(self) -> i32 {
        self.y.div_euclid(16)
    }
    #[inline]
    pub fn section(self) -> SectionPos {
        SectionPos::new(self.x.div_euclid(16), self.y.div_euclid(16), self.z.div_euclid(16))
    }
    /// Coordonnées locales dans la colonne : (0..16, y, 0..16).
    #[inline]
    pub fn local(self) -> (usize, i32, usize) {
        (self.x.rem_euclid(16) as usize, self.y, self.z.rem_euclid(16) as usize)
    }
    /// Centre du bloc.
    #[inline]
    pub fn center(self) -> DVec3 {
        DVec3::new(self.x as f64 + 0.5, self.y as f64 + 0.5, self.z as f64 + 0.5)
    }
    /// Coin minimal du bloc.
    #[inline]
    pub fn as_dvec3(self) -> DVec3 {
        DVec3::new(self.x as f64, self.y as f64, self.z as f64)
    }
    #[inline]
    pub fn as_ivec3(self) -> IVec3 {
        IVec3::new(self.x, self.y, self.z)
    }
    #[inline]
    pub fn dist_sq(self, o: BlockPos) -> i64 {
        let dx = (self.x - o.x) as i64;
        let dy = (self.y - o.y) as i64;
        let dz = (self.z - o.z) as i64;
        dx * dx + dy * dy + dz * dz
    }
    #[inline]
    pub fn manhattan(self, o: BlockPos) -> i32 {
        (self.x - o.x).abs() + (self.y - o.y).abs() + (self.z - o.z).abs()
    }
    /// Y dans la plage valide 0..256.
    #[inline]
    pub fn in_height(self) -> bool {
        self.y >= 0 && self.y < crate::WORLD_HEIGHT
    }
    /// Graine dérivée de la position, déterministe (utilisée pour l'aléa de rendu/génération).
    #[inline]
    pub fn hash_seed(self) -> i64 {
        // Équivalent de MathHelper.getCoordinateRandom (vanilla) : utilisé pour les offsets de rendu.
        // Vanilla : `(long)(x * 3129871)` est une multiplication int 32 bits (débordement), z et y en long.
        let mut l = (self.x.wrapping_mul(3129871) as i64) ^ (self.z as i64).wrapping_mul(116129781) ^ (self.y as i64);
        l = l.wrapping_mul(l).wrapping_mul(42317861).wrapping_add(l.wrapping_mul(11));
        l >> 16
    }
}

impl fmt::Display for BlockPos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}, {}", self.x, self.y, self.z)
    }
}

/// Position d'une colonne de 16x16 blocs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    #[inline]
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }
    #[inline]
    pub fn from_block_xz(x: i32, z: i32) -> Self {
        Self::new(x.div_euclid(16), z.div_euclid(16))
    }
    #[inline]
    pub fn from_world(v: DVec3) -> Self {
        Self::from_block_xz(v.x.floor() as i32, v.z.floor() as i32)
    }
    #[inline]
    pub const fn min_block_x(self) -> i32 {
        self.x * 16
    }
    #[inline]
    pub const fn min_block_z(self) -> i32 {
        self.z * 16
    }
    /// Bloc du monde pour des coordonnées locales.
    #[inline]
    pub const fn block(self, lx: i32, y: i32, lz: i32) -> BlockPos {
        BlockPos::new(self.x * 16 + lx, y, self.z * 16 + lz)
    }
    /// Distance de Chebyshev (en chunks).
    #[inline]
    pub fn chebyshev(self, o: ChunkPos) -> i32 {
        (self.x - o.x).abs().max((self.z - o.z).abs())
    }
    #[inline]
    pub fn dist_sq(self, o: ChunkPos) -> i64 {
        let dx = (self.x - o.x) as i64;
        let dz = (self.z - o.z) as i64;
        dx * dx + dz * dz
    }
    /// Région 32x32 chunks contenant ce chunk (persistance).
    #[inline]
    pub fn region(self) -> (i32, i32) {
        (self.x.div_euclid(32), self.z.div_euclid(32))
    }
    #[inline]
    pub fn offset(self, dx: i32, dz: i32) -> Self {
        Self::new(self.x + dx, self.z + dz)
    }
    /// Clé 64 bits stable.
    #[inline]
    pub fn as_u64(self) -> u64 {
        ((self.x as u32 as u64) << 32) | (self.z as u32 as u64)
    }
}

impl fmt::Display for ChunkPos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}, {}]", self.x, self.z)
    }
}

/// Position d'une section 16³.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SectionPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl SectionPos {
    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
    #[inline]
    pub const fn chunk(self) -> ChunkPos {
        ChunkPos::new(self.x, self.z)
    }
    #[inline]
    pub const fn min_block(self) -> BlockPos {
        BlockPos::new(self.x * 16, self.y * 16, self.z * 16)
    }
    #[inline]
    pub fn relative(self, dir: Direction) -> Self {
        let (dx, dy, dz) = dir.offset();
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_coordinates_use_euclidean_division() {
        let p = BlockPos::new(-1, 5, -16);
        assert_eq!(p.chunk(), ChunkPos::new(-1, -1));
        assert_eq!(p.local(), (15, 5, 0));
        let p = BlockPos::new(-17, -1, 15);
        assert_eq!(p.chunk(), ChunkPos::new(-2, 0));
        assert_eq!(p.section_y(), -1);
        assert_eq!(BlockPos::from_vec(DVec3::new(-0.5, 64.2, -0.0001)), BlockPos::new(-1, 64, -1));
        assert_eq!(ChunkPos::new(-1, -33).region(), (-1, -2));
    }
}
