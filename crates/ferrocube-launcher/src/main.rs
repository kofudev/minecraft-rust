//! Ferrocube Launcher : profil (pseudo, skin), serveurs, options et lancement du jeu natif.
// Pas de console en plus de la fenêtre en version publiée.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod game;
mod logo;
mod skin;
mod theme;

use std::path::PathBuf;

/// Options de ligne de commande (usage normal : aucune).
#[derive(Debug, Default)]
pub struct Cli {
    /// Dossier du jeu pour cette session (prime sur le réglage enregistré).
    pub game_dir: Option<PathBuf>,
    /// Capture de la fenêtre après `screenshot_delay` secondes puis fermeture (preuves, tests).
    pub screenshot: Option<PathBuf>,
    pub screenshot_delay: f32,
    /// Page ouverte au démarrage.
    pub page: Option<String>,
    /// Lancer aussitôt une partie : `solo` ou le numéro (1, 2…) d'un serveur de la liste.
    pub autolaunch: Option<String>,
    /// Test de la page Compte : `create`, `login` ou `change` avec le mot de passe de la variable
    /// `FERROCUBE_TEST_PASSWORD` (et `FERROCUBE_TEST_NEW_PASSWORD` pour `change`), sur le serveur
    /// présélectionné ; `--autolaunch` attend la réponse.
    pub account_test: Option<String>,
}

fn usage() -> &'static str {
    "ferrocube-launcher [--game-dir DIR] [--page jouer|compte|serveurs|skin|options|journal]\n\
     \x20                  [--account-test create|login|change] [--autolaunch solo|N] [--screenshot F.png [--screenshot-delay S]]\n\
     ferrocube-launcher --export-logo F.png [--scale N]"
}

fn main() {
    let mut cli = Cli { screenshot_delay: 1.5, ..Default::default() };
    let mut export: Option<PathBuf> = None;
    let mut scale = 2u32;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_default();
        match a.as_str() {
            "--game-dir" => cli.game_dir = Some(val().into()),
            "--screenshot" => cli.screenshot = Some(val().into()),
            "--screenshot-delay" => cli.screenshot_delay = val().parse().unwrap_or(1.5),
            "--page" => cli.page = Some(val()),
            "--autolaunch" => cli.autolaunch = Some(val()),
            "--account-test" => cli.account_test = Some(val()),
            "--export-logo" => export = Some(val().into()),
            "--scale" => scale = val().parse().unwrap_or(2).clamp(1, 16),
            "--help" | "-h" => {
                println!("{}", usage());
                return;
            }
            other => eprintln!("argument inconnu ignoré : {other}"),
        }
    }
    if let Some(path) = export {
        let px = logo::full().scaled(scale);
        match image::save_buffer(&path, &px.rgba, px.w, px.h, image::ExtendedColorType::Rgba8) {
            Ok(()) => println!("logo écrit : {} ({}x{})", path.display(), px.w, px.h),
            Err(e) => {
                eprintln!("écriture du logo impossible : {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Err(e) = app::run(cli) {
        fatal(&e);
    }
}

/// Erreur bloquante : console et boîte de dialogue (la version publiée n'a pas de console).
pub fn fatal(msg: &str) -> ! {
    eprintln!("Ferrocube Launcher : {msg}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Ferrocube Launcher")
        .set_description(msg)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    std::process::exit(1);
}
