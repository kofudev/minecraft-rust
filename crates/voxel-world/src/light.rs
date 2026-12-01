//! Moteur de lumière (ciel + blocs, 0..15). IMPLÉMENTATION PROVISOIRE (ciel uniforme).
use voxel_core::{BlockPos, Chunk, ChunkPos, SectionPos};

/// Accès aux chunks chargés pour la propagation inter-chunks.
pub trait LightWorld {
    fn chunk(&self, pos: ChunkPos) -> Option<&Chunk>;
    fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk>;
    /// La dimension a-t-elle une lumière du ciel ?
    fn has_skylight(&self) -> bool {
        true
    }
}

/// Calcule la lumière initiale d'un chunk nouvellement généré/chargé et la propage vers
/// les voisins chargés. Renvoie les sections modifiées (à renvoyer aux clients).
pub fn light_new_chunk<W: LightWorld + ?Sized>(_world: &mut W, _pos: ChunkPos) -> Vec<SectionPos> {
    Vec::new()
}

/// Met à jour la lumière après le changement d'un bloc. Renvoie les sections modifiées.
pub fn update_block<W: LightWorld + ?Sized>(_world: &mut W, _pos: BlockPos) -> Vec<SectionPos> {
    Vec::new()
}
