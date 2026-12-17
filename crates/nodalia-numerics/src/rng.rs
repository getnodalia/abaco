// SPDX-License-Identifier: MIT OR Apache-2.0
//! A small, seedable random generator (xoshiro256++ seeded by SplitMix64), so that a run with a
//! given seed gives the same numbers on every machine. Shared by Ábaco Script (`rand`, `randn`) and
//! the uncertainty propagation in [`crate::uncertainty`].

/// A fast, reproducible generator. Not suitable for cryptography.
#[derive(Clone, Debug)]
pub struct Rng {
    s: [u64; 4],
}

impl Rng {
    /// A generator from a seed.
    pub fn new(seed: u64) -> Rng {
        let mut z = seed;
        let mut next = || {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^ (x >> 31)
        };
        Rng {
            s: [next(), next(), next(), next()],
        }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let r = self.s[0]
            .wrapping_add(self.s[3])
            .rotate_left(23)
            .wrapping_add(self.s[0]);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        r
    }

    /// Uniform in the open interval (0, 1).
    pub fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }

    /// Standard normal (Box–Muller).
    pub fn normal(&mut self) -> f64 {
        let (u1, u2) = (self.uniform(), self.uniform());
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sequence_is_the_one_scripts_have_always_seen() {
        // `rand('seed',7); rand(1,3)` and `randn(1,3)` before the generator moved here.
        let mut r = Rng::new(7);
        let u: Vec<f64> = (0..3).map(|_| r.uniform()).collect();
        for (a, b) in u
            .iter()
            .zip([0.055360436478333, 0.172115854448118, 0.717576128358659])
        {
            assert!((a - b).abs() < 1e-14, "{a} vs {b}");
        }
        let mut r = Rng::new(7);
        let n: Vec<f64> = (0..3).map(|_| r.normal()).collect();
        for (a, b) in n
            .iter()
            .zip([1.13086496177284, -0.730977379815951, -0.265799739805445])
        {
            assert!((a - b).abs() < 1e-13, "{a} vs {b}");
        }
    }

    #[test]
    fn uniform_and_normal_have_the_right_moments() {
        let mut r = Rng::new(1);
        let n = 200_000;
        let (mut su, mut sn, mut sn2) = (0.0, 0.0, 0.0);
        for _ in 0..n {
            su += r.uniform();
            let z = r.normal();
            sn += z;
            sn2 += z * z;
        }
        let n = n as f64;
        assert!((su / n - 0.5).abs() < 4e-3);
        assert!((sn / n).abs() < 1e-2);
        assert!((sn2 / n - 1.0).abs() < 2e-2);
    }
}
