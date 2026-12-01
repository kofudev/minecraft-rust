use serde::{Deserialize, Serialize};

/// Axe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        }
    }
    pub fn from_name(s: &str) -> Option<Axis> {
        match s {
            "x" => Some(Axis::X),
            "y" => Some(Axis::Y),
            "z" => Some(Axis::Z),
            _ => None,
        }
    }
}

/// Direction, dans l'ordre vanilla des « 3D data values » : down, up, north, south, west, east.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Direction {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Direction {
    pub const ALL: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];
    /// Ordre vanilla des directions horizontales par 2D data value (south, west, north, east).
    pub const HORIZONTAL: [Direction; 4] = [Direction::South, Direction::West, Direction::North, Direction::East];

    #[inline]
    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Direction::Down => (0, -1, 0),
            Direction::Up => (0, 1, 0),
            Direction::North => (0, 0, -1),
            Direction::South => (0, 0, 1),
            Direction::West => (-1, 0, 0),
            Direction::East => (1, 0, 0),
        }
    }
    #[inline]
    pub const fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }
    #[inline]
    pub const fn axis(self) -> Axis {
        match self {
            Direction::Down | Direction::Up => Axis::Y,
            Direction::North | Direction::South => Axis::Z,
            Direction::West | Direction::East => Axis::X,
        }
    }
    #[inline]
    pub const fn is_horizontal(self) -> bool {
        !matches!(self, Direction::Down | Direction::Up)
    }
    #[inline]
    pub const fn is_positive(self) -> bool {
        matches!(self, Direction::Up | Direction::South | Direction::East)
    }
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }
    pub fn from_index(i: usize) -> Direction {
        Self::ALL[i % 6]
    }
    pub const fn name(self) -> &'static str {
        match self {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::North => "north",
            Direction::South => "south",
            Direction::West => "west",
            Direction::East => "east",
        }
    }
    pub fn from_name(s: &str) -> Option<Direction> {
        Some(match s {
            "down" | "bottom" => Direction::Down,
            "up" | "top" => Direction::Up,
            "north" => Direction::North,
            "south" => Direction::South,
            "west" => Direction::West,
            "east" => Direction::East,
            _ => return None,
        })
    }
    /// Rotation horaire autour de Y (vue du dessus) : north -> east -> south -> west.
    pub const fn rotate_y_cw(self) -> Direction {
        match self {
            Direction::North => Direction::East,
            Direction::East => Direction::South,
            Direction::South => Direction::West,
            Direction::West => Direction::North,
            d => d,
        }
    }
    pub const fn rotate_y_ccw(self) -> Direction {
        match self {
            Direction::North => Direction::West,
            Direction::West => Direction::South,
            Direction::South => Direction::East,
            Direction::East => Direction::North,
            d => d,
        }
    }
    /// Direction horizontale correspondant au yaw vanilla (degrés ; 0 = sud, 90 = ouest).
    pub fn from_yaw(yaw: f32) -> Direction {
        let i = ((yaw / 90.0 + 0.5).floor() as i32).rem_euclid(4) as usize;
        Self::HORIZONTAL[i]
    }
    /// Yaw vanilla (degrés) d'une direction horizontale.
    pub fn to_yaw(self) -> f32 {
        match self {
            Direction::South => 0.0,
            Direction::West => 90.0,
            Direction::North => 180.0,
            Direction::East => 270.0,
            _ => 0.0,
        }
    }
    /// Direction principale la plus proche d'un vecteur.
    pub fn nearest(x: f64, y: f64, z: f64) -> Direction {
        let mut best = Direction::North;
        let mut best_dot = f64::MIN;
        for d in Self::ALL {
            let (dx, dy, dz) = d.offset();
            let dot = x * dx as f64 + y * dy as f64 + z * dz as f64;
            if dot > best_dot {
                best_dot = dot;
                best = d;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yaw_mapping_matches_vanilla() {
        assert_eq!(Direction::from_yaw(0.0), Direction::South);
        assert_eq!(Direction::from_yaw(90.0), Direction::West);
        assert_eq!(Direction::from_yaw(180.0), Direction::North);
        assert_eq!(Direction::from_yaw(-90.0), Direction::East);
        assert_eq!(Direction::from_yaw(359.0), Direction::South);
        for d in Direction::ALL {
            assert_eq!(d.opposite().opposite(), d);
        }
    }
}
