//! Boucle d'application winit : fenêtre, frames, machine à états (menus / en jeu).
use crate::args::Args;
use crate::game::world::ClientWorld;
use crate::gfx::Gfx;
use crate::gui::GuiRenderer;
use crate::paths::GamePaths;
use crate::render::{RenderView, WorldRenderer};
use crate::settings::Settings;
use glam::DVec3;
use std::sync::Arc;
use std::time::Instant;
use voxel_assets::{Assets, LoadOptions};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

pub fn run(args: Args) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("boucle d'évènements : {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App { args, ctx: None, error: None };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct App {
    args: Args,
    ctx: Option<Ctx>,
    error: Option<String>,
}

/// Contexte vivant une fois la fenêtre créée.
pub struct Ctx {
    pub window: Arc<Window>,
    pub gfx: Gfx,
    pub assets: Arc<Assets>,
    pub renderer: WorldRenderer,
    pub gui: GuiRenderer,
    pub settings: Settings,
    pub paths: GamePaths,
    pub frame: u64,
    pub start: Instant,
    pub last_frame: Instant,
    /// Monde local du mode `--render-test` (aucun serveur).
    pub test_world: Option<ClientWorld>,
    pub test_camera: (DVec3, f32, f32),
}

impl App {
    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("Ferrocube 1.16.5")
            .with_inner_size(winit::dpi::PhysicalSize::new(self.args.width, self.args.height))
            .with_min_inner_size(winit::dpi::PhysicalSize::new(320, 240));
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| format!("fenêtre : {e}"))?);
        let paths = GamePaths::new(self.args.game_dir.clone());
        let settings = Settings::load(&paths.options());
        let gfx = Gfx::new(window.clone(), settings.vsync)?;
        let imported = self.args.assets_dir.clone().or_else(|| Some(paths.imported_assets()).filter(|p| p.join("assets/minecraft").is_dir()));
        let t = Instant::now();
        let assets = Arc::new(Assets::load(&LoadOptions { imported_root: imported }));
        log::info!("ressources chargées ({:?}) en {:.0} ms", assets.source, t.elapsed().as_secs_f64() * 1000.0);
        let renderer = WorldRenderer::new(&gfx, &assets);
        let gui = GuiRenderer::new(&gfx, assets.clone());
        let mut test_world = None;
        let mut test_camera = (DVec3::new(0.5, 80.0, 0.5), 0.0, 20.0);
        if self.args.render_test {
            let seed: i64 = self.args.seed.as_deref().map(seed_from_text).unwrap_or(1);
            test_world = Some(build_test_world(seed, settings.render_distance.min(8) as i32));
            if let Some(cam) = &self.args.camera {
                let v: Vec<f64> = cam.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if v.len() >= 5 {
                    test_camera = (DVec3::new(v[0], v[1], v[2]), v[3] as f32, v[4] as f32);
                }
            }
        }
        let now = Instant::now();
        self.ctx = Some(Ctx { window, gfx, assets, renderer, gui, settings, paths, frame: 0, start: now, last_frame: now, test_world, test_camera });
        Ok(())
    }
}

/// Graine depuis un texte : nombre si possible, sinon hash Java `String.hashCode` (comme vanilla).
pub fn seed_from_text(s: &str) -> i64 {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() {
        return n;
    }
    let mut h: i32 = 0;
    for c in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(c as i32);
    }
    h as i64
}

fn build_test_world(seed: i64, radius: i32) -> ClientWorld {
    use voxel_core::ChunkPos;
    use voxel_world::light::LightWorld;
    struct Lw<'a>(&'a mut rustc_hash::FxHashMap<ChunkPos, voxel_core::Chunk>);
    impl LightWorld for Lw<'_> {
        fn chunk(&self, p: ChunkPos) -> Option<&voxel_core::Chunk> {
            self.0.get(&p)
        }
        fn chunk_mut(&mut self, p: ChunkPos) -> Option<&mut voxel_core::Chunk> {
            self.0.get_mut(&p)
        }
    }
    let gen = voxel_world::generator_for(voxel_core::Dimension::Overworld, seed);
    let t = Instant::now();
    let mut map = rustc_hash::FxHashMap::default();
    for x in -radius..=radius {
        for z in -radius..=radius {
            map.insert(ChunkPos::new(x, z), gen.generate(ChunkPos::new(x, z)));
        }
    }
    let keys: Vec<ChunkPos> = map.keys().copied().collect();
    for p in keys {
        voxel_world::light::light_new_chunk(&mut Lw(&mut map), p);
    }
    log::info!("monde de test : {} chunks générés et éclairés en {:.0} ms", map.len(), t.elapsed().as_secs_f64() * 1000.0);
    let mut w = ClientWorld::new(voxel_core::Dimension::Overworld);
    w.day_time = 6000;
    for (_, c) in map {
        w.insert_chunk(c);
    }
    w
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.ctx.is_none() {
            if let Err(e) = self.init(event_loop) {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(ctx) = self.ctx.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => ctx.gfx.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                if let Err(e) = frame(ctx, &self.args) {
                    log::error!("frame : {e}");
                }
                if self.args.exit_frame > 0 && ctx.frame >= self.args.exit_frame {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(ctx) = &self.ctx {
            ctx.window.request_redraw();
        }
    }
}

fn frame(ctx: &mut Ctx, args: &Args) -> Result<(), String> {
    let now = Instant::now();
    let _dt = (now - ctx.last_frame).as_secs_f32();
    ctx.last_frame = now;
    ctx.frame += 1;
    let surface = match ctx.gfx.surface.get_current_texture() {
        Ok(f) => f,
        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
            let (w, h) = ctx.gfx.size();
            ctx.gfx.resize(w, h);
            return Ok(());
        }
        Err(e) => return Err(e.to_string()),
    };
    let target = surface.texture.create_view(&Default::default());
    let mut encoder = ctx.gfx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
    let view = RenderView {
        eye: ctx.test_camera.0,
        yaw: ctx.test_camera.1,
        pitch: ctx.test_camera.2,
        partial_tick: 0.0,
        dimension: voxel_core::Dimension::Overworld,
        eye_in_water: false,
        eye_in_lava: false,
        target: None,
        breaking: None,
        held_item: voxel_core::ItemStack::EMPTY,
        swing_progress: 0.0,
        walk_dist: 0.0,
        bob_amount: 0.0,
        third_person: 0,
        local_entity: None,
        hide_hand: true,
        settings: ctx.settings.render_settings(),
    };
    let mut empty = ClientWorld::new(voxel_core::Dimension::Overworld);
    let world = ctx.test_world.as_mut().unwrap_or(&mut empty);
    ctx.renderer.prepare(&ctx.gfx, world, &view);
    ctx.renderer.render(&ctx.gfx, &mut encoder, &target, world, &view);
    ctx.gui.render(&ctx.gfx, &mut encoder, &target);
    ctx.gfx.queue.submit(Some(encoder.finish()));
    if let Some(path) = &args.screenshot {
        if ctx.frame == args.screenshot_frame {
            save_screenshot(&ctx.gfx, &surface.texture, path);
        }
    }
    surface.present();
    Ok(())
}

pub fn save_screenshot(gfx: &Gfx, tex: &wgpu::Texture, path: &std::path::Path) {
    if !gfx.can_copy_surface {
        log::warn!("capture impossible : la surface n'autorise pas COPY_SRC");
        return;
    }
    match gfx.read_texture(tex) {
        Some(img) => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match img.save(path) {
                Ok(()) => log::info!("capture enregistrée : {}", path.display()),
                Err(e) => log::warn!("capture : {e}"),
            }
        }
        None => log::warn!("capture : lecture GPU échouée"),
    }
}
