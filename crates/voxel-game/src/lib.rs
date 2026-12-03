//! voxel-game : simulation autoritaire partagée (serveur dédié et serveur intégré).
//!
//! CONTRAT client : `physics` est utilisé tel quel par le client pour prédire le
//! mouvement du joueur local (mêmes constantes que le serveur, qui valide). `items`
//! fournit le temps de minage (`break_progress_per_tick`) pour l'animation de casse.

pub mod ai;
pub mod anvil;
pub mod block_info;
pub mod blocks;
pub mod brewing;
pub mod crafting;
pub mod enchanting;
pub mod end;
pub mod entity;
pub mod explosion;
pub mod fire;
pub mod fluid;
pub mod growth;
pub mod inventory;
pub mod items;
pub mod level;
pub mod loot;
pub mod mob;
pub mod physics;
pub mod player;
pub mod portal;
pub mod potion;
pub mod projectile;
pub mod ranged;
pub mod redstone;
pub mod rng;
pub mod smelting;
pub mod spawn;
pub mod throwable;
pub mod workstation;

pub use level::{Broadcast, GameRules, Level};
