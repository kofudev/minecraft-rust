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
    /// Son « stream » (musique, disques) : fichier lu à la demande au moment de jouer, `data` vide.
    pub file: Option<Arc<std::path::PathBuf>>,
}

impl SoundVariant {
    /// Données encodées : en mémoire, ou lues sur le disque pour un son en streaming (64 Mio au plus).
    pub fn bytes(&self) -> Option<Arc<Vec<u8>>> {
        if !self.data.is_empty() {
            return Some(self.data.clone());
        }
        let path = self.file.as_deref()?;
        let len = std::fs::metadata(path).ok()?.len();
        if len > 64 << 20 {
            return None;
        }
        std::fs::read(path).ok().map(Arc::new)
    }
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

/// Complète la bibliothèque avec des sons originaux synthétisés (WAV en mémoire) pour
/// chaque évènement 1.16.5 absent et couvert par [`crate::texgen::sfx::synth`].
/// Les évènements non couverts restent sans variante : silence explicite côté client.
pub fn fill_missing(lib: &mut SoundLibrary) {
    for event in crate::texgen::sfx::event_names() {
        if lib.events.get(&event).is_some_and(|v| !v.is_empty()) {
            continue;
        }
        let n = crate::texgen::sfx::variant_count(&event);
        let variants: Vec<SoundVariant> = (0..n)
            .filter_map(|i| crate::texgen::sfx::synth(&event, i))
            .map(|data| SoundVariant { data: Arc::new(data), volume: 1.0, pitch: 1.0, weight: 1, file: None })
            .collect();
        if !variants.is_empty() {
            lib.events.insert(event, variants);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bibliotheque_originale() {
        let mut lib = SoundLibrary::default();
        fill_missing(&mut lib);
        assert!(lib.variants("block.stone.step").len() >= 3);
        assert!(!lib.variants("entity.cow.ambient").is_empty());
        assert!(lib.variants("music.game").is_empty()); // pas de musique : silence explicite
        assert!(lib.events.len() > 300, "{}", lib.events.len());
        // Ne remplace pas un son existant (pack importé).
        let mut lib2 = SoundLibrary::default();
        let mine = SoundVariant { data: Arc::new(vec![1, 2, 3]), volume: 0.5, pitch: 1.0, weight: 1, file: None };
        lib2.events.insert("ui.button.click".into(), vec![mine]);
        fill_missing(&mut lib2);
        assert_eq!(lib2.variants("ui.button.click").len(), 1);
    }
}
