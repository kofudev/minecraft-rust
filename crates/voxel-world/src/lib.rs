//! voxel-world : génération procédurale et lumière.
//!
//! CONTRAT :
//! - `ChunkGenerator::generate(pos)` est **pur et déterministe** : même graine + même position
//!   => même chunk, indépendamment de l'ordre de génération. Les structures qui débordent
//!   (arbres...) sont reconstruites depuis les chunks voisins (graine dérivée des coordonnées)
//!   et seuls les blocs tombant dans le chunk courant sont écrits.
//! - Le chunk rendu est au statut `Features` ; la lumière est calculée ensuite par `light`.
//! - `light` opère sur un ensemble de chunks chargés via le trait `LightWorld`.

pub mod gen;
pub mod light;

pub use gen::{generator_for, ChunkGenerator};
pub use light::LightWorld;
