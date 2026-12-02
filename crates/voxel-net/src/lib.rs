//! Protocole réseau interne (≠ protocole vanilla 754).
//!
//! Transport : TCP, trames `[u32 LE longueur][u8 drapeaux][charge utile]`, charge = bincode
//! d'un message, compressée LZ4 si `flags & 1`. Taille maximale bornée. Le mode solo
//! utilise les mêmes messages via des canaux en mémoire (`LocalLink`), sans sérialisation.

pub mod frame;
pub mod messages;

pub use frame::{
    decode_frame, decode_frame_limited, encode_frame, read_frame, read_frame_limited, write_frame, FrameError, MAX_C2S_FRAME_SIZE,
    MAX_FRAME_SIZE,
};
pub use messages::*;

/// Version du protocole interne. Toute modification incompatible des messages l'incrémente.
pub const PROTOCOL_VERSION: u32 = 3;
/// Port TCP par défaut (choisi pour ne pas entrer en conflit avec le 25565 vanilla).
pub const DEFAULT_PORT: u16 = 25575;
