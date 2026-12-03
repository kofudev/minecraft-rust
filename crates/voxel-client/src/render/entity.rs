//! Rendu des entités (LivingRenderer, ItemRenderer au sol, FallingBlockRenderer, ArrowRenderer),
//! ombres rondes (`misc/shadow`) et noms au-dessus des joueurs. Géométrie transformée sur CPU
//! chaque frame puis dessinée par texture (peu d'entités : coût CPU faible, aucun buffer par entité).
use super::blockinfo::{face_shade, BlockTables, Tint};
use super::camera::Camera;
use super::entity_models::{
    animate, armor_model, emit_cube, enchant_book, model_for, set_book_state, sheep_wool, Anim, CubeVertex, EntityModel,
};
use super::gpu::{self, DepthMode, GpuCtx};
use crate::game::world::{ClientEntity, ClientWorld};
use crate::gfx::Gfx;
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3};
use rustc_hash::FxHashMap;
use std::f32::consts::PI;
use std::sync::Arc;
use voxel_assets::{Assets, BakedModel, FontMetrics, ItemModel};
use voxel_core::{registry, BlockGetter, BlockPos, BlockStateId, ItemId, ItemStack};
use voxel_net::EntityKind;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct EntityVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [u8; 4],
    pub normal: [i8; 4],
    /// bloc×16, ciel×16, dégâts (1 = rouge), réservé.
    pub light: [u8; 4],
}

pub const ATLAS: &str = "#atlas";

/// Lots de géométrie par texture (opaque découpé / translucide).
#[derive(Default)]
pub struct Batch {
    pub cutout: FxHashMap<String, Vec<EntityVertex>>,
    pub translucent: FxHashMap<String, Vec<EntityVertex>>,
}

impl Batch {
    pub fn quad(&mut self, translucent: bool, tex: &str, v: [EntityVertex; 4]) {
        let map = if translucent { &mut self.translucent } else { &mut self.cutout };
        map.entry(tex.to_string()).or_default().extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
    }
    pub fn clear(&mut self) {
        self.cutout.values_mut().for_each(Vec::clear);
        self.translucent.values_mut().for_each(Vec::clear);
    }
}

pub fn ev(pos: Vec3, uv: [f32; 2], color: [f32; 4], normal: Vec3, light: [u8; 2], hurt: bool) -> EntityVertex {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let n = |v: f32| (v.clamp(-1.0, 1.0) * 127.0) as i8;
    EntityVertex {
        pos: pos.into(),
        uv,
        color: [c(color[0]), c(color[1]), c(color[2]), c(color[3])],
        normal: [n(normal.x), n(normal.y), n(normal.z), 0],
        light: [light[0], light[1], hurt as u8, 0],
    }
}

/// Quad d'item « généré » (extrudé, `ItemModelGenerator`) en espace item 0..1.
#[derive(Clone, Copy)]
struct ItemQuad {
    pos: [Vec3; 4],
    uv: [[f32; 2]; 4],
    normal: Vec3,
}

pub struct EntityRenderer {
    cutout: wgpu::RenderPipeline,
    translucent: wgpu::RenderPipeline,
    textures: FxHashMap<String, wgpu::BindGroup>,
    lightmap_group: wgpu::BindGroup,
    world_gpu: LayerGpu,
    hand_gpu: LayerGpu,
    pub batch: Batch,
    /// Géométrie de la main / de l'objet en première personne (projection séparée).
    pub hand_batch: Batch,
    items: Vec<ItemModel>,
    baked_items: Vec<Option<Arc<BakedModel>>>,
    atlas_image: image::RgbaImage,
    item_cache: FxHashMap<ItemId, Arc<Vec<ItemQuad>>>,
    /// Sprites d'atlas par nom (variantes d'objet : arc tendu...) et leurs quads extrudés.
    sprites: FxHashMap<String, voxel_assets::AtlasSprite>,
    sprite_cache: FxHashMap<String, Arc<Vec<ItemQuad>>>,
    font: FontMetrics,
    font_cell: (f32, f32),
    /// Creeper : âge d'apparition du gonflement (id -> âge fractionnaire).
    swell_start: FxHashMap<u32, f32>,
    /// Slimes/cubes de magma : (âge du dernier tick, au sol, squishAmount, squishFactor, précédent).
    squish: FxHashMap<u32, (u32, bool, f32, f32, f32)>,
    /// Livres flottants des tables d'enchantement proches (état d'animation par position).
    books: FxHashMap<BlockPos, BookAnim>,
    /// Positions des tables d'enchantement autour de la caméra (rafraîchies périodiquement).
    book_tables: Vec<BlockPos>,
    book_scan: u32,
    book_clock: std::time::Instant,
    /// Texture de la main en première personne (skin du joueur local), si chargée.
    local_skin: Option<String>,
    pub rendered: usize,
}

/// `EnchantingTableTileEntity` côté client : ouverture, orientation et pages (valeurs du tick courant
/// et du précédent pour l'interpolation).
#[derive(Clone, Copy, Debug, Default)]
pub struct BookAnim {
    pub ticks: u32,
    pub spread: f32,
    pub prev_spread: f32,
    pub rot: f32,
    pub prev_rot: f32,
    pub flip: f32,
    pub prev_flip: f32,
    pub flip_target: f32,
    pub flip_speed: f32,
}

impl BookAnim {
    /// `EnchantingTableTileEntity.bookAnimationTick` (joueur le plus proche à moins de 3 blocs).
    pub fn tick(&mut self, rel_player: Option<(f64, f64)>, rnd: &mut u64) {
        let mut next = || {
            *rnd ^= *rnd << 13;
            *rnd ^= *rnd >> 7;
            *rnd ^= *rnd << 17;
            (*rnd >> 11) as f32 / (1u64 << 53) as f32
        };
        self.prev_spread = self.spread;
        self.prev_rot = self.rot;
        self.prev_flip = self.flip;
        let mut target = self.rot;
        if let Some((dx, dz)) = rel_player {
            target = dz.atan2(dx) as f32;
            self.spread += 0.1;
            if self.spread < 0.5 || next() < 0.025 {
                let old = self.flip_target;
                while (old - self.flip_target).abs() < 1e-3 {
                    self.flip_target += (next() * 8.0).floor() - (next() * 8.0).floor();
                }
            }
        } else {
            target += 0.02;
            self.spread -= 0.1;
        }
        let wrap = |mut a: f32| {
            while a >= PI {
                a -= 2.0 * PI;
            }
            while a < -PI {
                a += 2.0 * PI;
            }
            a
        };
        self.rot = wrap(self.rot);
        self.rot += wrap(target - self.rot) * 0.4;
        self.spread = self.spread.clamp(0.0, 1.0);
        self.ticks += 1;
        let f = ((self.flip_target - self.flip) * 0.4).clamp(-0.2, 0.2);
        self.flip_speed += (f - self.flip_speed) * 0.9;
        self.flip += self.flip_speed;
    }
}

/// Couleurs de laine (`SheepEntity.createSheepColor`) par variante de couleur 0..15.
fn sheep_color(c: u32) -> [f32; 3] {
    const DYE: [u32; 16] = [
        0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432,
        0x5E7C16, 0xB02E26, 0x1D1D21,
    ];
    if c == 0 {
        return [0.9019608; 3];
    }
    let d = DYE[(c as usize) & 15];
    [(d >> 16 & 255) as f32 / 255.0 * 0.75, (d >> 8 & 255) as f32 / 255.0 * 0.75, (d & 255) as f32 / 255.0 * 0.75]
}

/// Quads d'un modèle (parties visibles, échelle bébé `AgeableModel`) transformés par `root`.
fn model_quads(m: &EntityModel, root: &Mat4, baby: bool) -> Vec<[CubeVertex; 4]> {
    let mut quads: Vec<[CubeVertex; 4]> = Vec::new();
    for p in m.parts.iter().filter(|p| p.visible) {
        let mut base = *root;
        if baby {
            // AgeableModel : tête et corps mis à l'échelle séparément.
            let b = m.baby;
            if p.head {
                if b.head_scaled {
                    base *= Mat4::from_scale(Vec3::splat(1.5 / b.head_scale));
                }
                base *= Mat4::from_translation(Vec3::new(0.0, b.head_y / 16.0, b.head_z / 16.0));
            } else {
                base =
                    base * Mat4::from_scale(Vec3::splat(1.0 / b.body_scale)) * Mat4::from_translation(Vec3::new(0.0, b.body_y / 16.0, 0.0));
            }
        }
        let pm = base * m.part_matrix(p);
        for c in &p.cubes {
            emit_cube(&mut quads, &pm, c, m.tex_w, m.tex_h);
        }
    }
    quads
}

/// Matériau d'armure (`ArmorMaterial`) d'un objet porté dans l'emplacement `slot` (5 tête .. 2 pieds).
pub fn armor_material(name: &str, slot: u8) -> Option<&'static str> {
    let (mat, piece) = name.rsplit_once('_')?;
    let ok = matches!((piece, slot), ("helmet", 5) | ("chestplate", 4) | ("leggings", 3) | ("boots", 2));
    if !ok {
        return None;
    }
    Some(match mat {
        "leather" => "leather",
        "chainmail" => "chainmail",
        "iron" => "iron",
        "golden" => "gold",
        "diamond" => "diamond",
        "netherite" => "netherite",
        _ => return None,
    })
}

/// Couleur de l'orbe d'XP (`ExperienceOrbRenderer`) pour l'âge `t` en ticks : (r, g, b) 0..255.
pub fn xp_orb_color(t: f32) -> [u8; 3] {
    let f = t / 2.0;
    [(((f).sin() + 1.0) * 0.5 * 255.0) as u8, 255, (((f + 4.188_790_3).sin() + 1.0) * 0.1 * 255.0) as u8]
}

/// Icône 0..10 de l'orbe selon sa valeur (`getTextureByXP`).
pub fn xp_orb_icon(v: u16) -> u32 {
    const T: [u16; 10] = [3, 7, 17, 37, 73, 149, 307, 617, 1237, 2477];
    T.iter().filter(|&&t| v >= t).count() as u32
}

fn wrap_deg(a: f32) -> f32 {
    let mut a = a % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    a
}

fn lerp_angle(pt: f32, a: f32, b: f32) -> f32 {
    a + wrap_deg(b - a) * pt
}

impl EntityRenderer {
    pub fn new(gfx: &Gfx, g: &GpuCtx, assets: &Assets, atlas_view: &wgpu::TextureView, lightmap_view: &wgpu::TextureView) -> Self {
        let d = &gfx.device;
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("entity"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/entity.wgsl").into()),
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("entity"),
            bind_group_layouts: &[&g.globals_layout, &g.texture_layout, &g.texture_layout],
            push_constant_ranges: &[],
        });
        let vl = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<EntityVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4, 3 => Snorm8x4, 4 => Uint8x4],
        };
        let cutout = gpu::pipeline(gfx, &pl, &shader, "vs_main", "fs_cutout", std::slice::from_ref(&vl), None, DepthMode::TestWrite, None);
        let translucent = gpu::pipeline(
            gfx,
            &pl,
            &shader,
            "vs_main",
            "fs_translucent",
            &[vl],
            Some(wgpu::BlendState::ALPHA_BLENDING),
            DepthMode::Test,
            None,
        );
        let mut textures = FxHashMap::default();
        for (name, img) in &assets.textures {
            if name.starts_with("entity/")
                || name.starts_with("models/")
                || name.starts_with("misc/")
                || name.starts_with("particle/")
                || name == "font/ascii"
            {
                textures.insert(name.clone(), g.texture_group(gfx, img, false, name));
            }
        }
        for name in ["environment/rain", "environment/snow", "entity/beacon_beam", "entity/end_crystal/end_crystal_beam"] {
            let tex = gfx.create_texture_rgba(name, assets.texture(name), 1);
            textures.insert(name.to_string(), g.group_for_view(gfx, &tex.create_view(&Default::default()), &g.nearest_repeat));
        }
        for must in ["misc/white", "misc/shadow", "font/ascii", "entity/steve"] {
            if !textures.contains_key(must) {
                textures.insert(must.to_string(), g.texture_group(gfx, assets.texture(must), false, must));
            }
        }
        let lm_sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lightmap"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let lightmap_group = g.group_for_view(gfx, lightmap_view, &lm_sampler);
        let font_img = assets.texture("font/ascii");
        let mut r = EntityRenderer {
            cutout,
            translucent,
            textures,
            lightmap_group,
            world_gpu: LayerGpu::default(),
            hand_gpu: LayerGpu::default(),
            batch: Batch::default(),
            hand_batch: Batch::default(),
            items: assets.item_models.per_item.clone(),
            baked_items: assets.item_models.baked.clone(),
            atlas_image: assets.atlas.image.clone(),
            item_cache: FxHashMap::default(),
            sprites: assets.atlas.sprites.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            sprite_cache: FxHashMap::default(),
            font: assets.font.clone(),
            font_cell: (font_img.width() as f32 / 16.0, font_img.height() as f32 / 16.0),
            swell_start: FxHashMap::default(),
            squish: FxHashMap::default(),
            books: FxHashMap::default(),
            book_tables: Vec::new(),
            book_scan: 0,
            book_clock: std::time::Instant::now(),
            local_skin: None,
            rendered: 0,
        };
        r.set_atlas(gfx, g, atlas_view);
        r
    }

    /// (Re)lie l'atlas de blocs (objets, blocs qui tombent, particules de terrain).
    pub fn set_atlas(&mut self, gfx: &Gfx, g: &GpuCtx, atlas_view: &wgpu::TextureView) {
        let s = gfx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas entités"),
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        self.textures.insert(ATLAS.to_string(), g.group_for_view(gfx, atlas_view, &s));
    }

    /// Envoie au GPU les skins de joueurs reçues depuis la dernière image.
    pub fn sync_skins(&mut self, gfx: &Gfx, g: &GpuCtx, world: &mut ClientWorld) {
        for name in std::mem::take(&mut world.skins_new) {
            if let Some(img) = world.skins.get(&name) {
                let key = format!("skin/{name}");
                let group = g.texture_group(gfx, img, false, &key);
                self.textures.insert(key, group);
            }
        }
        self.local_skin = world.local_name.as_ref().map(|n| format!("skin/{n}")).filter(|k| self.textures.contains_key(k));
    }

    pub fn has_texture(&self, name: &str) -> bool {
        self.textures.contains_key(name)
    }

    fn light_at(world: &ClientWorld, p: BlockPos, on_fire: bool) -> [u8; 2] {
        let block = if on_fire { 15 } else { world.block_light(p) };
        [block * 16, world.sky_light(p) * 16]
    }

    /// Construit la géométrie de toutes les entités visibles.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        world: &ClientWorld,
        tables: &BlockTables,
        cam: &Camera,
        pt: f32,
        local: Option<u32>,
        third_person: u8,
        shadows: bool,
    ) {
        self.rendered = 0;
        let eye = cam.eye;
        let ids: Vec<u32> = world.entities.keys().copied().collect();
        for id in ids {
            let e = &world.entities[&id];
            if Some(id) == local && third_person == 0 {
                continue;
            }
            if e.meta.invisible {
                continue;
            }
            let pos = e.render_pos(pt);
            // Dragon (`ignoreFrustumCheck`) et cristaux (rayons) : visibles de plus loin, boîte large.
            let big = matches!(&e.kind, EntityKind::Typed { type_name } if type_name == "ender_dragon" || type_name == "end_crystal");
            let max = if big { 256.0 } else { 128.0 };
            if pos.distance_squared(eye) > max * max {
                continue;
            }
            let rel = (pos - eye).as_vec3();
            let half = if big { Vec3::new(10.0, 6.0, 10.0) } else { Vec3::new(1.5, 0.5, 1.5) };
            if !cam.aabb_visible(rel - half, rel + Vec3::new(half.x, if big { 10.0 } else { 3.5 }, half.z)) {
                continue;
            }
            self.rendered += 1;
            let light = Self::light_at(world, BlockPos::from_vec(pos + DVec3::new(0.0, 1.0, 0.0)), e.meta.on_fire);
            let mut shadow = 0.5f32;
            let mut opacity = 1.0f32;
            match &e.kind {
                EntityKind::Player { name } => {
                    shadow = self.living(e, "player", rel, pt, light, tables);
                    if Some(id) != local && pos.distance_squared(eye) < 64.0 * 64.0 {
                        let label = e.meta.custom_name.clone().unwrap_or_else(|| name.clone());
                        self.name_tag(
                            cam,
                            rel + Vec3::new(0.0, if e.meta.sneaking { 1.65 } else { 1.8 } + 0.5, 0.0),
                            &label,
                            light,
                            e.meta.sneaking,
                        );
                    }
                }
                EntityKind::Typed { type_name } => {
                    let t = type_name.strip_prefix("minecraft:").unwrap_or(type_name);
                    if t == "arrow" || t == "spectral_arrow" {
                        self.arrow(e, rel, pt, light);
                        shadow = 0.0;
                    } else if t == "fireball" || t == "small_fireball" {
                        // SpriteRenderer : boule de feu face caméra (échelle 3 / 0.75 × 0.5), pleine luminosité.
                        let (side, h) = if t == "fireball" { (1.5, 0.5) } else { (0.375, 0.15625) };
                        self.sprite_sized(cam, "item/fire_charge", rel + Vec3::new(0.0, h, 0.0), side, [240, 240]);
                        shadow = 0.0;
                    } else if matches!(t, "snowball" | "egg" | "ender_pearl" | "potion" | "experience_bottle") {
                        // SpriteRenderer : sprite d'objet tourné face à la caméra, côté 0.5.
                        let sprite = if t == "potion" { "item/splash_potion".to_string() } else { format!("item/{t}") };
                        self.thrown_sprite(cam, &sprite, rel + Vec3::new(0.0, 0.125, 0.0), light);
                        shadow = 0.0;
                    } else if t == "tnt" {
                        // TNTRenderer : bloc de TNT, gonflement les 10 derniers ticks (variant = mèche restante).
                        let fuse = e.meta.variant as f32 - pt + 1.0;
                        let mut scale = 1.0;
                        if fuse < 10.0 {
                            let f = (1.0 - fuse / 10.0).clamp(0.0, 1.0);
                            scale = 1.0 + f * f * f * f * 0.3;
                        }
                        let m = Mat4::from_translation(rel)
                            * Mat4::from_scale(Vec3::splat(scale))
                            * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5));
                        let tnt = voxel_core::registry().default_state("tnt");
                        self.block_model(tables, tnt, BlockPos::from_vec(pos), &m, light, false);
                    } else if t == "ender_dragon" {
                        self.dragon(world, e, eye, rel, pt, light);
                        shadow = 0.0;
                    } else if t == "end_crystal" {
                        self.end_crystal(e, rel, pt, light);
                    } else if t == "dragon_fireball" {
                        // `DragonFireballRenderer` : billboard ×2, pleine luminosité.
                        self.billboard(cam, "entity/enderdragon/dragon_fireball", rel, 2.0, [240, 240]);
                        shadow = 0.0;
                    } else if t.starts_with("ender_dragon_part") || t == "area_effect_cloud" {
                        // Boîtes de visée du dragon ; nuage : particules seulement.
                        shadow = 0.0;
                    } else if model_for(t).is_some() {
                        shadow = self.living(e, t, rel, pt, light, tables);
                        if let Some(n) = &e.meta.custom_name {
                            self.name_tag(cam, rel + Vec3::new(0.0, 2.3, 0.0), n, light, false);
                        }
                    } else {
                        shadow = 0.0;
                    }
                }
                EntityKind::Item { stack } => {
                    self.item_entity(stack, e, rel, pt, light, tables);
                    shadow = 0.15;
                    opacity = 0.75;
                }
                EntityKind::FallingBlock { state } => {
                    let m = Mat4::from_translation(rel) * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5));
                    self.block_model(tables, *state, BlockPos::from_vec(pos), &m, light, false);
                }
                EntityKind::ExperienceOrb { value } => {
                    self.xp_orb(cam, *value, e, rel, pt);
                    shadow = 0.15;
                }
            }
            if shadows && shadow > 0.0 {
                // getDistanceToCamera renvoie la distance au carré (vanilla).
                let weight = ((1.0 - pos.distance_squared(eye) / 256.0) as f32 * opacity).max(0.0);
                let size = if e.meta.baby { shadow * 0.5 } else { shadow };
                self.shadow(world, tables, pos, eye, size, weight);
            }
        }
        self.enchant_books(world, cam);
        self.gateway_beams(world, eye, pt);
    }

    /// `EnchantmentTableTileEntityRenderer` : livre flottant au-dessus de chaque table d'enchantement
    /// proche, qui s'ouvre et se tourne vers le joueur à moins de 3 blocs et dont les pages tournent.
    fn enchant_books(&mut self, world: &ClientWorld, cam: &Camera) {
        let eye = cam.eye;
        let table = registry().default_state("enchanting_table");
        // Recherche des tables toutes les 20 images dans un rayon de 24 blocs (±12 en hauteur).
        if self.book_scan == 0 {
            self.book_tables.clear();
            let c = BlockPos::from_vec(eye);
            for y in (c.y - 12).max(0)..=(c.y + 12).min(255) {
                for z in c.z - 24..=c.z + 24 {
                    for x in c.x - 24..=c.x + 24 {
                        let p = BlockPos::new(x, y, z);
                        if world.get(p) == table {
                            self.book_tables.push(p);
                        }
                    }
                }
            }
            self.books.retain(|p, _| world.get(*p) == table);
        }
        self.book_scan = (self.book_scan + 1) % 20;
        // Ticks à 20 Hz depuis l'horloge du moteur de rendu.
        let now = self.book_clock.elapsed().as_secs_f32() * 20.0;
        let positions = self.book_tables.clone();
        let mut model = enchant_book();
        for p in positions {
            let center = DVec3::new(p.x as f64 + 0.5, p.y as f64 + 0.5, p.z as f64 + 0.5);
            if center.distance_squared(eye) > 64.0 * 64.0 {
                continue;
            }
            let rel = (center - eye).as_vec3();
            if !cam.aabb_visible(rel - Vec3::splat(1.0), rel + Vec3::splat(1.5)) {
                continue;
            }
            let anim = self.books.entry(p).or_default();
            let mut seed =
                (p.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p.z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ p.y as u64 | 1;
            while (anim.ticks as f32) < now.floor() {
                // Joueur (caméra) le plus proche à moins de 3 blocs du centre de la table.
                let d = eye - center;
                let near = (d.length_squared() < 9.0).then_some((d.x, d.z));
                seed = seed.wrapping_add(anim.ticks as u64);
                anim.tick(near, &mut seed);
                if anim.ticks as f32 + 40.0 < now {
                    // Rattrapage borné (table rechargée après une longue absence).
                    anim.ticks = now as u32;
                }
            }
            let a = *anim;
            let pt = now.fract();
            let tick = a.ticks as f32 + pt;
            let mut rot = a.rot - a.prev_rot;
            while rot >= PI {
                rot -= 2.0 * PI;
            }
            while rot < -PI {
                rot += 2.0 * PI;
            }
            let rot = a.prev_rot + rot * pt;
            let flip = a.prev_flip + (a.flip - a.prev_flip) * pt;
            let f4 = (((flip + 0.25).fract()) * 1.6 - 0.3).clamp(0.0, 1.0);
            let f5 = (((flip + 0.75).fract()) * 1.6 - 0.3).clamp(0.0, 1.0);
            let spread = a.prev_spread + (a.spread - a.prev_spread) * pt;
            set_book_state(&mut model, tick, f4, f5, spread);
            let base = DVec3::new(p.x as f64 + 0.5, p.y as f64 + 0.75, p.z as f64 + 0.5) - eye;
            let root = Mat4::from_translation(base.as_vec3() + Vec3::new(0.0, 0.1 + (tick * 0.1).sin() * 0.01, 0.0))
                * Mat4::from_rotation_y(-rot)
                * Mat4::from_rotation_z(80f32.to_radians());
            let light = Self::light_at(world, p.up(), false);
            self.emit_model(&model, &root, "entity/enchanting_table_book", [1.0; 3], light, false, false);
        }
    }

    /// LivingRenderer.render ; renvoie le rayon d'ombre.
    #[allow(clippy::too_many_arguments)]
    fn living(&mut self, e: &ClientEntity, t: &str, rel: Vec3, pt: f32, light: [u8; 2], tables: &BlockTables) -> f32 {
        let Some(mut m) = model_for(t) else { return 0.0 };
        let body = lerp_angle(pt, e.prev_yaw, e.yaw);
        let head = lerp_angle(pt, e.prev_head_yaw, e.head_yaw);
        let amount = (e.prev_limb_swing_amount + (e.limb_swing_amount - e.prev_limb_swing_amount) * pt).min(1.0);
        let mut swing = e.limb_swing - e.limb_swing_amount * (1.0 - pt);
        if e.meta.baby {
            swing *= 3.0;
        }
        let swing_progress = if e.swing_ticks > 0 { ((e.swing_ticks as f32 - 1.0 + pt) / 6.0).clamp(0.0, 1.0) } else { 0.0 };
        let a = Anim {
            limb_swing: swing,
            limb_amount: amount,
            age: e.age as f32 + pt,
            net_head_yaw: wrap_deg(head - body),
            head_pitch: e.prev_pitch + (e.pitch - e.prev_pitch) * pt,
            swing: swing_progress,
            sneaking: e.meta.sneaking,
            on_ground: e.on_ground,
            eat_ticks: if e.eat_ticks > 0 { (e.eat_ticks as f32 - pt).max(0.01) } else { 0.0 },
            flags: e.meta.flags,
            squish: if matches!(t, "slime" | "magma_cube") { self.squish_factor(e, pt) } else { 0.0 },
        };
        animate(&mut m, t, &a);
        let hp = a.head_pitch.to_radians();
        let hy = a.net_head_yaw.to_radians();
        let bow = e.equipment[0].name().ends_with("bow") && matches!(t, "skeleton" | "stray" | "wither_skeleton");
        if bow {
            // SkeletonModel (bras tendus vers l'avant, arc tenu).
            if let Some(p) = m.part_mut("right_arm") {
                p.rot = Vec3::new(-PI / 2.0 + hp, -0.1 + hy, 0.0);
            }
            if let Some(p) = m.part_mut("left_arm") {
                p.rot = Vec3::new(-1.5 + hp, 0.1 + hy + 0.4, 0.0);
            }
        }
        let carried = (t == "enderman" && e.meta.variant != 0).then_some(e.meta.variant);
        let angry = t == "enderman" && e.meta.flags & 4 != 0;
        if t == "enderman" {
            if carried.is_some() {
                for (n, z) in [("right_arm", 0.05), ("left_arm", -0.05)] {
                    if let Some(p) = m.part_mut(n) {
                        p.rot.x = -0.5;
                        p.rot.z = z;
                    }
                }
            }
            if angry {
                // Bouche ouverte : la mâchoire (couche « hat ») bascule.
                if let Some(p) = m.part_mut("hat") {
                    p.rot.x -= 0.3;
                }
            }
        }
        let mut root = Mat4::from_translation(rel) * Mat4::from_rotation_y((180.0 - body).to_radians());
        if e.death_ticks > 0 {
            let f = ((e.death_ticks as f32 + pt - 1.0) / 20.0 * 1.6).max(0.0).sqrt().min(1.0);
            root *= Mat4::from_rotation_z((f * m.death_rot).to_radians());
        }
        if angry {
            // EndermanRenderer.getRenderOffset : tremblement quand il crie.
            let h = (e.id.wrapping_mul(2654435761) ^ (e.age.wrapping_mul(40503))) as f32;
            root = Mat4::from_translation(Vec3::new((h * 0.37).sin() * 0.02, 0.0, (h * 0.91).cos() * 0.02)) * root;
        }
        root *= Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
        let mut swell = 0.0f32;
        if t == "creeper" {
            // CreeperRenderer.preRenderCallback : gonflement (mèche de 30 ticks).
            if e.meta.flags & 1 != 0 {
                let start = *self.swell_start.entry(e.id).or_insert(e.age as f32 + pt);
                swell = ((e.age as f32 + pt - start).clamp(0.0, 30.0) / 28.0).min(1.0);
                let mut f = swell;
                let f2 = 1.0 + (f * 100.0).sin() * f * 0.01;
                f = (f * f) * (f * f);
                let (sxz, sy) = ((1.0 + f * 0.4) * f2, (1.0 + f * 0.1) / f2);
                root *= Mat4::from_scale(Vec3::new(sxz, sy, sxz));
            } else {
                self.swell_start.remove(&e.id);
            }
        }
        // `preRenderCallback` : échelles propres (ghast 4.5, squelette wither 1.2, araignée venimeuse 0.7,
        // chauve-souris 0.35, slimes selon la taille et l'écrasement).
        let size = e.meta.variant.clamp(1, 4) as f32;
        match t {
            "ghast" => root *= Mat4::from_scale(Vec3::splat(4.5)),
            "wither_skeleton" => root *= Mat4::from_scale(Vec3::splat(1.2)),
            "cave_spider" => root *= Mat4::from_scale(Vec3::splat(0.7)),
            "bat" => root *= Mat4::from_scale(Vec3::splat(0.35)),
            "slime" | "magma_cube" => {
                let f = a.squish / (size * 0.5 + 1.0);
                let f1 = 1.0 / (f + 1.0);
                let k = if t == "slime" { 0.999 } else { 1.0 };
                root *= Mat4::from_scale(Vec3::new(f1 * size * k, 1.0 / f1 * size * k, f1 * size * k));
            }
            _ => {}
        }
        root *= Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0));
        let hurt = e.hurt_ticks > 0 || e.death_ticks > 0;
        let flags = e.meta.flags;
        // Skin propre au joueur si elle a été reçue et envoyée au GPU.
        let skin_key = match &e.kind {
            EntityKind::Player { name } => Some(format!("skin/{}", name.to_ascii_lowercase())).filter(|k| self.textures.contains_key(k)),
            _ => None,
        };
        let texture = match t {
            "player" => skin_key.as_deref().unwrap_or("entity/steve"),
            "ghast" if flags & 4 != 0 => "entity/ghast/ghast_shooting",
            "strider" if flags & 64 != 0 => "entity/strider/strider_cold",
            "wolf" if flags & 16 != 0 => "entity/wolf/wolf_tame",
            "wolf" if flags & 4 != 0 => "entity/wolf/wolf_angry",
            _ => m.texture,
        };
        // Blaze et cube de magma : pleine luminosité (`getBlockLight` = 15).
        let light = if matches!(t, "blaze" | "magma_cube") { [240, light[1].max(240)] } else { light };
        self.emit_model(&m, &root, texture, [1.0; 3], light, hurt, e.meta.baby);
        match t {
            // SlimeGelLayer : gelée translucide autour du cube intérieur.
            "slime" => {
                if let Some(o) = model_for("slime_outer") {
                    self.emit_model_ex(&o, &root, "entity/slime/slime", [1.0; 4], light, hurt, false, true);
                }
            }
            // StrayClothingLayer / DrownedOuterLayer : calque agrandi de 0.25.
            "stray" | "drowned" => {
                let tex = if t == "stray" { "entity/skeleton/stray_overlay" } else { "entity/zombie/drowned_outer_layer" };
                let mut o = m.clone();
                o.parts.iter_mut().flat_map(|p| p.cubes.iter_mut()).for_each(|c| c.grow += 0.25);
                self.emit_model_ex(&o, &root, tex, [1.0; 4], light, hurt, e.meta.baby, true);
            }
            // WolfCollarLayer (collier rouge par défaut).
            "wolf" if flags & 16 != 0 => {
                self.emit_model(&m, &root, "entity/wolf/wolf_collar", [0.6, 0.15, 0.15], light, hurt, e.meta.baby);
            }
            _ => {}
        }
        if swell > 0.0 {
            let f = swell * swell * swell * swell;
            if ((f * 10.0) as i32) % 2 != 0 {
                // Flash blanc (getOverlayProgress) : le modèle est redessiné en blanc translucide.
                let big = Mat4::from_scale(Vec3::splat(1.002));
                self.emit_model_ex(&m, &(root * big), "misc/white", [1.0, 1.0, 1.0, f.clamp(0.5, 1.0)], light, false, false, true);
            }
        }
        match t {
            "spider" | "cave_spider" => self.emit_model_ex(&m, &root, "entity/spider_eyes", [1.0; 4], [240, 240], false, false, true),
            "enderman" => self.emit_model_ex(&m, &root, "entity/enderman/enderman_eyes", [1.0; 4], [240, 240], false, false, true),
            _ => {}
        }
        if let Some(state) = carried {
            // EndermanHeldBlockLayer.
            let bm = root
                * Mat4::from_translation(Vec3::new(0.0, 0.6875, -0.75))
                * Mat4::from_rotation_x(20f32.to_radians())
                * Mat4::from_rotation_y(45f32.to_radians())
                * Mat4::from_translation(Vec3::new(0.25, 0.1875, 0.25))
                * Mat4::from_scale(Vec3::new(-0.5, -0.5, 0.5))
                * Mat4::from_rotation_y(90f32.to_radians());
            self.block_model(tables, state as BlockStateId, BlockPos::ZERO, &bm, light, false);
        }
        if matches!(t, "player" | "zombie" | "husk" | "drowned" | "skeleton" | "stray" | "wither_skeleton") {
            self.armor_layers(e, t, &a, &root, light, hurt);
        }
        if matches!(t, "player" | "zombie" | "husk" | "drowned" | "skeleton" | "stray" | "wither_skeleton" | "piglin" | "zombified_piglin")
            && !e.meta.baby
        {
            self.held_item(e, &m, &root, light, tables);
        }
        // Contrat serveur (mob.rs) : flags & 2 = mouton tondu.
        if t == "sheep" && e.meta.flags & 2 == 0 {
            let mut w = sheep_wool();
            animate(&mut w, "sheep", &a);
            let texture = w.texture;
            self.emit_model(&w, &root, texture, sheep_color(e.meta.variant), light, hurt, e.meta.baby);
        }
        m.shadow
    }

    /// Orbe d'expérience : sprite face caméra, teinte animée, lumière maximale.
    fn xp_orb(&mut self, cam: &Camera, value: u16, e: &ClientEntity, rel: Vec3, pt: f32) {
        let i = xp_orb_icon(value);
        let (cu, cv) = ((i % 4) as f32 * 0.25, (i / 4) as f32 * 0.25);
        let [r, g, b] = xp_orb_color(e.age as f32 + pt);
        let col = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 0.5];
        let c = rel + Vec3::new(0.0, 0.1, 0.0);
        let at = |x: f32, y: f32| c + cam.right * (x * 0.3) + cam.up * (y * 0.3);
        self.batch.quad(
            true,
            "entity/experience_orb",
            [
                ev(at(-0.5, -0.25), [cu, cv + 0.25], col, Vec3::ZERO, [240, 240], false),
                ev(at(0.5, -0.25), [cu + 0.25, cv + 0.25], col, Vec3::ZERO, [240, 240], false),
                ev(at(0.5, 0.75), [cu + 0.25, cv], col, Vec3::ZERO, [240, 240], false),
                ev(at(-0.5, 0.75), [cu, cv], col, Vec3::ZERO, [240, 240], false),
            ],
        );
    }

    /// `BipedArmorLayer` : une couche par emplacement (cuir teinté + surcouche non teintée).
    fn armor_layers(&mut self, e: &ClientEntity, t: &str, a: &Anim, root: &Mat4, light: [u8; 2], hurt: bool) {
        for slot in [5u8, 4, 3, 2] {
            let stack = &e.equipment[slot as usize];
            if stack.is_empty() {
                continue;
            }
            let Some(mat) = armor_material(stack.name(), slot) else { continue };
            let layer = if slot == 3 { 2 } else { 1 };
            let mut m = armor_model(if slot == 3 { 0.5 } else { 1.0 }, slot);
            let mut anim = *a;
            anim.eat_ticks = 0.0;
            animate(&mut m, if t == "player" { "zombie" } else { t }, &anim);
            let pick = |this: &Self, suffix: &str| -> String {
                let pack = format!("models/armor/{mat}_layer_{layer}{suffix}");
                if this.textures.contains_key(&pack) {
                    pack
                } else {
                    format!("entity/armor/{mat}_layer_{layer}{suffix}")
                }
            };
            let tint = if mat == "leather" { stack.tag.as_ref().and_then(|t| t.color).unwrap_or(0xA06540) } else { 0xFFFFFF };
            let rgb = [(tint >> 16 & 255) as f32 / 255.0, (tint >> 8 & 255) as f32 / 255.0, (tint & 255) as f32 / 255.0];
            let tex = pick(self, "");
            self.emit_model(&m, root, &tex, rgb, light, hurt, e.meta.baby);
            if mat == "leather" {
                let tex = pick(self, "_overlay");
                self.emit_model_ex(&m, root, &tex, [1.0; 4], light, hurt, e.meta.baby, true);
            }
        }
    }

    /// `HeldItemLayer` : objet de la main droite, transformation « third person » de l'objet.
    fn held_item(&mut self, e: &ClientEntity, m: &EntityModel, root: &Mat4, light: [u8; 2], tables: &BlockTables) {
        self.held_item_in(e, 0, m, root, light, tables);
        if !e.equipment[1].is_empty() {
            self.held_item_in(e, 1, m, root, light, tables);
        }
    }

    /// Objet d'une main (0 droite, 1 gauche : décalage miroir sur le bras gauche).
    fn held_item_in(&mut self, e: &ClientEntity, slot: usize, m: &EntityModel, root: &Mat4, light: [u8; 2], tables: &BlockTables) {
        let stack = &e.equipment[slot];
        if stack.is_empty() {
            return;
        }
        let arm_name = if slot == 0 { "right_arm" } else { "left_arm" };
        let Some(arm) = m.parts.iter().find(|p| p.name == arm_name) else { return };
        let name = stack.name();
        let is_block = matches!(self.items.get(stack.item as usize), Some(ItemModel::Block { .. }))
            || self.baked_items.get(stack.item as usize).map(|b| b.is_some()).unwrap_or(false);
        // Display « thirdperson_righthand » (rotation XYZ en degrés, translation en pixels, échelle).
        let (rot, tr, sc): ([f32; 3], [f32; 3], f32) = if name == "shield" {
            // item/shield.json : thirdperson_righthand / thirdperson_lefthand.
            ([0.0, 90.0, 0.0], [10.0, 6.0, if slot == 0 { -4.0 } else { 12.0 }], 1.0)
        } else if name == "bow" {
            ([-80.0, 260.0, -40.0], [-1.0, -2.0, 2.5], 0.9)
        } else if name == "crossbow" {
            ([-90.0, 0.0, -60.0], [2.0, 0.1, -3.0], 0.9)
        } else if name == "fishing_rod" || name == "carrot_on_a_stick" || name == "warped_fungus_on_a_stick" {
            ([0.0, 90.0, 55.0], [0.0, 4.0, 2.5], 0.85)
        } else if is_block {
            ([75.0, 45.0, 0.0], [0.0, 2.5, 0.0], 0.375)
        } else if ["_sword", "_pickaxe", "_axe", "_shovel", "_hoe"].iter().any(|s| name.ends_with(s))
            || name == "stick"
            || name == "trident"
        {
            ([0.0, -90.0, 55.0], [0.0, 4.0, 0.5], 0.85)
        } else {
            ([0.0, 0.0, 0.0], [0.0, 3.0, 1.0], 0.55)
        };
        let item_t = Mat4::from_translation(Vec3::from(tr) / 16.0)
            * Mat4::from_euler(glam::EulerRot::XYZ, rot[0].to_radians(), rot[1].to_radians(), rot[2].to_radians())
            * Mat4::from_scale(Vec3::splat(sc))
            * Mat4::from_translation(Vec3::splat(-0.5));
        let side = if slot == 0 { 1.0 } else { -1.0 };
        let mm = *root
            * m.part_matrix(arm)
            * Mat4::from_rotation_x(-PI / 2.0)
            * Mat4::from_rotation_y(PI)
            * Mat4::from_translation(Vec3::new(side / 16.0, 0.125, -0.625))
            * item_t;
        self.item_model(stack, &mm, light, tables);
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_model(&mut self, m: &EntityModel, root: &Mat4, texture: &str, rgb: [f32; 3], light: [u8; 2], hurt: bool, baby: bool) {
        self.emit_model_ex(m, root, texture, [rgb[0], rgb[1], rgb[2], 1.0], light, hurt, baby, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_model_ex(
        &mut self,
        m: &EntityModel,
        root: &Mat4,
        texture: &str,
        col: [f32; 4],
        light: [u8; 2],
        hurt: bool,
        baby: bool,
        translucent: bool,
    ) {
        let tex = if self.textures.contains_key(texture) { texture } else { "entity/steve" };
        let quads = model_quads(m, root, baby);
        for q in quads {
            self.batch.quad(translucent, tex, q.map(|v| ev(v.pos, v.uv, col, v.normal, light, hurt)));
        }
    }

    /// Quads d'un modèle de bloc (blocs qui tombent, objets-blocs), lumière plate + ombrage.
    fn block_model(&mut self, tables: &BlockTables, state: BlockStateId, pos: BlockPos, m: &Mat4, light: [u8; 2], diffuse: bool) {
        let model = tables.model(state, pos);
        let model = model.clone();
        self.baked_quads(tables, &model, Some(state), m, light, diffuse);
    }

    fn baked_quads(
        &mut self,
        tables: &BlockTables,
        model: &BakedModel,
        state: Option<BlockStateId>,
        m: &Mat4,
        light: [u8; 2],
        diffuse: bool,
    ) {
        let nm = glam::Mat3::from_mat4(*m);
        let tint = state.map(|s| item_tint(tables.state(s).tint)).unwrap_or(0xFFFFFF);
        for q in &model.quads {
            let (dx, dy, dz) = q.face.offset();
            let n = (nm * Vec3::new(dx as f32, dy as f32, dz as f32)).normalize_or_zero();
            let shade = if diffuse { 1.0 } else { face_shade(q.face, q.shade, false) };
            let t = if q.tint >= 0 { tint } else { 0xFFFFFF };
            let col =
                [(t >> 16 & 255) as f32 / 255.0 * shade, (t >> 8 & 255) as f32 / 255.0 * shade, (t & 255) as f32 / 255.0 * shade, 1.0];
            let normal = if diffuse { n } else { Vec3::ZERO };
            let v = [0, 1, 2, 3].map(|i| ev(m.transform_point3(Vec3::from(q.pos[i])), q.uv[i], col, normal, light, false));
            self.batch.quad(false, ATLAS, v);
        }
    }

    /// Item au sol (ItemEntityRenderer) : flottement, rotation, transformation « ground ».
    fn item_entity(&mut self, stack: &ItemStack, e: &ClientEntity, rel: Vec3, pt: f32, light: [u8; 2], tables: &BlockTables) {
        let hover = (e.id.wrapping_mul(2654435761) % 1000) as f32 / 1000.0 * std::f32::consts::TAU;
        let age = e.age as f32 + pt;
        let bob = (age / 10.0 + hover).sin() * 0.1 + 0.1;
        let is_block = matches!(self.items.get(stack.item as usize), Some(ItemModel::Block { .. }))
            || self.baked_items.get(stack.item as usize).map(|b| b.is_some()).unwrap_or(false);
        if stack.name() == "shield" {
            // item/shield.json, affichage « ground » : translation 4/4/2, échelle 0,25.
            let m = Mat4::from_translation(rel + Vec3::new(0.0, bob + 0.25 * 0.25, 0.0))
                * Mat4::from_rotation_y(age / 20.0 + hover)
                * item_display([0.0; 3], [4.0, 4.0, 2.0], 0.25);
            self.item_model(stack, &m, light, tables);
            return;
        }
        let (scale, ty) = if is_block { (0.25, 3.0) } else { (0.5, 2.0) };
        let m = Mat4::from_translation(rel + Vec3::new(0.0, bob + 0.25 * scale, 0.0))
            * Mat4::from_rotation_y(age / 20.0 + hover)
            * Mat4::from_translation(Vec3::new(0.0, ty / 16.0, 0.0))
            * Mat4::from_scale(Vec3::splat(scale))
            * Mat4::from_translation(Vec3::splat(-0.5));
        self.item_model(stack, &m, light, tables);
    }

    /// Modèle d'item dans l'espace 0..1 transformé par `m` (sol, main).
    pub fn item_model(&mut self, stack: &ItemStack, m: &Mat4, light: [u8; 2], tables: &BlockTables) {
        if stack.name() == "shield" {
            // `builtin/entity` : modèle 3D du bouclier (le repère reçu inclut déjà l'affichage du bouclier).
            for q in shield_quads(m) {
                self.batch.quad(false, SHIELD_TEX, q.map(|v| ev(v.pos, v.uv, [1.0; 4], v.normal, light, false)));
            }
            return;
        }
        if let Some(b) = self.baked_items.get(stack.item as usize).cloned().flatten() {
            let state = registry().item_to_block(stack.item).map(|b| registry().block(b).default_state);
            self.baked_quads(tables, &b, state, m, light, true);
            return;
        }
        match self.items.get(stack.item as usize).cloned() {
            Some(ItemModel::Block { state }) => {
                let model = tables.model(state, BlockPos::ZERO).clone();
                self.baked_quads(tables, &model, Some(state), m, light, true);
            }
            Some(ItemModel::Flat { .. }) | Some(ItemModel::Special { .. }) => {
                let quads = self.flat_item(stack.item);
                let nm = glam::Mat3::from_mat4(*m);
                for q in quads.iter() {
                    let n = (nm * q.normal).normalize_or_zero();
                    let v = [0, 1, 2, 3].map(|i| ev(m.transform_point3(q.pos[i]), q.uv[i], [1.0; 4], n, light, false));
                    self.batch.quad(false, ATLAS, v);
                }
            }
            None => {}
        }
    }

    /// Extrusion d'un sprite d'item (faces avant/arrière + bords par pixel, épaisseur 1/16).
    fn flat_item(&mut self, item: ItemId) -> Arc<Vec<ItemQuad>> {
        if let Some(q) = self.item_cache.get(&item) {
            return q.clone();
        }
        let sprites: Vec<voxel_assets::AtlasSprite> = match self.items.get(item as usize) {
            Some(ItemModel::Flat { layers }) => layers.iter().map(|l| l.0.clone()).collect(),
            Some(ItemModel::Special { fallback }) => vec![fallback.clone()],
            _ => Vec::new(),
        };
        let a = Arc::new(self.extrude(sprites));
        self.item_cache.insert(item, a.clone());
        a
    }

    /// Variante d'objet plat à partir d'un sprite d'atlas nommé (ex. `item/bow_pulling_1`). Faux si absent.
    pub fn item_sprite_model(&mut self, sprite: &str, m: &Mat4, light: [u8; 2]) -> bool {
        let quads = match self.sprite_cache.get(sprite) {
            Some(q) => q.clone(),
            None => {
                let Some(sp) = self.sprites.get(sprite).cloned() else { return false };
                let q = Arc::new(self.extrude(vec![sp]));
                self.sprite_cache.insert(sprite.to_string(), q.clone());
                q
            }
        };
        let nm = glam::Mat3::from_mat4(*m);
        for q in quads.iter() {
            let n = (nm * q.normal).normalize_or_zero();
            let v = [0, 1, 2, 3].map(|i| ev(m.transform_point3(q.pos[i]), q.uv[i], [1.0; 4], n, light, false));
            self.batch.quad(false, ATLAS, v);
        }
        true
    }

    fn extrude(&self, sprites: Vec<voxel_assets::AtlasSprite>) -> Vec<ItemQuad> {
        let mut out = Vec::new();
        let (z0, z1) = (7.5 / 16.0, 8.5 / 16.0);
        for sp in sprites {
            let (u0, v0, u1, v1) = (sp.u0, sp.v0, sp.u1, sp.v1);
            out.push(ItemQuad {
                pos: [Vec3::new(0.0, 1.0, z1), Vec3::new(0.0, 0.0, z1), Vec3::new(1.0, 0.0, z1), Vec3::new(1.0, 1.0, z1)],
                uv: [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
                normal: Vec3::Z,
            });
            out.push(ItemQuad {
                pos: [Vec3::new(1.0, 1.0, z0), Vec3::new(1.0, 0.0, z0), Vec3::new(0.0, 0.0, z0), Vec3::new(0.0, 1.0, z0)],
                uv: [[u1, v0], [u1, v1], [u0, v1], [u0, v0]],
                normal: Vec3::NEG_Z,
            });
            let (w, h) = (sp.w.max(1), sp.h.max(1));
            let img = &self.atlas_image;
            let opaque = |x: i32, y: i32| -> bool {
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    return false;
                }
                let (ax, ay) = (sp.x + x as u32, sp.y + y as u32);
                ax < img.width() && ay < img.height() && img.get_pixel(ax, ay)[3] > 0
            };
            for py in 0..h as i32 {
                for px in 0..w as i32 {
                    if !opaque(px, py) {
                        continue;
                    }
                    let (x0, x1) = (px as f32 / w as f32, (px + 1) as f32 / w as f32);
                    let (y1, y0) = (1.0 - py as f32 / h as f32, 1.0 - (py + 1) as f32 / h as f32);
                    let cu = u0 + (u1 - u0) * (px as f32 + 0.5) / w as f32;
                    let cv = v0 + (v1 - v0) * (py as f32 + 0.5) / h as f32;
                    let uv = [[cu, cv]; 4];
                    if !opaque(px - 1, py) {
                        out.push(ItemQuad {
                            pos: [Vec3::new(x0, y1, z0), Vec3::new(x0, y0, z0), Vec3::new(x0, y0, z1), Vec3::new(x0, y1, z1)],
                            uv,
                            normal: Vec3::NEG_X,
                        });
                    }
                    if !opaque(px + 1, py) {
                        out.push(ItemQuad {
                            pos: [Vec3::new(x1, y1, z1), Vec3::new(x1, y0, z1), Vec3::new(x1, y0, z0), Vec3::new(x1, y1, z0)],
                            uv,
                            normal: Vec3::X,
                        });
                    }
                    if !opaque(px, py - 1) {
                        out.push(ItemQuad {
                            pos: [Vec3::new(x0, y1, z0), Vec3::new(x0, y1, z1), Vec3::new(x1, y1, z1), Vec3::new(x1, y1, z0)],
                            uv,
                            normal: Vec3::Y,
                        });
                    }
                    if !opaque(px, py + 1) {
                        out.push(ItemQuad {
                            pos: [Vec3::new(x0, y0, z1), Vec3::new(x0, y0, z0), Vec3::new(x1, y0, z0), Vec3::new(x1, y0, z1)],
                            uv,
                            normal: Vec3::NEG_Y,
                        });
                    }
                }
            }
        }
        out
    }

    /// ArrowRenderer 1.16.5.
    fn thrown_sprite(&mut self, cam: &Camera, sprite: &str, c: Vec3, light: [u8; 2]) {
        let Some(sp) = self.sprites.get(sprite).cloned() else { return };
        let at = |x: f32, y: f32| c + cam.right * (x * 0.5) + cam.up * (y * 0.5);
        let w = [1.0; 4];
        let n = -cam.forward;
        self.batch.quad(
            false,
            ATLAS,
            [
                ev(at(-0.5, -0.5), [sp.u0, sp.v1], w, n, light, false),
                ev(at(0.5, -0.5), [sp.u1, sp.v1], w, n, light, false),
                ev(at(0.5, 0.5), [sp.u1, sp.v0], w, n, light, false),
                ev(at(-0.5, 0.5), [sp.u0, sp.v0], w, n, light, false),
            ],
        );
    }

    /// Sprite d'atlas face caméra de côté `side`.
    fn sprite_sized(&mut self, cam: &Camera, sprite: &str, c: Vec3, side: f32, light: [u8; 2]) {
        let Some(sp) = self.sprites.get(sprite).cloned() else { return };
        let at = |x: f32, y: f32| c + cam.right * (x * side) + cam.up * (y * side);
        let w = [1.0; 4];
        let n = -cam.forward;
        self.batch.quad(
            false,
            ATLAS,
            [
                ev(at(-0.5, -0.5), [sp.u0, sp.v1], w, n, light, false),
                ev(at(0.5, -0.5), [sp.u1, sp.v1], w, n, light, false),
                ev(at(0.5, 0.5), [sp.u1, sp.v0], w, n, light, false),
                ev(at(-0.5, 0.5), [sp.u0, sp.v0], w, n, light, false),
            ],
        );
    }

    /// `SlimeEntity.tick` côté client : écrasement à l'atterrissage (-0.5) et au saut (1.0), amorti 0.6.
    fn squish_factor(&mut self, e: &ClientEntity, pt: f32) -> f32 {
        let st = self.squish.entry(e.id).or_insert((e.age, e.on_ground, 0.0, 0.0, 0.0));
        while st.0 < e.age {
            st.0 += 1;
            st.4 = st.3;
            st.3 += (st.2 - st.3) * 0.5;
            if e.on_ground && !st.1 {
                st.2 = -0.5;
            } else if !e.on_ground && st.1 {
                st.2 = 1.0;
            }
            st.1 = e.on_ground;
            st.2 *= 0.6;
        }
        st.4 + (st.3 - st.4) * pt
    }

    fn arrow(&mut self, e: &ClientEntity, rel: Vec3, pt: f32, light: [u8; 2]) {
        let yaw = lerp_angle(pt, e.prev_yaw, e.yaw);
        let pitch = e.prev_pitch + (e.pitch - e.prev_pitch) * pt;
        let base = Mat4::from_translation(rel)
            * Mat4::from_rotation_y((yaw - 90.0).to_radians())
            * Mat4::from_rotation_z(pitch.to_radians())
            * Mat4::from_rotation_x(45f32.to_radians())
            * Mat4::from_scale(Vec3::splat(0.05625))
            * Mat4::from_translation(Vec3::new(-4.0, 0.0, 0.0));
        let tex = "entity/projectiles/arrow";
        let w = [1.0; 4];
        let mk = |m: &Mat4, p: [f32; 3], uv: [f32; 2], n: [f32; 3]| {
            ev(m.transform_point3(Vec3::from(p)), uv, w, glam::Mat3::from_mat4(*m) * Vec3::from(n), light, false)
        };
        let b = &base;
        self.batch.quad(
            false,
            tex,
            [
                mk(b, [-7.0, -2.0, -2.0], [0.0, 0.15625], [-1.0, 0.0, 0.0]),
                mk(b, [-7.0, -2.0, 2.0], [0.15625, 0.15625], [-1.0, 0.0, 0.0]),
                mk(b, [-7.0, 2.0, 2.0], [0.15625, 0.3125], [-1.0, 0.0, 0.0]),
                mk(b, [-7.0, 2.0, -2.0], [0.0, 0.3125], [-1.0, 0.0, 0.0]),
            ],
        );
        self.batch.quad(
            false,
            tex,
            [
                mk(b, [-7.0, 2.0, -2.0], [0.0, 0.15625], [1.0, 0.0, 0.0]),
                mk(b, [-7.0, 2.0, 2.0], [0.15625, 0.15625], [1.0, 0.0, 0.0]),
                mk(b, [-7.0, -2.0, 2.0], [0.15625, 0.3125], [1.0, 0.0, 0.0]),
                mk(b, [-7.0, -2.0, -2.0], [0.0, 0.3125], [1.0, 0.0, 0.0]),
            ],
        );
        let mut m = base;
        for _ in 0..4 {
            m *= Mat4::from_rotation_x(90f32.to_radians());
            let n = [0.0, 1.0, 0.0];
            self.batch.quad(
                false,
                tex,
                [
                    mk(&m, [-8.0, -2.0, 0.0], [0.0, 0.0], n),
                    mk(&m, [8.0, -2.0, 0.0], [0.5, 0.0], n),
                    mk(&m, [8.0, 2.0, 0.0], [0.5, 0.15625], n),
                    mk(&m, [-8.0, 2.0, 0.0], [0.0, 0.15625], n),
                ],
            );
        }
    }

    /// Main / objet en première personne (`FirstPersonRenderer`, main droite, équipement complet).
    /// `rot` = rotation de vue sans balancement ; `bob` = balancement appliqué dans l'espace caméra.
    #[allow(clippy::too_many_arguments)]
    pub fn build_hand(
        &mut self,
        rot: &Mat4,
        bob: &Mat4,
        held: &ItemStack,
        swing: f32,
        equip: f32,
        use_ticks: f32,
        light: [u8; 2],
        tables: &BlockTables,
    ) {
        use std::f32::consts::PI;
        let inv = rot.inverse();
        let deg = |d: f32| d.to_radians();
        let sq = swing.sqrt();
        if held.is_empty() {
            // renderArmFirstPerson (main droite, f = 1).
            let f2 = -0.3 * (sq * PI).sin();
            let f3 = 0.4 * (sq * PI * 2.0).sin();
            let f4 = -0.4 * (swing * PI).sin();
            let f5 = (swing * swing * PI).sin();
            let f6 = (sq * PI).sin();
            let m = *bob
                * Mat4::from_translation(Vec3::new(f2 + 0.64000005, f3 - 0.6 - equip * 0.6, f4 - 0.71999997))
                * Mat4::from_rotation_y(deg(45.0))
                * Mat4::from_rotation_y(deg(f6 * 70.0))
                * Mat4::from_rotation_z(deg(f5 * -20.0))
                * Mat4::from_translation(Vec3::new(-1.0, 3.6, 3.5))
                * Mat4::from_rotation_z(deg(120.0))
                * Mat4::from_rotation_x(deg(200.0))
                * Mat4::from_rotation_y(deg(-135.0))
                * Mat4::from_translation(Vec3::new(5.6, 0.0, 0.0));
            let Some(mut pm) = model_for("player") else { return };
            animate(&mut pm, "player", &Anim::default());
            let mut quads = Vec::new();
            for name in ["right_arm", "right_sleeve"] {
                if let Some(p) = pm.part_mut(name) {
                    p.rot.x = 0.0;
                    let pmat = inv * m * p.matrix();
                    for c in &p.cubes {
                        emit_cube(&mut quads, &pmat, c, 64.0, 64.0);
                    }
                }
            }
            for q in quads {
                let tex = self.local_skin.clone().unwrap_or_else(|| "entity/steve".to_string());
                self.hand_batch.quad(false, &tex, q.map(|v| ev(v.pos, v.uv, [1.0; 4], v.normal, light, false)));
            }
            return;
        }
        // Objet tenu : balancement, transformSideFirstPerson, transformFirstPerson.
        let f5 = -0.4 * (sq * PI).sin();
        let f6 = 0.2 * (sq * PI * 2.0).sin();
        let f10 = -0.2 * (swing * PI).sin();
        let s1 = (swing * swing * PI).sin();
        let s2 = (sq * PI).sin();
        let name = held.name();
        let charged = name == "crossbow" && voxel_game::ranged::charged_count(held) > 0;
        let pulling = use_ticks >= 0.0 && matches!(name, "bow" | "crossbow") && !charged;
        let mut m = if pulling {
            // `FirstPersonRenderer` : arc / arbalète bandé (pas de balancement du bras).
            let (mut base, power) = if name == "bow" {
                let f = use_ticks / 20.0;
                let p = ((f * f + f * 2.0) / 3.0).min(1.0);
                let b = Mat4::from_translation(Vec3::new(-0.2785682, 0.18344387, 0.15731531))
                    * Mat4::from_rotation_x(deg(-13.935))
                    * Mat4::from_rotation_y(deg(35.3))
                    * Mat4::from_rotation_z(deg(-9.785));
                (b, p)
            } else {
                let ct = voxel_game::ranged::crossbow_charge_time(held).max(1) as f32;
                let b = Mat4::from_translation(Vec3::new(-0.4785682, -0.094387, 0.05731531))
                    * Mat4::from_rotation_x(deg(-11.935))
                    * Mat4::from_rotation_y(deg(65.3))
                    * Mat4::from_rotation_z(deg(-9.785));
                (b, (use_ticks / ct).clamp(0.0, 1.0))
            };
            if name == "bow" && power > 0.1 {
                let sh = ((use_ticks - 0.1) * 1.3).sin() * (power - 0.1);
                base *= Mat4::from_translation(Vec3::new(0.0, sh * 0.004, 0.0));
            }
            base =
                base * Mat4::from_translation(Vec3::new(0.0, 0.0, power * 0.04)) * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + power * 0.2));
            *bob * Mat4::from_translation(Vec3::new(0.56, -0.52 - equip * 0.6, -0.72)) * base * Mat4::from_rotation_y(deg(-45.0))
        } else {
            *bob * Mat4::from_translation(Vec3::new(f5, f6, f10))
                * Mat4::from_translation(Vec3::new(0.56, -0.52 - equip * 0.6, -0.72))
                * Mat4::from_rotation_y(deg(45.0 + s1 * -20.0))
                * Mat4::from_rotation_z(deg(s2 * -20.0))
                * Mat4::from_rotation_x(deg(s2 * -80.0))
                * Mat4::from_rotation_y(deg(-45.0))
        };
        let block_like = matches!(self.items.get(held.item as usize), Some(ItemModel::Block { .. }))
            || self.baked_items.get(held.item as usize).map(|b| b.is_some()).unwrap_or(false);
        // Affichage « firstperson_righthand » : block/block.json ou item/generated (handheld identique).
        let (r, t, sc) = if name == "shield" {
            // item/shield.json, et item/shield_blocking.json pendant la parade.
            if use_ticks >= 0.0 {
                ([0.0, 180.0, -5.0], [-15.0, 5.0, -11.0], 1.25)
            } else {
                ([0.0, 180.0, 5.0], [-10.0, 2.0, -10.0], 1.25)
            }
        } else if block_like {
            ([0.0, 45.0, 0.0], [0.0, 0.0, 0.0], 0.4)
        } else {
            ([0.0, -90.0, 25.0], [1.13, 3.2, 1.13], 0.68)
        };
        m = m
            * Mat4::from_translation(Vec3::from(t) / 16.0)
            * Mat4::from_rotation_x(deg(r[0]))
            * Mat4::from_rotation_y(deg(r[1]))
            * Mat4::from_rotation_z(deg(r[2]))
            * Mat4::from_scale(Vec3::splat(sc))
            * Mat4::from_translation(Vec3::splat(-0.5));
        std::mem::swap(&mut self.batch, &mut self.hand_batch);
        // Variantes vanilla (overrides) : bow_pulling_0..2, crossbow_pulling_0..2, crossbow_arrow.
        let variant = match name {
            "bow" if use_ticks >= 0.0 => {
                let p = use_ticks / 20.0;
                Some(format!(
                    "item/bow_pulling_{}",
                    if p >= 0.9 {
                        2
                    } else if p >= 0.65 {
                        1
                    } else {
                        0
                    }
                ))
            }
            "crossbow" if charged => Some("item/crossbow_arrow".to_string()),
            "crossbow" if use_ticks >= 0.0 => {
                let p = use_ticks / voxel_game::ranged::crossbow_charge_time(held).max(1) as f32;
                Some(format!(
                    "item/crossbow_pulling_{}",
                    if p >= 1.0 {
                        2
                    } else if p >= 0.58 {
                        1
                    } else {
                        0
                    }
                ))
            }
            _ => None,
        };
        let mm = inv * m;
        if !variant.map(|v| self.item_sprite_model(&v, &mm, light)).unwrap_or(false) {
            self.item_model(held, &mm, light, tables);
        }
        std::mem::swap(&mut self.batch, &mut self.hand_batch);
    }

    /// EntityRendererManager.renderShadow : quads sur les blocs pleins sous l'entité.
    fn shadow(&mut self, world: &ClientWorld, tables: &BlockTables, pos: DVec3, eye: DVec3, size: f32, weight: f32) {
        let reg = registry();
        let f = size as f64;
        let (i0, i1) = ((pos.x - f).floor() as i32, (pos.x + f).floor() as i32);
        let (k0, k1) = ((pos.y - f).floor() as i32, pos.y.floor() as i32);
        let (j0, j1) = ((pos.z - f).floor() as i32, (pos.z + f).floor() as i32);
        for x in i0..=i1 {
            for z in j0..=j1 {
                for y in k0..=k1 {
                    let bp = BlockPos::new(x, y, z);
                    let below = world.get(bp.down());
                    if reg.is_air(below) || !tables.state(below).has(super::blockinfo::flags::FULL_COLLISION) {
                        continue;
                    }
                    let l = world.sky_light(bp).max(world.block_light(bp));
                    if l <= 3 {
                        continue;
                    }
                    let bright = super::env::ambient_light(world.dimension, l as usize);
                    let a = ((weight as f64 - (pos.y - y as f64) / 2.0) * 0.5 * bright as f64) as f32;
                    if a < 0.0 {
                        continue;
                    }
                    let a = a.min(1.0);
                    let (x0, x1, yy, z0, z1) = (x as f64, x as f64 + 1.0, y as f64, z as f64, z as f64 + 1.0);
                    let uv = |px: f64, pz: f64| [(-(px - pos.x) / 2.0 / f + 0.5) as f32, (-(pz - pos.z) / 2.0 / f + 0.5) as f32];
                    let p = |px: f64, pz: f64| Vec3::new((px - eye.x) as f32, (yy - eye.y + 0.001) as f32, (pz - eye.z) as f32);
                    let c = [1.0, 1.0, 1.0, a];
                    let lt = [240, 240];
                    self.batch.quad(
                        true,
                        "misc/shadow",
                        [
                            ev(p(x0, z0), uv(x0, z0), c, Vec3::ZERO, lt, false),
                            ev(p(x0, z1), uv(x0, z1), c, Vec3::ZERO, lt, false),
                            ev(p(x1, z1), uv(x1, z1), c, Vec3::ZERO, lt, false),
                            ev(p(x1, z0), uv(x1, z0), c, Vec3::ZERO, lt, false),
                        ],
                    );
                }
            }
        }
    }

    /// Nom au-dessus d'une entité (EntityRenderer.renderName) : fond noir 25 %, texte blanc.
    fn name_tag(&mut self, cam: &Camera, anchor: Vec3, text: &str, light: [u8; 2], sneaking: bool) {
        let w = self.font.width(text) as f32;
        let (r, u) = (cam.right, cam.up);
        let s = 0.025;
        let at = |x: f32, y: f32| anchor + r * (x * s) - u * (y * s);
        let x0 = -w / 2.0;
        let bg = [0.0, 0.0, 0.0, 0.25];
        let lt = light;
        self.batch.quad(
            true,
            "misc/white",
            [
                ev(at(x0 - 1.0, -1.0), [0.0, 0.0], bg, Vec3::ZERO, lt, false),
                ev(at(x0 - 1.0, 8.0), [0.0, 1.0], bg, Vec3::ZERO, lt, false),
                ev(at(-x0 + 1.0, 8.0), [1.0, 1.0], bg, Vec3::ZERO, lt, false),
                ev(at(-x0 + 1.0, -1.0), [1.0, 0.0], bg, Vec3::ZERO, lt, false),
            ],
        );
        let alpha = if sneaking { 0.5 } else { 1.0 };
        let mut x = x0;
        let (cw, ch) = self.font_cell;
        let (tw, th) = (cw * 16.0, ch * 16.0);
        for c in text.chars() {
            let code = c as u32;
            if code >= 256 {
                x += 6.0;
                continue;
            }
            let adv = self.font.advance[code as usize] as f32;
            if c != ' ' {
                let (gx, gy) = ((code % 16) as f32 * cw, (code / 16) as f32 * ch);
                let gw = (adv - 1.0).max(0.0) * cw / 8.0;
                let (ua, va, ub, vb) = (gx / tw, gy / th, (gx + gw) / tw, (gy + ch) / th);
                let col = [1.0, 1.0, 1.0, alpha];
                let x1 = x + adv - 1.0;
                // Le texte est rendu légèrement devant le fond.
                let o = -cam.forward * 0.002;
                self.batch.quad(
                    true,
                    "font/ascii",
                    [
                        ev(at(x, 0.0) + o, [ua, va], col, Vec3::ZERO, lt, false),
                        ev(at(x, 8.0) + o, [ua, vb], col, Vec3::ZERO, lt, false),
                        ev(at(x1, 8.0) + o, [ub, vb], col, Vec3::ZERO, lt, false),
                        ev(at(x1, 0.0) + o, [ub, va], col, Vec3::ZERO, lt, false),
                    ],
                );
            }
            x += adv;
        }
    }

    /// Envoie les lots au GPU (monde et main).
    pub fn upload(&mut self, gfx: &Gfx) {
        self.world_gpu.upload(gfx, &mut self.batch);
        self.hand_gpu.upload(gfx, &mut self.hand_batch);
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, globals: &wgpu::BindGroup, translucent: bool) {
        self.draw_layer(pass, globals, translucent, &self.world_gpu);
    }

    pub fn draw_hand(&self, pass: &mut wgpu::RenderPass<'_>, globals: &wgpu::BindGroup) {
        self.draw_layer(pass, globals, false, &self.hand_gpu);
        self.draw_layer(pass, globals, true, &self.hand_gpu);
    }

    fn draw_layer(&self, pass: &mut wgpu::RenderPass<'_>, globals: &wgpu::BindGroup, translucent: bool, layer: &LayerGpu) {
        pass.set_bind_group(0, globals, &[]);
        pass.set_bind_group(2, &self.lightmap_group, &[]);
        pass.set_pipeline(if translucent { &self.translucent } else { &self.cutout });
        for (t, key, slot, n) in &layer.draws {
            if *t != translucent {
                continue;
            }
            let Some(bg) = self.textures.get(key).or_else(|| self.textures.get("misc/white")) else { continue };
            pass.set_bind_group(1, bg, &[]);
            pass.set_vertex_buffer(0, layer.buffers[*slot].0.slice(..));
            pass.draw(0..*n, 0..1);
        }
    }
}

/// Buffers GPU d'un ensemble de lots (réutilisés d'une frame à l'autre).
#[derive(Default)]
struct LayerGpu {
    buffers: Vec<(wgpu::Buffer, u64)>,
    draws: Vec<(bool, String, usize, u32)>,
}

impl LayerGpu {
    fn upload(&mut self, gfx: &Gfx, batch: &mut Batch) {
        self.draws.clear();
        let mut lots: Vec<(bool, String, Vec<EntityVertex>)> = Vec::new();
        for (k, v) in batch.cutout.iter_mut().filter(|(_, v)| !v.is_empty()) {
            lots.push((false, k.clone(), std::mem::take(v)));
        }
        for (k, v) in batch.translucent.iter_mut().filter(|(_, v)| !v.is_empty()) {
            lots.push((true, k.clone(), std::mem::take(v)));
        }
        lots.sort_by_key(|l| l.0);
        for (slot, (translucent, key, verts)) in lots.into_iter().enumerate() {
            let bytes: &[u8] = bytemuck::cast_slice(&verts);
            if slot >= self.buffers.len() || self.buffers[slot].1 < bytes.len() as u64 {
                let size = (bytes.len() as u64).max(64 * 1024).next_power_of_two();
                let b = gfx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("entités"),
                    size,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                if slot >= self.buffers.len() {
                    self.buffers.push((b, size));
                } else {
                    self.buffers[slot] = (b, size);
                }
            }
            gfx.queue.write_buffer(&self.buffers[slot].0, 0, bytes);
            self.draws.push((translucent, key, slot, verts.len() as u32));
        }
    }
}

/// Teinte d'un objet-bloc (`ItemColors` : couleurs par défaut hors monde).
fn item_tint(t: Tint) -> u32 {
    match t {
        Tint::None => 0xFFFFFF,
        // GrassColors.get(0.5, 1.0) et FoliageColors.getDefault().
        Tint::Grass => 0x7CBD6B,
        Tint::Foliage => 0x48B518,
        Tint::Water => 0x3F76E4,
        Tint::Constant(c) => c,
    }
}

/// Rasterise `quads` (ortho) dans `buf` avec tampon de profondeur ; `tex` échantillonnée au plus proche,
/// `tint` multiplicatif, `alpha_blend` pour les surcouches. `to_screen` renvoie (x, y, profondeur).
#[allow(clippy::too_many_arguments)]
fn raster_quads(
    buf: &mut image::RgbaImage,
    depth: &mut [f32],
    quads: &[[CubeVertex; 4]],
    tex: &image::RgbaImage,
    tint: [f32; 3],
    view: &Mat4,
    origin: Vec3,
    scale: f32,
    alpha_blend: bool,
) {
    let (bw, bh) = (buf.width() as i32, buf.height() as i32);
    let (tw, th) = (tex.width() as f32, tex.height() as f32);
    let nm = glam::Mat3::from_mat4(*view);
    for q in quads {
        let n = (nm * q[0].normal).normalize_or_zero();
        let shade = 0.62 + 0.28 * n.z.abs() + 0.10 * (-n.y).max(0.0);
        let sv = q.map(|v| {
            let p = view.transform_point3(v.pos);
            Vec3::new(origin.x + p.x * scale, origin.y + p.y * scale, p.z)
        });
        for tri in [[0usize, 1, 2], [0, 2, 3]] {
            let (a, b, c) = (sv[tri[0]], sv[tri[1]], sv[tri[2]]);
            let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if area.abs() < 1e-6 {
                continue;
            }
            let (x0, x1) = (a.x.min(b.x).min(c.x).floor().max(0.0) as i32, a.x.max(b.x).max(c.x).ceil().min(bw as f32 - 1.0) as i32);
            let (y0, y1) = (a.y.min(b.y).min(c.y).floor().max(0.0) as i32, a.y.max(b.y).max(c.y).ceil().min(bh as f32 - 1.0) as i32);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) / area;
                    let w1 = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = w0 * a.z + w1 * b.z + w2 * c.z;
                    let i = (y * bw + x) as usize;
                    if z > depth[i] {
                        continue;
                    }
                    let u = w0 * q[tri[0]].uv[0] + w1 * q[tri[1]].uv[0] + w2 * q[tri[2]].uv[0];
                    let v = w0 * q[tri[0]].uv[1] + w1 * q[tri[1]].uv[1] + w2 * q[tri[2]].uv[1];
                    let t = tex.get_pixel(((u * tw) as u32).min(tex.width() - 1), ((v * th) as u32).min(tex.height() - 1)).0;
                    if t[3] < 16 {
                        continue;
                    }
                    let col = [
                        (t[0] as f32 * tint[0] * shade).min(255.0),
                        (t[1] as f32 * tint[1] * shade).min(255.0),
                        (t[2] as f32 * tint[2] * shade).min(255.0),
                    ];
                    let out = if alpha_blend && t[3] < 255 {
                        let o = buf.get_pixel(x as u32, y as u32).0;
                        let k = t[3] as f32 / 255.0;
                        [0, 1, 2].map(|j| (o[j] as f32 * (1.0 - k) + col[j] * k) as u8)
                    } else {
                        [col[0] as u8, col[1] as u8, col[2] as u8]
                    };
                    buf.put_pixel(x as u32, y as u32, image::Rgba([out[0], out[1], out[2], 255]));
                    depth[i] = z;
                }
            }
        }
    }
}

/// Aperçu 3D du joueur de l'inventaire (`InventoryScreen.drawEntityOnScreen`) rasterisé sur le CPU :
/// modèle `player` + armure, suit la souris. `mx`, `my` = décalage vanilla de la souris
/// (`guiLeft + 51 - mouseX`, `guiTop + 75 - 50 - mouseY`). Image `w` x `h` (zone 51x72 mise à l'échelle).
pub fn render_player_preview(
    assets: &Assets,
    skin: Option<&image::RgbaImage>,
    equipment: &[ItemStack; 6],
    mx: f32,
    my: f32,
    w: u32,
    h: u32,
) -> image::RgbaImage {
    const SS: u32 = 2;
    let (bw, bh) = (w * SS, h * SS);
    let mut buf = image::RgbaImage::new(bw, bh);
    let mut depth = vec![f32::INFINITY; (bw * bh) as usize];
    let (f, f1) = ((mx / 40.0).atan(), (my / 40.0).atan());
    let body_yaw = 180.0 + f * 20.0;
    let a = Anim { net_head_yaw: f * 20.0, head_pitch: -f1 * 20.0, on_ground: true, ..Default::default() };
    let root = Mat4::from_rotation_y((180.0 - body_yaw).to_radians())
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0));
    // View : Rz(180) puis Rx(f1 * 20 deg) comme `drawEntityOnScreen`.
    let view = Mat4::from_rotation_z(PI) * Mat4::from_rotation_x(f1 * 20f32.to_radians());
    let k = w as f32 / 51.0 * SS as f32;
    let origin = Vec3::new(25.5 * k, 67.0 * k, 0.0);
    let scale = 30.0 * k;
    let tex_of = |name: &str| assets.textures.get(name).unwrap_or_else(|| assets.texture("entity/steve"));
    let mut m = model_for("player").expect("modèle joueur");
    animate(&mut m, "player", &a);
    // Skin du joueur si elle est connue (skin.png), sinon la skin par défaut.
    let body = skin.unwrap_or_else(|| tex_of("entity/steve"));
    raster_quads(&mut buf, &mut depth, &model_quads(&m, &root, false), body, [1.0; 3], &view, origin, scale, false);
    for slot in [5u8, 4, 3, 2] {
        let stack = &equipment[slot as usize];
        let Some(mat) = (!stack.is_empty()).then(|| armor_material(stack.name(), slot)).flatten() else { continue };
        let layer = if slot == 3 { 2 } else { 1 };
        let mut am = armor_model(if slot == 3 { 0.5 } else { 1.0 }, slot);
        animate(&mut am, "zombie", &a);
        let quads = model_quads(&am, &root, false);
        let pick = |suffix: &str| {
            let pack = format!("models/armor/{mat}_layer_{layer}{suffix}");
            if assets.textures.contains_key(&pack) {
                pack
            } else {
                format!("entity/armor/{mat}_layer_{layer}{suffix}")
            }
        };
        let tint = if mat == "leather" { stack.tag.as_ref().and_then(|t| t.color).unwrap_or(0xA06540) } else { 0xFFFFFF };
        let rgb = [(tint >> 16 & 255) as f32 / 255.0, (tint >> 8 & 255) as f32 / 255.0, (tint & 255) as f32 / 255.0];
        raster_quads(&mut buf, &mut depth, &quads, tex_of(&pick("")), rgb, &view, origin, scale, false);
        if mat == "leather" {
            raster_quads(&mut buf, &mut depth, &quads, tex_of(&pick("_overlay")), [1.0; 3], &view, origin, scale, true);
        }
    }
    // Réduction SS x SS (moyenne pondérée par l'alpha).
    let mut out = image::RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (mut acc, mut n) = ([0u32; 3], 0u32);
            for dy in 0..SS {
                for dx in 0..SS {
                    let p = buf.get_pixel(x * SS + dx, y * SS + dy).0;
                    if p[3] > 0 {
                        for j in 0..3 {
                            acc[j] += p[j] as u32;
                        }
                        n += 1;
                    }
                }
            }
            #[allow(clippy::manual_checked_ops)] // moyenne de sur-échantillonnage, n > 0 testé juste avant
            if n > 0 {
                out.put_pixel(x, y, image::Rgba([(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, (255 * n / (SS * SS)) as u8]));
            }
        }
    }
    out
}

// ------------------------------------------------------------------ End : dragon, cristaux, faisceaux

/// `java.util.Random` (rayons de la mort du dragon, graine 432).
struct JRand(i64);

impl JRand {
    fn new(seed: i64) -> Self {
        JRand((seed ^ 0x5DEECE66D) & ((1 << 48) - 1))
    }
    fn next_float(&mut self) -> f32 {
        self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        ((self.0 >> (48 - 24)) as i32) as f32 / (1 << 24) as f32
    }
}

/// `MathHelper.rotWrap` (double -> float, degrés).
fn rot_wrap(a: f64) -> f32 {
    wrap_deg(a as f32)
}

const DEG: f32 = PI / 180.0;

/// Parties du dragon par groupe de rendu.
const DRAGON_HEAD: &[&str] = &["head", "jaw"];
const DRAGON_LIMBS: &[&str] = &[
    "left_wing",
    "left_wing_tip",
    "left_front_leg",
    "left_front_leg_tip",
    "left_front_foot",
    "left_hind_leg",
    "left_hind_leg_tip",
    "left_hind_foot",
    "right_wing",
    "right_wing_tip",
    "right_front_leg",
    "right_front_leg_tip",
    "right_front_foot",
    "right_hind_leg",
    "right_hind_leg_tip",
    "right_hind_foot",
];

fn set_part(m: &mut EntityModel, name: &str, pivot: Option<Vec3>, rot: Vec3) {
    if let Some(p) = m.part_mut(name) {
        if let Some(pv) = pivot {
            p.pivot = pv;
        }
        p.rot = rot;
    }
}

impl EntityRenderer {
    /// Émet les parties `names` (et seulement elles) du modèle, avec la couche de base et les yeux.
    #[allow(clippy::too_many_arguments)]
    fn emit_group(&mut self, m: &mut EntityModel, names: &[&str], root: &Mat4, light: [u8; 2], hurt: bool, fade: f32, eyes: Option<&str>) {
        for p in m.parts.iter_mut() {
            p.visible = names.contains(&p.name);
        }
        if fade < 1.0 {
            self.emit_model_ex(m, root, m.texture, [1.0, 1.0, 1.0, fade], light, hurt, false, true);
            self.emit_model_ex(m, root, "entity/enderdragon/dragon_exploding", [1.0, 1.0, 1.0, 1.0 - fade], [240, 240], false, false, true);
        } else {
            self.emit_model_ex(m, root, m.texture, [1.0; 4], light, hurt, false, false);
        }
        if let Some(t) = eyes {
            self.emit_model_ex(m, root, t, [1.0; 4], [240, 240], false, false, true);
        }
    }

    /// `EnderDragonRenderer.render` + `DragonModel.render` : cou (5 vertèbres) et queue (12) suivant
    /// le tampon de positions, tête et mâchoire, corps incliné, ailes et pattes animées, yeux
    /// émissifs, rayons de la mort, faisceau de soin vers le cristal.
    fn dragon(&mut self, world: &ClientWorld, e: &ClientEntity, eye: DVec3, rel: Vec3, pt: f32, light: [u8; 2]) {
        use voxel_game::end::dragon::{head_part_y_offset, movement_offsets};
        use voxel_game::end::phase::PhaseType;
        let Some(a) = e.dragon.as_deref() else { return };
        if a.ring_index < 0 {
            return;
        }
        let phase = PhaseType::from_id(e.meta.variant as i32).unwrap_or(PhaseType::HoldingPattern);
        let dead = e.meta.health <= 0.0 && e.meta.max_health > 0.0;
        let mo = |o: i32| movement_offsets(&a.ring, a.ring_index, o, pt, dead);
        let pos = e.render_pos(pt);
        // Sommet du portail (colonne 0,0) pour l'inclinaison de la tête à l'atterrissage/décollage.
        let top = (0..256).rev().find(|y| !registry().is_air(world.get(BlockPos::new(0, *y, 0)))).map(|y| y + 1).unwrap_or(0);
        let podium = (DVec3::new(0.5, top as f64 + 0.5, 0.5).distance(pos)) as f32;
        let hy = |i: i32, x: [f64; 2], y: [f64; 2]| head_part_y_offset(phase, podium, i, x, y);
        let f = mo(7)[0] as f32;
        let f1 = (mo(5)[1] - mo(10)[1]) as f32;
        let base = Mat4::from_translation(rel)
            * Mat4::from_rotation_y((-f).to_radians())
            * Mat4::from_rotation_x((f1 * 10.0).to_radians())
            * Mat4::from_translation(Vec3::new(0.0, 0.0, 1.0))
            * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
            * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0));
        let hurt = e.hurt_ticks > 0;
        let death = a.death_ticks as f32;
        let fade = if dead { (1.0 - death / 200.0).clamp(0.0, 1.0) } else { 1.0 };
        let eyes = Some("entity/enderdragon/dragon_eyes");
        let mut m = super::entity_models::dragon_model();
        let anim = a.prev_anim_time + (a.anim_time - a.prev_anim_time) * pt;
        let tau = 2.0 * PI;
        set_part(&mut m, "jaw", None, Vec3::new(((anim * tau).sin() + 1.0) * 0.2, 0.0, 0.0));
        let mut g1 = (anim * tau - 1.0).sin() + 1.0;
        g1 = (g1 * g1 + g1 * 2.0) * 0.05;
        let root = base * Mat4::from_translation(Vec3::new(0.0, g1 - 2.0, -3.0)) * Mat4::from_rotation_x((g1 * 2.0).to_radians());
        let (mut f2, mut f3, mut f4) = (0.0f32, 20.0f32, -12.0f32);
        let a6 = mo(6);
        let f6 = rot_wrap(mo(5)[0] - mo(10)[0]);
        let f7 = rot_wrap(mo(5)[0] + (f6 / 2.0) as f64);
        let f8 = anim * tau;
        for i in 0..5 {
            let a1 = mo(5 - i);
            let f9 = (i as f32 * 0.45 + f8).cos() * 0.15;
            let ry = rot_wrap(a1[0] - a6[0]) * DEG * 1.5;
            let rx = f9 + hy(i, a6, a1) * DEG * 1.5 * 5.0;
            let rz = -rot_wrap(a1[0] - f7 as f64) * DEG * 1.5;
            set_part(&mut m, "spine", Some(Vec3::new(f2, f3, f4)), Vec3::new(rx, ry, rz));
            f3 += rx.sin() * 10.0;
            f4 -= ry.cos() * rx.cos() * 10.0;
            f2 -= ry.sin() * rx.cos() * 10.0;
            self.emit_group(&mut m, &["spine"], &root, light, hurt, fade, eyes);
        }
        let a2 = mo(0);
        let head_rot =
            Vec3::new(wrap_deg(hy(6, a6, a2)) * DEG * 1.5 * 5.0, rot_wrap(a2[0] - a6[0]) * DEG, -rot_wrap(a2[0] - f7 as f64) * DEG);
        set_part(&mut m, "head", Some(Vec3::new(f2, f3, f4)), head_rot);
        self.emit_group(&mut m, DRAGON_HEAD, &root, light, hurt, fade, eyes);
        let body = root
            * Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0))
            * Mat4::from_rotation_z((-f6 * 1.5).to_radians())
            * Mat4::from_translation(Vec3::new(0.0, -1.0, 0.0));
        self.emit_group(&mut m, &["body"], &body, light, hurt, fade, eyes);
        let w = Vec3::new(0.125 - f8.cos() * 0.2, -0.25, -(f8.sin() + 0.125) * 0.8);
        let tip = ((f8 + 2.0).sin() + 0.5) * 0.75;
        set_part(&mut m, "left_wing", None, w);
        set_part(&mut m, "left_wing_tip", None, Vec3::new(0.0, 0.0, tip));
        set_part(&mut m, "right_wing", None, Vec3::new(w.x, -w.y, -w.z));
        set_part(&mut m, "right_wing_tip", None, Vec3::new(0.0, 0.0, -tip));
        for s in ["left", "right"] {
            for (p, x) in [
                ("hind_leg", 1.0 + g1 * 0.1),
                ("hind_leg_tip", 0.5 + g1 * 0.1),
                ("hind_foot", 0.75 + g1 * 0.1),
                ("front_leg", 1.3 + g1 * 0.1),
                ("front_leg_tip", -0.5 - g1 * 0.1),
                ("front_foot", 0.75 + g1 * 0.1),
            ] {
                set_part(&mut m, &format!("{s}_{p}"), None, Vec3::new(x, 0.0, 0.0));
            }
        }
        self.emit_group(&mut m, DRAGON_LIMBS, &body, light, hurt, fade, eyes);
        // Queue : 12 vertèbres retournées de 180°.
        let (mut f2, mut f3, mut f4) = (0.0f32, 10.0f32, 60.0f32);
        let mut f11 = 0.0f32;
        let a11 = mo(11);
        for k in 0..12 {
            let a2 = mo(12 + k);
            f11 += (k as f32 * 0.45 + f8).sin() * 0.05;
            let ry = (rot_wrap(a2[0] - a11[0]) * 1.5 + 180.0) * DEG;
            let rx = f11 + (a2[1] - a11[1]) as f32 * DEG * 1.5 * 5.0;
            let rz = rot_wrap(a2[0] - f7 as f64) * DEG * 1.5;
            set_part(&mut m, "spine", Some(Vec3::new(f2, f3, f4)), Vec3::new(rx, ry, rz));
            f3 += rx.sin() * 10.0;
            f4 -= ry.cos() * rx.cos() * 10.0;
            f2 -= ry.sin() * rx.cos() * 10.0;
            self.emit_group(&mut m, &["spine"], &root, light, hurt, fade, eyes);
        }
        if dead {
            self.death_rays(&base, death + pt);
        }
        // Faisceau de soin (`closestEnderCrystal`, identifiant dans `flags`).
        if e.meta.flags != 0 {
            if let Some(c) = world.entities.get(&e.meta.flags) {
                let cp = c.render_pos(pt) + DVec3::new(0.0, crystal_bob(c, pt) as f64, 0.0);
                let from = pos + DVec3::new(0.0, 2.0, 0.0);
                let to = cp + DVec3::new(0.0, 2.0, 0.0);
                self.crystal_beam((from - eye).as_vec3(), (to - eye).as_vec3(), e.age as f32 + pt, light);
            }
        }
    }

    /// Rayons lumineux de la mort du dragon (`RenderType.getLightning`).
    fn death_rays(&mut self, base: &Mat4, t: f32) {
        let f5 = t / 200.0;
        let f7 = (if f5 > 0.8 { (f5 - 0.8) / 0.2 } else { 0.0 }).min(1.0);
        let mut r = JRand::new(432);
        let mut m = *base * Mat4::from_translation(Vec3::new(0.0, -1.0, -2.0));
        let n = ((f5 + f5 * f5) / 2.0 * 60.0) as i32;
        let alpha = 1.0 - f7;
        for _ in 0..n {
            for (axis, extra) in [(0, 0.0), (1, 0.0), (2, 0.0), (0, 0.0), (1, 0.0), (2, f5 * 90.0)] {
                let a = (r.next_float() * 360.0 + extra).to_radians();
                m *= match axis {
                    0 => Mat4::from_rotation_x(a),
                    1 => Mat4::from_rotation_y(a),
                    _ => Mat4::from_rotation_z(a),
                };
            }
            let f3 = r.next_float() * 20.0 + 5.0 + f7 * 10.0;
            let f4 = r.next_float() * 2.0 + 1.0 + f7 * 2.0;
            let c = m.transform_point3(Vec3::ZERO);
            let pa = m.transform_point3(Vec3::new(-0.866 * f4, f3, -0.5 * f4));
            let pb = m.transform_point3(Vec3::new(0.866 * f4, f3, -0.5 * f4));
            let pc = m.transform_point3(Vec3::new(0.0, f3, f4));
            let white = [1.0, 1.0, 1.0, alpha];
            let pink = [1.0, 0.0, 1.0, 0.0];
            for (p, q) in [(pa, pb), (pb, pc), (pc, pa)] {
                let v = [
                    ev(c, [0.0, 0.0], white, Vec3::ZERO, [240, 240], false),
                    ev(p, [0.0, 0.0], pink, Vec3::ZERO, [240, 240], false),
                    ev(q, [0.0, 0.0], pink, Vec3::ZERO, [240, 240], false),
                    ev(q, [0.0, 0.0], pink, Vec3::ZERO, [240, 240], false),
                ];
                self.batch.quad(true, "misc/white", v);
            }
        }
    }

    /// Rayon de soin (`EnderCrystalRenderer.func_229059_a_`) : 8 facettes, noir côté dragon.
    fn crystal_beam(&mut self, from: Vec3, to: Vec3, t: f32, light: [u8; 2]) {
        let d = to - from;
        let len = d.length();
        if len < 1e-3 {
            return;
        }
        let fwd = d / len;
        let side = if fwd.y.abs() > 0.99 { Vec3::X } else { fwd.cross(Vec3::Y).normalize() };
        let up = side.cross(fwd);
        let v0 = -t * 0.01;
        let v1 = len / 32.0 - t * 0.01;
        let ring = |j: i32, r: f32, base: Vec3| {
            let a = j as f32 * PI * 2.0 / 8.0;
            base + side * (a.sin() * 0.75 * r) + up * (a.cos() * 0.75 * r)
        };
        for j in 1..=8 {
            let (u0, u1) = ((j - 1) as f32 / 8.0, j as f32 / 8.0);
            let n = Vec3::ZERO;
            let q = [
                ev(ring(j - 1, 0.2, from), [u0, v0], [0.0, 0.0, 0.0, 1.0], n, light, false),
                ev(ring(j - 1, 1.0, to), [u0, v1], [1.0; 4], n, light, false),
                ev(ring(j, 1.0, to), [u1, v1], [1.0; 4], n, light, false),
                ev(ring(j, 0.2, from), [u1, v0], [0.0, 0.0, 0.0, 1.0], n, light, false),
            ];
            self.batch.quad(false, "entity/end_crystal/end_crystal_beam", q);
        }
    }

    /// `EnderCrystalRenderer.render` : socle, deux cubes de verre et cœur en rotation.
    fn end_crystal(&mut self, e: &ClientEntity, rel: Vec3, pt: f32, light: [u8; 2]) {
        let mut m = super::entity_models::crystal_model();
        let bob = crystal_bob(e, pt);
        let rot = (crystal_rotation(e) + pt) * 3.0;
        let base = Mat4::from_translation(rel) * Mat4::from_scale(Vec3::splat(2.0)) * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.0));
        let tex = m.texture;
        let only = |m: &mut EntityModel, n: &str| {
            for p in m.parts.iter_mut() {
                p.visible = p.name == n;
            }
        };
        if e.meta.variant & 1 != 0 {
            only(&mut m, "base");
            self.emit_model(&m, &base, tex, [1.0; 3], light, false, false);
        }
        let s45 = std::f32::consts::FRAC_1_SQRT_2;
        let tilt = Mat4::from_axis_angle(Vec3::new(s45, 0.0, s45), 60f32.to_radians());
        let mut mm = base * Mat4::from_rotation_y(rot.to_radians()) * Mat4::from_translation(Vec3::new(0.0, 1.5 + bob / 2.0, 0.0)) * tilt;
        only(&mut m, "glass");
        self.emit_model(&m, &mm, tex, [1.0; 3], light, false, false);
        mm = mm * Mat4::from_scale(Vec3::splat(0.875)) * tilt * Mat4::from_rotation_y(rot.to_radians());
        self.emit_model(&m, &mm, tex, [1.0; 3], light, false, false);
        mm = mm * Mat4::from_scale(Vec3::splat(0.875)) * tilt * Mat4::from_rotation_y(rot.to_radians());
        only(&mut m, "cube");
        self.emit_model(&m, &mm, tex, [1.0; 3], light, false, false);
    }

    /// Billboard d'une texture d'entité face à la caméra (côté `side`).
    fn billboard(&mut self, cam: &Camera, tex: &str, c: Vec3, side: f32, light: [u8; 2]) {
        let c = c + Vec3::new(0.0, side * 0.25, 0.0);
        let at = |x: f32, y: f32| c + cam.right * (x * side) + cam.up * (y * side);
        let w = [1.0; 4];
        let n = -cam.forward;
        self.batch.quad(
            false,
            tex,
            [
                ev(at(-0.5, -0.5), [0.0, 1.0], w, n, light, false),
                ev(at(0.5, -0.5), [1.0, 1.0], w, n, light, false),
                ev(at(0.5, 0.5), [1.0, 0.0], w, n, light, false),
                ev(at(-0.5, 0.5), [0.0, 0.0], w, n, light, false),
            ],
        );
    }

    /// `EndGatewayTileEntityRenderer` : faisceau magenta à l'apparition (200 ticks, jusqu'au ciel),
    /// violet à la recharge (40 ticks, 50 blocs), vers le haut et vers le bas.
    fn gateway_beams(&mut self, world: &ClientWorld, eye: DVec3, pt: f32) {
        let now = world.client_ticks;
        let list: Vec<_> = world.gateway_beams.iter().map(|(p, v)| (*p, *v)).collect();
        for (p, (spawn, cool)) in list {
            let spawning = spawn.filter(|s| now.saturating_sub(*s) < 200);
            let cooling = cool.filter(|c| now.saturating_sub(*c) < 40);
            let (f, d0, col) = if let Some(s) = spawning {
                (((now - s) as f32 + pt) / 200.0, 256.0 - p.y as f32, [0.780, 0.306, 0.741])
            } else if let Some(c) = cooling {
                let left = 40.0 - (now - c) as f32;
                (1.0 - ((left - pt) / 40.0).clamp(0.0, 1.0), 50.0, [0.537, 0.196, 0.722])
            } else {
                continue;
            };
            let f = (f.clamp(0.0, 1.0) * PI).sin();
            let i = (f * d0).floor() as i32;
            if i <= 0 {
                continue;
            }
            let base = (DVec3::new(p.x as f64, p.y as f64, p.z as f64) - eye).as_vec3();
            self.beam_segment(base, pt, f, now, i, col);
            self.beam_segment(base, pt, f, now, -i, col);
        }
    }

    /// `BeaconTileEntityRenderer.renderBeamSegment` (rayon 0.15, halo 0.175).
    fn beam_segment(&mut self, base: Vec3, pt: f32, scale: f32, time: u64, height: i32, col: [f32; 3]) {
        let (r, glow) = (0.15f32, 0.175f32);
        let origin = base + Vec3::new(0.5, 0.0, 0.5);
        let f = (time % 40) as f32 + pt;
        let f1 = if height < 0 { f } else { -f };
        let f2 = (f1 * 0.2 - (f1 * 0.1).floor()).rem_euclid(1.0);
        let f17 = -1.0 + f2;
        let (y0, y1) = (0.0f32, height as f32);
        let rot = Mat4::from_translation(origin) * Mat4::from_rotation_y((f * 2.25 - 45.0).to_radians());
        let inner = [(0.0, r), (r, 0.0), (-r, 0.0), (0.0, -r)];
        let v_top = height as f32 * scale * (0.5 / r) + f17;
        self.beam_part(&rot, [col[0], col[1], col[2], 1.0], y0, y1, inner, v_top, f17, false);
        let outer = [(-glow, -glow), (glow, -glow), (-glow, glow), (glow, glow)];
        let v_top = height as f32 * scale + f17;
        self.beam_part(&Mat4::from_translation(origin), [col[0], col[1], col[2], 0.125], y0, y1, outer, v_top, f17, true);
    }

    /// `renderPart` : 4 faces du prisme (x1,z1)…(x4,z4).
    #[allow(clippy::too_many_arguments)]
    fn beam_part(&mut self, m: &Mat4, c: [f32; 4], y0: f32, y1: f32, p: [(f32, f32); 4], v1: f32, v2: f32, translucent: bool) {
        let [a, b, cc, d] = p;
        for (s, t) in [(a, b), (d, cc), (b, d), (cc, a)] {
            let at = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z));
            let q = [
                ev(at(s.0, y1, s.1), [1.0, v1], c, Vec3::ZERO, [240, 240], false),
                ev(at(s.0, y0, s.1), [1.0, v2], c, Vec3::ZERO, [240, 240], false),
                ev(at(t.0, y0, t.1), [0.0, v2], c, Vec3::ZERO, [240, 240], false),
                ev(at(t.0, y1, t.1), [0.0, v1], c, Vec3::ZERO, [240, 240], false),
            ];
            self.batch.quad(translucent, "entity/beacon_beam", q);
        }
    }
}

/// Rotation interne du cristal (`innerRotation`, aléatoire à la création côté client).
fn crystal_rotation(e: &ClientEntity) -> f32 {
    (e.id.wrapping_mul(2_654_435_761) % 100_000) as f32 + e.age as f32
}

/// Texture du bouclier sans motif (`ModelBakery.LOCATION_SHIELD_NO_PATTERN`).
pub const SHIELD_TEX: &str = "entity/shield_base_nopattern";

/// `ShieldModel` 1.16.5 (texture 64x64) : planche (0,0) -6,-11,-2 12x22x1, poignée (26,0) -1,-3,-1 2x6x6,
/// rendue par `ItemStackTileEntityRenderer` après `scale(1, -1, -1)`.
pub fn shield_quads(m: &Mat4) -> Vec<[CubeVertex; 4]> {
    use super::entity_models::Cube;
    let m = *m * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0));
    let mut q = Vec::new();
    emit_cube(&mut q, &m, &Cube { u: 0.0, v: 0.0, o: [-6.0, -11.0, -2.0], s: [12.0, 22.0, 1.0], grow: 0.0, mirror: false }, 64.0, 64.0);
    emit_cube(&mut q, &m, &Cube { u: 26.0, v: 0.0, o: [-1.0, -3.0, -1.0], s: [2.0, 6.0, 6.0], grow: 0.0, mirror: false }, 64.0, 64.0);
    q
}

/// Transformation d'affichage d'un modèle d'objet (`ItemTransform` : translation en pixels, rotations X, Y, Z
/// en degrés, échelle), suivie du recentrage `translate(-0.5)` d'`ItemRenderer`.
fn item_display(rot: [f32; 3], tr: [f32; 3], sc: f32) -> Mat4 {
    Mat4::from_translation(Vec3::from(tr) / 16.0)
        * Mat4::from_rotation_x(rot[0].to_radians())
        * Mat4::from_rotation_y(rot[1].to_radians())
        * Mat4::from_rotation_z(rot[2].to_radians())
        * Mat4::from_scale(Vec3::splat(sc))
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// Icône d'inventaire du bouclier : `item/shield.json`, affichage « gui » (rotation 15/-25/-5,
/// translation 2/3/0, échelle 0,65).
pub fn render_shield_icon(tex: &image::RgbaImage, size: u32) -> image::RgbaImage {
    const SS: u32 = 4;
    let n = size * SS;
    let mut buf = image::RgbaImage::new(n, n);
    let mut depth = vec![f32::INFINITY; (n * n) as usize];
    let quads = shield_quads(&item_display([15.0, -25.0, -5.0], [2.0, 3.0, 0.0], 0.65));
    let view = Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0));
    let origin = Vec3::new(n as f32 / 2.0, n as f32 / 2.0, 0.0);
    raster_quads(&mut buf, &mut depth, &quads, tex, [1.0; 3], &view, origin, n as f32, false);
    image::imageops::resize(&buf, size, size, image::imageops::FilterType::Triangle)
}

/// `EnderCrystalRenderer.func_229051_a_` : flottement vertical.
fn crystal_bob(e: &ClientEntity, pt: f32) -> f32 {
    let f = crystal_rotation(e) + pt;
    let f1 = (f * 0.2).sin() / 2.0 + 0.5;
    (f1 * f1 + f1) * 0.4 - 1.4
}

/// Icône d'inventaire d'un coffre (`ItemStackTileEntityRenderer` + `ChestTileEntityRenderer` 1.16.5) :
/// cuve (0,19) 14x10x14, couvercle (0,0) 14x5x14 pivot (0,9,1), loquet (0,0) 2x4x1 pivot (0,8,0),
/// texture 64x64, orientation GUI du modèle d'objet (`display.gui` : rotation 30/45, échelle 0,625).
pub fn render_chest_icon(tex: &image::RgbaImage, size: u32) -> image::RgbaImage {
    use super::entity_models::Cube;
    const SS: u32 = 4;
    let n = size * SS;
    let mut buf = image::RgbaImage::new(n, n);
    let mut depth = vec![f32::INFINITY; (n * n) as usize];
    let cube = |u: f32, v: f32, o: [f32; 3], s: [f32; 3]| Cube { u, v, o, s, grow: 0.0, mirror: false };
    let center = Mat4::from_translation(Vec3::splat(-0.5));
    let mut quads = Vec::new();
    emit_cube(&mut quads, &center, &cube(0.0, 19.0, [1.0, 0.0, 1.0], [14.0, 10.0, 14.0]), 64.0, 64.0);
    let lid = center * Mat4::from_translation(Vec3::new(0.0, 9.0 / 16.0, 1.0 / 16.0));
    emit_cube(&mut quads, &lid, &cube(0.0, 0.0, [1.0, 0.0, 0.0], [14.0, 5.0, 14.0]), 64.0, 64.0);
    let latch = center * Mat4::from_translation(Vec3::new(0.0, 8.0 / 16.0, 0.0));
    emit_cube(&mut quads, &latch, &cube(0.0, 0.0, [7.0, -1.0, 15.0], [2.0, 4.0, 1.0]), 64.0, 64.0);
    // Écran : y vers le bas ; vue de 3/4 de dessus avec la face avant (loquet, +Z) vers la gauche.
    let view = Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0))
        * Mat4::from_rotation_x(30f32.to_radians())
        * Mat4::from_rotation_y(225f32.to_radians());
    let origin = Vec3::new(n as f32 / 2.0, n as f32 / 2.0, 0.0);
    raster_quads(&mut buf, &mut depth, &quads, tex, [1.0; 3], &view, origin, n as f32 * 0.625, false);
    image::imageops::resize(&buf, size, size, image::imageops::FilterType::Triangle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheep_wool_colors_follow_dye_table() {
        assert_eq!(sheep_color(0), [0.9019608; 3]);
        let o = sheep_color(1); // orange 0xF9801D x 0.75
        assert!((o[0] - 0xF9 as f32 / 255.0 * 0.75).abs() < 1e-6);
        assert!((o[1] - 0x80 as f32 / 255.0 * 0.75).abs() < 1e-6);
        assert!((o[2] - 0x1D as f32 / 255.0 * 0.75).abs() < 1e-6);
        let b = sheep_color(15); // noir
        assert!(b[0] < 0.12 && b[1] < 0.12);
    }

    #[test]
    fn armor_materials_and_slots() {
        assert_eq!(armor_material("iron_helmet", 5), Some("iron"));
        assert_eq!(armor_material("golden_boots", 2), Some("gold"));
        assert_eq!(armor_material("iron_helmet", 4), None);
        assert_eq!(armor_material("turtle_helmet", 5), None);
        assert_eq!(armor_material("netherite_leggings", 3), Some("netherite"));
    }

    #[test]
    fn xp_orb_icons_and_colors() {
        assert_eq!(xp_orb_icon(1), 0);
        assert_eq!(xp_orb_icon(3), 1);
        assert_eq!(xp_orb_icon(17), 3);
        assert_eq!(xp_orb_icon(5000), 10);
        assert_eq!(xp_orb_color(0.0), [127, 255, (((4.188_790_3f32).sin() + 1.0) * 0.1 * 255.0) as u8]);
    }
}
