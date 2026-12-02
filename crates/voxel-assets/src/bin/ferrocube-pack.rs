//! `ferrocube-pack` : construit le pack communautaire libre `assets/community` à partir d'une
//! copie locale de VoxeLibre (lecture seule : seuls des PNG, OGG et textes sont lus, aucun
//! script n'est exécuté), selon la table explicite `crates/voxel-assets/data/voxelibre_map.json`.
use std::path::PathBuf;
use std::process::ExitCode;
use voxel_assets::community::{build, builtin_map, needed_sounds, needed_textures, PackMap, SourceIndex};

const USAGE: &str = "Usage : ferrocube-pack --voxelibre <dossier> [--out assets/community] [--map <table.json>]
       ferrocube-pack --list-needed      (textures et évènements sonores demandés par le jeu)
       ferrocube-pack --coverage         (couverture de la table embarquée)";

fn coverage(map: &PackMap) {
    let t = needed_textures();
    let s = needed_sounds();
    let mt = t.iter().filter(|n| map.textures.contains_key(*n)).count();
    let ms = s.iter().filter(|n| map.sounds.contains_key(*n)).count();
    for prefix in ["block/", "item/", "entity/", "environment/", "particle/", "gui/"] {
        let tot = t.iter().filter(|n| n.starts_with(prefix)).count();
        let got = t.iter().filter(|n| n.starts_with(prefix) && map.textures.contains_key(*n)).count();
        println!("  textures {prefix:<13} {got:>4} / {tot:<4}");
    }
    for prefix in ["block.", "entity.", "item.", "ui.", "ambient.", "weather.", "music."] {
        let tot = s.iter().filter(|n| n.starts_with(prefix)).count();
        let got = s.iter().filter(|n| n.starts_with(prefix) && map.sounds.contains_key(*n)).count();
        println!("  sons     {prefix:<13} {got:>4} / {tot:<4}");
    }
    println!("total : textures {mt} / {} ; évènements sonores {ms} / {}", t.len(), s.len());
}

fn run() -> Result<(), String> {
    let mut src: Option<PathBuf> = None;
    let mut out = PathBuf::from("assets/community");
    let mut map_path: Option<PathBuf> = None;
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut val = || it.next().map(PathBuf::from).ok_or(format!("{k} attend une valeur"));
        match k.as_str() {
            "--voxelibre" => src = Some(val()?),
            "--out" => out = val()?,
            "--map" => map_path = Some(val()?),
            "--list-needed" => {
                for n in needed_textures() {
                    println!("tex {n}");
                }
                for n in needed_sounds() {
                    println!("snd {n}");
                }
                return Ok(());
            }
            "--coverage" => {
                coverage(&builtin_map()?);
                return Ok(());
            }
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("argument inconnu : {other}")),
        }
    }
    let src = src.ok_or_else(|| "--voxelibre requis".to_string())?;
    let map: PackMap = match map_path {
        Some(p) => {
            let s = std::fs::read_to_string(&p).map_err(|e| format!("{} : {e}", p.display()))?;
            serde_json::from_str(&s).map_err(|e| format!("{} : {e}", p.display()))?
        }
        None => builtin_map()?,
    };
    let index = SourceIndex::scan(&src)?;
    println!("source : {} PNG, {} OGG indexés", index.png.len(), index.ogg.len());
    let rep = build(&index, &map, &out)?;
    for (n, why) in &rep.rejected {
        println!("rejeté  {n} : {why}");
    }
    println!(
        "écrit : {} textures, {} évènements sonores ({} fichiers OGG), {:.1} Mo -> {}",
        rep.textures_written.len(),
        rep.sound_events_written.len(),
        rep.sound_files_written,
        rep.bytes as f64 / 1e6,
        out.display()
    );
    coverage(&map);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("erreur : {e}");
            }
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}
