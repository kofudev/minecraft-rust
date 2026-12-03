//! L'End 1.16.5 côté simulation : dragon de l'Ender (`EnderDragonEntity`, parties, `PhaseManager`),
//! cristaux (`EnderCrystalEntity`), boules de feu et nuages de souffle (`DragonFireballEntity`,
//! `AreaEffectCloudEntity`), gestionnaire du combat (`DragonFightManager` : portail de sortie, œuf,
//! passerelles, barre de boss), passerelles (`EndGatewayTileEntity`) et fruit de chorus.
//!
//! CONTRAT réseau (méta d'entité réutilisée, documentée ici) :
//! - `ender_dragon` : `health`/`max_health`, `variant` = identifiant de phase (`PhaseType.getId`),
//!   `flags` = identifiant réseau du cristal qui le soigne (0 = aucun).
//! - `ender_dragon_part:<nom>` : boîte de visée d'une partie (taille par `part_size`), non dessinée.
//! - `end_crystal` : `variant` bit 0 = socle visible (`ShowBottom`).
//! - `area_effect_cloud` : `health` = rayon, `variant` = couleur RVB des particules, `flags` bit 0 = en attente.
pub mod crystal;
pub mod dragon;
pub mod fight;
pub mod gateway;
pub mod phase;

use crate::entity::{Entity, EntityData};
use crate::level::Level;
use crate::mob::Src;
use glam::DVec3;
use rustc_hash::FxHashMap;
use voxel_net::{EntityId, EntityKind, EntityMeta};

pub use crystal::{Cloud, Crystal, DragonFireball};
pub use dragon::Dragon;

/// Entités propres à l'End (une seule variante d'`EntityData`).
#[derive(Clone, Debug)]
pub enum EndEntity {
    Dragon(Box<Dragon>),
    /// Partie du dragon (`EnderDragonPartEntity`) : boîte de visée/collision, positionnée par le dragon.
    Part {
        owner: EntityId,
        index: u8,
    },
    Crystal(Crystal),
    Fireball(DragonFireball),
    Cloud(Box<Cloud>),
}

/// Parties du dragon dans l'ordre vanilla : tête, cou, corps, queue ×3, aile droite, aile gauche.
pub const PART_NAMES: [&str; 8] = ["head", "neck", "body", "tail", "tail", "tail", "wing", "wing"];
/// (largeur, hauteur) de chaque partie (`EnderDragonEntity` : `new EnderDragonPartEntity(this, "head", 1.0F, 1.0F)`...).
pub const PART_SIZES: [(f64, f64); 8] = [(1.0, 1.0), (3.0, 3.0), (5.0, 3.0), (2.0, 2.0), (2.0, 2.0), (2.0, 2.0), (4.0, 2.0), (4.0, 2.0)];

/// Taille de visée d'une entité de l'End d'après son nom réseau (client) ; `None` si autre entité.
/// Le dragon lui-même n'est pas visable (`canBeCollidedWith` faux) : taille nulle.
pub fn part_size(type_name: &str) -> Option<(f64, f64)> {
    let t = type_name.strip_prefix("minecraft:").unwrap_or(type_name);
    if t == "ender_dragon" {
        return Some((0.0, 0.0));
    }
    let n = t.strip_prefix("ender_dragon_part:")?;
    PART_NAMES.iter().position(|p| *p == n).map(|i| PART_SIZES[i])
}

impl EndEntity {
    pub fn size(&self) -> (f64, f64) {
        match self {
            EndEntity::Dragon(_) => (16.0, 8.0),
            EndEntity::Part { index, .. } => PART_SIZES[(*index as usize).min(7)],
            EndEntity::Crystal(_) => (2.0, 2.0),
            EndEntity::Fireball(_) => (1.0, 1.0),
            EndEntity::Cloud(c) => (c.radius as f64 * 2.0, 0.5),
        }
    }
    pub fn type_name(&self) -> String {
        match self {
            EndEntity::Dragon(_) => "ender_dragon".into(),
            EndEntity::Part { index, .. } => format!("ender_dragon_part:{}", PART_NAMES[(*index as usize).min(7)]),
            EndEntity::Crystal(_) => "end_crystal".into(),
            EndEntity::Fireball(_) => "dragon_fireball".into(),
            EndEntity::Cloud(_) => "area_effect_cloud".into(),
        }
    }
    pub fn meta(&self) -> EntityMeta {
        match self {
            EndEntity::Dragon(d) => d.meta(),
            EndEntity::Crystal(c) => EntityMeta { variant: c.show_bottom as u32, ..Default::default() },
            EndEntity::Cloud(c) => c.meta(),
            _ => EntityMeta::default(),
        }
    }
    pub fn spawn_kind(&self) -> (EntityKind, EntityMeta) {
        (EntityKind::Typed { type_name: self.type_name() }, self.meta())
    }
    /// Portée de suivi réseau (`EntityType.trackingRange` × 16).
    pub fn tracking_range(&self) -> f64 {
        match self {
            EndEntity::Dragon(_) | EndEntity::Part { .. } => 160.0,
            EndEntity::Crystal(_) => 256.0,
            EndEntity::Fireball(_) => 64.0,
            EndEntity::Cloud(_) => 160.0,
        }
    }
}

/// Tick d'une entité de l'End (sortie de la carte, comme les mobs).
pub fn tick(level: &mut Level, e: &mut Entity, others: &mut FxHashMap<EntityId, Entity>) {
    let EntityData::End(mut x) = std::mem::replace(&mut e.data, EntityData::XpOrb { value: 0, age: 0 }) else { return };
    match &mut x {
        EndEntity::Dragon(d) => dragon::tick(level, e, d, others),
        // Positionnées par le dragon ; orphelines (dragon disparu) : retirées.
        EndEntity::Part { owner, .. } => {
            if !others.get(owner).map(|o| matches!(&o.data, EntityData::End(EndEntity::Dragon(_)))).unwrap_or(false) {
                e.removed = true;
            }
        }
        EndEntity::Crystal(c) => crystal::tick_crystal(level, e, c),
        EndEntity::Fireball(f) => crystal::tick_fireball(level, e, f, others),
        EndEntity::Cloud(c) => crystal::tick_cloud(level, e, c, others),
    }
    e.data = EntityData::End(x);
}

/// Dégâts infligés à l'entité `id` de `map` (attaque, flèche, explosion). Renvoie vrai si l'entité
/// a « encaissé » le coup (`attackEntityFrom`). Peut provoquer des explosions (cristaux).
pub fn hurt(level: &mut Level, map: &mut FxHashMap<EntityId, Entity>, id: EntityId, amount: f32, src: Src) -> bool {
    let Some(e) = map.get(&id) else { return false };
    let EntityData::End(x) = &e.data else { return false };
    match x {
        EndEntity::Part { owner, index } => {
            let (owner, index) = (*owner, *index);
            dragon::hurt_part(level, map, owner, index, amount, src)
        }
        EndEntity::Crystal(_) => crystal::hurt_crystal(level, map, id, src),
        // Le dragon lui-même n'encaisse rien (hors épines) ; boules de feu et nuages : invulnérables.
        _ => false,
    }
}

/// Attaque d'un joueur au corps à corps sur l'entité de l'End `id` (hors tick des entités).
pub fn player_attack(level: &mut Level, id: EntityId, amount: f32, player: EntityId, player_pos: DVec3) -> bool {
    let mut map = std::mem::take(&mut level.entities.map);
    let r = hurt(level, &mut map, id, amount, Src::Player { id: player, pos: player_pos, looting: 0 });
    let spawned = std::mem::take(&mut level.entities.map);
    map.extend(spawned);
    let dead: Vec<EntityId> = map.iter().filter(|(_, e)| e.removed).map(|(id, _)| *id).collect();
    for d in dead {
        map.remove(&d);
        level.entities.removed.push(d);
    }
    level.entities.map = map;
    r
}

/// Vrai si l'entité est une entité de l'End qui peut être frappée (parties du dragon, cristaux).
pub fn is_attackable(e: &Entity) -> bool {
    matches!(&e.data, EntityData::End(EndEntity::Part { .. } | EndEntity::Crystal(_)))
}

/// Fait apparaître une entité de l'End par commande (`/summon`). Renvoie son identifiant.
pub fn summon(level: &mut Level, name: &str, pos: DVec3) -> Option<EntityId> {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "end_crystal" => Some(crystal::spawn_crystal(level, pos, true)),
        "ender_dragon" => {
            let yaw = level.rng.next_f32() * 360.0;
            // Dragon invoqué : phase HOVER du constructeur (vol stationnaire), hors combat.
            Some(dragon::spawn_dragon(level, pos, yaw, phase::PhaseType::Hover))
        }
        _ => None,
    }
}

/// `/kill @e[type=ender_dragon]` : `EnderDragonEntity.onKillCommand` (retrait immédiat puis
/// `processDragonDeath` : portail, passerelle, œuf ; sans animation ni XP). Renvoie le nombre tué.
pub fn kill_dragons(level: &mut Level) -> usize {
    let ds: Vec<(EntityId, u64)> = level
        .entities
        .map
        .iter()
        .filter_map(|(id, e)| match &e.data {
            EntityData::End(EndEntity::Dragon(d)) if !e.removed => Some((*id, d.uuid)),
            _ => None,
        })
        .collect();
    for (id, uuid) in &ds {
        if let Some(e) = level.entities.map.get_mut(id) {
            e.removed = true;
        }
        if let Some(mut f) = level.end_fight.take() {
            f.dragon_update(*uuid, 0.0);
            f.process_dragon_death(level, *uuid);
            level.end_fight = Some(f);
        }
    }
    ds.len()
}

/// Données sauvegardées propres à l'End (champ `end` de `SavedEntity`).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SavedEnd {
    pub health: f32,
    /// Phase (`DragonPhase`).
    pub phase: i32,
    /// Ticks de mort (`DragonDeathTime`).
    pub death_ticks: i32,
    /// Identifiant persistant du dragon (équivalent de l'UUID vanilla).
    pub uuid: u64,
    /// Cristal : socle visible, cible du rayon.
    pub show_bottom: bool,
    pub beam_target: Option<[i32; 3]>,
}

/// Sérialisation d'une entité de l'End (`None` : non sauvegardée).
pub fn save(x: &EndEntity) -> Option<(String, SavedEnd)> {
    match x {
        EndEntity::Dragon(d) => Some((
            "ender_dragon".into(),
            SavedEnd { health: d.health, phase: d.phase.id(), death_ticks: d.death_ticks, uuid: d.uuid, ..Default::default() },
        )),
        EndEntity::Crystal(c) => Some((
            "end_crystal".into(),
            SavedEnd { show_bottom: c.show_bottom, beam_target: c.beam_target.map(|p| [p.x, p.y, p.z]), ..Default::default() },
        )),
        // Parties recréées par le dragon ; projectiles et nuages éphémères.
        _ => None,
    }
}

/// Recrée une entité de l'End sauvegardée (données validées). Le dragon recrée ses parties.
pub fn load(level: &mut Level, kind: &str, s: Option<SavedEnd>, pos: DVec3, yaw: f32) -> Option<EntityId> {
    let s = s.unwrap_or_default();
    match kind {
        "end_crystal" => {
            let id = crystal::spawn_crystal(level, pos, s.show_bottom);
            if let Some(EntityData::End(EndEntity::Crystal(c))) = level.entities.map.get_mut(&id).map(|e| &mut e.data) {
                c.beam_target = s.beam_target.map(|p| voxel_core::BlockPos::new(p[0], p[1].clamp(-64, 320), p[2]));
            }
            Some(id)
        }
        "ender_dragon" => {
            let phase = phase::PhaseType::from_id(s.phase).unwrap_or(phase::PhaseType::HoldingPattern);
            let id = dragon::spawn_dragon(level, pos, yaw, phase);
            if let Some(EntityData::End(EndEntity::Dragon(d))) = level.entities.map.get_mut(&id).map(|e| &mut e.data) {
                if s.health.is_finite() && s.health > 0.0 {
                    d.health = s.health.min(dragon::MAX_HEALTH);
                } else if s.death_ticks > 0 {
                    d.health = 0.0;
                }
                d.death_ticks = s.death_ticks.clamp(0, 200);
                if s.uuid != 0 {
                    d.uuid = s.uuid;
                }
            }
            Some(id)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
