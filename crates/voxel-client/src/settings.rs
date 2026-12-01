//! Options du joueur, persistées dans `options.json`.
use crate::render::RenderSettings;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub render_distance: u32,
    pub fov: f32,
    pub mouse_sensitivity: f32,
    pub invert_mouse: bool,
    pub gui_scale: u32,
    pub fullscreen: bool,
    pub vsync: bool,
    pub max_fps: u32,
    pub smooth_lighting: bool,
    pub fancy_graphics: bool,
    pub brightness: f32,
    pub clouds: bool,
    pub view_bobbing: bool,
    pub mipmap_levels: u32,
    pub entity_shadows: bool,
    pub master_volume: f32,
    pub music_volume: f32,
    pub sound_volumes: std::collections::BTreeMap<String, f32>,
    pub username: String,
    /// Raccourcis : action -> code de touche (nom winit, ex. "KeyW").
    pub keys: std::collections::BTreeMap<String, String>,
    pub language: String,
    pub show_debug: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            render_distance: 8,
            fov: 70.0,
            mouse_sensitivity: 0.5,
            invert_mouse: false,
            gui_scale: 0,
            fullscreen: false,
            vsync: true,
            max_fps: 120,
            smooth_lighting: true,
            fancy_graphics: true,
            brightness: 0.5,
            clouds: true,
            view_bobbing: true,
            mipmap_levels: 4,
            entity_shadows: true,
            master_volume: 1.0,
            music_volume: 1.0,
            sound_volumes: Default::default(),
            username: "Player".into(),
            keys: Default::default(),
            language: "fr_fr".into(),
            show_debug: false,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, path: &Path) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }
    pub fn render_settings(&self) -> RenderSettings {
        RenderSettings {
            render_distance: self.render_distance.clamp(2, 32),
            fov_degrees: self.fov.clamp(30.0, 110.0),
            smooth_lighting: self.smooth_lighting,
            fancy: self.fancy_graphics,
            brightness: self.brightness.clamp(0.0, 1.0),
            clouds: self.clouds,
            view_bobbing: self.view_bobbing,
            mipmap_levels: self.mipmap_levels.min(4),
            entity_shadows: self.entity_shadows,
        }
    }
}
