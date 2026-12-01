//! Rendu du ciel (WorldRenderer.renderSky / renderSkyEnd 1.16.5) : plan de ciel, vide, lever/coucher,
//! soleil, lune (phases), étoiles. Le plan est évalué par pixel (intersection exacte du plan vanilla).
use super::env;
use super::gpu::{self, GpuCtx};
use crate::gfx::Gfx;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use voxel_assets::Assets;
use voxel_core::Dimension;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SkyVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tex {
    White,
    Sun,
    Moon,
    End,
}

pub struct SkyFrame {
    pub dim: Dimension,
    pub angle: f32,
    pub rain: f32,
    pub moon_phase: u32,
}

pub struct SkyRenderer {
    plane: wgpu::RenderPipeline,
    alpha: wgpu::RenderPipeline,
    additive: wgpu::RenderPipeline,
    groups: Vec<(Tex, wgpu::BindGroup)>,
    vbuf: wgpu::Buffer,
    cap: u64,
    stars: Vec<[f32; 3]>,
    draws: Vec<(bool, Tex, u32, u32)>,
    draw_plane: bool,
    cloud_depth: wgpu::RenderPipeline,
    cloud_color: wgpu::RenderPipeline,
    cloud_group: wgpu::BindGroup,
    cloud_buf: wgpu::Buffer,
    cloud_cap: u64,
    cloud_count: u32,
    cloud_fancy: bool,
}

/// Paramètres des nuages pour une frame.
pub struct CloudFrame {
    pub eye: glam::DVec3,
    /// Ticks de rendu + fraction (défilement 0.03 bloc/tick).
    pub time: f64,
    pub color: [f32; 3],
    pub fancy: bool,
    /// Hauteur des nuages (128 dans l'Overworld 1.16.5) ; None = pas de nuages.
    pub height: Option<f32>,
}

impl SkyRenderer {
    pub fn new(gfx: &Gfx, g: &GpuCtx, assets: &Assets) -> Self {
        let shader = gfx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/sky.wgsl").into()),
        });
        let layout0 = gfx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky0"),
            bind_group_layouts: &[&g.globals_layout],
            push_constant_ranges: &[],
        });
        let plane = gpu::pipeline(gfx, &layout0, &shader, "vs_fullscreen", "fs_sky_plane", &[], None, gpu::DepthMode::None, None);
        let layout1 = gfx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky1"),
            bind_group_layouts: &[&g.globals_layout, &g.texture_layout],
            push_constant_ranges: &[],
        });
        let vl = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkyVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4],
        };
        let alpha = gpu::pipeline(
            gfx,
            &layout1,
            &shader,
            "vs_object",
            "fs_object",
            std::slice::from_ref(&vl),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            gpu::DepthMode::None,
            None,
        );
        let add = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let additive = gpu::pipeline(
            gfx,
            &layout1,
            &shader,
            "vs_object",
            "fs_object",
            std::slice::from_ref(&vl),
            Some(add),
            gpu::DepthMode::None,
            None,
        );
        let cloud_depth = gpu::pipeline_ex(
            gfx,
            &layout1,
            &shader,
            "vs_cloud",
            "fs_cloud",
            std::slice::from_ref(&vl),
            None,
            gpu::DepthMode::TestWrite,
            None,
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::ColorWrites::empty(),
        );
        let cloud_blend = wgpu::BlendState {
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
        let cloud_color =
            gpu::pipeline(gfx, &layout1, &shader, "vs_cloud", "fs_cloud", &[vl], Some(cloud_blend), gpu::DepthMode::TestWrite, None);
        let cloud_group = g.texture_group(gfx, assets.texture("environment/clouds"), true, "nuages");
        let cloud_cap = 1 << 20;
        let cloud_buf = gfx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nuages"),
            size: cloud_cap,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let white = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        let groups = vec![
            (Tex::White, g.texture_group(gfx, &white, false, "blanc")),
            (Tex::Sun, g.texture_group(gfx, assets.texture("environment/sun"), false, "soleil")),
            (Tex::Moon, g.texture_group(gfx, assets.texture("environment/moon_phases"), false, "lune")),
            (Tex::End, g.texture_group(gfx, assets.texture("environment/end_sky"), true, "ciel End")),
        ];
        let cap = 64 * 1024;
        let vbuf = gfx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ciel"),
            size: cap,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        SkyRenderer {
            plane,
            alpha,
            additive,
            groups,
            vbuf,
            cap,
            stars: env::star_quads(),
            draws: Vec::new(),
            draw_plane: false,
            cloud_depth,
            cloud_color,
            cloud_group,
            cloud_buf,
            cloud_cap,
            cloud_count: 0,
            cloud_fancy: true,
        }
    }

    pub fn prepare(&mut self, gfx: &Gfx, f: &SkyFrame) {
        self.draws.clear();
        let mut v: Vec<SkyVertex> = Vec::new();
        let push = |v: &mut Vec<SkyVertex>, draws: &mut Vec<(bool, Tex, u32, u32)>, additive: bool, tex: Tex, verts: Vec<SkyVertex>| {
            let start = v.len() as u32;
            v.extend(verts);
            draws.push((additive, tex, start, v.len() as u32));
        };
        self.draw_plane = f.dim == Dimension::Overworld;
        match f.dim {
            Dimension::End => {
                // renderSkyEnd : 6 faces texturées (×16), couleur (40,40,40).
                let c = [40.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0, 1.0];
                let mut verts = Vec::new();
                for i in 0..6 {
                    let m = match i {
                        1 => Mat4::from_rotation_x(90f32.to_radians()),
                        2 => Mat4::from_rotation_x(-90f32.to_radians()),
                        3 => Mat4::from_rotation_x(180f32.to_radians()),
                        4 => Mat4::from_rotation_z(90f32.to_radians()),
                        5 => Mat4::from_rotation_z(-90f32.to_radians()),
                        _ => Mat4::IDENTITY,
                    };
                    let q = [
                        ([-100.0, -100.0, -100.0], [0.0, 0.0]),
                        ([-100.0, -100.0, 100.0], [0.0, 16.0]),
                        ([100.0, -100.0, 100.0], [16.0, 16.0]),
                        ([100.0, -100.0, -100.0], [16.0, 0.0]),
                    ];
                    let pts: Vec<SkyVertex> =
                        q.iter().map(|(p, uv)| SkyVertex { pos: m.transform_point3(Vec3::from(*p)).into(), uv: *uv, color: c }).collect();
                    verts.extend(quad(&pts));
                }
                push(&mut v, &mut self.draws, false, Tex::End, verts);
            }
            Dimension::Nether => {}
            Dimension::Overworld => {
                let angle = f.angle;
                if let Some(s) = env::sunrise_color(angle) {
                    let flip = if (angle * std::f32::consts::TAU).sin() < 0.0 { 180f32 } else { 0.0 };
                    let m = Mat4::from_rotation_x(90f32.to_radians())
                        * Mat4::from_rotation_z(flip.to_radians())
                        * Mat4::from_rotation_z(90f32.to_radians());
                    let center = SkyVertex { pos: m.transform_point3(Vec3::new(0.0, 100.0, 0.0)).into(), uv: [0.0; 2], color: s };
                    let ring: Vec<SkyVertex> = (0..=16)
                        .map(|j| {
                            let a = j as f32 * std::f32::consts::TAU / 16.0;
                            let (sn, cs) = (a.sin(), a.cos());
                            SkyVertex {
                                pos: m.transform_point3(Vec3::new(sn * 120.0, cs * 120.0, -cs * 40.0 * s[3])).into(),
                                uv: [0.0; 2],
                                color: [s[0], s[1], s[2], 0.0],
                            }
                        })
                        .collect();
                    let mut tris = Vec::new();
                    for w in ring.windows(2) {
                        tris.extend([center, w[0], w[1]]);
                    }
                    push(&mut v, &mut self.draws, false, Tex::White, tris);
                }
                let m = Mat4::from_rotation_y(-90f32.to_radians()) * Mat4::from_rotation_x((angle * 360.0).to_radians());
                let a = 1.0 - f.rain;
                let tp = |p: [f32; 3]| -> [f32; 3] { m.transform_point3(Vec3::from(p)).into() };
                let s = 30.0;
                let sun = [
                    ([-s, 100.0, -s], [0.0, 0.0]),
                    ([s, 100.0, -s], [1.0, 0.0]),
                    ([s, 100.0, s], [1.0, 1.0]),
                    ([-s, 100.0, s], [0.0, 1.0]),
                ];
                let sun: Vec<SkyVertex> = sun.iter().map(|(p, uv)| SkyVertex { pos: tp(*p), uv: *uv, color: [1.0, 1.0, 1.0, a] }).collect();
                push(&mut v, &mut self.draws, true, Tex::Sun, quad(&sun).to_vec());
                let k = f.moon_phase;
                let (l, i1) = ((k % 4) as f32, (k / 4 % 2) as f32);
                let (u0, v0, u1, v1) = (l / 4.0, i1 / 2.0, (l + 1.0) / 4.0, (i1 + 1.0) / 2.0);
                let s = 20.0;
                let moon =
                    [([-s, -100.0, s], [u1, v1]), ([s, -100.0, s], [u0, v1]), ([s, -100.0, -s], [u0, v0]), ([-s, -100.0, -s], [u1, v0])];
                let moon: Vec<SkyVertex> =
                    moon.iter().map(|(p, uv)| SkyVertex { pos: tp(*p), uv: *uv, color: [1.0, 1.0, 1.0, a] }).collect();
                push(&mut v, &mut self.draws, true, Tex::Moon, quad(&moon).to_vec());
                let b = env::star_brightness(angle) * a;
                if b > 0.0 {
                    let stars: Vec<SkyVertex> =
                        self.stars.iter().map(|p| SkyVertex { pos: tp(*p), uv: [0.0; 2], color: [b, b, b, b] }).collect();
                    let mut tris = Vec::with_capacity(stars.len() / 4 * 6);
                    for q in stars.chunks(4) {
                        tris.extend(quad(q));
                    }
                    push(&mut v, &mut self.draws, true, Tex::White, tris);
                }
            }
        }
        let bytes: &[u8] = bytemuck::cast_slice(&v);
        if bytes.len() as u64 > self.cap {
            self.cap = (bytes.len() as u64).next_power_of_two();
            self.vbuf = gfx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ciel"),
                size: self.cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !bytes.is_empty() {
            gfx.queue.write_buffer(&self.vbuf, 0, bytes);
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, globals: &wgpu::BindGroup) {
        pass.set_bind_group(0, globals, &[]);
        if self.draw_plane {
            pass.set_pipeline(&self.plane);
            pass.draw(0..3, 0..1);
        }
        pass.set_vertex_buffer(0, self.vbuf.slice(..));
        for (additive, tex, a, b) in &self.draws {
            pass.set_pipeline(if *additive { &self.additive } else { &self.alpha });
            let bg = &self.groups.iter().find(|g| g.0 == *tex).unwrap().1;
            pass.set_bind_group(1, bg, &[]);
            pass.draw(*a..*b, 0..1);
        }
    }
}

impl SkyRenderer {
    /// `WorldRenderer.renderClouds` / `drawClouds` 1.16.5.
    pub fn prepare_clouds(&mut self, gfx: &Gfx, f: &CloudFrame) {
        self.cloud_count = 0;
        let Some(height) = f.height else { return };
        let d1 = f.time * 0.03;
        let mut d2 = (f.eye.x + d1) / 12.0;
        let d3 = height as f64 - f.eye.y + 0.33;
        let mut d4 = f.eye.z / 12.0 + 0.33;
        d2 -= (d2 / 2048.0).floor() * 2048.0;
        d4 -= (d4 / 2048.0).floor() * 2048.0;
        let (ix, iz) = (d2.floor(), d4.floor());
        let fx = (d2 - ix) as f32;
        let fy = ((d3 / 4.0 - (d3 / 4.0).floor()) * 4.0) as f32;
        let fz = (d4 - iz) as f32;
        let (u0, v0) = ((ix as f32) / 256.0, (iz as f32) / 256.0);
        let k = 1.0 / 256.0;
        let f17 = ((d3 / 4.0).floor() * 4.0) as f32;
        let c = f.color;
        let col = |m: f32| [c[0] * m, c[1] * m, c[2] * m, 0.8];
        // Transformation vanilla : scale(12, 1, 12) puis translate(-fx, fy, -fz).
        let tr = |x: f32, y: f32, z: f32| [12.0 * (x - fx), y + fy, 12.0 * (z - fz)];
        let mut v: Vec<SkyVertex> = Vec::new();
        let q = |v: &mut Vec<SkyVertex>, pts: [[f32; 3]; 4], uvs: [[f32; 2]; 4], color: [f32; 4]| {
            let p: Vec<SkyVertex> = (0..4).map(|i| SkyVertex { pos: tr(pts[i][0], pts[i][1], pts[i][2]), uv: uvs[i], color }).collect();
            v.extend(quad(&p));
        };
        let uv = |x: f32, z: f32| [x * k + u0, z * k + v0];
        let e = 9.765625e-4f32;
        if f.fancy {
            for kx in -3..=4 {
                for lz in -3..=4 {
                    let (x0, z0) = ((kx * 8) as f32, (lz * 8) as f32);
                    if f17 > -5.0 {
                        let y = f17;
                        q(
                            &mut v,
                            [[x0, y, z0 + 8.0], [x0 + 8.0, y, z0 + 8.0], [x0 + 8.0, y, z0], [x0, y, z0]],
                            [uv(x0, z0 + 8.0), uv(x0 + 8.0, z0 + 8.0), uv(x0 + 8.0, z0), uv(x0, z0)],
                            col(0.7),
                        );
                    }
                    if f17 <= 5.0 {
                        let y = f17 + 4.0 - e;
                        q(
                            &mut v,
                            [[x0, y, z0 + 8.0], [x0 + 8.0, y, z0 + 8.0], [x0 + 8.0, y, z0], [x0, y, z0]],
                            [uv(x0, z0 + 8.0), uv(x0 + 8.0, z0 + 8.0), uv(x0 + 8.0, z0), uv(x0, z0)],
                            col(1.0),
                        );
                    }
                    for i in 0..8 {
                        let fi = i as f32;
                        if kx > -1 {
                            let x = x0 + fi;
                            let u = x0 + fi + 0.5;
                            q(
                                &mut v,
                                [[x, f17, z0 + 8.0], [x, f17 + 4.0, z0 + 8.0], [x, f17 + 4.0, z0], [x, f17, z0]],
                                [uv(u, z0 + 8.0), uv(u, z0 + 8.0), uv(u, z0), uv(u, z0)],
                                col(0.9),
                            );
                        }
                        if kx <= 1 {
                            let x = x0 + fi + 1.0 - e;
                            let u = x0 + fi + 0.5;
                            q(
                                &mut v,
                                [[x, f17, z0 + 8.0], [x, f17 + 4.0, z0 + 8.0], [x, f17 + 4.0, z0], [x, f17, z0]],
                                [uv(u, z0 + 8.0), uv(u, z0 + 8.0), uv(u, z0), uv(u, z0)],
                                col(0.9),
                            );
                        }
                        if lz > -1 {
                            let z = z0 + fi;
                            let w = z0 + fi + 0.5;
                            q(
                                &mut v,
                                [[x0, f17 + 4.0, z], [x0 + 8.0, f17 + 4.0, z], [x0 + 8.0, f17, z], [x0, f17, z]],
                                [uv(x0, w), uv(x0 + 8.0, w), uv(x0 + 8.0, w), uv(x0, w)],
                                col(0.8),
                            );
                        }
                        if lz <= 1 {
                            let z = z0 + fi + 1.0 - e;
                            let w = z0 + fi + 0.5;
                            q(
                                &mut v,
                                [[x0, f17 + 4.0, z], [x0 + 8.0, f17 + 4.0, z], [x0 + 8.0, f17, z], [x0, f17, z]],
                                [uv(x0, w), uv(x0 + 8.0, w), uv(x0 + 8.0, w), uv(x0, w)],
                                col(0.8),
                            );
                        }
                    }
                }
            }
        } else {
            for l1 in [-32.0f32, 0.0] {
                for i2 in [-32.0f32, 0.0] {
                    q(
                        &mut v,
                        [[l1, f17, i2 + 32.0], [l1 + 32.0, f17, i2 + 32.0], [l1 + 32.0, f17, i2], [l1, f17, i2]],
                        [uv(l1, i2 + 32.0), uv(l1 + 32.0, i2 + 32.0), uv(l1 + 32.0, i2), uv(l1, i2)],
                        col(1.0),
                    );
                }
            }
        }
        let bytes: &[u8] = bytemuck::cast_slice(&v);
        if bytes.len() as u64 > self.cloud_cap {
            self.cloud_cap = (bytes.len() as u64).next_power_of_two();
            self.cloud_buf = gfx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("nuages"),
                size: self.cloud_cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        gfx.queue.write_buffer(&self.cloud_buf, 0, bytes);
        self.cloud_count = v.len() as u32;
        self.cloud_fancy = f.fancy;
    }

    pub fn draw_clouds(&self, pass: &mut wgpu::RenderPass<'_>, globals: &wgpu::BindGroup) {
        if self.cloud_count == 0 {
            return;
        }
        pass.set_bind_group(0, globals, &[]);
        pass.set_bind_group(1, &self.cloud_group, &[]);
        pass.set_vertex_buffer(0, self.cloud_buf.slice(..));
        if self.cloud_fancy {
            pass.set_pipeline(&self.cloud_depth);
            pass.draw(0..self.cloud_count, 0..1);
        }
        pass.set_pipeline(&self.cloud_color);
        pass.draw(0..self.cloud_count, 0..1);
    }
}

/// Quad (4 sommets) → 2 triangles.
pub fn quad<T: Copy>(q: &[T]) -> [T; 6] {
    [q[0], q[1], q[2], q[0], q[2], q[3]]
}
