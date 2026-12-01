//! Rendu 3D du monde (chunks, ciel, entités, particules, objet en main).
//!
//! CONTRAT app/gameplay -> rendu : chaque frame, l'app appelle `prepare` puis `render`
//! avec une `RenderView` décrivant la caméra et l'état visible. Le rendu ne modifie
//! jamais la simulation.
use crate::gfx::Gfx;
use crate::game::world::ClientWorld;
use glam::DVec3;
use voxel_assets::Assets;
use voxel_core::{BlockPos, Dimension, ItemStack};

/// Paramètres graphiques (issus des options du joueur).
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSettings {
    /// Distance de rendu en chunks (2..32).
    pub render_distance: u32,
    pub fov_degrees: f32,
    /// Lumière lisse (smooth lighting / AO).
    pub smooth_lighting: bool,
    /// Graphismes « Fancy » (feuilles transparentes, nuages 3D) vs « Fast ».
    pub fancy: bool,
    /// Luminosité (gamma) 0..1 (« Moody » .. « Bright »).
    pub brightness: f32,
    pub clouds: bool,
    /// Balancement de la vue en marchant.
    pub view_bobbing: bool,
    /// Niveaux de mipmap 0..4.
    pub mipmap_levels: u32,
    pub entity_shadows: bool,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self { render_distance: 8, fov_degrees: 70.0, smooth_lighting: true, fancy: true, brightness: 0.5, clouds: true, view_bobbing: true, mipmap_levels: 4, entity_shadows: true }
    }
}

/// Vue à rendre pour une frame.
#[derive(Clone, Debug)]
pub struct RenderView {
    /// Position de l'œil (interpolée).
    pub eye: DVec3,
    /// Degrés vanilla (yaw 0 = sud, pitch positif = vers le bas).
    pub yaw: f32,
    pub pitch: f32,
    /// Fraction du tick courant [0,1] pour interpoler entités et animations.
    pub partial_tick: f32,
    pub dimension: Dimension,
    /// L'œil est dans l'eau / la lave (brouillard, teinte).
    pub eye_in_water: bool,
    pub eye_in_lava: bool,
    /// Bloc visé (contour noir) et progression de casse locale (0..9).
    pub target: Option<BlockPos>,
    pub breaking: Option<(BlockPos, u8)>,
    /// Objet tenu en main principale (rendu à la première personne) et animation de coup.
    pub held_item: ItemStack,
    pub swing_progress: f32,
    /// Balancement de marche (view bobbing) : distance parcourue et amplitude.
    pub walk_dist: f32,
    pub bob_amount: f32,
    /// Vue à la troisième personne (F5) : 0 = première, 1 = arrière, 2 = avant.
    pub third_person: u8,
    /// Ne pas dessiner le joueur local (id) en première personne.
    pub local_entity: Option<u32>,
    pub hide_hand: bool,
    pub settings: RenderSettings,
}

pub struct WorldRenderer {}

impl WorldRenderer {
    pub fn new(_gfx: &Gfx, _assets: &Assets) -> Self {
        WorldRenderer {}
    }
    /// Traite les évènements du monde (maillage asynchrone, envois GPU).
    pub fn prepare(&mut self, _gfx: &Gfx, world: &mut ClientWorld, _view: &RenderView) {
        let _ = world.take_render_events();
    }
    /// Dessine le monde dans `target` (efface couleur + profondeur).
    pub fn render(&mut self, gfx: &Gfx, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, _world: &ClientWorld, _view: &RenderView) {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("monde"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.47, g: 0.65, b: 1.0, a: 1.0 }), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &gfx.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
    }
    /// Statistiques pour l'écran F3 : (sections rendues, sections totales, tâches en attente).
    pub fn stats(&self) -> (usize, usize, usize) {
        (0, 0, 0)
    }
}
