// SPDX-License-Identifier: MIT OR Apache-2.0
//! Arbitrary-precision integers: sign and magnitude, 32-bit limbs, schoolbook algorithms.
//! Results that would pass [`MAX_BITS`] are refused (`None`), so hostile input cannot exhaust memory.

use std::cmp::Ordering;
use std::fmt;

/// The most bits a result may have.
pub const MAX_BITS: usize = 1 << 18;

/// A signed integer of any size up to [`MAX_BITS`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct BigInt {
    neg: bool,
    /// Little-endian limbs with no trailing zero; empty for zero.
    mag: Vec<u32>,
}

fn trim(v: &mut Vec<u32>) {
    while v.last() == Some(&0) {
        v.pop();
    }
}

fn cmp_mag(a: &[u32], b: &[u32]) -> Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for (x, y) in a.iter().rev().zip(b.iter().rev()) {
        if x != y {
            return x.cmp(y);
        }
    }
    Ordering::Equal
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(long.len() + 1);
    let mut carry = 0u64;
    for (i, x) in long.iter().enumerate() {
        let s = u64::from(*x) + u64::from(short.get(i).copied().unwrap_or(0)) + carry;
        out.push(s as u32);
        carry = s >> 32;
    }
    if carry > 0 {
        out.push(carry as u32);
    }
    out
}

/// `a - b` where `a >= b`.
fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for (i, x) in a.iter().enumerate() {
        let mut d = i64::from(*x) - i64::from(b.get(i).copied().unwrap_or(0)) - borrow;
        if d < 0 {
            d += 1 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(d as u32);
    }
    trim(&mut out);
    out
}

fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, y) in b.iter().enumerate() {
            let t = u64::from(*x) * u64::from(*y) + u64::from(out[i + j]) + carry;
            out[i + j] = t as u32;
            carry = t >> 32;
        }
        out[i + b.len()] = carry as u32;
    }
    trim(&mut out);
    out
}

/// Divides by one limb: `(quotient, remainder)`.
fn divrem_small(a: &[u32], d: u32) -> (Vec<u32>, u32) {
    let mut q = vec![0u32; a.len()];
    let mut rem = 0u64;
    for i in (0..a.len()).rev() {
        let cur = (rem << 32) | u64::from(a[i]);
        q[i] = (cur / u64::from(d)) as u32;
        rem = cur % u64::from(d);
    }
    trim(&mut q);
    (q, rem as u32)
}

/// Knuth's algorithm D for a divisor of two or more limbs: `(quotient, remainder)`.
fn divrem_mag(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    if b.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if cmp_mag(a, b) == Ordering::Less {
        return (Vec::new(), a.to_vec());
    }
    if b.len() == 1 {
        let (q, r) = divrem_small(a, b[0]);
        return (q, if r == 0 { Vec::new() } else { vec![r] });
    }
    let n = b.len();
    let m = a.len() - n;
    let s = b[n - 1].leading_zeros();
    let shl = |x: &[u32], extra: bool| -> Vec<u32> {
        let mut out = Vec::with_capacity(x.len() + 1);
        let mut carry = 0u32;
        for v in x {
            if s == 0 {
                out.push(*v);
            } else {
                out.push((v << s) | carry);
                carry = v >> (32 - s);
            }
        }
        if extra {
            out.push(carry);
        }
        out
    };
    let v = shl(b, false);
    let mut u = shl(a, true);
    let mut q = vec![0u32; m + 1];
    let base = 1u64 << 32;
    for j in (0..=m).rev() {
        let num = (u64::from(u[j + n]) << 32) | u64::from(u[j + n - 1]);
        let mut qhat = num / u64::from(v[n - 1]);
        let mut rhat = num % u64::from(v[n - 1]);
        while qhat >= base || qhat * u64::from(v[n - 2]) > ((rhat << 32) | u64::from(u[j + n - 2]))
        {
            qhat -= 1;
            rhat += u64::from(v[n - 1]);
            if rhat >= base {
                break;
            }
        }
        // multiply and subtract
        let mut borrow = 0i64;
        let mut carry = 0u64;
        for i in 0..n {
            let p = qhat * u64::from(v[i]) + carry;
            carry = p >> 32;
            let t = i64::from(u[i + j]) - borrow - i64::from(p as u32);
            u[i + j] = t as u32;
            borrow = i64::from(t < 0);
        }
        let t = i64::from(u[j + n]) - borrow - carry as i64;
        u[j + n] = t as u32;
        if t < 0 {
            qhat -= 1;
            let mut c = 0u64;
            for i in 0..n {
                let sum = u64::from(u[i + j]) + u64::from(v[i]) + c;
                u[i + j] = sum as u32;
                c = sum >> 32;
            }
            u[j + n] = u[j + n].wrapping_add(c as u32);
        }
        q[j] = qhat as u32;
    }
    // remainder: denormalise u[0..n]
    let mut r = vec![0u32; n];
    for i in 0..n {
        r[i] = if s == 0 {
            u[i]
        } else {
            (u[i] >> s) | (u[i + 1] << (32 - s))
        };
    }
    trim(&mut q);
    trim(&mut r);
    (q, r)
}

impl BigInt {
    pub fn zero() -> BigInt {
        BigInt::default()
    }

    pub fn one() -> BigInt {
        BigInt::from_i64(1)
    }

    pub fn from_i64(v: i64) -> BigInt {
        let neg = v < 0;
        let m = v.unsigned_abs();
        let mut mag = vec![m as u32, (m >> 32) as u32];
        trim(&mut mag);
        BigInt { neg, mag }
    }

    pub fn from_u64(v: u64) -> BigInt {
        let mut mag = vec![v as u32, (v >> 32) as u32];
        trim(&mut mag);
        BigInt { neg: false, mag }
    }

    fn from_parts(neg: bool, mut mag: Vec<u32>) -> BigInt {
        trim(&mut mag);
        BigInt {
            neg: neg && !mag.is_empty(),
            mag,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }

    pub fn is_negative(&self) -> bool {
        self.neg
    }

    pub fn is_one(&self) -> bool {
        !self.neg && self.mag == [1]
    }

    /// Bits in the magnitude.
    pub fn bits(&self) -> usize {
        match self.mag.last() {
            None => 0,
            Some(top) => self.mag.len() * 32 - top.leading_zeros() as usize,
        }
    }

    pub fn is_even(&self) -> bool {
        self.mag.first().is_none_or(|l| l & 1 == 0)
    }

    pub fn to_i64(&self) -> Option<i64> {
        if self.mag.len() > 2 {
            return None;
        }
        let m = u64::from(self.mag.first().copied().unwrap_or(0))
            | (u64::from(self.mag.get(1).copied().unwrap_or(0)) << 32);
        if self.neg {
            if m <= 1 << 63 {
                Some((m as i64).wrapping_neg())
            } else {
                None
            }
        } else {
            i64::try_from(m).ok()
        }
    }

    pub fn to_f64(&self) -> f64 {
        let mut x = 0.0f64;
        for l in self.mag.iter().rev() {
            x = x * 4_294_967_296.0 + f64::from(*l);
        }
        if self.neg {
            -x
        } else {
            x
        }
    }

    pub fn abs(&self) -> BigInt {
        BigInt {
            neg: false,
            mag: self.mag.clone(),
        }
    }

    pub fn neg(&self) -> BigInt {
        BigInt::from_parts(!self.neg, self.mag.clone())
    }

    pub fn signum(&self) -> i32 {
        if self.is_zero() {
            0
        } else if self.neg {
            -1
        } else {
            1
        }
    }

    pub fn add(&self, o: &BigInt) -> BigInt {
        if self.neg == o.neg {
            return BigInt::from_parts(self.neg, add_mag(&self.mag, &o.mag));
        }
        match cmp_mag(&self.mag, &o.mag) {
            Ordering::Equal => BigInt::zero(),
            Ordering::Greater => BigInt::from_parts(self.neg, sub_mag(&self.mag, &o.mag)),
            Ordering::Less => BigInt::from_parts(o.neg, sub_mag(&o.mag, &self.mag)),
        }
    }

    pub fn sub(&self, o: &BigInt) -> BigInt {
        self.add(&o.neg())
    }

    pub fn mul(&self, o: &BigInt) -> Option<BigInt> {
        if self.bits().saturating_add(o.bits()) > MAX_BITS {
            return None;
        }
        Some(BigInt::from_parts(
            self.neg != o.neg,
            mul_mag(&self.mag, &o.mag),
        ))
    }

    /// Truncated division: the quotient rounds toward zero and the remainder has the dividend's sign.
    pub fn divrem(&self, o: &BigInt) -> Option<(BigInt, BigInt)> {
        if o.is_zero() {
            return None;
        }
        let (q, r) = divrem_mag(&self.mag, &o.mag);
        Some((
            BigInt::from_parts(self.neg != o.neg, q),
            BigInt::from_parts(self.neg, r),
        ))
    }

    /// Floor division and modulus (the remainder has the divisor's sign).
    pub fn divmod_floor(&self, o: &BigInt) -> Option<(BigInt, BigInt)> {
        let (q, r) = self.divrem(o)?;
        if !r.is_zero() && (r.neg != o.neg) {
            Some((q.sub(&BigInt::one()), r.add(o)))
        } else {
            Some((q, r))
        }
    }

    pub fn gcd(&self, o: &BigInt) -> BigInt {
        let mut a = self.abs();
        let mut b = o.abs();
        while !b.is_zero() {
            let r = match a.divrem(&b) {
                Some((_, r)) => r,
                None => return BigInt::one(),
            };
            a = b;
            b = r;
        }
        a
    }

    pub fn pow(&self, mut e: u64) -> Option<BigInt> {
        if e > 0 && self.bits() > 1 && (self.bits() as u64).saturating_mul(e) > MAX_BITS as u64 {
            return None;
        }
        let mut base = self.clone();
        let mut acc = BigInt::one();
        while e > 0 {
            if e & 1 == 1 {
                acc = acc.mul(&base)?;
            }
            e >>= 1;
            if e > 0 {
                base = base.mul(&base)?;
            }
        }
        Some(acc)
    }

    /// The integer `k` with `k^n <= self < (k+1)^n` for a non-negative value, found by bisection.
    pub fn iroot(&self, n: u32) -> Option<BigInt> {
        if self.neg || n == 0 {
            return None;
        }
        if self.is_zero() || n == 1 {
            return Some(self.clone());
        }
        let mut lo = BigInt::zero();
        let mut hi = BigInt::one();
        let two = BigInt::from_i64(2);
        // an upper bound: 2^(bits/n + 1)
        hi = hi.mul(&BigInt::from_i64(2).pow((self.bits() / n as usize + 1) as u64)?)?;
        while lo.add(&BigInt::one()) < hi {
            let mid = lo.add(&hi).divrem(&two)?.0;
            if mid.pow(u64::from(n))? <= *self {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some(lo)
    }

    pub fn parse(s: &str) -> Option<BigInt> {
        let (neg, digits) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s.strip_prefix('+').unwrap_or(s)),
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if digits.len() > MAX_BITS / 4 {
            return None;
        }
        let mut mag: Vec<u32> = Vec::new();
        for ch in digits.bytes() {
            let mut carry = u64::from(ch - b'0');
            for l in mag.iter_mut() {
                let t = u64::from(*l) * 10 + carry;
                *l = t as u32;
                carry = t >> 32;
            }
            if carry > 0 {
                mag.push(carry as u32);
            }
        }
        Some(BigInt::from_parts(neg, mag))
    }
}

impl PartialOrd for BigInt {
    fn partial_cmp(&self, o: &BigInt) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for BigInt {
    fn cmp(&self, o: &BigInt) -> Ordering {
        match (self.neg, o.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => cmp_mag(&self.mag, &o.mag),
            (true, true) => cmp_mag(&o.mag, &self.mag),
        }
    }
}

impl fmt::Display for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_zero() {
            return f.write_str("0");
        }
        let mut chunks: Vec<u32> = Vec::new();
        let mut cur = self.mag.clone();
        while !cur.is_empty() {
            let (q, r) = divrem_small(&cur, 1_000_000_000);
            chunks.push(r);
            cur = q;
        }
        let mut s = String::new();
        if self.neg {
            s.push('-');
        }
        for (i, c) in chunks.iter().rev().enumerate() {
            if i == 0 {
                s.push_str(&c.to_string());
            } else {
                s.push_str(&format!("{c:09}"));
            }
        }
        f.write_str(&s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(s: &str) -> BigInt {
        BigInt::parse(s).unwrap()
    }

    #[test]
    fn decimal_round_trip() {
        for s in [
            "0",
            "1",
            "-1",
            "4294967296",
            "-18446744073709551616",
            "123456789012345678901234567890",
        ] {
            assert_eq!(b(s).to_string(), s);
        }
        assert!(BigInt::parse("12a").is_none());
        assert!(BigInt::parse("").is_none());
    }

    #[test]
    fn arithmetic_matches_known_values() {
        assert_eq!(
            b("99999999999999999999").add(&b("1")).to_string(),
            "100000000000000000000"
        );
        assert_eq!(
            b("100000000000000000000").sub(&b("1")).to_string(),
            "99999999999999999999"
        );
        assert_eq!(
            b("123456789012345678901234567890")
                .mul(&b("987654321098765432109876543210"))
                .unwrap()
                .to_string(),
            "121932631137021795226185032733622923332237463801111263526900"
        );
        assert_eq!(
            BigInt::from_i64(2).pow(100).unwrap().to_string(),
            "1267650600228229401496703205376"
        );
        assert_eq!(
            b("30").pow(20).unwrap().to_string(),
            "348678440100000000000000000000"
        );
    }

    #[test]
    fn division_has_the_right_quotient_and_remainder() {
        let a = b("121932631137021795226185032733622923332237463801111263526900");
        let d = b("987654321098765432109876543210");
        let (q, r) = a.divrem(&d).unwrap();
        assert_eq!(q.to_string(), "123456789012345678901234567890");
        assert!(r.is_zero());
        let (q, r) = b("-7").divrem(&b("2")).unwrap();
        assert_eq!((q.to_i64(), r.to_i64()), (Some(-3), Some(-1)));
        let (q, r) = b("-7").divmod_floor(&b("2")).unwrap();
        assert_eq!((q.to_i64(), r.to_i64()), (Some(-4), Some(1)));
        assert!(b("5").divrem(&BigInt::zero()).is_none());
    }

    #[test]
    fn division_round_trips_on_many_sizes() {
        // (q * d + r) divided by d gives q and r back, for limbs of every length
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..300 {
            let dl = (next() % 5 + 1) as usize;
            let ql = (next() % 5 + 1) as usize;
            let mk = |n: usize, nx: &mut dyn FnMut() -> u64| {
                let mut mag: Vec<u32> = (0..n).map(|_| nx() as u32).collect();
                if let Some(t) = mag.last_mut() {
                    if *t == 0 {
                        *t = 1;
                    }
                }
                BigInt::from_parts(false, mag)
            };
            let d = mk(dl, &mut next);
            let q = mk(ql, &mut next);
            let r = mk(dl, &mut next).divrem(&d).unwrap().1;
            let a = q.mul(&d).unwrap().add(&r);
            let (q2, r2) = a.divrem(&d).unwrap();
            assert_eq!(q2, q);
            assert_eq!(r2, r);
        }
    }

    #[test]
    fn gcd_roots_and_limits() {
        assert_eq!(b("48").gcd(&b("-18")).to_i64(), Some(6));
        assert_eq!(b("1000000").iroot(3).unwrap().to_i64(), Some(100));
        assert_eq!(b("1000001").iroot(2).unwrap().to_i64(), Some(1000));
        assert!(BigInt::from_i64(10).pow(1_000_000).is_none());
        assert_eq!(BigInt::from_i64(i64::MIN).to_i64(), Some(i64::MIN));
        assert_eq!(b("9223372036854775808").to_i64(), None);
    }
}
