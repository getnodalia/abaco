// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integer factorisation and primality for the evaluator: Miller–Rabin and Pollard's rho on
//! 64-bit values, trial division on larger ones.

use crate::bigint::BigInt;

fn mulmod(a: u64, b: u64, m: u64) -> u64 {
    ((a as u128 * b as u128) % m as u128) as u64
}

fn powmod(mut b: u64, mut e: u64, m: u64) -> u64 {
    let mut r = 1u64 % m;
    b %= m;
    while e > 0 {
        if e & 1 == 1 {
            r = mulmod(r, b, m);
        }
        b = mulmod(b, b, m);
        e >>= 1;
    }
    r
}

/// Deterministic Miller–Rabin for all 64-bit integers.
pub fn is_prime_u64(n: u64) -> bool {
    if n < 2 {
        return false;
    }
    for p in [2u64, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37] {
        if n == p {
            return true;
        }
        if n.is_multiple_of(p) {
            return false;
        }
    }
    let mut d = n - 1;
    let mut s = 0;
    while d.is_multiple_of(2) {
        d /= 2;
        s += 1;
    }
    'witness: for a in [2u64, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37] {
        let mut x = powmod(a, d, n);
        if x == 1 || x == n - 1 {
            continue;
        }
        for _ in 0..s - 1 {
            x = mulmod(x, x, n);
            if x == n - 1 {
                continue 'witness;
            }
        }
        return false;
    }
    true
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn rho(n: u64) -> Option<u64> {
    if n.is_multiple_of(2) {
        return Some(2);
    }
    for c in 1..60u64 {
        let f = |x: u64| (mulmod(x, x, n) + c) % n;
        let (mut x, mut y, mut d) = (2u64, 2u64, 1u64);
        let mut steps = 0u64;
        while d == 1 {
            x = f(x);
            y = f(f(y));
            d = gcd(x.abs_diff(y), n);
            steps += 1;
            if steps > 4_000_000 {
                break;
            }
        }
        if d != 1 && d != n {
            return Some(d);
        }
    }
    None
}

fn factor_u64_into(n: u64, out: &mut Vec<u64>) {
    if n == 1 {
        return;
    }
    if is_prime_u64(n) {
        out.push(n);
        return;
    }
    match rho(n) {
        Some(d) => {
            factor_u64_into(d, out);
            factor_u64_into(n / d, out);
        }
        None => out.push(n),
    }
}

/// Prime factorisation of a 64-bit integer as sorted `(prime, exponent)` pairs.
pub fn factor_u64(n: u64) -> Vec<(u64, u32)> {
    let mut n = n;
    let mut v = Vec::new();
    for p in [2u64, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37] {
        while n.is_multiple_of(p) && n > 0 {
            v.push(p);
            n /= p;
        }
    }
    if n > 1 {
        factor_u64_into(n, &mut v);
    }
    v.sort_unstable();
    let mut out: Vec<(u64, u32)> = Vec::new();
    for p in v {
        match out.last_mut() {
            Some((q, e)) if *q == p => *e += 1,
            _ => out.push((p, 1)),
        }
    }
    out
}

/// Factor a positive big integer: full for 64-bit values, otherwise trial division up to
/// 10^6 and the remaining cofactor (which may be composite) returned as the last entry with
/// `complete == false`.
pub fn factor_big(n: &BigInt) -> (Vec<(BigInt, u32)>, bool) {
    if let Some(v) = n.to_i64() {
        if v > 0 {
            let f = factor_u64(v as u64);
            return (
                f.into_iter()
                    .map(|(p, e)| (BigInt::from_u64(p), e))
                    .collect(),
                true,
            );
        }
    }
    let mut rest = n.abs();
    let mut out: Vec<(BigInt, u32)> = Vec::new();
    let mut p = 2u64;
    while p < 1_000_000 {
        let pb = BigInt::from_u64(p);
        let mut e = 0;
        while let Some((q, r)) = rest.divrem(&pb) {
            if r.is_zero() {
                rest = q;
                e += 1;
            } else {
                break;
            }
        }
        if e > 0 {
            out.push((pb, e));
        }
        if rest.is_one() {
            return (out, true);
        }
        if let Some(v) = rest.to_i64() {
            for (q, e) in factor_u64(v.unsigned_abs()) {
                out.push((BigInt::from_u64(q), e));
            }
            return (out, true);
        }
        p += if p == 2 { 1 } else { 2 };
    }
    out.push((rest, 1));
    (out, false)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn primes_and_factors() {
        assert!(
            is_prime_u64(2)
                && is_prime_u64(1_000_000_007)
                && is_prime_u64(18_446_744_073_709_551_557)
        );
        assert!(!is_prime_u64(1) && !is_prime_u64(561) && !is_prime_u64(1_000_000_007 * 3));
        assert_eq!(factor_u64(360), vec![(2, 3), (3, 2), (5, 1)]);
        assert_eq!(
            factor_u64(600851475143),
            vec![(71, 1), (839, 1), (1471, 1), (6857, 1)]
        );
        let big = 1_000_000_007u64 * 998_244_353u64;
        assert_eq!(factor_u64(big), vec![(998_244_353, 1), (1_000_000_007, 1)]);
    }

    #[test]
    fn big_factoring_is_bounded() {
        let n = BigInt::parse("1000000000000000000000000000057").unwrap();
        let (_f, _complete) = factor_big(&n);
        let n = BigInt::parse("123456789012345678901234567890").unwrap();
        let (f, complete) = factor_big(&n);
        assert!(!f.is_empty());
        let _ = complete;
    }
}
