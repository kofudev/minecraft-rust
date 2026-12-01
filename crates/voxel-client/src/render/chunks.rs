//! Sections de terrain : file de maillage priorisée par distance, threads de travail bornés,
//! annulation par version, envoi GPU budgété, frustum culling et tri des translucides.
use super::camera::Camera;
use super::mesher::{mesh_section, sort_translucent, MeshContext, MeshInput, MeshOptions, SectionMesh, TerrainVertex, LAYERS, TRANSLUCENT};
use crate::game::world::{ClientWorld, RenderEvent};
use crossbeam_channel::{Receiver, Sender};
use glam::{DVec3, Vec3};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use voxel_core::{ChunkPos, SectionPos};
use wgpu::util::DeviceExt;

enum Job {
    Mesh { pos: SectionPos, version: u64, input: MeshInput, opts: MeshOptions, cam: [f32; 3], ctx: Arc<MeshContext> },
    Sort { pos: SectionPos, version: u64, data: Arc<Translucent>, cam: [f32; 3] },
}

enum JobResult {
    Mesh { pos: SectionPos, version: u64, mesh: SectionMesh, sorted: Vec<TerrainVertex>, time: Duration },
    Sort { pos: SectionPos, version: u64, sorted: Vec<TerrainVertex> },
}

/// Quads translucides gardés sur CPU pour les re-tris.
struct Translucent {
    verts: Vec<TerrainVertex>,
    centers: Vec<[f32; 3]>,
}

struct GpuSection {
    buffer: wgpu::Buffer,
    /// Premier sommet et nombre de quads par couche.
    base: [u32; LAYERS],
    quads: [u32; LAYERS],
    version: u64,
    translucent: Option<Arc<Translucent>>,
    sorted_at: DVec3,
    sort_pending: bool,
}

/// Statistiques détaillées du rendu de terrain.
#[derive(Clone, Copy, Debug, Default)]
pub struct TerrainStats {
    pub visible_sections: usize,
    pub built_sections: usize,
    pub pending: usize,
    pub in_flight: usize,
    pub draw_calls: usize,
    pub quads_drawn: usize,
    pub meshed_total: u64,
    /// Temps moyen de maillage d'une section non vide (ms).
    pub mesh_ms_avg: f64,
    pub gpu_bytes: u64,
}

pub struct ChunkRenderer {
    ctx: Arc<MeshContext>,
    jobs: Sender<Job>,
    results: Receiver<JobResult>,
    _workers: Vec<std::thread::JoinHandle<()>>,
    max_in_flight: usize,
    sections: FxHashMap<SectionPos, GpuSection>,
    versions: FxHashMap<SectionPos, u64>,
    pending: FxHashSet<SectionPos>,
    in_flight: FxHashMap<SectionPos, u64>,
    next_version: u64,
    index_buffer: Option<wgpu::Buffer>,
    index_quads: u32,
    instance_buffer: Option<wgpu::Buffer>,
    instance_cap: usize,
    /// Sections visibles cette frame (proche → loin) et leur index d'instance.
    visible: Vec<SectionPos>,
    last_cam_block: (i64, i64, i64),
    pub opts: MeshOptions,
    pub stats: TerrainStats,
    mesh_time_total: Duration,
    mesh_count_nonempty: u64,
}

impl ChunkRenderer {
    pub fn new(ctx: Arc<MeshContext>, opts: MeshOptions) -> Self {
        let (jobs, job_rx) = crossbeam_channel::unbounded::<Job>();
        let (res_tx, results) = crossbeam_channel::unbounded::<JobResult>();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let n = cores.saturating_sub(2).clamp(1, 3);
        let workers = (0..n)
            .map(|i| {
                let rx = job_rx.clone();
                let tx = res_tx.clone();
                std::thread::Builder::new().name(format!("maillage-{i}")).spawn(move || worker(rx, tx)).expect("thread de maillage")
            })
            .collect();
        log::info!("rendu : {n} threads de maillage");
        ChunkRenderer {
            ctx,
            jobs,
            results,
            _workers: workers,
            max_in_flight: n * 16,
            sections: FxHashMap::default(),
            versions: FxHashMap::default(),
            pending: FxHashSet::default(),
            in_flight: FxHashMap::default(),
            next_version: 1,
            index_buffer: None,
            index_quads: 0,
            instance_buffer: None,
            instance_cap: 0,
            visible: Vec::new(),
            last_cam_block: (i64::MIN, 0, 0),
            opts,
            stats: TerrainStats::default(),
            mesh_time_total: Duration::ZERO,
            mesh_count_nonempty: 0,
        }
    }

    pub fn set_context(&mut self, ctx: Arc<MeshContext>) {
        self.ctx = ctx;
    }

    fn mark(&mut self, s: SectionPos) {
        if !(0..16).contains(&s.y) {
            return;
        }
        self.next_version += 1;
        self.versions.insert(s, self.next_version);
        self.pending.insert(s);
    }

    pub fn mark_all(&mut self, world: &ClientWorld) {
        for c in world.chunks.keys() {
            for y in 0..16 {
                self.mark(SectionPos::new(c.x, y, c.z));
            }
        }
    }

    fn remove_chunk(&mut self, c: ChunkPos) {
        for y in 0..16 {
            let s = SectionPos::new(c.x, y, c.z);
            self.sections.remove(&s);
            self.versions.remove(&s);
            self.pending.remove(&s);
        }
    }

    pub fn clear(&mut self) {
        self.sections.clear();
        self.versions.clear();
        self.pending.clear();
    }

    pub fn handle_events(&mut self, world: &ClientWorld, events: Vec<RenderEvent>) {
        for e in events {
            match e {
                RenderEvent::ChunkLoaded(c) => {
                    for y in 0..16 {
                        self.mark(SectionPos::new(c.x, y, c.z));
                    }
                }
                RenderEvent::ChunkUnloaded(c) => self.remove_chunk(c),
                RenderEvent::SectionDirty(s) => self.mark(s),
                RenderEvent::All => self.mark_all(world),
            }
        }
    }

    fn ready(world: &ClientWorld, c: ChunkPos) -> bool {
        world.chunks.contains_key(&c)
            && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().all(|&(dx, dz)| world.chunks.contains_key(&c.offset(dx, dz)))
    }

    /// Reçoit les maillages terminés (budget par frame) puis distribue de nouveaux travaux.
    pub fn update(&mut self, gfx: &crate::gfx::Gfx, world: &ClientWorld, eye: DVec3, render_distance: u32) {
        let start = Instant::now();
        let mut uploaded_bytes = 0usize;
        // Budget d'envoi : 8 Mio ou 6 ms par frame.
        while uploaded_bytes < 8 << 20 && start.elapsed() < Duration::from_millis(6) {
            let Ok(r) = self.results.try_recv() else { break };
            match r {
                JobResult::Mesh { pos, version, mesh, sorted, time } => {
                    if self.in_flight.get(&pos) == Some(&version) {
                        self.in_flight.remove(&pos);
                    }
                    if !mesh.is_empty() {
                        self.mesh_time_total += time;
                        self.mesh_count_nonempty += 1;
                    }
                    self.stats.meshed_total += 1;
                    let Some(&cur) = self.versions.get(&pos) else { continue };
                    if self.sections.get(&pos).map(|s| s.version > version).unwrap_or(false) || version > cur {
                        continue;
                    }
                    uploaded_bytes += self.upload(gfx, pos, version, mesh, sorted, eye);
                }
                JobResult::Sort { pos, version, sorted } => {
                    if let Some(s) = self.sections.get_mut(&pos) {
                        s.sort_pending = false;
                        if s.version == version && sorted.len() as u32 == s.quads[TRANSLUCENT] * 4 {
                            let off = s.base[TRANSLUCENT] as u64 * std::mem::size_of::<TerrainVertex>() as u64;
                            gfx.queue.write_buffer(&s.buffer, off, bytemuck::cast_slice(&sorted));
                            uploaded_bytes += sorted.len() * 20;
                        }
                    }
                }
            }
        }
        // Distribution des travaux : les plus proches de la caméra d'abord.
        let free = self.max_in_flight.saturating_sub(self.in_flight.len());
        let cam_sec = (eye.x.floor() as i32 >> 4, eye.y.floor() as i32 >> 4, eye.z.floor() as i32 >> 4);
        let rd = render_distance as i32 + 1;
        if free > 0 && !self.pending.is_empty() {
            let mut cands: Vec<(i64, SectionPos)> = Vec::new();
            let mut drop = Vec::new();
            for &s in &self.pending {
                if self.in_flight.contains_key(&s) {
                    continue;
                }
                let c = s.chunk();
                let Some(chunk) = world.chunks.get(&c) else {
                    drop.push(s);
                    continue;
                };
                if chunk.sections[s.y as usize].as_ref().map(|x| x.is_empty()).unwrap_or(true) {
                    // Section vide : aucun maillage (ses voisines maillent leurs propres faces).
                    drop.push(s);
                    continue;
                }
                if (c.x - cam_sec.0).abs() > rd || (c.z - cam_sec.2).abs() > rd || !Self::ready(world, c) {
                    continue;
                }
                let (dx, dy, dz) = ((s.x - cam_sec.0) as i64, (s.y - cam_sec.1) as i64, (s.z - cam_sec.2) as i64);
                cands.push((dx * dx + dy * dy + dz * dz, s));
            }
            for s in drop {
                self.pending.remove(&s);
                self.sections.remove(&s);
            }
            if cands.len() > free {
                cands.select_nth_unstable_by_key(free - 1, |c| c.0);
                cands.truncate(free);
            }
            cands.sort_unstable_by_key(|c| c.0);
            for (_, s) in cands {
                self.pending.remove(&s);
                let c = s.chunk();
                let center = &world.chunks[&c];
                let empty = center.sections[s.y as usize].as_ref().map(|x| x.is_empty()).unwrap_or(true);
                if empty {
                    self.sections.remove(&s);
                    continue;
                }
                let chunks = std::array::from_fn(|i| world.chunks.get(&c.offset(i as i32 % 3 - 1, i as i32 / 3 - 1)).cloned());
                let version = self.versions.get(&s).copied().unwrap_or(0);
                let o = s.min_block();
                let cam = [(eye.x - o.x as f64) as f32, (eye.y - o.y as f64) as f32, (eye.z - o.z as f64) as f32];
                self.in_flight.insert(s, version);
                let _ = self.jobs.send(Job::Mesh {
                    pos: s,
                    version,
                    input: MeshInput { section: s, chunks },
                    opts: self.opts,
                    cam,
                    ctx: self.ctx.clone(),
                });
            }
        }
        // Re-tri des translucides proches quand la caméra change de bloc (comme vanilla, 15 sections max).
        let cb = (eye.x.floor() as i64, eye.y.floor() as i64, eye.z.floor() as i64);
        if cb != self.last_cam_block {
            self.last_cam_block = cb;
            let mut near: Vec<(f64, SectionPos)> = self
                .sections
                .iter()
                .filter(|(_, g)| g.translucent.is_some() && !g.sort_pending)
                .map(|(p, _)| {
                    let o = p.min_block();
                    let c = DVec3::new(o.x as f64 + 8.0, o.y as f64 + 8.0, o.z as f64 + 8.0);
                    (c.distance_squared(eye), *p)
                })
                .filter(|(d, _)| *d < 48.0 * 48.0)
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, p) in near.into_iter().take(15) {
                let g = self.sections.get_mut(&p).unwrap();
                if g.sorted_at.distance_squared(eye) < 1.0 {
                    continue;
                }
                g.sort_pending = true;
                g.sorted_at = eye;
                let o = p.min_block();
                let cam = [(eye.x - o.x as f64) as f32, (eye.y - o.y as f64) as f32, (eye.z - o.z as f64) as f32];
                let _ = self.jobs.send(Job::Sort { pos: p, version: g.version, data: g.translucent.clone().unwrap(), cam });
            }
        }
        self.stats.pending = self.pending.len();
        self.stats.in_flight = self.in_flight.len();
        self.stats.built_sections = self.sections.len();
        self.stats.mesh_ms_avg =
            if self.mesh_count_nonempty > 0 { self.mesh_time_total.as_secs_f64() * 1000.0 / self.mesh_count_nonempty as f64 } else { 0.0 };
        self.stats.gpu_bytes = self.sections.values().map(|s| s.buffer.size()).sum();
    }

    fn upload(
        &mut self,
        gfx: &crate::gfx::Gfx,
        pos: SectionPos,
        version: u64,
        mesh: SectionMesh,
        sorted: Vec<TerrainVertex>,
        eye: DVec3,
    ) -> usize {
        if mesh.is_empty() {
            self.sections.remove(&pos);
            return 0;
        }
        let mut all: Vec<TerrainVertex> = Vec::with_capacity(mesh.layers.iter().map(|l| l.len()).sum());
        let mut base = [0u32; LAYERS];
        let mut quads = [0u32; LAYERS];
        for l in 0..LAYERS {
            base[l] = all.len() as u32;
            quads[l] = (mesh.layers[l].len() / 4) as u32;
            if l == TRANSLUCENT && sorted.len() == mesh.layers[l].len() {
                all.extend_from_slice(&sorted);
            } else {
                all.extend_from_slice(&mesh.layers[l]);
            }
        }
        let max_q = *quads.iter().max().unwrap();
        self.ensure_indices(gfx, max_q);
        let buffer = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("section"),
            contents: bytemuck::cast_slice(&all),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let translucent = (quads[TRANSLUCENT] > 0).then(|| {
            let [_, _, _, t] = mesh.layers;
            Arc::new(Translucent { verts: t, centers: mesh.centers })
        });
        let bytes = all.len() * std::mem::size_of::<TerrainVertex>();
        self.sections.insert(pos, GpuSection { buffer, base, quads, version, translucent, sorted_at: eye, sort_pending: false });
        bytes
    }

    fn ensure_indices(&mut self, gfx: &crate::gfx::Gfx, quads: u32) {
        if quads <= self.index_quads && self.index_buffer.is_some() {
            return;
        }
        let n = quads.max(16384).next_power_of_two();
        let mut idx = Vec::with_capacity(n as usize * 6);
        for q in 0..n {
            let b = q * 4;
            idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        self.index_buffer = Some(gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("indices de quads"),
            contents: bytemuck::cast_slice(&idx),
            usage: wgpu::BufferUsages::INDEX,
        }));
        self.index_quads = n;
    }

    /// Sélectionne les sections visibles (distance de rendu + frustum) et écrit leurs origines.
    pub fn cull(&mut self, gfx: &crate::gfx::Gfx, cam: &Camera, render_distance: u32) {
        let eye = cam.eye;
        let ec = ChunkPos::from_world(eye);
        let rd = render_distance as i32;
        let mut vis: Vec<(f64, SectionPos)> = Vec::new();
        for p in self.sections.keys() {
            if (p.x - ec.x).abs() > rd || (p.z - ec.z).abs() > rd {
                continue;
            }
            let o = p.min_block();
            let min = Vec3::new((o.x as f64 - eye.x) as f32, (o.y as f64 - eye.y) as f32, (o.z as f64 - eye.z) as f32);
            if !cam.aabb_visible(min, min + Vec3::splat(16.0)) {
                continue;
            }
            let c = min + Vec3::splat(8.0);
            vis.push((c.length_squared() as f64, *p));
        }
        vis.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.visible = vis.into_iter().map(|v| v.1).collect();
        let origins: Vec<[f32; 3]> = self
            .visible
            .iter()
            .map(|p| {
                let o = p.min_block();
                [(o.x as f64 - eye.x) as f32, (o.y as f64 - eye.y) as f32, (o.z as f64 - eye.z) as f32]
            })
            .collect();
        if origins.len() > self.instance_cap || self.instance_buffer.is_none() {
            self.instance_cap = origins.len().max(256).next_power_of_two();
            self.instance_buffer = Some(gfx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("origines de sections"),
                size: (self.instance_cap * 12) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if !origins.is_empty() {
            gfx.queue.write_buffer(self.instance_buffer.as_ref().unwrap(), 0, bytemuck::cast_slice(&origins));
        }
        self.stats.visible_sections = self.visible.len();
        self.stats.draw_calls = 0;
        self.stats.quads_drawn = 0;
    }

    /// Dessine une couche (pipeline déjà lié). Translucide : de l'arrière vers l'avant.
    pub fn draw_layer(&mut self, pass: &mut wgpu::RenderPass<'_>, layer: usize) {
        let (Some(ib), Some(inst)) = (self.index_buffer.as_ref(), self.instance_buffer.as_ref()) else { return };
        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_vertex_buffer(1, inst.slice(..));
        let n = self.visible.len();
        for k in 0..n {
            let i = if layer == TRANSLUCENT { n - 1 - k } else { k };
            let Some(s) = self.sections.get(&self.visible[i]) else { continue };
            let q = s.quads[layer];
            if q == 0 {
                continue;
            }
            pass.set_vertex_buffer(0, s.buffer.slice(..));
            pass.draw_indexed(0..q * 6, s.base[layer] as i32, i as u32..i as u32 + 1);
            self.stats.draw_calls += 1;
            self.stats.quads_drawn += q as usize;
        }
    }
}

fn worker(rx: Receiver<Job>, tx: Sender<JobResult>) {
    while let Ok(job) = rx.recv() {
        let r = match job {
            Job::Mesh { pos, version, input, opts, cam, ctx } => {
                let t = Instant::now();
                let mesh = mesh_section(&ctx, &input, opts);
                let sorted = if mesh.layers[TRANSLUCENT].is_empty() {
                    Vec::new()
                } else {
                    sort_translucent(&mesh.layers[TRANSLUCENT], &mesh.centers, cam)
                };
                JobResult::Mesh { pos, version, mesh, sorted, time: t.elapsed() }
            }
            Job::Sort { pos, version, data, cam } => {
                JobResult::Sort { pos, version, sorted: sort_translucent(&data.verts, &data.centers, cam) }
            }
        };
        if tx.send(r).is_err() {
            break;
        }
    }
}
