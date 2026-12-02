//! Pack communautaire libre (`assets/community`) : textures et sons issus de VoxeLibre
//! (textures « Pixel Perfection » de XSSheep, CC BY-SA 4.0 ; sons sous licences libres
//! diverses, voir `assets/community/ATTRIBUTION.md`).
//!
//! Deux rôles :
//! - **construction** (outil `ferrocube-pack`) : applique la table de correspondance explicite
//!   `data/voxelibre_map.json` (noms VoxeLibre -> noms vanilla 1.16.5), vérifie tailles et
//!   formats, écrit un pack à la disposition vanilla (`assets/minecraft/{textures,sounds}`,
//!   `sounds.json`) et l'attribution ;
//! - **chargement** : superposition des couches `pack importé > pack communautaire > pack
//!   original généré` ([`merge_missing`], [`locate`]).
//!
//! Aucun code du dépôt source n'est exécuté : seuls des PNG, des OGG et des textes de
//! licence sont lus, avec des bornes de taille.
use crate::import::decode_png;
use crate::RawPack;
use image::RgbaImage;
use rustc_hash::FxHashMap;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Table de correspondance embarquée (relue par l'outil et les tests).
pub const MAP_JSON: &str = include_str!("../data/voxelibre_map.json");

/// Taille maximale d'un fichier source lu (PNG ou OGG).
const MAX_SRC: u64 = 8 << 20;
/// Nombre maximal de fichiers parcourus dans le dépôt source.
const MAX_WALK: usize = 50_000;

// ------------------------------------------------------------------------------ table

/// Entrée de texture : nom de fichier source (sans `.png`) ou objet détaillé.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum TexEntry {
    Src(String),
    Full(TexSpec),
}

#[derive(Clone, Debug, Deserialize)]
pub struct TexSpec {
    pub src: String,
    /// Transformation : "grayscale" (texture teintée par biome en vanilla), "none".
    #[serde(default)]
    pub op: Option<String>,
    /// Découpe [x, y, w, h] en pixels source.
    #[serde(default)]
    pub crop: Option<[u32; 4]>,
    /// Durée d'une image d'animation (ticks) pour le `.png.mcmeta` produit.
    #[serde(default)]
    pub frametime: Option<u32>,
    /// Décalage cyclique des images d'une bande d'animation (ex. `fire_1` = `fire_0` décalé).
    #[serde(default)]
    pub frame_offset: Option<u32>,
}

impl TexEntry {
    pub fn spec(&self) -> TexSpec {
        match self {
            TexEntry::Src(s) => TexSpec { src: s.clone(), op: None, crop: None, frametime: None, frame_offset: None },
            TexEntry::Full(t) => t.clone(),
        }
    }
}

/// Variante sonore : nom de fichier source (sans `.ogg`) ou objet avec volume/hauteur.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum SoundEntry {
    Src(String),
    Full { src: String, volume: Option<f32>, pitch: Option<f32> },
}

impl SoundEntry {
    pub fn parts(&self) -> (&str, f32, f32) {
        match self {
            SoundEntry::Src(s) => (s, 1.0, 1.0),
            SoundEntry::Full { src, volume, pitch } => (src, volume.unwrap_or(1.0), pitch.unwrap_or(1.0)),
        }
    }
}

/// Règle de licence : motif de nom de fichier source (`*` = joker) -> auteur/licence.
#[derive(Clone, Debug, Deserialize)]
pub struct LicenseRule {
    pub pattern: String,
    pub author: String,
    pub license: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PackMap {
    /// Nom vanilla de texture ("block/stone") -> source.
    pub textures: BTreeMap<String, TexEntry>,
    /// Évènement sonore vanilla ("block.stone.break") -> variantes.
    pub sounds: BTreeMap<String, Vec<SoundEntry>>,
    /// Règles de licence des sons (la première qui correspond s'applique).
    pub sound_licenses: Vec<LicenseRule>,
    /// Règles de licence des textures (défaut : Pixel Perfection, CC BY-SA 4.0).
    #[serde(default)]
    pub texture_licenses: Vec<LicenseRule>,
}

/// Lit la table embarquée.
pub fn builtin_map() -> Result<PackMap, String> {
    serde_json::from_str(MAP_JSON).map_err(|e| format!("voxelibre_map.json invalide : {e}"))
}

/// Préfixes de noms vanilla introduits après 1.16.5 : refusés dans la table et à la sortie.
pub const POST_1165: &[&str] = &[
    "deepslate",
    "copper",
    "amethyst",
    "cherry",
    "mangrove",
    "bamboo_block",
    "bamboo_planks",
    "bamboo_mosaic",
    "sculk",
    "calcite",
    "tuff",
    "dripstone",
    "azalea",
    "moss_block",
    "moss_carpet",
    "glow_",
    "axolotl",
    "goat",
    "raw_iron",
    "raw_gold",
    "raw_copper",
    "spyglass",
    "bundle",
    "candle",
    "lightning_rod",
    "mud",
    "frog",
    "tadpole",
    "allay",
    "warden",
    "echo_shard",
    "recovery_compass",
    "suspicious_sand",
    "suspicious_gravel",
    "sniffer",
    "camel",
    "decorated_pot",
    "pottery",
    "armor_trim",
    "smithing_template",
    "trial_",
    "breeze",
    "armadillo",
    "crafter",
    "lush",
    "spore_blossom",
    "hanging_roots",
    "rooted_dirt",
    "powder_snow",
    "big_dripleaf",
    "small_dripleaf",
    "cave_vines",
    "glow_berries",
    "hanging_sign",
    "chiseled_bookshelf",
    "pale_",
    "creaking",
];

/// Vrai si le nom vanilla (texture ou évènement) désigne un contenu postérieur à 1.16.5.
pub fn is_post_1165(name: &str) -> bool {
    let n = name.rsplit(['/', '.']).next().unwrap_or(name);
    let full = name.replace(['/', '.'], "_");
    POST_1165.iter().any(|p| n.contains(p) || full.contains(p))
}

// ------------------------------------------------------------------------------ cibles

/// Textures que le jeu demande (atlas blocs/items après cuisson des modèles intégrés, puis
/// feuilles hors atlas), triées. Sert de dénominateur pour la couverture.
pub fn needed_textures() -> Vec<String> {
    let mut pack = RawPack::default();
    crate::fallback::fill_missing(&mut pack);
    let (atlas, _, _) = crate::model::bake_all(&mut pack);
    let mut v: Vec<String> = atlas.sprites.keys().cloned().chain(pack.textures.keys().cloned()).collect();
    v.sort();
    v.dedup();
    v
}

/// Évènements sonores 1.16.5 connus du jeu.
pub fn needed_sounds() -> Vec<String> {
    let mut v = crate::texgen::sfx::event_names();
    v.sort();
    v
}

/// Dimensions attendues d'une texture (celles du pack original, qui suit la disposition vanilla).
pub fn expected_dims(name: &str) -> (u32, u32) {
    crate::fallback::generate(name).img.dimensions()
}

/// Vérifie qu'une image de dimensions `got` est compatible avec la disposition attendue `exp` :
/// même largeur à un facteur entier près (1, 2, 4) et, pour une texture d'atlas animée, une
/// hauteur multiple de la largeur ; sinon même rapport largeur/hauteur.
pub fn dims_compatible(name: &str, got: (u32, u32), exp: (u32, u32)) -> bool {
    let (gw, gh) = got;
    let (ew, eh) = exp;
    if gw == 0 || gh == 0 || ew == 0 || eh == 0 {
        return false;
    }
    let atlas = name.starts_with("block/") || name.starts_with("item/");
    if atlas {
        // Sprite d'atlas : UV normalisées, largeur 16 à 4x l'attendue (les écoulements vanilla font
        // 32 px de large, 16 px suffisent) ; bandes d'animation verticales d'images carrées.
        let width_ok = gw >= 16 && (gw * 2 == ew || [1, 2, 4].iter().any(|k| gw == ew * k));
        width_ok && gh % gw == 0
    } else if ![1, 2, 4].iter().any(|k| gw == ew * k) {
        false
    } else {
        (gw as u64) * (eh as u64) == (gh as u64) * (ew as u64)
    }
}

// ------------------------------------------------------------------------------ construction

/// Index des fichiers du dépôt source : nom de base (sans extension) -> chemin.
#[derive(Default)]
pub struct SourceIndex {
    pub root: PathBuf,
    pub png: FxHashMap<String, PathBuf>,
    pub ogg: FxHashMap<String, PathBuf>,
}

impl SourceIndex {
    /// Parcourt `root` (sans suivre les liens, sans `.git`), borné à [`MAX_WALK`] fichiers.
    pub fn scan(root: &Path) -> Result<SourceIndex, String> {
        if !root.is_dir() {
            return Err(format!("{} : dossier introuvable", root.display()));
        }
        let mut idx = SourceIndex { root: root.to_path_buf(), ..Default::default() };
        let mut stack = vec![root.to_path_buf()];
        let mut seen = 0usize;
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                seen += 1;
                if seen > MAX_WALK {
                    return Err("dépôt source trop volumineux".into());
                }
                let Ok(ft) = e.file_type() else { continue };
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if ft.is_dir() {
                    if name != ".git" {
                        stack.push(p);
                    }
                } else if ft.is_file() {
                    if let Some(b) = name.strip_suffix(".png") {
                        idx.png.entry(b.to_string()).or_insert(p);
                    } else if let Some(b) = name.strip_suffix(".ogg") {
                        idx.ogg.entry(b.to_string()).or_insert(p);
                    }
                }
            }
        }
        Ok(idx)
    }

    fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.root).unwrap_or(p).to_string_lossy().replace('\\', "/")
    }
}

fn read_src(p: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::symlink_metadata(p).ok()?;
    if !meta.is_file() || meta.len() > MAX_SRC {
        return None;
    }
    std::fs::read(p).ok()
}

/// Niveaux de gris (luminance Rec. 601), alpha conservé : pour les textures teintées par le jeu
/// (herbe, feuillage, eau), qui sont grises en vanilla et colorées par la teinte de biome.
pub fn grayscale(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for p in out.pixels_mut() {
        let l = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).round().clamp(0.0, 255.0) as u8;
        *p = image::Rgba([l, l, l, p[3]]);
    }
    out
}

/// Décale cycliquement de `k` images une bande d'animation verticale (images carrées).
pub fn roll_frames(img: &RgbaImage, k: u32) -> RgbaImage {
    let w = img.width();
    let n = img.height().checked_div(w).unwrap_or(0);
    if n < 2 {
        return img.clone();
    }
    let mut out = img.clone();
    for f in 0..n {
        let src = (f + k) % n;
        let tile = image::imageops::crop_imm(img, 0, src * w, w, w).to_image();
        image::imageops::replace(&mut out, &tile, 0, (f * w) as i64);
    }
    out
}

/// Fichier produit et sa provenance (pour l'attribution).
#[derive(Clone, Debug)]
pub struct Produced {
    pub out: String,
    pub src: String,
    pub author: String,
    pub license: String,
    pub source_url: String,
}

#[derive(Debug, Default)]
pub struct BuildReport {
    pub textures_written: Vec<String>,
    pub sound_events_written: Vec<String>,
    pub sound_files_written: usize,
    /// Entrées rejetées : (nom vanilla, raison).
    pub rejected: Vec<(String, String)>,
    pub files: Vec<Produced>,
    pub bytes: u64,
}

fn glob_match(pat: &str, s: &str) -> bool {
    // Joker `*` uniquement (motifs de la table, pas de données externes).
    let parts: Vec<&str> = pat.split('*').collect();
    if parts.len() == 1 {
        return pat == s;
    }
    let mut rest = s;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(part) else { return false };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else {
            let Some(pos) = rest.find(part) else { return false };
            rest = &rest[pos + part.len()..];
        }
    }
    true
}

fn license_for<'a>(rules: &'a [LicenseRule], file: &str) -> Option<&'a LicenseRule> {
    rules.iter().find(|r| glob_match(&r.pattern, file))
}

const TEX_DEFAULT_AUTHOR: &str = "XSSheep (Pixel Perfection), contributeurs VoxeLibre";
const TEX_DEFAULT_LICENSE: &str = "CC BY-SA 4.0";
const TEX_DEFAULT_URL: &str = "https://www.planetminecraft.com/texture_pack/131pixel-perfection/";

/// Construit le pack dans `out` (créé ; les sous-dossiers `assets/minecraft/{textures,sounds}`
/// existants sont remplacés). Ne panique pas sur des fichiers sources invalides : ils sont
/// rejetés et listés dans le rapport.
pub fn build(index: &SourceIndex, map: &PackMap, out: &Path) -> Result<BuildReport, String> {
    let base = out.join("assets").join("minecraft");
    for sub in ["textures", "sounds"] {
        let d = base.join(sub);
        if d.exists() {
            std::fs::remove_dir_all(&d).map_err(|e| format!("{} : {e}", d.display()))?;
        }
    }
    let _ = std::fs::remove_file(base.join("sounds.json"));
    std::fs::create_dir_all(&base).map_err(|e| format!("{} : {e}", base.display()))?;
    let mut rep = BuildReport::default();

    // Textures.
    for (name, entry) in &map.textures {
        if is_post_1165(name) {
            rep.rejected.push((name.clone(), "contenu postérieur à 1.16.5".into()));
            continue;
        }
        let spec = entry.spec();
        let Some(path) = index.png.get(&spec.src) else {
            rep.rejected.push((name.clone(), format!("source {}.png absente", spec.src)));
            continue;
        };
        let Some(mut img) = read_src(path).as_deref().and_then(decode_png) else {
            rep.rejected.push((name.clone(), format!("{}.png illisible", spec.src)));
            continue;
        };
        if let Some([x, y, w, h]) = spec.crop {
            if x.saturating_add(w) > img.width() || y.saturating_add(h) > img.height() || w == 0 || h == 0 {
                rep.rejected.push((name.clone(), "découpe hors image".into()));
                continue;
            }
            img = image::imageops::crop_imm(&img, x, y, w, h).to_image();
        }
        if spec.op.as_deref() == Some("grayscale") {
            img = grayscale(&img);
        }
        if let Some(k) = spec.frame_offset {
            img = roll_frames(&img, k);
        }
        let exp = expected_dims(name);
        if !dims_compatible(name, img.dimensions(), exp) {
            rep.rejected.push((name.clone(), format!("dimensions {:?} incompatibles avec {:?}", img.dimensions(), exp)));
            continue;
        }
        let dst = base.join("textures").join(format!("{name}.png"));
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        img.save_with_format(&dst, image::ImageFormat::Png).map_err(|e| format!("{} : {e}", dst.display()))?;
        rep.bytes += std::fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
        let animated = (name.starts_with("block/") || name.starts_with("item/")) && img.height() > img.width();
        if animated {
            let ft = spec.frametime.unwrap_or(2).clamp(1, 100);
            let meta = format!("{{\"animation\":{{\"frametime\":{ft}}}}}\n");
            std::fs::write(base.join("textures").join(format!("{name}.png.mcmeta")), meta).map_err(|e| e.to_string())?;
        }
        let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let lic = license_for(&map.texture_licenses, &file);
        rep.files.push(Produced {
            out: format!("assets/minecraft/textures/{name}.png"),
            src: index.rel(path),
            author: lic.map(|l| l.author.clone()).unwrap_or_else(|| TEX_DEFAULT_AUTHOR.into()),
            license: lic.map(|l| l.license.clone()).unwrap_or_else(|| TEX_DEFAULT_LICENSE.into()),
            source_url: lic.map(|l| l.source.clone()).unwrap_or_else(|| TEX_DEFAULT_URL.into()),
        });
        rep.textures_written.push(name.clone());
    }

    // Sons : un fichier source n'est copié qu'une fois ; son chemin de sortie suit le premier
    // évènement qui l'utilise (`sounds/<évènement en dossiers><n>.ogg`).
    let mut copied: FxHashMap<String, String> = FxHashMap::default();
    let mut json = serde_json::Map::new();
    for (event, variants) in &map.sounds {
        if is_post_1165(event) {
            rep.rejected.push((event.clone(), "évènement postérieur à 1.16.5".into()));
            continue;
        }
        let mut list = Vec::new();
        for (i, v) in variants.iter().enumerate() {
            let (src, volume, pitch) = v.parts();
            let Some(path) = index.ogg.get(src) else {
                rep.rejected.push((event.clone(), format!("source {src}.ogg absente")));
                continue;
            };
            let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let Some(lic) = license_for(&map.sound_licenses, &file) else {
                rep.rejected.push((event.clone(), format!("{file} : licence inconnue")));
                continue;
            };
            if !is_free_license(&lic.license) {
                rep.rejected.push((event.clone(), format!("{file} : licence {} exclue", lic.license)));
                continue;
            }
            let rel = match copied.get(src) {
                Some(r) => r.clone(),
                None => {
                    let Some(data) = read_src(path).filter(|d| d.starts_with(b"OggS")) else {
                        rep.rejected.push((event.clone(), format!("{file} : pas un OGG")));
                        continue;
                    };
                    let rel = format!("{}{}", event.replace('.', "/"), i + 1);
                    let dst = base.join("sounds").join(format!("{rel}.ogg"));
                    if let Some(parent) = dst.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    std::fs::write(&dst, &data).map_err(|e| format!("{} : {e}", dst.display()))?;
                    rep.bytes += data.len() as u64;
                    rep.sound_files_written += 1;
                    rep.files.push(Produced {
                        out: format!("assets/minecraft/sounds/{rel}.ogg"),
                        src: index.rel(path),
                        author: lic.author.clone(),
                        license: lic.license.clone(),
                        source_url: lic.source.clone(),
                    });
                    copied.insert(src.to_string(), rel.clone());
                    rel
                }
            };
            let mut o = serde_json::Map::new();
            o.insert("name".into(), rel.into());
            if (volume - 1.0).abs() > 1e-3 {
                o.insert("volume".into(), serde_json::json!(volume));
            }
            if (pitch - 1.0).abs() > 1e-3 {
                o.insert("pitch".into(), serde_json::json!(pitch));
            }
            list.push(serde_json::Value::Object(o));
        }
        if !list.is_empty() {
            json.insert(event.clone(), serde_json::json!({ "sounds": list }));
            rep.sound_events_written.push(event.clone());
        }
    }
    let sj = serde_json::to_string_pretty(&serde_json::Value::Object(json)).map_err(|e| e.to_string())?;
    std::fs::write(base.join("sounds.json"), sj).map_err(|e| e.to_string())?;
    std::fs::write(out.join("ATTRIBUTION.md"), attribution(&rep)).map_err(|e| e.to_string())?;
    Ok(rep)
}

/// Licences libres acceptées pour la redistribution dans le pack (copyleft de code exclu).
pub fn is_free_license(l: &str) -> bool {
    let l = l.to_ascii_uppercase();
    !(l.contains("GPL")) && (l.starts_with("CC") || l == "MIT")
}

/// Texte `ATTRIBUTION.md` : licences, auteurs, correspondance fichier source -> fichier produit.
pub fn attribution(rep: &BuildReport) -> String {
    let mut s = String::new();
    s.push_str(
        "# Pack communautaire Ferrocube — attribution\n\n\
         Ressources libres reprises du jeu VoxeLibre (ex-MineClone2), dépôt\n\
         <https://git.minetest.land/VoxeLibre/VoxeLibre>, commit `4492ce6ff8d856daa4567abe2ea689f4e7a39842`\n\
         (2026-09-15), renommées à la disposition d'un pack de ressources 1.16.5 par l'outil\n\
         `ferrocube-pack` (table `crates/voxel-assets/data/voxelibre_map.json`).\n\n\
         ## Licences\n\n\
         - Textures : basées sur le pack « Pixel Perfection » de **XSSheep**, modifiées par les\n\
           contributeurs de VoxeLibre — **CC BY-SA 4.0** (<https://creativecommons.org/licenses/by-sa/4.0/>),\n\
           voir `LEGAL.md` de VoxeLibre. Certaines textures sont réduites en niveaux de gris\n\
           (teinte de biome appliquée par le jeu) : ce sont des adaptations, sous la même licence.\n\
         - Sons : licence propre à chaque fichier (colonne « Licence »), relevée dans le README /\n\
           LICENSE-media / attributions du mod VoxeLibre d'origine (copies dans `credits/`).\n\
           Défaut de VoxeLibre pour les médias sans mention : CC BY-SA 3.0\n\
           (<https://creativecommons.org/licenses/by-sa/3.0/>).\n\
         - Licences citées : CC BY-SA 4.0, CC BY-SA 3.0, CC BY 3.0, CC BY 4.0, CC0 1.0, MIT\n\
           (textes : `licenses/`). Ce pack, en tant qu'œuvre dérivée, est distribué sous CC BY-SA 4.0\n\
           pour les textures et sous la licence de chaque son pour les sons.\n\
         - Aucun fichier Mojang. Aucune GUI ni police reprise (dispositions différentes).\n\n\
         ## Fichiers\n\n| Fichier produit | Source VoxeLibre | Auteur(s) | Licence | Origine |\n|---|---|---|---|---|\n",
    );
    let mut files = rep.files.clone();
    files.sort_by(|a, b| a.out.cmp(&b.out));
    for f in &files {
        let _ = writeln!(s, "| `{}` | `{}` | {} | {} | {} |", f.out, f.src, f.author, f.license, f.source_url);
    }
    s
}

// ------------------------------------------------------------------------------ chargement

/// Superpose `lower` sous `upper` : chaque texture, animation (`.mcmeta` avec sa texture) et
/// évènement sonore absent de `upper` est pris dans `lower`. Les modèles/blockstates et la
/// langue ne sont pas fusionnés (le pack communautaire n'en contient pas).
pub fn merge_missing(upper: &mut RawPack, lower: RawPack) {
    let RawPack { textures, mut mcmeta, sounds, .. } = lower;
    for (name, img) in textures {
        if upper.textures.contains_key(&name) {
            continue;
        }
        if let Some(m) = mcmeta.remove(&name) {
            upper.mcmeta.insert(name.clone(), m);
        }
        upper.textures.insert(name, img);
    }
    for (event, v) in sounds.events {
        if upper.sounds.events.get(&event).is_none_or(|x| x.is_empty()) {
            upper.sounds.events.insert(event, v);
        }
    }
}

/// Variable d'environnement donnant le dossier du pack communautaire (`off` pour le désactiver).
pub const ENV_VAR: &str = "FERROCUBE_COMMUNITY_PACK";

/// Cherche le pack communautaire : chemin explicite, variable [`ENV_VAR`], `assets/community`
/// à côté de l'exécutable (et deux niveaux au-dessus, cas `target/<profil>/`), dans le dossier
/// de jeu, puis dans le dépôt de compilation. Un dossier n'est retenu que s'il contient
/// `assets/minecraft`.
pub fn locate(explicit: Option<&Path>, game_dir: Option<&Path>) -> Option<PathBuf> {
    let valid = |p: &Path| p.join("assets").join("minecraft").is_dir();
    if let Some(p) = explicit {
        return valid(p).then(|| p.to_path_buf());
    }
    if let Some(v) = std::env::var_os(ENV_VAR) {
        if v == "off" || v.is_empty() {
            return None;
        }
        let p = PathBuf::from(v);
        return valid(&p).then_some(p);
    }
    let mut cands = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        cands.push(dir.join("assets").join("community"));
        if let Some(up) = dir.parent().and_then(Path::parent) {
            cands.push(up.join("assets").join("community"));
        }
    }
    if let Some(g) = game_dir {
        cands.push(g.join("community"));
    }
    cands.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("assets").join("community"));
    cands.into_iter().find(|p| valid(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SoundVariant;
    use std::sync::Arc;

    fn repo_pack() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/community")
    }

    #[test]
    fn table_valide_et_sans_contenu_recent() {
        let map = builtin_map().unwrap();
        for n in map.textures.keys().chain(map.sounds.keys()) {
            assert!(!is_post_1165(n), "{n} postérieur à 1.16.5");
        }
        let needed_t = needed_textures();
        let needed_s = needed_sounds();
        for n in map.textures.keys() {
            assert!(needed_t.binary_search(n).is_ok(), "texture {n} inconnue du jeu");
        }
        for n in map.sounds.keys() {
            assert!(needed_s.binary_search(n).is_ok(), "évènement {n} inconnu en 1.16.5");
        }
        assert!(is_post_1165("block/deepslate_tiles") && is_post_1165("item/copper_ingot") && is_post_1165("block.amethyst_block.hit"));
        assert!(!is_post_1165("block/stone") && !is_post_1165("entity.zombie.ambient") && !is_post_1165("item/iron_ingot"));
    }

    #[test]
    fn dimensions() {
        assert!(dims_compatible("block/stone", (16, 16), (16, 16)));
        assert!(dims_compatible("block/fire_0", (16, 512), (16, 512)));
        assert!(dims_compatible("block/fire_0", (16, 128), (16, 512)));
        assert!(!dims_compatible("block/stone", (16, 24), (16, 16)));
        assert!(!dims_compatible("item/apple", (24, 24), (16, 16)));
        assert!(dims_compatible("block/water_flow", (16, 512), (32, 1024)));
        assert!(!dims_compatible("block/stone", (8, 8), (16, 16)));
        assert!(dims_compatible("entity/zombie/zombie", (128, 128), (64, 64)));
        assert!(!dims_compatible("entity/zombie/zombie", (64, 32), (64, 64)));
        assert!(glob_match("mobs_mc_chicken_*", "mobs_mc_chicken_hurt.ogg"));
        assert!(glob_match("default_*_footstep.*.ogg", "default_wood_footstep.2.ogg"));
        assert!(!glob_match("mobs_mc_cow.ogg", "mobs_mc_cow_hurt.ogg"));
        assert!(is_free_license("CC0") && is_free_license("CC BY-SA 3.0") && !is_free_license("LGPL 2.1"));
    }

    fn img(c: u8) -> RgbaImage {
        RgbaImage::from_pixel(16, 16, image::Rgba([c, c, c, 255]))
    }

    #[test]
    fn superposition_des_couches() {
        let snd = |b: u8| vec![SoundVariant { data: Arc::new(vec![b]), volume: 1.0, pitch: 1.0, weight: 1, file: None }];
        let mut user = RawPack::default();
        user.textures.insert("block/stone".into(), img(1));
        user.sounds.events.insert("block.stone.break".into(), snd(1));
        let mut community = RawPack::default();
        community.textures.insert("block/stone".into(), img(2));
        community.textures.insert("block/fire_0".into(), img(2));
        community.mcmeta.insert("block/fire_0".into(), "{\"animation\":{}}".into());
        community.mcmeta.insert("block/stone".into(), "{\"animation\":{}}".into());
        community.sounds.events.insert("block.stone.break".into(), snd(2));
        community.sounds.events.insert("entity.zombie.ambient".into(), snd(2));
        merge_missing(&mut user, community);
        // Couche supérieure prioritaire, y compris son absence d'animation.
        assert_eq!(user.textures["block/stone"].get_pixel(0, 0)[0], 1);
        assert!(!user.mcmeta.contains_key("block/stone"));
        assert_eq!(user.sounds.variants("block.stone.break")[0].data[0], 1);
        // Absent en haut : pris dans la couche inférieure avec son animation.
        assert_eq!(user.textures["block/fire_0"].get_pixel(0, 0)[0], 2);
        assert!(user.mcmeta.contains_key("block/fire_0"));
        assert_eq!(user.sounds.variants("entity.zombie.ambient")[0].data[0], 2);
        // Absent des deux : le pack original complète.
        crate::fallback::fill_missing(&mut user);
        assert!(user.textures.contains_key("gui/widgets"));
        assert!(!user.sounds.variants("entity.cow.ambient").is_empty());
    }

    #[test]
    fn construction_synthetique() {
        let dir = std::env::temp_dir().join(format!("ferrocube-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        std::fs::create_dir_all(src.join("textures")).unwrap();
        std::fs::create_dir_all(src.join("sounds")).unwrap();
        img(100).save(src.join("textures/default_stone.png")).unwrap();
        RgbaImage::from_pixel(16, 20, image::Rgba([0, 0, 0, 255])).save(src.join("textures/bad.png")).unwrap();
        std::fs::write(src.join("sounds/dig.ogg"), b"OggS....").unwrap();
        std::fs::write(src.join("sounds/gpl.ogg"), b"OggS....").unwrap();
        let map: PackMap = serde_json::from_str(
            r#"{"textures":{"block/stone":"default_stone","block/dirt":"bad","block/gravel":"absent"},
                "sounds":{"block.stone.break":["dig",{"src":"dig","pitch":0.8}],"block.stone.hit":["gpl"]},
                "sound_licenses":[{"pattern":"gpl.ogg","author":"x","license":"GPL 3"},{"pattern":"*","author":"y","license":"CC0"}]}"#,
        )
        .unwrap();
        let idx = SourceIndex::scan(&src).unwrap();
        let out = dir.join("out");
        let rep = build(&idx, &map, &out).unwrap();
        assert_eq!(rep.textures_written, vec!["block/stone".to_string()]);
        assert_eq!(rep.sound_events_written, vec!["block.stone.break".to_string()]);
        assert_eq!(rep.sound_files_written, 1);
        assert_eq!(rep.rejected.len(), 3, "{:?}", rep.rejected);
        let pack = crate::import::load_pack(&out).unwrap();
        assert_eq!(pack.textures["block/stone"].get_pixel(0, 0)[0], 100);
        let v = pack.sounds.variants("block.stone.break");
        assert_eq!(v.len(), 2);
        assert!((v[1].pitch - 0.8).abs() < 1e-6);
        assert!(std::fs::read_to_string(out.join("ATTRIBUTION.md")).unwrap().contains("sounds/block/stone/break1.ogg"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Pack généré dans le dépôt : chaque OGG se décode (lewton, décodeur Vorbis de rodio),
    /// durée et niveau plausibles ; chaque texture respecte la disposition attendue.
    #[test]
    fn pack_du_depot_decodable() {
        let root = repo_pack();
        if !root.join("assets/minecraft").is_dir() {
            eprintln!("pack communautaire absent : test ignoré");
            return;
        }
        let pack = crate::import::load_pack(&root).unwrap();
        for (name, img) in &pack.textures {
            assert!(!is_post_1165(name), "{name}");
            assert!(dims_compatible(name, img.dimensions(), expected_dims(name)), "{name} {:?}", img.dimensions());
        }
        let mut n = 0;
        for (event, vars) in &pack.sounds.events {
            assert!(!is_post_1165(event), "{event}");
            for v in vars {
                let (secs, peak) = decode_ogg(&v.data).unwrap_or_else(|e| panic!("{event} : {e}"));
                assert!(secs > 0.02 && secs < 30.0, "{event} durée {secs:.2}s");
                assert!(peak > 0.01, "{event} silencieux (crête {peak})");
                n += 1;
            }
        }
        assert!(n > 100, "{n} variantes décodées");
    }

    /// Décode un OGG Vorbis complet ; renvoie (durée en s, crête normalisée).
    pub(super) fn decode_ogg(data: &[u8]) -> Result<(f32, f32), String> {
        use rodio::Source;
        let dec = rodio::Decoder::new_vorbis(std::io::Cursor::new(data.to_vec())).map_err(|e| e.to_string())?;
        let rate = dec.sample_rate() as f32;
        let ch = dec.channels().max(1) as f32;
        let (mut count, mut peak) = (0u64, 0f32);
        for s in dec.convert_samples::<f32>() {
            count += 1;
            peak = peak.max(s.abs());
        }
        Ok((count as f32 / ch / rate, peak))
    }
}
