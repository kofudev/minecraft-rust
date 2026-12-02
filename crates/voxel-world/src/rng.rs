//! Générateurs pseudo-aléatoires reproduisant vanilla 1.16.5 :
//! - `JavaRandom` : `java.util.Random` (LCG 48 bits) + méthodes de `WorldgenRandom`
//!   (`setBaseChunkSeed`, `setDecorationSeed`, `setFeatureSeed`, `setLargeFeatureSeed`).
//! - `lcg_next` : `LinearCongruentialGenerator.next` (pile de `Layer` des biomes).
//! - `mth_sin`/`mth_cos` : table de 65536 sinus de `Mth` (les carvers en dépendent).
//! - `obfuscate_seed` : `BiomeManager.obfuscateSeed` (SHA-256 du seed, Guava `hashLong`).
use std::sync::OnceLock;

const MULT: i64 = 0x5DEECE66D;
const ADD: i64 = 0xB;
const MASK: i64 = (1 << 48) - 1;

/// Équivalent exact de `java.util.Random`.
#[derive(Clone, Debug)]
pub struct JavaRandom {
    seed: i64,
    next_gaussian: Option<f64>,
}

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        Self { seed: (seed ^ MULT) & MASK, next_gaussian: None }
    }
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = (seed ^ MULT) & MASK;
        self.next_gaussian = None;
    }
    #[inline]
    pub fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(MULT).wrapping_add(ADD)) & MASK;
        (self.seed >> (48 - bits)) as i32
    }
    #[inline]
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }
    /// `nextInt(bound)` ; `bound <= 0` renvoie 0 (Java lèverait une exception).
    #[inline]
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        if (bound as u32).is_power_of_two() {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }
    #[inline]
    pub fn next_long(&mut self) -> i64 {
        ((self.next(32) as i64) << 32).wrapping_add(self.next(32) as i64)
    }
    #[inline]
    pub fn next_bool(&mut self) -> bool {
        self.next(1) != 0
    }
    #[inline]
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
    #[inline]
    pub fn next_double(&mut self) -> f64 {
        (((self.next(26) as i64) << 27) + self.next(27) as i64) as f64 * (1.0 / (1i64 << 53) as f64)
    }
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.next_gaussian.take() {
            return g;
        }
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                let m = (-2.0 * s.ln() / s).sqrt();
                self.next_gaussian = Some(v2 * m);
                return v1 * m;
            }
        }
    }
    /// `WorldgenRandom.consumeCount`.
    pub fn consume(&mut self, n: usize) {
        for _ in 0..n {
            self.next(1);
        }
    }
    /// `WorldgenRandom.setBaseChunkSeed` (surface + bedrock).
    pub fn set_base_chunk_seed(&mut self, cx: i32, cz: i32) -> i64 {
        let s = (cx as i64).wrapping_mul(341873128712).wrapping_add((cz as i64).wrapping_mul(132897987541));
        self.set_seed(s);
        s
    }
    /// `WorldgenRandom.setDecorationSeed(seed, blockX, blockZ)`.
    pub fn set_decoration_seed(&mut self, world_seed: i64, bx: i32, bz: i32) -> i64 {
        self.set_seed(world_seed);
        let a = self.next_long() | 1;
        let b = self.next_long() | 1;
        let s = ((bx as i64).wrapping_mul(a).wrapping_add((bz as i64).wrapping_mul(b))) ^ world_seed;
        self.set_seed(s);
        s
    }
    /// `WorldgenRandom.setFeatureSeed(decorationSeed, index, step)`.
    pub fn set_feature_seed(&mut self, decoration_seed: i64, index: i32, step: i32) {
        self.set_seed(decoration_seed.wrapping_add(index as i64).wrapping_add(10000i64 * step as i64));
    }
    /// `WorldgenRandom.setLargeFeatureSeed(seed, chunkX, chunkZ)` (carvers).
    pub fn set_large_feature_seed(&mut self, seed: i64, cx: i32, cz: i32) {
        self.set_seed(seed);
        let a = self.next_long();
        let b = self.next_long();
        self.set_seed((cx as i64).wrapping_mul(a) ^ (cz as i64).wrapping_mul(b) ^ seed);
    }
    /// `WorldgenRandom.setLargeFeatureWithSalt` (placement de structures).
    pub fn set_large_feature_with_salt(&mut self, seed: i64, rx: i32, rz: i32, salt: i32) {
        let s = (rx as i64)
            .wrapping_mul(341873128712)
            .wrapping_add((rz as i64).wrapping_mul(132897987541))
            .wrapping_add(seed)
            .wrapping_add(salt as i64);
        self.set_seed(s);
    }
}

/// `LinearCongruentialGenerator.next`.
#[inline]
pub fn lcg_next(l: i64, m: i64) -> i64 {
    l.wrapping_mul(l.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)).wrapping_add(m)
}

fn sin_table() -> &'static [f32] {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    T.get_or_init(|| (0..65536).map(|i| (i as f64 * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32).collect())
}

/// `Mth.sin` (table).
#[inline]
pub fn mth_sin(f: f32) -> f32 {
    sin_table()[((f * 10430.378) as i32 & 65535) as usize]
}
/// `Mth.cos` (table).
#[inline]
pub fn mth_cos(f: f32) -> f32 {
    sin_table()[((f * 10430.378 + 16384.0) as i32 & 65535) as usize]
}

/// `Mth.floor(double)`.
#[inline]
pub fn floor(d: f64) -> i32 {
    let i = d as i32;
    if d < i as f64 {
        i - 1
    } else {
        i
    }
}
/// `Mth.lfloor`.
#[inline]
pub fn lfloor(d: f64) -> i64 {
    let i = d as i64;
    if d < i as f64 {
        i - 1
    } else {
        i
    }
}
#[inline]
pub fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}
/// `Mth.clampedLerp`.
#[inline]
pub fn clamped_lerp(a: f64, b: f64, t: f64) -> f64 {
    if t < 0.0 {
        a
    } else if t > 1.0 {
        b
    } else {
        lerp(t, a, b)
    }
}

/// `BiomeManager.obfuscateSeed` : 8 premiers octets (little endian) du SHA-256 du seed (little endian).
pub fn obfuscate_seed(seed: i64) -> i64 {
    let h = sha256(&seed.to_le_bytes());
    i64::from_le_bytes([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]])
}

/// SHA-256 minimal (FIPS 180-4), utilisé uniquement pour `obfuscate_seed`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
        0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
        0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
        0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
        0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
        0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_reference_values() {
        // Valeurs de référence de java.util.Random(0) / Random(42).
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_int(), -1155484576);
        assert_eq!(r.next_int(), -723955400);
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int_bounded(10), 0);
        assert_eq!(r.next_int_bounded(10), 3);
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_long(), -4962768465676381896);
        let mut r = JavaRandom::new(0);
        assert!((r.next_double() - 0.730967787376657).abs() < 1e-15);
        let mut r = JavaRandom::new(0);
        assert!((r.next_float() - 0.73096776).abs() < 1e-7);
    }

    #[test]
    fn sha256_known_vector() {
        let h = sha256(b"abc");
        assert_eq!(h[0], 0xba);
        assert_eq!(h[1], 0x78);
        assert_eq!(h[31], 0xad);
    }

    #[test]
    fn mth_trig_table() {
        assert!((mth_sin(std::f32::consts::FRAC_PI_2) - 1.0).abs() < 1e-4);
        assert!((mth_cos(0.0) - 1.0).abs() < 1e-6);
        assert_eq!(floor(-0.5), -1);
        assert_eq!(floor(2.0), 2);
    }
}
