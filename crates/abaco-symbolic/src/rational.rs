// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exact rational numbers over [`BigInt`], always in lowest terms with a positive denominator.
//! Every operation that could grow past the size cap returns `None`.

use crate::bigint::BigInt;
use std::cmp::Ordering;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Q {
    num: BigInt,
    den: BigInt,
}

impl Q {
    /// `n / d` reduced, or `None` when `d` is zero or the reduction fails.
    pub fn new(n: BigInt, d: BigInt) -> Option<Q> {
        if d.is_zero() {
            return None;
        }
        let (mut n, mut d) = if d.is_negative() {
            (n.neg(), d.neg())
        } else {
            (n, d)
        };
        let g = n.gcd(&d);
        if !g.is_one() && !g.is_zero() {
            n = n.divrem(&g)?.0;
            d = d.divrem(&g)?.0;
        }
        Some(Q { num: n, den: d })
    }

    pub fn from_int(n: BigInt) -> Q {
        Q {
            num: n,
            den: BigInt::one(),
        }
    }

    pub fn from_i64(n: i64) -> Q {
        Q::from_int(BigInt::from_i64(n))
    }

    pub fn zero() -> Q {
        Q::from_i64(0)
    }

    pub fn one() -> Q {
        Q::from_i64(1)
    }

    pub fn num(&self) -> &BigInt {
        &self.num
    }

    pub fn den(&self) -> &BigInt {
        &self.den
    }

    pub fn is_zero(&self) -> bool {
        self.num.is_zero()
    }

    pub fn is_one(&self) -> bool {
        self.num.is_one() && self.den.is_one()
    }

    pub fn is_int(&self) -> bool {
        self.den.is_one()
    }

    pub fn is_negative(&self) -> bool {
        self.num.is_negative()
    }

    pub fn signum(&self) -> i32 {
        self.num.signum()
    }

    pub fn neg(&self) -> Q {
        Q {
            num: self.num.neg(),
            den: self.den.clone(),
        }
    }

    pub fn abs(&self) -> Q {
        Q {
            num: self.num.abs(),
            den: self.den.clone(),
        }
    }

    pub fn recip(&self) -> Option<Q> {
        Q::new(self.den.clone(), self.num.clone())
    }

    pub fn add(&self, o: &Q) -> Option<Q> {
        let a = self.num.mul(&o.den)?;
        let b = o.num.mul(&self.den)?;
        Q::new(a.add(&b), self.den.mul(&o.den)?)
    }

    pub fn sub(&self, o: &Q) -> Option<Q> {
        self.add(&o.neg())
    }

    pub fn mul(&self, o: &Q) -> Option<Q> {
        Q::new(self.num.mul(&o.num)?, self.den.mul(&o.den)?)
    }

    pub fn div(&self, o: &Q) -> Option<Q> {
        self.mul(&o.recip()?)
    }

    /// Integer power (negative exponents invert); `None` on overflow or `0^negative`.
    pub fn powi(&self, e: i64) -> Option<Q> {
        let k = e.unsigned_abs();
        let n = self.num.pow(k)?;
        let d = self.den.pow(k)?;
        if e >= 0 {
            Q::new(n, d)
        } else {
            Q::new(d, n)
        }
    }

    pub fn to_f64(&self) -> f64 {
        let (n, d) = (self.num.to_f64(), self.den.to_f64());
        if n.is_finite() && d.is_finite() {
            n / d
        } else {
            // Scale both down so huge numerator and denominator still give a quotient.
            let shift = self.num.bits().max(self.den.bits()).saturating_sub(900);
            let f = |x: &BigInt| {
                let mut v = x.abs();
                for _ in 0..shift {
                    v = v.divrem(&BigInt::from_i64(2)).map(|p| p.0).unwrap_or(v);
                }
                let s = v.to_f64();
                if x.is_negative() {
                    -s
                } else {
                    s
                }
            };
            f(&self.num) / f(&self.den)
        }
    }

    /// Floor as an integer.
    pub fn floor(&self) -> Option<BigInt> {
        Some(self.num.divmod_floor(&self.den)?.0)
    }
}

impl PartialOrd for Q {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Q {
    fn cmp(&self, other: &Self) -> Ordering {
        // Denominators are positive, so cross-multiplication keeps the order. Overflow of the
        // size cap cannot happen for values already within it except at the very limit, where
        // falling back to the float order is still monotone enough for display ordering.
        match (self.num.mul(&other.den), other.num.mul(&self.den)) {
            (Some(a), Some(b)) => a.cmp(&b),
            _ => self
                .to_f64()
                .partial_cmp(&other.to_f64())
                .unwrap_or(Ordering::Equal),
        }
    }
}

impl fmt::Display for Q {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den.is_one() {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn q(n: i64, d: i64) -> Q {
        Q::new(BigInt::from_i64(n), BigInt::from_i64(d)).unwrap()
    }

    #[test]
    fn reduces_and_normalises_sign() {
        assert_eq!(q(6, -4).to_string(), "-3/2");
        assert_eq!(q(0, 5), q(0, 1));
        assert!(Q::new(BigInt::one(), BigInt::zero()).is_none());
    }

    #[test]
    fn arithmetic() {
        assert_eq!(q(1, 2).add(&q(1, 3)).unwrap(), q(5, 6));
        assert_eq!(q(1, 2).sub(&q(1, 3)).unwrap(), q(1, 6));
        assert_eq!(q(2, 3).mul(&q(3, 4)).unwrap(), q(1, 2));
        assert_eq!(q(2, 3).div(&q(4, 3)).unwrap(), q(1, 2));
        assert_eq!(q(2, 3).powi(-2).unwrap(), q(9, 4));
        assert!(q(0, 1).powi(-1).is_none());
        assert!(q(1, 3) < q(1, 2));
        assert_eq!(q(-7, 2).floor().unwrap().to_i64(), Some(-4));
        assert!((q(1, 3).to_f64() - 1.0 / 3.0).abs() < 1e-15);
    }
}
