//! Import local d'un pack 1.16.5 (dossier contenant `assets/minecraft`) et extraction
//! bornée d'un JAR client légitime (binaire `ferrocube-import`).
//!
//! Sécurité : aucune panique sur données externes ; chemins validés (`..`, absolus,
//! `\`, `:`, NUL rejetés) ; seuls `assets/minecraft/**` est lu/extrait ; tailles et nombres
//! de fichiers bornés ; liens symboliques ignorés ; SHA1 vérifiés quand une référence existe.
use crate::sound::{SoundLibrary, SoundVariant};
use crate::RawPack;
use image::RgbaImage;
use rustc_hash::FxHashMap;
use sha1::{Digest, Sha1};
use std::io::{Read, Seek};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("dossier introuvable ou invalide : {0}")]
    Missing(String),
    #[error("entrée/sortie : {0}")]
    Io(String),
    #[error("archive invalide : {0}")]
    Zip(String),
    #[error("chemin dangereux refusé : {0}")]
    UnsafePath(String),
    #[error("limite dépassée : {0}")]
    Limit(String),
    #[error("empreinte invalide : {0}")]
    Hash(String),
    #[error("aucune ressource trouvée dans {0}")]
    Empty(String),
}

impl From<std::io::Error> for ImportError {
    fn from(e: std::io::Error) -> Self {
        ImportError::Io(e.to_string())
    }
}

/// Bornes d'import (valeurs par défaut adaptées au JAR 1.16.5, ~17 Mo, < 20 000 entrées).
#[derive(Clone, Debug)]
pub struct ImportLimits {
    pub max_entries: usize,
    pub max_file: u64,
    pub max_total: u64,
}

impl Default for ImportLimits {
    fn default() -> Self {
        Self { max_entries: 100_000, max_file: 64 << 20, max_total: 512 << 20 }
    }
}

const PREFIX: &str = "assets/minecraft/";
const MAX_PNG: u64 = 16 << 20;
const MAX_JSON: u64 = 4 << 20;
const MAX_OGG: u64 = 8 << 20;
const MAX_SOUND_TOTAL: u64 = 384 << 20;
const MAX_WALK: usize = 60_000;
/// Bornes du fichier de langue : entrées, taille de clé et de valeur.
const MAX_LANG_ENTRIES: usize = 20_000;
const MAX_LANG_STR: usize = 1024;

/// Analyse un `lang/*.json` vanilla (objet plat clé -> texte) en ignorant les entrées non textuelles
/// ou démesurées ; renvoie une table vide si le JSON est invalide.
pub fn parse_lang(json: &str) -> rustc_hash::FxHashMap<String, String> {
    let mut out = rustc_hash::FxHashMap::default();
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(json) else { return out };
    for (k, v) in map {
        if out.len() >= MAX_LANG_ENTRIES {
            log::warn!("import : fichier de langue tronqué à {MAX_LANG_ENTRIES} entrées");
            break;
        }
        if let serde_json::Value::String(s) = v {
            if k.len() <= MAX_LANG_STR && s.len() <= MAX_LANG_STR {
                out.insert(k, s);
            }
        }
    }
    out
}

/// Valide un chemin relatif d'archive (séparateur `/`) et le convertit en `PathBuf`.
pub fn safe_relative(name: &str) -> Result<PathBuf, ImportError> {
    let bad =
        name.is_empty() || name.starts_with('/') || name.contains('\\') || name.contains(':') || name.contains('\0') || name.len() > 512;
    if bad || name.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err(ImportError::UnsafePath(name.chars().take(120).collect()));
    }
    let p: PathBuf = name.split('/').collect();
    if p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(ImportError::UnsafePath(name.chars().take(120).collect()));
    }
    Ok(p)
}

/// Rapport d'extraction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractReport {
    pub files: usize,
    pub bytes: u64,
    pub skipped_outside_prefix: usize,
}

/// Extrait `assets/minecraft/**` d'une archive ZIP vers `out`. Tous les noms de l'archive
/// sont validés AVANT toute écriture : un seul chemin dangereux fait échouer l'import.
pub fn extract_zip<R: Read + Seek>(reader: R, out: &Path, limits: &ImportLimits) -> Result<ExtractReport, ImportError> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| ImportError::Zip(e.to_string()))?;
    if zip.len() > limits.max_entries {
        return Err(ImportError::Limit(format!("{} entrées > {}", zip.len(), limits.max_entries)));
    }
    let mut wanted = Vec::new();
    let mut seen = rustc_hash::FxHashSet::default();
    let mut report = ExtractReport::default();
    for i in 0..zip.len() {
        let name = zip.name_for_index(i).ok_or_else(|| ImportError::Zip(format!("entrée {i} illisible")))?.to_string();
        let trimmed = name.strip_suffix('/').unwrap_or(&name);
        safe_relative(trimmed)?;
        if name.ends_with('/') {
            continue;
        }
        if !name.starts_with(PREFIX) {
            report.skipped_outside_prefix += 1;
            continue;
        }
        if !seen.insert(name.clone()) {
            return Err(ImportError::Zip(format!("entrée dupliquée : {name}")));
        }
        wanted.push(i);
    }
    for i in wanted {
        let mut f = zip.by_index(i).map_err(|e| ImportError::Zip(e.to_string()))?;
        let name = f.name().to_string();
        if f.size() > limits.max_file || report.bytes + f.size() > limits.max_total {
            return Err(ImportError::Limit(format!("taille de {name}")));
        }
        let target = out.join(safe_relative(&name)?);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Ne jamais croire la taille annoncée : lecture bornée.
        let mut data = Vec::with_capacity(f.size().min(limits.max_file) as usize);
        (&mut f).take(limits.max_file + 1).read_to_end(&mut data).map_err(|e| ImportError::Zip(format!("{name} : {e}")))?;
        if data.len() as u64 > limits.max_file || report.bytes + data.len() as u64 > limits.max_total {
            return Err(ImportError::Limit(format!("taille réelle de {name}")));
        }
        std::fs::write(&target, &data)?;
        report.files += 1;
        report.bytes += data.len() as u64;
    }
    if report.files == 0 {
        return Err(ImportError::Empty("archive (aucun assets/minecraft/)".into()));
    }
    Ok(report)
}

pub fn extract_jar(jar: &Path, out: &Path, limits: &ImportLimits) -> Result<ExtractReport, ImportError> {
    let meta = std::fs::metadata(jar).map_err(|e| ImportError::Missing(format!("{} : {e}", jar.display())))?;
    if meta.len() > limits.max_total {
        return Err(ImportError::Limit(format!("JAR de {} octets", meta.len())));
    }
    extract_zip(std::io::BufReader::new(std::fs::File::open(jar)?), out, limits)
}

/// SHA1 hexadécimal d'un fichier (lecture en flux).
pub fn sha1_file(path: &Path) -> Result<String, ImportError> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Rapport de copie des sons depuis l'index d'assets du lanceur.
#[derive(Clone, Debug, Default)]
pub struct SoundCopyReport {
    pub copied: usize,
    pub missing: usize,
    pub bytes: u64,
}

/// Copie `minecraft/sounds.json` et `minecraft/sounds/**` depuis `assets/objects` d'une
/// installation, en vérifiant taille et SHA1 de chaque objet d'après l'index.
pub fn copy_sounds_from_index(mc_dir: &Path, index_json: &[u8], out: &Path) -> Result<SoundCopyReport, ImportError> {
    let v: serde_json::Value = serde_json::from_slice(index_json).map_err(|e| ImportError::Zip(format!("index : {e}")))?;
    let objects = v.get("objects").and_then(|o| o.as_object()).ok_or_else(|| ImportError::Zip("index sans objets".into()))?;
    let objects_dir = mc_dir.join("assets").join("objects");
    let mut rep = SoundCopyReport::default();
    for (name, info) in objects {
        if !(name.starts_with("minecraft/sounds/") || name == "minecraft/sounds.json") {
            continue;
        }
        let hash = info.get("hash").and_then(|h| h.as_str()).unwrap_or_default();
        let size = info.get("size").and_then(|s| s.as_u64()).unwrap_or(u64::MAX);
        if hash.len() != 40 || !hash.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) || size > MAX_OGG.max(MAX_JSON) {
            return Err(ImportError::Hash(format!("métadonnées invalides pour {name}")));
        }
        let rel = safe_relative(&format!("assets/{name}"))?;
        let src = objects_dir.join(&hash[..2]).join(hash);
        let Ok(meta) = std::fs::symlink_metadata(&src) else {
            rep.missing += 1;
            continue;
        };
        if !meta.is_file() || meta.len() != size {
            return Err(ImportError::Hash(format!("taille inattendue pour {name}")));
        }
        if rep.bytes + size > MAX_SOUND_TOTAL {
            return Err(ImportError::Limit("volume total des sons".into()));
        }
        let data = std::fs::read(&src)?;
        if hex(&Sha1::digest(&data)) != hash {
            return Err(ImportError::Hash(format!("SHA1 incorrect pour {name}")));
        }
        let dest = out.join(rel);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(dest, &data)?;
        rep.copied += 1;
        rep.bytes += size;
    }
    Ok(rep)
}

// ---------------------------------------------------------------- lecture du dossier

/// Fichiers réguliers sous `dir` (récursif, borné, liens symboliques ignorés), avec leur
/// chemin relatif en `/`.
fn walk(dir: &Path, budget: &mut usize) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new(), 0usize)];
    while let Some((d, rel, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if *budget == 0 {
                log::warn!("import : nombre maximal de fichiers atteint ({MAX_WALK})");
                return out;
            }
            let Ok(ft) = e.file_type() else { continue };
            let Some(fname) = e.file_name().to_str().map(str::to_string) else { continue };
            let valid =
                fname.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-.".contains(&c)) && !fname.starts_with('.');
            if !valid || ft.is_symlink() {
                continue;
            }
            let r = if rel.is_empty() { fname.clone() } else { format!("{rel}/{fname}") };
            if ft.is_dir() && depth < 12 {
                stack.push((e.path(), r, depth + 1));
            } else if ft.is_file() {
                *budget -= 1;
                out.push((r, e.path()));
            }
        }
    }
    out.sort();
    out
}

fn read_bounded(path: &Path, max: u64) -> Option<Vec<u8>> {
    let len = std::fs::metadata(path).ok()?.len();
    if len > max {
        log::warn!("import : {} ignoré ({len} octets > {max})", path.display());
        return None;
    }
    let mut data = Vec::with_capacity(len as usize);
    std::fs::File::open(path).ok()?.take(max + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= max).then_some(data)
}

/// Décode un PNG avec limites de dimensions et d'allocation.
pub fn decode_png(bytes: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(8192);
    lim.max_image_height = Some(16384);
    lim.max_alloc = Some(256 << 20);
    reader.limits(lim);
    reader.decode().ok().map(|i| i.to_rgba8())
}

/// Remplace un lien (symbolique ou jonction) par sa cible, lue sans traverser le lien. Windows refuse de traverser
/// une jonction créée par l'utilisateur (erreur 448, « point de montage non approuvé ») dans un processus protégé par
/// RedirectionGuard, protection héritée des programmes lancés depuis un installateur : le jeu ouvert par le launcher
/// que l'installateur venait de relancer ne voyait plus `assets-1.16.5`. Lire la cible directe évite la traversée.
fn resolve_link(root: &Path) -> PathBuf {
    let mut p = root.to_path_buf();
    for _ in 0..8 {
        let is_link = std::fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink() || is_junction(&m)).unwrap_or(false);
        if !is_link {
            break;
        }
        let Ok(t) = std::fs::read_link(&p) else { break };
        let t = strip_verbatim(t);
        p = if t.is_absolute() { t } else { p.parent().map(|d| d.join(&t)).unwrap_or(t) };
    }
    p
}

#[cfg(windows)]
fn is_junction(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_junction(_: &std::fs::Metadata) -> bool {
    false
}

/// `\\?\C:\...` (forme renvoyée pour les jonctions) -> `C:\...`.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

/// Vérifie que `base` est un dossier lisible. Sous Windows, juste après l'installation d'une nouvelle version, le
/// dossier importé (souvent une jonction) a déjà été vu illisible pendant un court instant alors qu'il était intact
/// quelques secondes plus tard : on réessaie pendant 2 s environ, puis l'erreur garde la raison donnée par le système.
fn wait_for_dir(base: &Path, root: &Path) -> Result<(), ImportError> {
    let mut last = String::new();
    for attempt in 0..8 {
        match std::fs::metadata(base) {
            Ok(m) if m.is_dir() => {
                if attempt > 0 {
                    log::warn!("import : {} lisible après {attempt} nouvel(s) essai(s) ({last})", base.display());
                }
                return Ok(());
            }
            Ok(_) => return Err(ImportError::Missing(format!("{} : {} n'est pas un dossier", root.display(), base.display()))),
            // Absent pour de bon (pas de dossier assets/minecraft) : inutile d'attendre.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && std::fs::symlink_metadata(root).is_err() => {
                return Err(ImportError::Missing(format!("{} : {e}", root.display())));
            }
            Err(e) => last = format!("{} : {e}", base.display()),
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err(ImportError::Missing(format!("{} ({last})", root.display())))
}

/// Charge un pack extrait (`root/assets/minecraft/...`) : textures (nom relatif à
/// `textures/` sans extension), `.png.mcmeta`, `blockstates/*.json`, `models/**/*.json`,
/// `sounds.json` + `sounds/**.ogg` (entrées `stream` et références `event` ignorées).
/// Les fichiers illisibles sont ignorés (journalisés) ; erreur si rien d'exploitable.
pub fn load_pack(root: &Path) -> Result<RawPack, ImportError> {
    let resolved = resolve_link(root);
    let root = resolved.as_path();
    let base = root.join("assets").join("minecraft");
    wait_for_dir(&base, root)?;
    let mut budget = MAX_WALK;
    // 32 Mpx (128 Mio RGBA) : un pack vanilla 1.16.5 en utilise une petite fraction.
    let mut pixel_budget: u64 = 32 << 20;
    let mut pack = RawPack::default();
    let t0 = std::time::Instant::now();
    let files = walk(&base.join("textures"), &mut budget);
    // Lecture + décodage des PNG en parallèle (des milliers de fichiers), puis budget appliqué dans l'ordre.
    let pngs: Vec<&(String, PathBuf)> = files.iter().filter(|(rel, _)| rel.ends_with(".png")).collect();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let chunk = pngs.len().div_ceil(threads).max(1);
    let decoded: FxHashMap<&str, Option<RgbaImage>> = std::thread::scope(|sc| {
        let handles: Vec<_> = pngs
            .chunks(chunk)
            .map(|part| {
                sc.spawn(move || {
                    part.iter()
                        .map(|(rel, path)| (rel.as_str(), read_bounded(path, MAX_PNG).as_deref().and_then(decode_png)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    let mut decoded = decoded;
    for (rel, path) in &files {
        let rel = rel.as_str();
        if let Some(name) = rel.strip_suffix(".png.mcmeta") {
            if let Some(s) = read_bounded(path, MAX_JSON).and_then(|d| String::from_utf8(d).ok()) {
                pack.mcmeta.insert(name.to_string(), s);
            }
        } else if let Some(name) = rel.strip_suffix(".png") {
            if pixel_budget == 0 {
                log::warn!("import : budget total de pixels épuisé, texture {rel} ignorée");
                continue;
            }
            match decoded.remove(rel).flatten() {
                Some(img) => {
                    // Budget cumulé (audit M2) : borne la mémoire totale même avec beaucoup de grandes images.
                    let px = img.width() as u64 * img.height() as u64;
                    if px > pixel_budget {
                        log::warn!("import : texture {rel} dépasse le budget total de pixels, ignorée");
                        pixel_budget = 0;
                        continue;
                    }
                    pixel_budget -= px;
                    pack.textures.insert(name.to_string(), img);
                }
                None => log::warn!("import : texture {rel} illisible, ignorée"),
            }
        }
    }
    for (dir, map) in [("blockstates", &mut pack.blockstates), ("models", &mut pack.models)] {
        for (rel, path) in walk(&base.join(dir), &mut budget) {
            if let Some(name) = rel.strip_suffix(".json") {
                if let Some(s) = read_bounded(&path, MAX_JSON).and_then(|d| String::from_utf8(d).ok()) {
                    map.insert(name.to_string(), s);
                }
            }
        }
    }
    if let Some(s) = read_bounded(&base.join("lang").join("fr_fr.json"), MAX_JSON).and_then(|d| String::from_utf8(d).ok()) {
        pack.lang = parse_lang(&s);
    }
    let t1 = std::time::Instant::now();
    pack.sounds = load_sounds(&base);
    log::info!(
        "import : textures et modèles en {:.0} ms, sons en {:.0} ms",
        (t1 - t0).as_secs_f64() * 1000.0,
        t1.elapsed().as_secs_f64() * 1000.0
    );
    if pack.textures.is_empty() && pack.models.is_empty() && pack.sounds.events.is_empty() {
        return Err(ImportError::Empty(root.display().to_string()));
    }
    log::info!(
        "pack importé : {} textures, {} modèles, {} blockstates, {} évènements sonores",
        pack.textures.len(),
        pack.models.len(),
        pack.blockstates.len(),
        pack.sounds.events.len()
    );
    Ok(pack)
}

fn load_sounds(base: &Path) -> SoundLibrary {
    let mut lib = SoundLibrary::default();
    let Some(json) = read_bounded(&base.join("sounds.json"), MAX_JSON) else { return lib };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&json) else {
        log::warn!("import : sounds.json invalide");
        return lib;
    };
    let Some(events) = v.as_object() else { return lib };
    let mut cache: FxHashMap<String, Option<Arc<Vec<u8>>>> = FxHashMap::default();
    let mut total = 0u64;
    for (event, def) in events.iter().take(5000) {
        let mut variants = Vec::new();
        for s in def.get("sounds").and_then(|s| s.as_array()).map(|a| a.as_slice()).unwrap_or(&[]).iter().take(64) {
            let (name, volume, pitch, weight, stream, is_event) = match s {
                serde_json::Value::String(n) => (n.as_str(), 1.0, 1.0, 1, false, false),
                serde_json::Value::Object(o) => (
                    o.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                    o.get("volume").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                    o.get("pitch").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                    o.get("weight").and_then(|x| x.as_u64()).unwrap_or(1).min(1000) as u32,
                    o.get("stream").and_then(|x| x.as_bool()).unwrap_or(false),
                    o.get("type").and_then(|x| x.as_str()) == Some("event"),
                ),
                _ => continue,
            };
            if is_event || name.is_empty() {
                continue;
            }
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            if stream {
                // Musique / disques : référencés, lus à la demande (pas gardés en mémoire).
                let Ok(rel) = safe_relative(&format!("sounds/{name}.ogg")) else { continue };
                let path = base.join(rel);
                if path.is_file() {
                    variants.push(SoundVariant {
                        data: Arc::new(Vec::new()),
                        volume: volume.clamp(0.0, 4.0),
                        pitch: pitch.clamp(0.1, 4.0),
                        weight: weight.max(1),
                        file: Some(Arc::new(path)),
                    });
                }
                continue;
            }
            let data = cache
                .entry(name.to_string())
                .or_insert_with(|| {
                    let rel = safe_relative(&format!("sounds/{name}.ogg")).ok()?;
                    let d = read_bounded(&base.join(rel), MAX_OGG)?;
                    if total + d.len() as u64 > MAX_SOUND_TOTAL {
                        return None;
                    }
                    total += d.len() as u64;
                    Some(Arc::new(d))
                })
                .clone();
            if let Some(data) = data {
                variants.push(SoundVariant {
                    data,
                    volume: volume.clamp(0.0, 4.0),
                    pitch: pitch.clamp(0.1, 4.0),
                    weight: weight.max(1),
                    file: None,
                });
            }
        }
        if !variants.is_empty() {
            lib.events.insert(event.clone(), variants);
        }
    }
    lib
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ferrocube-import-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, image::Rgba([10, 200, 30, 255]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Archive synthétique (aucun fichier Mojang) imitant la structure d'un JAR client.
    fn synthetic_jar(extra: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let stone = png(16, 16);
        let water = png(16, 64);
        let files: Vec<(&str, &[u8])> = vec![
            ("net/minecraft/client/Main.class", b"\xca\xfe"),
            ("assets/minecraft/textures/block/stone.png", &stone),
            ("assets/minecraft/textures/block/water_still.png", &water),
            ("assets/minecraft/textures/block/water_still.png.mcmeta", br#"{"animation":{"frametime":2}}"#),
            ("assets/minecraft/textures/block/broken.png", b"pas un png"),
            ("assets/minecraft/models/block/cube_all.json", br#"{"parent":"block/cube"}"#),
            ("assets/minecraft/blockstates/stone.json", br#"{"variants":{"":{"model":"block/stone"}}}"#),
            (
                "assets/minecraft/sounds.json",
                br#"{"block.stone.break":{"sounds":["dig/stone1",{"name":"dig/stone2","pitch":0.8},{"name":"music/x","stream":true}]}}"#,
            ),
            ("assets/minecraft/sounds/dig/stone1.ogg", b"OggS-fake-1"),
            ("assets/minecraft/sounds/dig/stone2.ogg", b"OggS-fake-2"),
            ("data/minecraft/recipes/x.json", b"{}"),
        ];
        z.add_directory("assets/minecraft/", o).unwrap();
        for (n, d) in files.iter().chain(extra.iter()) {
            z.start_file(*n, o).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// Jonction Windows (comme `assets-1.16.5` chez Tomy) : la cible est lue sans traverser le lien.
    #[cfg(windows)]
    #[test]
    fn jonction_resolue_vers_sa_cible() {
        let dir = std::env::temp_dir().join(format!("ferrocube-jonction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let target = dir.join("cible");
        std::fs::create_dir_all(target.join("assets").join("minecraft")).unwrap();
        let link = dir.join("assets-1.16.5");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        assert!(ok, "mklink /J a échoué");
        assert_eq!(resolve_link(&link), target);
        assert_eq!(resolve_link(&target), target);
        assert!(wait_for_dir(&resolve_link(&link).join("assets").join("minecraft"), &link).is_ok());
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dossier_importe_absent_ou_fichier() {
        let dir = std::env::temp_dir().join(format!("ferrocube-attente-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Racine absente : refus immédiat, raison du système incluse.
        let t = std::time::Instant::now();
        let e = load_pack(&dir).err().expect("refus");
        assert!(t.elapsed().as_millis() < 200, "attente inutile");
        assert!(matches!(e, ImportError::Missing(ref m) if m.contains(&dir.display().to_string())), "{e}");
        // assets/minecraft est un fichier : refus, sans attendre.
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets").join("minecraft"), b"x").unwrap();
        assert!(matches!(load_pack(&dir), Err(ImportError::Missing(m)) if m.contains("pas un dossier")));
        // Dossier présent : accepté.
        std::fs::remove_file(dir.join("assets").join("minecraft")).unwrap();
        std::fs::create_dir_all(dir.join("assets").join("minecraft")).unwrap();
        assert!(wait_for_dir(&dir.join("assets").join("minecraft"), &dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_synthetique_complet() {
        let dir = tmpdir("ok");
        let rep = extract_zip(Cursor::new(synthetic_jar(&[])), &dir, &ImportLimits::default()).unwrap();
        assert_eq!(rep.files, 9);
        assert_eq!(rep.skipped_outside_prefix, 2);
        assert!(!dir.join("data").exists() && !dir.join("net").exists());
        let pack = load_pack(&dir).unwrap();
        assert_eq!(pack.textures["block/stone"].dimensions(), (16, 16));
        assert!(!pack.textures.contains_key("block/broken"));
        assert!(pack.mcmeta["block/water_still"].contains("frametime"));
        assert!(pack.models.contains_key("block/cube_all"));
        assert!(pack.blockstates.contains_key("stone"));
        let v = pack.sounds.variants("block.stone.break");
        assert_eq!(v.len(), 2);
        assert!((v[1].pitch - 0.8).abs() < 1e-6);
        // L'animation importée est découpée par l'atlas.
        let atlas = crate::atlas::build_atlas(&pack, &["block/water_still".into(), "block/stone".into()]);
        assert_eq!(atlas.sprite("block/water_still").animation.as_ref().unwrap().frames.len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chemin_malveillant_rejete() {
        for evil in ["assets/minecraft/../../evil.txt", "../evil.txt", "/etc/evil", "assets/minecraft/a\\..\\b.png", "C:/x.png"] {
            let dir = tmpdir("evil");
            let jar = synthetic_jar(&[(evil, b"x")]);
            let err = extract_zip(Cursor::new(jar), &dir, &ImportLimits::default()).unwrap_err();
            assert!(matches!(err, ImportError::UnsafePath(_)), "{evil} : {err}");
            // Rien n'a été écrit (validation avant extraction).
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "{evil}");
            assert!(!std::env::temp_dir().join("evil.txt").exists());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn archive_tronquee_et_limites() {
        let jar = synthetic_jar(&[]);
        let dir = tmpdir("trunc");
        for cut in [0, 10, jar.len() / 2, jar.len() - 30] {
            let r = extract_zip(Cursor::new(jar[..cut].to_vec()), &dir, &ImportLimits::default());
            assert!(r.is_err(), "tronquée à {cut} acceptée");
        }
        let small = ImportLimits { max_entries: 100, max_file: 100, max_total: 1 << 20 };
        assert!(matches!(extract_zip(Cursor::new(jar.clone()), &dir, &small), Err(ImportError::Limit(_))));
        let few = ImportLimits { max_entries: 3, ..ImportLimits::default() };
        assert!(matches!(extract_zip(Cursor::new(jar), &dir, &few), Err(ImportError::Limit(_))));
        assert!(matches!(load_pack(&dir.join("absent")), Err(ImportError::Missing(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sons_depuis_index_verifies() {
        let mc = tmpdir("mc");
        let data = b"OggS-son-original";
        let hash = hex(&Sha1::digest(data));
        let obj = mc.join("assets/objects").join(&hash[..2]);
        std::fs::create_dir_all(&obj).unwrap();
        std::fs::write(obj.join(&hash), data).unwrap();
        let index = format!(
            r#"{{"objects":{{"minecraft/sounds/dig/a.ogg":{{"hash":"{hash}","size":{}}},"minecraft/lang/fr_fr.json":{{"hash":"{hash}","size":1}}}}}}"#,
            data.len()
        );
        let out = tmpdir("mcout");
        let rep = copy_sounds_from_index(&mc, index.as_bytes(), &out).unwrap();
        assert_eq!((rep.copied, rep.missing), (1, 0));
        assert_eq!(std::fs::read(out.join("assets/minecraft/sounds/dig/a.ogg")).unwrap(), data);
        // Objet modifié sur disque (même taille) -> SHA1 incorrect.
        std::fs::write(obj.join(&hash), b"OggS-son-modifie!").unwrap();
        assert!(matches!(copy_sounds_from_index(&mc, index.as_bytes(), &out), Err(ImportError::Hash(_))));
        let _ = std::fs::remove_dir_all(&mc);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn langue_chargee_et_bornee() {
        let l = parse_lang(r#"{"item.minecraft.apple":"Pomme","block.minecraft.stone":"Pierre","n":3,"x":null}"#);
        assert_eq!(l.len(), 2);
        assert_eq!(l["item.minecraft.apple"], "Pomme");
        assert!(parse_lang("pas du json").is_empty());
        let long = format!(r#"{{"a":"{}"}}"#, "x".repeat(MAX_LANG_STR + 1));
        assert!(parse_lang(&long).is_empty());
        // Pack importé complet avec langue.
        let dir = tmpdir("lang");
        std::fs::create_dir_all(dir.join("assets/minecraft/lang")).unwrap();
        std::fs::create_dir_all(dir.join("assets/minecraft/textures/block")).unwrap();
        std::fs::write(dir.join("assets/minecraft/textures/block/stone.png"), png(16, 16)).unwrap();
        std::fs::write(dir.join("assets/minecraft/lang/fr_fr.json"), r#"{"item.minecraft.apple":"Pomme"}"#).unwrap();
        let pack = load_pack(&dir).unwrap();
        assert_eq!(pack.lang.get("item.minecraft.apple").map(String::as_str), Some("Pomme"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn noms_surs() {
        assert!(safe_relative("assets/minecraft/textures/block/stone.png").is_ok());
        for bad in ["", "a//b", "./a", "a/../b", "a\0b", "/abs"] {
            assert!(safe_relative(bad).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn musiques_en_streaming_lues_a_la_demande() {
        let dir = std::env::temp_dir().join(format!("fc-stream-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let snd = dir.join("assets/minecraft/sounds/music/game");
        std::fs::create_dir_all(&snd).unwrap();
        std::fs::write(snd.join("calm1.ogg"), b"OggS-musique").unwrap();
        std::fs::create_dir_all(dir.join("assets/minecraft/sounds/random")).unwrap();
        std::fs::write(dir.join("assets/minecraft/sounds/random/click.ogg"), b"OggS-clic").unwrap();
        std::fs::write(
            dir.join("assets/minecraft/sounds.json"),
            r#"{"music.game":{"sounds":[{"name":"music/game/calm1","stream":true}]},"ui.button.click":{"sounds":["random/click"]}}"#,
        )
        .unwrap();
        let pack = load_pack(&dir).unwrap();
        let music = &pack.sounds.events["music.game"][0];
        assert!(music.data.is_empty() && music.file.is_some(), "musique non gardée en mémoire");
        assert_eq!(music.bytes().unwrap().as_slice(), b"OggS-musique");
        let click = &pack.sounds.events["ui.button.click"][0];
        assert_eq!(click.data.as_slice(), b"OggS-clic");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
