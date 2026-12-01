//! voxel-world : génération procédurale (Overworld/Nether/End, algorithmes vanilla 1.16.5)
//! et moteur de lumière.
//!
//! CONTRAT :
//! - `ChunkGenerator::generate(pos)` est **pur et déterministe** : même graine + même position
//!   => même chunk, indépendamment de l'ordre de génération. Les structures qui débordent
//!   (arbres...) sont reconstruites depuis les chunks voisins (graine dérivée des coordonnées,
//!   `setDecorationSeed` vanilla) et seuls les blocs tombant dans le chunk courant sont écrits.
//! - Le chunk rendu est au statut `Features` ; la lumière est calculée ensuite par `light`.
//! - `light` opère sur un ensemble de chunks chargés via le trait `LightWorld`.
//! - `features::place_tree` / `place_huge_mushroom` : pousses d'arbres côté gameplay.

pub mod biome;
pub mod blocks;
pub mod carver;
pub mod features;
pub mod gen;
pub mod layers;
pub mod light;
pub mod noise;
pub mod rng;
pub mod structures;
pub mod surface;
pub mod terrain;

pub use features::{place_huge_mushroom, place_tree, TreeKind, TreeWorld};
pub use gen::{generator_for, ChunkGenerator, WorldGen};
pub use light::{light_new_chunk, update_block, LightWorld};
pub use rng::JavaRandom;
