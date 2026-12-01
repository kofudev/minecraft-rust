//! Physique du joueur et des entités (constantes vanilla 1.16.5). IMPLÉMENTATION PROVISOIRE.
use glam::DVec3;
use voxel_core::{Aabb, BlockGetter};

/// Entrées de mouvement d'un tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    /// -1..1 (avant positif).
    pub forward: f32,
    /// -1..1 (gauche positif, comme vanilla moveStrafing).
    pub strafe: f32,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

/// Capacités (mode de jeu).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Abilities {
    pub may_fly: bool,
    pub flying: bool,
    pub fly_speed: f32,
    pub walk_speed: f32,
}

impl Default for Abilities {
    fn default() -> Self {
        Self { may_fly: false, flying: false, fly_speed: 0.05, walk_speed: 0.1 }
    }
}

/// État physique d'un joueur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerBody {
    /// Position des pieds.
    pub pos: DVec3,
    pub vel: DVec3,
    /// Degrés vanilla (0 = sud).
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub in_water: bool,
    pub in_lava: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    /// Distance de chute accumulée (dégâts côté serveur).
    pub fall_distance: f32,
}

impl PlayerBody {
    pub const WIDTH: f64 = 0.6;
    pub const HEIGHT: f64 = 1.8;
    pub const SNEAK_HEIGHT: f64 = 1.5;
    pub const EYE_HEIGHT: f64 = 1.62;
    pub const SNEAK_EYE_HEIGHT: f64 = 1.27;

    pub fn new(pos: DVec3) -> Self {
        Self {
            pos,
            vel: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            horizontal_collision: false,
            in_water: false,
            in_lava: false,
            sneaking: false,
            sprinting: false,
            fall_distance: 0.0,
        }
    }
    pub fn aabb(&self) -> Aabb {
        Aabb::for_entity(self.pos, Self::WIDTH, if self.sneaking { Self::SNEAK_HEIGHT } else { Self::HEIGHT })
    }
    pub fn eye_height(&self) -> f64 {
        if self.sneaking {
            Self::SNEAK_EYE_HEIGHT
        } else {
            Self::EYE_HEIGHT
        }
    }
    pub fn eye_pos(&self) -> DVec3 {
        self.pos + DVec3::new(0.0, self.eye_height(), 0.0)
    }
}

/// Avance la simulation du joueur d'un tick (50 ms).
pub fn tick_player<W: BlockGetter + ?Sized>(_world: &W, body: &mut PlayerBody, _input: &MoveInput, _abilities: &mut Abilities) {
    body.on_ground = true;
}
