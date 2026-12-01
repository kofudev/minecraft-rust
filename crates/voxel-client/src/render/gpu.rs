//! Ressources GPU partagées : uniformes globaux, dispositions de bind groups, création de pipelines.
use crate::gfx::{Gfx, DEPTH_FORMAT};
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Globals {
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub fog_color: [f32; 4],
    /// début, fin, mode (0 linéaire, 1 exp2), densité.
    pub fog: [f32; 4],
    pub sky_color: [f32; 4],
    /// fin du brouillard du ciel, œil.y - 63, temps (s), réservé.
    pub misc: [f32; 4],
    /// largeur, hauteur, 1/largeur, 1/hauteur.
    pub viewport: [f32; 4],
}

pub struct GpuCtx {
    pub globals_layout: wgpu::BindGroupLayout,
    pub texture_layout: wgpu::BindGroupLayout,
    pub globals_buffer: wgpu::Buffer,
    pub globals: wgpu::BindGroup,
    pub nearest_clamp: wgpu::Sampler,
    pub nearest_repeat: wgpu::Sampler,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DepthMode {
    /// Pas de test ni d'écriture.
    None,
    /// Test (reverse-Z : plus grand = plus proche), sans écriture.
    Test,
    TestWrite,
    /// Test avec décalage vers la caméra (décalques : casse, contour).
    TestBiased,
}

impl GpuCtx {
    pub fn new(gfx: &Gfx) -> Self {
        let d = &gfx.device;
        let globals_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let texture_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let globals_buffer = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals_buffer.as_entire_binding() }],
        });
        let nearest_clamp = d.create_sampler(&wgpu::SamplerDescriptor { label: Some("nearest clamp"), ..Default::default() });
        let nearest_repeat = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        GpuCtx { globals_layout, texture_layout, globals_buffer, globals, nearest_clamp, nearest_repeat }
    }

    /// Texture simple (sans mip) + échantillonneur « nearest » dans un bind group de `texture_layout`.
    pub fn texture_group(&self, gfx: &Gfx, img: &image::RgbaImage, repeat: bool, label: &str) -> wgpu::BindGroup {
        let tex = gfx.create_texture_rgba(label, img, 1);
        let view = tex.create_view(&Default::default());
        self.group_for_view(gfx, &view, if repeat { &self.nearest_repeat } else { &self.nearest_clamp })
    }

    pub fn group_for_view(&self, gfx: &Gfx, view: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
        gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        })
    }
}

/// Pipeline de rendu vers la surface (format de la swapchain) avec la profondeur partagée.
#[allow(clippy::too_many_arguments)]
pub fn pipeline(
    gfx: &Gfx,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    vs: &str,
    fs: &str,
    buffers: &[wgpu::VertexBufferLayout],
    blend: Option<wgpu::BlendState>,
    depth: DepthMode,
    cull: Option<wgpu::Face>,
) -> wgpu::RenderPipeline {
    pipeline_ex(gfx, layout, shader, vs, fs, buffers, blend, depth, cull, wgpu::PrimitiveTopology::TriangleList, wgpu::ColorWrites::ALL)
}

#[allow(clippy::too_many_arguments)]
pub fn pipeline_ex(
    gfx: &Gfx,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    vs: &str,
    fs: &str,
    buffers: &[wgpu::VertexBufferLayout],
    blend: Option<wgpu::BlendState>,
    depth: DepthMode,
    cull: Option<wgpu::Face>,
    topology: wgpu::PrimitiveTopology,
    writes: wgpu::ColorWrites,
) -> wgpu::RenderPipeline {
    let (compare, write, bias) = match depth {
        DepthMode::None => (wgpu::CompareFunction::Always, false, wgpu::DepthBiasState::default()),
        DepthMode::Test => (wgpu::CompareFunction::GreaterEqual, false, wgpu::DepthBiasState::default()),
        DepthMode::TestWrite => (wgpu::CompareFunction::GreaterEqual, true, wgpu::DepthBiasState::default()),
        DepthMode::TestBiased => {
            (wgpu::CompareFunction::GreaterEqual, false, wgpu::DepthBiasState { constant: 2, slope_scale: 1.0, clamp: 0.0 })
        }
    };
    gfx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(layout),
        vertex: wgpu::VertexState { module: shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
        primitive: wgpu::PrimitiveState { topology, front_face: wgpu::FrontFace::Ccw, cull_mode: cull, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: write,
            depth_compare: compare,
            stencil: Default::default(),
            bias,
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: gfx.config.format, blend, write_mask: writes })],
        }),
        multiview: None,
        cache: None,
    })
}
