//! Audio (rodio 0.20) : sons d'interface, sons positionnels (atténuation linéaire vanilla,
//! panoramique gauche/droite), volumes par catégorie, musique. Silence explicite si aucun
//! périphérique de sortie (ex. Xvfb) : jamais de panique.
use crate::settings::Settings;
use glam::DVec3;
use rodio::Source;
use std::io::Cursor;
use std::sync::Arc;
use voxel_assets::{SoundLibrary, SoundVariant};
use voxel_net::SoundCategory;

/// Octets partagés lisibles par le décodeur rodio.
#[derive(Clone)]
struct Bytes(Arc<Vec<u8>>);
impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

struct Output {
    _stream: rodio::OutputStream,
    handle: rodio::OutputStreamHandle,
}

pub struct Audio {
    out: Option<Output>,
    lib: SoundLibrary,
    rng: u64,
    music: Option<rodio::Sink>,
    music_kind: &'static str,
    music_delay: u32,
    /// Volumes effectifs (maître × catégorie).
    volumes: [f32; 10],
    music_volume: f32,
    /// Nombre de sons joués (statistiques F3 / tests).
    pub played: u64,
}

pub fn category_key(c: SoundCategory) -> &'static str {
    match c {
        SoundCategory::Master => "master",
        SoundCategory::Music => "music",
        SoundCategory::Records => "record",
        SoundCategory::Weather => "weather",
        SoundCategory::Blocks => "block",
        SoundCategory::Hostile => "hostile",
        SoundCategory::Neutral => "neutral",
        SoundCategory::Players => "player",
        SoundCategory::Ambient => "ambient",
        SoundCategory::Voice => "voice",
    }
}

pub const CATEGORIES: [SoundCategory; 9] = [
    SoundCategory::Music,
    SoundCategory::Records,
    SoundCategory::Weather,
    SoundCategory::Blocks,
    SoundCategory::Hostile,
    SoundCategory::Neutral,
    SoundCategory::Players,
    SoundCategory::Ambient,
    SoundCategory::Voice,
];

/// Gain et panoramique d'une source (`SoundSystem` vanilla : atténuation linéaire sur
/// `max(volume,1)*16` blocs). Renvoie (gauche, droite).
pub fn spatial_gains(volume: f32, src: DVec3, listener: DVec3, listener_yaw: f32) -> (f32, f32) {
    let range = volume.max(1.0) as f64 * 16.0;
    let d = src - listener;
    let dist = d.length();
    let att = (1.0 - dist / range).clamp(0.0, 1.0) as f32;
    let gain = volume.min(1.0) * att;
    if dist < 1e-6 {
        return (gain, gain);
    }
    // Vecteur « droite » de l'auditeur (yaw vanilla : 0 = sud, 90 = ouest).
    let yaw = (listener_yaw as f64).to_radians();
    let right = DVec3::new(-yaw.cos(), 0.0, -yaw.sin());
    let pan = (d.normalize().dot(right)).clamp(-1.0, 1.0) as f32;
    // Loi de puissance constante normalisée : centre = gain plein, côté opposé = silence.
    let l = (((1.0 - pan) * 0.5).sqrt() * std::f32::consts::SQRT_2).min(1.0);
    let r = (((1.0 + pan) * 0.5).sqrt() * std::f32::consts::SQRT_2).min(1.0);
    (gain * l, gain * r)
}

impl Audio {
    pub fn new(lib: SoundLibrary, settings: &Settings) -> Audio {
        let out = match std::panic::catch_unwind(rodio::OutputStream::try_default) {
            Ok(Ok((s, h))) => {
                log::info!("audio : sortie par défaut ouverte");
                Some(Output { _stream: s, handle: h })
            }
            Ok(Err(e)) => {
                log::warn!("audio : aucun périphérique de sortie ({e}) — silence");
                None
            }
            Err(_) => {
                log::warn!("audio : initialisation impossible — silence");
                None
            }
        };
        let mut a = Audio {
            out,
            lib,
            rng: 0x2545_F491_4F6C_DD1D,
            music: None,
            music_kind: "",
            music_delay: 200,
            volumes: [1.0; 10],
            music_volume: 1.0,
            played: 0,
        };
        a.apply_settings(settings);
        a
    }

    pub fn has_output(&self) -> bool {
        self.out.is_some()
    }

    pub fn apply_settings(&mut self, s: &Settings) {
        for c in CATEGORIES {
            self.volumes[c as usize] = s.volume(category_key(c));
        }
        self.volumes[SoundCategory::Master as usize] = s.master_volume;
        self.music_volume = s.volume("music");
        if let Some(m) = &self.music {
            m.set_volume(self.music_volume);
        }
    }

    fn next_rand(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn pick(&mut self, event: &str) -> Option<SoundVariant> {
        let roll = self.next_rand();
        let vars = self.lib.variants(event);
        if vars.is_empty() {
            return None;
        }
        let total: u32 = vars.iter().map(|v| v.weight.max(1)).sum();
        let mut r = (roll % total as u64) as u32;
        for v in vars {
            let w = v.weight.max(1);
            if r < w {
                return Some(v.clone());
            }
            r -= w;
        }
        vars.first().cloned()
    }

    fn play_variant(&mut self, v: &SoundVariant, gains: (f32, f32), pitch: f32) {
        let Some(out) = &self.out else { return };
        let Some(Ok(dec)) = v.bytes().map(|b| rodio::Decoder::new(Cursor::new(Bytes(b)))) else {
            return;
        };
        let speed = (pitch * v.pitch).clamp(0.5, 2.0);
        let src =
            rodio::source::ChannelVolume::new(dec.convert_samples::<f32>().speed(speed), vec![gains.0 * v.volume, gains.1 * v.volume]);
        if out.handle.play_raw(src).is_ok() {
            self.played += 1;
        }
    }

    /// Son d'interface (non positionnel), catégorie maître (`PositionedSoundInstance.master`).
    pub fn play_ui(&mut self, event: &str, pitch: f32) {
        let vol = 0.25 * self.volumes[SoundCategory::Master as usize];
        if let Some(v) = self.pick(event) {
            self.play_variant(&v, (vol, vol), pitch);
        }
    }

    /// Son positionnel.
    #[allow(clippy::too_many_arguments)]
    pub fn play_at(
        &mut self,
        event: &str,
        pos: DVec3,
        volume: f32,
        pitch: f32,
        category: SoundCategory,
        listener: DVec3,
        listener_yaw: f32,
    ) {
        let cat = self.volumes[category as usize];
        if cat <= 0.0 || self.out.is_none() {
            return;
        }
        let (l, r) = spatial_gains(volume, pos, listener, listener_yaw);
        if l + r <= 0.001 {
            return;
        }
        if let Some(v) = self.pick(event) {
            self.play_variant(&v, (l * cat, r * cat), pitch);
        }
    }

    /// Musique de fond (`MusicTracker`) : « music.menu » au menu, « music.game » en jeu, si le
    /// pack en fournit, avec un délai aléatoire entre deux morceaux.
    pub fn tick_music(&mut self, in_game: bool) {
        let kind = if in_game { "music.game" } else { "music.menu" };
        if self.out.is_none() || self.lib.variants(kind).is_empty() {
            return;
        }
        let playing = self.music.as_ref().map(|s| !s.empty()).unwrap_or(false);
        if playing && self.music_kind != kind {
            if let Some(m) = self.music.take() {
                m.stop();
            }
            self.music_delay = 100;
            return;
        }
        if playing {
            return;
        }
        if self.music_delay > 0 {
            self.music_delay -= 1;
            return;
        }
        let Some(v) = self.pick(kind) else { return };
        let Some(out) = &self.out else { return };
        if let (Ok(sink), Some(Ok(dec))) =
            (rodio::Sink::try_new(&out.handle), v.bytes().map(|b| rodio::Decoder::new(Cursor::new(Bytes(b)))))
        {
            sink.set_volume(self.music_volume * v.volume);
            sink.append(dec);
            self.music = Some(sink);
            self.music_kind = kind;
            // Délai vanilla : 12000-24000 ticks en jeu, 20-600 au menu.
            self.music_delay = if in_game { 12000 + (self.next_rand() % 12000) as u32 } else { 20 + (self.next_rand() % 580) as u32 };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_attenuation_and_panning() {
        let l = DVec3::ZERO;
        let (a, b) = spatial_gains(1.0, DVec3::ZERO, l, 0.0);
        assert!((a - 1.0).abs() < 1e-5 && (b - 1.0).abs() < 1e-5);
        // À 8 blocs d'un son de volume 1 : moitié (portée 16).
        let (a, b) = spatial_gains(1.0, DVec3::new(0.0, 8.0, 0.0), l, 0.0);
        assert!((a - 0.5).abs() < 0.01 && (b - 0.5).abs() < 0.01, "{a} {b}");
        assert_eq!(spatial_gains(1.0, DVec3::new(0.0, 0.0, 17.0), l, 0.0), (0.0, 0.0));
        // Volume 4 : portée 64 blocs.
        assert!(spatial_gains(4.0, DVec3::new(0.0, 0.0, 32.0), l, 0.0).0 > 0.3);
        // Regard vers le sud (yaw 0) : l'est (+X) est à gauche, l'ouest (-X) à droite.
        let (left, right) = spatial_gains(1.0, DVec3::new(-4.0, 0.0, 0.0), l, 0.0);
        assert!(right > left, "ouest à droite en regardant le sud");
        let (left, right) = spatial_gains(1.0, DVec3::new(4.0, 0.0, 0.0), l, 0.0);
        assert!(left > right);
    }

    #[test]
    fn silent_without_device_never_panics() {
        let mut a = Audio::new(SoundLibrary::default(), &Settings::default());
        a.play_ui("ui.button.click", 1.0);
        a.play_at("block.stone.step", DVec3::ONE, 1.0, 1.0, SoundCategory::Blocks, DVec3::ZERO, 0.0);
        a.tick_music(false);
    }
}
