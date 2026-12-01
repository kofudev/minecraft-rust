//! Cadrage des messages sur flux TCP, avec bornes strictes.
use serde::{de::DeserializeOwned, Serialize};
use std::io::{Read, Write};
use thiserror::Error;

/// Taille maximale d'une trame (charge utile décompressée comprise).
pub const MAX_FRAME_SIZE: usize = 4 * 1024 * 1024;
/// Seuil au-delà duquel la charge est compressée.
pub const COMPRESS_THRESHOLD: usize = 512;

#[derive(Debug, Error)]
pub enum FrameError {
    #[error("E/S : {0}")]
    Io(#[from] std::io::Error),
    #[error("trame trop grande : {0} octets")]
    TooLarge(usize),
    #[error("trame invalide : {0}")]
    Invalid(String),
}

/// Encode un message en trame complète (en-tête inclus).
pub fn encode_frame<T: Serialize>(msg: &T) -> Result<Vec<u8>, FrameError> {
    let payload = bincode::serialize(msg).map_err(|e| FrameError::Invalid(e.to_string()))?;
    if payload.len() > MAX_FRAME_SIZE {
        return Err(FrameError::TooLarge(payload.len()));
    }
    let (flags, body) = if payload.len() >= COMPRESS_THRESHOLD { (1u8, lz4_flex::compress_prepend_size(&payload)) } else { (0u8, payload) };
    let len = body.len() + 1;
    let mut out = Vec::with_capacity(4 + len);
    out.extend_from_slice(&(len as u32).to_le_bytes());
    out.push(flags);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Décode le corps d'une trame (après l'en-tête de longueur).
pub fn decode_frame<T: DeserializeOwned>(body: &[u8]) -> Result<T, FrameError> {
    if body.is_empty() {
        return Err(FrameError::Invalid("trame vide".into()));
    }
    let flags = body[0];
    let data = &body[1..];
    let payload: std::borrow::Cow<[u8]> = match flags {
        0 => std::borrow::Cow::Borrowed(data),
        1 => {
            if data.len() < 4 {
                return Err(FrameError::Invalid("en-tête lz4".into()));
            }
            let declared = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
            if declared > MAX_FRAME_SIZE {
                return Err(FrameError::TooLarge(declared));
            }
            std::borrow::Cow::Owned(lz4_flex::decompress_size_prepended(data).map_err(|e| FrameError::Invalid(e.to_string()))?)
        }
        _ => return Err(FrameError::Invalid(format!("drapeaux {flags}"))),
    };
    let opts = bincode::config::DefaultOptions::new();
    use bincode::Options;
    opts.with_fixint_encoding()
        .allow_trailing_bytes()
        .with_limit(MAX_FRAME_SIZE as u64)
        .deserialize(&payload)
        .map_err(|e| FrameError::Invalid(e.to_string()))
}

/// Écrit un message sur un flux.
pub fn write_frame<T: Serialize, W: Write>(w: &mut W, msg: &T) -> Result<(), FrameError> {
    let f = encode_frame(msg)?;
    w.write_all(&f)?;
    Ok(())
}

/// Lit une trame complète (bloquant) et la décode.
pub fn read_frame<T: DeserializeOwned, R: Read>(r: &mut R) -> Result<T, FrameError> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len == 0 || len > MAX_FRAME_SIZE {
        return Err(FrameError::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    decode_frame(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::*;
    use voxel_core::{BlockPos, ChunkPos};

    #[test]
    fn roundtrip_small_and_large() {
        let m = C2S::Chat { text: "salut".into() };
        let f = encode_frame(&m).unwrap();
        let back: C2S = read_frame(&mut &f[..]).unwrap();
        assert_eq!(back, m);
        let big = S2C::ChunkData { pos: ChunkPos::new(-1, 2), data: vec![7u8; 100_000] };
        let f = encode_frame(&big).unwrap();
        assert!(f.len() < 10_000, "compressé");
        let back: S2C = read_frame(&mut &f[..]).unwrap();
        assert_eq!(back, big);
        let b = S2C::BlockUpdate { pos: BlockPos::new(-5, 3, 9), state: 1 };
        let back: S2C = read_frame(&mut &encode_frame(&b).unwrap()[..]).unwrap();
        assert_eq!(back, b);
    }

    #[test]
    fn rejects_oversized_and_garbage() {
        let mut huge = (MAX_FRAME_SIZE as u32 + 1).to_le_bytes().to_vec();
        huge.extend_from_slice(&[0; 16]);
        assert!(matches!(read_frame::<C2S, _>(&mut &huge[..]), Err(FrameError::TooLarge(_))));
        // Corps aléatoire : erreur, jamais de panique.
        let mut seed = 12345u64;
        for n in 1..200usize {
            let mut body = Vec::with_capacity(n);
            for _ in 0..n {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                body.push((seed >> 33) as u8);
            }
            let _ = decode_frame::<C2S>(&body);
            let _ = decode_frame::<S2C>(&body);
        }
        // Vecteur annoncé gigantesque : refusé par la limite.
        let mut evil = vec![0u8];
        evil.extend_from_slice(&20u32.to_le_bytes()); // variante Chat
        evil.extend_from_slice(&u64::MAX.to_le_bytes());
        assert!(decode_frame::<C2S>(&evil).is_err());
    }
}
