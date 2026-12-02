//! Stockage des colonnes (chunks) : sections 16³ denses, lumière en nibbles, biomes 4x4x4.
use crate::block_entity::BlockEntity;
use crate::bytes::{ByteReader, ByteWriter, DecodeError};
use crate::pos::{BlockPos, ChunkPos};
use crate::registry::{flags, registry, BiomeId, BlockStateId, AIR};
use std::collections::BTreeMap;

pub const SECTIONS: usize = 16;
pub const SECTION_VOLUME: usize = 4096;
pub const BIOME_CELLS: usize = 1024;

/// Index dans une section : (y << 8) | (z << 4) | x.
#[inline]
pub const fn section_index(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

/// Section 16³ dense.
#[derive(Clone)]
pub struct Section {
    blocks: Box<[BlockStateId; SECTION_VOLUME]>,
    non_air: u16,
}

impl Section {
    pub fn new_filled(state: BlockStateId) -> Self {
        let non_air = if registry().is_air(state) { 0 } else { SECTION_VOLUME as u16 };
        Self { blocks: Box::new([state; SECTION_VOLUME]), non_air }
    }
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockStateId {
        self.blocks[section_index(x, y, z)]
    }
    #[inline]
    pub fn get_index(&self, i: usize) -> BlockStateId {
        self.blocks[i]
    }
    /// Remplace l'état et renvoie l'ancien.
    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockStateId) -> BlockStateId {
        let i = section_index(x, y, z);
        let old = self.blocks[i];
        if old != state {
            let r = registry();
            let (wa, na) = (r.is_air(old), r.is_air(state));
            if wa && !na {
                self.non_air += 1;
            } else if !wa && na {
                self.non_air -= 1;
            }
            self.blocks[i] = state;
        }
        old
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.non_air == 0
    }
    pub fn non_air_count(&self) -> u16 {
        self.non_air
    }
    pub fn raw(&self) -> &[BlockStateId; SECTION_VOLUME] {
        &self.blocks
    }
    fn recount(&mut self) {
        let r = registry();
        self.non_air = self.blocks.iter().filter(|&&s| !r.is_air(s)).count() as u16;
    }
}

/// Tableau de 4096 valeurs 4 bits, avec représentation uniforme compacte.
#[derive(Clone, Debug, PartialEq)]
pub struct NibbleArray {
    data: Option<Box<[u8; 2048]>>,
    fill: u8,
}

impl NibbleArray {
    pub const fn filled(v: u8) -> Self {
        Self { data: None, fill: v & 15 }
    }
    #[inline]
    pub fn get(&self, i: usize) -> u8 {
        match &self.data {
            None => self.fill,
            Some(d) => (d[i >> 1] >> ((i & 1) * 4)) & 15,
        }
    }
    #[inline]
    pub fn set(&mut self, i: usize, v: u8) {
        let v = v & 15;
        if self.data.is_none() {
            if v == self.fill {
                return;
            }
            let b = self.fill | (self.fill << 4);
            self.data = Some(Box::new([b; 2048]));
        }
        let d = self.data.as_mut().unwrap();
        let sh = (i & 1) * 4;
        d[i >> 1] = (d[i >> 1] & !(15 << sh)) | (v << sh);
    }
    pub fn fill(&mut self, v: u8) {
        self.data = None;
        self.fill = v & 15;
    }
    pub fn is_uniform(&self) -> Option<u8> {
        if self.data.is_none() {
            Some(self.fill)
        } else {
            None
        }
    }
    pub fn bytes(&self) -> Option<&[u8; 2048]> {
        self.data.as_deref()
    }
    pub fn from_bytes(b: &[u8]) -> Self {
        let mut arr = Box::new([0u8; 2048]);
        arr.copy_from_slice(&b[..2048]);
        Self { data: Some(arr), fill: 0 }
    }
    /// Recompacte si toutes les valeurs sont identiques.
    pub fn compact(&mut self) {
        if let Some(d) = &self.data {
            let first = d[0];
            if (first & 15) == (first >> 4) && d.iter().all(|&b| b == first) {
                self.fill = first & 15;
                self.data = None;
            }
        }
    }
}

/// Étape de génération/chargement d'une colonne.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChunkStatus {
    Empty,
    /// Terrain de base + biomes.
    Terrain,
    /// Décorations (arbres, minerais...) appliquées.
    Features,
    /// Lumière calculée : prêt à être joué/envoyé.
    Full,
}

/// Colonne de 16 x 256 x 16 blocs.
#[derive(Clone)]
pub struct Chunk {
    pub pos: ChunkPos,
    pub sections: [Option<Box<Section>>; SECTIONS],
    pub sky_light: [NibbleArray; SECTIONS],
    pub block_light: [NibbleArray; SECTIONS],
    /// Biomes par cellule 4x4x4 : index = (y/4) << 4 | (z/4) << 2 | (x/4).
    pub biomes: Box<[BiomeId; BIOME_CELLS]>,
    /// Hauteur « motion blocking » : y du plus haut bloc solide ou fluide + 1 (0 = colonne vide).
    pub heightmap: Box<[u16; 256]>,
    /// Entités de bloc, indexées par position monde.
    pub block_entities: BTreeMap<BlockPos, BlockEntity>,
    pub status: ChunkStatus,
    /// Révision monotone, incrémentée à chaque modification.
    pub revision: u64,
    /// Modifié depuis la dernière sauvegarde.
    pub dirty: bool,
}

impl Chunk {
    pub fn new(pos: ChunkPos) -> Self {
        Self {
            pos,
            sections: Default::default(),
            sky_light: std::array::from_fn(|_| NibbleArray::filled(15)),
            block_light: std::array::from_fn(|_| NibbleArray::filled(0)),
            biomes: Box::new([1; BIOME_CELLS]),
            heightmap: Box::new([0; 256]),
            block_entities: BTreeMap::new(),
            status: ChunkStatus::Empty,
            revision: 0,
            dirty: false,
        }
    }

    /// État local (lx, lz ∈ 0..16) ; air hors de la hauteur.
    #[inline]
    pub fn get(&self, lx: usize, y: i32, lz: usize) -> BlockStateId {
        if !(0..256).contains(&y) {
            return AIR;
        }
        match &self.sections[(y >> 4) as usize] {
            Some(s) => s.get(lx, (y & 15) as usize, lz),
            None => AIR,
        }
    }
    #[inline]
    pub fn get_at(&self, pos: BlockPos) -> BlockStateId {
        let (x, y, z) = pos.local();
        self.get(x, y, z)
    }
    /// Place un état ; renvoie l'ancien. Met à jour heightmap, révision et drapeau dirty.
    pub fn set(&mut self, lx: usize, y: i32, lz: usize, state: BlockStateId) -> BlockStateId {
        if !(0..256).contains(&y) {
            return AIR;
        }
        let si = (y >> 4) as usize;
        if self.sections[si].is_none() {
            if registry().is_air(state) {
                return AIR;
            }
            self.sections[si] = Some(Box::new(Section::new_filled(AIR)));
        }
        let sec = self.sections[si].as_mut().unwrap();
        let old = sec.set(lx, (y & 15) as usize, lz, state);
        if sec.is_empty() {
            self.sections[si] = None;
        }
        if old != state {
            self.revision += 1;
            self.dirty = true;
            self.update_height(lx, y, lz, state);
        }
        old
    }
    #[inline]
    pub fn set_at(&mut self, pos: BlockPos, state: BlockStateId) -> BlockStateId {
        let (x, y, z) = pos.local();
        self.set(x, y, z, state)
    }
    /// Écriture rapide pour la génération (sans révision ni heightmap ; appeler `recompute_heightmap`).
    pub fn set_raw(&mut self, lx: usize, y: i32, lz: usize, state: BlockStateId) {
        if !(0..256).contains(&y) {
            return;
        }
        let si = (y >> 4) as usize;
        if self.sections[si].is_none() {
            if registry().is_air(state) {
                return;
            }
            self.sections[si] = Some(Box::new(Section::new_filled(AIR)));
        }
        self.sections[si].as_mut().unwrap().set(lx, (y & 15) as usize, lz, state);
    }

    fn blocks_motion(state: BlockStateId) -> bool {
        let r = registry();
        !r.collision_shape(state).is_empty() || r.has_flag(state, flags::FLUID) || r.block_of(state).name.ends_with("_leaves")
    }
    fn update_height(&mut self, lx: usize, y: i32, lz: usize, state: BlockStateId) {
        let idx = lz * 16 + lx;
        let h = self.heightmap[idx] as i32;
        if Self::blocks_motion(state) {
            if y + 1 > h {
                self.heightmap[idx] = (y + 1) as u16;
            }
        } else if y + 1 == h {
            let mut ny = y - 1;
            while ny >= 0 && !Self::blocks_motion(self.get(lx, ny, lz)) {
                ny -= 1;
            }
            self.heightmap[idx] = (ny + 1) as u16;
        }
    }
    pub fn recompute_heightmap(&mut self) {
        for lz in 0..16 {
            for lx in 0..16 {
                let mut y = 255;
                while y >= 0 && !Self::blocks_motion(self.get(lx, y, lz)) {
                    y -= 1;
                }
                self.heightmap[lz * 16 + lx] = (y + 1) as u16;
            }
        }
    }
    /// y du premier bloc « motion blocking » + 1 dans la colonne locale.
    #[inline]
    pub fn height(&self, lx: usize, lz: usize) -> i32 {
        self.heightmap[lz * 16 + lx] as i32
    }

    #[inline]
    pub fn sky_light(&self, lx: usize, y: i32, lz: usize) -> u8 {
        if y >= 256 {
            return 15;
        }
        if y < 0 {
            return 0;
        }
        self.sky_light[(y >> 4) as usize].get(section_index(lx, (y & 15) as usize, lz))
    }
    #[inline]
    pub fn block_light(&self, lx: usize, y: i32, lz: usize) -> u8 {
        if !(0..256).contains(&y) {
            return 0;
        }
        self.block_light[(y >> 4) as usize].get(section_index(lx, (y & 15) as usize, lz))
    }
    #[inline]
    pub fn set_sky_light(&mut self, lx: usize, y: i32, lz: usize, v: u8) {
        if (0..256).contains(&y) {
            self.sky_light[(y >> 4) as usize].set(section_index(lx, (y & 15) as usize, lz), v);
        }
    }
    #[inline]
    pub fn set_block_light(&mut self, lx: usize, y: i32, lz: usize, v: u8) {
        if (0..256).contains(&y) {
            self.block_light[(y >> 4) as usize].set(section_index(lx, (y & 15) as usize, lz), v);
        }
    }

    #[inline]
    pub fn biome(&self, lx: usize, y: i32, lz: usize) -> BiomeId {
        let cy = (y.clamp(0, 255) >> 2) as usize;
        self.biomes[(cy << 4) | ((lz >> 2) << 2) | (lx >> 2)]
    }
    /// Définit le biome d'une cellule 4x4x4 (cx, cz ∈ 0..4, cy ∈ 0..64).
    #[inline]
    pub fn set_biome_cell(&mut self, cx: usize, cy: usize, cz: usize, b: BiomeId) {
        self.biomes[(cy << 4) | (cz << 2) | cx] = b;
    }
    pub fn fill_biome(&mut self, b: BiomeId) {
        self.biomes.fill(b);
    }

    /// Sérialise blocs, lumière, biomes et entités de bloc (format interne v1, non compressé).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ByteWriter::new();
        w.u8(1);
        let mut mask: u16 = 0;
        for (i, s) in self.sections.iter().enumerate() {
            if s.as_ref().map(|s| !s.is_empty()).unwrap_or(false) {
                mask |= 1 << i;
            }
        }
        w.u16(mask);
        for s in self.sections.iter().flatten() {
            if s.is_empty() {
                continue;
            }
            encode_palette(&mut w, s.raw());
        }
        for arr in self.sky_light.iter().chain(self.block_light.iter()) {
            match arr.bytes() {
                None => {
                    w.u8(0);
                    w.u8(arr.fill);
                }
                Some(b) => {
                    w.u8(1);
                    w.raw(b);
                }
            }
        }
        w.raw(&self.biomes[..]);
        w.u32(self.block_entities.len() as u32);
        for (pos, be) in &self.block_entities {
            w.i32(pos.x);
            w.i32(pos.y);
            w.i32(pos.z);
            w.bytes(&serde_json::to_vec(be).unwrap_or_default());
        }
        w.u8(match self.status {
            ChunkStatus::Empty => 0,
            ChunkStatus::Terrain => 1,
            ChunkStatus::Features => 2,
            ChunkStatus::Full => 3,
        });
        w.buf
    }

    /// Désérialise ; toutes les tailles sont bornées, aucune panique sur données hostiles.
    pub fn decode(pos: ChunkPos, data: &[u8]) -> Result<Chunk, DecodeError> {
        let mut r = ByteReader::new(data);
        if r.u8()? != 1 {
            return Err(DecodeError::Invalid("version de chunk"));
        }
        let mut c = Chunk::new(pos);
        let mask = r.u16()?;
        let max_state = registry().state_count() as u16;
        for (i, slot) in c.sections.iter_mut().enumerate() {
            if mask & (1 << i) != 0 {
                let mut sec = Section::new_filled(AIR);
                decode_palette(&mut r, &mut sec.blocks, max_state)?;
                sec.recount();
                if !sec.is_empty() {
                    *slot = Some(Box::new(sec));
                }
            }
        }
        for i in 0..SECTIONS * 2 {
            let kind = r.u8()?;
            let arr = match kind {
                0 => NibbleArray::filled(r.u8()?),
                1 => NibbleArray::from_bytes(r.raw(2048)?),
                _ => return Err(DecodeError::Invalid("lumière")),
            };
            if i < SECTIONS {
                c.sky_light[i] = arr;
            } else {
                c.block_light[i - SECTIONS] = arr;
            }
        }
        c.biomes.copy_from_slice(r.raw(BIOME_CELLS)?);
        let n = r.u32()? as usize;
        if n > 65536 {
            return Err(DecodeError::TooLarge(n));
        }
        for _ in 0..n {
            let p = BlockPos::new(r.i32()?, r.i32()?, r.i32()?);
            let json = r.bytes(1 << 20)?;
            if p.chunk() != pos {
                return Err(DecodeError::Invalid("entité de bloc hors chunk"));
            }
            let be: BlockEntity = serde_json::from_slice(json).map_err(|_| DecodeError::Invalid("entité de bloc"))?;
            c.block_entities.insert(p, be);
        }
        c.status = match r.u8().unwrap_or(3) {
            0 => ChunkStatus::Empty,
            1 => ChunkStatus::Terrain,
            2 => ChunkStatus::Features,
            _ => ChunkStatus::Full,
        };
        c.recompute_heightmap();
        Ok(c)
    }
}

fn encode_palette(w: &mut ByteWriter, blocks: &[BlockStateId; SECTION_VOLUME]) {
    let mut palette: Vec<BlockStateId> = Vec::new();
    let mut lookup = rustc_hash::FxHashMap::default();
    let mut indices = Vec::with_capacity(SECTION_VOLUME);
    for &b in blocks.iter() {
        let idx = *lookup.entry(b).or_insert_with(|| {
            palette.push(b);
            palette.len() - 1
        });
        indices.push(idx as u64);
    }
    w.u16(palette.len() as u16);
    for &p in &palette {
        w.u16(p);
    }
    if palette.len() == 1 {
        return;
    }
    let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(1) as usize;
    let per_word = 64 / bits;
    let words = SECTION_VOLUME.div_ceil(per_word);
    w.u8(bits as u8);
    for wi in 0..words {
        let mut word = 0u64;
        for j in 0..per_word {
            let i = wi * per_word + j;
            if i < SECTION_VOLUME {
                word |= indices[i] << (j * bits);
            }
        }
        w.u64(word);
    }
}

fn decode_palette(r: &mut ByteReader, out: &mut [BlockStateId; SECTION_VOLUME], max_state: u16) -> Result<(), DecodeError> {
    let n = r.u16()? as usize;
    if n == 0 || n > SECTION_VOLUME {
        return Err(DecodeError::Invalid("palette"));
    }
    let mut palette = Vec::with_capacity(n);
    for _ in 0..n {
        let s = r.u16()?;
        if s >= max_state {
            return Err(DecodeError::Invalid("état inconnu"));
        }
        palette.push(s);
    }
    if n == 1 {
        out.fill(palette[0]);
        return Ok(());
    }
    let bits = r.u8()? as usize;
    if bits == 0 || bits > 16 {
        return Err(DecodeError::Invalid("bits palette"));
    }
    let per_word = 64 / bits;
    let words = SECTION_VOLUME.div_ceil(per_word);
    let mask = (1u64 << bits) - 1;
    for wi in 0..words {
        let word = r.u64()?;
        for j in 0..per_word {
            let i = wi * per_word + j;
            if i < SECTION_VOLUME {
                let idx = ((word >> (j * bits)) & mask) as usize;
                out[i] = *palette.get(idx).ok_or(DecodeError::Invalid("index palette"))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_and_heightmap() {
        let r = registry();
        let mut c = Chunk::new(ChunkPos::new(-3, 7));
        let stone = r.default_state("stone");
        assert_eq!(c.get(0, 0, 0), AIR);
        c.set(3, 70, 4, stone);
        assert_eq!(c.get(3, 70, 4), stone);
        assert_eq!(c.height(3, 4), 71);
        c.set(3, 70, 4, AIR);
        assert_eq!(c.height(3, 4), 0);
        assert!(c.sections[4].is_none(), "section vide libérée");
        assert_eq!(c.get(3, 300, 4), AIR);
        assert_eq!(c.get(3, -1, 4), AIR);
    }

    #[test]
    fn encode_decode_roundtrip() {
        let r = registry();
        let mut c = Chunk::new(ChunkPos::new(1, -2));
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..60 {
                    c.set(x, y, z, if y < 50 { 1 } else { r.default_state("dirt") });
                }
            }
        }
        c.set(5, 61, 5, r.default_state("oak_log"));
        c.set_block_light(5, 62, 5, 14);
        c.set_sky_light(0, 10, 0, 3);
        c.set_biome_cell(1, 2, 3, 4);
        let pos = BlockPos::new(16 + 2, 61, -32 + 3);
        c.block_entities.insert(pos, BlockEntity::Sign { lines: ["a".into(), "b".into(), "".into(), "".into()], color: "black".into() });
        let data = c.encode();
        let d = Chunk::decode(c.pos, &data).unwrap();
        for y in 0..80 {
            assert_eq!(d.get(5, y, 5), c.get(5, y, 5));
        }
        assert_eq!(d.block_light(5, 62, 5), 14);
        assert_eq!(d.sky_light(0, 10, 0), 3);
        assert_eq!(d.biomes[..], c.biomes[..]);
        assert_eq!(d.block_entities.len(), 1);
        assert_eq!(d.height(5, 5), 62);
        // Données tronquées : erreur, pas de panique.
        for cut in [0, 1, 5, data.len() / 2, data.len() - 1] {
            let _ = Chunk::decode(c.pos, &data[..cut]);
        }
    }

    #[test]
    fn nibble_array() {
        let mut n = NibbleArray::filled(15);
        assert_eq!(n.get(100), 15);
        n.set(100, 3);
        n.set(101, 7);
        assert_eq!(n.get(100), 3);
        assert_eq!(n.get(101), 7);
        assert_eq!(n.get(102), 15);
    }
}
