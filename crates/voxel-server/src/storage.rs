//! Persistance (ADR-005) : `level.json`, régions `region/r.X.Z.fcr`, `playerdata/<nom>.json`.
//!
//! Écritures atomiques : fichier temporaire + `fsync` + renommage, l'ancienne version est
//! conservée en `.bak`. Les régions sont réécrites entièrement (format compact, atomique).
//!
//! Format de région `FCRG` v1 : en-tête `b"FCRG"`, `u32` version, puis 1024 entrées
//! `(offset u32, longueur u32, crc32 u32)` (index = (x & 31) + (z & 31) * 32), puis les données :
//! `lz4_flex::compress_prepend_size(Chunk::encode())` (entrée v1), ou entrée v2 avec entités :
//! `b"FCE2"`, `u32` longueur du bloc chunk v1, bloc chunk v1, puis
//! `lz4_flex::compress_prepend_size(JSON voxel_game::entity::ChunkEntities)`. Une entrée v1 commence
//! par la taille décompressée (< 8 Mio), jamais par `FCE2` : les anciennes sauvegardes restent lisibles.
use crate::ServerError;
use parking_lot_free::Mutex;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Difficulty, Dimension, GameMode};
use voxel_game::player::PlayerSave;
use voxel_game::GameRules;

/// Alias local : `std::sync::Mutex` avec récupération en cas d'empoisonnement.
mod parking_lot_free {
    pub struct Mutex<T>(std::sync::Mutex<T>);
    impl<T> Mutex<T> {
        pub fn new(v: T) -> Self {
            Self(std::sync::Mutex::new(v))
        }
        pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
            self.0.lock().unwrap_or_else(|e| e.into_inner())
        }
    }
}

pub const LEVEL_FORMAT_VERSION: u32 = 1;
const REGION_MAGIC: &[u8; 4] = b"FCRG";
const REGION_VERSION: u32 = 1;
const HEADER_LEN: usize = 8 + 1024 * 12;
/// Taille maximale d'un chunk décompressé accepté.
const MAX_CHUNK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("E/S : {0}")]
    Io(#[from] std::io::Error),
    #[error("données corrompues : {0}")]
    Corrupt(String),
}

/// Métadonnées du monde (`level.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LevelData {
    pub format_version: u32,
    /// DataVersion vanilla de référence (1.16.5 = 2586), pour un futur import/export Anvil.
    pub data_version: i32,
    pub game_version: String,
    pub name: String,
    pub seed: i64,
    pub game_mode: GameMode,
    pub difficulty: Difficulty,
    pub hardcore: bool,
    pub allow_cheats: bool,
    pub world_age: u64,
    pub day_time: u64,
    pub spawn: [i32; 3],
    /// Le point d'apparition a été calculé par le générateur.
    pub spawn_set: bool,
    pub raining: bool,
    pub thundering: bool,
    pub rain_time: i32,
    pub thunder_time: i32,
    pub rules: GameRules,
    /// Dernière partie (millisecondes Unix).
    pub last_played: u64,
    pub registry_hash: u64,
}

impl Default for LevelData {
    fn default() -> Self {
        Self {
            format_version: LEVEL_FORMAT_VERSION,
            data_version: voxel_core::DATA_VERSION,
            game_version: voxel_core::GAME_VERSION.to_string(),
            name: "World".into(),
            seed: 0,
            game_mode: GameMode::Survival,
            difficulty: Difficulty::Normal,
            hardcore: false,
            allow_cheats: false,
            world_age: 0,
            day_time: 0,
            spawn: [0, 64, 0],
            spawn_set: false,
            raining: false,
            thundering: false,
            rain_time: 0,
            thunder_time: 0,
            rules: GameRules::default(),
            last_played: 0,
            registry_hash: registry().hash(),
        }
    }
}

impl LevelData {
    pub fn spawn_pos(&self) -> BlockPos {
        BlockPos::new(self.spawn[0], self.spawn[1], self.spawn[2])
    }
}

pub fn now_millis() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn tmp_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

fn bak_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

/// Écriture atomique : temp + fsync + (ancien -> .bak) + renommage.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), StorageError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = tmp_path(path);
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    if path.exists() {
        let bak = bak_path(path);
        let _ = fs::remove_file(&bak);
        fs::rename(path, &bak)?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Lit un fichier, ou sa sauvegarde `.bak` si le principal est absent.
fn read_with_backup(path: &Path) -> Result<Option<(Vec<u8>, bool)>, StorageError> {
    match fs::read(path) {
        Ok(d) => Ok(Some((d, false))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match fs::read(bak_path(path)) {
            Ok(d) => Ok(Some((d, true))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        },
        Err(e) => Err(e.into()),
    }
}

/// Lit `level.json` (repli sur `.bak` si illisible).
pub fn read_level(dir: &Path) -> Result<Option<LevelData>, StorageError> {
    let path = dir.join("level.json");
    let Some((data, _)) = read_with_backup(&path)? else { return Ok(None) };
    match serde_json::from_slice::<LevelData>(&data) {
        Ok(l) => Ok(Some(l)),
        Err(e) => {
            log::error!("level.json illisible ({e}) : tentative avec level.json.bak");
            let bak = fs::read(bak_path(&path)).map_err(|_| StorageError::Corrupt(format!("level.json : {e}")))?;
            serde_json::from_slice(&bak).map(Some).map_err(|e2| StorageError::Corrupt(format!("level.json et .bak : {e2}")))
        }
    }
}

pub fn write_level(dir: &Path, level: &LevelData) -> Result<(), StorageError> {
    let data = serde_json::to_vec_pretty(level).map_err(|e| StorageError::Corrupt(e.to_string()))?;
    write_atomic(&dir.join("level.json"), &data)
}

/// Nom de joueur valide (3..16, [A-Za-z0-9_]) : seule source autorisée pour un nom de fichier.
pub fn valid_username(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn player_path(dir: &Path, name: &str) -> Result<PathBuf, StorageError> {
    if !valid_username(name) {
        return Err(StorageError::Corrupt(format!("nom de joueur invalide pour un fichier : {name:?}")));
    }
    Ok(dir.join("playerdata").join(format!("{}.json", name.to_ascii_lowercase())))
}

pub fn read_player(dir: &Path, name: &str) -> Result<Option<PlayerSave>, StorageError> {
    let path = player_path(dir, name)?;
    let Some((data, _)) = read_with_backup(&path)? else { return Ok(None) };
    match serde_json::from_slice(&data) {
        Ok(p) => Ok(Some(p)),
        Err(e) => {
            log::error!("données du joueur {name} illisibles ({e}) : essai du .bak");
            match fs::read(bak_path(&path)).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
                Some(p) => Ok(Some(p)),
                None => Err(StorageError::Corrupt(format!("playerdata/{name} : {e}"))),
            }
        }
    }
}

pub fn write_player(dir: &Path, name: &str, save: &PlayerSave) -> Result<(), StorageError> {
    let path = player_path(dir, name)?;
    let data = serde_json::to_vec_pretty(save).map_err(|e| StorageError::Corrupt(e.to_string()))?;
    write_atomic(&path, &data)
}

// ------------------------------------------------------------------ CRC32

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
            }
            *e = c;
        }
        t
    });
    let mut c = !0u32;
    for &b in data {
        c = t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

// ------------------------------------------------------------------ régions

pub fn dimension_dir(world: &Path, dim: Dimension) -> PathBuf {
    match dim {
        Dimension::Overworld => world.to_path_buf(),
        d => world.join(d.dir_name()),
    }
}

fn region_index(pos: ChunkPos) -> usize {
    (pos.x.rem_euclid(32) + pos.z.rem_euclid(32) * 32) as usize
}

/// Contenu brut d'un fichier de région.
struct RegionFile {
    entries: Vec<Option<Vec<u8>>>,
}

impl RegionFile {
    fn empty() -> Self {
        Self { entries: vec![None; 1024] }
    }
    fn parse(data: &[u8]) -> Result<Self, StorageError> {
        if data.len() < HEADER_LEN || &data[..4] != REGION_MAGIC {
            return Err(StorageError::Corrupt("en-tête de région".into()));
        }
        let ver = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if ver != REGION_VERSION {
            return Err(StorageError::Corrupt(format!("version de région {ver}")));
        }
        let mut r = Self::empty();
        for (i, entry) in r.entries.iter_mut().enumerate().take(1024) {
            let h = 8 + i * 12;
            let off = u32::from_le_bytes(data[h..h + 4].try_into().unwrap()) as usize;
            let len = u32::from_le_bytes(data[h + 4..h + 8].try_into().unwrap()) as usize;
            if len == 0 {
                continue;
            }
            // Les entrées individuellement invalides sont ignorées (chunk régénéré).
            if off < HEADER_LEN || off.checked_add(len).map(|e| e > data.len()).unwrap_or(true) {
                log::error!("région : entrée {i} hors limites (ignorée)");
                continue;
            }
            *entry = Some(data[off..off + len].to_vec());
        }
        Ok(r)
    }
    fn serialize(&self) -> Vec<u8> {
        let total: usize = self.entries.iter().flatten().map(|e| e.len()).sum();
        let mut out = Vec::with_capacity(HEADER_LEN + total);
        out.extend_from_slice(REGION_MAGIC);
        out.extend_from_slice(&REGION_VERSION.to_le_bytes());
        out.resize(HEADER_LEN, 0);
        for (i, e) in self.entries.iter().enumerate() {
            if let Some(d) = e {
                let off = out.len() as u32;
                let h = 8 + i * 12;
                out[h..h + 4].copy_from_slice(&off.to_le_bytes());
                out[h + 4..h + 8].copy_from_slice(&(d.len() as u32).to_le_bytes());
                out[h + 8..h + 12].copy_from_slice(&crc32(d).to_le_bytes());
                out.extend_from_slice(d);
            }
        }
        out
    }
    /// Lit l'entrée `i` d'un fichier sans tout charger (vérifie le CRC).
    fn read_entry(path: &Path, i: usize) -> Result<Option<Vec<u8>>, StorageError> {
        use std::io::{Seek, SeekFrom};
        let mut f = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let file_len = f.metadata()?.len() as usize;
        let mut head = [0u8; 8];
        f.read_exact(&mut head).map_err(|_| StorageError::Corrupt("en-tête de région tronqué".into()))?;
        if &head[..4] != REGION_MAGIC || u32::from_le_bytes(head[4..8].try_into().unwrap()) != REGION_VERSION {
            return Err(StorageError::Corrupt("en-tête de région".into()));
        }
        f.seek(SeekFrom::Start((8 + i * 12) as u64))?;
        let mut e = [0u8; 12];
        f.read_exact(&mut e).map_err(|_| StorageError::Corrupt("index de région tronqué".into()))?;
        let off = u32::from_le_bytes(e[0..4].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(e[4..8].try_into().unwrap()) as usize;
        let crc = u32::from_le_bytes(e[8..12].try_into().unwrap());
        if len == 0 {
            return Ok(None);
        }
        if off < HEADER_LEN || len > MAX_CHUNK_BYTES || off + len > file_len {
            return Err(StorageError::Corrupt(format!("entrée de chunk hors limites ({off}+{len} > {file_len})")));
        }
        f.seek(SeekFrom::Start(off as u64))?;
        let mut d = vec![0u8; len];
        f.read_exact(&mut d)?;
        if crc32(&d) != crc {
            return Err(StorageError::Corrupt("somme de contrôle de chunk".into()));
        }
        Ok(Some(d))
    }
}

const ENTRY_V2_MAGIC: &[u8; 4] = b"FCE2";

/// Chunk en attente d'écriture et ses entités (JSON), `None` = aucune.
type Pending = (Arc<Chunk>, Option<Arc<Vec<u8>>>);

/// Sépare une entrée de région en (bloc chunk, entités JSON éventuelles).
fn split_entry(blob: &[u8]) -> Result<(&[u8], Option<Vec<u8>>), StorageError> {
    if blob.len() < 8 || &blob[..4] != ENTRY_V2_MAGIC {
        return Ok((blob, None));
    }
    let n = u32::from_le_bytes(blob[4..8].try_into().unwrap()) as usize;
    if n > blob.len() - 8 {
        return Err(StorageError::Corrupt("entrée v2 tronquée".into()));
    }
    let (chunk, rest) = blob[8..].split_at(n);
    if rest.len() < 4 {
        return Ok((chunk, None));
    }
    let declared = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
    if declared > MAX_CHUNK_BYTES {
        return Err(StorageError::Corrupt(format!("entités : taille déclarée {declared}")));
    }
    let ents = lz4_flex::decompress_size_prepended(rest).map_err(|e| StorageError::Corrupt(format!("entités lz4 : {e}")))?;
    Ok((chunk, Some(ents)))
}

/// Encode une entrée de région (v1 sans entités, v2 avec).
fn encode_entry(c: &Chunk, entities: Option<&[u8]>) -> Vec<u8> {
    let chunk = encode_chunk(c);
    match entities {
        None => chunk,
        Some(e) => {
            let ents = lz4_flex::compress_prepend_size(e);
            let mut out = Vec::with_capacity(8 + chunk.len() + ents.len());
            out.extend_from_slice(ENTRY_V2_MAGIC);
            out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            out.extend_from_slice(&chunk);
            out.extend_from_slice(&ents);
            out
        }
    }
}

fn decode_chunk(pos: ChunkPos, blob: &[u8]) -> Result<Chunk, StorageError> {
    if blob.len() < 4 {
        return Err(StorageError::Corrupt("chunk tronqué".into()));
    }
    let declared = u32::from_le_bytes(blob[..4].try_into().unwrap()) as usize;
    if declared > MAX_CHUNK_BYTES {
        return Err(StorageError::Corrupt(format!("taille déclarée {declared}")));
    }
    let raw = lz4_flex::decompress_size_prepended(blob).map_err(|e| StorageError::Corrupt(format!("lz4 : {e}")))?;
    let mut c = Chunk::decode(pos, &raw).map_err(|e| StorageError::Corrupt(format!("chunk {pos} : {e}")))?;
    c.dirty = false;
    Ok(c)
}

/// Encode un chunk pour la région / le réseau.
pub fn encode_chunk(c: &Chunk) -> Vec<u8> {
    lz4_flex::compress_prepend_size(&c.encode())
}

/// Magasin de régions d'une dimension (accès concurrent : générateurs + écrivain).
pub struct RegionStore {
    dir: PathBuf,
    /// Chunks en attente d'écriture (consultés en priorité par les lectures), avec leurs entités.
    pending: Mutex<FxHashMap<ChunkPos, Pending>>,
    /// Entités lues avec un chunk, en attente de réclamation par le serveur (`take_entities`).
    loaded_entities: Mutex<FxHashMap<ChunkPos, Vec<u8>>>,
    file_lock: Mutex<()>,
}

impl RegionStore {
    pub fn new(dim_dir: PathBuf) -> Self {
        Self {
            dir: dim_dir.join("region"),
            pending: Mutex::new(FxHashMap::default()),
            loaded_entities: Mutex::new(FxHashMap::default()),
            file_lock: Mutex::new(()),
        }
    }
    fn region_path(&self, pos: ChunkPos) -> PathBuf {
        let (rx, rz) = pos.region();
        self.dir.join(format!("r.{rx}.{rz}.fcr"))
    }
    /// Charge un chunk sauvegardé. `Err(Corrupt)` : l'appelant régénère et journalise.
    pub fn load(&self, pos: ChunkPos) -> Result<Option<Chunk>, StorageError> {
        if let Some((c, ents)) = self.pending.lock().get(&pos) {
            let mut c = (**c).clone();
            c.dirty = false;
            self.set_loaded_entities(pos, ents.as_ref().map(|e| (**e).clone()));
            return Ok(Some(c));
        }
        let _g = self.file_lock.lock();
        match RegionFile::read_entry(&self.region_path(pos), region_index(pos))? {
            None => Ok(None),
            Some(blob) => {
                let (chunk, ents) = split_entry(&blob)?;
                let c = decode_chunk(pos, chunk)?;
                self.set_loaded_entities(pos, ents);
                Ok(Some(c))
            }
        }
    }
    fn set_loaded_entities(&self, pos: ChunkPos, ents: Option<Vec<u8>>) {
        let mut m = self.loaded_entities.lock();
        match ents {
            Some(e) => {
                m.insert(pos, e);
            }
            None => {
                m.remove(&pos);
            }
        }
    }
    /// Entités (JSON) lues avec le chunk `pos` lors de son dernier chargement.
    pub fn take_entities(&self, pos: ChunkPos) -> Option<Vec<u8>> {
        self.loaded_entities.lock().remove(&pos)
    }
    pub fn queue(&self, chunk: Arc<Chunk>) {
        let mut p = self.pending.lock();
        let ents = p.get(&chunk.pos).and_then(|(_, e)| e.clone());
        p.insert(chunk.pos, (chunk, ents));
    }
    /// Met en attente un chunk avec ses entités (`None` : aucune entité).
    pub fn queue_with_entities(&self, chunk: Arc<Chunk>, entities: Option<Vec<u8>>) {
        self.pending.lock().insert(chunk.pos, (chunk, entities.map(Arc::new)));
    }
    pub fn has_pending(&self) -> bool {
        !self.pending.lock().is_empty()
    }
    /// Écrit tous les chunks en attente (regroupés par région, écriture atomique).
    pub fn flush(&self) -> Result<usize, StorageError> {
        let batch: Vec<Pending> = self.pending.lock().values().cloned().collect();
        if batch.is_empty() {
            return Ok(0);
        }
        let mut by_region: FxHashMap<(i32, i32), Vec<Pending>> = FxHashMap::default();
        for c in &batch {
            by_region.entry(c.0.pos.region()).or_default().push(c.clone());
        }
        let mut written = 0;
        let mut first_err = None;
        for (_, chunks) in by_region {
            let path = self.region_path(chunks[0].0.pos);
            let encoded: Vec<(usize, Vec<u8>)> =
                chunks.iter().map(|(c, e)| (region_index(c.pos), encode_entry(c, e.as_ref().map(|v| v.as_slice())))).collect();
            let _g = self.file_lock.lock();
            let mut region = match fs::read(&path) {
                Ok(d) => RegionFile::parse(&d).unwrap_or_else(|e| {
                    // Région illisible : conservée à part pour analyse, on repart d'une région vide.
                    let quarantine = path.with_extension(format!("fcr.corrupt-{}", now_millis()));
                    log::error!("région {} corrompue ({e}) : déplacée vers {}", path.display(), quarantine.display());
                    let _ = fs::rename(&path, &quarantine);
                    RegionFile::empty()
                }),
                Err(_) => RegionFile::empty(),
            };
            for (i, d) in encoded {
                region.entries[i] = Some(d);
            }
            match write_atomic(&path, &region.serialize()) {
                Ok(()) => {
                    written += chunks.len();
                    let mut p = self.pending.lock();
                    for (c, _) in &chunks {
                        if p.get(&c.pos).map(|x| Arc::ptr_eq(&x.0, c)).unwrap_or(false) {
                            p.remove(&c.pos);
                        }
                    }
                }
                Err(e) => {
                    log::error!("écriture de {} impossible : {e}", path.display());
                    first_err.get_or_insert(e);
                }
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(written),
        }
    }
}

// ------------------------------------------------------------------ liste des mondes

/// Résumé d'un monde pour le menu solo.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSummary {
    /// Nom du dossier (identifiant à passer à `delete_world` / à joindre à `saves_dir`).
    pub folder: String,
    pub path: PathBuf,
    pub name: String,
    pub last_played: u64,
    pub game_mode: GameMode,
    pub hardcore: bool,
    pub allow_cheats: bool,
    pub seed: i64,
    pub version: String,
    /// Le monde est lisible (sinon `error` explique pourquoi).
    pub error: Option<String>,
}

/// Mondes présents dans `saves_dir`, du plus récent au plus ancien.
pub fn list_worlds(saves_dir: &Path) -> Vec<WorldSummary> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(saves_dir) else { return out };
    for e in rd.flatten() {
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let folder = e.file_name().to_string_lossy().to_string();
        if !path.join("level.json").exists() && !path.join("level.json.bak").exists() {
            continue;
        }
        match read_level(&path) {
            Ok(Some(l)) => out.push(WorldSummary {
                folder,
                path,
                name: l.name,
                last_played: l.last_played,
                game_mode: l.game_mode,
                hardcore: l.hardcore,
                allow_cheats: l.allow_cheats,
                seed: l.seed,
                version: l.game_version,
                error: None,
            }),
            Ok(None) => {}
            Err(err) => out.push(WorldSummary {
                folder: folder.clone(),
                path,
                name: folder,
                last_played: 0,
                game_mode: GameMode::Survival,
                hardcore: false,
                allow_cheats: false,
                seed: 0,
                version: String::new(),
                error: Some(err.to_string()),
            }),
        }
    }
    out.sort_by(|a, b| b.last_played.cmp(&a.last_played).then(a.folder.cmp(&b.folder)));
    out
}

/// Nom de dossier sûr (caractères limités, noms réservés Windows évités).
pub fn sanitize_folder_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == ' ' || c == '_' || c == '-' { c } else { '_' })
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string();
    s.truncate(32);
    let s2 = s.trim().to_string();
    let s = if s2.is_empty() || s2.chars().all(|c| c == '_') { "World".to_string() } else { s2 };
    let upper = s.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT")) && upper.len() == 4 && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        format!("{s}_")
    } else {
        s
    }
}

/// Le nom est un composant de chemin unique et inoffensif.
pub fn safe_component(folder: &str) -> bool {
    !folder.is_empty()
        && folder != "."
        && folder != ".."
        && !folder.contains(['/', '\\', ':', '\0'])
        && Path::new(folder).components().count() == 1
}

/// Supprime un monde (le dossier doit être un enfant direct de `saves_dir` contenant level.json).
pub fn delete_world(saves_dir: &Path, folder: &str) -> Result<(), ServerError> {
    if !safe_component(folder) {
        return Err(ServerError::InvalidName(folder.to_string()));
    }
    let path = saves_dir.join(folder);
    if !path.join("level.json").exists() && !path.join("level.json.bak").exists() {
        return Err(ServerError::NotAWorld(path.display().to_string()));
    }
    fs::remove_dir_all(&path).map_err(|e| ServerError::Io(e.to_string()))
}

/// Graine depuis un texte saisi (vanilla : nombre, sinon `String.hashCode`, vide = aléatoire).
pub fn seed_from_text(text: &str) -> Option<i64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(v) = t.parse::<i64>() {
        return Some(v);
    }
    let mut h: i32 = 0;
    for u in t.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(u as i32);
    }
    Some(h as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fc-storage-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn region_roundtrip_and_corruption() {
        let d = tmpdir("region");
        let store = RegionStore::new(d.clone());
        let mut c = Chunk::new(ChunkPos::new(-1, 33));
        c.set(1, 70, 2, registry().default_state("oak_planks"));
        store.queue(Arc::new(c.clone()));
        assert_eq!(store.load(ChunkPos::new(-1, 33)).unwrap().unwrap().get(1, 70, 2), c.get(1, 70, 2));
        assert_eq!(store.flush().unwrap(), 1);
        assert!(!store.has_pending());
        let back = store.load(ChunkPos::new(-1, 33)).unwrap().unwrap();
        assert_eq!(back.get(1, 70, 2), registry().default_state("oak_planks"));
        assert!(store.load(ChunkPos::new(0, 33)).unwrap().is_none());
        // Corruption d'un octet de données : CRC détecté, erreur propre.
        let path = d.join("region").join("r.-1.1.fcr");
        let mut data = fs::read(&path).unwrap();
        let n = data.len();
        data[n - 10] ^= 0xFF;
        fs::write(&path, &data).unwrap();
        assert!(matches!(store.load(ChunkPos::new(-1, 33)), Err(StorageError::Corrupt(_))));
        // En-tête détruit : erreur propre, puis la sauvegarde suivante met la région en quarantaine.
        fs::write(&path, b"garbage").unwrap();
        assert!(store.load(ChunkPos::new(-1, 33)).is_err());
        store.queue(Arc::new(Chunk::new(ChunkPos::new(-2, 33))));
        store.flush().unwrap();
        assert!(store.load(ChunkPos::new(-2, 33)).unwrap().is_some());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn names_and_paths_are_sanitized() {
        assert!(valid_username("Steve_42"));
        assert!(!valid_username("../etc"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("é_accent"));
        assert_eq!(sanitize_folder_name("../../Mon monde!"), "______Mon monde_");
        assert_eq!(sanitize_folder_name("CON"), "CON_");
        assert_eq!(sanitize_folder_name("   "), "World");
        assert!(!safe_component(".."));
        assert!(!safe_component("a/b"));
        assert!(safe_component("Mon monde"));
        assert_eq!(seed_from_text("123"), Some(123));
        assert_eq!(seed_from_text("abc"), Some(96354)); // "abc".hashCode()
        assert_eq!(seed_from_text(""), None);
        let d = tmpdir("players");
        let save = PlayerSave { food: 7, ..Default::default() };
        write_player(&d, "Alex", &save).unwrap();
        assert_eq!(read_player(&d, "alex").unwrap().unwrap().food, 7);
        assert!(write_player(&d, "../x", &save).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn region_entry_v2_entities_and_v1_compat() {
        let d = tmpdir("entities");
        let store = RegionStore::new(d.clone());
        let json = br#"{"version":1,"entities":[]}"#.to_vec();
        store.queue_with_entities(Arc::new(Chunk::new(ChunkPos::new(1, 2))), Some(json.clone()));
        store.queue(Arc::new(Chunk::new(ChunkPos::new(3, 2))));
        // Lecture depuis la file d'attente : entités disponibles.
        assert!(store.load(ChunkPos::new(1, 2)).unwrap().is_some());
        assert_eq!(store.take_entities(ChunkPos::new(1, 2)), Some(json.clone()));
        store.flush().unwrap();
        let store2 = RegionStore::new(d.clone());
        assert!(store2.load(ChunkPos::new(1, 2)).unwrap().is_some());
        assert_eq!(store2.take_entities(ChunkPos::new(1, 2)), Some(json));
        // Entrée v1 (sans entités, format des sauvegardes existantes) : lisible, aucune entité.
        assert!(store2.load(ChunkPos::new(3, 2)).unwrap().is_some());
        assert_eq!(store2.take_entities(ChunkPos::new(3, 2)), None);
        // Entrée v2 tronquée ou entités corrompues : erreur, pas de panique.
        let mut bad = ENTRY_V2_MAGIC.to_vec();
        bad.extend_from_slice(&1000u32.to_le_bytes());
        assert!(split_entry(&bad).is_err());
        let mut bad2 = encode_entry(&Chunk::new(ChunkPos::new(0, 0)), Some(b"{}"));
        let n = bad2.len();
        bad2[n - 2] ^= 0xFF;
        bad2.truncate(n - 1);
        let _ = split_entry(&bad2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn server_persists_mobs_and_items_across_restart() {
        use crate::{Server, ServerOptions, WorldSettings};
        use voxel_game::entity::EntityData;
        use voxel_game::mob::MobKind;
        let d = tmpdir("mobs");
        let settings = WorldSettings { seed: Some(4242), game_mode: GameMode::Creative, ..Default::default() };
        let opts = || ServerOptions { view_distance: 4, ..Default::default() };
        let wait_spawn_chunk = |srv: &mut Server| -> glam::DVec3 {
            for _ in 0..2000 {
                srv.tick_once();
                let sp = srv.meta.spawn_pos();
                if srv.level(voxel_core::Dimension::Overworld).map(|l| l.chunks.contains_key(&sp.chunk())).unwrap_or(false) {
                    return glam::DVec3::new(sp.x as f64 + 0.5, sp.y as f64 + 1.0, sp.z as f64 + 0.5);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("chunk d'apparition non chargé");
        };
        let mut srv = Server::open(&d, &settings, opts()).unwrap();
        let link = srv.connect_local("Keeper", 4).unwrap();
        let pos = wait_spawn_chunk(&mut srv);
        let level = srv.level_mut(voxel_core::Dimension::Overworld).unwrap();
        let mut m = voxel_game::mob::Mob::new(MobKind::Sheep);
        m.color = 11;
        m.custom_name = Some("Persist".into());
        voxel_game::mob::spawn_with(level, m, pos, 0.0);
        // Délai de ramassage long : le joueur ne le ramasse pas avant l'arrêt.
        level.entities.spawn_item(pos, glam::DVec3::ZERO, voxel_core::ItemStack::of("emerald", 5), 30000);
        for _ in 0..5 {
            srv.tick_once();
        }
        // Le client reçoit le mob par son nom de type.
        let mut seen = false;
        while let Ok(msg) = link.rx.try_recv() {
            if let voxel_net::S2C::SpawnEntity(sp) = msg {
                seen |= matches!(&sp.kind, voxel_net::EntityKind::Typed { type_name } if type_name == "sheep");
            }
        }
        assert!(seen, "SpawnEntity(sheep) diffusé");
        drop(link);
        srv.shutdown();
        drop(srv);
        let mut srv = Server::open(&d, &settings, opts()).unwrap();
        let _link = srv.connect_local("Keeper", 4).unwrap();
        wait_spawn_chunk(&mut srv);
        let level = srv.level(voxel_core::Dimension::Overworld).unwrap();
        let sheep = level.entities.map.values().find_map(|e| match &e.data {
            EntityData::Mob(m) if m.custom_name.as_deref() == Some("Persist") => Some(m.color),
            _ => None,
        });
        assert_eq!(sheep, Some(11), "mouton nommé rechargé avec sa couleur");
        let emerald = registry().item_by_name("emerald").unwrap().id;
        assert!(level
            .entities
            .map
            .values()
            .any(|e| matches!(&e.data, EntityData::Item { stack, .. } if stack.item == emerald && stack.count == 5)));
        srv.shutdown();
        drop(srv);
        let _ = fs::remove_dir_all(&d);
    }
}
