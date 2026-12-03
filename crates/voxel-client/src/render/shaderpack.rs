//! Packs de shaders Ferrocube (format propre, PAS compatible OptiFine/Iris) : lecture de `pack.json`,
//! validation WGSL hors GPU (naga) et état partagé avec l'écran d'options. Voir `docs/SHADERS.md`.
//!
//! Un pack = un dossier `shaderpacks/<id>/` contenant `pack.json` et des fichiers `.wgsl` de
//! post-traitement plein écran. Le moteur ajoute un prélude (uniformes, textures, sommet plein écran)
//! APRÈS le code du pack : les numéros de ligne des erreurs correspondent donc au fichier du pack.
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use wgpu::naga;

pub const MAX_PASSES: usize = 8;
pub const MAX_PARAMS: usize = 16;
pub const MAX_PACKS: usize = 64;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_SHADER_BYTES: u64 = 256 * 1024;
/// Variable d'environnement qui force un pack (captures, mesures) : identifiant ou `aucun`.
pub const ENV_OVERRIDE: &str = "FERROCUBE_SHADERPACK";

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    pub passes: Vec<PassDecl>,
    #[serde(default)]
    pub params: Vec<ParamDecl>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PassDecl {
    /// Fichier WGSL du pack (nom simple, sans dossier).
    pub shader: String,
    /// Point d'entrée fragment.
    #[serde(default = "default_entry")]
    pub entry: String,
    /// Échelle de résolution de la sortie (0.1..1). La dernière passe est toujours en pleine résolution.
    #[serde(default = "one")]
    pub scale: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ParamDecl {
    /// Identifiant WGSL : accessible par `param_<id>()`.
    pub id: String,
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// Pas du curseur (0 = continu).
    #[serde(default)]
    pub step: f32,
}

fn default_entry() -> String {
    "fs_main".into()
}
fn one() -> f32 {
    1.0
}

impl ParamDecl {
    /// Valeur bornée et arrondie au pas.
    pub fn snap(&self, v: f32) -> f32 {
        let v = if v.is_finite() { v } else { self.default };
        let mut v = v.clamp(self.min, self.max);
        if self.step > 0.0 {
            v = self.min + ((v - self.min) / self.step).round() * self.step;
            v = v.clamp(self.min, self.max);
        }
        v
    }
}

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some('a'..='z' | 'A'..='Z' | '_')) && c.all(|c| c.is_ascii_alphanumeric() || c == '_') && s.len() <= 48
}

/// Nom de fichier simple et sûr (pas de chemin, pas de `..`).
fn is_safe_file(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('.')
        && s.ends_with(".wgsl")
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Identifiant de pack (nom de dossier) acceptable.
pub fn is_valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && !s.starts_with('.') && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
}

/// Lit et valide `pack.json` (bornes de taille, noms de fichiers, paramètres).
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let m: Manifest = serde_json::from_str(text).map_err(|e| format!("pack.json invalide : {e}"))?;
    if m.name.trim().is_empty() || m.name.chars().count() > 64 {
        return Err("pack.json : « name » doit faire 1 à 64 caractères".into());
    }
    if m.description.chars().count() > 400 {
        return Err("pack.json : « description » trop longue (400 caractères max.)".into());
    }
    if m.passes.is_empty() || m.passes.len() > MAX_PASSES {
        return Err(format!("pack.json : 1 à {MAX_PASSES} passes attendues ({} trouvées)", m.passes.len()));
    }
    for (i, p) in m.passes.iter().enumerate() {
        if !is_safe_file(&p.shader) {
            return Err(format!("passe {} : fichier « {} » refusé (nom simple en .wgsl attendu)", i + 1, p.shader));
        }
        if !is_ident(&p.entry) {
            return Err(format!("passe {} : point d'entrée « {} » invalide", i + 1, p.entry));
        }
        if !(0.1..=1.0).contains(&p.scale) {
            return Err(format!("passe {} : « scale » doit être entre 0.1 et 1", i + 1));
        }
        if i + 1 == m.passes.len() && p.scale != 1.0 {
            return Err("la dernière passe écrit l'image finale : « scale » doit valoir 1".into());
        }
    }
    if m.params.len() > MAX_PARAMS {
        return Err(format!("pack.json : {MAX_PARAMS} paramètres au plus"));
    }
    for (i, p) in m.params.iter().enumerate() {
        let ok_id = is_ident(&p.id) && p.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !ok_id || p.id.len() > 32 {
            return Err(format!("paramètre « {} » : identifiant en minuscules [a-z0-9_] attendu", p.id));
        }
        if m.params[..i].iter().any(|q| q.id == p.id) {
            return Err(format!("paramètre « {} » déclaré deux fois", p.id));
        }
        if p.label.trim().is_empty() || p.label.chars().count() > 40 {
            return Err(format!("paramètre « {} » : « label » de 1 à 40 caractères", p.id));
        }
        let finite = p.min.is_finite() && p.max.is_finite() && p.default.is_finite() && p.step.is_finite();
        if !finite || p.min >= p.max || p.step < 0.0 {
            return Err(format!("paramètre « {} » : min < max et pas ≥ 0 attendus", p.id));
        }
        if p.default < p.min || p.default > p.max {
            return Err(format!("paramètre « {} » : « default » hors de [min, max]", p.id));
        }
    }
    Ok(m)
}

/// Prélude ajouté après le code de chaque passe. Noms réservés : `fc`, `fc_*`, `FcFrame`, `FcVertex`, `param_*`.
pub const PRELUDE: &str = r#"
// ---- Prélude Ferrocube (ajouté par le moteur) ----
struct FcFrame {
    resolution: vec4<f32>,
    scene_size: vec4<f32>,
    time: vec4<f32>,
    camera_pos: vec4<f32>,
    camera_dir: vec4<f32>,
    sun_dir: vec4<f32>,
    world: vec4<f32>,
    fog_color: vec4<f32>,
    sky_color: vec4<f32>,
    fog: vec4<f32>,
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    params: array<vec4<f32>, 4>,
};
@group(0) @binding(0) var<uniform> fc: FcFrame;
@group(0) @binding(1) var fc_scene: texture_2d<f32>;
@group(0) @binding(2) var fc_input: texture_2d<f32>;
@group(0) @binding(3) var fc_depth: texture_depth_2d;
@group(0) @binding(4) var fc_linear: sampler;
@group(0) @binding(5) var fc_nearest: sampler;

struct FcVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn fc_vs(@builtin(vertex_index) i: u32) -> FcVertex {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FcVertex;
    o.position = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

fn fc_param(i: u32) -> f32 {
    return fc.params[min(i, 15u) / 4u][min(i, 15u) % 4u];
}
fn fc_scene_color(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(fc_scene, fc_linear, uv, 0.0);
}
fn fc_input_color(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(fc_input, fc_linear, uv, 0.0);
}
fn fc_depth_at(uv: vec2<f32>) -> f32 {
    let s = vec2<i32>(textureDimensions(fc_depth));
    let c = clamp(vec2<i32>(uv * vec2<f32>(s)), vec2<i32>(0, 0), s - vec2<i32>(1, 1));
    return textureLoad(fc_depth, c, 0);
}
fn fc_is_sky(uv: vec2<f32>) -> bool {
    return fc_depth_at(uv) <= 0.0;
}
fn fc_view_pos(uv: vec2<f32>) -> vec3<f32> {
    let d = max(fc_depth_at(uv), 0.0000001);
    let h = fc.inv_view_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    return h.xyz / h.w;
}
fn fc_world_pos(uv: vec2<f32>) -> vec3<f32> {
    return fc.camera_pos.xyz + fc_view_pos(uv);
}
fn fc_distance(uv: vec2<f32>) -> f32 {
    if (fc_is_sky(uv)) {
        return 1000000.0;
    }
    return length(fc_view_pos(uv));
}
fn fc_view_dir(uv: vec2<f32>) -> vec3<f32> {
    let h = fc.inv_view_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    return normalize(h.xyz / h.w);
}
fn fc_project_dir(dir: vec3<f32>) -> vec3<f32> {
    let c = fc.view_proj * vec4<f32>(dir, 0.0);
    let w = max(abs(c.w), 0.000001);
    return vec3<f32>(c.x / w * 0.5 + 0.5, 0.5 - c.y / w * 0.5, c.w);
}
fn fc_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}
fn fc_time() -> f32 {
    return fc.time.x;
}
fn fc_day_time() -> f32 {
    return fc.time.z;
}
fn fc_rain() -> f32 {
    return fc.world.x;
}
fn fc_thunder() -> f32 {
    return fc.world.y;
}
fn fc_dimension() -> i32 {
    return i32(fc.world.z + 0.5);
}
fn fc_sun_brightness() -> f32 {
    return fc.world.w;
}
fn fc_underwater() -> bool {
    return fc.camera_pos.w > 0.5;
}
fn fc_in_lava() -> bool {
    return fc.camera_dir.w > 0.5;
}
"#;

/// Source complète d'une passe : code du pack, prélude, accesseurs `param_<id>()`.
pub fn build_source(user: &str, params: &[ParamDecl]) -> String {
    let mut s = String::with_capacity(user.len() + PRELUDE.len() + 64 * params.len());
    s.push_str(user);
    if !user.ends_with('\n') {
        s.push('\n');
    }
    s.push_str(PRELUDE);
    for (i, p) in params.iter().enumerate() {
        s.push_str(&format!("fn param_{}() -> f32 {{\n    return fc.params[{}u][{}u];\n}}\n", p.id, i / 4, i % 4));
    }
    s
}

/// Valide une passe hors GPU (analyse + validation naga) ; l'erreur cite `fichier:ligne:colonne`.
pub fn validate_pass(src: &str, user_lines: usize, file: &str, entry: &str) -> Result<(), String> {
    let place = |loc: Option<naga::SourceLocation>| match loc {
        Some(l) if (l.line_number as usize) <= user_lines => format!("{file}:{}:{}", l.line_number, l.line_position),
        Some(_) => format!("{file} (prélude Ferrocube : nom réservé fc_/param_ ?)"),
        None => file.to_string(),
    };
    let module = naga::front::wgsl::parse_str(src).map_err(|e| format!("{} : {}", place(e.location(src)), e.message()))?;
    let mut v = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty());
    if let Err(e) = v.validate(&module) {
        let mut msg = e.as_inner().to_string();
        let mut cur: Option<&dyn std::error::Error> = std::error::Error::source(e.as_inner());
        while let Some(c) = cur {
            msg.push_str(" : ");
            msg.push_str(&c.to_string());
            cur = c.source();
        }
        return Err(format!("{} : {msg}", place(e.location(src))));
    }
    let ok = module.entry_points.iter().any(|ep| ep.name == entry && ep.stage == naga::ShaderStage::Fragment);
    if !ok {
        return Err(format!("{file} : point d'entrée @fragment « {entry} » introuvable"));
    }
    Ok(())
}

/// Pack lu et validé, prêt pour le GPU.
#[derive(Clone, Debug)]
pub struct LoadedPack {
    pub id: String,
    pub manifest: Manifest,
    /// Source WGSL complète de chaque passe (avec prélude).
    pub sources: Vec<String>,
}

fn read_bounded(path: &Path, max: u64) -> Result<String, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let meta = std::fs::metadata(path).map_err(|_| format!("{name} introuvable"))?;
    if meta.len() > max {
        return Err(format!("{name} trop gros ({} Kio max.)", max / 1024));
    }
    std::fs::read_to_string(path).map_err(|e| format!("{name} : {e}"))
}

/// Lit `dir/<id>/pack.json` et valide chaque passe.
pub fn load_pack(dir: &Path, id: &str) -> Result<LoadedPack, String> {
    if !is_valid_id(id) {
        return Err(format!("nom de pack « {id} » invalide"));
    }
    let root = dir.join(id);
    if !root.is_dir() {
        return Err(format!("pack « {id} » introuvable dans {}", dir.display()));
    }
    let manifest = parse_manifest(&read_bounded(&root.join("pack.json"), MAX_MANIFEST_BYTES)?)?;
    let mut sources = Vec::with_capacity(manifest.passes.len());
    for p in &manifest.passes {
        let user = read_bounded(&root.join(&p.shader), MAX_SHADER_BYTES)?;
        let src = build_source(&user, &manifest.params);
        validate_pass(&src, user.lines().count(), &p.shader, &p.entry)?;
        sources.push(src);
    }
    Ok(LoadedPack { id: id.to_string(), manifest, sources })
}

/// Entrée de la liste des packs (manifeste ou erreur de lecture).
#[derive(Clone, Debug)]
pub struct PackEntry {
    pub id: String,
    pub manifest: Result<Manifest, String>,
}

/// Packs présents dans `dir` (sous-dossiers contenant `pack.json`), triés par identifiant.
pub fn list_packs(dir: &Path) -> Vec<PackEntry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PackEntry> = rd
        .flatten()
        .filter(|e| e.path().join("pack.json").is_file())
        .filter_map(|e| {
            let id = e.file_name().to_str()?.to_string();
            if !is_valid_id(&id) {
                return None;
            }
            let manifest = read_bounded(&e.path().join("pack.json"), MAX_MANIFEST_BYTES).and_then(|t| parse_manifest(&t));
            Some(PackEntry { id, manifest })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.truncate(MAX_PACKS);
    out
}

/// Packs d'exemple livrés avec le jeu (sources dans `assets/shaderpacks/` du dépôt).
pub const BUILTIN: &[(&str, &[(&str, &str)])] = &[
    (
        "couleurs-riches",
        &[
            ("pack.json", include_str!("../../../../assets/shaderpacks/couleurs-riches/pack.json")),
            ("etalonnage.wgsl", include_str!("../../../../assets/shaderpacks/couleurs-riches/etalonnage.wgsl")),
        ],
    ),
    (
        "brume-rayons",
        &[
            ("pack.json", include_str!("../../../../assets/shaderpacks/brume-rayons/pack.json")),
            ("rayons.wgsl", include_str!("../../../../assets/shaderpacks/brume-rayons/rayons.wgsl")),
            ("composition.wgsl", include_str!("../../../../assets/shaderpacks/brume-rayons/composition.wgsl")),
        ],
    ),
    (
        "halo-onde",
        &[
            ("pack.json", include_str!("../../../../assets/shaderpacks/halo-onde/pack.json")),
            ("extraction.wgsl", include_str!("../../../../assets/shaderpacks/halo-onde/extraction.wgsl")),
            ("flou_h.wgsl", include_str!("../../../../assets/shaderpacks/halo-onde/flou_h.wgsl")),
            ("flou_v.wgsl", include_str!("../../../../assets/shaderpacks/halo-onde/flou_v.wgsl")),
            ("final.wgsl", include_str!("../../../../assets/shaderpacks/halo-onde/final.wgsl")),
        ],
    ),
];

/// Copie les packs d'exemple absents dans `dir` (jamais d'écrasement d'un dossier existant).
pub fn install_builtin(dir: &Path) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    for (id, files) in BUILTIN {
        let root = dir.join(id);
        if root.exists() {
            continue;
        }
        if std::fs::create_dir_all(&root).is_err() {
            continue;
        }
        for (name, content) in files.iter() {
            if let Err(e) = std::fs::write(root.join(name), content) {
                log::warn!("pack de shaders {id} : écriture de {name} impossible : {e}");
            }
        }
        log::info!("pack de shaders d'exemple installé : {}", root.display());
    }
}

// --- État partagé (rendu <-> écran d'options) ---

static PACKS_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static RELOAD: AtomicU64 = AtomicU64::new(0);
static STATUS: Mutex<Status> = Mutex::new(Status { id: String::new(), name: String::new(), error: None });

/// Résultat du dernier chargement par le rendu.
#[derive(Clone, Debug, Default)]
pub struct Status {
    /// Pack demandé ("" = aucun).
    pub id: String,
    /// Nom affiché si actif.
    pub name: String,
    pub error: Option<String>,
}

pub fn set_packs_dir(dir: PathBuf) {
    if let Ok(mut d) = PACKS_DIR.lock() {
        *d = Some(dir);
    }
}
pub fn packs_dir() -> Option<PathBuf> {
    PACKS_DIR.lock().ok().and_then(|d| d.clone())
}
/// Demande à tous les rendus de recharger le pack actif.
pub fn request_reload() -> u64 {
    RELOAD.fetch_add(1, Ordering::SeqCst) + 1
}
pub fn reload_generation() -> u64 {
    RELOAD.load(Ordering::SeqCst)
}
pub fn status() -> Status {
    STATUS.lock().map(|s| s.clone()).unwrap_or_default()
}
pub fn set_status(s: Status) {
    if let Ok(mut st) = STATUS.lock() {
        *st = s;
    }
}
/// Pack imposé par `FERROCUBE_SHADERPACK` (`aucun`/`none` = aucun).
pub fn env_override() -> Option<String> {
    let v = std::env::var(ENV_OVERRIDE).ok()?;
    let v = v.trim();
    Some(if v.eq_ignore_ascii_case("aucun") || v.eq_ignore_ascii_case("none") { String::new() } else { v.to_string() })
}

/// Ouvre le dossier dans le gestionnaire de fichiers du système.
pub fn open_folder(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let cmd = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(cmd).arg(dir).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{
        "name": "Test",
        "description": "d",
        "passes": [ { "shader": "a.wgsl", "scale": 0.5 }, { "shader": "b.wgsl", "entry": "principal" } ],
        "params": [ { "id": "force", "label": "Force", "min": 0, "max": 2, "default": 1, "step": 0.25 } ]
    }"#;

    #[test]
    fn manifest_reads_passes_and_params() {
        let m = parse_manifest(GOOD).unwrap();
        assert_eq!(m.passes.len(), 2);
        assert_eq!(m.passes[0].entry, "fs_main");
        assert_eq!(m.passes[0].scale, 0.5);
        assert_eq!(m.passes[1].entry, "principal");
        assert_eq!(m.params[0].id, "force");
        assert_eq!(m.params[0].snap(1.3), 1.25);
        assert_eq!(m.params[0].snap(9.0), 2.0);
        assert_eq!(m.params[0].snap(f32::NAN), 1.0);
    }

    #[test]
    fn manifest_rejects_unsafe_or_bad_values() {
        let bad = [
            GOOD.replace("a.wgsl", "../x.wgsl"),
            GOOD.replace("a.wgsl", "sous/x.wgsl"),
            GOOD.replace("\"default\": 1", "\"default\": 5"),
            GOOD.replace("\"id\": \"force\"", "\"id\": \"Force-1\""),
            GOOD.replace("\"entry\": \"principal\"", "\"entry\": \"principal\", \"scale\": 0.5"),
            r#"{"name": "x", "passes": []}"#.to_string(),
            "pas du json".to_string(),
        ];
        for b in &bad {
            assert!(parse_manifest(b).is_err(), "aurait dû être refusé : {b}");
        }
    }

    #[test]
    fn valid_wgsl_passes_and_params_are_accessible() {
        let m = parse_manifest(GOOD).unwrap();
        let user = "@fragment\nfn fs_main(in: FcVertex) -> @location(0) vec4<f32> {\n    let c = fc_scene_color(in.uv);\n    return vec4<f32>(c.rgb * param_force() + vec3<f32>(fc_distance(in.uv) * 0.0), 1.0);\n}\n";
        let src = build_source(user, &m.params);
        validate_pass(&src, user.lines().count(), "a.wgsl", "fs_main").unwrap();
        // Mauvais point d'entrée.
        assert!(validate_pass(&src, user.lines().count(), "a.wgsl", "autre").unwrap_err().contains("autre"));
    }

    #[test]
    fn invalid_wgsl_is_refused_with_location() {
        let user = "@fragment\nfn fs_main(in: FcVertex) -> @location(0) vec4<f32> {\n    return vec4<f32>(oups, 1.0);\n}\n";
        let src = build_source(user, &[]);
        let e = validate_pass(&src, user.lines().count(), "casse.wgsl", "fs_main").unwrap_err();
        assert!(e.starts_with("casse.wgsl:3:"), "{e}");
        // Erreur de type détectée par la validation (pas seulement l'analyse syntaxique).
        let user = "@fragment\nfn fs_main(in: FcVertex) -> @location(0) vec4<f32> {\n    let x: f32 = 1u;\n    return vec4<f32>(x);\n}\n";
        let src = build_source(user, &[]);
        assert!(validate_pass(&src, 5, "t.wgsl", "fs_main").is_err());
        // Redéfinir un nom réservé du prélude est refusé.
        let user = "fn fc_luma(c: vec3<f32>) -> f32 { return 0.0; }\n";
        assert!(validate_pass(&build_source(user, &[]), 1, "r.wgsl", "fs_main").is_err());
    }

    #[test]
    fn builtin_packs_are_valid() {
        let dir = std::env::temp_dir().join(format!("ferrocube-shaderpacks-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        install_builtin(&dir);
        let list = list_packs(&dir);
        assert_eq!(list.len(), BUILTIN.len());
        for e in &list {
            let p = load_pack(&dir, &e.id).unwrap_or_else(|err| panic!("{} : {err}", e.id));
            assert_eq!(p.sources.len(), p.manifest.passes.len());
        }
        // Pack cassé : refusé avec message, sans panique.
        let broken = dir.join("casse");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join("pack.json"), r#"{"name":"Cassé","passes":[{"shader":"x.wgsl"}]}"#).unwrap();
        std::fs::write(broken.join("x.wgsl"), "fn fs_main( {").unwrap();
        let e = load_pack(&dir, "casse").unwrap_err();
        assert!(e.contains("x.wgsl:1:"), "{e}");
        assert!(load_pack(&dir, "../etc").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
