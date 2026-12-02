//! Serveur dédié Ferrocube : `ferrocube-server [--dir <dossier>]`.
fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let mut dir = std::path::PathBuf::from(".");
    let mut ops: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            // Opérateurs ajoutés à ops.json au démarrage (utile pour Docker / Pterodactyl).
            "--ops" => ops = Some(args.next().unwrap_or_default()),
            "--dir" => match args.next() {
                Some(d) => dir = d.into(),
                None => {
                    eprintln!("--dir attend un dossier");
                    std::process::exit(2);
                }
            },
            "--help" | "-h" => {
                println!(
                    "ferrocube-server [--dir <dossier>] [--ops <nom1,nom2>]\nLit/crée server.properties et ops.json dans le dossier ; commandes sur l'entrée standard."
                );
                return;
            }
            other => {
                eprintln!("argument inconnu : {other}");
                std::process::exit(2);
            }
        }
    }
    if let Some(list) = ops.filter(|l| !l.trim().is_empty()) {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            log::error!("{}: {e}", dir.display());
            std::process::exit(1);
        }
        for bad in voxel_server::config::add_ops(&dir.join("ops.json"), &list) {
            log::warn!("--ops : nom invalide ignoré : {bad}");
        }
    }
    if let Err(e) = voxel_server::run_dedicated(&dir) {
        log::error!("{e}");
        std::process::exit(1);
    }
}
