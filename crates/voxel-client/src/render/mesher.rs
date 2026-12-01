//! Maillage CPU d'une section 16³ (exécuté sur les threads de travail).
//!
//! Fidélité 1.16.5 : `BlockModelRenderer` (renderModelSmooth/Flat, AmbientOcclusionFace),
//! `Block.shouldSideBeRendered`, `FluidBlockRenderer`, `BiomeColors` (mélange 5x5), `getOffset`.
use super::blockinfo::{axis_of, face_shade, flags, BlockTables, FluidInfo, StateRender, Tint};
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use voxel_assets::{AtlasSprite, BakedQuad, RenderLayer};
use voxel_core::{BlockPos, Chunk, Direction, SectionPos};

/// Échelle des positions de sommet (1/1024 de bloc, plage ±32 blocs autour de l'origine de section).
pub const POS_SCALE: f32 = 1024.0;
pub const LAYERS: usize = 4;
pub const SOLID: usize = 0;
pub const CUTOUT_MIPPED: usize = 1;
pub const CUTOUT: usize = 2;
pub const TRANSLUCENT: usize = 3;

/// Sommet de terrain compact (20 octets).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct TerrainVertex {
    /// Position relative à l'origine de la section, en 1/1024 de bloc (w inutilisé).
    pub pos: [i16; 4],
    /// UV atlas normalisées (unorm16).
    pub uv: [u16; 2],
    /// Couleur = teinte × ombrage directionnel × AO.
    pub color: [u8; 4],
    /// Lumière de bloc ×16 (0..240), lumière du ciel ×16, inutilisés.
    pub light: [u8; 4],
}

pub fn layer_index(l: RenderLayer) -> usize {
    match l {
        RenderLayer::Solid => SOLID,
        RenderLayer::CutoutMipped => CUTOUT_MIPPED,
        RenderLayer::Cutout => CUTOUT,
        RenderLayer::Translucent => TRANSLUCENT,
    }
}

/// Sprites utilisés par le rendu des fluides.
#[derive(Clone, Debug)]
pub struct FluidSprites {
    pub water_still: AtlasSprite,
    pub water_flow: AtlasSprite,
    pub lava_still: AtlasSprite,
    pub lava_flow: AtlasSprite,
    pub water_overlay: AtlasSprite,
}

/// Données immuables partagées par tous les travaux de maillage.
pub struct MeshContext {
    pub tables: Arc<BlockTables>,
    pub fluids: FluidSprites,
    /// Couleurs (herbe, feuillage, eau) par id de biome.
    pub biome_colors: Vec<[u32; 3]>,
}

impl MeshContext {
    pub fn new(tables: Arc<BlockTables>, fluids: FluidSprites) -> Self {
        let reg = voxel_core::registry();
        let biome_colors = (0..256usize)
            .map(|i| match reg.biomes.get(i).and_then(|b| b.as_ref()) {
                Some(b) => [b.grass_color, b.foliage_color, b.water_color],
                None => [0x91BD59, 0x77AB2F, 0x3F76E4],
            })
            .collect();
        Self { tables, fluids, biome_colors }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshOptions {
    pub smooth: bool,
    pub fancy: bool,
    /// Lumière ambiante constante (Nether) : ombrage directionnel différent.
    pub nether: bool,
}

/// Entrée d'un travail : la section et les 3x3 colonnes autour (index (dz+1)*3 + dx+1).
#[derive(Clone)]
pub struct MeshInput {
    pub section: SectionPos,
    pub chunks: [Option<Arc<Chunk>>; 9],
}

/// Résultat : sommets par couche (quads de 4 sommets) et centres des quads translucides.
#[derive(Default, Clone)]
pub struct SectionMesh {
    pub layers: [Vec<TerrainVertex>; LAYERS],
    /// Centre (local à la section) de chaque quad translucide, dans l'ordre de `layers[TRANSLUCENT]`.
    pub centers: Vec<[f32; 3]>,
}

impl SectionMesh {
    pub fn quad_count(&self, layer: usize) -> usize {
        self.layers[layer].len() / 4
    }
    pub fn is_empty(&self) -> bool {
        self.layers.iter().all(|l| l.is_empty())
    }
}

const PAD: i32 = 2;
const W: i32 = 20;
const VOL: usize = (W * W * W) as usize;

#[inline]
fn ridx(x: i32, y: i32, z: i32) -> usize {
    (((y + PAD) * W + (z + PAD)) * W + (x + PAD)) as usize
}

/// Copie locale (−2..18 sur chaque axe) des états, de la lumière et des biomes.
struct Region {
    states: Vec<u16>,
    /// ciel << 4 | bloc.
    light: Vec<u8>,
    /// Biome par colonne (20x20) et par cellule verticale de 4 blocs (4 dans la section).
    biomes: Vec<u8>,
}

impl Region {
    fn build(input: &MeshInput) -> Region {
        let mut states = vec![0u16; VOL];
        let mut light = vec![0xF0u8; VOL];
        let mut biomes = vec![1u8; 4 * (W * W) as usize];
        let sy = input.section.y * 16;
        for z in -PAD..W - PAD {
            for x in -PAD..W - PAD {
                let cx = x.div_euclid(16);
                let cz = z.div_euclid(16);
                let Some(c) = input.chunks[((cz + 1) * 3 + cx + 1) as usize].as_deref() else { continue };
                let (lx, lz) = (x.rem_euclid(16) as usize, z.rem_euclid(16) as usize);
                for y in -PAD..W - PAD {
                    let wy = sy + y;
                    let i = ridx(x, y, z);
                    states[i] = c.get(lx, wy, lz);
                    light[i] = c.sky_light(lx, wy, lz) << 4 | c.block_light(lx, wy, lz);
                }
                for cell in 0..4 {
                    biomes[cell * (W * W) as usize + ((z + PAD) * W + x + PAD) as usize] = c.biome(lx, sy + cell as i32 * 4, lz);
                }
            }
        }
        Region { states, light, biomes }
    }
}

/// Lumière « packée » vanilla : (ciel×16) << 16 | (bloc×16).
#[inline]
fn pack(sky16: u32, block16: u32) -> u32 {
    sky16 << 16 | block16
}

struct Mesher<'a> {
    ctx: &'a MeshContext,
    opts: MeshOptions,
    r: Region,
    origin: BlockPos,
    out: SectionMesh,
    tint_cache: Vec<u32>,
}

/// Maille une section. `None` dans `input.chunks[4]` (colonne absente) donne un maillage vide.
pub fn mesh_section(ctx: &MeshContext, input: &MeshInput, opts: MeshOptions) -> SectionMesh {
    let Some(center) = input.chunks[4].as_deref() else { return SectionMesh::default() };
    if !(0..16).contains(&input.section.y) || center.sections[input.section.y as usize].as_ref().map(|s| s.is_empty()).unwrap_or(true) {
        return SectionMesh::default();
    }
    let mut m = Mesher {
        ctx,
        opts,
        r: Region::build(input),
        origin: input.section.min_block(),
        out: SectionMesh::default(),
        tint_cache: vec![u32::MAX; 3 * 4 * 256],
    };
    m.run();
    m.out
}

impl Mesher<'_> {
    #[inline]
    fn state_at(&self, x: i32, y: i32, z: i32) -> u16 {
        self.r.states[ridx(x, y, z)]
    }
    #[inline]
    fn info(&self, x: i32, y: i32, z: i32) -> &StateRender {
        self.ctx.tables.state(self.state_at(x, y, z))
    }
    #[inline]
    fn fluid_at(&self, x: i32, y: i32, z: i32) -> FluidInfo {
        self.info(x, y, z).fluid
    }

    /// `WorldRenderer.getCombinedLight(world, state, pos)` avec l'état `st` (émission, émissif).
    #[inline]
    fn light_with(&self, st: &StateRender, x: i32, y: i32, z: i32) -> u32 {
        if st.has(flags::EMISSIVE) {
            return pack(240, 240);
        }
        let l = self.r.light[ridx(x, y, z)];
        let sky = (l >> 4) as u32;
        let block = ((l & 15) as u32).max(st.emission as u32);
        pack(sky * 16, block * 16)
    }
    #[inline]
    fn light_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.light_with(self.info(x, y, z), x, y, z)
    }

    fn run(&mut self) {
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let s = self.state_at(x, y, z);
                    let st = *self.ctx.tables.state(s);
                    if st.has(flags::AIR) {
                        continue;
                    }
                    if st.fluid.kind != 0 {
                        self.mesh_fluid(x, y, z, st.fluid);
                    }
                    if st.has(flags::FLUID_ONLY) {
                        continue;
                    }
                    self.mesh_block(x, y, z, s, &st);
                }
            }
        }
    }

    /// `Block.shouldSideBeRendered` : voisin occultant ou culling « même bloc ».
    fn should_render_side(&self, st: &StateRender, x: i32, y: i32, z: i32, d: Direction) -> bool {
        let (dx, dy, dz) = d.offset();
        let n = self.info(x + dx, y + dy, z + dz);
        if st.cull_group != 0 && st.cull_group == n.cull_group {
            return false;
        }
        if !self.opts.fancy && st.fast_cull_group != 0 && st.fast_cull_group == n.fast_cull_group {
            return false;
        }
        n.occludes & (1 << d.opposite().index()) == 0
    }

    /// Couleur de teinte mélangée sur 5x5 colonnes (biome blend vanilla par défaut, rayon 2).
    fn biome_tint(&mut self, kind: usize, x: i32, y: i32, z: i32) -> u32 {
        let cell = (y.clamp(0, 15) >> 2) as usize;
        let key = (kind * 4 + cell) * 256 + (z * 16 + x) as usize;
        if self.tint_cache[key] != u32::MAX {
            return self.tint_cache[key];
        }
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for dz in -2..=2 {
            for dx in -2..=2 {
                let bi = self.r.biomes[cell * (W * W) as usize + ((z + dz + PAD) * W + x + dx + PAD) as usize];
                let c = self.ctx.biome_colors[bi as usize][kind];
                r += c >> 16 & 255;
                g += c >> 8 & 255;
                b += c & 255;
            }
        }
        let c = ((r / 25) << 16) | ((g / 25) << 8) | (b / 25);
        self.tint_cache[key] = c;
        c
    }

    fn tint_color(&mut self, tint: Tint, x: i32, y: i32, z: i32) -> u32 {
        match tint {
            Tint::None => 0xFFFFFF,
            Tint::Constant(c) => c,
            Tint::Grass => self.biome_tint(0, x, y, z),
            Tint::Foliage => self.biome_tint(1, x, y, z),
            Tint::Water => self.biome_tint(2, x, y, z),
        }
    }

    fn mesh_block(&mut self, x: i32, y: i32, z: i32, s: u16, st: &StateRender) {
        let wpos = self.origin.offset(x, y, z);
        let tables = self.ctx.tables.clone();
        let model = tables.model(s, wpos);
        if model.quads.is_empty() {
            return;
        }
        let mut layer = layer_index(model.layer);
        if st.has(flags::LEAVES) && !self.opts.fancy {
            layer = SOLID;
        }
        let off = model.offset.offset_at(wpos);
        // Vanilla : AO seulement si le bloc n'émet pas de lumière.
        let smooth = self.opts.smooth && model.ao && voxel_core::registry().light_emission(s) == 0;
        let mut tint_rgb: Option<u32> = None;
        for q in &model.quads {
            if let Some(c) = q.cull {
                if !self.should_render_side(st, x, y, z, c) {
                    continue;
                }
            }
            let (mul, lights) = if smooth { self.ao_quad(x, y, z, st, q) } else { self.flat_quad(x, y, z, st, q) };
            let tint = if q.tint >= 0 { *tint_rgb.get_or_insert_with(|| self.tint_color(st.tint, x, y, z)) } else { 0xFFFFFF };
            let tr = (tint >> 16 & 255) as f32 / 255.0;
            let tg = (tint >> 8 & 255) as f32 / 255.0;
            let tb = (tint & 255) as f32 / 255.0;
            let base = [x as f32 + off[0], y as f32 + off[1], z as f32 + off[2]];
            let mut quad = [TerrainVertex::default(); 4];
            for i in 0..4 {
                let p = [base[0] + q.pos[i][0], base[1] + q.pos[i][1], base[2] + q.pos[i][2]];
                let m = mul[i];
                quad[i] = vertex(p, q.uv[i], [tr * m, tg * m, tb * m], lights[i]);
            }
            self.push_quad(layer, quad);
        }
    }

    fn push_quad(&mut self, layer: usize, quad: [TerrainVertex; 4]) {
        if layer == TRANSLUCENT {
            let mut c = [0.0f32; 3];
            for v in &quad {
                for (k, ck) in c.iter_mut().enumerate() {
                    *ck += v.pos[k] as f32 / POS_SCALE * 0.25;
                }
            }
            self.out.centers.push(c);
        }
        self.out.layers[layer].extend_from_slice(&quad);
    }

    /// Bornes du quad et drapeau « affleurant » (bit 0 de `fillQuadBounds`).
    fn flush_flag(st: &StateRender, q: &BakedQuad) -> ([f32; 3], [f32; 3], bool) {
        let mut mn = [32.0f32; 3];
        let mut mx = [-32.0f32; 3];
        for p in &q.pos {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        let a = axis_of(q.face);
        let full = st.has(flags::FULL_COLLISION);
        let coplanar = mn[a] == mx[a];
        let at_edge = if q.face.is_positive() { mx[a] > 0.9999 } else { mn[a] < 1.0e-4 };
        (mn, mx, coplanar && (at_edge || full))
    }

    /// Éclairage plat (`renderModelFlat`).
    fn flat_quad(&self, x: i32, y: i32, z: i32, st: &StateRender, q: &BakedQuad) -> ([f32; 4], [[u8; 2]; 4]) {
        let d = match q.cull {
            Some(c) => Some(c),
            None => {
                let (_, _, flush) = Self::flush_flag(st, q);
                flush.then_some(q.face)
            }
        };
        let (dx, dy, dz) = d.map(|d| d.offset()).unwrap_or((0, 0, 0));
        let l = self.light_with(st, x + dx, y + dy, z + dz);
        let shade = face_shade(q.face, q.shade, self.opts.nether);
        let lb = [(l & 0xFF) as u8, (l >> 16 & 0xFF) as u8];
        ([shade; 4], [lb; 4])
    }

    #[inline]
    fn ao_bright(st: &StateRender) -> f32 {
        if st.has(flags::AO_DARK) {
            0.2
        } else {
            1.0
        }
    }

    /// Lumière lisse + AO (`BlockModelRenderer.AmbientOcclusionFace.renderBlockModel`), pondérée
    /// bilinéairement par la position de chaque sommet (identique à vanilla aux coins des faces).
    fn ao_quad(&self, x: i32, y: i32, z: i32, st: &StateRender, q: &BakedQuad) -> ([f32; 4], [[u8; 2]; 4]) {
        let d = q.face;
        let (_, _, flush) = Self::flush_flag(st, q);
        let (ddx, ddy, ddz) = d.offset();
        let (bx, by, bz) = if flush { (x + ddx, y + ddy, z + ddz) } else { (x, y, z) };
        let corners = neighbor_corners(d);
        let mut cb = [0.0f32; 4];
        let mut cl = [0u32; 4];
        let mut transparent = [false; 4];
        for i in 0..4 {
            let (cx, cy, cz) = corners[i].offset();
            let (px, py, pz) = (bx + cx, by + cy, bz + cz);
            let cs = self.info(px, py, pz);
            cb[i] = Self::ao_bright(cs);
            cl[i] = self.light_with(cs, px, py, pz);
            transparent[i] = self.info(px + ddx, py + ddy, pz + ddz).light_opacity == 0;
        }
        let diag = |a: usize, b: usize| -> (f32, u32) {
            if !transparent[b] && !transparent[a] {
                (cb[a], cl[a])
            } else {
                let (ax, ay, az) = corners[a].offset();
                let (bx2, by2, bz2) = corners[b].offset();
                let (px, py, pz) = (bx + ax + bx2, by + ay + by2, bz + az + bz2);
                let s = self.info(px, py, pz);
                (Self::ao_bright(s), self.light_with(s, px, py, pz))
            }
        };
        let (f4, i1) = diag(0, 2);
        let (f5, j1) = diag(0, 3);
        let (f6, k1) = diag(1, 2);
        let (f7, l1) = diag(1, 3);
        let mut i3 = self.light_with(st, x, y, z);
        let front = self.info(x + ddx, y + ddy, z + ddz);
        if flush || !front.has(flags::OPAQUE) {
            i3 = self.light_with(front, x + ddx, y + ddy, z + ddz);
        }
        let f8 = Self::ao_bright(self.info(bx, by, bz));
        let (f, f1, f2, f3) = (cb[0], cb[1], cb[2], cb[3]);
        let (i, j, k, l) = (cl[0], cl[1], cl[2], cl[3]);
        // Valeurs aux 4 coins (a ∈ {0,1}) × (b ∈ {2,3}).
        let a03 = (f3 + f + f5 + f8) * 0.25;
        let a02 = (f2 + f + f4 + f8) * 0.25;
        let a12 = (f2 + f1 + f6 + f8) * 0.25;
        let a13 = (f3 + f1 + f7 + f8) * 0.25;
        let b03 = ao_brightness(l, i, j1, i3);
        let b02 = ao_brightness(k, i, i1, i3);
        let b12 = ao_brightness(k, j, k1, i3);
        let b13 = ao_brightness(l, j, l1, i3);
        let shade = face_shade(d, q.shade, self.opts.nether);
        let ax0 = axis_of(corners[0]);
        let ax2 = axis_of(corners[2]);
        let mut mul = [0.0f32; 4];
        let mut lights = [[0u8; 2]; 4];
        for vi in 0..4 {
            let p = q.pos[vi];
            let t0 = p[ax0].clamp(0.0, 1.0);
            let w0 = if corners[0].is_positive() { t0 } else { 1.0 - t0 };
            let t2 = p[ax2].clamp(0.0, 1.0);
            let w2 = if corners[2].is_positive() { t2 } else { 1.0 - t2 };
            let (w1, w3) = (1.0 - w0, 1.0 - w2);
            let (wa, wb, wc, wd) = (w0 * w3, w0 * w2, w1 * w2, w1 * w3);
            mul[vi] = (a03 * wa + a02 * wb + a12 * wc + a13 * wd) * shade;
            let comp = |sh: u32| -> u8 {
                let v = (b03 >> sh & 255) as f32 * wa
                    + (b02 >> sh & 255) as f32 * wb
                    + (b12 >> sh & 255) as f32 * wc
                    + (b13 >> sh & 255) as f32 * wd;
                (v + 1.0e-3) as u32 as u8
            };
            lights[vi] = [comp(0), comp(16)];
        }
        (mul, lights)
    }

    // ---------------------------------------------------------------- fluides

    /// `FluidState.getActualHeight` : 1 si le même fluide est au-dessus, sinon niveau / 9.
    fn actual_height(&self, x: i32, y: i32, z: i32, f: FluidInfo) -> f32 {
        if self.fluid_at(x, y + 1, z).kind == f.kind {
            1.0
        } else {
            f.height()
        }
    }

    /// `FluidBlockRenderer.getFluidHeight` (coin nord-ouest de la colonne (x, z)).
    fn corner_height(&self, x: i32, y: i32, z: i32, kind: u8) -> f32 {
        let mut n = 0.0f32;
        let mut sum = 0.0f32;
        for j in 0..4 {
            let (px, pz) = (x - (j & 1), z - (j >> 1 & 1));
            if self.fluid_at(px, y + 1, pz).kind == kind {
                return 1.0;
            }
            let fs = self.fluid_at(px, y, pz);
            if fs.kind == kind {
                let h = self.actual_height(px, y, pz, fs);
                if h >= 0.8 {
                    sum += h * 10.0;
                    n += 10.0;
                } else {
                    sum += h;
                    n += 1.0;
                }
            } else if !self.info(px, y, pz).has(flags::SOLID_MATERIAL) {
                n += 1.0;
            }
        }
        if n > 0.0 {
            sum / n
        } else {
            0.0
        }
    }

    /// Le voisin dans `d` occulte la face du fluide (forme de rendu pleine du côté opposé).
    fn fluid_face_occluded(&self, x: i32, y: i32, z: i32, d: Direction) -> bool {
        let (dx, dy, dz) = d.offset();
        self.info(x + dx, y + dy, z + dz).occludes & (1 << d.opposite().index()) != 0
    }

    /// `FlowingFluid.getFlow` (composantes horizontales seulement).
    fn flow(&self, x: i32, y: i32, z: i32, f: FluidInfo) -> (f32, f32) {
        let own = f.height();
        let (mut fx, mut fz) = (0.0f32, 0.0f32);
        for d in [Direction::North, Direction::South, Direction::West, Direction::East] {
            let (dx, _, dz) = d.offset();
            let (nx, nz) = (x + dx, z + dz);
            let fs = self.fluid_at(nx, y, nz);
            if fs.kind != 0 && fs.kind != f.kind {
                continue;
            }
            let h = fs.height();
            let mut diff = 0.0;
            if h == 0.0 {
                if !self.info(nx, y, nz).has(flags::SOLID_MATERIAL) {
                    let below = self.fluid_at(nx, y - 1, nz);
                    if below.kind == 0 || below.kind == f.kind {
                        let h2 = below.height();
                        if h2 > 0.0 {
                            diff = own - (h2 - 0.8888889);
                        }
                    }
                }
            } else if h > 0.0 {
                diff = own - h;
            }
            fx += dx as f32 * diff;
            fz += dz as f32 * diff;
        }
        (fx, fz)
    }

    /// `getCombinedAverageLight` : maximum par composante entre la position et celle du dessus.
    fn fluid_light(&self, x: i32, y: i32, z: i32) -> [u8; 2] {
        let a = self.light_at(x, y, z);
        let b = self.light_at(x, y + 1, z);
        [((a & 255).max(b & 255)) as u8, ((a >> 16 & 255).max(b >> 16 & 255)) as u8]
    }

    /// `FluidState.shouldRenderSides(world, pos.up())`.
    fn render_sides_above(&self, x: i32, y: i32, z: i32, kind: u8) -> bool {
        for dz in -1..=1 {
            for dx in -1..=1 {
                let s = self.info(x + dx, y + 1, z + dz);
                if s.fluid.kind != kind && !s.has(flags::OPAQUE) {
                    return true;
                }
            }
        }
        false
    }

    fn mesh_fluid(&mut self, x: i32, y: i32, z: i32, f: FluidInfo) {
        let lava = f.kind == 2;
        let own = *self.info(x, y, z);
        let same = |m: &Self, d: Direction| {
            let (dx, dy, dz) = d.offset();
            m.fluid_at(x + dx, y + dy, z + dz).kind == f.kind
        };
        // func_239283_a_ : la face n'est pas couverte par le bloc lui-même et le voisin n'est pas le même fluide.
        let should = |m: &Self, d: Direction| own.occludes & (1 << d.index()) == 0 && !same(m, d);
        let up = !same(self, Direction::Up);
        let down = should(self, Direction::Down) && !self.fluid_face_occluded(x, y, z, Direction::Down);
        let sides = [Direction::North, Direction::South, Direction::West, Direction::East].map(|d| should(self, d));
        if !up && !down && !sides.iter().any(|&s| s) {
            return;
        }
        let (still, flowing) = if lava {
            (&self.ctx.fluids.lava_still, &self.ctx.fluids.lava_flow)
        } else {
            (&self.ctx.fluids.water_still, &self.ctx.fluids.water_flow)
        };
        let (still, flowing, overlay) = (still.clone(), flowing.clone(), self.ctx.fluids.water_overlay.clone());
        let color = if lava { 0xFFFFFF } else { self.tint_color(Tint::Water, x, y, z) };
        let rgb = [(color >> 16 & 255) as f32 / 255.0, (color >> 8 & 255) as f32 / 255.0, (color & 255) as f32 / 255.0];
        let nether = self.opts.nether;
        let s_down = face_shade(Direction::Down, true, nether);
        let s_up = face_shade(Direction::Up, true, nether);
        let s_ns = face_shade(Direction::North, true, nether);
        let s_we = face_shade(Direction::West, true, nether);
        let mut h00 = self.corner_height(x, y, z, f.kind);
        let mut h01 = self.corner_height(x, y, z + 1, f.kind);
        let mut h11 = self.corner_height(x + 1, y, z + 1, f.kind);
        let mut h10 = self.corner_height(x + 1, y, z, f.kind);
        let layer = if lava { SOLID } else { TRANSLUCENT };
        let (fx, fy, fz) = (x as f32, y as f32, z as f32);
        let f12 = if down { 0.001 } else { 0.0 };
        if up && !self.fluid_face_occluded(x, y, z, Direction::Up) {
            h00 -= 0.001;
            h01 -= 0.001;
            h11 -= 0.001;
            h10 -= 0.001;
            let (vx, vz) = self.flow(x, y, z, f);
            let mut uv: [[f32; 2]; 4];
            let sprite = if vx == 0.0 && vz == 0.0 {
                uv = [still.uv(0.0, 0.0), still.uv(0.0, 16.0), still.uv(16.0, 16.0), still.uv(16.0, 0.0)];
                &still
            } else {
                let a = vz.atan2(vx) - std::f32::consts::FRAC_PI_2;
                let (s, c) = (a.sin() * 0.25, a.cos() * 0.25);
                let p = |k: f32| 8.0 + k * 16.0;
                uv = [
                    flowing.uv(p(-c - s), p(-c + s)),
                    flowing.uv(p(-c + s), p(c + s)),
                    flowing.uv(p(c + s), p(c - s)),
                    flowing.uv(p(c - s), p(-c - s)),
                ];
                &flowing
            };
            // Léger resserrement des UV vers le centre (4 / taille de l'atlas), comme vanilla.
            let atlas_w = if sprite.u1 > sprite.u0 { sprite.w as f32 / (sprite.u1 - sprite.u0) } else { 16.0 };
            let atlas_h = if sprite.v1 > sprite.v0 { sprite.h as f32 / (sprite.v1 - sprite.v0) } else { 16.0 };
            let k = 4.0 / atlas_w.max(atlas_h);
            let cu = uv.iter().map(|u| u[0]).sum::<f32>() / 4.0;
            let cv = uv.iter().map(|u| u[1]).sum::<f32>() / 4.0;
            for u in uv.iter_mut() {
                u[0] += (cu - u[0]) * k;
                u[1] += (cv - u[1]) * k;
            }
            let light = self.fluid_light(x, y, z);
            let col = [rgb[0] * s_up, rgb[1] * s_up, rgb[2] * s_up];
            let p = [[fx, fy + h00, fz], [fx, fy + h01, fz + 1.0], [fx + 1.0, fy + h11, fz + 1.0], [fx + 1.0, fy + h10, fz]];
            let q = [0, 1, 2, 3].map(|i| vertex(p[i], uv[i], col, light));
            self.push_quad(layer, q);
            if self.render_sides_above(x, y, z, f.kind) {
                self.push_quad(layer, [q[0], q[3], q[2], q[1]]);
            }
        }
        if down {
            let light = self.fluid_light(x, y - 1, z);
            let col = [rgb[0] * s_down, rgb[1] * s_down, rgb[2] * s_down];
            let (u0, u1, v0, v1) = (still.u0, still.u1, still.v0, still.v1);
            let y0 = fy + f12;
            let q = [
                vertex([fx, y0, fz + 1.0], [u0, v1], col, light),
                vertex([fx, y0, fz], [u0, v0], col, light),
                vertex([fx + 1.0, y0, fz], [u1, v0], col, light),
                vertex([fx + 1.0, y0, fz + 1.0], [u1, v1], col, light),
            ];
            self.push_quad(layer, q);
        }
        for (l1, &render) in sides.iter().enumerate() {
            if !render {
                continue;
            }
            let e = 0.001f32;
            let (ha, hb, xa, za, xb, zb, dir) = match l1 {
                0 => (h00, h10, fx, fz + e, fx + 1.0, fz + e, Direction::North),
                1 => (h11, h01, fx + 1.0, fz + 1.0 - e, fx, fz + 1.0 - e, Direction::South),
                2 => (h01, h00, fx + e, fz + 1.0, fx + e, fz, Direction::West),
                _ => (h10, h11, fx + 1.0 - e, fz, fx + 1.0 - e, fz + 1.0, Direction::East),
            };
            if self.fluid_face_occluded(x, y, z, dir) {
                continue;
            }
            let (dx, _, dz) = dir.offset();
            let mut sprite = &flowing;
            let mut is_overlay = false;
            if !lava && self.info(x + dx, y, z + dz).has(flags::WATER_OVERLAY) {
                sprite = &overlay;
                is_overlay = true;
            }
            let u0 = sprite.uv(0.0, 0.0)[0];
            let u1 = sprite.uv(8.0, 0.0)[0];
            let va = sprite.uv(0.0, (1.0 - ha) * 16.0 * 0.5)[1];
            let vb = sprite.uv(0.0, (1.0 - hb) * 16.0 * 0.5)[1];
            let vm = sprite.uv(0.0, 8.0)[1];
            let light = self.fluid_light(x + dx, y, z + dz);
            let sh = s_up * if l1 < 2 { s_ns } else { s_we };
            let col = [rgb[0] * sh, rgb[1] * sh, rgb[2] * sh];
            let q = [
                vertex([xa, fy + ha, za], [u0, va], col, light),
                vertex([xb, fy + hb, zb], [u1, vb], col, light),
                vertex([xb, fy + f12, zb], [u1, vm], col, light),
                vertex([xa, fy + f12, za], [u0, vm], col, light),
            ];
            self.push_quad(layer, q);
            if !is_overlay {
                self.push_quad(layer, [q[3], q[2], q[1], q[0]]);
            }
        }
    }
}

/// `getAoBrightness` : moyenne des 4 lumières packées, les zéros remplacés par la lumière centrale.
#[inline]
fn ao_brightness(mut a: u32, mut b: u32, mut c: u32, d: u32) -> u32 {
    if a == 0 {
        a = d;
    }
    if b == 0 {
        b = d;
    }
    if c == 0 {
        c = d;
    }
    (a + b + c + d) >> 2 & 0xFF00FF
}

/// `BlockModelRenderer.NeighborInfo.corners`.
fn neighbor_corners(d: Direction) -> [Direction; 4] {
    use Direction::*;
    match d {
        Down => [West, East, North, South],
        Up => [East, West, North, South],
        North => [Up, Down, East, West],
        South => [West, East, Down, Up],
        West => [Up, Down, North, South],
        East => [Down, Up, North, South],
    }
}

#[inline]
fn vertex(p: [f32; 3], uv: [f32; 2], rgb: [f32; 3], light: [u8; 2]) -> TerrainVertex {
    let q = |v: f32| (v * POS_SCALE).round().clamp(-32768.0, 32767.0) as i16;
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    TerrainVertex {
        pos: [q(p[0]), q(p[1]), q(p[2]), 0],
        uv: [(uv[0].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16, (uv[1].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16],
        color: [c(rgb[0]), c(rgb[1]), c(rgb[2]), 255],
        light: [light[0], light[1], 0, 0],
    }
}

/// Trie les quads translucides de l'arrière vers l'avant pour une caméra `cam` (locale à la section),
/// comme `BufferBuilder.sortVertexData` (distance au carré au centre du quad, décroissante).
pub fn sort_translucent(verts: &[TerrainVertex], centers: &[[f32; 3]], cam: [f32; 3]) -> Vec<TerrainVertex> {
    let n = centers.len().min(verts.len() / 4);
    let mut order: Vec<(f32, u32)> = (0..n)
        .map(|i| {
            let c = centers[i];
            let d = (c[0] - cam[0]).powi(2) + (c[1] - cam[1]).powi(2) + (c[2] - cam[2]).powi(2);
            (d, i as u32)
        })
        .collect();
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let mut out = Vec::with_capacity(n * 4);
    for (_, i) in order {
        let i = i as usize * 4;
        out.extend_from_slice(&verts[i..i + 4]);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use voxel_assets::{BakedModel, BlockModels, OffsetType, RawPack};
    use voxel_core::{registry, ChunkPos};

    /// Modèles de test : un cube (texture manquante) par état non-air ; verre en Cutout ; eau/lave fluides.
    pub fn test_context_models() -> BlockModels {
        let reg = registry();
        let atlas = voxel_assets::fallback::build_atlas_minimal(&RawPack::default());
        let mut per_state = Vec::new();
        let mut fluid = Vec::new();
        for s in 0..reg.state_count() as u16 {
            let name = reg.block_of(s).name.clone();
            let is_fluid = name == "water" || name == "lava";
            let quads = if reg.is_air(s) || is_fluid { Vec::new() } else { voxel_assets::model::cube_quads(&atlas, "x") };
            let layer = if name == "glass" { RenderLayer::Cutout } else { RenderLayer::Solid };
            per_state.push(vec![(
                1,
                Arc::new(BakedModel { quads, ao: true, layer, particle: atlas.missing.clone(), offset: OffsetType::None }),
            )]);
            fluid.push(is_fluid);
        }
        BlockModels { per_state, outlines: Vec::new(), fluid }
    }

    pub fn test_context() -> MeshContext {
        let models = test_context_models();
        let sp = voxel_assets::fallback::build_atlas_minimal(&RawPack::default()).missing;
        let fluids = FluidSprites {
            water_still: sp.clone(),
            water_flow: sp.clone(),
            lava_still: sp.clone(),
            lava_flow: sp.clone(),
            water_overlay: sp,
        };
        MeshContext::new(Arc::new(BlockTables::new(&models)), fluids)
    }

    fn ctx() -> &'static MeshContext {
        static CTX: std::sync::OnceLock<MeshContext> = std::sync::OnceLock::new();
        CTX.get_or_init(test_context)
    }

    struct World(rustc_hash::FxHashMap<ChunkPos, Chunk>);
    impl World {
        fn new() -> Self {
            World(Default::default())
        }
        fn set(&mut self, p: BlockPos, name: &str) {
            let s = registry().default_state(name);
            self.0.entry(p.chunk()).or_insert_with(|| Chunk::new(p.chunk())).set_at(p, s);
        }
        fn mesh(&self, p: BlockPos, smooth: bool) -> SectionMesh {
            let sec = p.section();
            let chunks = std::array::from_fn(|i| {
                let (dx, dz) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
                let cp = ChunkPos::new(sec.x + dx, sec.z + dz);
                Some(Arc::new(self.0.get(&cp).cloned().unwrap_or_else(|| Chunk::new(cp))))
            });
            mesh_section(ctx(), &MeshInput { section: sec, chunks }, MeshOptions { smooth, fancy: true, nether: false })
        }
    }

    #[test]
    fn isolated_cube_has_six_faces() {
        let mut w = World::new();
        w.set(BlockPos::new(5, 70, 5), "stone");
        let m = w.mesh(BlockPos::new(5, 70, 5), true);
        assert_eq!(m.quad_count(SOLID), 6);
        assert_eq!(m.layers.iter().map(|l| l.len()).sum::<usize>(), 24);
    }

    #[test]
    fn two_adjacent_cubes_have_ten_faces() {
        let mut w = World::new();
        w.set(BlockPos::new(5, 70, 5), "stone");
        w.set(BlockPos::new(6, 70, 5), "dirt");
        assert_eq!(w.mesh(BlockPos::new(5, 70, 5), true).quad_count(SOLID), 10);
    }

    #[test]
    fn faces_against_glass_are_kept_and_glass_glass_culled() {
        let mut w = World::new();
        w.set(BlockPos::new(5, 70, 5), "stone");
        w.set(BlockPos::new(6, 70, 5), "glass");
        let m = w.mesh(BlockPos::new(5, 70, 5), true);
        assert_eq!(m.quad_count(SOLID), 6, "la pierre garde sa face contre le verre");
        assert_eq!(m.quad_count(CUTOUT), 5, "le verre cache sa face contre la pierre opaque");
        w.set(BlockPos::new(7, 70, 5), "glass");
        let m = w.mesh(BlockPos::new(5, 70, 5), true);
        assert_eq!(m.quad_count(CUTOUT), 4 + 5, "faces verre/verre supprimées (isSideInvisible)");
    }

    #[test]
    fn ambient_occlusion_darkens_corner_next_to_wall() {
        let mut w = World::new();
        for x in -1..=1 {
            for z in -1..=1 {
                w.set(BlockPos::new(8 + x, 64, 8 + z), "stone");
            }
        }
        w.set(BlockPos::new(9, 65, 8), "stone");
        let m = w.mesh(BlockPos::new(8, 64, 8), true);
        // Face du haut du bloc (8,64,8) : sommets à y = 65 et x ∈ {8, 9}, z ∈ {8, 9} (local).
        let top: Vec<&TerrainVertex> = m.layers[SOLID]
            .chunks(4)
            .filter(|q| {
                q.iter().all(|v| v.pos[1] == 1024 && (8 * 1024..=9 * 1024).contains(&v.pos[0]) && (8 * 1024..=9 * 1024).contains(&v.pos[2]))
            })
            .flatten()
            .collect();
        assert_eq!(top.len(), 4);
        for v in top {
            // Coin contre le mur (x = 9) : (1 + 0.2 + 1 + 1) / 4 = 0.8 ; ailleurs 1.0.
            let expect = if v.pos[0] == 9 * 1024 { 204 } else { 255 };
            assert_eq!(v.color[0], expect, "sommet {:?}", v.pos);
        }
        // Sans lumière lisse : aucune occlusion.
        let flat = w.mesh(BlockPos::new(8, 64, 8), false);
        assert!(flat.layers[SOLID].chunks(4).filter(|q| q.iter().all(|v| v.pos[1] == 1024)).flatten().all(|v| v.color[0] == 255));
    }

    #[test]
    fn negative_chunk_boundary_culls_shared_face() {
        let mut w = World::new();
        w.set(BlockPos::new(-1, 64, -1), "stone");
        w.set(BlockPos::new(0, 64, -1), "stone");
        let m = w.mesh(BlockPos::new(-1, 64, -1), true);
        assert_eq!(m.quad_count(SOLID), 5, "face est cachée par le bloc du chunk voisin (0,-1)");
        // Positions locales : bloc en x = 15 de la section (-1, 4, -1).
        assert!(m.layers[SOLID].iter().all(|v| v.pos[0] >= 15 * 1024 && v.pos[0] <= 16 * 1024));
        let m2 = w.mesh(BlockPos::new(0, 64, -1), true);
        assert_eq!(m2.quad_count(SOLID), 5);
    }

    #[test]
    fn water_between_two_blocks() {
        let mut w = World::new();
        let p = BlockPos::new(4, 64, 4);
        w.set(p, "water");
        w.set(p.west(), "stone");
        w.set(p.east(), "stone");
        w.set(p.down(), "stone");
        let m = w.mesh(p, true);
        // Dessus (+ face arrière) + nord et sud (avec faces arrière) ; ouest/est/bas occultés.
        assert_eq!(m.quad_count(TRANSLUCENT), 6);
        assert_eq!(m.centers.len(), 6);
        let top_y: Vec<i16> = m.layers[TRANSLUCENT][..4].iter().map(|v| v.pos[1]).collect();
        assert!(top_y.iter().all(|&y| y > 0 && y < 1024), "surface sous le haut du bloc : {top_y:?}");
        // La pierre garde ses faces contre l'eau (non opaque) ; le bloc du dessous est dans la section 3.
        assert_eq!(m.quad_count(SOLID), 12);
        let sorted = sort_translucent(&m.layers[TRANSLUCENT], &m.centers, [4.5, 20.0, 4.5]);
        assert_eq!(sorted.len(), m.layers[TRANSLUCENT].len());
    }

    #[test]
    fn offset_matches_vanilla_range() {
        for x in -20..20 {
            let o = OffsetType::XZ.offset_at(BlockPos::new(x, 64, x * 7 - 3));
            assert!(o[0].abs() <= 0.25 && o[2].abs() <= 0.25 && o[1] == 0.0);
            let o = OffsetType::XYZ.offset_at(BlockPos::new(x, 64, 5));
            assert!(o[1] <= 0.0 && o[1] >= -0.2);
        }
    }
}
