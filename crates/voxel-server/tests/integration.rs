//! Tests d'intégration réels : serveur headless sur port TCP éphémère, deux clients,
//! refus de trames/versions, reconnexion, redémarrage et corruption de région.
use glam::{DVec3, Vec3};
use rustc_hash::FxHashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Direction, GameMode, Hand, ItemStack};
use voxel_net::{read_frame, write_frame, LoginInfo, C2S, PROTOCOL_VERSION, S2C};
use voxel_server::{connect_tcp, start_integrated, ClientLink, ConnectError, Server, ServerOptions, WorldSettings};

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fc-it-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Client de test : applique les messages à une copie locale du monde.
struct Client {
    link: ClientLink,
    login: Option<LoginInfo>,
    chunks: FxHashMap<ChunkPos, Chunk>,
    pos: DVec3,
    window0: Vec<ItemStack>,
    block_updates: Vec<(BlockPos, u16)>,
    disconnect: Option<String>,
}

impl Client {
    fn new(link: ClientLink) -> Self {
        Self {
            link,
            login: None,
            chunks: FxHashMap::default(),
            pos: DVec3::ZERO,
            window0: Vec::new(),
            block_updates: Vec::new(),
            disconnect: None,
        }
    }
    fn handle(&mut self, m: S2C) {
        match m {
            S2C::Login(l) => {
                self.pos = l.pos;
                self.login = Some(l);
            }
            S2C::ChunkData { pos, data } => {
                let raw = lz4_flex::decompress_size_prepended(&data).expect("lz4");
                self.chunks.insert(pos, Chunk::decode(pos, &raw).expect("chunk"));
            }
            S2C::UnloadChunk { pos } => {
                self.chunks.remove(&pos);
            }
            S2C::BlockUpdate { pos, state } => self.apply(pos, state),
            S2C::MultiBlockUpdate { updates } => {
                for (p, s) in updates {
                    self.apply(p, s);
                }
            }
            S2C::PlayerPosition { pos, teleport_id, .. } => {
                self.pos = pos;
                let _ = self.link.tx.send(C2S::TeleportAck { id: teleport_id });
            }
            S2C::WindowItems { window: 0, slots, .. } => self.window0 = slots,
            S2C::SetSlot { window: 0, slot, stack } => {
                if let Some(s) = self.window0.get_mut(slot as usize) {
                    *s = stack;
                }
            }
            S2C::Disconnect { reason } => self.disconnect = Some(reason),
            _ => {}
        }
    }
    fn apply(&mut self, p: BlockPos, s: u16) {
        self.block_updates.push((p, s));
        if let Some(c) = self.chunks.get_mut(&p.chunk()) {
            c.set_at(p, s);
        }
    }
    fn pump(&mut self) -> bool {
        let mut alive = true;
        loop {
            match self.link.rx.try_recv() {
                Ok(m) => self.handle(m),
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                Err(_) => {
                    alive = false;
                    break;
                }
            }
        }
        alive
    }
    fn wait(&mut self, secs: u64, mut pred: impl FnMut(&Client) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            match self.link.rx.recv_timeout(Duration::from_millis(20)) {
                Ok(m) => self.handle(m),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(_) => return pred(self),
            }
            self.pump();
            if pred(self) {
                return true;
            }
        }
        pred(self)
    }
    fn feet(&self) -> BlockPos {
        BlockPos::from_vec(self.pos)
    }
    fn block(&self, p: BlockPos) -> Option<u16> {
        self.chunks.get(&p.chunk()).map(|c| c.get_at(p))
    }
}

fn creative_settings(name: &str) -> WorldSettings {
    WorldSettings {
        name: "Test".into(),
        seed: Some(12345),
        game_mode: GameMode::Creative,
        username: name.into(),
        view_distance: 3,
        ..Default::default()
    }
}

/// Démarre un serveur dédié headless sur un port éphémère (boucle locale).
fn start_tcp_server(dir: &Path) -> (std::net::SocketAddr, Arc<voxel_server::server::Control>, std::thread::JoinHandle<()>) {
    let opts = ServerOptions { view_distance: 4, max_players: 4, cheats_for_all: true, ..Default::default() };
    let mut srv = Server::open(dir, &creative_settings("Admin"), opts).expect("serveur");
    let addr = srv.bind("127.0.0.1:0".parse().unwrap()).expect("bind");
    let control = srv.control();
    let c2 = control.clone();
    let t = std::thread::spawn(move || srv.run(c2));
    (addr, control, t)
}

fn stop(control: &voxel_server::server::Control, t: std::thread::JoinHandle<()>) {
    control.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    t.join().unwrap();
}

#[test]
fn two_tcp_clients_see_each_others_blocks() {
    let dir = tmp("two");
    let (addr, control, t) = start_tcp_server(&dir);
    let mut a = Client::new(connect_tcp(addr, "Alice", 3).expect("A connecté"));
    let mut b = Client::new(connect_tcp(addr, "Bob", 3).expect("B connecté"));
    assert!(a.wait(10, |c| c.login.is_some()));
    assert!(b.wait(10, |c| c.login.is_some()));
    let feet = a.feet();
    let target = feet.offset(2, -1, 0);
    assert!(a.wait(30, |c| c.chunks.contains_key(&target.chunk())), "A reçoit le chunk de spawn");
    assert!(b.wait(30, |c| c.chunks.contains_key(&target.chunk())), "B reçoit le chunk de spawn");
    // Créatif : pierre dans la barre rapide, puis pose.
    a.link.tx.send(C2S::CreativeSetSlot { slot: 36, stack: ItemStack::of("stone", 64) }).unwrap();
    a.link
        .tx
        .send(C2S::UseItemOn { pos: target, face: Direction::Up, cursor: Vec3::new(0.5, 1.0, 0.5), hand: Hand::Main, inside: false })
        .unwrap();
    let stone = registry().default_state("stone");
    let placed = |c: &Client| c.block_updates.iter().any(|(p, s)| *s == stone && (*p == target || *p == target.up()));
    assert!(b.wait(10, placed), "B reçoit le BlockUpdate de A ; reçus : {:?}", b.block_updates);
    assert!(a.wait(5, placed), "A reçoit la confirmation");
    // Action hors de portée refusée : bloc à 20 blocs.
    let far = feet.offset(20, -1, 0);
    a.link
        .tx
        .send(C2S::UseItemOn { pos: far, face: Direction::Up, cursor: Vec3::new(0.5, 1.0, 0.5), hand: Hand::Main, inside: false })
        .unwrap();
    a.link.tx.send(C2S::Dig { action: voxel_net::DigAction::Start, pos: far, face: Direction::Up }).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    b.pump();
    assert!(!b.block_updates.iter().any(|(p, _)| *p == far || *p == far.up()), "hors de portée : aucune modification diffusée");
    // B voit A comme entité joueur (apparition).
    drop(a);
    drop(b);
    stop(&control, t);
    let _ = std::fs::remove_dir_all(&dir);
}

fn read_disconnect(stream: &mut TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    loop {
        match read_frame::<S2C, _>(stream) {
            Ok(S2C::Disconnect { reason }) => return Some(reason),
            Ok(_) => continue,
            Err(_) => return None,
        }
    }
}

#[test]
fn oversized_frame_and_bad_hello_disconnect_cleanly() {
    let dir = tmp("bad");
    let (addr, control, t) = start_tcp_server(&dir);
    // Mauvaise version de protocole : raison lisible.
    let mut s = TcpStream::connect(addr).unwrap();
    write_frame(
        &mut s,
        &C2S::Hello {
            protocol: PROTOCOL_VERSION + 99,
            registry_hash: registry().hash(),
            username: "Mallory".into(),
            view_distance: 4,
            password: String::new(),
            skin: Vec::new(),
        },
    )
    .unwrap();
    let r = read_disconnect(&mut s).expect("Disconnect attendu");
    assert!(r.contains("Version de protocole"), "{r}");
    // Registry différent.
    let mut s = TcpStream::connect(addr).unwrap();
    write_frame(
        &mut s,
        &C2S::Hello {
            protocol: PROTOCOL_VERSION,
            registry_hash: 1,
            username: "Mallory".into(),
            view_distance: 4,
            password: String::new(),
            skin: Vec::new(),
        },
    )
    .unwrap();
    assert!(read_disconnect(&mut s).unwrap().contains("registry"));
    // Nom invalide via l'API client : erreur lisible.
    match connect_tcp(addr, "../../etc", 4) {
        Err(ConnectError::Refused(r)) => assert!(r.contains("Nom invalide"), "{r}"),
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("nom invalide accepté"),
    }
    // Trame surdimensionnée avant le Hello.
    let mut s = TcpStream::connect(addr).unwrap();
    s.write_all(&u32::MAX.to_le_bytes()).unwrap();
    let r = read_disconnect(&mut s).expect("Disconnect");
    assert!(r.contains("trop grande"), "{r}");
    // Trame surdimensionnée après connexion : le serveur coupe proprement avec une raison.
    let mut s = TcpStream::connect(addr).unwrap();
    write_frame(
        &mut s,
        &C2S::Hello {
            protocol: PROTOCOL_VERSION,
            registry_hash: registry().hash(),
            username: "Eve".into(),
            view_distance: 2,
            password: String::new(),
            skin: Vec::new(),
        },
    )
    .unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let first: S2C = read_frame(&mut s).unwrap();
    assert!(matches!(first, S2C::Login(_)));
    s.write_all(&(64u32 * 1024 * 1024).to_le_bytes()).unwrap();
    s.write_all(&[0u8; 16]).unwrap();
    let r = read_disconnect(&mut s).expect("Disconnect après trame géante");
    assert!(r.contains("trop grande"), "{r}");
    // Fin de flux partielle (en-tête tronqué) : pas de panique, le serveur continue.
    let mut s = TcpStream::connect(addr).unwrap();
    s.write_all(&[5, 0]).unwrap();
    drop(s);
    let ok = connect_tcp(addr, "Trent", 2);
    assert!(ok.is_ok(), "le serveur accepte encore des connexions");
    let mut buf = [0u8; 1];
    let _ = (&TcpStream::connect(addr).unwrap()).read(&mut buf);
    drop(ok);
    stop(&control, t);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reconnect_restores_inventory() {
    let dir = tmp("reco");
    let (addr, control, t) = start_tcp_server(&dir);
    let mut a = Client::new(connect_tcp(addr, "Carol", 2).unwrap());
    assert!(a.wait(10, |c| c.login.is_some() && !c.window0.is_empty()));
    a.link.tx.send(C2S::CreativeSetSlot { slot: 40, stack: ItemStack::of("diamond", 7) }).unwrap();
    a.link.tx.send(C2S::Disconnect).unwrap();
    assert!(a.wait(10, |c| c.disconnect.is_some()));
    drop(a);
    std::thread::sleep(Duration::from_millis(200));
    let mut a = Client::new(connect_tcp(addr, "Carol", 2).unwrap());
    assert!(a.wait(10, |c| c.window0.len() == 46), "inventaire reçu");
    assert_eq!(a.window0[40].name(), "diamond");
    assert_eq!(a.window0[40].count, 7);
    drop(a);
    stop(&control, t);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restart_keeps_placed_block_and_survives_region_corruption() {
    let dir = tmp("restart");
    let settings = creative_settings("Dave");
    let (srv, link) = start_integrated(&dir, settings.clone()).expect("solo");
    let mut c = Client::new(link);
    assert!(c.wait(10, |c| c.login.is_some()));
    let target = c.feet().offset(2, 3, 1);
    assert!(c.wait(30, |c| c.chunks.contains_key(&target.chunk())));
    c.link.tx.send(C2S::CreativeSetSlot { slot: 36, stack: ItemStack::of("gold_block", 1) }).unwrap();
    c.link
        .tx
        .send(C2S::UseItemOn { pos: target, face: Direction::Up, cursor: Vec3::new(0.5, 1.0, 0.5), hand: Hand::Main, inside: false })
        .unwrap();
    let gold = registry().default_state("gold_block");
    assert!(c.wait(10, |c| c.block_updates.iter().any(|(_, s)| *s == gold)));
    let placed_at = c.block_updates.iter().find(|(_, s)| *s == gold).unwrap().0;
    drop(c);
    srv.shutdown().expect("arrêt sauvegardé");
    assert!(dir.join("level.json").exists());
    assert!(dir.join("playerdata").join("dave.json").exists());
    // Redémarrage : le bloc est relu depuis la région.
    let (srv, link) = start_integrated(&dir, settings.clone()).expect("redémarrage");
    let mut c = Client::new(link);
    assert!(c.wait(30, |c| c.block(placed_at).is_some()), "chunk reçu après redémarrage");
    assert_eq!(c.block(placed_at), Some(gold), "bloc posé retrouvé");
    drop(c);
    srv.shutdown().unwrap();
    // Corruption de toutes les régions : erreur journalisée, chunk régénéré, pas de panique.
    let region_dir = dir.join("region");
    for e in std::fs::read_dir(&region_dir).unwrap().flatten() {
        let p = e.path();
        if p.extension().map(|x| x == "fcr").unwrap_or(false) {
            let mut d = std::fs::read(&p).unwrap();
            for b in d.iter_mut().skip(8).step_by(7) {
                *b ^= 0x5A;
            }
            std::fs::write(&p, d).unwrap();
        }
    }
    let (srv, link) = start_integrated(&dir, settings).expect("redémarrage après corruption");
    let mut c = Client::new(link);
    assert!(c.wait(30, |c| c.block(placed_at).is_some()), "chunk régénéré envoyé");
    assert_ne!(c.block(placed_at), Some(gold), "chunk corrompu régénéré (bloc perdu, attendu)");
    drop(c);
    srv.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn world_list_create_delete() {
    let saves = tmp("saves");
    let s = WorldSettings { name: "Mon Monde/../x".into(), seed: Some(42), ..Default::default() };
    let a = voxel_server::create_world(&saves, &s).unwrap();
    let b = voxel_server::create_world(&saves, &s).unwrap();
    assert_ne!(a, b, "dossier unique");
    assert!(a.starts_with(&saves));
    let list = voxel_server::list_worlds(&saves);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].seed, 42);
    assert_eq!(list[0].version, "1.16.5");
    assert!(voxel_server::delete_world(&saves, "..").is_err());
    voxel_server::delete_world(&saves, &list[0].folder).unwrap();
    assert_eq!(voxel_server::list_worlds(&saves).len(), 1);
    let _ = std::fs::remove_dir_all(&saves);
}

#[test]
fn accounts_require_password_then_register_and_check() {
    let dir = tmp("auth");
    let opts = ServerOptions {
        view_distance: 2,
        max_players: 4,
        accounts_file: Some(dir.join("accounts.json")),
        require_password: true,
        ..Default::default()
    };
    let mut srv = Server::open(&dir.join("world"), &creative_settings("Admin"), opts).expect("serveur");
    let addr = srv.bind("127.0.0.1:0".parse().unwrap()).expect("bind");
    let control = srv.control();
    let c2 = control.clone();
    let t = std::thread::spawn(move || srv.run(c2));
    let refused = |r: Result<ClientLink, ConnectError>| match r {
        Err(ConnectError::Refused(m)) => m,
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("connexion acceptée"),
    };
    let m = refused(voxel_server::connect_tcp(addr, "Kofu", 2));
    assert!(m.starts_with(voxel_net::AUTH_PREFIX) && m.contains("mot de passe"), "{m}");
    let a = voxel_server::connect_tcp_with_password(addr, "Kofu", 2, "motdepasse").expect("inscription");
    drop(a);
    std::thread::sleep(Duration::from_millis(300));
    let m = refused(voxel_server::connect_tcp_with_password(addr, "kofu", 2, "autre"));
    assert_eq!(m, format!("{}Mot de passe incorrect", voxel_net::AUTH_PREFIX));
    let ok = voxel_server::connect_tcp_with_password(addr, "Kofu", 2, "motdepasse");
    assert!(ok.is_ok(), "bon mot de passe accepté");
    let saved = std::fs::read_to_string(dir.join("accounts.json")).unwrap();
    assert!(saved.contains("kofu") && !saved.contains("motdepasse"));
    drop(ok);
    // Launcher : demandes de compte hors partie (voxel_net::account).
    use voxel_net::account::{request, AccountAction, AccountRequest};
    let ask = |action, user: &str, password: &str, new_password: &str| {
        request(
            addr,
            &AccountRequest { action, username: user.into(), password: password.into(), new_password: new_password.into() },
            Duration::from_secs(10),
        )
        .expect("réponse de compte")
    };
    let r = ask(AccountAction::Register, "Kofu", "nimporte", "");
    assert!(!r.ok && r.message.contains("déjà un compte"), "{r:?}");
    let r = ask(AccountAction::Register, "Lanceur", "secret12", "");
    assert!(r.ok, "{r:?}");
    assert!(!ask(AccountAction::Check, "Lanceur", "mauvais1", "").ok);
    assert!(ask(AccountAction::Check, "lanceur", "secret12", "").ok);
    assert!(!ask(AccountAction::Register, "../x", "secret12", "").ok, "pseudo invalide");
    assert!(ask(AccountAction::ChangePassword, "Lanceur", "secret12", "neuf1234").ok);
    // Le compte créé par le launcher sert ensuite à entrer dans le monde.
    let m = refused(voxel_server::connect_tcp_with_password(addr, "Lanceur", 2, "secret12"));
    assert_eq!(m, format!("{}Mot de passe incorrect", voxel_net::AUTH_PREFIX));
    assert!(voxel_server::connect_tcp_with_password(addr, "Lanceur", 2, "neuf1234").is_ok());
    // Le ping de statut fonctionne toujours à côté.
    let (st, _) = voxel_net::status::query_status(addr, Duration::from_secs(5)).expect("statut");
    assert!(st.password);
    stop(&control, t);
    let _ = std::fs::remove_dir_all(&dir);
}

/// PNG 64x64 minimal valide (en-tête seulement : le serveur ne décode pas l'image).
fn fake_skin() -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&64u32.to_be_bytes());
    v.extend_from_slice(&64u32.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    v
}

#[test]
fn skins_are_sent_to_other_players() {
    let dir = tmp("skin");
    let (addr, control, t) = start_tcp_server(&dir);
    let mut s = TcpStream::connect(addr).unwrap();
    write_frame(
        &mut s,
        &C2S::Hello {
            protocol: PROTOCOL_VERSION,
            registry_hash: registry().hash(),
            username: "Peau".into(),
            view_distance: 2,
            password: String::new(),
            skin: fake_skin(),
        },
    )
    .unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    assert!(matches!(read_frame::<S2C, _>(&mut s).unwrap(), S2C::Login(_)));
    let b = Client::new(connect_tcp(addr, "Bob", 2).expect("B"));
    let mut got = None;
    let end = Instant::now() + Duration::from_secs(10);
    while got.is_none() && Instant::now() < end {
        if let Ok(S2C::PlayerSkin { name, png }) = b.link.rx.recv_timeout(Duration::from_millis(50)) {
            got = Some((name, png));
        }
    }
    let (name, png) = got.expect("B reçoit la skin de Peau");
    assert_eq!((name.as_str(), png), ("Peau", fake_skin()));
    drop(s);
    drop(b);
    stop(&control, t);
    let _ = std::fs::remove_dir_all(&dir);
}
