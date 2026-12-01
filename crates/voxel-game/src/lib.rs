//! voxel-game : simulation autoritaire partagée (serveur dédié et serveur intégré).
//!
//! CONTRAT client : `physics` est utilisé tel quel par le client pour prédire le
//! mouvement du joueur local (mêmes constantes que le serveur, qui valide).

pub mod block_info;
pub mod physics;
