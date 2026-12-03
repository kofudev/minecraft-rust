//! Détection et lancement du jeu (`ferrocube`), capture de sa sortie, test de joignabilité.
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub const EXE_NAME: &str = if cfg!(windows) { "ferrocube.exe" } else { "ferrocube" };

/// Emplacements examinés, dans l'ordre : à côté du launcher, puis `target/release` et
/// `target/debug` des dossiers parents du launcher et du dossier courant.
pub fn candidates() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let mut out = Vec::new();
    if let Some(d) = &exe_dir {
        out.push(d.join(EXE_NAME));
        roots.extend(d.ancestors().take(6).map(Path::to_path_buf));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().take(6).map(Path::to_path_buf));
    }
    for profile in ["release", "debug"] {
        for r in &roots {
            out.push(r.join("target").join(profile).join(EXE_NAME));
        }
    }
    let mut seen = Vec::new();
    out.retain(|p| {
        let keep = !seen.contains(p);
        seen.push(p.clone());
        keep
    });
    out
}

/// Exécutable choisi à la main s'il existe, sinon le premier candidat présent.
pub fn detect(manual: Option<&Path>) -> Option<PathBuf> {
    if let Some(m) = manual {
        return m.is_file().then(|| m.to_path_buf());
    }
    candidates().into_iter().find(|p| p.is_file())
}

/// Découpe une ligne d'arguments ; les guillemets doubles groupent un argument avec espaces.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Ce qu'il faut pour lancer une partie.
#[derive(Clone, Debug, PartialEq)]
pub struct LaunchSpec {
    pub exe: PathBuf,
    pub game_dir: PathBuf,
    pub username: String,
    /// Serveur à rejoindre directement ; `None` : écran titre (solo).
    pub connect: Option<String>,
    pub extra: Vec<String>,
    /// Mot de passe du compte sur ce serveur : transmis par la variable d'environnement
    /// `FERROCUBE_PASSWORD`, jamais sur la ligne de commande (ni dans le journal).
    pub password: Option<String>,
}

impl LaunchSpec {
    pub fn args(&self) -> Vec<OsString> {
        let mut a: Vec<OsString> =
            vec!["--game-dir".into(), self.game_dir.clone().into_os_string(), "--username".into(), self.username.clone().into()];
        if let Some(addr) = &self.connect {
            a.push("--connect".into());
            a.push(addr.into());
        }
        a.extend(self.extra.iter().map(OsString::from));
        a
    }
    /// Ligne de commande lisible (affichée dans les options et le journal).
    pub fn display(&self) -> String {
        let quote = |s: String| if s.contains(' ') { format!("\"{s}\"") } else { s };
        let mut parts = vec![quote(self.exe.display().to_string())];
        parts.extend(self.args().into_iter().map(|a| quote(a.to_string_lossy().into_owned())));
        parts.join(" ")
    }
}

/// Ligne de sortie du jeu.
#[derive(Clone, Debug)]
pub struct LogLine {
    pub text: String,
    pub stderr: bool,
}

pub enum GameEvent {
    Line(LogLine),
}

/// Partie en cours.
pub struct Running {
    pub child: Child,
    pub started: Instant,
    pub label: String,
}

/// Lance le jeu ; sa sortie standard et d'erreur arrivent ligne à ligne sur `tx`
/// (`notify` est appelé à chaque ligne pour redessiner l'interface).
pub fn launch(
    spec: &LaunchSpec,
    label: String,
    tx: Sender<GameEvent>,
    notify: impl Fn() + Send + Clone + 'static,
) -> std::io::Result<Running> {
    std::fs::create_dir_all(&spec.game_dir)?;
    let mut cmd = Command::new(&spec.exe);
    cmd.args(spec.args()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    match &spec.password {
        Some(p) if spec.connect.is_some() => cmd.env("FERROCUBE_PASSWORD", p),
        _ => cmd.env_remove("FERROCUBE_PASSWORD"),
    };
    if let Some(dir) = spec.exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW : pas de console noire en plus de la fenêtre du jeu.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn()?;
    if let Some(out) = child.stdout.take() {
        pump(out, false, tx.clone(), notify.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(err, true, tx, notify);
    }
    Ok(Running { child, started: Instant::now(), label })
}

fn pump(src: impl Read + Send + 'static, stderr: bool, tx: Sender<GameEvent>, notify: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut r = BufReader::new(src);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match r.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    // Lignes bornées (un jeu bavard ne doit pas saturer la mémoire du launcher).
                    buf.truncate(4096);
                    let text = String::from_utf8_lossy(&buf).trim_end().to_string();
                    if tx.send(GameEvent::Line(LogLine { text, stderr })).is_err() {
                        break;
                    }
                    notify();
                }
            }
        }
    });
}

/// Résultat d'un test de joignabilité (ping de statut du serveur, comme la liste multijoueur du jeu).
#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
    Pending,
    Up(Duration),
    Down(String),
}

/// Ping de statut (`voxel_net::status`, 2 s au plus) : joignable, version du serveur comparée à celle du jeu.
pub fn probe(address: &str) -> Reach {
    use std::net::ToSocketAddrs;
    let Some((host, port)) = crate::config::split_host_port(address) else {
        return Reach::Down("adresse invalide".into());
    };
    let addrs = match (host.as_str(), port).to_socket_addrs() {
        Ok(a) => a.collect::<Vec<_>>(),
        Err(_) => return Reach::Down("hôte inconnu".into()),
    };
    let Some(first) = addrs.first() else { return Reach::Down("hôte inconnu".into()) };
    match voxel_net::status::query_status(*first, Duration::from_secs(2)) {
        Ok((st, _)) if st.protocol != voxel_net::PROTOCOL_VERSION => {
            Reach::Down(format!("version incompatible : serveur v{}, jeu v{}", st.protocol, voxel_net::PROTOCOL_VERSION))
        }
        Ok((_, ms)) => Reach::Up(Duration::from_millis(ms as u64)),
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {
            Reach::Down("délai dépassé".into())
        }
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => Reach::Down("injoignable".into()),
        Err(_) => Reach::Down("pas de réponse de statut (serveur trop ancien ?)".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arg_splitting() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(split_args("  --width 1280   --height 720 "), ["--width", "1280", "--height", "720"]);
        assert_eq!(split_args(r#"--assets-dir "C:\Mes packs\1.16.5" -x"#), ["--assets-dir", r"C:\Mes packs\1.16.5", "-x"]);
        assert_eq!(split_args(r#"a "" b"#), ["a", "", "b"]);
    }

    #[test]
    fn launch_arguments() {
        let mut s = LaunchSpec {
            exe: "ferrocube".into(),
            game_dir: "D:/jeu".into(),
            username: "Tomy".into(),
            connect: None,
            extra: vec![],
            password: Some("secret12".into()),
        };
        assert_eq!(s.args(), ["--game-dir", "D:/jeu", "--username", "Tomy"].map(OsString::from));
        s.connect = Some("localhost:25575".into());
        s.extra = vec!["--width".into(), "1280".into()];
        assert_eq!(
            s.args(),
            ["--game-dir", "D:/jeu", "--username", "Tomy", "--connect", "localhost:25575", "--width", "1280"].map(OsString::from)
        );
        assert!(s.display().starts_with("ferrocube --game-dir D:/jeu"));
        assert!(!s.display().contains("secret12"), "le mot de passe n'apparaît jamais dans la commande");
    }

    #[test]
    fn candidates_cover_target_dirs() {
        let c = candidates();
        assert!(c.iter().any(|p| p.ends_with(Path::new("target").join("release").join(EXE_NAME))));
        assert!(c.iter().any(|p| p.ends_with(Path::new("target").join("debug").join(EXE_NAME))));
        let manual = std::env::temp_dir().join("ferrocube-launcher-absent.exe");
        assert_eq!(detect(Some(&manual)), None);
    }

    #[test]
    fn probe_local_listener() {
        use voxel_net::status::{write_status, ServerStatus};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        // Faux serveur : répond deux fois au ping, avec la bonne version puis une ancienne.
        let t = std::thread::spawn(move || {
            for protocol in [voxel_net::PROTOCOL_VERSION, 1] {
                let (mut s, _) = l.accept().unwrap();
                let mut magic = [0u8; 4];
                std::io::Read::read_exact(&mut s, &mut magic).unwrap();
                let st = ServerStatus {
                    motd: "Test".into(),
                    online: 0,
                    max: 4,
                    sample: vec![],
                    protocol,
                    version: "test".into(),
                    password: true,
                };
                write_status(&mut s, &st).unwrap();
            }
        });
        assert!(matches!(probe(&format!("127.0.0.1:{port}")), Reach::Up(_)));
        assert!(matches!(probe(&format!("127.0.0.1:{port}")), Reach::Down(w) if w.contains("version incompatible")));
        t.join().unwrap();
        assert!(matches!(probe("pas une adresse"), Reach::Down(_)));
    }
}
