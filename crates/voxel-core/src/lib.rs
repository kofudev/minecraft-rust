//! voxel-core : contrats partagés du jeu (cible Minecraft Java 1.16.5).
//!
//! Conventions (CLAUDE.md) : 1 bloc = 1 m, Y vers le haut, colonnes 16x16,
//! Overworld Y=0..255, sections 16³, coordonnées négatives par division euclidienne.
//! Les identifiants numériques (BlockStateId, ItemId, BiomeId) sont ceux du registry
//! vanilla 1.16.5 (palette globale du protocole 754), chargés depuis minecraft-data.

pub mod aabb;
pub mod block_entity;
pub mod bytes;
pub mod chunk;
pub mod direction;
pub mod game;
pub mod item;
pub mod pos;
pub mod raycast;
pub mod registry;
pub mod world;

pub use glam;

pub use aabb::Aabb;
pub use block_entity::BlockEntity;
pub use chunk::{Chunk, NibbleArray, Section};
pub use direction::{Axis, Direction};
pub use game::{Difficulty, Dimension, GameMode, Hand};
pub use item::{Enchantment, ItemStack, ItemTag};
pub use pos::{BlockPos, ChunkPos, SectionPos};
pub use registry::{registry, BiomeId, BlockId, BlockStateId, EntityTypeId, ItemId, Registry};
pub use world::BlockGetter;

/// Version cible du contenu de jeu.
pub const GAME_VERSION: &str = "1.16.5";
/// DataVersion vanilla de 1.16.5 (référence pour un éventuel import/export Anvil).
pub const DATA_VERSION: i32 = 2586;
/// Hauteur du monde (Overworld et Nether 1.16.5).
pub const WORLD_HEIGHT: i32 = 256;
/// Niveau de la mer vanilla Overworld (surface de l'eau à y = 62).
pub const SEA_LEVEL: i32 = 63;
/// Ticks serveur par seconde.
pub const TICKS_PER_SECOND: u32 = 20;
