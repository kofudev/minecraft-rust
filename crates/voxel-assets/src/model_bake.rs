//! Résolution des modèles (parents, `#textures`) et cuisson des faces (équivalent de
//! `BlockModel.bakeModel` + `FaceBakery` vanilla 1.16.5).
//!
//! Écarts documentés :
//! - `uvlock` : UV recalculées par projection monde de la face finale (identique à vanilla pour
//!   les UV « naturelles » — celles déduites de from/to — qui sont la règle dans les modèles
//!   verrouillés : escaliers, murs, clôtures, boutons muraux) ; la rotation UV de face est alors ignorée.
//! - Pas de « shrink » UV (`getUvShrinkRatio`) : l'atlas a du padding (voir atlas.rs).

use crate::atlas::AtlasSprite;
use crate::model::{face_vertices, BakedQuad};
use crate::model_def::{normalize_name, ElemRotation, ElementDef, ModelDef, Part, VariantDef};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use voxel_core::{Axis, Direction};

/// Profondeur maximale de chaîne de parents / de références de textures.
pub const MAX_PARENT_DEPTH: usize = 64;
pub const MAX_TEXTURE_REFS: usize = 32;
/// Nombre maximal de combinaisons de variantes pondérées d'un multipart.
pub const MAX_COMBOS: usize = 64;

/// Racine spéciale d'une chaîne de parents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// Modèle à éléments (ou sans éléments).
    Normal,
    /// `builtin/generated` : item plat à calques.
    Generated,
    /// `builtin/entity` : rendu spécial.
    Entity,
}

/// Modèle résolu (parents fusionnés).
#[derive(Clone, Debug)]
pub struct ResolvedModel {
    pub name: String,
    pub elements: Arc<Vec<ElementDef>>,
    /// Table fusionnée (l'enfant écrase le parent).
    pub textures: FxHashMap<String, String>,
    pub ao: bool,
    pub root: Root,
}

impl ResolvedModel {
    /// Résout une variable de texture (`#side`, `side`) en nom de texture ; None si introuvable
    /// ou chaîne cyclique.
    pub fn texture(&self, var: &str) -> Option<String> {
        let mut cur = var.strip_prefix('#').unwrap_or(var).to_string();
        for _ in 0..MAX_TEXTURE_REFS {
            let v = self.textures.get(&cur)?;
            match v.strip_prefix('#') {
                Some(next) => cur = next.to_string(),
                None => return Some(normalize_name(v)),
            }
        }
        None
    }
    /// Toutes les textures utilisées par les faces + particule.
    pub fn used_textures(&self, out: &mut FxHashSet<String>) {
        for e in self.elements.iter() {
            for (_, f) in &e.faces {
                if let Some(t) = self.texture(&f.texture) {
                    out.insert(t);
                }
            }
        }
        if let Some(t) = self.texture("particle") {
            out.insert(t);
        }
    }
}

/// Banque de modèles non cuits : modèles intégrés, écrasés par ceux du pack importé.
pub struct ModelBank {
    defs: FxHashMap<String, Arc<ModelDef>>,
}

impl ModelBank {
    pub fn new(builtin: &FxHashMap<String, Arc<ModelDef>>, pack: &FxHashMap<String, String>) -> Self {
        let mut defs = builtin.clone();
        let mut errors = 0usize;
        for (name, json) in pack {
            match crate::model_def::parse_model(json) {
                Ok(m) => {
                    defs.insert(normalize_name(name), Arc::new(m));
                }
                Err(e) => {
                    errors += 1;
                    if errors <= 20 {
                        log::warn!("modèle '{name}' du pack ignoré : {e}");
                    }
                }
            }
        }
        if errors > 20 {
            log::warn!("{errors} modèles du pack ignorés au total");
        }
        Self { defs }
    }

    pub fn get(&self, name: &str) -> Option<&Arc<ModelDef>> {
        self.defs.get(name)
    }

    /// Résout la chaîne de parents (détection de cycles et de parents manquants).
    pub fn resolve(&self, name: &str) -> Result<ResolvedModel, String> {
        let name = normalize_name(name);
        let mut chain: Vec<&Arc<ModelDef>> = Vec::new();
        let mut visited: FxHashSet<String> = FxHashSet::default();
        let mut cur = name.clone();
        let mut root = Root::Normal;
        loop {
            match cur.as_str() {
                "builtin/generated" => {
                    root = Root::Generated;
                    break;
                }
                "builtin/entity" => {
                    root = Root::Entity;
                    break;
                }
                _ => {}
            }
            if !visited.insert(cur.clone()) {
                return Err(format!("cycle de parents détecté à '{cur}' (depuis '{name}')"));
            }
            if chain.len() >= MAX_PARENT_DEPTH {
                return Err(format!("chaîne de parents trop longue ('{name}')"));
            }
            let def = self.defs.get(&cur).ok_or_else(|| format!("modèle introuvable '{cur}' (depuis '{name}')"))?;
            chain.push(def);
            match &def.parent {
                Some(p) => cur = normalize_name(p),
                None => break,
            }
        }
        let mut textures = FxHashMap::default();
        for def in chain.iter().rev() {
            for (k, v) in &def.textures {
                textures.insert(k.clone(), v.clone());
            }
        }
        let elements = chain.iter().find_map(|d| d.elements.clone()).unwrap_or_default();
        let ao = chain.iter().all(|d| d.ao.unwrap_or(true));
        Ok(ResolvedModel { name, elements, textures, ao, root })
    }
}

// ---------------------------------------------------------------------------------------------
// Géométrie (FaceBakery)
// ---------------------------------------------------------------------------------------------

/// UV par défaut d'une face depuis from/to (pixels), `BlockPart.getFaceUvs` vanilla.
pub fn default_uv(d: Direction, f: [f32; 3], t: [f32; 3]) -> [f32; 4] {
    match d {
        Direction::Down => [f[0], 16.0 - t[2], t[0], 16.0 - f[2]],
        Direction::Up => [f[0], f[2], t[0], t[2]],
        Direction::North => [16.0 - t[0], 16.0 - t[1], 16.0 - f[0], 16.0 - f[1]],
        Direction::South => [f[0], 16.0 - t[1], t[0], 16.0 - f[1]],
        Direction::West => [f[2], 16.0 - t[1], t[2], 16.0 - f[1]],
        Direction::East => [16.0 - t[2], 16.0 - t[1], 16.0 - f[2], 16.0 - f[1]],
    }
}

/// UV « monde » (pixels) d'un point (0..1) projeté sur une face de direction `d`.
fn world_uv(d: Direction, p: [f32; 3]) -> [f32; 2] {
    let (x, y, z) = (p[0] * 16.0, p[1] * 16.0, p[2] * 16.0);
    match d {
        Direction::Down => [x, 16.0 - z],
        Direction::Up => [x, z],
        Direction::North => [16.0 - x, 16.0 - y],
        Direction::South => [x, 16.0 - y],
        Direction::West => [z, 16.0 - y],
        Direction::East => [16.0 - z, 16.0 - y],
    }
}

fn dir_vec(d: Direction) -> [f32; 3] {
    let (x, y, z) = d.offset();
    [x as f32, y as f32, z as f32]
}

fn dir_from_vec(v: [f32; 3]) -> Direction {
    let mut best = Direction::Up;
    let mut bd = 0.0f32;
    for d in Direction::ALL {
        let dv = dir_vec(d);
        let dot = v[0] * dv[0] + v[1] * dv[1] + v[2] * dv[2];
        if dot >= 0.0 && dot > bd {
            bd = dot;
            best = d;
        }
    }
    best
}

/// Rotation de modèle vanilla (`ModelRotation` : Ry(-y)·Rx(-x)) d'un vecteur centré.
fn rot_vec(v: [f32; 3], x: i32, y: i32) -> [f32; 3] {
    let v = match x.rem_euclid(360) {
        90 => [v[0], v[2], -v[1]],
        180 => [v[0], -v[1], -v[2]],
        270 => [v[0], -v[2], v[1]],
        _ => v,
    };
    match y.rem_euclid(360) {
        90 => [-v[2], v[1], v[0]],
        180 => [-v[0], v[1], -v[2]],
        270 => [v[2], v[1], -v[0]],
        _ => v,
    }
}

/// Direction après rotation de modèle (x puis y, comme vanilla).
pub fn rotate_dir(d: Direction, x: i32, y: i32) -> Direction {
    dir_from_vec(rot_vec(dir_vec(d), x, y))
}

fn rotate_point(p: [f32; 3], x: i32, y: i32) -> [f32; 3] {
    let r = rot_vec([p[0] - 0.5, p[1] - 0.5, p[2] - 0.5], x, y);
    [r[0] + 0.5, r[1] + 0.5, r[2] + 0.5]
}

/// Rotation d'élément (`FaceBakery.rotatePart`), avec mise à l'échelle `rescale`.
fn rotate_part(p: [f32; 3], r: &ElemRotation) -> [f32; 3] {
    let o = [r.origin[0] / 16.0, r.origin[1] / 16.0, r.origin[2] / 16.0];
    let (s, c) = r.angle.to_radians().sin_cos();
    let v = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
    let (mut w, axes) = match r.axis {
        Axis::X => ([v[0], c * v[1] - s * v[2], s * v[1] + c * v[2]], [0.0, 1.0, 1.0]),
        Axis::Y => ([c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]], [1.0, 0.0, 1.0]),
        Axis::Z => ([c * v[0] - s * v[1], s * v[0] + c * v[1], v[2]], [1.0, 1.0, 0.0]),
    };
    if r.rescale {
        // Vanilla : facteur 22.5° si |angle| == 22.5, sinon facteur 45° (même pour 0°).
        let a = if r.angle == 0.0 { 45.0f32 } else { r.angle.abs() };
        let k = 1.0 / a.to_radians().cos().abs().max(1e-3) - 1.0;
        for i in 0..3 {
            w[i] *= 1.0 + axes[i] * k;
        }
    }
    [w[0] + o[0], w[1] + o[1], w[2] + o[2]]
}

/// Direction d'après la normale des sommets (`getFacingFromVertexData`).
fn facing_from_vertices(p: &[[f32; 3]; 4]) -> Direction {
    let a = [p[0][0] - p[1][0], p[0][1] - p[1][1], p[0][2] - p[1][2]];
    let b = [p[2][0] - p[1][0], p[2][1] - p[1][1], p[2][2] - p[1][2]];
    let n = [b[1] * a[2] - b[2] * a[1], b[2] * a[0] - b[0] * a[2], b[0] * a[1] - b[1] * a[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len < 1e-9 {
        return Direction::Up;
    }
    dir_from_vec([n[0] / len, n[1] / len, n[2] / len])
}

fn close3(a: [f32; 3], b: [f32; 3]) -> bool {
    (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4 && (a[2] - b[2]).abs() < 1e-4
}

/// Réordonne les sommets dans l'ordre canonique de la face (`FaceBakery.applyFacing`).
fn apply_facing(pos: &mut [[f32; 3]; 4], uv: &mut [[f32; 2]; 4], d: Direction) {
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    for p in pos.iter() {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    let canon = face_vertices(d, mn, mx);
    let (op, ou) = (*pos, *uv);
    for i in 0..4 {
        pos[i] = canon[i];
        for k in 0..4 {
            if close3(canon[i], op[k]) {
                uv[i] = ou[k];
            }
        }
    }
}

fn snap(v: f32) -> f32 {
    let r = (v * 65536.0).round() / 65536.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

/// Cuisson d'une face d'élément (`FaceBakery.bakeQuad`).
#[allow(clippy::too_many_arguments)]
pub fn bake_face(
    el: &ElementDef,
    d: Direction,
    uv_in: Option<[f32; 4]>,
    uv_rot: u16,
    cull: Option<Direction>,
    tint: i32,
    v: &VariantDef,
    sprite: &AtlasSprite,
) -> BakedQuad {
    let f = [el.from[0] / 16.0, el.from[1] / 16.0, el.from[2] / 16.0];
    let t = [el.to[0] / 16.0, el.to[1] / 16.0, el.to[2] / 16.0];
    let uv = uv_in.unwrap_or_else(|| default_uv(d, el.from, el.to));
    let mut pos = face_vertices(d, f, t);
    let r = (uv_rot / 90) as usize % 4;
    let mut uvs = [[0.0f32; 2]; 4];
    for (i, out) in uvs.iter_mut().enumerate() {
        let j = (i + r) % 4;
        *out = [if j == 0 || j == 1 { uv[0] } else { uv[2] }, if j == 0 || j == 3 { uv[1] } else { uv[3] }];
    }
    if let Some(er) = &el.rotation {
        for p in pos.iter_mut() {
            *p = rotate_part(*p, er);
        }
    }
    for p in pos.iter_mut() {
        *p = rotate_point(*p, v.x, v.y).map(snap);
    }
    let dir = if el.rotation.is_some() { facing_from_vertices(&pos) } else { rotate_dir(d, v.x, v.y) };
    if v.uvlock && (v.x != 0 || v.y != 0) {
        for i in 0..4 {
            uvs[i] = world_uv(dir, pos[i]);
        }
    }
    if el.rotation.is_none() {
        apply_facing(&mut pos, &mut uvs, dir);
    }
    BakedQuad {
        pos,
        uv: uvs.map(|u| sprite.uv(u[0], u[1])),
        face: dir,
        cull: cull.map(|c| rotate_dir(c, v.x, v.y)),
        tint: tint.clamp(-1, 127) as i8,
        shade: el.shade,
    }
}

/// Cuit tous les quads d'un modèle résolu pour une variante.
pub fn bake_model<'a>(m: &ResolvedModel, v: &VariantDef, sprite: &dyn Fn(&str) -> &'a AtlasSprite) -> Vec<BakedQuad> {
    let mut out = Vec::new();
    for e in m.elements.iter() {
        for (d, face) in &e.faces {
            let tex = m.texture(&face.texture).unwrap_or_else(|| "missingno".to_string());
            out.push(bake_face(e, *d, face.uv, face.rotation, face.cullface, face.tintindex, v, sprite(&tex)));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Combinaisons de variantes
// ---------------------------------------------------------------------------------------------

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

fn pick_weighted(part: &Part, mut r: u32) -> &VariantDef {
    for v in part {
        if r < v.weight {
            return v;
        }
        r -= v.weight;
    }
    &part[0]
}

/// Combinaisons (poids, variantes) d'une liste de parties.
/// - une partie : ses variantes pondérées ;
/// - multipart : toutes les parties appliquées ensemble ; si des parties ont plusieurs variantes,
///   vanilla tire chaque partie avec le même `Random(k)` : la partie de poids total T prend
///   l'index pondéré `X % T` ; on énumère donc X sur ppcm(T) combinaisons (bornées).
pub fn combos(parts: &[Part]) -> Vec<(u32, Vec<VariantDef>)> {
    let parts: Vec<&Part> = parts.iter().filter(|p| !p.is_empty()).collect();
    match parts.len() {
        0 => vec![(1, Vec::new())],
        1 => parts[0].iter().map(|v| (v.weight, vec![v.clone()])).collect(),
        _ => {
            if parts.iter().all(|p| p.len() == 1) {
                return vec![(1, parts.iter().map(|p| p[0].clone()).collect())];
            }
            let totals: Vec<usize> = parts.iter().map(|p| p.iter().map(|v| v.weight as usize).sum::<usize>().max(1)).collect();
            let mut l = 1usize;
            for &t in &totals {
                l = l / gcd(l, t) * t;
                if l > MAX_COMBOS {
                    l = *totals.iter().max().unwrap_or(&1);
                    break;
                }
            }
            (0..l)
                .map(|j| (1, parts.iter().zip(&totals).map(|(p, &t)| pick_weighted(p, (j % t) as u32).clone()).collect()))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_def::FaceDef;

    fn sprite() -> AtlasSprite {
        AtlasSprite { x: 0, y: 0, w: 16, h: 16, u0: 0.0, v0: 0.0, u1: 1.0, v1: 1.0, animation: None }
    }

    fn el(from: [f32; 3], to: [f32; 3]) -> ElementDef {
        ElementDef { from, to, rotation: None, shade: true, faces: Vec::new() }
    }

    #[test]
    fn rotation_y90_maps_north_to_east() {
        assert_eq!(rotate_dir(Direction::North, 0, 90), Direction::East);
        assert_eq!(rotate_dir(Direction::East, 0, 90), Direction::South);
        assert_eq!(rotate_dir(Direction::Up, 90, 0), Direction::North);
        assert_eq!(rotate_dir(Direction::Up, 90, 90), Direction::East);
        assert_eq!(rotate_dir(Direction::Up, 180, 0), Direction::Down);
        assert_eq!(rotate_dir(Direction::North, 270, 0), Direction::Up);
    }

    #[test]
    fn face_bakery_rotates_positions_and_cullface() {
        // Moitié haute (marche d'escalier) tournée y=90 : x 8..16 devient z 8..16.
        let e = el([8.0, 8.0, 0.0], [16.0, 16.0, 16.0]);
        let v = VariantDef::new("m").y(90);
        let q = bake_face(&e, Direction::East, None, 0, Some(Direction::East), -1, &v, &sprite());
        assert_eq!(q.face, Direction::South);
        assert_eq!(q.cull, Some(Direction::South));
        for p in q.pos {
            assert!((p[2] - 1.0).abs() < 1e-5);
        }
        // Ordre canonique conservé après rotation.
        assert_eq!(q.pos, face_vertices(Direction::South, [0.0, 0.5, 0.5], [1.0, 1.0, 1.0]));
    }

    #[test]
    fn uv_rotation_and_uvlock() {
        let e = el([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]);
        let v0 = VariantDef::new("m");
        let q = bake_face(&e, Direction::Up, Some([0.0, 0.0, 16.0, 16.0]), 90, None, -1, &v0, &sprite());
        // Rotation 90 : le sommet 0 prend le coin 1 (u0, v1).
        assert_eq!(q.uv[0], [0.0, 1.0]);
        // uvlock sur une demi-dalle tournée : UV = projection monde.
        let half = el([0.0, 0.0, 0.0], [16.0, 8.0, 16.0]);
        let v = VariantDef::new("m").y(90).lock();
        let q = bake_face(&half, Direction::North, None, 0, None, -1, &v, &sprite());
        assert_eq!(q.face, Direction::East);
        for (p, uv) in q.pos.iter().zip(q.uv.iter()) {
            assert!((uv[0] - (1.0 - p[2])).abs() < 1e-5 && (uv[1] - (1.0 - p[1])).abs() < 1e-5);
        }
    }

    #[test]
    fn element_rotation_rescales_cross_planes() {
        let mut e = el([0.8, 0.0, 8.0], [15.2, 16.0, 8.0]);
        e.rotation = Some(ElemRotation { origin: [8.0, 8.0, 8.0], axis: Axis::Y, angle: 45.0, rescale: true });
        e.faces.push((Direction::North, FaceDef { uv: None, texture: "#c".into(), cullface: None, rotation: 0, tintindex: -1 }));
        let q = bake_face(&e, Direction::North, None, 0, None, -1, &VariantDef::new("m"), &sprite());
        let xs: Vec<f32> = q.pos.iter().map(|p| p[0]).collect();
        let mn = xs.iter().cloned().fold(f32::MAX, f32::min);
        let mx = xs.iter().cloned().fold(f32::MIN, f32::max);
        assert!((mn - 0.05).abs() < 1e-3 && (mx - 0.95).abs() < 1e-3, "{mn} {mx}");
    }

    #[test]
    fn combos_follow_shared_random_rule() {
        let a: Part = vec![VariantDef::new("a0"), VariantDef::new("a1")];
        let b: Part = vec![VariantDef::new("b0"), VariantDef::new("b1"), VariantDef::new("b2"), VariantDef::new("b3")];
        let c = combos(&[a, b]);
        assert_eq!(c.len(), 4);
        assert_eq!(c[3].1[0].model, "a1");
        assert_eq!(c[3].1[1].model, "b3");
        let w: Part = vec![VariantDef::new("x").w(3), VariantDef::new("y")];
        assert_eq!(combos(&[w]).iter().map(|c| c.0).collect::<Vec<_>>(), vec![3, 1]);
    }
}
