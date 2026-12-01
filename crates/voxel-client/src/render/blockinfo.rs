//! Tables précalculées par état de bloc pour le maillage (partagées avec les threads de travail).
//!
//! Reprend les prédicats vanilla 1.16.5 utilisés par `BlockModelRenderer`, `Block.shouldSideBeRendered`
//! et `FluidBlockRenderer` : opacité de rendu, occlusion de faces, luminosité AO, teintes `BlockColors`.
use std::sync::Arc;
use voxel_assets::{BakedModel, BlockModels, OffsetType, RenderLayer};
use voxel_core::registry::flags as rflags;
use voxel_core::{registry, BlockPos, BlockStateId, Direction};

pub mod flags {
    /// Cube plein opaque (`isOpaqueCube`) : cache les faces voisines, sert au calcul AO.
    pub const OPAQUE: u16 = 1;
    /// Forme de collision = cube complet (`hasOpaqueCollisionShape`).
    pub const FULL_COLLISION: u16 = 2;
    /// `getAmbientOcclusionLightValue` = 0.2 (sinon 1.0).
    pub const AO_DARK: u16 = 4;
    /// Feuillage (rendu solide en graphismes « Fast »).
    pub const LEAVES: u16 = 8;
    /// Rendu uniquement par le moteur de fluides (eau, lave) : pas de quads de modèle.
    pub const FLUID_ONLY: u16 = 16;
    /// `isEmissiveRendering` (bloc de magma) : lumière maximale.
    pub const EMISSIVE: u16 = 32;
    /// Matériau « solide » (approximé par une collision non vide).
    pub const SOLID_MATERIAL: u16 = 64;
    /// `BreakableBlock` ou feuilles : face d'eau contre ce bloc = texture `water_overlay`.
    pub const WATER_OVERLAY: u16 = 128;
    pub const AIR: u16 = 256;
}

/// Source de couleur de teinte (`BlockColors` vanilla).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    None,
    Grass,
    Foliage,
    Water,
    Constant(u32),
}

/// Fluide contenu dans un état (FluidState vanilla).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FluidInfo {
    /// 0 aucun, 1 eau, 2 lave.
    pub kind: u8,
    /// Niveau 1..8 (8 = source ou chute).
    pub level: u8,
    pub falling: bool,
}

impl FluidInfo {
    /// `FluidState.getHeight()` = niveau / 9.
    #[inline]
    pub fn height(&self) -> f32 {
        if self.kind == 0 {
            0.0
        } else {
            self.level as f32 / 9.0
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StateRender {
    pub flags: u16,
    /// Faces (bit = `Direction::index`) entièrement couvertes et opaques (occultent le voisin).
    pub occludes: u8,
    pub light_opacity: u8,
    pub emission: u8,
    /// Groupe de culling « même bloc » (`isSideInvisible` du verre, de la glace...). 0 = aucun.
    pub cull_group: u16,
    /// Groupe supplémentaire en graphismes Fast (feuilles entre elles).
    pub fast_cull_group: u16,
    pub tint: Tint,
    pub fluid: FluidInfo,
}

impl StateRender {
    #[inline]
    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }
}

/// Modèles cuits par état (copie partagée de `BlockModels::per_state`) + tables de rendu.
pub struct BlockTables {
    pub states: Vec<StateRender>,
    pub models: Vec<Vec<(u32, Arc<BakedModel>)>>,
    pub redstone: [u32; 16],
}

impl BlockTables {
    pub fn new(models: &BlockModels) -> Self {
        let reg = registry();
        let n = reg.state_count();
        let mut states = Vec::with_capacity(n);
        let constant = |name: &str, def: u32| reg.block_by_name(name).and_then(|b| reg.constant_tints.get(&b.id).copied()).unwrap_or(def);
        let birch = constant("birch_leaves", 0x80A755);
        let spruce = constant("spruce_leaves", 0x619961);
        let lily = constant("lily_pad", 0x208030);
        for s in 0..n as BlockStateId {
            let b = reg.block_of(s);
            let name = b.name.as_str();
            let info = reg.state_info(s);
            let mut f = 0u16;
            if reg.is_air(s) {
                f |= flags::AIR;
            }
            if info.flags & rflags::OPAQUE != 0 {
                f |= flags::OPAQUE;
            }
            let glass_like = name == "glass" || name.ends_with("_stained_glass") || name == "barrier";
            if info.flags & rflags::FULL_CUBE != 0 {
                f |= flags::FULL_COLLISION;
                // AbstractGlassBlock / BarrierBlock renvoient 1.0.
                if !glass_like {
                    f |= flags::AO_DARK;
                }
            }
            if name == "soul_sand" {
                f |= flags::AO_DARK; // SoulSandBlock.getAmbientOcclusionLightValue = 0.2
            }
            let leaves = name.ends_with("_leaves");
            if leaves {
                f |= flags::LEAVES | flags::WATER_OVERLAY;
            }
            let breakable = glass_like && name != "barrier" || matches!(name, "ice" | "frosted_ice" | "slime_block" | "honey_block");
            if breakable {
                f |= flags::WATER_OVERLAY;
            }
            if models.is_fluid(s) {
                f |= flags::FLUID_ONLY;
            }
            if name == "magma_block" {
                f |= flags::EMISSIVE;
            }
            let coll = reg.collision_shape(s);
            if !coll.is_empty() && name != "snow" {
                f |= flags::SOLID_MATERIAL;
            }
            // Fluide contenu.
            let mut fluid = FluidInfo::default();
            if info.flags & rflags::LAVA != 0 || info.flags & rflags::WATER != 0 {
                fluid.kind = if info.flags & rflags::LAVA != 0 { 2 } else { 1 };
                fluid.level = 8;
                if name == "water" || name == "lava" {
                    let lvl = reg.prop_int(s, "level").unwrap_or(0);
                    if (1..8).contains(&lvl) {
                        fluid.level = (8 - lvl) as u8;
                    } else if lvl >= 8 {
                        fluid.falling = true;
                    }
                }
            }
            let tint = match name {
                "grass_block" | "grass" | "fern" | "tall_grass" | "large_fern" | "potted_fern" | "sugar_cane" => Tint::Grass,
                "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "vine" => Tint::Foliage,
                "water" | "bubble_column" | "cauldron" => Tint::Water,
                "birch_leaves" => Tint::Constant(birch),
                "spruce_leaves" => Tint::Constant(spruce),
                "lily_pad" => Tint::Constant(lily),
                "attached_melon_stem" | "attached_pumpkin_stem" => Tint::Constant(0xE0C71C),
                "melon_stem" | "pumpkin_stem" => {
                    // BlockColors : j = âge*32, k = 255 - âge*8, l = âge*4.
                    let age = reg.prop_int(s, "age").unwrap_or(0) as u32;
                    Tint::Constant((age * 32) << 16 | (255 - age * 8) << 8 | (age * 4))
                }
                "redstone_wire" => {
                    let p = reg.prop_int(s, "power").unwrap_or(0).clamp(0, 15) as usize;
                    Tint::Constant(reg.redstone_tints[p])
                }
                _ => Tint::None,
            };
            let cull_group = if breakable { b.id + 1 } else { 0 };
            let fast_cull_group = if leaves { u16::MAX } else { 0 };
            states.push(StateRender {
                flags: f,
                occludes: 0,
                light_opacity: info.opacity,
                emission: info.emit_light,
                cull_group,
                fast_cull_group,
                tint,
                fluid,
            });
        }
        let per_state: Vec<Vec<(u32, Arc<BakedModel>)>> = models.per_state.clone();
        // Faces occultantes : cube opaque, ou faces pleines d'un modèle solide (dalles, escaliers...).
        for (s, st) in states.iter_mut().enumerate() {
            if st.has(flags::OPAQUE) {
                st.occludes = 0x3f;
                continue;
            }
            if st.has(flags::LEAVES) || st.has(flags::FLUID_ONLY) || st.has(flags::AIR) {
                continue;
            }
            let Some(m) = per_state.get(s).and_then(|v| v.first()) else { continue };
            if m.1.layer != RenderLayer::Solid {
                continue;
            }
            st.occludes = full_faces(&m.1);
        }
        BlockTables { states, models: per_state, redstone: registry().redstone_tints }
    }

    #[inline]
    pub fn state(&self, s: BlockStateId) -> &StateRender {
        &self.states[(s as usize).min(self.states.len() - 1)]
    }

    /// Variante de modèle pour une position (même règle que `BlockModels::get`).
    #[inline]
    pub fn model(&self, state: BlockStateId, pos: BlockPos) -> &BakedModel {
        let vars = &self.models[(state as usize).min(self.models.len() - 1)];
        if vars.len() == 1 {
            return &vars[0].1;
        }
        let total: u32 = vars.iter().map(|v| v.0).sum::<u32>().max(1);
        let mut r = (pos.hash_seed().unsigned_abs() % total as u64) as u32;
        for (w, m) in vars {
            if r < *w {
                return m;
            }
            r -= w;
        }
        &vars[0].1
    }
}

/// Faces du cube [0,1]³ entièrement couvertes par des quads du modèle (grille 16x16).
fn full_faces(m: &BakedModel) -> u8 {
    let mut mask = 0u8;
    for d in Direction::ALL {
        let axis = axis_of(d);
        let plane = if d.is_positive() { 1.0 } else { 0.0 };
        let mut grid = [0u16; 16];
        for q in m.quads.iter().filter(|q| q.face == d) {
            if q.pos.iter().any(|p| (p[axis] - plane).abs() > 1.0e-4) {
                continue;
            }
            let (ua, va) = tangent_axes(axis);
            let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
            for p in &q.pos {
                u0 = u0.min(p[ua]);
                u1 = u1.max(p[ua]);
                v0 = v0.min(p[va]);
                v1 = v1.max(p[va]);
            }
            for (row, g) in grid.iter_mut().enumerate() {
                let cv = (row as f32 + 0.5) / 16.0;
                if cv < v0 || cv > v1 {
                    continue;
                }
                for col in 0..16 {
                    let cu = (col as f32 + 0.5) / 16.0;
                    if cu >= u0 && cu <= u1 {
                        *g |= 1 << col;
                    }
                }
            }
        }
        if grid.iter().all(|&r| r == 0xffff) {
            mask |= 1 << d.index();
        }
    }
    mask
}

#[inline]
pub fn axis_of(d: Direction) -> usize {
    match d {
        Direction::West | Direction::East => 0,
        Direction::Down | Direction::Up => 1,
        Direction::North | Direction::South => 2,
    }
}

#[inline]
fn tangent_axes(axis: usize) -> (usize, usize) {
    match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

/// `AbstractBlock.getOffset` 1.16.5 : `getCoordinateRandom(x, 0, z)` (multiplication entière 32 bits).
pub fn block_offset(kind: OffsetType, x: i32, z: i32) -> [f32; 3] {
    if kind == OffsetType::None {
        return [0.0; 3];
    }
    let mut l = (x.wrapping_mul(3129871) as i64) ^ (z as i64).wrapping_mul(116129781);
    l = l.wrapping_mul(l).wrapping_mul(42317861).wrapping_add(l.wrapping_mul(11));
    l >>= 16;
    let fx = ((l & 15) as f32 / 15.0 - 0.5) * 0.5;
    let fy = if kind == OffsetType::XYZ { ((l >> 4 & 15) as f32 / 15.0 - 1.0) * 0.2 } else { 0.0 };
    let fz = ((l >> 8 & 15) as f32 / 15.0 - 0.5) * 0.5;
    [fx, fy, fz]
}

/// Ombrage directionnel `ClientWorld.getShade` (Nether : lumière ambiante constante).
#[inline]
pub fn face_shade(d: Direction, shade: bool, nether: bool) -> f32 {
    if !shade {
        return if nether { 0.9 } else { 1.0 };
    }
    match d {
        Direction::Down => {
            if nether {
                0.9
            } else {
                0.5
            }
        }
        Direction::Up => {
            if nether {
                0.9
            } else {
                1.0
            }
        }
        Direction::North | Direction::South => 0.8,
        Direction::West | Direction::East => 0.6,
    }
}
