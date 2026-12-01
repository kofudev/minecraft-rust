//! Modèles non cuits : représentation mémoire équivalente aux JSON `models/*.json` et
//! `blockstates/*.json` vanilla 1.16.5. Partagée par le chargeur JSON (pack importé) et par
//! les modèles intégrés (`model_builtin`), puis cuite par `model_bake`.
//!
//! Le parseur suit les règles de `BlockModel.Deserializer`, `BlockPart.Deserializer`,
//! `BlockPartFace.Deserializer`, `Variant.Deserializer` et `Multipart`/`Selector` de 1.16.5
//! (bornes de `from`/`to`, angles de rotation autorisés, rotations UV multiples de 90...).
//! Toute donnée invalide produit une erreur (jamais de panique).

use serde_json::{Map, Value};
use std::sync::Arc;
use voxel_core::{Axis, Direction};

/// Bornes de sécurité (packs non fiables).
pub const MAX_ELEMENTS: usize = 4096;
pub const MAX_VARIANTS: usize = 4096;
pub const MAX_COND_DEPTH: usize = 16;

/// Face d'un élément (`BlockPartFace`).
#[derive(Clone, Debug, PartialEq)]
pub struct FaceDef {
    /// UV en pixels 0..16 (u0, v0, u1, v1) ; None = calculées depuis from/to (`BlockPart.getFaceUvs`).
    pub uv: Option<[f32; 4]>,
    /// Référence de texture (« #side » ou « side ») résolue dans la table `textures` du modèle.
    pub texture: String,
    pub cullface: Option<Direction>,
    /// Rotation des UV : 0, 90, 180 ou 270.
    pub rotation: u16,
    /// -1 = pas de teinte.
    pub tintindex: i32,
}

/// Rotation d'élément (`BlockPartRotation`).
#[derive(Clone, Debug, PartialEq)]
pub struct ElemRotation {
    /// Origine en pixels (0..16).
    pub origin: [f32; 3],
    pub axis: Axis,
    /// Degrés (vanilla : 0, ±22.5, ±45 ; les modèles intégrés peuvent utiliser d'autres angles).
    pub angle: f32,
    pub rescale: bool,
}

/// Élément cuboïde (`BlockPart`).
#[derive(Clone, Debug, PartialEq)]
pub struct ElementDef {
    /// Coins en pixels (0..16, vanilla autorise -16..32).
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rotation: Option<ElemRotation>,
    pub shade: bool,
    pub faces: Vec<(Direction, FaceDef)>,
}

/// Modèle (`BlockModel`) avant résolution des parents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelDef {
    pub parent: Option<String>,
    /// `ambientocclusion` explicite (None = hérité / vrai par défaut).
    pub ao: Option<bool>,
    /// Table `textures` : variable -> valeur (« #autre » ou chemin de texture).
    pub textures: Vec<(String, String)>,
    /// None = hérité du parent.
    pub elements: Option<Arc<Vec<ElementDef>>>,
}

/// Variante de blockstate (`Variant`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VariantDef {
    pub model: String,
    pub x: i32,
    pub y: i32,
    pub uvlock: bool,
    pub weight: u32,
}

impl VariantDef {
    pub fn new(model: impl Into<String>) -> Self {
        Self { model: model.into(), x: 0, y: 0, uvlock: false, weight: 1 }
    }
    pub fn x(mut self, x: i32) -> Self {
        self.x = x.rem_euclid(360);
        self
    }
    pub fn y(mut self, y: i32) -> Self {
        self.y = y.rem_euclid(360);
        self
    }
    pub fn lock(mut self) -> Self {
        self.uvlock = true;
        self
    }
    pub fn lock_if(mut self, b: bool) -> Self {
        self.uvlock = b;
        self
    }
    pub fn w(mut self, w: u32) -> Self {
        self.weight = w.max(1);
        self
    }
}

/// Liste pondérée de variantes (une entrée `variants` ou un `apply` de multipart).
pub type Part = Vec<VariantDef>;

/// Condition `when` d'un multipart.
#[derive(Clone, Debug, PartialEq)]
pub enum Cond {
    Any(Vec<Cond>),
    All(Vec<Cond>),
    /// `prop: "a|b"` ou `prop: "!a|b"`.
    Prop {
        name: String,
        values: Vec<String>,
        negate: bool,
    },
}

impl Cond {
    pub fn eval(&self, props: &[(&str, &str)]) -> bool {
        match self {
            Cond::Any(v) => v.iter().any(|c| c.eval(props)),
            Cond::All(v) => v.iter().all(|c| c.eval(props)),
            Cond::Prop { name, values, negate } => match props.iter().find(|(k, _)| k == name) {
                Some((_, val)) => values.iter().any(|x| x == val) != *negate,
                None => false,
            },
        }
    }
}

/// Définition d'un blockstate.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockStateDef {
    /// (clé `prop=val,...` décomposée, variantes). Clé vide = tous les états.
    Variants(Vec<(Vec<(String, String)>, Part)>),
    Multipart(Vec<(Option<Cond>, Part)>),
}

impl BlockStateDef {
    /// Parties actives pour un état (liste de propriétés `nom=valeur`).
    /// Variants : la dernière clé correspondante l'emporte (comme `ModelBakery`).
    pub fn parts_for(&self, props: &[(&str, &str)]) -> Result<Vec<Part>, String> {
        match self {
            BlockStateDef::Variants(list) => {
                let mut found: Option<&Part> = None;
                for (key, part) in list {
                    let ok = key.iter().all(|(k, v)| props.iter().any(|(pk, pv)| pk == k && pv == v));
                    if ok {
                        found = Some(part);
                    }
                }
                found.map(|p| vec![p.clone()]).ok_or_else(|| "aucune variante ne correspond à l'état".to_string())
            }
            BlockStateDef::Multipart(list) => {
                Ok(list.iter().filter(|(c, _)| c.as_ref().is_none_or(|c| c.eval(props))).map(|(_, p)| p.clone()).collect())
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Parseur JSON
// ---------------------------------------------------------------------------------------------

fn f32_of(v: &Value) -> Option<f32> {
    v.as_f64().map(|x| x as f32).filter(|x| x.is_finite())
}

fn vec3(v: Option<&Value>, what: &str) -> Result<[f32; 3], String> {
    let a = v.and_then(|x| x.as_array()).ok_or_else(|| format!("'{what}' manquant"))?;
    if a.len() != 3 {
        return Err(format!("'{what}' doit avoir 3 composantes"));
    }
    let mut out = [0.0; 3];
    for (i, c) in a.iter().enumerate() {
        out[i] = f32_of(c).ok_or_else(|| format!("'{what}' non numérique"))?;
    }
    Ok(out)
}

fn str_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Retire le namespace `minecraft:` (les autres namespaces sont conservés).
pub fn normalize_name(s: &str) -> String {
    s.strip_prefix("minecraft:").unwrap_or(s).to_string()
}

fn parse_face(d: Direction, o: &Map<String, Value>) -> Result<FaceDef, String> {
    let uv = match o.get("uv") {
        None => None,
        Some(Value::Array(a)) if a.len() == 4 => {
            let mut u = [0.0; 4];
            for (i, c) in a.iter().enumerate() {
                u[i] = f32_of(c).ok_or("uv non numérique")?;
            }
            Some(u)
        }
        Some(_) => return Err(format!("uv invalide (face {})", d.name())),
    };
    let texture = o.get("texture").and_then(|t| t.as_str()).ok_or("face sans texture")?.to_string();
    let cullface = o.get("cullface").and_then(|c| c.as_str()).and_then(Direction::from_name);
    let rotation = match o.get("rotation") {
        None => 0,
        Some(r) => {
            let r = r.as_i64().ok_or("rotation de face non entière")?;
            if !(0..=270).contains(&r) || r % 90 != 0 {
                return Err(format!("rotation de face invalide {r}"));
            }
            r as u16
        }
    };
    let tintindex = o.get("tintindex").and_then(|t| t.as_i64()).unwrap_or(-1).clamp(-1, 1 << 20) as i32;
    Ok(FaceDef { uv, texture, cullface, rotation, tintindex })
}

fn parse_element(v: &Value) -> Result<ElementDef, String> {
    let o = v.as_object().ok_or("élément non objet")?;
    let from = vec3(o.get("from"), "from")?;
    let to = vec3(o.get("to"), "to")?;
    for c in from.iter().chain(to.iter()) {
        if !(-16.0..=32.0).contains(c) {
            return Err("'from'/'to' hors des bornes autorisées (-16..32)".into());
        }
    }
    let rotation = match o.get("rotation") {
        None | Some(Value::Null) => None,
        Some(r) => {
            let ro = r.as_object().ok_or("rotation d'élément invalide")?;
            let origin = vec3(ro.get("origin"), "origin")?;
            let axis = ro.get("axis").and_then(|a| a.as_str()).and_then(Axis::from_name).ok_or("axe de rotation invalide")?;
            let angle = ro.get("angle").and_then(f32_of).ok_or("angle manquant")?;
            if angle != 0.0 && angle.abs() != 22.5 && angle.abs() != 45.0 {
                return Err(format!("angle {angle} invalide (0, ±22.5, ±45)"));
            }
            let rescale = ro.get("rescale").and_then(|b| b.as_bool()).unwrap_or(false);
            Some(ElemRotation { origin, axis, angle, rescale })
        }
    };
    let shade = o.get("shade").and_then(|b| b.as_bool()).unwrap_or(true);
    let mut faces = Vec::new();
    if let Some(fo) = o.get("faces").and_then(|f| f.as_object()) {
        for (k, fv) in fo {
            let Some(d) = Direction::from_name(k) else { continue };
            let fobj = fv.as_object().ok_or("face non objet")?;
            if faces.iter().any(|(x, _)| *x == d) {
                continue;
            }
            faces.push((d, parse_face(d, fobj)?));
        }
    }
    if faces.is_empty() {
        return Err("élément sans face".into());
    }
    faces.sort_by_key(|(d, _)| *d);
    Ok(ElementDef { from, to, rotation, shade, faces })
}

/// Parse un JSON de modèle (`models/<nom>.json`).
pub fn parse_model(json: &str) -> Result<ModelDef, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("JSON invalide : {e}"))?;
    let o = v.as_object().ok_or("modèle non objet")?;
    let parent = o.get("parent").and_then(|p| p.as_str()).map(normalize_name);
    let ao = o.get("ambientocclusion").and_then(|b| b.as_bool());
    let mut textures = Vec::new();
    if let Some(t) = o.get("textures").and_then(|t| t.as_object()) {
        for (k, val) in t {
            if let Some(s) = val.as_str() {
                textures.push((k.clone(), s.to_string()));
            }
        }
    }
    let elements = match o.get("elements") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => {
            if a.len() > MAX_ELEMENTS {
                return Err("trop d'éléments".into());
            }
            Some(Arc::new(a.iter().map(parse_element).collect::<Result<Vec<_>, _>>()?))
        }
        Some(_) => return Err("'elements' non tableau".into()),
    };
    Ok(ModelDef { parent, ao, textures, elements })
}

fn parse_variant(v: &Value) -> Result<VariantDef, String> {
    let o = v.as_object().ok_or("variante non objet")?;
    let model = o.get("model").and_then(|m| m.as_str()).ok_or("variante sans modèle")?;
    let x = o.get("x").and_then(|x| x.as_i64()).unwrap_or(0);
    let y = o.get("y").and_then(|y| y.as_i64()).unwrap_or(0);
    for r in [x, y] {
        if !(0..=270).contains(&r) || r % 90 != 0 {
            return Err(format!("rotation de variante invalide x={x} y={y}"));
        }
    }
    let uvlock = o.get("uvlock").and_then(|b| b.as_bool()).unwrap_or(false);
    let weight = o.get("weight").and_then(|w| w.as_i64()).unwrap_or(1);
    if weight < 1 {
        return Err(format!("poids invalide {weight}"));
    }
    Ok(VariantDef { model: normalize_name(model), x: x as i32, y: y as i32, uvlock, weight: weight.min(1 << 20) as u32 })
}

fn parse_part(v: &Value) -> Result<Part, String> {
    let part: Part = match v {
        Value::Array(a) => {
            if a.len() > MAX_VARIANTS {
                return Err("trop de variantes".into());
            }
            a.iter().map(parse_variant).collect::<Result<_, _>>()?
        }
        _ => vec![parse_variant(v)?],
    };
    if part.is_empty() {
        return Err("liste de variantes vide".into());
    }
    Ok(part)
}

fn parse_cond(v: &Value, depth: usize) -> Result<Cond, String> {
    if depth > MAX_COND_DEPTH {
        return Err("condition trop imbriquée".into());
    }
    let o = v.as_object().ok_or("condition non objet")?;
    for (key, ctor) in [("OR", Cond::Any as fn(Vec<Cond>) -> Cond), ("AND", Cond::All as fn(Vec<Cond>) -> Cond)] {
        if let Some(list) = o.get(key) {
            if o.len() != 1 {
                return Err(format!("'{key}' doit être la seule clé"));
            }
            let a = list.as_array().ok_or("liste de conditions attendue")?;
            return Ok(ctor(a.iter().map(|c| parse_cond(c, depth + 1)).collect::<Result<_, _>>()?));
        }
    }
    let mut all = Vec::new();
    for (k, val) in o {
        let s = str_of(val).ok_or("valeur de condition invalide")?;
        let (negate, body) = match s.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, s.as_str()),
        };
        let values: Vec<String> = body.split('|').map(|x| x.to_string()).collect();
        if values.iter().any(|x| x.is_empty()) {
            return Err(format!("valeur vide pour '{k}'"));
        }
        all.push(Cond::Prop { name: k.clone(), values, negate });
    }
    Ok(if all.len() == 1 { all.pop().unwrap_or(Cond::All(Vec::new())) } else { Cond::All(all) })
}

/// Clé `facing=east,half=bottom` -> liste (prop, valeur).
pub fn parse_variant_key(key: &str) -> Result<Vec<(String, String)>, String> {
    let key = key.trim();
    if key.is_empty() || key == "normal" {
        return Ok(Vec::new());
    }
    key.split(',')
        .filter(|s| !s.is_empty())
        .map(|kv| {
            kv.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).ok_or_else(|| format!("clé invalide '{kv}'"))
        })
        .collect()
}

/// Parse un JSON de blockstate (`blockstates/<bloc>.json`).
pub fn parse_blockstate(json: &str) -> Result<BlockStateDef, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("JSON invalide : {e}"))?;
    let o = v.as_object().ok_or("blockstate non objet")?;
    if let Some(vars) = o.get("variants").and_then(|x| x.as_object()) {
        let mut out = Vec::with_capacity(vars.len());
        for (k, val) in vars {
            out.push((parse_variant_key(k)?, parse_part(val)?));
        }
        return Ok(BlockStateDef::Variants(out));
    }
    if let Some(parts) = o.get("multipart").and_then(|x| x.as_array()) {
        let mut out = Vec::with_capacity(parts.len());
        for p in parts {
            let po = p.as_object().ok_or("partie multipart non objet")?;
            let cond = match po.get("when") {
                None | Some(Value::Null) => None,
                Some(c) => Some(parse_cond(c, 0)?),
            };
            let apply = po.get("apply").ok_or("partie multipart sans 'apply'")?;
            out.push((cond, parse_part(apply)?));
        }
        return Ok(BlockStateDef::Multipart(out));
    }
    Err("ni 'variants' ni 'multipart'".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_model_with_faces_and_rotation() {
        let m = parse_model(
            r##"{"parent":"minecraft:block/block","ambientocclusion":false,"textures":{"particle":"#all","all":"block/x"},
            "elements":[{"from":[0,0,8],"to":[16,16,8],"rotation":{"origin":[8,8,8],"axis":"y","angle":45,"rescale":true},
            "shade":false,"faces":{"north":{"uv":[0,0,16,16],"texture":"#all","cullface":"north","rotation":90,"tintindex":0}}}]}"##,
        )
        .unwrap();
        assert_eq!(m.parent.as_deref(), Some("block/block"));
        assert_eq!(m.ao, Some(false));
        let e = &m.elements.as_ref().unwrap()[0];
        assert!(!e.shade);
        assert_eq!(e.rotation.as_ref().unwrap().angle, 45.0);
        let (d, f) = &e.faces[0];
        assert_eq!(*d, Direction::North);
        assert_eq!(f.rotation, 90);
        assert_eq!(f.tintindex, 0);
        assert_eq!(f.cullface, Some(Direction::North));
    }

    #[test]
    fn rejects_invalid_model_data() {
        assert!(parse_model("{").is_err());
        assert!(parse_model(r##"{"elements":[{"from":[0,0,0],"to":[48,1,1],"faces":{"up":{"texture":"#a"}}}]}"##).is_err());
        assert!(parse_model(
            r##"{"elements":[{"from":[0,0,0],"to":[1,1,1],"rotation":{"origin":[0,0,0],"axis":"y","angle":30},"faces":{"up":{"texture":"#a"}}}]}"##
        )
        .is_err());
        assert!(parse_model(r##"{"elements":[{"from":[0,0,0],"to":[1,1,1],"faces":{"up":{"texture":"#a","rotation":45}}}]}"##).is_err());
    }

    #[test]
    fn multipart_or_and_negation() {
        let bs = parse_blockstate(
            r#"{"multipart":[{"apply":{"model":"block/post"}},
            {"when":{"OR":[{"north":"true"},{"east":"side|up","west":"none"}]},"apply":{"model":"block/side","y":90,"uvlock":true}},
            {"when":{"AND":[{"north":"!true"},{"east":"none"}]},"apply":[{"model":"block/a"},{"model":"block/b","weight":3}]}]}"#,
        )
        .unwrap();
        let p = bs.parts_for(&[("north", "true"), ("east", "none"), ("west", "none")]).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[1][0].y, 90);
        assert!(p[1][0].uvlock);
        let p = bs.parts_for(&[("north", "false"), ("east", "up"), ("west", "none")]).unwrap();
        assert_eq!(p.len(), 2);
        let p = bs.parts_for(&[("north", "false"), ("east", "none"), ("west", "side")]).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].len(), 2);
        assert_eq!(p[1][1].weight, 3);
    }

    #[test]
    fn variants_keys_match_subset_of_properties() {
        let bs = parse_blockstate(
            r#"{"variants":{"axis=x":{"model":"block/log","x":90,"y":90},"axis=y":{"model":"block/log"},"":{"model":"block/z"}}}"#,
        )
        .unwrap();
        // Clés triées : "" puis axis=x puis axis=y ; la dernière correspondance l'emporte.
        let p = bs.parts_for(&[("axis", "x")]).unwrap();
        assert_eq!(p[0][0].model, "block/log");
        assert_eq!((p[0][0].x, p[0][0].y), (90, 90));
        let p = bs.parts_for(&[("axis", "z")]).unwrap();
        assert_eq!(p[0][0].model, "block/z");
        assert!(parse_blockstate(r#"{"variants":{"":{"model":"block/a","x":45}}}"#).is_err());
        assert!(parse_blockstate(r#"{"foo":1}"#).is_err());
    }
}
