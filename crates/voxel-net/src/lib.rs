//! Protocole réseau interne (≠ protocole vanilla 754).
//!
//! Transport : TCP, trames `[u32 LE longueur][u8 drapeaux][charge utile]`, charge = bincode
//! d'un message, compressée LZ4 si `flags & 1`. Taille maximale bornée. Le mode solo
//! utilise les mêmes messages via des canaux en mémoire (`LocalLink`), sans sérialisation.

pub mod account;
pub mod frame;
pub mod messages;
pub mod status;

pub use frame::{
    decode_frame, decode_frame_limited, encode_frame, read_frame, read_frame_limited, write_frame, FrameError, MAX_C2S_FRAME_SIZE,
    MAX_FRAME_SIZE,
};
pub use messages::*;

/// Version du protocole interne. Toute modification incompatible des messages l'incrémente.
pub const PROTOCOL_VERSION: u32 = 6;
/// Préfixe des raisons de déconnexion liées au compte (mot de passe requis ou refusé) : le client
/// le reconnaît pour afficher la saisie du mot de passe.
pub const AUTH_PREFIX: &str = "[compte] ";
/// Taille maximale d'une skin envoyée au serveur (PNG 64x64).
pub const MAX_SKIN_BYTES: usize = 32 * 1024;

/// Vrai si `png` est un PNG de 64x64 (en-tête IHDR), sans le décoder (validation côté serveur).
pub fn is_skin_png(png: &[u8]) -> bool {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png.len() < 24 || png.len() > MAX_SKIN_BYTES || png[..8] != SIG || &png[12..16] != b"IHDR" {
        return false;
    }
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    w == 64 && h == 64
}
/// Port TCP par défaut (choisi pour ne pas entrer en conflit avec le 25565 vanilla).
pub const DEFAULT_PORT: u16 = 25575;
