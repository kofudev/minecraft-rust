//! Rendu 3D du monde (chunks, ciel, entités, particules, objet en main).
//!
//! CONTRAT app/gameplay -> rendu : chaque frame, l'app appelle `prepare` puis `render`
//! avec une `RenderView` décrivant la caméra et l'état visible. Le rendu ne modifie
//! jamais la simulation.
pub mod atlas_gpu;
pub mod blockinfo;
pub mod camera;
pub mod chunks;
mod demo;
pub mod entity;
pub mod entity_models;
pub mod env;
pub mod gpu;
pub mod mesher;
pub mod overlay;
pub mod particles;
pub mod postfx;
pub mod shaderpack;
pub mod sky;

use crate::game::world::ClientWorld;
use crate::gfx::Gfx;
use atlas_gpu::AtlasGpu;
use blockinfo::BlockTables;
use camera::Camera;
use chunks::{ChunkRenderer, TerrainStats};
use glam::{DVec3, Mat4, Vec3};
use gpu::{DepthMode, Globals, GpuCtx};
use mesher::{FluidSprites, MeshContext, MeshOptions, TerrainVertex};
pub use particles::ParticleKind;
use std::sync::Arc;
use std::time::{Duration, Instant};
use voxel_assets::Assets;
use voxel_core::{BlockPos, BlockStateId, Dimension, Direction, ItemStack};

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
    /// Pack de shaders actif (nom du dossier dans `shaderpacks/`, vide = aucun).
    pub shader_pack: String,
    /// Valeurs des paramètres du pack actif (identifiant -> valeur).
    pub shader_params: std::collections::BTreeMap<String, f32>,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            render_distance: 8,
            fov_degrees: 70.0,
            smooth_lighting: true,
            fancy: true,
            brightness: 0.5,
            clouds: true,
            view_bobbing: true,
            mipmap_levels: 4,
            entity_shadows: true,
            shader_pack: String::new(),
            shader_params: Default::default(),
        }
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
    /// Main abaissée en première personne (0 = levée, 1 = en bas), `1 - equippedProgress`.
    pub equip_progress: f32,
    /// Ticks (fractionnaires) d'utilisation continue de l'objet tenu (arc, arbalète...) ; < 0 = aucune.
    pub use_ticks: f32,
    /// Facteur de champ de vision (arc tendu : 1 - 0.15 × charge²).
    pub fov_scale: f32,
    /// Balancement de marche (view bobbing) : distance parcourue et amplitude.
    pub walk_dist: f32,
    pub bob_amount: f32,
    /// Vue à la troisième personne (F5) : 0 = première, 1 = arrière, 2 = avant.
    pub third_person: u8,
    /// Ne pas dessiner le joueur local (id) en première personne.
    pub local_entity: Option<u32>,
    pub hide_hand: bool,
    /// Facteur de vision nocturne (0..1) pour la lightmap.
    pub night_vision: f32,
    pub settings: RenderSettings,
    /// Debug F3+G (bordures de chunks) et F3+B (hitboxes des entités).
    pub chunk_borders: bool,
    pub hitboxes: bool,
}

impl Default for RenderView {
    fn default() -> Self {
        RenderView {
            eye: DVec3::new(0.5, 80.0, 0.5),
            yaw: 0.0,
            pitch: 0.0,
            partial_tick: 0.0,
            dimension: Dimension::Overworld,
            eye_in_water: false,
            eye_in_lava: false,
            target: None,
            breaking: None,
            held_item: ItemStack::EMPTY,
            swing_progress: 0.0,
            equip_progress: 0.0,
            use_ticks: -1.0,
            fov_scale: 1.0,
            walk_dist: 0.0,
            bob_amount: 0.0,
            third_person: 0,
            local_entity: None,
            hide_hand: true,
            night_vision: 0.0,
            settings: RenderSettings::default(),
            chunk_borders: false,
            hitboxes: false,
        }
    }
}

/// Statistiques détaillées (écran F3, mesures).
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    pub terrain: TerrainStats,
    /// Durée CPU de `prepare` + `render` de la dernière frame (ms).
    pub cpu_frame_ms: f64,
    pub animated_sprites: usize,
}

struct TerrainGpu {
    layout: wgpu::BindGroupLayout,
    group: wgpu::BindGroup,
    pipelines: [wgpu::RenderPipeline; 4],
    atlas_sampler: wgpu::Sampler,
    lightmap_sampler: wgpu::Sampler,
}

pub struct WorldRenderer {
    g: GpuCtx,
    atlas: AtlasGpu,
    lightmap: wgpu::Texture,
    lightmap_view: wgpu::TextureView,
    terrain: TerrainGpu,
    chunks: ChunkRenderer,
    sky: sky::SkyRenderer,
    overlay: overlay::OverlayRenderer,
    entities: entity::EntityRenderer,
    assets_ref: AssetsRef,
    tables: Arc<BlockTables>,
    fluids: FluidSprites,
    // État par tick (20 Hz) indépendant de la simulation.
    last_tick: Instant,
    tick_acc: Duration,
    pub ticks: u64,
    torch_flicker: f32,
    torch_flicker_dx: f32,
    rng: u64,
    counter_in_water: u32,
    applied: Option<RenderSettings>,
    dimension: Dimension,
    camera: Option<Camera>,
    clear: [f32; 3],
    stats: RenderStats,
    frame_start: Instant,
    frames: u64,
    particles: particles::Particles,
    hand_globals: wgpu::Buffer,
    hand_group: wgpu::BindGroup,
    draw_hand: bool,
    /// Surcharges de test (`FERROCUBE_RENDER_TIME`, `FERROCUBE_RENDER_RAIN`) pour les captures.
    debug_time: Option<u64>,
    debug_rain: Option<f32>,
    view_fluid: (bool, bool),
    debug_demo: bool,
    debug_underwater: bool,
    last_demo_tick: u64,
    last_log: Instant,
    /// Post-traitement du pack de shaders actif (None = aucune passe, aucun coût).
    post: Option<postfx::PostChain>,
    /// Pack demandé lors du dernier chargement et génération de rechargement vue.
    shader_id: Option<String>,
    shader_gen: u64,
    /// Pack imposé par `FERROCUBE_SHADERPACK` (captures, mesures).
    shader_override: Option<String>,
    post_frame: postfx::PostUniform,
    /// `FERROCUBE_SHADERPACK_BENCH` : mesure isolée du coût GPU de la chaîne (journal).
    shader_bench: bool,
}

const LIGHTMAP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl WorldRenderer {
    pub fn new(gfx: &Gfx, assets: &Assets) -> Self {
        let g = GpuCtx::new(gfx);
        let settings = RenderSettings::default();
        let atlas = AtlasGpu::new(gfx, &assets.atlas, settings.mipmap_levels);
        let lightmap = gfx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lightmap"),
            size: wgpu::Extent3d { width: 16, height: 16, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LIGHTMAP_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let lightmap_view = lightmap.create_view(&Default::default());
        let terrain = Self::terrain_gpu(gfx, &g, &atlas, &lightmap_view);
        let tables = Arc::new(BlockTables::new(&assets.block_models));
        let fluids = fluid_sprites(assets);
        let ctx = Arc::new(MeshContext::new(tables.clone(), fluids.clone()));
        let chunks = ChunkRenderer::new(ctx, MeshOptions { smooth: settings.smooth_lighting, fancy: settings.fancy, nether: false });
        let sky = sky::SkyRenderer::new(gfx, &g, assets);
        let overlay = overlay::OverlayRenderer::new(gfx, &g, assets);
        let entities = entity::EntityRenderer::new(gfx, &g, assets, &atlas.view, &lightmap_view);
        let hand_globals = gfx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals main"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let hand_group = gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals main"),
            layout: &g.globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: hand_globals.as_entire_binding() }],
        });
        let now = Instant::now();
        WorldRenderer {
            particles: particles::Particles::default(),
            hand_globals,
            hand_group,
            draw_hand: false,
            g,
            atlas,
            lightmap,
            lightmap_view,
            terrain,
            chunks,
            sky,
            overlay,
            entities,
            assets_ref: AssetsRef::new(assets),
            tables,
            fluids,
            last_tick: now,
            tick_acc: Duration::ZERO,
            ticks: 0,
            torch_flicker: 0.0,
            torch_flicker_dx: 0.0,
            rng: 0x9E3779B97F4A7C15,
            counter_in_water: 0,
            applied: None,
            dimension: Dimension::Overworld,
            camera: None,
            clear: [0.0; 3],
            stats: RenderStats::default(),
            frame_start: now,
            frames: 0,
            debug_time: std::env::var("FERROCUBE_RENDER_TIME").ok().and_then(|v| v.parse().ok()),
            debug_rain: std::env::var("FERROCUBE_RENDER_RAIN").ok().and_then(|v| v.parse().ok()),
            view_fluid: (false, false),
            debug_demo: std::env::var("FERROCUBE_RENDER_DEMO").is_ok(),
            debug_underwater: std::env::var("FERROCUBE_RENDER_UNDERWATER").is_ok(),
            last_demo_tick: u64::MAX,
            last_log: now,
            post: None,
            shader_id: None,
            shader_gen: 0,
            shader_override: shaderpack::env_override(),
            post_frame: postfx::PostUniform::default(),
            shader_bench: std::env::var_os("FERROCUBE_SHADERPACK_BENCH").is_some(),
        }
    }

    /// Charge le pack demandé si le choix a changé ou si un rechargement a été demandé.
    fn update_shader_pack(&mut self, gfx: &Gfx, s: &RenderSettings) {
        let wanted = self.shader_override.clone().unwrap_or_else(|| s.shader_pack.clone());
        let gen = shaderpack::reload_generation();
        if self.shader_id.as_deref() == Some(wanted.as_str()) && gen == self.shader_gen {
            return;
        }
        self.shader_id = Some(wanted);
        self.shader_gen = gen;
        let _ = self.load_shader_pack(gfx);
    }

    /// (Re)charge le pack courant ; en cas d'échec, aucun post-traitement et l'erreur est publiée.
    fn load_shader_pack(&mut self, gfx: &Gfx) -> Result<String, String> {
        self.post = None;
        let id = self.shader_id.clone().unwrap_or_default();
        if id.is_empty() {
            shaderpack::set_status(shaderpack::Status::default());
            return Ok("Packs de shaders : aucun".into());
        }
        let res = shaderpack::packs_dir()
            .ok_or_else(|| "dossier shaderpacks inconnu".to_string())
            .and_then(|dir| shaderpack::load_pack(&dir, &id))
            .and_then(|pack| postfx::PostChain::new(gfx, &pack));
        match res {
            Ok(chain) => {
                let msg = format!("Pack de shaders « {} » chargé", chain.name);
                log::info!("{msg}");
                shaderpack::set_status(shaderpack::Status { id, name: chain.name.clone(), error: None });
                self.post = Some(chain);
                Ok(msg)
            }
            Err(e) => {
                let msg = format!("Pack de shaders « {id} » refusé : {e}");
                log::warn!("{msg}");
                shaderpack::set_status(shaderpack::Status { id, name: String::new(), error: Some(e) });
                Err(msg)
            }
        }
    }

    /// Rechargement à chaud (F3+T, bouton « Recharger ») : relit le dossier et recompile le pack actif.
    pub fn reload_shader_pack(&mut self, gfx: &Gfx, paths: &crate::paths::GamePaths) -> Result<String, String> {
        shaderpack::set_packs_dir(paths.shaderpacks());
        self.shader_gen = shaderpack::request_reload();
        if self.shader_id.is_none() {
            self.shader_id = Some(self.shader_override.clone().unwrap_or_default());
        }
        self.load_shader_pack(gfx)
    }

    /// Nom du pack de shaders actif (écran F3).
    pub fn shader_pack_name(&self) -> Option<&str> {
        self.post.as_ref().map(|p| p.name.as_str())
    }

    fn terrain_gpu(gfx: &Gfx, g: &GpuCtx, atlas: &AtlasGpu, lightmap: &wgpu::TextureView) -> TerrainGpu {
        let d = &gfx.device;
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain"),
            entries: &[tex_entry(0), samp_entry(1), tex_entry(2), samp_entry(3)],
        });
        // Atlas : GL_NEAREST_MIPMAP_LINEAR / GL_NEAREST (vanilla) ; lightmap : linéaire, bornée.
        let atlas_sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let lightmap_sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lightmap"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let group = Self::terrain_group(gfx, &layout, atlas, &atlas_sampler, lightmap, &lightmap_sampler);
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terrain"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/terrain.wgsl").into()),
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain"),
            bind_group_layouts: &[&g.globals_layout, &layout],
            push_constant_ranges: &[],
        });
        let vbufs = [
            wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<TerrainVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Sint16x4, 1 => Unorm16x2, 2 => Unorm8x4, 3 => Uint8x4],
            },
            wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![4 => Float32x3],
            },
        ];
        let translucent_blend = wgpu::BlendState {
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
        let cull = Some(wgpu::Face::Back);
        let pipelines = [
            gpu::pipeline(gfx, &pl, &shader, "vs_main", "fs_solid", &vbufs, None, DepthMode::TestWrite, cull),
            gpu::pipeline(gfx, &pl, &shader, "vs_main", "fs_cutout_mipped", &vbufs, None, DepthMode::TestWrite, cull),
            gpu::pipeline(gfx, &pl, &shader, "vs_main", "fs_cutout", &vbufs, None, DepthMode::TestWrite, cull),
            gpu::pipeline(gfx, &pl, &shader, "vs_main", "fs_translucent", &vbufs, Some(translucent_blend), DepthMode::TestWrite, cull),
        ];
        TerrainGpu { layout, group, pipelines, atlas_sampler, lightmap_sampler }
    }

    fn terrain_group(
        gfx: &Gfx,
        layout: &wgpu::BindGroupLayout,
        atlas: &AtlasGpu,
        a_s: &wgpu::Sampler,
        lightmap: &wgpu::TextureView,
        l_s: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas.view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(a_s) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(lightmap) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(l_s) },
            ],
        })
    }

    /// F3+A : remaille tous les tronçons chargés.
    pub fn remesh_all(&mut self, world: &ClientWorld) {
        self.chunks.mark_all(world);
    }

    /// Recharge l'atlas, les modèles et les textures (changement de pack) et remaille tout.
    pub fn reload_assets(&mut self, gfx: &Gfx, assets: &Assets, world: &ClientWorld) {
        let levels = self.applied.as_ref().map(|s| s.mipmap_levels).unwrap_or(4);
        self.atlas = AtlasGpu::new(gfx, &assets.atlas, levels);
        self.rebuild_terrain_group(gfx);
        self.tables = Arc::new(BlockTables::new(&assets.block_models));
        self.fluids = fluid_sprites(assets);
        self.chunks.set_context(Arc::new(MeshContext::new(self.tables.clone(), self.fluids.clone())));
        self.sky = sky::SkyRenderer::new(gfx, &self.g, assets);
        self.overlay = overlay::OverlayRenderer::new(gfx, &self.g, assets);
        self.entities = entity::EntityRenderer::new(gfx, &self.g, assets, &self.atlas.view, &self.lightmap_view);
        self.assets_ref = AssetsRef::new(assets);
        self.chunks.mark_all(world);
    }

    fn rebuild_terrain_group(&mut self, gfx: &Gfx) {
        self.entities.set_atlas(gfx, &self.g, &self.atlas.view);
        let t = &self.terrain;
        self.terrain.group = Self::terrain_group(gfx, &t.layout, &self.atlas, &t.atlas_sampler, &self.lightmap_view, &t.lightmap_sampler);
    }

    fn random(&mut self) -> f64 {
        // xorshift64* (équivalent de Math.random pour le scintillement des torches).
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Un tick client (50 ms) : animations d'atlas, scintillement (`LightTexture.tick`), adaptation à l'eau.
    fn tick(&mut self, gfx: &Gfx, view: &RenderView) {
        self.ticks += 1;
        self.atlas.tick(gfx);
        let r = (self.random() - self.random()) * self.random() * self.random() * 0.1;
        self.torch_flicker_dx = ((self.torch_flicker_dx as f64 + r) * 0.9) as f32;
        self.torch_flicker += self.torch_flicker_dx - self.torch_flicker;
        if view.eye_in_water {
            self.counter_in_water = (self.counter_in_water + 1).min(600);
        } else {
            self.counter_in_water = self.counter_in_water.saturating_sub(10);
        }
    }

    /// Fluide à la position de la caméra (`ActiveRenderInfo.getFluidState`) : (eau, lave).
    fn camera_fluid(&self, world: &ClientWorld, eye: DVec3) -> (bool, bool) {
        use voxel_core::BlockGetter;
        let p = BlockPos::from_vec(eye);
        let f = self.tables.state(world.get(p)).fluid;
        if f.kind == 0 {
            return (false, false);
        }
        let above = self.tables.state(world.get(p.up())).fluid.kind == f.kind;
        let h = if above { 1.0 } else { f.height() as f64 };
        if eye.y >= p.y as f64 + h {
            return (false, false);
        }
        (f.kind == 1, f.kind == 2)
    }

    /// `ClientPlayerEntity.getWaterBrightness`.
    fn water_brightness(&self, in_water: bool) -> f32 {
        if !in_water {
            return 0.0;
        }
        let c = self.counter_in_water as f32;
        if c >= 600.0 {
            return 1.0;
        }
        let f2 = (c / 100.0).clamp(0.0, 1.0);
        let f3 = if c < 100.0 { 0.0 } else { ((c - 100.0) / 500.0).clamp(0.0, 1.0) };
        f2 * 0.6 + f3 * 0.4
    }

    /// Traite les évènements du monde (maillage asynchrone, envois GPU).
    pub fn prepare(&mut self, gfx: &Gfx, world: &mut ClientWorld, view: &RenderView) {
        self.entities.sync_skins(gfx, &self.g, world);
        self.frame_start = Instant::now();
        if let Some(t) = self.debug_time {
            world.day_time = t;
        }
        if let Some(r) = self.debug_rain {
            world.rain = r;
        }
        let mut view = view.clone();
        if self.debug_demo {
            demo::populate(world, &mut view);
        }
        if self.debug_demo && self.ticks.is_multiple_of(8) && self.last_demo_tick != self.ticks {
            self.last_demo_tick = self.ticks;
            if let Some(t) = view.target {
                use voxel_core::BlockGetter;
                self.spawn_block_break(t.up().up(), world.get(t));
                self.spawn_particles(ParticleKind::Flame, t.center() + DVec3::new(0.0, 1.5, 1.0), Vec3::splat(0.1), 0.0, 4);
                self.spawn_particles(ParticleKind::Smoke, t.center() + DVec3::new(0.0, 1.5, -1.0), Vec3::splat(0.1), 0.02, 4);
            }
        }
        if self.debug_underwater {
            demo::underwater(world, &mut view);
        }
        if view.third_person != 0 {
            third_person_camera(world, &mut view);
        }
        let (w, l) = self.camera_fluid(world, view.eye);
        view.eye_in_water |= w;
        view.eye_in_lava |= l;
        let view = &view;
        self.view_fluid = (view.eye_in_water, view.eye_in_lava);
        let now = Instant::now();
        self.tick_acc += now - self.last_tick;
        self.last_tick = now;
        let mut n = 0;
        while self.tick_acc >= Duration::from_millis(50) && n < 10 {
            self.tick_acc -= Duration::from_millis(50);
            self.tick(gfx, view);
            self.particles.tick(world);
            n += 1;
        }
        if n == 10 {
            self.tick_acc = Duration::ZERO;
        }
        // Options graphiques : remaillage complet si nécessaire.
        let s = &view.settings;
        let nether = view.dimension == Dimension::Nether;
        let opts = MeshOptions { smooth: s.smooth_lighting, fancy: s.fancy, nether };
        let remesh = opts != self.chunks.opts || view.dimension != self.dimension;
        if self.atlas.mips != s.mipmap_levels.min(4) + 1 {
            self.atlas.set_mip_levels(gfx, s.mipmap_levels.min(4));
            self.rebuild_terrain_group(gfx);
        }
        self.applied = Some(s.clone());
        self.update_shader_pack(gfx, s);
        self.dimension = view.dimension;
        self.chunks.opts = opts;
        let events = world.take_render_events();
        if remesh {
            self.chunks.mark_all(world);
        }
        self.chunks.handle_events(world, events);
        self.chunks.update(gfx, world, view.eye, s.render_distance);
        self.update_frame(gfx, world, view);
    }

    fn update_frame(&mut self, gfx: &Gfx, world: &ClientWorld, view: &RenderView) {
        let s = &view.settings;
        let dim = view.dimension;
        let pt = view.partial_tick;
        let angle = env::celestial_angle(world.day_time, pt, dim);
        let (w, h) = gfx.size();
        let mut fov = s.fov_degrees * view.fov_scale;
        if view.eye_in_water {
            fov = fov * 60.0 / 70.0;
        }
        let bob = if s.view_bobbing { bob_matrix(view.walk_dist, view.bob_amount) } else { Mat4::IDENTITY };
        let cam = Camera::new(view.eye, view.yaw, view.pitch, fov, w as f32 / h.max(1) as f32, bob);
        let reg = voxel_core::registry();
        let eye_block = BlockPos::from_vec(view.eye);
        let biome = reg.biome(world.biome_at(eye_block.offset(0, 0, 0)));
        let (bname, temp) = biome.map(|b| (b.name.as_str(), b.temperature)).unwrap_or(("plains", 0.8));
        let sky = if dim == Dimension::Overworld {
            env::sky_color(env::biome_sky_color(temp), angle, world.rain, world.thunder)
        } else {
            [0.0; 3]
        };
        let wb = self.water_brightness(view.eye_in_water);
        let fog_in = env::FogInput {
            dim,
            angle,
            rain: world.rain,
            thunder: world.thunder,
            render_distance: s.render_distance,
            sky,
            biome_fog: env::biome_fog_color(bname, dim),
            water_fog: env::biome_water_fog_color(bname),
            in_water: view.eye_in_water,
            in_lava: view.eye_in_lava,
            view_dir: cam.forward.into(),
            eye_y: view.eye.y,
            water_brightness: wb,
        };
        let fog = env::fog_color(&fog_in);
        self.clear = fog;
        // FogRenderer.setupFog : distances du ciel et du terrain.
        let far = (s.render_distance * 16) as f32;
        let near_fog = dim == Dimension::Nether;
        let terrain_far = (far - 16.0).max(32.0);
        let (fog_params, sky_end) = if view.eye_in_water {
            let mut dens = 0.05 - wb * wb * 0.03;
            if biome.map(|b| b.category == "swamp").unwrap_or(false) {
                dens += 0.005;
            }
            ([0.0, 1.0, 1.0, dens], far)
        } else if view.eye_in_lava {
            ([0.25, 1.0, 0.0, 0.0], 1.0)
        } else if near_fog {
            ([terrain_far * 0.05, terrain_far.min(192.0) * 0.5, 0.0, 0.0], far.min(192.0) * 0.5)
        } else {
            ([terrain_far * 0.75, terrain_far, 0.0, 0.0], far)
        };
        let globals = Globals {
            view_proj: cam.view_proj.to_cols_array_2d(),
            inv_view_proj: cam.view_proj.inverse().to_cols_array_2d(),
            fog_color: [fog[0], fog[1], fog[2], 1.0],
            fog: fog_params,
            sky_color: [sky[0], sky[1], sky[2], 1.0],
            misc: [sky_end, (view.eye.y - 63.0) as f32, self.ticks as f32 / 20.0, 0.0],
            viewport: [w as f32, h as f32, 1.0 / w.max(1) as f32, 1.0 / h.max(1) as f32],
        };
        gfx.queue.write_buffer(&self.g.globals_buffer, 0, bytemuck::bytes_of(&globals));
        // Lightmap (LightTexture) recalculée à chaque frame : jour/nuit sans remaillage.
        let sun = env::sun_brightness(env::celestial_angle(world.day_time, 1.0, dim), world.rain, world.thunder);
        if let Some(post) = &self.post {
            // Entrées des packs de shaders (même direction du soleil que `SkyRenderer`).
            let sun_dir = (Mat4::from_rotation_y(-90f32.to_radians()) * Mat4::from_rotation_x((angle * 360.0).to_radians()))
                .transform_vector3(Vec3::Y);
            let dim_id = match dim {
                Dimension::Overworld => 0.0,
                Dimension::Nether => 1.0,
                _ => 2.0,
            };
            let secs = self.ticks as f32 / 20.0 + self.tick_acc.as_secs_f32().min(0.05);
            let flag = |b: bool| if b { 1.0 } else { 0.0 };
            self.post_frame = postfx::PostUniform {
                resolution: [0.0; 4],
                scene_size: [0.0; 4],
                time: [secs, self.frames as f32, (world.day_time % 24000) as f32 / 24000.0, env::moon_phase(world.day_time, dim) as f32],
                camera_pos: [view.eye.x as f32, view.eye.y as f32, view.eye.z as f32, flag(view.eye_in_water)],
                camera_dir: [cam.forward.x, cam.forward.y, cam.forward.z, flag(view.eye_in_lava)],
                sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, angle],
                world: [world.rain, world.thunder, dim_id, sun],
                fog_color: globals.fog_color,
                sky_color: globals.sky_color,
                fog: fog_params,
                view_proj: globals.view_proj,
                inv_view_proj: globals.inv_view_proj,
                params: post.param_values(&s.shader_params),
            };
        }
        let lm = env::lightmap(dim, sun, self.torch_flicker, s.brightness, view.night_vision);
        gfx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.lightmap,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &lm,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64), rows_per_image: Some(16) },
            wgpu::Extent3d { width: 16, height: 16, depth_or_array_layers: 1 },
        );
        let clouds = sky::CloudFrame {
            eye: view.eye,
            time: self.ticks as f64 + (self.tick_acc.as_secs_f64() / 0.05).min(1.0),
            color: env::cloud_color(angle, world.rain, world.thunder),
            fancy: s.fancy,
            height: (dim == Dimension::Overworld && s.clouds).then_some(128.0),
        };
        self.sky.prepare_clouds(gfx, &clouds);
        self.sky.prepare(gfx, &sky::SkyFrame { dim, angle, rain: world.rain, moon_phase: env::moon_phase(world.day_time, dim) });
        self.chunks.cull(gfx, &cam, s.render_distance);
        let mut breaking: Vec<(BlockPos, u8)> = world.break_progress.iter().map(|(p, (_, st))| (*p, *st)).collect();
        if let Some(b) = view.breaking {
            breaking.retain(|x| x.0 != b.0);
            breaking.push(b);
        }
        let debug = debug_lines(world, view);
        self.overlay.prepare(gfx, &self.assets_ref.outlines, &self.tables, world, view.eye, view.target, &breaking, &debug);
        self.entities.batch.clear();
        self.entities.build(world, &self.tables, &cam, pt, view.local_entity, view.third_person, s.entity_shadows);
        let mut batch = std::mem::take(&mut self.entities.batch);
        let ents = &self.entities;
        self.particles.build(&mut batch, world, &cam, pt, |n| ents.has_texture(n));
        if dim == Dimension::Overworld {
            particles::build_weather(&mut batch, world, &cam, self.ticks, pt, world.rain, s.fancy);
        }
        self.entities.batch = batch;
        // Main en première personne : projection FOV 70 fixe (useFOVSetting = false).
        self.draw_hand = !view.hide_hand && view.third_person == 0;
        if self.draw_hand {
            let rot = Mat4::from_rotation_x(view.pitch.to_radians()) * Mat4::from_rotation_y((view.yaw + 180.0).to_radians());
            let hfov: f32 = if view.eye_in_water { 60.0 } else { 70.0 };
            let hproj = Mat4::perspective_infinite_reverse_rh(hfov.to_radians(), w as f32 / h.max(1) as f32, camera::NEAR);
            let mut hg = globals;
            hg.view_proj = (hproj * rot).to_cols_array_2d();
            hg.inv_view_proj = (hproj * rot).inverse().to_cols_array_2d();
            gfx.queue.write_buffer(&self.hand_globals, 0, bytemuck::bytes_of(&hg));
            let eb = BlockPos::from_vec(view.eye);
            let light = [world.block_light(eb) * 16, world.sky_light(eb) * 16];
            self.entities.build_hand(
                &rot,
                &bob,
                &view.held_item,
                view.swing_progress,
                view.equip_progress,
                view.use_ticks,
                light,
                &self.tables,
            );
        }
        self.entities.upload(gfx);
        self.camera = Some(cam);
    }

    /// Dessine le monde dans `target` (efface couleur + profondeur).
    pub fn render(
        &mut self,
        gfx: &Gfx,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        _world: &ClientWorld,
        _view: &RenderView,
    ) {
        let c = self.clear;
        // Pack de shaders actif : le monde est dessiné dans une texture intermédiaire, puis
        // post-traité vers `target`. Sans pack : rendu direct, aucune passe supplémentaire.
        let use_post = self.camera.is_some() && self.post.is_some();
        if use_post {
            if let Some(p) = self.post.as_mut() {
                p.ensure_size(gfx);
            }
        }
        let scene_target = if use_post { self.post.as_ref().and_then(|p| p.scene_view()).unwrap_or(target) } else { target };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("monde"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: scene_target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: c[0] as f64, g: c[1] as f64, b: c[2] as f64, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &gfx.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        if self.camera.is_none() {
            return;
        }
        self.sky.draw(&mut pass, &self.g.globals);
        pass.set_bind_group(0, &self.g.globals, &[]);
        pass.set_bind_group(1, &self.terrain.group, &[]);
        for layer in 0..3 {
            pass.set_pipeline(&self.terrain.pipelines[layer]);
            self.chunks.draw_layer(&mut pass, layer);
        }
        self.entities.draw(&mut pass, &self.g.globals, false);
        self.entities.draw(&mut pass, &self.g.globals, true);
        self.overlay.draw(&mut pass, &self.g.globals);
        pass.set_bind_group(0, &self.g.globals, &[]);
        pass.set_bind_group(1, &self.terrain.group, &[]);
        pass.set_pipeline(&self.terrain.pipelines[mesher::TRANSLUCENT]);
        self.chunks.draw_layer(&mut pass, mesher::TRANSLUCENT);
        self.sky.draw_clouds(&mut pass, &self.g.globals);
        drop(pass);
        if use_post {
            // La main est dessinée après le post-traitement : la profondeur lue par le pack
            // reste celle du monde (pas de brouillard ni de rayons appliqués à la main).
            if let Some(p) = self.post.as_ref() {
                if self.shader_bench && self.frames >= 600 && self.frames.is_multiple_of(300) {
                    // Mesure : 200 exécutions de la chaîne seule, GPU vidé avant et après.
                    let _ = gfx.device.poll(wgpu::Maintain::Wait);
                    let t = Instant::now();
                    let mut enc = gfx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("shaderpack bench") });
                    for _ in 0..200 {
                        p.run(gfx, &mut enc, &gfx.depth, target, &self.post_frame);
                    }
                    gfx.queue.submit(Some(enc.finish()));
                    let _ = gfx.device.poll(wgpu::Maintain::Wait);
                    let ms = t.elapsed().as_secs_f64() * 1000.0 / 200.0;
                    log::info!("shaderpack bench {} {}x{} : {ms:.3} ms par image", p.id, gfx.size().0, gfx.size().1);
                }
                p.run(gfx, encoder, &gfx.depth, target, &self.post_frame);
            }
        }
        if self.draw_hand {
            // Vanilla efface la profondeur avant de dessiner la main.
            let mut hp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gfx.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.entities.draw_hand(&mut hp, &self.hand_group);
        }
        self.stats.terrain = self.chunks.stats;
        self.stats.animated_sprites = self.atlas.animated_count();
        self.stats.cpu_frame_ms = self.frame_start.elapsed().as_secs_f64() * 1000.0;
        self.frames += 1;
        if self.frames.is_multiple_of(30) {
            let t = &self.stats.terrain;
            let wall = self.last_log.elapsed().as_secs_f64() * 1000.0 / 30.0;
            self.last_log = Instant::now();
            log::debug!(
                "rendu : frame {} ({wall:.2} ms/frame mur) {}x{} shaders {} visibles {} construites {} en attente {} draw calls {} quads {} maillage moyen {:.2} ms cpu {:.1} ms",
                self.frames,
                gfx.size().0,
                gfx.size().1,
                self.post.as_ref().map(|p| p.id.as_str()).unwrap_or("aucun"),
                t.visible_sections,
                t.built_sections,
                t.pending + t.in_flight,
                t.draw_calls,
                t.quads_drawn,
                t.mesh_ms_avg,
                self.stats.cpu_frame_ms
            );
        }
    }

    /// Particules de casse d'un bloc (`addBlockDestroyEffects`, 4x4x4 par boîte).
    pub fn spawn_block_break(&mut self, pos: BlockPos, state: BlockStateId) {
        let o = self.assets_ref.outlines.get(state as usize).cloned().unwrap_or_default();
        self.particles.block_break(&self.tables, &o, pos, state);
    }

    /// Particule de frappe sur la face `face` d'un bloc en cours de casse (`addBlockHitEffects`).
    pub fn spawn_block_hit(&mut self, pos: BlockPos, face: Direction, state: BlockStateId) {
        let o = self.assets_ref.outlines.get(state as usize).cloned().unwrap_or_default();
        self.particles.block_hit(&self.tables, &o, pos, face, state);
    }

    /// `count` particules autour de `pos` (dispersion gaussienne `spread`, vitesse `speed`),
    /// comme `ClientPlayNetHandler.handleParticles` ; count = 0 : une particule de vitesse `spread*speed`.
    pub fn spawn_particles(&mut self, kind: ParticleKind, pos: DVec3, spread: Vec3, speed: f32, count: u32) {
        if count == 0 {
            let v = (spread * speed).as_dvec3();
            self.particles.spawn(kind, pos, v);
            return;
        }
        let mut rng = env::JavaRandom::new(self.ticks as i64 ^ (pos.x * 31.0 + pos.z) as i64);
        for _ in 0..count.min(1000) {
            let o = DVec3::new(
                rng.next_gaussian() * spread.x as f64,
                rng.next_gaussian() * spread.y as f64,
                rng.next_gaussian() * spread.z as f64,
            );
            let v = DVec3::new(rng.next_gaussian(), rng.next_gaussian(), rng.next_gaussian()) * speed as f64;
            self.particles.spawn(kind, pos + o, v);
        }
    }

    /// Supprime toutes les particules (changement de monde).
    pub fn clear_particles(&mut self) {
        self.particles.clear();
    }

    /// Statistiques pour l'écran F3 : (sections rendues, sections totales, tâches en attente).
    pub fn stats(&self) -> (usize, usize, usize) {
        let t = &self.chunks.stats;
        (t.visible_sections, t.built_sections, t.pending + t.in_flight)
    }

    /// Statistiques détaillées (draw calls, quads, temps de maillage moyen...).
    pub fn detailed_stats(&self) -> RenderStats {
        self.stats
    }
}

/// Données d'assets gardées par le rendu (l'app ne passe `&Assets` qu'à la création).
struct AssetsRef {
    outlines: Vec<Vec<voxel_core::Aabb>>,
}

impl AssetsRef {
    fn new(assets: &Assets) -> Self {
        AssetsRef { outlines: assets.block_models.outlines.clone() }
    }
}

fn fluid_sprites(assets: &Assets) -> FluidSprites {
    let a = &assets.atlas;
    FluidSprites {
        water_still: a.sprite("block/water_still").clone(),
        water_flow: a.sprite("block/water_flow").clone(),
        lava_still: a.sprite("block/lava_still").clone(),
        lava_flow: a.sprite("block/lava_flow").clone(),
        water_overlay: a.sprite("block/water_overlay").clone(),
    }
}

/// Caméra 3e personne (`ActiveRenderInfo.update` + `calcCameraDistance(4.0)`) : recul de 4 blocs,
/// raccourci si un bloc est touché (boîte de ±0.1 autour du rayon) ; vue de face = yaw + 180, pitch inversé.
fn third_person_camera(world: &ClientWorld, view: &mut RenderView) {
    use voxel_core::BlockGetter;
    if view.third_person == 2 {
        view.yaw += 180.0;
        view.pitch = -view.pitch;
    }
    let back = -camera::look_dir(view.yaw, view.pitch).as_dvec3();
    let mut dist = 4.0f64;
    let mut boxes = Vec::new();
    let mut t = 0.0;
    while t <= 4.0 {
        let p = view.eye + back * t;
        boxes.clear();
        world.collect_collisions(&voxel_core::Aabb::new(p - DVec3::splat(0.1), p + DVec3::splat(0.1)), &mut boxes);
        if !boxes.is_empty() {
            dist = (t - 0.05).max(0.0);
            break;
        }
        t += 0.05;
    }
    view.eye += back * dist;
}

/// `GameRenderer.applyBobbing` : `walk` = distanceWalkedModified interpolée, `amount` = cameraYaw interpolé.
pub fn bob_matrix(walk: f32, amount: f32) -> Mat4 {
    if amount == 0.0 {
        return Mat4::IDENTITY;
    }
    let f1 = -walk * std::f32::consts::PI;
    Mat4::from_translation(Vec3::new(f1.sin() * amount * 0.5, -(f1.cos() * amount).abs(), 0.0))
        * Mat4::from_rotation_z((f1.sin() * amount * 3.0).to_radians())
        * Mat4::from_rotation_x(((f1 - 0.2).cos() * amount).abs().to_radians() * 5.0)
}

/// Lignes de debug F3 relatives à la caméra : bordures de chunks (`ChunkBorderDebugRenderer` :
/// coins des chunks voisins en rouge, arêtes du chunk courant tous les 2 blocs en jaune, sections
/// de 16 en bleu) et hitboxes (`EntityRendererManager.renderDebugBoundingBox` : boîte blanche,
/// hauteur des yeux en rouge, regard en bleu).
fn debug_lines(world: &ClientWorld, view: &RenderView) -> Vec<overlay::DebugLine> {
    let mut out: Vec<overlay::DebugLine> = Vec::new();
    let e = view.eye;
    let rel = |x: f64, y: f64, z: f64| [(x - e.x) as f32, (y - e.y) as f32, (z - e.z) as f32];
    if view.chunk_borders {
        let cx = (e.x / 16.0).floor() * 16.0;
        let cz = (e.z / 16.0).floor() * 16.0;
        let (y0, y1) = (0.0, 256.0);
        for dx in [-16.0, 0.0, 16.0, 32.0] {
            for dz in [-16.0, 0.0, 16.0, 32.0] {
                let current_corner = (dx == 0.0 || dx == 16.0) && (dz == 0.0 || dz == 16.0);
                if !current_corner {
                    out.push((rel(cx + dx, y0, cz + dz), rel(cx + dx, y1, cz + dz), 0));
                }
            }
        }
        for k in (0..=16).step_by(2) {
            let k = k as f64;
            let c = if k == 0.0 || k == 16.0 { 2 } else { 1 };
            for (x, z) in [(cx + k, cz), (cx + k, cz + 16.0), (cx, cz + k), (cx + 16.0, cz + k)] {
                out.push((rel(x, y0, z), rel(x, y1, z), c));
            }
        }
        let ey = e.y.floor();
        for y in (0..=256).step_by(2) {
            let yf = y as f64;
            // Lignes horizontales proches de la caméra (± 32 blocs) ; sections de 16 en bleu.
            if (yf - ey).abs() > 32.0 && y % 16 != 0 {
                continue;
            }
            let c = if y % 16 == 0 { 2 } else { 1 };
            let (a, b, cc, d) = ((cx, cz), (cx + 16.0, cz), (cx + 16.0, cz + 16.0), (cx, cz + 16.0));
            for (p, q) in [(a, b), (b, cc), (cc, d), (d, a)] {
                out.push((rel(p.0, yf, p.1), rel(q.0, yf, q.1), c));
            }
        }
    }
    if view.hitboxes {
        for ent in world.entities.values() {
            if Some(ent.id) == view.local_entity && view.third_person == 0 {
                continue;
            }
            let p = ent.render_pos(view.partial_tick);
            if p.distance_squared(e) > 64.0 * 64.0 {
                continue;
            }
            let (w, h) = crate::game::player::entity_size(&ent.kind);
            let (hw, h) = (w / 2.0, h);
            let mn = p - DVec3::new(hw, 0.0, hw);
            let mx = p + DVec3::new(hw, h, hw);
            let c = |i: u32| {
                rel(if i & 1 != 0 { mx.x } else { mn.x }, if i & 2 != 0 { mx.y } else { mn.y }, if i & 4 != 0 { mx.z } else { mn.z })
            };
            for (i, j) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                out.push((c(i), c(j), 3));
            }
            let eye_y = p.y + h * 0.85;
            let (a, b, cc, d) = ((mn.x, mn.z), (mx.x, mn.z), (mx.x, mx.z), (mn.x, mx.z));
            for (q, r) in [(a, b), (b, cc), (cc, d), (d, a)] {
                out.push((rel(q.0, eye_y, q.1), rel(r.0, eye_y, r.1), 0));
            }
            let look = crate::render::camera::look_dir(ent.head_yaw, ent.pitch).as_dvec3();
            let from = DVec3::new(p.x, eye_y, p.z);
            let to = from + look * 2.0;
            out.push((rel(from.x, from.y, from.z), rel(to.x, to.y, to.z), 2));
        }
    }
    out
}
