//! Contour noir du bloc visé (`WorldRenderer.drawSelectionBox`) et étapes de casse
//! (`renderBlockDamage`, RenderType crumbling : blend DST_COLOR/SRC_COLOR, décalage de profondeur).
use super::blockinfo::BlockTables;
use super::gpu::{self, DepthMode, GpuCtx};
use crate::game::world::ClientWorld;
use crate::gfx::Gfx;
use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use voxel_assets::Assets;
use voxel_core::{BlockGetter, BlockPos, Direction};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineVertex {
    a: [f32; 3],
    b: [f32; 3],
    p: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CrumbleVertex {
    pos: [f32; 3],
    uv: [f32; 2],
}

pub struct OverlayRenderer {
    line: wgpu::RenderPipeline,
    crumble: wgpu::RenderPipeline,
    stages: Vec<wgpu::BindGroup>,
    line_buf: wgpu::Buffer,
    crumble_buf: wgpu::Buffer,
    line_count: u32,
    crumble_draws: Vec<(usize, u32, u32)>,
}

const MAX_LINES: u64 = 4096;

/// Segment de debug relatif à la caméra et sa couleur (0 rouge, 1 jaune, 2 bleu, 3 blanc).
pub type DebugLine = ([f32; 3], [f32; 3], u8);
const MAX_CRUMBLE: u64 = 16384;

/// Image d'un nom de texture : hors atlas si présente, sinon découpée dans l'atlas.
pub fn texture_or_sprite(assets: &Assets, name: &str) -> image::RgbaImage {
    if let Some(t) = assets.textures.get(name) {
        return t.clone();
    }
    if assets.atlas.has(name) {
        let s = assets.atlas.sprite(name);
        return image::imageops::crop_imm(&assets.atlas.image, s.x, s.y, s.w, s.h).to_image();
    }
    assets.texture(name).clone()
}

impl OverlayRenderer {
    pub fn new(gfx: &Gfx, g: &GpuCtx, assets: &Assets) -> Self {
        let d = &gfx.device;
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/overlay.wgsl").into()),
        });
        let l0 = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lignes"),
            bind_group_layouts: &[&g.globals_layout],
            push_constant_ranges: &[],
        });
        let lv = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4],
        };
        let line =
            gpu::pipeline(gfx, &l0, &shader, "vs_line", "fs_line", &[lv], Some(wgpu::BlendState::ALPHA_BLENDING), DepthMode::Test, None);
        let l1 = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("casse"),
            bind_group_layouts: &[&g.globals_layout, &g.texture_layout],
            push_constant_ranges: &[],
        });
        let cv = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<CrumbleVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
        };
        let mul = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let crumble =
            gpu::pipeline(gfx, &l1, &shader, "vs_crumble", "fs_crumble", &[cv], Some(mul), DepthMode::TestBiased, Some(wgpu::Face::Back));
        let stages =
            (0..10).map(|i| g.texture_group(gfx, &texture_or_sprite(assets, &format!("block/destroy_stage_{i}")), true, "casse")).collect();
        let line_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("contour"),
            size: MAX_LINES * 6 * 40,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let crumble_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("casse"),
            size: MAX_CRUMBLE * 20,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        OverlayRenderer { line, crumble, stages, line_buf, crumble_buf, line_count: 0, crumble_draws: Vec::new() }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        gfx: &Gfx,
        outlines: &[Vec<voxel_core::Aabb>],
        tables: &BlockTables,
        world: &ClientWorld,
        eye: DVec3,
        target: Option<BlockPos>,
        breaking: &[(BlockPos, u8)],
        debug: &[DebugLine],
    ) {
        let mut lines: Vec<LineVertex> = Vec::new();
        let (w, _) = gfx.size();
        let half = (2.5f32).max(w as f32 / 1920.0 * 2.5) * 0.5;
        // Lignes de debug F3 (bordures de chunks, hitboxes) : fines et colorées.
        for &(a, b, color) in debug {
            let v = |side: f32, end: f32| LineVertex { a, b, p: [side, end, half * 0.5, 1.0 + color as f32] };
            lines.extend([v(-1.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(-1.0, 0.0), v(1.0, 1.0), v(-1.0, 1.0)]);
        }
        if let Some(p) = target {
            let state = world.get(p);
            // Décalage aléatoire (fleurs, herbes) appliqué aussi au contour, comme vanilla.
            let off = tables.model(state, p).offset.offset_at(p);
            let off = DVec3::new(off[0] as f64, off[1] as f64, off[2] as f64);
            for b in outlines.get(state as usize).map(|v| v.as_slice()).unwrap_or(&[]) {
                let o = p.as_dvec3() - eye + off;
                let mn = (b.min + o).as_vec3();
                let mx = (b.max + o).as_vec3();
                let c = |i: u32| {
                    [if i & 1 != 0 { mx.x } else { mn.x }, if i & 2 != 0 { mx.y } else { mn.y }, if i & 4 != 0 { mx.z } else { mn.z }]
                };
                for (i, j) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                    let (a, b) = (c(i), c(j));
                    let v = |side: f32, end: f32| LineVertex { a, b, p: [side, end, half, 0.4] };
                    lines.extend([v(-1.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(-1.0, 0.0), v(1.0, 1.0), v(-1.0, 1.0)]);
                }
            }
        }
        lines.truncate((MAX_LINES * 6) as usize);
        self.line_count = lines.len() as u32;
        if !lines.is_empty() {
            gfx.queue.write_buffer(&self.line_buf, 0, bytemuck::cast_slice(&lines));
        }
        // Étapes de casse : faces du modèle (culling contre voisins opaques), UV projetées.
        let mut verts: Vec<CrumbleVertex> = Vec::new();
        self.crumble_draws.clear();
        for &(p, stage) in breaking {
            let state = world.get(p);
            if voxel_core::registry().is_air(state) {
                continue;
            }
            let start = verts.len() as u32;
            let model = tables.model(state, p);
            let o = p.as_dvec3() - eye;
            for q in &model.quads {
                if let Some(c) = q.cull {
                    let n = tables.state(world.get(p.relative(c)));
                    if n.occludes & (1 << c.opposite().index()) != 0 {
                        continue;
                    }
                }
                let uv = |v: [f32; 3]| -> [f32; 2] {
                    let (x, y, z) = (v[0] + p.x as f32, v[1] + p.y as f32, v[2] + p.z as f32);
                    match q.face {
                        Direction::Up => [x, z],
                        Direction::Down => [x, -z],
                        Direction::North => [-x, -y],
                        Direction::South => [x, -y],
                        Direction::West => [z, -y],
                        Direction::East => [-z, -y],
                    }
                };
                let pv: Vec<CrumbleVertex> = q
                    .pos
                    .iter()
                    .map(|v| CrumbleVertex {
                        pos: [(v[0] as f64 + o.x) as f32, (v[1] as f64 + o.y) as f32, (v[2] as f64 + o.z) as f32],
                        uv: uv(*v),
                    })
                    .collect();
                verts.extend(super::sky::quad(&pv));
            }
            if verts.len() as u64 > MAX_CRUMBLE {
                verts.truncate(start as usize);
                break;
            }
            self.crumble_draws.push((stage.min(9) as usize, start, verts.len() as u32));
        }
        if !verts.is_empty() {
            gfx.queue.write_buffer(&self.crumble_buf, 0, bytemuck::cast_slice(&verts));
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, globals: &wgpu::BindGroup) {
        pass.set_bind_group(0, globals, &[]);
        if !self.crumble_draws.is_empty() {
            pass.set_pipeline(&self.crumble);
            pass.set_vertex_buffer(0, self.crumble_buf.slice(..));
            for (stage, a, b) in &self.crumble_draws {
                pass.set_bind_group(1, &self.stages[*stage], &[]);
                pass.draw(*a..*b, 0..1);
            }
        }
        if self.line_count > 0 {
            pass.set_pipeline(&self.line);
            pass.set_vertex_buffer(0, self.line_buf.slice(..));
            pass.draw(0..self.line_count, 0..1);
        }
    }
}
