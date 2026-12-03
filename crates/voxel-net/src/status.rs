//! Ping de statut pour la liste multijoueur (équivalent de `CHandshake` + `CServerQuery` vanilla).
//!
//! Format volontairement **indépendant du protocole interne** (qui change d'une version à l'autre),
//! pour que la liste puisse afficher « Version incompatible » : le client envoie seulement l'en-tête
//! `STATUS_MAGIC` (4 octets, à la place d'une longueur de trame), le serveur répond `[u32 LE longueur]`
//! suivi d'un JSON `ServerStatus`, puis ferme la connexion.
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// En-tête de sonde (jamais une longueur de trame valide : bien au-delà de la taille maximale).
pub const STATUS_MAGIC: u32 = 0xFFFF_FFFE;
/// Taille maximale de la réponse JSON.
pub const MAX_STATUS_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerStatus {
    /// Message du jour (`motd`).
    pub motd: String,
    pub online: u32,
    pub max: u32,
    /// Pseudos de quelques joueurs connectés (12 au plus, comme vanilla).
    pub sample: Vec<String>,
    /// Version du protocole interne du serveur.
    pub protocol: u32,
    /// Nom lisible de la version (« Ferrocube 0.1 (Java 1.16.5) »).
    pub version: String,
    /// Comptes avec mot de passe exigés.
    pub password: bool,
}

/// Écrit la réponse de statut (côté serveur).
pub fn write_status<W: Write>(w: &mut W, status: &ServerStatus) -> std::io::Result<()> {
    let mut json = serde_json::to_vec(status).map_err(std::io::Error::other)?;
    json.truncate(MAX_STATUS_BYTES);
    w.write_all(&(json.len() as u32).to_le_bytes())?;
    w.write_all(&json)?;
    w.flush()
}

/// Lit une réponse de statut bornée (côté client).
pub fn read_status<R: Read>(r: &mut R) -> std::io::Result<ServerStatus> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_STATUS_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "réponse de statut trop grande"));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    serde_json::from_slice(&buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Interroge un serveur : (statut, ping en ms). Délai total borné par `timeout`.
pub fn query_status<A: ToSocketAddrs>(addr: A, timeout: Duration) -> std::io::Result<(ServerStatus, u32)> {
    let t0 = Instant::now();
    let a = addr.to_socket_addrs()?.next().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "adresse introuvable"))?;
    let mut s = TcpStream::connect_timeout(&a, timeout)?;
    let ping = t0.elapsed().as_millis().min(u32::MAX as u128) as u32;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    s.write_all(&STATUS_MAGIC.to_le_bytes())?;
    let st = read_status(&mut s)?;
    Ok((st, ping))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_roundtrip_and_bound() {
        let st = ServerStatus {
            motd: "Bienvenue".into(),
            online: 2,
            max: 20,
            sample: vec!["Kofu".into(), "Bob".into()],
            protocol: 6,
            version: "Ferrocube".into(),
            password: true,
        };
        let mut buf = Vec::new();
        write_status(&mut buf, &st).unwrap();
        assert_eq!(read_status(&mut buf.as_slice()).unwrap(), st);
        let mut big = (MAX_STATUS_BYTES as u32 + 1).to_le_bytes().to_vec();
        big.extend([0u8; 8]);
        assert!(read_status(&mut big.as_slice()).is_err());
    }
}
