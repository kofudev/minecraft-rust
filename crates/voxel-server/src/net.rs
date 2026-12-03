//! Connexions : liens mémoire (solo) et TCP (LAN / dédié), handshake, limites.
use crate::storage::valid_username;
use crossbeam_channel::{bounded, unbounded, Receiver, Sender, TrySendError};
use std::io::{BufWriter, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use voxel_core::registry;
use voxel_net::{read_frame, read_frame_limited, write_frame, FrameError, C2S, MAX_C2S_FRAME_SIZE, PROTOCOL_VERSION, S2C};

/// Délai sans aucun message avant déconnexion (keepalive vanilla : 30 s).
pub const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Délai pour recevoir le `Hello`.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Messages client par seconde au-delà desquels la connexion est coupée.
pub const MAX_PACKETS_PER_SECOND: u32 = 500;
/// File d'envoi bornée vers un pair distant (au-delà : pair trop lent, déconnecté).
pub const SEND_QUEUE: usize = 16384;
/// File de réception bornée (contre-pression TCP).
pub const RECV_QUEUE: usize = 1024;
/// Distance de vue maximale acceptée.
pub const MAX_VIEW_DISTANCE: u8 = 32;

/// Extrémité client d'une connexion (solo ou TCP) : `tx` envoie au serveur, `rx` reçoit.
/// Le premier message reçu est `S2C::Login` (ou `S2C::Disconnect`). Les `KeepAlive` TCP sont
/// gérés automatiquement. Fermer : envoyer `C2S::Disconnect` puis abandonner le lien.
pub struct ClientLink {
    pub tx: Sender<C2S>,
    pub rx: Receiver<S2C>,
    _guard: Option<Arc<StreamGuard>>,
}

impl ClientLink {
    pub(crate) fn local(tx: Sender<C2S>, rx: Receiver<S2C>) -> Self {
        Self { tx, rx, _guard: None }
    }
}

/// Ferme le socket quand le dernier propriétaire disparaît.
pub(crate) struct StreamGuard(TcpStream);
impl Drop for StreamGuard {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("connexion impossible : {0}")]
    Io(#[from] std::io::Error),
    #[error("refusé par le serveur : {0}")]
    Refused(String),
    #[error("protocole : {0}")]
    Protocol(String),
}

/// Extrémité serveur d'une connexion.
pub(crate) struct Conn {
    pub tx: Sender<S2C>,
    pub rx: Receiver<C2S>,
    pub remote: Option<SocketAddr>,
    /// Raison de fermeture détectée par le lecteur (trame invalide, cadence...).
    pub reason: Arc<Mutex<Option<String>>>,
    /// Garde du socket (fermé quand la session est abandonnée).
    pub _stream: Option<Arc<StreamGuard>>,
}

impl Conn {
    pub fn is_local(&self) -> bool {
        self.remote.is_none()
    }
    /// Envoi non bloquant ; `false` si le pair est trop lent ou parti.
    pub fn send(&self, m: S2C) -> bool {
        match self.tx.try_send(m) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => false,
            Err(TrySendError::Disconnected(_)) => false,
        }
    }
    pub fn close_reason(&self) -> Option<String> {
        self.reason.lock().ok().and_then(|r| r.clone())
    }
}

/// Connexion authentifiée en attente d'entrée en jeu.
pub(crate) struct PendingLogin {
    pub username: String,
    pub view_distance: u8,
    /// Skin PNG 64x64 validée (vide = skin par défaut).
    pub skin: Vec<u8>,
    pub conn: Conn,
}

/// Lien mémoire pour le joueur local.
pub(crate) fn local_pair() -> (ClientLink, Conn) {
    let (c2s_tx, c2s_rx) = bounded(4096);
    let (s2c_tx, s2c_rx) = unbounded();
    (ClientLink::local(c2s_tx, s2c_rx), Conn { tx: s2c_tx, rx: c2s_rx, remote: None, reason: Arc::new(Mutex::new(None)), _stream: None })
}

/// Statut public du serveur (liste multijoueur), mis à jour par le thread de simulation.
pub type SharedStatus = Arc<Mutex<voxel_net::status::ServerStatus>>;

/// Contenu utile d'un `Hello` accepté.
pub(crate) struct HelloInfo {
    pub username: String,
    pub view_distance: u8,
    pub password: String,
    pub skin: Vec<u8>,
}

/// Valide un `Hello` ; renvoie ses informations ou la raison du refus. Une skin invalide est ignorée.
pub(crate) fn check_hello(msg: &C2S) -> Result<HelloInfo, String> {
    match msg {
        C2S::Hello { protocol, registry_hash, username, view_distance, password, skin } => {
            if *protocol != PROTOCOL_VERSION {
                return Err(format!("Version de protocole incompatible (serveur {PROTOCOL_VERSION}, client {protocol})"));
            }
            if *registry_hash != registry().hash() {
                return Err("Données de jeu incompatibles (registry différent)".into());
            }
            if !valid_username(username) {
                return Err("Nom invalide : 3 à 16 caractères parmi A-Z, a-z, 0-9 et _".into());
            }
            if password.len() > 4 * crate::accounts::MAX_PASSWORD {
                return Err("Mot de passe trop long".into());
            }
            let skin = if skin.is_empty() || voxel_net::is_skin_png(skin) {
                skin.clone()
            } else {
                log::warn!("skin de {username} ignorée (PNG 64x64 de 32 Kio au plus attendu)");
                Vec::new()
            };
            Ok(HelloInfo {
                username: username.clone(),
                view_distance: (*view_distance).clamp(2, MAX_VIEW_DISTANCE),
                password: password.clone(),
                skin,
            })
        }
        _ => Err("Premier message attendu : Hello".into()),
    }
}

/// Écoute TCP. Chaque connexion valide est transmise au serveur via `logins`.
pub(crate) struct Listener {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn bind(
        addr: SocketAddr,
        logins: Sender<PendingLogin>,
        accounts: Arc<crate::accounts::Accounts>,
        status: SharedStatus,
    ) -> std::io::Result<Self> {
        let l = TcpListener::bind(addr)?;
        l.set_nonblocking(true)?;
        let addr = l.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::Builder::new().name("tcp-accept".into()).spawn(move || accept_loop(l, logins, s, accounts, status))?;
        log::info!("Écoute TCP sur {addr}");
        Ok(Self { addr, stop, thread: Some(thread) })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Nombre maximal de connexions TCP simultanées (threads lecteurs), handshake compris.
const MAX_CONNECTIONS: usize = 64;
static OPEN_CONNECTIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Décrémente le compteur de connexions à la fin du thread lecteur.
struct ConnSlot;
impl Drop for ConnSlot {
    fn drop(&mut self) {
        OPEN_CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Lecteur avec échéance globale (anti-slowloris : le Hello doit arriver en entier avant l'échéance).
struct DeadlineReader<'a> {
    stream: &'a mut TcpStream,
    deadline: Instant,
}
impl Read for DeadlineReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "délai du handshake dépassé"));
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buf)
    }
}

fn accept_loop(
    l: TcpListener,
    logins: Sender<PendingLogin>,
    stop: Arc<AtomicBool>,
    accounts: Arc<crate::accounts::Accounts>,
    status: SharedStatus,
) {
    while !stop.load(Ordering::Relaxed) {
        match l.accept() {
            Ok((mut stream, addr)) => {
                if OPEN_CONNECTIONS.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    OPEN_CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
                    // Pas de fermeture lente ici : ne jamais bloquer le thread d'acceptation.
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    let _ = write_frame(&mut stream, &S2C::Disconnect { reason: "Trop de connexions simultanées".into() });
                    let _ = stream.shutdown(Shutdown::Write);
                    continue;
                }
                let tx = logins.clone();
                let acc = accounts.clone();
                let st = status.clone();
                let spawned = std::thread::Builder::new().name(format!("conn-{addr}")).spawn(move || {
                    let _slot = ConnSlot;
                    handle_connection(stream, addr, tx, &acc, &st)
                });
                if spawned.is_err() {
                    OPEN_CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                log::warn!("accept : {e}");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// Traite une demande de compte du launcher (`voxel_net::account`) et renvoie la réponse à écrire.
fn account_request(stream: &mut TcpStream, addr: SocketAddr, accounts: &crate::accounts::Accounts) -> voxel_net::account::AccountReply {
    use voxel_net::account::{AccountAction, AccountReply};
    let req = match voxel_net::account::read_request(&mut DeadlineReader { stream, deadline: Instant::now() + HELLO_TIMEOUT }) {
        Ok(r) => r,
        Err(e) => return AccountReply { ok: false, message: format!("Demande invalide : {e}") },
    };
    let name = req.username.trim();
    if !crate::storage::valid_username(name) {
        return AccountReply { ok: false, message: "Pseudo invalide (3 à 16 caractères A-Z, a-z, 0-9, _)".into() };
    }
    let (result, done) = match req.action {
        AccountAction::Register => (accounts.register(name, &req.password), "Compte créé"),
        AccountAction::Check => (accounts.check(name, &req.password), "Mot de passe correct"),
        AccountAction::ChangePassword => (accounts.change_password(name, &req.password, &req.new_password), "Mot de passe changé"),
    };
    match result {
        Ok(()) => {
            log::info!("Compte de {name} ({addr}) : {done}");
            AccountReply { ok: true, message: done.into() }
        }
        Err(reason) => {
            log::info!("Demande de compte {:?} de {name} ({addr}) refusée : {reason}", req.action);
            AccountReply { ok: false, message: reason }
        }
    }
}

fn refuse(stream: &mut TcpStream, reason: &str) {
    log::info!("Connexion refusée : {reason}");
    let _ = write_frame(stream, &S2C::Disconnect { reason: reason.to_string() });
    if let Ok(s) = stream.try_clone() {
        graceful_close(s);
    } else {
        let _ = stream.shutdown(Shutdown::Both);
    }
}

/// Handshake puis boucle de lecture (le thread devient le lecteur de la connexion).
fn handle_connection(
    mut stream: TcpStream,
    addr: SocketAddr,
    logins: Sender<PendingLogin>,
    accounts: &crate::accounts::Accounts,
    status: &SharedStatus,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(HELLO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let hello = match read_frame_limited::<C2S, _>(
        &mut DeadlineReader { stream: &mut stream, deadline: Instant::now() + HELLO_TIMEOUT },
        MAX_C2S_FRAME_SIZE,
    ) {
        Ok(m) => m,
        // Ping de la liste multijoueur : statut JSON indépendant de la version du protocole.
        Err(FrameError::TooLarge(n)) if n == voxel_net::status::STATUS_MAGIC as usize => {
            let st = status.lock().map(|s| s.clone()).ok();
            if let Some(st) = st {
                let _ = voxel_net::status::write_status(&mut stream, &st);
            }
            return graceful_close(stream);
        }
        // Launcher : créer un compte, vérifier ou changer un mot de passe, sans entrer dans le monde.
        Err(FrameError::TooLarge(n)) if n == voxel_net::account::ACCOUNT_MAGIC as usize => {
            let reply = account_request(&mut stream, addr, accounts);
            if !reply.ok {
                // Ralentit les essais de mots de passe (comme à la connexion).
                std::thread::sleep(Duration::from_secs(1));
            }
            let _ = voxel_net::account::write_reply(&mut stream, &reply);
            return graceful_close(stream);
        }
        Err(FrameError::TooLarge(n)) => return refuse(&mut stream, &format!("Trame trop grande ({n} octets)")),
        Err(e) => return refuse(&mut stream, &format!("Handshake invalide : {e}")),
    };
    let HelloInfo { username, view_distance, password, skin } = match check_hello(&hello) {
        Ok(x) => x,
        Err(reason) => return refuse(&mut stream, &reason),
    };
    // Compte (serveur dédié avec mot de passe) : vérifié ici, hors du thread de simulation (Argon2 est lent).
    match accounts.authenticate(&username, &password) {
        Ok(crate::accounts::AuthOutcome::Registered) => log::info!("Compte créé pour {username}"),
        Ok(_) => {}
        Err(reason) => {
            log::info!("Connexion de {username} ({addr}) refusée : {reason}");
            // Ralentit les essais de mots de passe.
            std::thread::sleep(Duration::from_secs(1));
            return refuse(&mut stream, &format!("{}{reason}", voxel_net::AUTH_PREFIX));
        }
    }
    let (c2s_tx, c2s_rx) = bounded(RECV_QUEUE);
    let (s2c_tx, s2c_rx) = bounded::<S2C>(SEND_QUEUE);
    let reason = Arc::new(Mutex::new(None));
    let Ok(wstream) = stream.try_clone() else { return };
    let _ = std::thread::Builder::new().name(format!("conn-w-{addr}")).spawn(move || writer_loop(wstream, s2c_rx));
    // Pas de garde côté serveur : c'est l'écrivain qui ferme le socket, APRÈS avoir envoyé le dernier
    // message (Disconnect). Une garde qui coupait le socket à l'abandon de la session faisait la course
    // avec l'écrivain et perdait la raison de déconnexion (test réseau instable).
    let conn = Conn { tx: s2c_tx, rx: c2s_rx, remote: Some(addr), reason: reason.clone(), _stream: None };
    if logins.send(PendingLogin { username, view_distance, skin, conn }).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let mut window_start = Instant::now();
    let mut count = 0u32;
    loop {
        let msg = match read_frame_limited::<C2S, _>(&mut stream, MAX_C2S_FRAME_SIZE) {
            Ok(m) => m,
            Err(e) => {
                let r = match e {
                    FrameError::TooLarge(n) => format!("Trame trop grande ({n} octets)"),
                    FrameError::Io(io) if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                        "Délai dépassé".to_string()
                    }
                    FrameError::Io(io) if io.kind() == std::io::ErrorKind::UnexpectedEof => "Connexion fermée".to_string(),
                    FrameError::Io(io) => format!("Erreur réseau : {io}"),
                    FrameError::Invalid(s) => format!("Paquet invalide : {s}"),
                };
                if let Ok(mut g) = reason.lock() {
                    g.get_or_insert(r);
                }
                return;
            }
        };
        count += 1;
        if window_start.elapsed() >= Duration::from_secs(1) {
            window_start = Instant::now();
            count = 0;
        } else if count > MAX_PACKETS_PER_SECOND {
            if let Ok(mut g) = reason.lock() {
                g.get_or_insert("Trop de paquets".to_string());
            }
            return;
        }
        if matches!(msg, C2S::Hello { .. }) {
            continue;
        }
        if c2s_tx.send(msg).is_err() {
            return;
        }
    }
}

fn writer_loop(stream: TcpStream, rx: Receiver<S2C>) {
    let mut w = BufWriter::with_capacity(64 * 1024, stream);
    for msg in rx.iter() {
        if write_frame(&mut w, &msg).is_err() {
            break;
        }
        if rx.is_empty() && w.flush().is_err() {
            break;
        }
    }
    let _ = w.flush();
    if let Ok(s) = w.into_inner() {
        graceful_close(s);
    }
}

/// Fermeture propre : FIN après les données déjà écrites, puis lecture des octets restants du pair
/// (bornée à ~1 s) avant de fermer. Fermer un socket qui a encore des octets non lus envoie un RST,
/// et le pair peut alors perdre le dernier message (Disconnect) encore dans son tampon de réception.
fn graceful_close(mut s: TcpStream) {
    let _ = s.flush();
    let _ = s.shutdown(Shutdown::Write);
    let end = Instant::now() + Duration::from_secs(1);
    let mut buf = [0u8; 4096];
    while Instant::now() < end {
        let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    let _ = s.shutdown(Shutdown::Both);
}

/// Connexion à un serveur TCP (client) : handshake Hello/Login, threads lecteur/écrivain.
/// En cas de refus (version, registry, nom, serveur plein), renvoie la raison lisible.
pub fn connect_tcp<A: ToSocketAddrs>(addr: A, username: &str, view_distance: u8) -> Result<ClientLink, ConnectError> {
    connect_tcp_with_password(addr, username, view_distance, "")
}

/// Comme `connect_tcp`, avec le mot de passe du compte (serveur dédié qui en exige un).
pub fn connect_tcp_with_password<A: ToSocketAddrs>(
    addr: A,
    username: &str,
    view_distance: u8,
    password: &str,
) -> Result<ClientLink, ConnectError> {
    let addrs: Vec<SocketAddr> = addr.to_socket_addrs()?.collect();
    let mut last = None;
    let mut stream = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(5)) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last = Some(e),
        }
    }
    let mut stream = match stream {
        Some(s) => s,
        None => {
            return Err(ConnectError::Io(last.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "adresse introuvable"))))
        }
    };
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    write_frame(
        &mut stream,
        &C2S::Hello {
            protocol: PROTOCOL_VERSION,
            registry_hash: registry().hash(),
            username: username.to_string(),
            view_distance,
            password: password.to_string(),
            skin: Vec::new(),
        },
    )
    .map_err(|e| ConnectError::Protocol(e.to_string()))?;
    stream.flush()?;
    let first: S2C = read_frame(&mut stream).map_err(|e| ConnectError::Protocol(e.to_string()))?;
    match &first {
        S2C::Login(_) => {}
        S2C::Disconnect { reason } => return Err(ConnectError::Refused(reason.clone())),
        other => return Err(ConnectError::Protocol(format!("réponse inattendue : {other:?}").chars().take(200).collect())),
    }
    stream.set_read_timeout(Some(READ_TIMEOUT + Duration::from_secs(5)))?;
    let (c2s_tx, c2s_rx) = unbounded::<C2S>();
    let (s2c_tx, s2c_rx) = unbounded::<S2C>();
    let _ = s2c_tx.send(first);
    let wstream = stream.try_clone()?;
    let guard = Arc::new(StreamGuard(stream.try_clone()?));
    // Écrivain : messages du client + réponses KeepAlive automatiques.
    let (ka_tx, ka_rx) = unbounded::<C2S>();
    std::thread::Builder::new().name("client-writer".into()).spawn(move || {
        let mut w = BufWriter::new(wstream);
        loop {
            crossbeam_channel::select! {
                recv(c2s_rx) -> m => match m {
                    Ok(m) => { if write_frame(&mut w, &m).is_err() { break; } }
                    Err(_) => break,
                },
                recv(ka_rx) -> m => match m {
                    Ok(m) => { if write_frame(&mut w, &m).is_err() { break; } }
                    Err(_) => break,
                },
            }
            if c2s_rx.is_empty() && w.flush().is_err() {
                break;
            }
        }
        let _ = w.flush();
        if let Ok(s) = w.into_inner() {
            let _ = s.shutdown(Shutdown::Both);
        }
    })?;
    std::thread::Builder::new().name("client-reader".into()).spawn(move || loop {
        match read_frame::<S2C, _>(&mut stream) {
            Ok(S2C::KeepAlive { id }) => {
                let _ = ka_tx.send(C2S::KeepAlive { id });
            }
            Ok(m) => {
                let end = matches!(m, S2C::Disconnect { .. });
                if s2c_tx.send(m).is_err() || end {
                    break;
                }
            }
            Err(e) => {
                let _ = s2c_tx.send(S2C::Disconnect { reason: format!("Connexion perdue : {e}") });
                break;
            }
        }
    })?;
    Ok(ClientLink { tx: c2s_tx, rx: s2c_rx, _guard: Some(guard) })
}
