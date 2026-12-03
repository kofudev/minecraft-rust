//! Ferrocube — client natif (jeu voxel fidèle à Minecraft Java 1.16.5).
#![allow(dead_code)] // Contrats en cours d’implémentation par plusieurs agents.

mod app;
mod args;
mod audio;
mod bridge;
mod game;
mod gfx;
mod gui;
mod input;
mod paths;
mod render;
mod screens;
mod settings;

/// Journal écrit à la fois sur la sortie d'erreur (lue par le launcher) et dans `logs/latest.log`.
struct Tee(Option<std::fs::File>);

impl std::io::Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        if let Some(f) = &mut self.0 {
            let _ = f.write_all(buf);
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(f) = &mut self.0 {
            let _ = f.flush();
        }
        std::io::stderr().flush()
    }
}

/// Ouvre `<dossier du jeu>/logs/latest.log` (l'ancien devient `previous.log`). None si impossible.
fn open_log_file(game_dir: Option<std::path::PathBuf>) -> Option<std::fs::File> {
    let dir = paths::GamePaths::root_for(game_dir).join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    let latest = dir.join("latest.log");
    let _ = std::fs::rename(&latest, dir.join("previous.log"));
    std::fs::File::create(latest).ok()
}

fn main() {
    let args = args::Args::parse();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn"))
        .target(env_logger::Target::Pipe(Box::new(Tee(open_log_file(args.game_dir.clone())))))
        .init();
    // Une panique arrive aussi dans le fichier journal (le launcher n'est pas toujours ouvert).
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panique : {info}");
        default_hook(info);
    }));
    log::info!("Ferrocube {} ({})", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
    for other in &args.unknown {
        log::warn!("argument inconnu ignoré : {other}");
    }
    if let Err(e) = app::run(args) {
        log::error!("erreur fatale : {e}");
        eprintln!("Ferrocube : erreur fatale : {e}");
        std::process::exit(1);
    }
}
