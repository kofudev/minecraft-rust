//! Modèles de blocs/items cuits : quads prêts pour le mesher du client.
use crate::atlas::{AtlasSprite, TextureAtlas};
use crate::RawPack;
use std::sync::Arc;
use voxel_core::{registry, Aabb, BlockPos, BlockStateId, Direction, ItemId};

/// Couche de rendu (équivalent RenderType vanilla).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderLayer {
    Solid,
    /// Alpha test avec mipmaps (herbe, feuilles en mode fancy).
    CutoutMipped,
    /// Alpha test sans mipmaps (fleurs, torches, vitres...).
    Cutout,
    /// Mélange alpha, trié (eau, verre teinté, glace, slime).
    Translucent,
}

/// Décalage aléatoire de position (fleurs, herbes, bambou) — OffsetType vanilla.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OffsetType {
    None,
    XZ,
    XYZ,
}

/// Quad d'un modèle de bloc, coordonnées locales au bloc (0..1, peut dépasser).
#[derive(Clone, Debug, PartialEq)]
pub struct BakedQuad {
    /// Sommets dans l'ordre anti-horaire vu de l'extérieur (normale = `face`).
    pub pos: [[f32; 3]; 4],
    /// UV atlas normalisées par sommet.
    pub uv: [[f32; 2]; 4],
    /// Direction de la face (éclairage directionnel, AO).
    pub face: Direction,
    /// Face masquée si le voisin dans cette direction est opaque (cullface vanilla).
    pub cull: Option<Direction>,
    /// -1 : pas de teinte ; 0 : teinte biome/bloc (herbe, feuilles, eau, redstone...).
    pub tint: i8,
    /// Ombrage directionnel vanilla (haut 1.0, bas 0.5, N/S 0.8, E/O 0.6).
    pub shade: bool,
}

#[derive(Clone, Debug)]
pub struct BakedModel {
    pub quads: Vec<BakedQuad>,
    /// Occlusion ambiante (ambientocclusion des modèles vanilla).
    pub ao: bool,
    pub layer: RenderLayer,
    /// Sprite utilisé pour les particules de casse.
    pub particle: AtlasSprite,
    pub offset: OffsetType,
}

impl BakedModel {
    pub fn empty(particle: AtlasSprite) -> Self {
        Self { quads: Vec::new(), ao: true, layer: RenderLayer::Solid, particle, offset: OffsetType::None }
    }
}

/// Modèles par état de bloc (palette globale vanilla).
pub struct BlockModels {
    /// Variantes pondérées par état ; choix par hash de position (comme vanilla).
    pub per_state: Vec<Vec<(u32, Arc<BakedModel>)>>,
    /// Boîtes de sélection/contour locales par état (raycast client, contour noir).
    pub outlines: Vec<Vec<Aabb>>,
    /// L'état est rendu par le moteur de fluides (eau/lave) plutôt que par quads.
    pub fluid: Vec<bool>,
}

impl BlockModels {
    /// Modèle de l'état pour une position (choix de variante déterministe).
    pub fn get(&self, state: BlockStateId, pos: BlockPos) -> &BakedModel {
        let vars = &self.per_state[(state as usize).min(self.per_state.len() - 1)];
        if vars.len() == 1 {
            return &vars[0].1;
        }
        let total: u32 = vars.iter().map(|v| v.0).sum::<u32>().max(1);
        // Vanilla (WeightedBakedModel) : Random(getPositionRandom(pos)),
        // index = Math.abs((int) nextLong()) % totalWeight (négatif → première variante).
        let x = (java_first_long(position_random(pos.x, pos.y, pos.z)) as i32).wrapping_abs();
        if x < 0 {
            return &vars[0].1;
        }
        let mut r = (x as u32) % total;
        for (w, m) in vars {
            if r < *w {
                return m;
            }
            r -= w;
        }
        &vars[0].1
    }
    pub fn outline(&self, state: BlockStateId) -> &[Aabb] {
        self.outlines.get(state as usize).map(|v| v.as_slice()).unwrap_or(&[])
    }
    pub fn is_fluid(&self, state: BlockStateId) -> bool {
        self.fluid.get(state as usize).copied().unwrap_or(false)
    }
}

/// Rendu d'un item en main / en inventaire.
#[derive(Clone, Debug)]
pub enum ItemModel {
    /// Item « généré » : calques de sprites (layer0, layer1...) avec teinte éventuelle.
    Flat { layers: Vec<(AtlasSprite, i8)> },
    /// Rendu 3D du modèle d'un état de bloc (icône isométrique en GUI).
    Block { state: BlockStateId },
    /// Rendu spécial (coffre, bouclier, trident...) : rendu par le client, sprite de secours.
    Special { fallback: AtlasSprite },
}

pub struct ItemModels {
    pub per_item: Vec<ItemModel>,
    /// AJOUT : modèle 3D exact de l'item quand il rend un bloc (ex. `block/oak_fence_inventory`,
    /// `block/stone_button_inventory`) ; None sinon. Le client peut l'utiliser à la place de
    /// `BlockModels::get(state)` pour les icônes d'inventaire.
    pub baked: Vec<Option<Arc<BakedModel>>>,
}

impl ItemModels {
    pub fn get(&self, item: ItemId) -> &ItemModel {
        &self.per_item[(item as usize).min(self.per_item.len() - 1)]
    }
    /// Modèle 3D d'inventaire exact (si l'item rend un bloc).
    pub fn baked(&self, item: ItemId) -> Option<&BakedModel> {
        self.baked.get(item as usize).and_then(|m| m.as_deref())
    }
}

/// Construit l'atlas puis cuit tous les modèles : modèles intégrés (`model_builtin`, équivalents
/// vanilla 1.16.5), écrasés par les JSON du pack importé (`pack.blockstates`/`pack.models`) quand
/// ils existent. Tout échec d'un état du pack retombe sur le modèle intégré (journalisé).
pub fn bake_all(pack: &mut RawPack) -> (TextureAtlas, BlockModels, ItemModels) {
    use crate::model_bake::{bake_model, combos, ModelBank, ResolvedModel};
    use crate::model_def::{parse_blockstate, BlockStateDef, VariantDef};
    use rustc_hash::{FxHashMap, FxHashSet};

    let reg = registry();
    let n = reg.state_count();
    // 1. Blockstates intégrés pour tous les états + modèles d'items intégrés.
    let mut gen = crate::model_builtin::Gen::new();
    let builtin: Vec<Vec<crate::model_def::Part>> = (0..n).map(|s| gen.parts(s as BlockStateId)).collect();
    crate::model_item::register_builtin_items(&mut gen, &|s| builtin.get(s as usize).cloned().unwrap_or_default());
    let bank = ModelBank::new(&gen.models, &pack.models);

    // 2. Blockstates du pack importé.
    let mut pack_bs: FxHashMap<String, BlockStateDef> = FxHashMap::default();
    for (name, json) in &pack.blockstates {
        match parse_blockstate(json) {
            Ok(bs) => {
                pack_bs.insert(crate::model_def::normalize_name(name).trim_start_matches("blockstates/").to_string(), bs);
            }
            Err(e) => log::warn!("blockstate '{name}' du pack ignoré : {e}"),
        }
    }

    // 3. Planification : combinaisons de variantes par état, modèles résolus.
    let mut resolved: FxHashMap<String, Option<Arc<ResolvedModel>>> = FxHashMap::default();
    let mut resolve = |name: &str| -> Option<Arc<ResolvedModel>> {
        if let Some(r) = resolved.get(name) {
            return r.clone();
        }
        let r = match bank.resolve(name) {
            Ok(m) => Some(Arc::new(m)),
            Err(e) => {
                log::warn!("modèle '{name}' : {e}");
                None
            }
        };
        resolved.insert(name.to_string(), r.clone());
        r
    };
    let mut logged: FxHashSet<u16> = FxHashSet::default();
    let mut plan: Vec<Vec<(u32, Vec<VariantDef>)>> = Vec::with_capacity(n);
    for (s, builtin_parts) in builtin.iter().enumerate() {
        let b = reg.block_of(s as BlockStateId);
        let mut chosen = None;
        if let Some(bs) = pack_bs.get(&b.name) {
            let props = reg.props_of(s as BlockStateId);
            match bs.parts_for(&props) {
                Ok(parts) => {
                    let c = combos(&parts);
                    if c.iter().all(|(_, vs)| vs.iter().all(|v| resolve(&v.model).is_some())) {
                        chosen = Some(c);
                    } else if logged.insert(b.id) {
                        log::warn!("bloc '{}' : modèle du pack non résolu, modèle intégré utilisé", b.name);
                    }
                }
                Err(e) => {
                    if logged.insert(b.id) {
                        log::warn!("bloc '{}' : {e} ; modèle intégré utilisé", b.name);
                    }
                }
            }
        }
        let c = chosen.unwrap_or_else(|| {
            let c = combos(builtin_parts);
            if c.iter().all(|(_, vs)| vs.iter().all(|v| resolve(&v.model).is_some())) {
                c
            } else {
                log::error!("modèle intégré invalide pour {}", reg.state_to_string(s as BlockStateId));
                vec![(1, vec![VariantDef::new("block/stone")])]
            }
        });
        plan.push(c);
    }
    // Items.
    let item_plans: Vec<Option<crate::model_item::ItemPlan>> =
        reg.items.iter().map(|i| i.as_ref().map(|d| crate::model_item::plan_item(&bank, &d.name))).collect();

    // 4. Textures nécessaires → atlas.
    let mut names: FxHashSet<String> = FxHashSet::default();
    for c in &plan {
        for (_, vs) in c {
            for v in vs {
                if let Some(m) = resolve(&v.model) {
                    m.used_textures(&mut names);
                }
            }
        }
    }
    for p in item_plans.iter().flatten() {
        match p {
            crate::model_item::ItemPlan::Flat(l) => names.extend(l.iter().map(|(t, _)| t.clone())),
            crate::model_item::ItemPlan::Special(t) => {
                names.insert(t.clone());
            }
            crate::model_item::ItemPlan::Block { model: Some(m), .. } => {
                if let Some(m) = resolve(m) {
                    m.used_textures(&mut names);
                }
            }
            crate::model_item::ItemPlan::Block { .. } => {}
        }
    }
    names.extend(crate::fallback::extra_atlas_textures());
    names.remove("missingno");
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort();
    crate::fallback::ensure_textures(pack, &names);
    let atlas = crate::atlas::build_atlas(pack, &names);

    // 5. Cuisson (caches par variante et par combinaison).
    let sprite = |t: &str| atlas.sprite(t);
    let mut quad_cache: FxHashMap<VariantDef, Arc<Vec<BakedQuad>>> = FxHashMap::default();
    let mut model_cache: FxHashMap<(Vec<VariantDef>, RenderLayer, OffsetType), Arc<BakedModel>> = FxHashMap::default();
    let mut per_state = Vec::with_capacity(n);
    let mut outlines = Vec::with_capacity(n);
    let mut fluid = Vec::with_capacity(n);
    for (s, c) in plan.iter().enumerate() {
        let b = reg.block_of(s as BlockStateId);
        let layer = crate::render_layer::block_layer(&b.name);
        let offset = crate::render_layer::block_offset(&b.name);
        let mut vars = Vec::with_capacity(c.len());
        for (w, vs) in c {
            let key = (vs.clone(), layer, offset);
            let m = match model_cache.get(&key) {
                Some(m) => m.clone(),
                None => {
                    let mut quads = Vec::new();
                    let mut ao = true;
                    let mut particle = None;
                    for (i, v) in vs.iter().enumerate() {
                        let Some(rm) = resolve(&v.model) else { continue };
                        if i == 0 {
                            ao = rm.ao;
                            particle = rm.texture("particle");
                        }
                        let q = quad_cache.entry(v.clone()).or_insert_with(|| Arc::new(bake_model(&rm, v, &sprite)));
                        quads.extend(q.iter().cloned());
                    }
                    let particle = match particle {
                        Some(t) => atlas.sprite(&t).clone(),
                        None => atlas.sprite(empty_particle(&b.name)).clone(),
                    };
                    let m = Arc::new(BakedModel { quads, ao, layer, particle, offset });
                    model_cache.insert(key, m.clone());
                    m
                }
            };
            vars.push((*w, m));
        }
        let outline = crate::model_shape::outline(s as BlockStateId).unwrap_or_else(|| {
            let col = reg.collision_shape(s as BlockStateId);
            if !col.is_empty() {
                col.to_vec()
            } else {
                vars.first().and_then(|(_, m)| quad_bounds(&m.quads)).into_iter().collect()
            }
        });
        per_state.push(vars);
        outlines.push(outline);
        fluid.push(matches!(b.name.as_str(), "water" | "lava" | "bubble_column"));
    }

    // 6. Items.
    let mut item_quads: FxHashMap<String, Arc<BakedModel>> = FxHashMap::default();
    let mut per_item = Vec::with_capacity(item_plans.len());
    let mut baked = Vec::with_capacity(item_plans.len());
    for p in &item_plans {
        let (im, bm) = match p {
            None => (ItemModel::Flat { layers: vec![(atlas.missing.clone(), -1)] }, None),
            Some(crate::model_item::ItemPlan::Flat(l)) => {
                (ItemModel::Flat { layers: l.iter().map(|(t, tint)| (atlas.sprite(t).clone(), *tint)).collect() }, None)
            }
            Some(crate::model_item::ItemPlan::Special(t)) => (ItemModel::Special { fallback: atlas.sprite(t).clone() }, None),
            Some(crate::model_item::ItemPlan::Block { state, model }) => {
                let bm = model.as_ref().and_then(|name| {
                    if let Some(m) = item_quads.get(name) {
                        return Some(m.clone());
                    }
                    let rm = resolve(name)?;
                    let blk = reg.block_of(*state);
                    let quads = bake_model(&rm, &VariantDef::new(name.as_str()), &sprite);
                    let particle = atlas.sprite(&rm.texture("particle").unwrap_or_default()).clone();
                    let m = Arc::new(BakedModel {
                        quads,
                        ao: rm.ao,
                        layer: crate::render_layer::block_layer(&blk.name),
                        particle,
                        offset: OffsetType::None,
                    });
                    item_quads.insert(name.clone(), m.clone());
                    Some(m)
                });
                (ItemModel::Block { state: *state }, bm)
            }
        };
        per_item.push(im);
        baked.push(bm);
    }
    if per_item.is_empty() {
        per_item.push(ItemModel::Flat { layers: vec![(atlas.missing.clone(), -1)] });
        baked.push(None);
    }
    (atlas, BlockModels { per_state, outlines, fluid }, ItemModels { per_item, baked })
}

/// Sprite de particule des états sans quads (fluides, air, barrière...).
fn empty_particle(name: &str) -> &'static str {
    match name {
        "water" | "bubble_column" => "block/water_still",
        "lava" => "block/lava_still",
        "barrier" => "item/barrier",
        "moving_piston" => "block/piston_side",
        _ => "missingno",
    }
}

/// Boîte englobante des quads (bornée au bloc), `None` si aucun quad.
fn quad_bounds(quads: &[BakedQuad]) -> Option<Aabb> {
    let mut mn = [f64::MAX; 3];
    let mut mx = [f64::MIN; 3];
    for q in quads {
        for p in &q.pos {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k] as f64);
                mx[k] = mx[k].max(p[k] as f64);
            }
        }
    }
    if quads.is_empty() {
        return None;
    }
    let c = |v: f64| v.clamp(0.0, 1.0);
    Some(Aabb::from_coords(c(mn[0]), c(mn[1]), c(mn[2]), c(mx[0]), c(mx[1]), c(mx[2])))
}

/// Graine de position vanilla (`MathHelper.getCoordinateRandom`, multiplication `int` de x).
pub fn position_random(x: i32, y: i32, z: i32) -> i64 {
    let mut i = (x.wrapping_mul(3_129_871) as i64) ^ (z as i64).wrapping_mul(116_129_781) ^ (y as i64);
    i = i.wrapping_mul(i).wrapping_mul(42_317_861).wrapping_add(i.wrapping_mul(11));
    i >> 16
}

/// Premier `nextLong()` d'un `java.util.Random` initialisé avec `seed`.
pub fn java_first_long(seed: i64) -> i64 {
    const MUL: i64 = 0x5DEECE66D;
    const MASK: i64 = (1 << 48) - 1;
    let mut s = (seed ^ MUL) & MASK;
    let mut next32 = || {
        s = (s.wrapping_mul(MUL).wrapping_add(0xB)) & MASK;
        (s >> 16) as i32
    };
    let hi = next32() as i64;
    let lo = next32() as i64;
    (hi << 32).wrapping_add(lo)
}

impl OffsetType {
    /// Décalage de rendu/contour vanilla (`AbstractBlockState.getOffset`) en blocs.
    pub fn offset_at(self, pos: BlockPos) -> [f32; 3] {
        if self == OffsetType::None {
            return [0.0; 3];
        }
        let l = position_random(pos.x, 0, pos.z);
        let f = |shift: i64| ((l >> shift) & 15) as f32 / 15.0;
        let y = if self == OffsetType::XYZ { (f(4) - 1.0) * 0.2 } else { 0.0 };
        [(f(0) - 0.5) * 0.5, y, (f(8) - 0.5) * 0.5]
    }
}

/// Rapport de couverture des modèles intégrés : (dédiés, cube_all implicites, génériques, noms génériques).
pub fn builtin_coverage() -> (usize, usize, usize, Vec<String>) {
    use crate::model_builtin::Coverage;
    let reg = registry();
    let mut gen = crate::model_builtin::Gen::new();
    let mut counts = [0usize; 3];
    let mut generic = Vec::new();
    for s in 0..reg.state_count() as BlockStateId {
        gen.parts(s);
        let name = &reg.block_of(s).name;
        let cov = gen.coverage.get(name).copied().unwrap_or(Coverage::Generic);
        counts[cov as usize] += 1;
        if cov == Coverage::Generic && !generic.contains(name) {
            generic.push(name.clone());
        }
    }
    (counts[0], counts[1], counts[2], generic)
}

/// Cube complet utilisant la même texture sur les 6 faces.
pub fn cube_quads(atlas: &TextureAtlas, tex: &str) -> Vec<BakedQuad> {
    let sp = atlas.sprite(tex);
    Direction::ALL
        .iter()
        .map(|&d| {
            let pos = face_vertices(d, [0.0; 3], [1.0; 3]);
            BakedQuad {
                pos,
                uv: [sp.uv(0.0, 0.0), sp.uv(0.0, 16.0), sp.uv(16.0, 16.0), sp.uv(16.0, 0.0)],
                face: d,
                cull: Some(d),
                tint: -1,
                shade: true,
            }
        })
        .collect()
}

/// Sommets d'une face d'une boîte [from, to] (0..1), ordre : haut-gauche, bas-gauche,
/// bas-droite, haut-droite vus de l'extérieur (convention des UV vanilla).
pub fn face_vertices(d: Direction, f: [f32; 3], t: [f32; 3]) -> [[f32; 3]; 4] {
    match d {
        Direction::Down => [[f[0], f[1], t[2]], [f[0], f[1], f[2]], [t[0], f[1], f[2]], [t[0], f[1], t[2]]],
        Direction::Up => [[f[0], t[1], f[2]], [f[0], t[1], t[2]], [t[0], t[1], t[2]], [t[0], t[1], f[2]]],
        Direction::North => [[t[0], t[1], f[2]], [t[0], f[1], f[2]], [f[0], f[1], f[2]], [f[0], t[1], f[2]]],
        Direction::South => [[f[0], t[1], t[2]], [f[0], f[1], t[2]], [t[0], f[1], t[2]], [t[0], t[1], t[2]]],
        Direction::West => [[f[0], t[1], f[2]], [f[0], f[1], f[2]], [f[0], f[1], t[2]], [f[0], t[1], t[2]]],
        Direction::East => [[t[0], t[1], t[2]], [t[0], f[1], t[2]], [t[0], f[1], f[2]], [t[0], t[1], f[2]]],
    }
}
