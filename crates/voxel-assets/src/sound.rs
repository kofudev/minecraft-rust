//! Bibliothèque de sons par évènement vanilla ("block.stone.break", "entity.pig.ambient"...).
use rustc_hash::FxHashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct SoundVariant {
    /// Fichier encodé (OGG Vorbis ou WAV) décodé par le client.
    pub data: Arc<Vec<u8>>,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
}

#[derive(Clone, Debug, Default)]
pub struct SoundLibrary {
    pub events: FxHashMap<String, Vec<SoundVariant>>,
}

impl SoundLibrary {
    pub fn variants(&self, event: &str) -> &[SoundVariant] {
        self.events.get(event).map(|v| v.as_slice()).unwrap_or(&[])
    }
}
