//! Atlas de blocs sur GPU : mipmaps alpha-aware et animations de sprites (tick de 50 ms).
use crate::gfx::{downsample_alpha_aware, Gfx};
use image::RgbaImage;
use voxel_assets::TextureAtlas;

struct Anim {
    x: u32,
    y: u32,
    /// Chaîne de mips précalculée par image de l'animation.
    frames: Vec<Vec<RgbaImage>>,
    sequence: Vec<(u32, u32)>,
    interpolate: bool,
    /// Position dans `sequence` (frameCounter vanilla) et ticks écoulés (tickCounter).
    counter: usize,
    ticks: u32,
}

pub struct AtlasGpu {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub mips: u32,
    pub width: u32,
    pub height: u32,
    anims: Vec<Anim>,
    /// Image niveau 0 conservée pour recréer la texture si l'option de mipmaps change.
    source: RgbaImage,
}

impl AtlasGpu {
    /// `mipmap_levels` = option vanilla (0..4) : la texture a `mipmap_levels + 1` niveaux.
    pub fn new(gfx: &Gfx, atlas: &TextureAtlas, mipmap_levels: u32) -> Self {
        let texture = gfx.create_texture_rgba("atlas blocs", &atlas.image, mipmap_levels + 1);
        let mips = texture.mip_level_count();
        let view = texture.create_view(&Default::default());
        let mut anims = Vec::new();
        for sp in atlas.sprites.values() {
            let Some(a) = &sp.animation else { continue };
            if a.frames.is_empty() || a.frames.iter().any(|f| f.width() != sp.w || f.height() != sp.h) {
                continue;
            }
            let frames = a
                .frames
                .iter()
                .map(|f| {
                    let mut chain = vec![f.clone()];
                    for _ in 1..mips {
                        let next = downsample_alpha_aware(chain.last().unwrap());
                        chain.push(next);
                    }
                    chain
                })
                .collect();
            let sequence = if a.sequence.is_empty() { (0..a.frames.len() as u32).map(|i| (i, 1)).collect() } else { a.sequence.clone() };
            anims.push(Anim { x: sp.x, y: sp.y, frames, sequence, interpolate: a.interpolate, counter: 0, ticks: 0 });
        }
        let mut g = AtlasGpu { texture, view, mips, width: atlas.width, height: atlas.height, anims, source: atlas.image.clone() };
        g.upload_current(gfx);
        g
    }

    fn upload_current(&mut self, gfx: &Gfx) {
        for i in 0..self.anims.len() {
            let f = self.anims[i].sequence[self.anims[i].counter].0 as usize;
            self.upload(gfx, i, f, None);
        }
    }

    /// Recrée la texture avec `levels + 1` niveaux (option « Mipmap Levels »).
    pub fn set_mip_levels(&mut self, gfx: &Gfx, levels: u32) {
        self.texture = gfx.create_texture_rgba("atlas blocs", &self.source, levels + 1);
        self.mips = self.texture.mip_level_count();
        self.view = self.texture.create_view(&Default::default());
        for a in &mut self.anims {
            for chain in &mut a.frames {
                chain.truncate(1);
                for _ in 1..self.mips {
                    let next = downsample_alpha_aware(chain.last().unwrap());
                    chain.push(next);
                }
            }
        }
        self.upload_current(gfx);
    }

    pub fn animated_count(&self) -> usize {
        self.anims.len()
    }

    fn upload(&self, gfx: &Gfx, ai: usize, frame: usize, blend: Option<(usize, f32)>) {
        let a = &self.anims[ai];
        let Some(chain) = a.frames.get(frame) else { return };
        for mip in 0..self.mips as usize {
            let Some(img) = chain.get(mip) else { break };
            if img.width() == 0 || (a.x >> mip) << mip != a.x || (a.y >> mip) << mip != a.y {
                break;
            }
            let img = match blend {
                // InterpolationData : couleur = mix(suivante, courante, d0) ; alpha de la courante.
                Some((next, d0)) => {
                    let Some(n) = a.frames.get(next).and_then(|c| c.get(mip)) else { break };
                    let mut out = img.clone();
                    for (p, q) in out.pixels_mut().zip(n.pixels()) {
                        for k in 0..3 {
                            p[k] = (d0 * p[k] as f32 + (1.0 - d0) * q[k] as f32) as u8;
                        }
                    }
                    gfx.write_texture_region(&self.texture, mip as u32, a.x >> mip, a.y >> mip, &out);
                    continue;
                }
                None => img,
            };
            gfx.write_texture_region(&self.texture, mip as u32, a.x >> mip, a.y >> mip, img);
        }
    }

    /// Un tick client (50 ms) : `TextureAtlasSprite.updateAnimation`.
    pub fn tick(&mut self, gfx: &Gfx) {
        for i in 0..self.anims.len() {
            let a = &mut self.anims[i];
            a.ticks += 1;
            let len = a.sequence.len();
            let (cur, time) = a.sequence[a.counter];
            if a.ticks >= time.max(1) {
                a.counter = (a.counter + 1) % len;
                a.ticks = 0;
                let next = a.sequence[a.counter].0;
                if next != cur {
                    self.upload(gfx, i, next as usize, None);
                }
            } else if a.interpolate {
                let d0 = 1.0 - a.ticks as f32 / time.max(1) as f32;
                let next = a.sequence[(a.counter + 1) % len].0 as usize;
                if next != cur as usize {
                    self.upload(gfx, i, cur as usize, Some((next, d0)));
                }
            }
        }
    }
}
