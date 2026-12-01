//! `ferrocube-import` : extrait localement les ressources `assets/minecraft/**` d'un client
//! Minecraft Java 1.16.5 que l'utilisateur possède, pour un usage personnel autorisé.
//! Ne lance pas le jeu, ne télécharge rien, ne lit aucun fichier de compte.
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use voxel_assets::import::{copy_sounds_from_index, extract_jar, sha1_file, ImportError, ImportLimits};

const USAGE: &str = "Usage : ferrocube-import --confirm-rights [--jar <1.16.5.jar>] [--minecraft-dir <.minecraft>] [--out <dossier>]

  --confirm-rights     atteste que vous possédez une licence Minecraft Java et que l'usage
                       local envisagé est autorisé (obligatoire) ; rien n'est redistribué
  --jar <fichier>      JAR client 1.16.5 (défaut : <minecraft-dir>/versions/1.16.5/1.16.5.jar)
  --minecraft-dir <d>  installation (.minecraft) : vérifie le SHA1 du JAR via 1.16.5.json et
                       copie les sons depuis assets/indexes + assets/objects (SHA1 vérifiés)
  --out <dossier>      destination (défaut .local-assets/1.16.5), doit être absente ou vide

Sans droits confirmés, utilisez le pack original Ferrocube (aucun import nécessaire).";

struct Args {
    jar: Option<PathBuf>,
    mc: Option<PathBuf>,
    out: PathBuf,
    confirm: bool,
}

fn parse() -> Result<Args, String> {
    let mut a = Args { jar: None, mc: None, out: PathBuf::from(".local-assets/1.16.5"), confirm: false };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut val = |k: &str| it.next().map(PathBuf::from).ok_or(format!("{k} attend une valeur"));
        match k.as_str() {
            "--jar" => a.jar = Some(val("--jar")?),
            "--minecraft-dir" => a.mc = Some(val("--minecraft-dir")?),
            "--out" => a.out = val("--out")?,
            "--confirm-rights" => a.confirm = true,
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("argument inconnu : {other}")),
        }
    }
    if a.jar.is_none() && a.mc.is_none() {
        return Err("indiquez --jar et/ou --minecraft-dir".into());
    }
    Ok(a)
}

fn read_json(p: &Path) -> Option<serde_json::Value> {
    let meta = std::fs::metadata(p).ok()?;
    if meta.len() > 32 << 20 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

fn run(a: &Args) -> Result<serde_json::Value, ImportError> {
    let version_json = a.mc.as_ref().map(|m| m.join("versions/1.16.5/1.16.5.json")).and_then(|p| read_json(&p));
    let jar = match (&a.jar, &a.mc) {
        (Some(j), _) => j.clone(),
        (None, Some(m)) => m.join("versions/1.16.5/1.16.5.jar"),
        _ => unreachable!("validé par parse"),
    };
    eprintln!("[import] JAR : {}", jar.display());
    let sha = sha1_file(&jar).map_err(|e| ImportError::Missing(format!("{} : {e}", jar.display())))?;
    let mut verified = false;
    if let Some(v) = &version_json {
        if v.get("id").and_then(|x| x.as_str()) != Some("1.16.5") {
            return Err(ImportError::Hash("1.16.5.json ne décrit pas la version 1.16.5".into()));
        }
        let client = v.pointer("/downloads/client");
        if let (Some(expect), Some(size)) =
            (client.and_then(|c| c.get("sha1")).and_then(|x| x.as_str()), client.and_then(|c| c.get("size")).and_then(|x| x.as_u64()))
        {
            let actual_size = std::fs::metadata(&jar)?.len();
            if expect != sha || size != actual_size {
                return Err(ImportError::Hash(format!("JAR {sha} ({actual_size} o) ≠ attendu {expect} ({size} o)")));
            }
            verified = true;
        }
    }
    eprintln!("[import] SHA1 {sha} ({})", if verified { "vérifié avec 1.16.5.json" } else { "non vérifiable : pas de 1.16.5.json" });
    let rep = extract_jar(&jar, &a.out, &ImportLimits::default())?;
    eprintln!(
        "[import] {} fichiers assets/minecraft extraits ({} o), {} entrées ignorées",
        rep.files, rep.bytes, rep.skipped_outside_prefix
    );
    let mut report = serde_json::json!({
        "version": "1.16.5",
        "client_sha1": sha,
        "client_sha1_verified": verified,
        "files": rep.files,
        "bytes": rep.bytes,
        "notice": "Ressources locales : ne pas committer ni redistribuer.",
    });
    if let Some(mc) = &a.mc {
        let idx = version_json.as_ref().and_then(|v| v.get("assetIndex").cloned());
        let id = idx.as_ref().and_then(|i| i.get("id")).and_then(|x| x.as_str()).unwrap_or("1.16").to_string();
        if !id.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) || id == "." || id == ".." {
            return Err(ImportError::UnsafePath(format!("assetIndex {id}")));
        }
        let index_path = mc.join("assets/indexes").join(format!("{id}.json"));
        match std::fs::read(&index_path) {
            Ok(raw) if raw.len() <= 32 << 20 => {
                if let Some(expect) = idx.as_ref().and_then(|i| i.get("sha1")).and_then(|x| x.as_str()) {
                    let got = sha1_file(&index_path)?;
                    if got != expect {
                        return Err(ImportError::Hash(format!("index {id} : {got} ≠ {expect}")));
                    }
                }
                let s = copy_sounds_from_index(mc, &raw, &a.out)?;
                eprintln!("[import] sons : {} copiés ({} o), {} absents du cache local", s.copied, s.bytes, s.missing);
                report["sounds"] = serde_json::json!({ "copied": s.copied, "missing": s.missing, "bytes": s.bytes });
            }
            _ => eprintln!("[import] index {} introuvable : pas de sons importés (sons originaux utilisés)", index_path.display()),
        }
    }
    std::fs::write(a.out.join("IMPORT_REPORT.json"), serde_json::to_string_pretty(&report).unwrap_or_default())?;
    Ok(report)
}

fn main() -> ExitCode {
    let a = match parse() {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("erreur : {e}\n");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    if !a.confirm {
        eprintln!("Refus : confirmez avec --confirm-rights que vous possédez une licence et que l'usage local est autorisé,\nou utilisez le pack original Ferrocube (par défaut).");
        return ExitCode::from(2);
    }
    let existed = a.out.exists();
    if existed && std::fs::read_dir(&a.out).map(|mut d| d.next().is_some()).unwrap_or(true) {
        eprintln!("erreur : {} existe et n'est pas vide (choisissez un autre --out ou videz-le vous-même)", a.out.display());
        return ExitCode::from(1);
    }
    if let Err(e) = std::fs::create_dir_all(&a.out) {
        eprintln!("erreur : création de {} : {e}", a.out.display());
        return ExitCode::from(1);
    }
    match run(&a) {
        Ok(_) => {
            eprintln!("[import] terminé : {} (usage local uniquement, ne pas redistribuer)", a.out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("erreur : {e}");
            // Nettoie uniquement la sortie partielle créée par cet import.
            if !existed {
                let _ = std::fs::remove_dir_all(&a.out);
            } else if let Ok(rd) = std::fs::read_dir(&a.out) {
                for entry in rd.flatten() {
                    let _ = if entry.path().is_dir() { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
                }
            }
            ExitCode::from(1)
        }
    }
}
