//! Mises à jour : dernière version publiée sur GitHub, téléchargement vérifié de l'installateur.
//!
//! Le launcher interroge `releases/latest` du dépôt public, compare le numéro de version au sien et,
//! s'il est installé (désinstalleur Inno Setup à côté de lui), télécharge `Ferrocube-Setup.exe`,
//! vérifie son SHA-256 contre `SHA256SUMS.txt` de la même version, puis le lance en mode silencieux
//! (`/MAJ=1` : l'installateur relance le launcher à la fin). Rien n'est installé sans clic du joueur.
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Dépôt des versions publiées.
pub const REPO: &str = "kofudev/minecraft-rust";
/// Nom de l'installateur Windows dans chaque version publiée.
pub const SETUP_NAME: &str = "Ferrocube-Setup.exe";
const SUMS_NAME: &str = "SHA256SUMS.txt";
/// Taille maximale acceptée pour l'installateur (il fait ~25 Mo).
const MAX_SETUP: u64 = 300 << 20;
const MAX_JSON: u64 = 2 << 20;

/// Version publiée plus récente que celle du launcher.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// Page de la version sur GitHub (notes, autres fichiers).
    pub page: String,
    pub setup_url: Option<String>,
    pub sums_url: Option<String>,
}

/// Comment ce launcher a été installé : détermine ce que « Mettre à jour » peut faire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallKind {
    /// Installé par Ferrocube-Setup.exe : mise à jour en un clic.
    Installed,
    /// ZIP portable : on ouvre la page de téléchargement.
    Portable,
    /// Compilé depuis les sources (`target/`) : aucune mise à jour proposée.
    Dev,
}

pub fn install_kind() -> InstallKind {
    let Ok(exe) = std::env::current_exe() else { return InstallKind::Dev };
    if exe.components().any(|c| c.as_os_str() == "target") {
        return InstallKind::Dev;
    }
    match exe.parent() {
        Some(dir) if cfg!(windows) && dir.join("unins000.exe").is_file() => InstallKind::Installed,
        _ => InstallKind::Portable,
    }
}

/// `"v1.2.3"` ou `"1.2.3"` -> (1, 2, 3). Les suffixes (`-beta`) sont ignorés.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    let v = (it.next()?.ok()?, it.next().unwrap_or(Ok(0)).ok()?, it.next().unwrap_or(Ok(0)).ok()?);
    Some(v)
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    matches!((parse_version(current), parse_version(latest)), (Some(c), Some(l)) if l > c)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(format!("Ferrocube-Launcher/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn get_text(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut resp = agent.get(url).header("Accept", "application/vnd.github+json").call().map_err(|e| format!("{url} : {e}"))?;
    resp.body_mut().with_config().limit(MAX_JSON).read_to_string().map_err(|e| format!("{url} : {e}"))
}

/// Analyse la réponse JSON de `releases/latest` ; None si la version n'est pas plus récente.
pub fn parse_release(json: &str, current: &str) -> Result<Option<Release>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("réponse illisible : {e}"))?;
    let tag = v["tag_name"].as_str().ok_or("réponse sans numéro de version")?;
    if !is_newer(current, tag) {
        return Ok(None);
    }
    let asset = |name: &str| {
        v["assets"].as_array().and_then(|a| {
            a.iter().find(|x| x["name"].as_str() == Some(name)).and_then(|x| x["browser_download_url"].as_str()).map(str::to_string)
        })
    };
    Ok(Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        page: v["html_url"].as_str().unwrap_or("").to_string(),
        setup_url: asset(SETUP_NAME),
        sums_url: asset(SUMS_NAME),
    }))
}

/// Interroge GitHub (ou `api`, pour les tests) : Some(version) si une version plus récente existe.
pub fn check(api: Option<&str>) -> Result<Option<Release>, String> {
    let default = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let json = get_text(&agent(), api.unwrap_or(&default))?;
    parse_release(&json, env!("CARGO_PKG_VERSION"))
}

/// Empreinte attendue d'un fichier dans un `SHA256SUMS.txt` (`<hex>  <nom>`).
pub fn expected_sha256(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut p = l.split_whitespace();
        let (hash, file) = (p.next()?, p.next()?);
        (file.trim_start_matches('*') == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// Télécharge l'installateur dans `dir`, vérifie sa taille et son SHA-256. `progress(reçu, total)`.
pub fn download(rel: &Release, dir: &Path, progress: impl Fn(u64, u64)) -> Result<PathBuf, String> {
    let setup_url = rel.setup_url.as_deref().ok_or("cette version n'a pas d'installateur Windows")?;
    let sums_url = rel.sums_url.as_deref().ok_or("cette version n'a pas de fichier d'empreintes : mise à jour refusée")?;
    let agent = agent();
    let sums = get_text(&agent, sums_url)?;
    let want = expected_sha256(&sums, SETUP_NAME).ok_or("empreinte de l'installateur absente : mise à jour refusée")?;

    std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let dest = dir.join(format!("Ferrocube-Setup-{}.exe", rel.version));
    let part = dir.join("telechargement.part");
    let resp = agent.get(setup_url).call().map_err(|e| format!("téléchargement : {e}"))?;
    let total = resp.body().content_length().unwrap_or(0);
    if total > MAX_SETUP {
        return Err(format!("installateur trop gros ({total} octets)"));
    }
    let mut reader = resp.into_body().into_with_config().limit(MAX_SETUP).reader();
    let mut file = std::fs::File::create(&part).map_err(|e| format!("{} : {e}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("téléchargement interrompu : {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| format!("écriture : {e}"))?;
        got += n as u64;
        progress(got, total);
    }
    drop(file);
    let hash: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hash != want {
        let _ = std::fs::remove_file(&part);
        return Err("empreinte SHA-256 différente de celle publiée : fichier supprimé, mise à jour refusée".into());
    }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&part, &dest).map_err(|e| format!("{} : {e}", dest.display()))?;
    Ok(dest)
}

/// Dossier de téléchargement des mises à jour (temporaire du système).
pub fn download_dir() -> PathBuf {
    std::env::temp_dir().join("ferrocube-mise-a-jour")
}

/// Lance l'installateur en silencieux ; il ferme ce qui doit l'être et relance le launcher (`/MAJ=1`).
pub fn run_installer(setup: &Path) -> Result<(), String> {
    std::process::Command::new(setup)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/MAJ=1"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("lancement de l'installateur : {e}"))
}

/// Ouvre une page web dans le navigateur par défaut.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("adresse refusée".into());
    }
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg(url).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.1.1"), Some((0, 1, 1)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("2.0.0-beta"), Some((2, 0, 0)));
        assert_eq!(parse_version("abc"), None);
        assert!(is_newer("0.1.1", "v0.1.2"));
        assert!(is_newer("0.1.9", "v0.2.0"));
        assert!(!is_newer("0.1.1", "v0.1.1"));
        assert!(!is_newer("0.2.0", "v0.1.9"));
        assert!(!is_newer("0.1.1", "nimporte"));
    }

    #[test]
    fn release_json() {
        let json = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/kofudev/minecraft-rust/releases/tag/v0.2.0",
            "assets":[{"name":"Ferrocube-Setup.exe","browser_download_url":"https://example.invalid/s.exe"},
                      {"name":"SHA256SUMS.txt","browser_download_url":"https://example.invalid/sums"}]}"#;
        let r = parse_release(json, "0.1.1").unwrap().unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.setup_url.as_deref(), Some("https://example.invalid/s.exe"));
        assert_eq!(r.sums_url.as_deref(), Some("https://example.invalid/sums"));
        assert_eq!(parse_release(json, "0.2.0").unwrap(), None);
        assert!(parse_release("{}", "0.1.1").is_err());
    }

    #[test]
    fn sums() {
        let h = "a".repeat(64);
        let sums = format!("{}  Ferrocube-windows-x64.zip\n{h}  Ferrocube-Setup.exe\n", "b".repeat(64));
        assert_eq!(expected_sha256(&sums, "Ferrocube-Setup.exe"), Some(h));
        assert_eq!(expected_sha256("zz  Ferrocube-Setup.exe", "Ferrocube-Setup.exe"), None);
        assert_eq!(expected_sha256(&sums, "autre.exe"), None);
    }
}
