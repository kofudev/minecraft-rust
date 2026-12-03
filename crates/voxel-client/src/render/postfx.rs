//! Chaîne de post-traitement d'un pack de shaders : la scène est rendue dans une texture, puis
//! chaque passe plein écran lit la scène, la sortie de la passe précédente et la profondeur.
//! Sorties intermédiaires en Rgba16Float, alternées (ping-pong) par échelle de résolution ; la
//! dernière passe écrit directement dans la cible finale. N'existe que si un pack est actif.
use super::shaderpack::{LoadedPack, ParamDecl};
use crate::gfx::Gfx;
use bytemuck::{Pod, Zeroable};
use std::collections::BTreeMap;

const INTER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Uniformes `FcFrame` (même disposition que le prélude WGSL).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct PostUniform {
    /// Sortie de la passe : largeur, hauteur, 1/largeur, 1/hauteur.
    pub resolution: [f32; 4],
    /// Scène (plein écran) : largeur, hauteur, 1/largeur, 1/hauteur.
    pub scene_size: [f32; 4],
    /// Secondes, n° d'image, heure du jour 0..1 (0 = 6 h), phase de lune 0..7.
    pub time: [f32; 4],
    /// Position monde de l'œil, w = sous l'eau (0/1).
    pub camera_pos: [f32; 4],
    /// Direction de vue, w = dans la lave (0/1).
    pub camera_dir: [f32; 4],
    /// Direction du soleil, w = angle céleste 0..1.
    pub sun_dir: [f32; 4],
    /// Pluie, orage, dimension (0 Overworld, 1 Nether, 2 End), luminosité du soleil.
    pub world: [f32; 4],
    pub fog_color: [f32; 4],
    pub sky_color: [f32; 4],
    /// Brouillard vanilla : début, fin, mode (0 linéaire, 1 exp2), densité.
    pub fog: [f32; 4],
    /// Matrices relatives à l'œil (rotation + projection reverse-Z infinie).
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub params: [[f32; 4]; 4],
}

struct Target {
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
}

struct Pass {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    /// Emplacement de sortie (passes intermédiaires).
    slot: usize,
}

pub struct PostChain {
    pub id: String,
    pub name: String,
    params: Vec<ParamDecl>,
    layout: wgpu::BindGroupLayout,
    passes: Vec<Pass>,
    /// Échelle de chaque emplacement de sortie.
    slot_scales: Vec<f32>,
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
    scene: Option<Target>,
    slots: Vec<Option<Target>>,
    size: (u32, u32),
}

fn scaled(size: (u32, u32), s: f32) -> (u32, u32) {
    (((size.0 as f32 * s).round() as u32).max(1), ((size.1 as f32 * s).round() as u32).max(1))
}

fn target(gfx: &Gfx, label: &str, size: (u32, u32), format: wgpu::TextureFormat) -> Target {
    let tex = gfx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    Target { _tex: tex, view, size }
}

impl PostChain {
    /// Crée les pipelines d'un pack déjà validé par naga. Les erreurs wgpu restantes (liaisons,
    /// compilation du backend) sont capturées par des portées d'erreur : jamais de panique.
    pub fn new(gfx: &Gfx, pack: &LoadedPack) -> Result<PostChain, String> {
        let d = &gfx.device;
        d.push_error_scope(wgpu::ErrorFilter::Internal);
        d.push_error_scope(wgpu::ErrorFilter::Validation);
        let built = Self::build(gfx, pack);
        let validation = pollster::block_on(d.pop_error_scope());
        let internal = pollster::block_on(d.pop_error_scope());
        if let Some(e) = validation.or(internal) {
            // Message wgpu multi-ligne ramené à une ligne lisible à l'écran.
            let text = e.to_string();
            let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "Caused by:").collect();
            return Err(format!("création GPU refusée : {}", lines.join(" : ")));
        }
        Ok(built)
    }

    fn build(gfx: &Gfx, pack: &LoadedPack) -> PostChain {
        let d = &gfx.device;
        let tex = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shaderpack"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex(1, wgpu::TextureSampleType::Float { filterable: true }),
                tex(2, wgpu::TextureSampleType::Float { filterable: true }),
                tex(3, wgpu::TextureSampleType::Depth),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shaderpack"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let n = pack.manifest.passes.len();
        // Emplacements ping-pong : (échelle, parité de la passe). Deux passes consécutives n'écrivent
        // jamais dans le même emplacement, donc l'entrée d'une passe n'est jamais sa sortie.
        let mut keys: BTreeMap<(u32, usize), usize> = BTreeMap::new();
        let mut slot_scales = Vec::new();
        let mut passes = Vec::with_capacity(n);
        for (i, (decl, src)) in pack.manifest.passes.iter().zip(&pack.sources).enumerate() {
            let last = i + 1 == n;
            let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&decl.shader),
                source: wgpu::ShaderSource::Wgsl(src.as_str().into()),
            });
            let format = if last { gfx.config.format } else { INTER_FORMAT };
            let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&decl.shader),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("fc_vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(&decl.entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview: None,
                cache: None,
            });
            let uniform = d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shaderpack frame"),
                size: std::mem::size_of::<PostUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let scale = if last { 1.0 } else { decl.scale };
            let slot = if last {
                usize::MAX
            } else {
                let key = ((scale * 1000.0).round() as u32, i % 2);
                let next = keys.len();
                *keys.entry(key).or_insert_with(|| {
                    slot_scales.push(scale);
                    next
                })
            };
            passes.push(Pass { pipeline, uniform, slot });
        }
        let sampler = |label, filter| {
            d.create_sampler(&wgpu::SamplerDescriptor { label: Some(label), mag_filter: filter, min_filter: filter, ..Default::default() })
        };
        PostChain {
            id: pack.id.clone(),
            name: pack.manifest.name.clone(),
            params: pack.manifest.params.clone(),
            layout,
            passes,
            slots: slot_scales.iter().map(|_| None).collect(),
            slot_scales,
            linear: sampler("shaderpack linéaire", wgpu::FilterMode::Linear),
            nearest: sampler("shaderpack nearest", wgpu::FilterMode::Nearest),
            scene: None,
            size: (0, 0),
        }
    }

    /// (Re)crée les textures à la taille de la fenêtre.
    pub fn ensure_size(&mut self, gfx: &Gfx) {
        let size = gfx.size();
        if self.size == size && self.scene.is_some() {
            return;
        }
        self.size = size;
        self.scene = Some(target(gfx, "shaderpack scène", size, gfx.config.format));
        for (i, s) in self.slot_scales.iter().enumerate() {
            self.slots[i] = Some(target(gfx, "shaderpack passe", scaled(size, *s), INTER_FORMAT));
        }
    }

    /// Cible où dessiner le monde (après `ensure_size`).
    pub fn scene_view(&self) -> Option<&wgpu::TextureView> {
        self.scene.as_ref().map(|t| &t.view)
    }

    /// Valeurs des paramètres dans l'ordre du manifeste (défaut si absent, bornées au pas).
    pub fn param_values(&self, values: &BTreeMap<String, f32>) -> [[f32; 4]; 4] {
        let mut out = [[0.0; 4]; 4];
        for (i, p) in self.params.iter().enumerate().take(16) {
            out[i / 4][i % 4] = p.snap(values.get(&p.id).copied().unwrap_or(p.default));
        }
        out
    }

    /// Exécute les passes : scène (+ profondeur) -> ... -> `out`.
    pub fn run(
        &self,
        gfx: &Gfx,
        encoder: &mut wgpu::CommandEncoder,
        depth: &wgpu::TextureView,
        out: &wgpu::TextureView,
        frame: &PostUniform,
    ) {
        let Some(scene) = self.scene.as_ref() else { return };
        let (sw, sh) = scene.size;
        let mut prev: &Target = scene;
        let n = self.passes.len();
        for (i, p) in self.passes.iter().enumerate() {
            let last = i + 1 == n;
            let dst = if last { None } else { self.slots.get(p.slot).and_then(|t| t.as_ref()) };
            if !last && dst.is_none() {
                return;
            }
            let (w, h) = dst.map(|t| t.size).unwrap_or((sw, sh));
            let mut u = *frame;
            u.resolution = [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32];
            u.scene_size = [sw as f32, sh as f32, 1.0 / sw as f32, 1.0 / sh as f32];
            gfx.queue.write_buffer(&p.uniform, 0, bytemuck::bytes_of(&u));
            let group = gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shaderpack"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: p.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&scene.view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&prev.view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(depth) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.linear) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.nearest) },
                ],
            });
            let view = dst.map(|t| &t.view).unwrap_or(out);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shaderpack passe"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&p.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            if let Some(t) = dst {
                prev = t;
            }
        }
    }
}
