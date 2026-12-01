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

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn")).init();
    let args = args::Args::parse();
    if let Err(e) = app::run(args) {
        log::error!("erreur fatale : {e}");
        eprintln!("Ferrocube : erreur fatale : {e}");
        std::process::exit(1);
    }
}
