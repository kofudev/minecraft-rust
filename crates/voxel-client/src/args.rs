//! Arguments de ligne de commande (lancement normal, démo, tests automatisés).
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct Args {
    /// Dossier de jeu (sauvegardes, options, captures). Défaut : dossier de données de l'OS.
    pub game_dir: Option<PathBuf>,
    /// Dossier d'un pack importé localement (`ferrocube-import`). Défaut : `<game_dir>/assets-1.16.5` s'il existe.
    pub assets_dir: Option<PathBuf>,
    pub username: Option<String>,
    /// Entrer directement dans ce monde solo (créé s'il n'existe pas).
    pub quickplay: Option<String>,
    /// Rejoindre directement ce serveur (hôte:port).
    pub connect: Option<String>,
    pub seed: Option<String>,
    /// "survival" | "creative".
    pub gamemode: Option<String>,
    /// Capture d'écran automatique : chemin et numéro de frame (tests/preuves).
    pub screenshot: Option<PathBuf>,
    pub screenshot_frame: u64,
    /// Quitter automatiquement après N frames (0 = jamais).
    pub exit_frame: u64,
    /// Taille de fenêtre initiale.
    pub width: u32,
    pub height: u32,
    /// Script d'actions automatiques pour les tests (fichier texte, voir game::autotest).
    pub script: Option<PathBuf>,
    /// Mode de test du rendu : monde généré localement (sans serveur) autour de l'origine.
    pub render_test: bool,
    /// Position/orientation de caméra pour le mode de test du rendu : x,y,z,yaw,pitch.
    pub camera: Option<String>,
    /// Arguments non reconnus (journalisés une fois le journal ouvert).
    pub unknown: Vec<String>,
}

impl Args {
    pub fn parse() -> Args {
        let mut a = Args { width: 854, height: 480, screenshot_frame: 120, ..Default::default() };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            let mut val = || it.next().unwrap_or_default();
            match arg.as_str() {
                "--game-dir" => a.game_dir = Some(val().into()),
                "--assets-dir" => a.assets_dir = Some(val().into()),
                "--username" => a.username = Some(val()),
                "--quickplay" => a.quickplay = Some(val()),
                "--connect" => a.connect = Some(val()),
                "--seed" => a.seed = Some(val()),
                "--gamemode" => a.gamemode = Some(val()),
                "--screenshot" => a.screenshot = Some(val().into()),
                "--screenshot-frame" => a.screenshot_frame = val().parse().unwrap_or(120),
                "--exit-frame" => a.exit_frame = val().parse().unwrap_or(0),
                "--width" => a.width = val().parse().unwrap_or(854),
                "--height" => a.height = val().parse().unwrap_or(480),
                "--script" => a.script = Some(val().into()),
                "--render-test" => a.render_test = true,
                "--camera" => a.camera = Some(val()),
                "--help" | "-h" => {
                    println!(
                        "ferrocube [--game-dir DIR] [--assets-dir DIR] [--username NOM] [--quickplay MONDE [--seed S] [--gamemode survival|creative]]\n          [--connect HOTE:PORT] [--width W --height H] [--screenshot F.png --screenshot-frame N] [--exit-frame N] [--script FICHIER]"
                    );
                    std::process::exit(0);
                }
                other => a.unknown.push(other.to_string()),
            }
        }
        a
    }
}
