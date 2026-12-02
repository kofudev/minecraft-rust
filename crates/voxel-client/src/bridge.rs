//! Pont vers le serveur : intégré (crate voxel-server) ou distant (TCP, framing voxel-net).
use crate::game::session::Link;
use std::io::{BufReader, BufWriter, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;
use voxel_net::{read_frame, write_frame, C2S, DEFAULT_PORT, PROTOCOL_VERSION, S2C};

/// Sépare « hôte:port » (port par défaut sinon ; IPv6 entre crochets).
pub fn parse_address(s: &str) -> Result<(String, u16), String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("Adresse vide".into());
    }
    if let Some(rest) = s.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').ok_or("Adresse IPv6 invalide")?;
        let port = match tail.strip_prefix(':') {
            Some(p) => p.parse().map_err(|_| format!("Port invalide : {p}"))?,
            None if tail.is_empty() => DEFAULT_PORT,
            None => return Err("Adresse invalide".into()),
        };
        return Ok((host.to_string(), port));
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => {
            let port: u16 = p.parse().map_err(|_| format!("Port invalide : {p}"))?;
            if h.is_empty() {
                return Err("Hôte manquant".into());
            }
            Ok((h.to_string(), port))
        }
        _ => Ok((s.to_string(), DEFAULT_PORT)),
    }
}

/// Connexion TCP à un serveur Ferrocube : envoie `Hello`, puis deux fils (lecture/écriture).
pub fn connect_tcp(addr: &str, username: &str, view_distance: u8, password: &str, skin: Vec<u8>) -> Result<Link, String> {
    let (host, port) = parse_address(addr)?;
    let addrs: Vec<_> = (host.as_str(), port).to_socket_addrs().map_err(|e| format!("Hôte inconnu « {host} » : {e}"))?.collect();
    let mut last_err = String::from("aucune adresse");
    let mut stream = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(5)) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    let stream = stream.ok_or_else(|| format!("Connexion refusée : {last_err}"))?;
    let _ = stream.set_nodelay(true);
    let read_half = stream.try_clone().map_err(|e| e.to_string())?;
    let mut w = BufWriter::new(stream);
    let hello = C2S::Hello {
        protocol: PROTOCOL_VERSION,
        registry_hash: voxel_core::registry().hash(),
        username: username.to_string(),
        view_distance,
        password: password.to_string(),
        skin,
    };
    write_frame(&mut w, &hello).map_err(|e| e.to_string())?;
    w.flush().map_err(|e| e.to_string())?;
    let (ctx, crx) = crossbeam_channel::unbounded::<C2S>();
    let (stx, srx) = crossbeam_channel::unbounded::<S2C>();
    std::thread::Builder::new()
        .name("net-lecture".into())
        .spawn(move || {
            let mut r = BufReader::with_capacity(1 << 16, read_half);
            loop {
                match read_frame::<S2C, _>(&mut r) {
                    Ok(m) => {
                        if stx.send(m).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = stx.send(S2C::Disconnect { reason: format!("Connexion perdue : {e}") });
                        break;
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    std::thread::Builder::new()
        .name("net-écriture".into())
        .spawn(move || {
            while let Ok(m) = crx.recv() {
                let quit = matches!(m, C2S::Disconnect);
                if write_frame(&mut w, &m).is_err() {
                    break;
                }
                // Regroupe les messages en attente avant de vider le tampon.
                while let Ok(m2) = crx.try_recv() {
                    if write_frame(&mut w, &m2).is_err() {
                        return;
                    }
                }
                if w.flush().is_err() || quit {
                    let _ = w.get_ref().shutdown(std::net::Shutdown::Both);
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Link { tx: ctx, rx: srx, keep: None })
}

/// Graine depuis un texte : nombre si possible, sinon `String.hashCode` Java (comme vanilla).
pub fn seed_from_text(s: &str) -> i64 {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() {
        return n;
    }
    let mut h: i32 = 0;
    for c in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(c as i32);
    }
    h as i64
}

/// Résumé d'un monde pour l'écran de sélection.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSummary {
    pub folder: String,
    pub name: String,
    /// Dernière partie (ms depuis l'époque Unix).
    pub last_played: u64,
    pub game_mode: voxel_core::GameMode,
    pub hardcore: bool,
    pub cheats: bool,
}

/// Paramètres de création d'un monde.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWorld {
    pub name: String,
    pub seed: i64,
    pub game_mode: voxel_core::GameMode,
    pub hardcore: bool,
    pub difficulty: voxel_core::Difficulty,
    pub cheats: bool,
}

/// Serveur intégré en cours d'exécution.
pub struct Integrated {
    inner: integrated::Handle,
}

impl Integrated {
    /// Ouvre le monde au réseau local ; renvoie le port.
    pub fn open_to_lan(&mut self, port: u16) -> Result<u16, String> {
        integrated::open_to_lan(&mut self.inner, port)
    }
    pub fn lan_supported() -> bool {
        integrated::LAN
    }
    /// Arrête le serveur (sauvegarde).
    pub fn shutdown(self) {
        integrated::shutdown(self.inner)
    }
}

/// Le serveur intégré est-il disponible dans cette compilation ?
pub fn integrated_available() -> bool {
    integrated::AVAILABLE
}

pub fn start_integrated(world_dir: &Path, new: Option<&NewWorld>, username: &str, view_distance: u8) -> Result<(Integrated, Link), String> {
    let (inner, link) = integrated::start(world_dir, new, username, view_distance)?;
    Ok((Integrated { inner }, link))
}

pub fn list_worlds(saves: &Path) -> Vec<WorldSummary> {
    let mut v = integrated::list(saves);
    v.sort_by_key(|w| std::cmp::Reverse(w.last_played));
    v
}

/// Nom de dossier sûr et unique pour un nouveau monde (`FileNameUtil.getNextUniqueName`).
pub fn unique_folder(saves: &Path, name: &str) -> String {
    // Même assainissement que le serveur (`storage::sanitize_folder_name`).
    let base = voxel_server::storage::sanitize_folder_name(name);
    let mut candidate = base.clone();
    let mut n = 1;
    while saves.join(&candidate).exists() {
        candidate = format!("{base} ({n})");
        n += 1;
    }
    candidate
}

pub fn delete_world(saves: &Path, folder: &str) -> Result<(), String> {
    integrated::delete(saves, folder)
}

/// Adaptateur vers `voxel_server` (serveur intégré, liste et suppression des mondes).
mod integrated {
    use super::{Link, NewWorld, WorldSummary};
    use std::path::Path;

    pub const AVAILABLE: bool = true;
    pub const LAN: bool = true;
    pub type Handle = voxel_server::IntegratedServer;

    pub fn start(dir: &Path, new: Option<&NewWorld>, user: &str, vd: u8) -> Result<(Handle, Link), String> {
        let mut ws = voxel_server::WorldSettings { username: user.to_string(), view_distance: vd, ..Default::default() };
        let mut dir = dir.to_path_buf();
        if let Some(n) = new {
            ws.name = n.name.clone();
            ws.seed = Some(n.seed);
            ws.game_mode = n.game_mode;
            ws.difficulty = n.difficulty;
            ws.allow_cheats = n.cheats;
            ws.hardcore = n.hardcore;
            if !dir.join("level.json").exists() {
                let saves = dir.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                dir = voxel_server::create_world(&saves, &ws).map_err(|e| e.to_string())?;
            }
        }
        let (srv, link) = voxel_server::start_integrated(&dir, ws).map_err(|e| e.to_string())?;
        let (tx, rx) = (link.tx.clone(), link.rx.clone());
        Ok((srv, Link { tx, rx, keep: Some(Box::new(link)) }))
    }
    pub fn open_to_lan(h: &mut Handle, port: u16) -> Result<u16, String> {
        h.open_to_lan(port).map(|a| a.port()).map_err(|e| e.to_string())
    }
    pub fn shutdown(h: Handle) {
        if let Err(e) = h.shutdown() {
            log::warn!("arrêt du serveur intégré : {e}");
        }
    }
    pub fn list(saves: &Path) -> Vec<WorldSummary> {
        voxel_server::list_worlds(saves)
            .into_iter()
            .map(|w| WorldSummary {
                folder: w.folder,
                name: w.name,
                last_played: w.last_played,
                game_mode: w.game_mode,
                hardcore: w.hardcore,
                cheats: w.allow_cheats,
            })
            .collect()
    }
    pub fn delete(saves: &Path, folder: &str) -> Result<(), String> {
        voxel_server::delete_world(saves, folder).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_like_vanilla() {
        assert_eq!(seed_from_text("123"), 123);
        assert_eq!(seed_from_text("-5"), -5);
        // "hello".hashCode() == 99162322 en Java.
        assert_eq!(seed_from_text("hello"), 99_162_322);
    }

    #[test]
    fn address_parsing() {
        assert_eq!(parse_address("localhost"), Ok(("localhost".into(), DEFAULT_PORT)));
        assert_eq!(parse_address(" 192.168.1.5:25575 "), Ok(("192.168.1.5".into(), 25575)));
        assert_eq!(parse_address("[::1]:4000"), Ok(("::1".into(), 4000)));
        assert_eq!(parse_address("[::1]"), Ok(("::1".into(), DEFAULT_PORT)));
        assert!(parse_address("hote:99999").is_err());
        assert!(parse_address(":25").is_err());
        assert!(parse_address("").is_err());
    }

    #[test]
    fn tcp_connect_sends_hello_and_relays_frames() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let hello: C2S = read_frame(&mut s).unwrap();
            write_frame(&mut s, &S2C::KeepAlive { id: 42 }).unwrap();
            let back: C2S = read_frame(&mut s).unwrap();
            (hello, back)
        });
        let link = connect_tcp(&format!("127.0.0.1:{port}"), "Alex", 8, "secret", Vec::new()).unwrap();
        assert_eq!(link.rx.recv_timeout(Duration::from_secs(5)).unwrap(), S2C::KeepAlive { id: 42 });
        link.tx.send(C2S::KeepAlive { id: 42 }).unwrap();
        let (hello, back) = srv.join().unwrap();
        assert!(
            matches!(hello, C2S::Hello { ref username, view_distance: 8, ref password, .. } if username == "Alex" && password == "secret")
        );
        assert_eq!(back, C2S::KeepAlive { id: 42 });
        // Fermeture côté serveur -> Disconnect lisible.
        assert!(matches!(link.rx.recv_timeout(Duration::from_secs(5)), Ok(S2C::Disconnect { .. })));
    }

    #[test]
    fn unique_folder_names() {
        let dir = std::env::temp_dir().join(format!("fc-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Nouveau monde")).unwrap();
        assert_eq!(unique_folder(&dir, "Nouveau monde"), "Nouveau monde (1)");
        assert_eq!(unique_folder(&dir, "a/b"), "a_b");
        assert!(!unique_folder(&dir, "..").contains(".."));
        assert!(delete_world(&dir, "../x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
