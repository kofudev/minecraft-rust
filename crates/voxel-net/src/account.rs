//! Gestion de compte hors partie (launcher) : créer un compte, vérifier un mot de passe, en changer.
//!
//! Même principe que le ping de statut (`status.rs`), **indépendant du protocole interne** : le client
//! envoie l'en-tête `ACCOUNT_MAGIC` (4 octets) puis `[u32 LE longueur][JSON AccountRequest]` ; le serveur
//! répond `[u32 LE longueur][JSON AccountReply]` et ferme. Le joueur n'entre pas dans le monde.
//! Comme le `Hello`, le mot de passe circule en clair (transport non chiffré).
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// En-tête de demande de compte (jamais une longueur de trame valide).
pub const ACCOUNT_MAGIC: u32 = 0xFFFF_FFFD;
/// Longueur minimale / maximale d'un mot de passe (en caractères), vérifiée par le serveur.
pub const MIN_PASSWORD: usize = 4;
pub const MAX_PASSWORD: usize = 64;
/// Taille maximale d'une demande ou d'une réponse JSON.
pub const MAX_ACCOUNT_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountAction {
    /// Crée le compte ; refusé si le pseudo en a déjà un.
    Register,
    /// Vérifie le mot de passe d'un compte existant.
    Check,
    /// Change le mot de passe (l'ancien doit être correct).
    ChangePassword,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountRequest {
    pub action: AccountAction,
    pub username: String,
    pub password: String,
    /// Nouveau mot de passe (`ChangePassword` seulement).
    #[serde(default)]
    pub new_password: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountReply {
    pub ok: bool,
    /// Message lisible (succès ou raison du refus).
    pub message: String,
}

fn write_json<W: Write, T: Serialize>(w: &mut W, v: &T) -> std::io::Result<()> {
    let json = serde_json::to_vec(v).map_err(std::io::Error::other)?;
    if json.len() > MAX_ACCOUNT_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "message de compte trop grand"));
    }
    w.write_all(&(json.len() as u32).to_le_bytes())?;
    w.write_all(&json)?;
    w.flush()
}

fn read_json<R: Read, T: for<'de> Deserialize<'de>>(r: &mut R) -> std::io::Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_ACCOUNT_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "message de compte trop grand"));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    serde_json::from_slice(&buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Lit la demande (côté serveur, après l'en-tête).
pub fn read_request<R: Read>(r: &mut R) -> std::io::Result<AccountRequest> {
    read_json(r)
}

/// Écrit la réponse (côté serveur).
pub fn write_reply<W: Write>(w: &mut W, reply: &AccountReply) -> std::io::Result<()> {
    write_json(w, reply)
}

/// Envoie une demande de compte au serveur `addr` et renvoie sa réponse. Délai borné par `timeout`
/// (prévoir quelques secondes : le hachage Argon2 et la pause après un refus prennent ~1 s).
pub fn request<A: ToSocketAddrs>(addr: A, req: &AccountRequest, timeout: Duration) -> std::io::Result<AccountReply> {
    let a = addr.to_socket_addrs()?.next().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "adresse introuvable"))?;
    let mut s = TcpStream::connect_timeout(&a, timeout)?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    let mut msg = ACCOUNT_MAGIC.to_le_bytes().to_vec();
    write_json(&mut msg, req)?;
    s.write_all(&msg)?;
    read_json(&mut s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_and_reply_roundtrip_and_bound() {
        let req = AccountRequest {
            action: AccountAction::ChangePassword,
            username: "Kofu".into(),
            password: "ancien1".into(),
            new_password: "nouveau1".into(),
        };
        let mut buf = Vec::new();
        write_json(&mut buf, &req).unwrap();
        assert_eq!(read_request(&mut buf.as_slice()).unwrap(), req);
        let rep = AccountReply { ok: true, message: "Compte créé".into() };
        let mut buf = Vec::new();
        write_reply(&mut buf, &rep).unwrap();
        assert_eq!(read_json::<_, AccountReply>(&mut buf.as_slice()).unwrap(), rep);
        let mut big = (MAX_ACCOUNT_BYTES as u32 + 1).to_le_bytes().to_vec();
        big.extend([0u8; 8]);
        assert!(read_request(&mut big.as_slice()).is_err());
        // Ancien client sans `new_password` : champ facultatif.
        let json = br#"{"action":"register","username":"Bob","password":"secret1"}"#;
        let mut framed = (json.len() as u32).to_le_bytes().to_vec();
        framed.extend_from_slice(json);
        assert_eq!(read_request(&mut framed.as_slice()).unwrap().action, AccountAction::Register);
    }
}
