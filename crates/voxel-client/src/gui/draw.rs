//! Moteur de dessin 2D de l'interface (équivalent de `DrawableHelper` vanilla).
//!
//! Les écrans accumulent des quads (coordonnées en pixels GUI, déjà divisés par l'échelle)
//! dans une [`DrawList`] ; [`GuiRenderer::render`] envoie le tout au GPU en une passe
//! (`LoadOp::Load`, par-dessus le monde). Textures référencées par nom vanilla
//! (`gui/widgets`...) et téléversées paresseusement depuis `Assets`.
use crate::gfx::Gfx;
use bytemuck::{Pod, Zeroable};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use voxel_assets::Assets;

/// Sommet de l'interface : position GUI, UV normalisées, couleur RGBA8.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GuiVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [u8; 4],
}

/// Identifiant de texture de l'interface (index dans la table des noms).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TexId(pub u32);

impl TexId {
    /// Texture blanche 1x1 (rectangles colorés).
    pub const WHITE: TexId = TexId(0);
    /// Atlas des blocs/items (icônes).
    pub const ATLAS: TexId = TexId(1);
}

/// Mode de mélange d'un lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Blend {
    /// Alpha classique.
    Alpha,
    /// Inversion des couleurs du fond (réticule vanilla : ONE_MINUS_DST_COLOR, ONE_MINUS_SRC_COLOR).
    Invert,
    /// Assombrissement multiplicatif (vignette vanilla : ZERO, ONE_MINUS_SRC_COLOR).
    Darken,
    /// Échantillonnage flouté (arrière-plan panoramique).
    Blur,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Batch {
    tex: TexId,
    blend: Blend,
    /// Rectangle de découpe en pixels GUI (x0, y0, x1, y1).
    scissor: Option<[i32; 4]>,
    first: u32,
    count: u32,
}

/// Couleur ARGB vanilla (0xAARRGGBB) -> RGBA8.
#[inline]
pub fn argb(c: u32) -> [u8; 4] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8]
}

/// Table des noms de textures (allocation d'identifiants sans GPU).
#[derive(Default)]
pub struct TexTable {
    names: Vec<String>,
    map: FxHashMap<String, TexId>,
    /// Images fournies par le client (logo, captures...) en attente de téléversement.
    custom: FxHashMap<u32, (Arc<image::RgbaImage>, bool)>,
    custom_version: FxHashMap<u32, u64>,
}

impl TexTable {
    fn new() -> Self {
        let mut t = TexTable::default();
        t.id("$white");
        t.id("$atlas");
        t
    }
    pub fn id(&mut self, name: &str) -> TexId {
        if let Some(&id) = self.map.get(name) {
            return id;
        }
        let id = TexId(self.names.len() as u32);
        self.names.push(name.to_string());
        self.map.insert(name.to_string(), id);
        id
    }
    pub fn name(&self, id: TexId) -> &str {
        self.names.get(id.0 as usize).map(|s| s.as_str()).unwrap_or("")
    }
    pub fn has_custom(&self, name: &str) -> bool {
        self.map.get(name).map(|id| self.custom.contains_key(&id.0)).unwrap_or(false)
    }
    /// Enregistre (ou remplace) une image produite par le client sous `name`.
    /// `linear` : filtrage bilinéaire (sinon pixels nets).
    pub fn set_custom(&mut self, name: &str, img: Arc<image::RgbaImage>, linear: bool) -> TexId {
        let id = self.id(name);
        self.custom.insert(id.0, (img, linear));
        *self.custom_version.entry(id.0).or_insert(0) += 1;
        id
    }
}

/// Liste de commandes de dessin d'une frame, en coordonnées GUI.
pub struct DrawList {
    pub verts: Vec<GuiVertex>,
    pub indices: Vec<u32>,
    batches: Vec<Batch>,
    scissors: Vec<[i32; 4]>,
    /// Facteur d'échelle GUI (pixels écran par pixel GUI).
    pub scale: f32,
    /// Taille de l'écran en pixels GUI (arrondie au supérieur comme vanilla).
    pub width: i32,
    pub height: i32,
    pub textures: TexTable,
    /// Teinte multiplicative appliquée aux sommets suivants (alpha global des fondus).
    pub alpha_mul: f32,
}

impl DrawList {
    pub fn new() -> Self {
        DrawList {
            verts: Vec::with_capacity(16384),
            indices: Vec::with_capacity(24576),
            batches: Vec::new(),
            scissors: Vec::new(),
            scale: 1.0,
            width: 320,
            height: 240,
            textures: TexTable::new(),
            alpha_mul: 1.0,
        }
    }

    pub fn clear(&mut self) {
        self.verts.clear();
        self.indices.clear();
        self.batches.clear();
        self.scissors.clear();
        self.alpha_mul = 1.0;
    }

    pub fn tex(&mut self, name: &str) -> TexId {
        self.textures.id(name)
    }

    fn batch_for(&mut self, tex: TexId, blend: Blend) {
        let scissor = self.scissors.last().copied();
        let first = self.indices.len() as u32;
        if let Some(b) = self.batches.last_mut() {
            if b.tex == tex && b.blend == blend && b.scissor == scissor {
                return;
            }
            if b.count == 0 {
                *b = Batch { tex, blend, scissor, first, count: 0 };
                return;
            }
        }
        self.batches.push(Batch { tex, blend, scissor, first, count: 0 });
    }

    /// Quad arbitraire (4 sommets dans l'ordre du contour).
    pub fn quad(&mut self, tex: TexId, blend: Blend, pos: [[f32; 2]; 4], uv: [[f32; 2]; 4], colors: [[u8; 4]; 4]) {
        self.batch_for(tex, blend);
        let base = self.verts.len() as u32;
        let am = self.alpha_mul;
        for i in 0..4 {
            let mut c = colors[i];
            if am < 1.0 {
                c[3] = (c[3] as f32 * am.max(0.0)) as u8;
            }
            self.verts.push(GuiVertex { pos: pos[i], uv: uv[i], color: c });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        if let Some(b) = self.batches.last_mut() {
            b.count += 6;
        }
    }

    /// Rectangle texturé (UV normalisées), couleur uniforme.
    #[allow(clippy::too_many_arguments)]
    pub fn rect_uv(&mut self, tex: TexId, x0: f32, y0: f32, x1: f32, y1: f32, u0: f32, v0: f32, u1: f32, v1: f32, color: [u8; 4]) {
        self.quad(tex, Blend::Alpha, [[x0, y0], [x0, y1], [x1, y1], [x1, y0]], [[u0, v0], [u0, v1], [u1, v1], [u1, v0]], [color; 4]);
    }

    /// `drawTexture` vanilla : région (u, v, w, h) d'une texture de `tw` x `th` pixels logiques.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_sized(&mut self, tex: TexId, x: f32, y: f32, u: f32, v: f32, w: f32, h: f32, tw: f32, th: f32, color: [u8; 4]) {
        self.rect_uv(tex, x, y, x + w, y + h, u / tw, v / th, (u + w) / tw, (v + h) / th, color);
    }

    /// `drawTexture(x, y, u, v, w, h)` vanilla (texture de 256x256 logiques).
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, tex: TexId, x: i32, y: i32, u: i32, v: i32, w: i32, h: i32) {
        self.blit_sized(tex, x as f32, y as f32, u as f32, v as f32, w as f32, h as f32, 256.0, 256.0, [255; 4]);
    }

    /// Variante avec couleur (teinte/alpha).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_color(&mut self, tex: TexId, x: i32, y: i32, u: i32, v: i32, w: i32, h: i32, color: [u8; 4]) {
        self.blit_sized(tex, x as f32, y as f32, u as f32, v as f32, w as f32, h as f32, 256.0, 256.0, color);
    }

    /// Texture étirée : région source (u, v, uw, vh) dessinée dans (x, y, w, h).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_scaled(
        &mut self,
        tex: TexId,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u: f32,
        v: f32,
        uw: f32,
        vh: f32,
        tw: f32,
        th: f32,
        color: [u8; 4],
    ) {
        self.rect_uv(tex, x, y, x + w, y + h, u / tw, v / th, (u + uw) / tw, (v + vh) / th, color);
    }

    /// `fill` vanilla : rectangle plein (couleur ARGB).
    pub fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        let (x0, x1) = (x0.min(x1), x0.max(x1));
        let (y0, y1) = (y0.min(y1), y0.max(y1));
        self.fill_f(x0 as f32, y0 as f32, x1 as f32, y1 as f32, argb(color));
    }

    pub fn fill_f(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4]) {
        self.rect_uv(TexId::WHITE, x0, y0, x1, y1, 0.0, 0.0, 1.0, 1.0, color);
    }

    /// `fillGradient` vanilla : dégradé vertical haut -> bas (couleurs ARGB).
    pub fn fill_gradient(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, top: u32, bottom: u32) {
        let (t, b) = (argb(top), argb(bottom));
        let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
        self.quad(TexId::WHITE, Blend::Alpha, [[x0, y0], [x0, y1], [x1, y1], [x1, y0]], [[0.0; 2]; 4], [t, b, b, t]);
    }

    /// Lignes horizontale/verticale d'1 pixel (`drawHorizontalLine` vanilla, bornes incluses).
    pub fn hline(&mut self, x0: i32, x1: i32, y: i32, color: u32) {
        let (a, b) = (x0.min(x1), x0.max(x1));
        self.fill(a, y, b + 1, y + 1, color);
    }
    pub fn vline(&mut self, x: i32, y0: i32, y1: i32, color: u32) {
        let (a, b) = (y0.min(y1), y0.max(y1));
        self.fill(x, a + 1, x + 1, b, color);
    }

    /// Quad dessiné avec un mode de mélange particulier (réticule, vignette).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_blend(&mut self, tex: TexId, blend: Blend, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: [u8; 4]) {
        self.quad(
            tex,
            blend,
            [[x, y], [x, y + h], [x + w, y + h], [x + w, y]],
            [[uv[0], uv[1]], [uv[0], uv[3]], [uv[2], uv[3]], [uv[2], uv[1]]],
            [color; 4],
        );
    }

    /// Restreint le dessin suivant au rectangle (intersection avec la découpe courante).
    pub fn push_scissor(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let r = match self.scissors.last() {
            Some(p) => [x0.max(p[0]), y0.max(p[1]), x1.min(p[2]), y1.min(p[3])],
            None => [x0, y0, x1, y1],
        };
        self.scissors.push(r);
    }
    pub fn pop_scissor(&mut self) {
        self.scissors.pop();
    }

    pub fn vertex_count(&self) -> usize {
        self.verts.len()
    }
}

impl Default for DrawList {
    fn default() -> Self {
        Self::new()
    }
}

/// Échelle GUI vanilla (`Window.calculateScaleFactor`) : plus grand entier `s` tel que
/// `w/s >= 320` et `h/s >= 240`, borné par l'option (0 = auto).
pub fn compute_gui_scale(w: u32, h: u32, option: u32) -> u32 {
    let mut i = 1;
    while i != option && i < w && i < h && w / (i + 1) >= 320 && h / (i + 1) >= 240 {
        i += 1;
    }
    i
}

/// Échelle maximale possible pour la fenêtre (valeur max proposée par l'option « Échelle GUI »).
pub fn max_gui_scale(w: u32, h: u32) -> u32 {
    compute_gui_scale(w, h, 0)
}

/// Taille de l'écran en pixels GUI (arrondie au supérieur, comme vanilla).
pub fn scaled_size(w: u32, h: u32, scale: u32) -> (i32, i32) {
    let s = scale.max(1);
    (w.div_ceil(s) as i32, h.div_ceil(s) as i32)
}

struct GpuTex {
    bind: wgpu::BindGroup,
    _tex: Option<wgpu::Texture>,
    version: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    screen: [f32; 2],
    scale: f32,
    _pad: f32,
}

/// Partie GPU : pipelines, textures, tampons.
pub struct GuiRenderer {
    assets: Arc<Assets>,
    pipelines: FxHashMap<Blend, wgpu::RenderPipeline>,
    tex_layout: wgpu::BindGroupLayout,
    uniform_bind: wgpu::BindGroup,
    uniform_buf: wgpu::Buffer,
    sampler_nearest: wgpu::Sampler,
    sampler_linear: wgpu::Sampler,
    textures: FxHashMap<u32, GpuTex>,
    /// Vues externes (cible de rendu du panorama...) par nom.
    external: FxHashMap<u32, wgpu::BindGroup>,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    vcap: u64,
    icap: u64,
    pub list: DrawList,
}

const SHADER: &str = r#"
struct U { screen: vec2<f32>, scale: f32, pad: f32 };
@group(0) @binding(0) var<uniform> u: U;
@group(1) @binding(0) var t: texture_2d<f32>;
@group(1) @binding(1) var s: sampler;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32> };
@vertex fn vs(@location(0) p: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) c: vec4<f32>) -> VOut {
    var o: VOut;
    let px = p * u.scale;
    o.pos = vec4<f32>(px.x / u.screen.x * 2.0 - 1.0, 1.0 - px.y / u.screen.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    o.color = c;
    return o;
}
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
    let c = textureSample(t, s, i.uv) * i.color;
    if (c.a < 0.002) { discard; }
    return c;
}
@fragment fn fs_blur(i: VOut) -> @location(0) vec4<f32> {
    let d = vec2<f32>(textureDimensions(t));
    let px = 1.0 / d;
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var y = -3; y <= 3; y = y + 1) {
        for (var x = -3; x <= 3; x = x + 1) {
            let w = exp(-f32(x * x + y * y) / 8.0);
            acc = acc + textureSampleLevel(t, s, i.uv + vec2<f32>(f32(x), f32(y)) * px * 1.5, 0.0) * w;
            wsum = wsum + w;
        }
    }
    return vec4<f32>((acc / wsum).rgb, 1.0) * i.color;
}
"#;

impl GuiRenderer {
    pub fn new(gfx: &Gfx, assets: Arc<Assets>) -> Self {
        let device = &gfx.device;
        let shader = device
            .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("gui"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gui-u"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gui-t"),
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
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gui-u"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gui-u"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gui"),
            bind_group_layouts: &[&uniform_layout, &tex_layout],
            push_constant_ranges: &[],
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4];
        let vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GuiVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attrs,
        };
        let alpha = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let invert = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::OneMinusDst,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let darken = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let mut pipelines = FxHashMap::default();
        for (mode, blend, fs) in
            [(Blend::Alpha, alpha, "fs"), (Blend::Invert, invert, "fs"), (Blend::Darken, darken, "fs"), (Blend::Blur, alpha, "fs_blur")]
        {
            let p = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("gui"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&vlayout),
                },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: gfx.config.format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview: None,
                cache: None,
            });
            pipelines.insert(mode, p);
        }
        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gui-nearest"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gui-linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let vcap = 65536u64;
        let icap = 98304u64;
        let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gui-v"),
            size: vcap * 20,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ibuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gui-i"),
            size: icap * 4,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        GuiRenderer {
            assets,
            pipelines,
            tex_layout,
            uniform_bind,
            uniform_buf,
            sampler_nearest,
            sampler_linear,
            textures: FxHashMap::default(),
            external: FxHashMap::default(),
            vbuf,
            ibuf,
            vcap,
            icap,
            list: DrawList::new(),
        }
    }

    /// Prépare une nouvelle frame (taille de fenêtre en pixels, échelle GUI).
    pub fn begin(&mut self, w: u32, h: u32, scale: u32) {
        self.list.clear();
        self.list.scale = scale.max(1) as f32;
        let (sw, sh) = scaled_size(w, h, scale);
        self.list.width = sw;
        self.list.height = sh;
    }

    /// Associe une vue de texture externe (rendu hors écran) à un nom.
    pub fn set_external(&mut self, gfx: &Gfx, name: &str, view: &wgpu::TextureView) {
        let id = self.list.textures.id(name);
        let bind = gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gui-ext"),
            layout: &self.tex_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler_linear) },
            ],
        });
        self.external.insert(id.0, bind);
    }

    fn upload(&mut self, gfx: &Gfx, id: TexId) {
        let custom = self.list.textures.custom.get(&id.0).cloned();
        let version = self.list.textures.custom_version.get(&id.0).copied().unwrap_or(0);
        if let Some(t) = self.textures.get(&id.0) {
            if t.version == version {
                return;
            }
        }
        let name = self.list.textures.name(id).to_string();
        let (img, linear): (std::borrow::Cow<image::RgbaImage>, bool) = match (&custom, id) {
            (Some((img, lin)), _) => (std::borrow::Cow::Owned((**img).clone()), *lin),
            (None, TexId::WHITE) => (std::borrow::Cow::Owned(image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))), false),
            (None, TexId::ATLAS) => (std::borrow::Cow::Borrowed(&self.assets.atlas.image), false),
            (None, _) => (std::borrow::Cow::Borrowed(self.assets.texture(&name)), false),
        };
        let tex = gfx.create_texture_rgba(&format!("gui:{name}"), &img, 1);
        let view = tex.create_view(&Default::default());
        let bind = gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gui-tex"),
            layout: &self.tex_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(if linear { &self.sampler_linear } else { &self.sampler_nearest }),
                },
            ],
        });
        self.textures.insert(id.0, GpuTex { bind, _tex: Some(tex), version });
    }

    /// Dessine la liste accumulée par-dessus `target` (contenu existant conservé).
    pub fn render(&mut self, gfx: &Gfx, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let (w, h) = gfx.size();
        let u = Uniforms { screen: [w as f32, h as f32], scale: self.list.scale, _pad: 0.0 };
        gfx.queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&u));
        if self.list.indices.is_empty() {
            return;
        }
        // Textures utilisées.
        let used: Vec<TexId> = {
            let mut v: Vec<TexId> = self.list.batches.iter().map(|b| b.tex).collect();
            v.sort_by_key(|t| t.0);
            v.dedup();
            v
        };
        for t in used {
            if !self.external.contains_key(&t.0) {
                self.upload(gfx, t);
            }
        }
        let nv = self.list.verts.len() as u64;
        let ni = self.list.indices.len() as u64;
        if nv > self.vcap {
            self.vcap = nv.next_power_of_two();
            self.vbuf = gfx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gui-v"),
                size: self.vcap * 20,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if ni > self.icap {
            self.icap = ni.next_power_of_two();
            self.ibuf = gfx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gui-i"),
                size: self.icap * 4,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        gfx.queue.write_buffer(&self.vbuf, 0, bytemuck::cast_slice(&self.list.verts));
        let mut idx = bytemuck::cast_slice::<u32, u8>(&self.list.indices).to_vec();
        // Alignement COPY_BUFFER_ALIGNMENT (4) déjà respecté par u32.
        idx.truncate(ni as usize * 4);
        gfx.queue.write_buffer(&self.ibuf, 0, &idx);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_bind_group(0, &self.uniform_bind, &[]);
        pass.set_vertex_buffer(0, self.vbuf.slice(..));
        pass.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
        let scale = self.list.scale;
        let mut cur_blend = None;
        for b in &self.list.batches {
            if b.count == 0 {
                continue;
            }
            match b.scissor {
                Some(r) => {
                    let x0 = ((r[0] as f32 * scale).max(0.0) as u32).min(w);
                    let y0 = ((r[1] as f32 * scale).max(0.0) as u32).min(h);
                    let x1 = ((r[2] as f32 * scale).max(0.0) as u32).min(w);
                    let y1 = ((r[3] as f32 * scale).max(0.0) as u32).min(h);
                    if x1 <= x0 || y1 <= y0 {
                        continue;
                    }
                    pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                }
                None => pass.set_scissor_rect(0, 0, w, h),
            }
            if cur_blend != Some(b.blend) {
                pass.set_pipeline(&self.pipelines[&b.blend]);
                cur_blend = Some(b.blend);
            }
            let bind = self.external.get(&b.tex.0).or_else(|| self.textures.get(&b.tex.0).map(|t| &t.bind));
            let Some(bind) = bind else { continue };
            pass.set_bind_group(1, bind, &[]);
            pass.draw_indexed(b.first..b.first + b.count, 0, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_scale_matches_vanilla() {
        // 854x480 (fenêtre par défaut vanilla) -> 2 ; 1280x720 -> 3 ; 1920x1080 -> 4.
        assert_eq!(compute_gui_scale(854, 480, 0), 2);
        assert_eq!(compute_gui_scale(1280, 720, 0), 3);
        assert_eq!(compute_gui_scale(1920, 1080, 0), 4);
        assert_eq!(compute_gui_scale(320, 240, 0), 1);
        assert_eq!(compute_gui_scale(200, 100, 0), 1);
        // L'option borne l'échelle mais ne dépasse jamais le maximum possible.
        assert_eq!(compute_gui_scale(1920, 1080, 2), 2);
        assert_eq!(compute_gui_scale(854, 480, 4), 2);
        assert_eq!(compute_gui_scale(1920, 1080, 1), 1);
        assert_eq!(scaled_size(854, 480, 2), (427, 240));
        assert_eq!(scaled_size(855, 481, 2), (428, 241));
    }

    #[test]
    fn draw_list_batches_by_texture_and_scissor() {
        let mut d = DrawList::new();
        let a = d.tex("gui/widgets");
        let b = d.tex("gui/icons");
        assert_eq!(d.tex("gui/widgets"), a);
        d.blit(a, 0, 0, 0, 66, 200, 20);
        d.blit(a, 0, 20, 0, 86, 200, 20);
        assert_eq!(d.batches.len(), 1);
        d.blit(b, 0, 0, 0, 0, 9, 9);
        assert_eq!(d.batches.len(), 2);
        d.push_scissor(0, 0, 10, 10);
        d.blit(b, 0, 0, 0, 0, 9, 9);
        d.pop_scissor();
        assert_eq!(d.batches.len(), 3);
        assert_eq!(d.batches[2].scissor, Some([0, 0, 10, 10]));
        assert_eq!(d.indices.len(), 4 * 6);
        // UV normalisées sur 256 (convention drawTexture vanilla).
        assert!((d.verts[0].uv[1] - 66.0 / 256.0).abs() < 1e-6);
    }
}
