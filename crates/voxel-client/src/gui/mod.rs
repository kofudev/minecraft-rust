//! Interface 2D (écrans, HUD, inventaires) dessinée aux coordonnées UV vanilla.
use crate::gfx::Gfx;
use voxel_assets::Assets;

pub struct Gui {}

impl Gui {
    pub fn new(_gfx: &Gfx, _assets: &Assets) -> Self {
        Gui {}
    }
    /// Dessine la liste de commandes accumulée par-dessus `target`.
    pub fn render(&mut self, _gfx: &Gfx, _encoder: &mut wgpu::CommandEncoder, _target: &wgpu::TextureView) {}
}
