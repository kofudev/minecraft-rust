use crate::direction::{Axis, Direction};
use glam::DVec3;
use serde::{Deserialize, Serialize};

const EPS: f64 = 1.0e-7;

/// Boîte englobante alignée sur les axes, en f64 (simulation).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: DVec3,
    pub max: DVec3,
}

impl Aabb {
    pub const UNIT: Aabb = Aabb { min: DVec3::ZERO, max: DVec3::ONE };

    #[inline]
    pub fn new(min: DVec3, max: DVec3) -> Self {
        Self { min: min.min(max), max: min.max(max) }
    }
    #[inline]
    pub fn from_coords(x1: f64, y1: f64, z1: f64, x2: f64, y2: f64, z2: f64) -> Self {
        Self::new(DVec3::new(x1, y1, z1), DVec3::new(x2, y2, z2))
    }
    /// Boîte d'une entité centrée en XZ sur `pos` (pieds en `pos.y`).
    #[inline]
    pub fn for_entity(pos: DVec3, width: f64, height: f64) -> Self {
        let hw = width / 2.0;
        Self::from_coords(pos.x - hw, pos.y, pos.z - hw, pos.x + hw, pos.y + height, pos.z + hw)
    }
    #[inline]
    pub fn offset(&self, d: DVec3) -> Self {
        Self { min: self.min + d, max: self.max + d }
    }
    #[inline]
    pub fn inflate(&self, x: f64, y: f64, z: f64) -> Self {
        Self::new(self.min - DVec3::new(x, y, z), self.max + DVec3::new(x, y, z))
    }
    /// Étend la boîte dans la direction du mouvement (expandTowards vanilla).
    pub fn expand_towards(&self, d: DVec3) -> Self {
        let mut min = self.min;
        let mut max = self.max;
        if d.x < 0.0 {
            min.x += d.x
        } else {
            max.x += d.x
        }
        if d.y < 0.0 {
            min.y += d.y
        } else {
            max.y += d.y
        }
        if d.z < 0.0 {
            min.z += d.z
        } else {
            max.z += d.z
        }
        Self { min, max }
    }
    #[inline]
    pub fn intersects(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x
            && self.max.x > o.min.x
            && self.min.y < o.max.y
            && self.max.y > o.min.y
            && self.min.z < o.max.z
            && self.max.z > o.min.z
    }
    #[inline]
    pub fn contains(&self, p: DVec3) -> bool {
        p.x >= self.min.x && p.x < self.max.x && p.y >= self.min.y && p.y < self.max.y && p.z >= self.min.z && p.z < self.max.z
    }
    #[inline]
    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }
    #[inline]
    pub fn size(&self) -> DVec3 {
        self.max - self.min
    }
    pub fn union(&self, o: &Aabb) -> Aabb {
        Aabb { min: self.min.min(o.min), max: self.max.max(o.max) }
    }
    /// Distance maximale `d` que `self` peut parcourir sur `axis` avant de toucher `other`
    /// (équivalent de VoxelShape.collide / calculateXOffset vanilla).
    pub fn clip_axis(&self, other: &Aabb, axis: Axis, mut d: f64) -> f64 {
        let (a0, a1, b0, b1, c0, c1) = match axis {
            Axis::X => (other.min.y, other.max.y, self.min.y, self.max.y, (other.min.z, other.max.z), (self.min.z, self.max.z)),
            Axis::Y => (other.min.x, other.max.x, self.min.x, self.max.x, (other.min.z, other.max.z), (self.min.z, self.max.z)),
            Axis::Z => (other.min.x, other.max.x, self.min.x, self.max.x, (other.min.y, other.max.y), (self.min.y, self.max.y)),
        };
        // Recouvrement sur les deux autres axes requis.
        if !(a1 > b0 + EPS && a0 < b1 - EPS) {
            return d;
        }
        if !(c0.1 > c1.0 + EPS && c0.0 < c1.1 - EPS) {
            return d;
        }
        let (smin, smax, omin, omax) = match axis {
            Axis::X => (self.min.x, self.max.x, other.min.x, other.max.x),
            Axis::Y => (self.min.y, self.max.y, other.min.y, other.max.y),
            Axis::Z => (self.min.z, self.max.z, other.min.z, other.max.z),
        };
        if d > 0.0 && omin >= smax - EPS {
            let max_move = omin - smax;
            if max_move < d {
                d = max_move.max(0.0);
            }
        } else if d < 0.0 && omax <= smin + EPS {
            let max_move = omax - smin;
            if max_move > d {
                d = max_move.min(0.0);
            }
        }
        d
    }
    /// Intersection d'un segment avec la boîte : renvoie (t ∈ [0,1], face d'entrée).
    pub fn clip_segment(&self, from: DVec3, to: DVec3) -> Option<(f64, Direction)> {
        let d = to - from;
        let mut t_enter = f64::NEG_INFINITY;
        let mut t_exit = f64::INFINITY;
        let mut face = Direction::Up;
        let axes = [
            (from.x, d.x, self.min.x, self.max.x, Direction::West, Direction::East),
            (from.y, d.y, self.min.y, self.max.y, Direction::Down, Direction::Up),
            (from.z, d.z, self.min.z, self.max.z, Direction::North, Direction::South),
        ];
        for (o, dd, lo, hi, neg_face, pos_face) in axes {
            if dd.abs() < 1e-12 {
                if o < lo || o > hi {
                    return None;
                }
                continue;
            }
            let (t0, t1, f) = if dd > 0.0 { ((lo - o) / dd, (hi - o) / dd, neg_face) } else { ((hi - o) / dd, (lo - o) / dd, pos_face) };
            if t0 > t_enter {
                t_enter = t0;
                face = f;
            }
            t_exit = t_exit.min(t1);
        }
        if t_enter > t_exit || t_exit < 0.0 || t_enter > 1.0 {
            return None;
        }
        Some((t_enter.max(0.0), face))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_axis_stops_at_wall() {
        let player = Aabb::from_coords(0.2, 0.0, 0.2, 0.8, 1.8, 0.8);
        let wall = Aabb::from_coords(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
        let d = player.clip_axis(&wall, Axis::X, 0.5);
        assert!((d - 0.2).abs() < 1e-9);
        let floor = Aabb::from_coords(0.0, -1.0, 0.0, 1.0, 0.0, 1.0);
        assert!((player.clip_axis(&floor, Axis::Y, -0.5)).abs() < 1e-9);
    }
    #[test]
    fn segment_hits_top_face() {
        let b = Aabb::UNIT;
        let (t, f) = b.clip_segment(DVec3::new(0.5, 2.0, 0.5), DVec3::new(0.5, 0.0, 0.5)).unwrap();
        assert!((t - 0.5).abs() < 1e-9);
        assert_eq!(f, Direction::Up);
        let (_, f) = b.clip_segment(DVec3::new(-1.0, 0.5, 0.5), DVec3::new(2.0, 0.5, 0.5)).unwrap();
        assert_eq!(f, Direction::West);
        assert!(b.clip_segment(DVec3::new(-1.0, 2.0, 0.5), DVec3::new(2.0, 2.0, 0.5)).is_none());
    }
}
