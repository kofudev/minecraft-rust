//! Contexte graphique wgpu partagé (surface, device, profondeur, utilitaires de textures).
use std::sync::Arc;
use winit::window::Window;

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub struct Gfx {
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub depth: wgpu::TextureView,
    pub adapter_info: wgpu::AdapterInfo,
    /// La surface autorise COPY_SRC (captures d'écran directes).
    pub can_copy_surface: bool,
}

impl Gfx {
    pub fn new(window: Arc<Window>, vsync: bool) -> Result<Gfx, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY | wgpu::Backends::GL),
            ..Default::default()
        });
        let surface = instance.create_surface(window.clone()).map_err(|e| format!("surface : {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or("aucun adaptateur graphique compatible")?;
        let adapter_info = adapter.get_info();
        log::info!("GPU : {} ({:?}, {:?})", adapter_info.name, adapter_info.backend, adapter_info.device_type);
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("ferrocube"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|e| format!("device : {e}"))?;
        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let can_copy_surface = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if can_copy_surface {
            usage |= wgpu::TextureUsages::COPY_SRC;
        }
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync },
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let depth = create_depth(&device, config.width, config.height);
        Ok(Gfx { surface, device, queue, config, depth, adapter_info, can_copy_surface })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
        self.depth = create_depth(&self.device, w, h);
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.config.present_mode = if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
        self.surface.configure(&self.device, &self.config);
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Crée une texture RGBA8 (non sRGB, comme vanilla) avec `mip_levels` niveaux générés sur CPU.
    pub fn create_texture_rgba(&self, label: &str, img: &image::RgbaImage, mip_levels: u32) -> wgpu::Texture {
        let (w, h) = img.dimensions();
        let max_mips = 32 - w.min(h).max(1).leading_zeros();
        let mips = mip_levels.clamp(1, max_mips);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut level = img.clone();
        for mip in 0..mips {
            self.write_texture_region(&tex, mip, 0, 0, &level);
            if mip + 1 < mips {
                level = downsample_alpha_aware(&level);
            }
        }
        tex
    }

    /// Écrit une image dans une région d'une texture (animations d'atlas, mises à jour).
    pub fn write_texture_region(&self, tex: &wgpu::Texture, mip: u32, x: u32, y: u32, img: &image::RgbaImage) {
        let (w, h) = img.dimensions();
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: mip,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            img.as_raw(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// Copie le contenu de `tex` (format de la surface) dans une image RGBA (captures d'écran).
    pub fn read_texture(&self, tex: &wgpu::Texture) -> Option<image::RgbaImage> {
        let (w, h) = (tex.width(), tex.height());
        let bpr = (4 * w).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("capture") });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.device.poll(wgpu::Maintain::Wait);
        rx.recv().ok()?.ok()?;
        let data = slice.get_mapped_range();
        let bgra = matches!(tex.format(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut img = image::RgbaImage::new(w, h);
        for y in 0..h {
            let row = &data[(y * bpr) as usize..(y * bpr + 4 * w) as usize];
            for x in 0..w as usize {
                let p = &row[x * 4..x * 4 + 4];
                let px = if bgra { [p[2], p[1], p[0], 255] } else { [p[0], p[1], p[2], 255] };
                img.put_pixel(x as u32, y, image::Rgba(px));
            }
        }
        drop(data);
        buf.unmap();
        Some(img)
    }
}

fn create_depth(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// Réduction 2x2 pondérée par l'alpha (évite les halos sombres des textures découpées),
/// comme le mipmapping de l'atlas vanilla.
pub fn downsample_alpha_aware(img: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = ((img.width() / 2).max(1), (img.height() / 2).max(1));
    image::RgbaImage::from_fn(w, h, |x, y| {
        let mut acc = [0u32; 4];
        let mut wsum = 0u32;
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = img.get_pixel((x * 2 + dx).min(img.width() - 1), (y * 2 + dy).min(img.height() - 1));
            let a = p[3] as u32;
            acc[0] += p[0] as u32 * a;
            acc[1] += p[1] as u32 * a;
            acc[2] += p[2] as u32 * a;
            acc[3] += a;
            wsum += a;
        }
        if wsum == 0 {
            return image::Rgba([0, 0, 0, 0]);
        }
        image::Rgba([(acc[0] / wsum) as u8, (acc[1] / wsum) as u8, (acc[2] / wsum) as u8, (acc[3] / 4) as u8])
    })
}
