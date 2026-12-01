//! Serveur dédié Ferrocube : `ferrocube-server [--dir <dossier>]`.
fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let mut dir = std::path::PathBuf::from(".");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dir" => match args.next() {
                Some(d) => dir = d.into(),
                None => {
                    eprintln!("--dir attend un dossier");
                    std::process::exit(2);
                }
            },
            "--help" | "-h" => {
                println!("ferrocube-server [--dir <dossier>]\nLit/crée server.properties et ops.json dans le dossier ; commandes sur l'entrée standard.");
                return;
            }
            other => {
                eprintln!("argument inconnu : {other}");
                std::process::exit(2);
            }
        }
    }
    if let Err(e) = voxel_server::run_dedicated(&dir) {
        log::error!("{e}");
        std::process::exit(1);
    }
}
