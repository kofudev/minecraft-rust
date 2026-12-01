//! Mobs (base) : type, santé, taille. L'IA et l'apparition naturelle sont ajoutées par étapes ;
//! tant qu'un comportement n'est pas implémenté, aucun mob de ce type n'est créé.
use crate::entity::Entity;
use crate::level::Level;
use crate::physics::move_aabb;
use glam::DVec3;
use voxel_net::EntityMeta;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MobKind {
    Pig,
    Cow,
    Sheep,
    Chicken,
    Zombie,
    Skeleton,
    Creeper,
    Spider,
}

impl MobKind {
    pub fn type_name(self) -> &'static str {
        match self {
            MobKind::Pig => "pig",
            MobKind::Cow => "cow",
            MobKind::Sheep => "sheep",
            MobKind::Chicken => "chicken",
            MobKind::Zombie => "zombie",
            MobKind::Skeleton => "skeleton",
            MobKind::Creeper => "creeper",
            MobKind::Spider => "spider",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Mob {
    pub kind: MobKind,
    pub health: f32,
    pub max_health: f32,
    pub hurt_time: u32,
    pub last_attacker: Option<voxel_net::EntityId>,
}

impl Mob {
    pub fn size(&self) -> (f64, f64) {
        let r = voxel_core::registry();
        r.entity_by_name(self.kind.type_name()).map(|e| (e.width as f64, e.height as f64)).unwrap_or((0.6, 1.8))
    }
    pub fn meta(&self) -> EntityMeta {
        EntityMeta { health: self.health, max_health: self.max_health, ..Default::default() }
    }
}

/// Tick d'un mob : gravité et collisions (IA ajoutée dans `ai`).
pub fn tick_mob(level: &mut Level, e: &mut Entity) {
    if let crate::entity::EntityData::Mob(m) = &mut e.data {
        m.hurt_time = m.hurt_time.saturating_sub(1);
    }
    e.vel.y -= 0.08;
    let o = move_aabb(level, &e.aabb(), e.vel, crate::physics::STEP_HEIGHT, e.on_ground);
    e.pos += o.moved;
    e.on_ground = o.on_ground;
    if o.vertical_collision {
        e.vel.y = 0.0;
    }
    let f = if e.on_ground { 0.546 } else { 0.91 };
    e.vel = DVec3::new(e.vel.x * f, e.vel.y * 0.98, e.vel.z * f);
}

/// Mob retiré du monde (mort) : rien de plus pour l'instant.
pub fn on_mob_removed(_level: &mut Level, _e: &Entity, _m: &Mob) {}
