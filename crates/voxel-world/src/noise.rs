//! Bruits vanilla 1.16.5 : `ImprovedNoise` (Perlin amélioré), `PerlinNoise` (octaves),
//! `SimplexNoise`, `PerlinSimplexNoise`, `NormalNoise`. Ordre de consommation du `Random`
//! identique à vanilla, pour reproduire le relief à graine égale.
use crate::rng::{floor, lerp, lfloor, JavaRandom};

const GRADIENT: [[i32; 3]; 16] = [
    [1, 1, 0],
    [-1, 1, 0],
    [1, -1, 0],
    [-1, -1, 0],
    [1, 0, 1],
    [-1, 0, 1],
    [1, 0, -1],
    [-1, 0, -1],
    [0, 1, 1],
    [0, -1, 1],
    [0, 1, -1],
    [0, -1, -1],
    [1, 1, 0],
    [0, -1, 1],
    [-1, 1, 0],
    [0, -1, -1],
];

#[inline]
fn dot(g: &[i32; 3], x: f64, y: f64, z: f64) -> f64 {
    g[0] as f64 * x + g[1] as f64 * y + g[2] as f64 * z
}
#[inline]
fn smoothstep(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// `ImprovedNoise`.
#[derive(Clone)]
pub struct ImprovedNoise {
    p: [u8; 256],
    pub xo: f64,
    pub yo: f64,
    pub zo: f64,
}

impl ImprovedNoise {
    pub fn new(r: &mut JavaRandom) -> Self {
        let xo = r.next_double() * 256.0;
        let yo = r.next_double() * 256.0;
        let zo = r.next_double() * 256.0;
        let mut p = [0u8; 256];
        for (i, v) in p.iter_mut().enumerate() {
            *v = i as u8;
        }
        for i in 0..256 {
            let j = r.next_int_bounded(256 - i as i32) as usize;
            p.swap(i, i + j);
        }
        Self { p, xo, yo, zo }
    }
    #[inline]
    fn p(&self, i: i32) -> i32 {
        self.p[(i & 255) as usize] as i32
    }
    /// `noise(x, y, z, yScale, yMax)`.
    pub fn noise(&self, x: f64, y: f64, z: f64, y_scale: f64, y_max: f64) -> f64 {
        let d = x + self.xo;
        let e = y + self.yo;
        let f = z + self.zo;
        let i = floor(d);
        let j = floor(e);
        let k = floor(f);
        let g = d - i as f64;
        let h = e - j as f64;
        let l = f - k as f64;
        let m = smoothstep(g);
        let n = smoothstep(h);
        let o = smoothstep(l);
        let t = if y_scale != 0.0 {
            let q = if y_max >= 0.0 && y_max < h { y_max } else { h };
            floor(q / y_scale + 1.0e-7) as f64 * y_scale
        } else {
            0.0
        };
        self.sample_and_lerp(i, j, k, g, h - t, l, m, n, o)
    }
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn sample_and_lerp(&self, x: i32, y: i32, z: i32, dx: f64, dy: f64, dz: f64, sx: f64, sy: f64, sz: f64) -> f64 {
        let i = self.p(x) + y;
        let j = self.p(i) + z;
        let k = self.p(i + 1) + z;
        let l = self.p(x + 1) + y;
        let m = self.p(l) + z;
        let n = self.p(l + 1) + z;
        let g = |h: i32| &GRADIENT[(h & 15) as usize];
        let d = dot(g(self.p(j)), dx, dy, dz);
        let e = dot(g(self.p(m)), dx - 1.0, dy, dz);
        let f = dot(g(self.p(k)), dx, dy - 1.0, dz);
        let gg = dot(g(self.p(n)), dx - 1.0, dy - 1.0, dz);
        let h = dot(g(self.p(j + 1)), dx, dy, dz - 1.0);
        let o = dot(g(self.p(m + 1)), dx - 1.0, dy, dz - 1.0);
        let p = dot(g(self.p(k + 1)), dx, dy - 1.0, dz - 1.0);
        let q = dot(g(self.p(n + 1)), dx - 1.0, dy - 1.0, dz - 1.0);
        lerp(sz, lerp(sy, lerp(sx, d, e), lerp(sx, f, gg)), lerp(sy, lerp(sx, h, o), lerp(sx, p, q)))
    }
}

/// `PerlinNoise.wrap`.
#[inline]
pub fn wrap(d: f64) -> f64 {
    d - lfloor(d / 3.3554432E7 + 0.5) as f64 * 3.3554432E7
}

/// `PerlinNoise` (octaves de `ImprovedNoise`, octaves non positives uniquement).
#[derive(Clone)]
pub struct PerlinNoise {
    levels: Vec<Option<ImprovedNoise>>,
    amplitudes: Vec<f64>,
    lowest_freq_input: f64,
    lowest_freq_value: f64,
}

impl PerlinNoise {
    /// `new PerlinNoise(random, IntStream.rangeClosed(lo, hi))` (hi <= 0).
    pub fn from_range(r: &mut JavaRandom, lo: i32, hi: i32) -> Self {
        let first = lo;
        let amps: Vec<f64> = (lo..=hi).map(|_| 1.0).collect();
        Self::create(r, first, &amps)
    }
    /// `PerlinNoise.create(random, firstOctave, amplitudes)`.
    pub fn create(r: &mut JavaRandom, first_octave: i32, amplitudes: &[f64]) -> Self {
        let size = amplitudes.len() as i32;
        let j = -first_octave;
        let mut levels: Vec<Option<ImprovedNoise>> = vec![None; size as usize];
        let first = ImprovedNoise::new(r);
        if j >= 0 && j < size && amplitudes[j as usize] != 0.0 {
            levels[j as usize] = Some(first);
        }
        let mut k = j - 1;
        while k >= 0 {
            if k < size {
                if amplitudes[k as usize] != 0.0 {
                    levels[k as usize] = Some(ImprovedNoise::new(r));
                } else {
                    r.consume(262);
                }
            } else {
                r.consume(262);
            }
            k -= 1;
        }
        Self {
            levels,
            amplitudes: amplitudes.to_vec(),
            lowest_freq_input: 2f64.powi(-j),
            lowest_freq_value: 2f64.powi(size - 1) / (2f64.powi(size) - 1.0),
        }
    }
    /// `getOctaveNoise(i)` : i = 0 est l'octave de plus haute fréquence.
    #[inline]
    pub fn octave(&self, i: usize) -> Option<&ImprovedNoise> {
        let n = self.levels.len();
        if i >= n {
            return None;
        }
        self.levels[n - 1 - i].as_ref()
    }
    pub fn get_value_full(&self, x: f64, y: f64, z: f64, y_scale: f64, y_max: f64, fixed_y: bool) -> f64 {
        let mut d = 0.0;
        let mut e = self.lowest_freq_input;
        let mut f = self.lowest_freq_value;
        for (i, lvl) in self.levels.iter().enumerate() {
            if let Some(n) = lvl {
                let yy = if fixed_y { -n.yo } else { wrap(y * e) };
                d += self.amplitudes[i] * n.noise(wrap(x * e), yy, wrap(z * e), y_scale * e, y_max * e) * f;
            }
            e *= 2.0;
            f /= 2.0;
        }
        d
    }
    #[inline]
    pub fn get_value(&self, x: f64, y: f64, z: f64) -> f64 {
        self.get_value_full(x, y, z, 0.0, 0.0, false)
    }
    /// `getSurfaceNoiseValue` (variante Perlin, utilisée par le Nether).
    pub fn surface_value(&self, x: f64, y: f64, z: f64, w: f64) -> f64 {
        self.get_value_full(x, y, 0.0, z, w, false)
    }
}

/// `SimplexNoise` (2D).
#[derive(Clone)]
pub struct SimplexNoise {
    p: [u16; 256],
    pub xo: f64,
    pub yo: f64,
    pub zo: f64,
}

const SQRT_3: f64 = 1.7320508075688772;
const F2: f64 = 0.5 * (SQRT_3 - 1.0);
const G2: f64 = (3.0 - SQRT_3) / 6.0;

impl SimplexNoise {
    pub fn new(r: &mut JavaRandom) -> Self {
        let xo = r.next_double() * 256.0;
        let yo = r.next_double() * 256.0;
        let zo = r.next_double() * 256.0;
        let mut p = [0u16; 256];
        for (i, v) in p.iter_mut().enumerate() {
            *v = i as u16;
        }
        for i in 0..256 {
            let j = r.next_int_bounded(256 - i as i32) as usize;
            p.swap(i, i + j);
        }
        Self { p, xo, yo, zo }
    }
    #[inline]
    fn p(&self, i: i32) -> i32 {
        self.p[(i & 255) as usize] as i32
    }
    #[inline]
    fn corner(i: i32, x: f64, y: f64, z: f64, r: f64) -> f64 {
        let mut e = r - x * x - y * y - z * z;
        if e < 0.0 {
            0.0
        } else {
            e *= e;
            e * e * dot(&GRADIENT[i as usize], x, y, z)
        }
    }
    pub fn get_value(&self, x: f64, y: f64) -> f64 {
        let d = (x + y) * F2;
        let i = floor(x + d);
        let j = floor(y + d);
        let e = (i + j) as f64 * G2;
        let f = i as f64 - e;
        let g = j as f64 - e;
        let h = x - f;
        let k = y - g;
        let (l, m) = if h > k { (1, 0) } else { (0, 1) };
        let n = h - l as f64 + G2;
        let o = k - m as f64 + G2;
        let q = h - 1.0 + 2.0 * G2;
        let r = k - 1.0 + 2.0 * G2;
        let s = i & 255;
        let t = j & 255;
        let u = self.p(s + self.p(t)) % 12;
        let v = self.p(s + l + self.p(t + m)) % 12;
        let w = self.p(s + 1 + self.p(t + 1)) % 12;
        70.0 * (Self::corner(u, h, k, 0.0, 0.5) + Self::corner(v, n, o, 0.0, 0.5) + Self::corner(w, q, r, 0.0, 0.5))
    }
}

/// `PerlinSimplexNoise` (octaves de simplex 2D, octaves non positives).
#[derive(Clone)]
pub struct PerlinSimplexNoise {
    levels: Vec<Option<SimplexNoise>>,
    lowest_freq_input: f64,
    lowest_freq_value: f64,
}

impl PerlinSimplexNoise {
    /// `octaves` : ensemble trié d'octaves (ex. -3..=0).
    pub fn new(r: &mut JavaRandom, octaves: &[i32]) -> Self {
        let lo = *octaves.iter().min().unwrap_or(&0);
        let hi = *octaves.iter().max().unwrap_or(&0);
        let i = -lo;
        let j = hi;
        let k = i + j + 1;
        let first = SimplexNoise::new(r);
        let l = j;
        let mut levels: Vec<Option<SimplexNoise>> = vec![None; k as usize];
        if l >= 0 && l < k && octaves.contains(&0) {
            levels[l as usize] = Some(first);
        }
        for m in (l + 1)..k {
            if m >= 0 && octaves.contains(&(l - m)) {
                levels[m as usize] = Some(SimplexNoise::new(r));
            } else {
                r.consume(262);
            }
        }
        Self { levels, lowest_freq_input: 2f64.powi(j), lowest_freq_value: 1.0 / (2f64.powi(k) - 1.0) }
    }
    pub fn get_value(&self, x: f64, y: f64, use_offset: bool) -> f64 {
        let mut d = 0.0;
        let mut e = self.lowest_freq_input;
        let mut f = self.lowest_freq_value;
        for n in self.levels.iter() {
            if let Some(n) = n {
                let (ox, oy) = if use_offset { (n.xo, n.yo) } else { (0.0, 0.0) };
                d += n.get_value(x * e + ox, y * e + oy) * f;
            }
            e /= 2.0;
            f *= 2.0;
        }
        d
    }
    /// `getSurfaceNoiseValue`.
    #[inline]
    pub fn surface_value(&self, x: f64, y: f64) -> f64 {
        self.get_value(x, y, true) * 0.55
    }
}

/// `NormalNoise` (MultiNoiseBiomeSource du Nether).
#[derive(Clone)]
pub struct NormalNoise {
    first: PerlinNoise,
    second: PerlinNoise,
    value_factor: f64,
}

impl NormalNoise {
    pub fn new(r: &mut JavaRandom, first_octave: i32, amplitudes: &[f64]) -> Self {
        let first = PerlinNoise::create(r, first_octave, amplitudes);
        let second = PerlinNoise::create(r, first_octave, amplitudes);
        let mut lo = i32::MAX;
        let mut hi = i32::MIN;
        for (k, a) in amplitudes.iter().enumerate() {
            if *a != 0.0 {
                lo = lo.min(k as i32);
                hi = hi.max(k as i32);
            }
        }
        let dev = 0.1 * (1.0 + 1.0 / (hi - lo + 1) as f64);
        Self { first, second, value_factor: 0.16666666666666666 / dev }
    }
    pub fn get_value(&self, x: f64, y: f64, z: f64) -> f64 {
        const K: f64 = 1.0181268882175227;
        (self.first.get_value(x, y, z) + self.second.get_value(x * K, y * K, z * K)) * self.value_factor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_bounded_and_deterministic() {
        let mut r = JavaRandom::new(12345);
        let n = ImprovedNoise::new(&mut r);
        let mut r2 = JavaRandom::new(12345);
        let n2 = ImprovedNoise::new(&mut r2);
        for i in 0..200 {
            let x = i as f64 * 0.37 - 30.0;
            let v = n.noise(x, x * 0.5, -x, 0.0, 0.0);
            assert_eq!(v, n2.noise(x, x * 0.5, -x, 0.0, 0.0));
            assert!(v.abs() <= 1.2, "{v}");
        }
        let mut r = JavaRandom::new(1);
        let p = PerlinNoise::from_range(&mut r, -7, 0);
        assert!(p.octave(0).is_some() && p.octave(7).is_some() && p.octave(8).is_none());
        let mut r = JavaRandom::new(7);
        let s = PerlinSimplexNoise::new(&mut r, &[-3, -2, -1, 0]);
        let v = s.get_value(10.5, -3.25, true);
        assert!(v.is_finite() && v.abs() < 2.0);
    }
}
