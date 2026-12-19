// SPDX-License-Identifier: MIT OR Apache-2.0
//! Arbitrary-precision real evaluation: `N[expr, digits]`.
//!
//! Values are fixed-point integers (`v / 10^p`) over [`BigInt`]. The elementary functions use
//! argument reduction and power series with guard digits; `Pi` is Machin's formula. Nothing is
//! trusted blindly: an expression is evaluated at two working precisions and the answer is
//! given only when both agree to the requested significant digits and the value kept enough
//! significant digits to say anything (an intermediate that underflowed, or a cancellation that
//! ate the digits, is refused instead of printed as a plausible number).

use crate::bigint::BigInt;
use crate::expr::Expr;
use crate::numeric::numeval;
use crate::rational::Q;

/// The most digits `N[expr, digits]` will compute.
pub const MAX_DIGITS: i64 = 2000;

/// What `N[expr, d]` came to.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// `d` significant digits that were confirmed at a second precision.
    Digits(String),
    /// The expression uses something this engine cannot evaluate to many digits yet.
    Unsupported,
    /// The expression is supported but the digits could not be established.
    Unreliable,
}

struct Ctx {
    p: u32,
    s: BigInt,
}

fn pow10(n: u32) -> Option<BigInt> {
    BigInt::from_i64(10).pow(u64::from(n))
}

fn small(n: i64) -> BigInt {
    BigInt::from_i64(n)
}

fn div_small(a: &BigInt, n: i64) -> Option<BigInt> {
    Some(a.divrem(&small(n))?.0)
}

/// `floor(sqrt(n))` for a non-negative value, by Newton's iteration from above.
fn isqrt(n: &BigInt) -> Option<BigInt> {
    if n.is_negative() {
        return None;
    }
    if n.is_zero() {
        return Some(BigInt::zero());
    }
    let two = small(2);
    let mut x = two.pow((n.bits() / 2 + 1) as u64)?;
    loop {
        let y = x.add(&n.divrem(&x)?.0).divrem(&two)?.0;
        if y >= x {
            return Some(x);
        }
        x = y;
    }
}

impl Ctx {
    fn new(p: u32) -> Option<Ctx> {
        Some(Ctx { p, s: pow10(p)? })
    }

    fn int(&self, n: &BigInt) -> Option<BigInt> {
        n.mul(&self.s)
    }

    fn rat(&self, q: &Q) -> Option<BigInt> {
        Some(q.num().mul(&self.s)?.divrem(q.den())?.0)
    }

    fn mul(&self, a: &BigInt, b: &BigInt) -> Option<BigInt> {
        let r = a.mul(b)?.divrem(&self.s)?.0;
        // A product of two non-zero values that is zero has lost every digit.
        if r.is_zero() && !a.is_zero() && !b.is_zero() {
            return None;
        }
        Some(r)
    }

    fn div(&self, a: &BigInt, b: &BigInt) -> Option<BigInt> {
        if b.is_zero() {
            return None;
        }
        let r = a.mul(&self.s)?.divrem(b)?.0;
        if r.is_zero() && !a.is_zero() {
            return None;
        }
        Some(r)
    }

    fn sqrt(&self, a: &BigInt) -> Option<BigInt> {
        isqrt(&a.mul(&self.s)?)
    }

    /// The same context with `extra` more digits, for the inside of one function.
    fn wider(&self, extra: u32) -> Option<Ctx> {
        Ctx::new(self.p.checked_add(extra)?)
    }

    fn up(&self, v: &BigInt, extra: u32) -> Option<BigInt> {
        v.mul(&pow10(extra)?)
    }

    fn down(&self, v: &BigInt, extra: u32) -> Option<BigInt> {
        Some(v.divrem(&pow10(extra)?)?.0)
    }

    fn atan_inv(&self, n: i64) -> Option<BigInt> {
        let n2 = n.checked_mul(n)?;
        let mut term = div_small(&self.s, n)?;
        let mut sum = term.clone();
        let mut k = 1i64;
        let mut neg = true;
        loop {
            term = div_small(&term, n2)?;
            if term.is_zero() {
                return Some(sum);
            }
            k += 2;
            let t = div_small(&term, k)?;
            sum = if neg { sum.sub(&t) } else { sum.add(&t) };
            neg = !neg;
        }
    }

    fn pi(&self) -> Option<BigInt> {
        let c = self.wider(6)?;
        let a = c.atan_inv(5)?.mul(&small(4))?;
        let b = c.atan_inv(239)?;
        let pi = a.sub(&b).mul(&small(4))?;
        self.down(&pi, 6)
    }

    /// `2 * atanh(z)` by its series, for `|z| < 1/2`.
    fn two_atanh(&self, z: &BigInt) -> Option<BigInt> {
        let z2 = self.mul(z, z).unwrap_or_default();
        let mut pw = z.clone();
        let mut sum = z.clone();
        let mut k = 1i64;
        loop {
            pw = self.mul(&pw, &z2).unwrap_or_default();
            if pw.is_zero() {
                break;
            }
            k += 2;
            sum = sum.add(&div_small(&pw, k)?);
        }
        sum.mul(&small(2))
    }

    fn ln2(&self) -> Option<BigInt> {
        let c = self.wider(4)?;
        let third = div_small(&c.s, 3)?;
        self.down(&c.two_atanh(&third)?, 4)
    }

    fn ln(&self, x: &BigInt) -> Option<BigInt> {
        if x.signum() <= 0 {
            return None;
        }
        let c = self.wider(6 + (x.bits() as f64).log10() as u32)?;
        let x = self.up(x, c.p - self.p)?;
        // x = m * 2^k with m close to 1.
        let k0 = x.bits() as i64 - c.s.bits() as i64;
        let mut k = k0;
        let mut m = if k0 >= 0 {
            x.divrem(&small(2).pow(k0 as u64)?)?.0
        } else {
            x.mul(&small(2).pow(k0.unsigned_abs())?)?
        };
        let hi = c.s.mul(&small(3))?.divrem(&small(2))?.0;
        let lo = c.s.mul(&small(3))?.divrem(&small(4))?.0;
        while m > hi {
            m = div_small(&m, 2)?;
            k += 1;
        }
        while m < lo {
            m = m.mul(&small(2))?;
            k -= 1;
        }
        let z = c.div(&m.sub(&c.s), &m.add(&c.s))?;
        let z = c.two_atanh(&z)?;
        let r = z.add(&c.ln2()?.mul(&small(k))?);
        self.down(&r, c.p - self.p)
    }

    fn exp(&self, x: &BigInt) -> Option<BigInt> {
        // exp(x) = exp(x / 2^t)^(2^t): squaring doubles the relative error each time, so the
        // inside runs with the digits that the t squarings will cost.
        let int_bits = x.bits().saturating_sub(self.s.bits()) as u32;
        if int_bits > 24 {
            return None;
        }
        let s_red = ((self.p as f64 * 3.33).sqrt() as u32).max(8);
        let t = int_bits + s_red;
        let extra = 6 + (f64::from(t) * 0.31) as u32 + (int_bits as f64 * 0.31) as u32;
        let c = self.wider(extra)?;
        let xe = self.up(x, extra)?;
        let r = xe.divrem(&small(2).pow(u64::from(t))?)?.0;
        let mut term = c.s.clone();
        let mut sum = c.s.clone();
        let mut k = 1i64;
        loop {
            term = div_small(&c.mul(&term, &r).unwrap_or_default(), k)?;
            if term.is_zero() {
                break;
            }
            sum = sum.add(&term);
            k += 1;
        }
        for _ in 0..t {
            sum = c.mul(&sum, &sum)?;
        }
        let out = self.down(&sum, extra)?;
        if out.is_zero() {
            return None;
        }
        Some(out)
    }

    /// sin and cos of `x` together.
    fn sin_cos(&self, x: &BigInt) -> Option<(BigInt, BigInt)> {
        let mag = (x.bits() as f64 * 0.302) as u32;
        let extra = 8 + mag;
        let c = self.wider(extra)?;
        let xe = self.up(x, extra)?;
        let half_pi = div_small(&c.pi()?, 2)?;
        // n = round(x / (pi/2)).
        let two = small(2);
        let n = xe
            .mul(&two)?
            .add(&half_pi)
            .divmod_floor(&half_pi.mul(&two)?)?
            .0;
        let r = xe.sub(&n.mul(&half_pi)?);
        let r2 = c.mul(&r, &r).unwrap_or_default();
        // sin series and cos series on |r| <= pi/4.
        let mut sin = r.clone();
        let mut term = r.clone();
        let mut k = 1i64;
        loop {
            term = c.mul(&term, &r2).unwrap_or_default();
            term = div_small(&term, (k + 1) * (k + 2))?.neg();
            if term.is_zero() {
                break;
            }
            sin = sin.add(&term);
            k += 2;
        }
        let mut cos = c.s.clone();
        let mut term = c.s.clone();
        let mut k = 0i64;
        loop {
            term = c.mul(&term, &r2).unwrap_or_default();
            term = div_small(&term, (k + 1) * (k + 2))?.neg();
            if term.is_zero() {
                break;
            }
            cos = cos.add(&term);
            k += 2;
        }
        let q = n.divmod_floor(&small(4))?.1.to_i64()?;
        let (s, co) = match q {
            0 => (sin, cos),
            1 => (cos, sin.neg()),
            2 => (sin.neg(), cos.neg()),
            _ => (cos.neg(), sin),
        };
        Some((self.down(&s, extra)?, self.down(&co, extra)?))
    }

    fn atan(&self, x: &BigInt) -> Option<BigInt> {
        let c = self.wider(8)?;
        let xe = self.up(x, 8)?;
        let neg = xe.is_negative();
        let mut a = xe.abs();
        let mut flip = false;
        if a > c.s {
            a = c.div(&c.s, &a)?;
            flip = true;
        }
        let halvings = 4u32;
        for _ in 0..halvings {
            let root = c.sqrt(&c.s.add(&c.mul(&a, &a).unwrap_or_default()))?;
            a = c.div(&a, &c.s.add(&root))?;
        }
        let a2 = c.mul(&a, &a).unwrap_or_default();
        let mut pw = a.clone();
        let mut sum = a.clone();
        let mut k = 1i64;
        let mut negt = true;
        loop {
            pw = c.mul(&pw, &a2).unwrap_or_default();
            if pw.is_zero() {
                break;
            }
            k += 2;
            let t = div_small(&pw, k)?;
            sum = if negt { sum.sub(&t) } else { sum.add(&t) };
            negt = !negt;
        }
        let mut r = sum.mul(&small(1 << halvings))?;
        if flip {
            r = div_small(&c.pi()?, 2)?.sub(&r);
        }
        if neg {
            r = r.neg();
        }
        self.down(&r, 8)
    }

    fn pow_int(&self, a: &BigInt, n: i64) -> Option<BigInt> {
        let mut e = n.unsigned_abs();
        if e > 1 << 20 {
            return None;
        }
        let mut base = a.clone();
        let mut acc = self.s.clone();
        while e > 0 {
            if e & 1 == 1 {
                acc = self.mul(&acc, &base)?;
            }
            e >>= 1;
            if e > 0 {
                base = self.mul(&base, &base)?;
            }
        }
        if n < 0 {
            self.div(&self.s, &acc)
        } else {
            Some(acc)
        }
    }

    fn power(&self, a: &Expr, b: &Expr, depth: u32) -> Option<BigInt> {
        if let Expr::Int(n) = b {
            let n = n.to_i64()?;
            return self.pow_int(&self.eval(a, depth + 1)?, n);
        }
        let base_is_e = a.as_sym() == Some("E");
        let x = if base_is_e {
            None
        } else {
            Some(self.eval(a, depth + 1)?)
        };
        if let (Some(x), Expr::Rat(q)) = (&x, b) {
            if q.num().is_one() && *q.den() == small(2) {
                return if x.is_negative() { None } else { self.sqrt(x) };
            }
        }
        let e = self.eval(b, depth + 1)?;
        match x {
            None => self.exp(&e),
            Some(x) => {
                if x.signum() <= 0 {
                    return None;
                }
                let l = self.ln(&x)?;
                self.exp(&self.mul(&e, &l)?)
            }
        }
    }

    fn eval(&self, e: &Expr, depth: u32) -> Option<BigInt> {
        if depth > 200 {
            return None;
        }
        match e {
            Expr::Int(n) => self.int(n),
            Expr::Rat(q) => self.rat(q),
            Expr::Real(_) | Expr::Str(_) => None,
            Expr::Sym(s) => match s.as_str() {
                "Pi" => self.pi(),
                "E" => self.exp(&self.s),
                "Degree" => div_small(&self.pi()?, 180),
                "GoldenRatio" => {
                    let r = self.sqrt(&self.int(&BigInt::from_i64(5))?)?;
                    div_small(&self.s.add(&r), 2)
                }
                _ => None,
            },
            Expr::App(h, a) => self.eval_app(h.as_sym()?, a, depth),
        }
    }

    fn eval_app(&self, name: &str, a: &[Expr], depth: u32) -> Option<BigInt> {
        let one = |me: &Ctx| -> Option<BigInt> {
            match a {
                [x] => me.eval(x, depth + 1),
                _ => None,
            }
        };
        match name {
            "Plus" => {
                let mut sum = BigInt::zero();
                for x in a {
                    sum = sum.add(&self.eval(x, depth + 1)?);
                }
                Some(sum)
            }
            "Times" => {
                let mut acc = self.s.clone();
                for x in a {
                    acc = self.mul(&acc, &self.eval(x, depth + 1)?)?;
                }
                Some(acc)
            }
            "Power" => match a {
                [b, e] => self.power(b, e, depth),
                _ => None,
            },
            "Sqrt" => {
                let x = one(self)?;
                self.sqrt(&x)
            }
            "Exp" => self.exp(&one(self)?),
            "Log" => match a {
                [x] => self.ln(&self.eval(x, depth + 1)?),
                [b, x] => {
                    let lb = self.ln(&self.eval(b, depth + 1)?)?;
                    self.div(&self.ln(&self.eval(x, depth + 1)?)?, &lb)
                }
                _ => None,
            },
            "Sin" => Some(self.sin_cos(&one(self)?)?.0),
            "Cos" => Some(self.sin_cos(&one(self)?)?.1),
            "Tan" => {
                let (s, c) = self.sin_cos(&one(self)?)?;
                self.div(&s, &c)
            }
            "Cot" => {
                let (s, c) = self.sin_cos(&one(self)?)?;
                self.div(&c, &s)
            }
            "Sec" => {
                let (_, c) = self.sin_cos(&one(self)?)?;
                self.div(&self.s, &c)
            }
            "Csc" => {
                let (s, _) = self.sin_cos(&one(self)?)?;
                self.div(&self.s, &s)
            }
            "ArcTan" => match a {
                [x] => self.atan(&self.eval(x, depth + 1)?),
                [x, y] => {
                    // ArcTan[x, y]: the angle of the point (x, y).
                    let (x, y) = (self.eval(x, depth + 1)?, self.eval(y, depth + 1)?);
                    self.atan2(&y, &x)
                }
                _ => None,
            },
            "ArcSin" => {
                let x = one(self)?;
                let d = self.s.sub(&self.mul(&x, &x)?);
                if d.is_negative() {
                    return None;
                }
                if d.is_zero() {
                    let h = div_small(&self.pi()?, 2)?;
                    return Some(if x.is_negative() { h.neg() } else { h });
                }
                self.atan(&self.div(&x, &self.sqrt(&d)?)?)
            }
            "ArcCos" => {
                let x = one(self)?;
                let d = self.s.sub(&self.mul(&x, &x)?);
                if d.is_negative() {
                    return None;
                }
                let h = div_small(&self.pi()?, 2)?;
                if d.is_zero() {
                    return Some(if x.is_negative() {
                        self.pi()?
                    } else {
                        BigInt::zero()
                    });
                }
                Some(h.sub(&self.atan(&self.div(&x, &self.sqrt(&d)?)?)?))
            }
            "Sinh" | "Cosh" | "Tanh" => {
                let x = one(self)?;
                let ep = self.exp(&x)?;
                let en = self.div(&self.s, &ep)?;
                match name {
                    "Sinh" => div_small(&ep.sub(&en), 2),
                    "Cosh" => div_small(&ep.add(&en), 2),
                    _ => self.div(&ep.sub(&en), &ep.add(&en)),
                }
            }
            "Abs" => Some(one(self)?.abs()),
            "Factorial" => match a {
                [Expr::Int(n)] => {
                    let n = n.to_i64()?;
                    if !(0..=20_000).contains(&n) {
                        return None;
                    }
                    let mut f = BigInt::one();
                    for k in 2..=n {
                        f = f.mul(&small(k))?;
                    }
                    self.int(&f)
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn atan2(&self, y: &BigInt, x: &BigInt) -> Option<BigInt> {
        if x.is_zero() && y.is_zero() {
            return None;
        }
        if x.is_zero() {
            let h = div_small(&self.pi()?, 2)?;
            return Some(if y.is_negative() { h.neg() } else { h });
        }
        let a = self.atan(&self.div(y, x)?)?;
        if x.is_negative() {
            let pi = self.pi()?;
            Some(if y.is_negative() {
                a.sub(&pi)
            } else {
                a.add(&pi)
            })
        } else {
            Some(a)
        }
    }
}

/// `v / 10^p` rounded to `digits` significant digits, as `(negative, digits, exponent)` with the
/// value `0.d1d2d3... * 10^exponent`; `None` when `v` is zero.
fn significant(v: &BigInt, p: u32, digits: usize) -> Option<(bool, String, i64)> {
    if v.is_zero() {
        return None;
    }
    let text = v.abs().to_string();
    let exp = text.len() as i64 - i64::from(p);
    let mut ds: Vec<u8> = text.bytes().map(|b| b - b'0').collect();
    if ds.len() > digits {
        let round_up = ds.get(digits).is_some_and(|d| *d >= 5);
        ds.truncate(digits);
        if round_up {
            let mut i = ds.len();
            loop {
                if i == 0 {
                    ds.insert(0, 1);
                    ds.truncate(digits);
                    return Some((
                        v.is_negative(),
                        ds.iter().map(|d| char::from(b'0' + d)).collect(),
                        exp + 1,
                    ));
                }
                i -= 1;
                match ds.get_mut(i) {
                    Some(d) if *d == 9 => *d = 0,
                    Some(d) => {
                        *d += 1;
                        break;
                    }
                    None => break,
                }
            }
        }
    } else {
        while ds.len() < digits {
            ds.push(0);
        }
    }
    Some((
        v.is_negative(),
        ds.iter().map(|d| char::from(b'0' + d)).collect(),
        exp,
    ))
}

fn format(neg: bool, ds: &str, exp: i64) -> String {
    // value = 0.ds * 10^exp
    let sign = if neg { "-" } else { "" };
    let n = ds.len() as i64;
    if (-5..=0).contains(&(exp - 1)) && exp <= 0 {
        // 0.000ddd
        let zeros = "0".repeat((-exp) as usize);
        return format!("{sign}0.{zeros}{ds}");
    }
    if exp > 0 && exp <= n {
        let (i, f) = ds.split_at(exp as usize);
        let f = if f.is_empty() { "0" } else { f };
        return format!("{sign}{i}.{f}");
    }
    if exp > n && exp <= n + 5 {
        let zeros = "0".repeat((exp - n) as usize);
        return format!("{sign}{ds}{zeros}.");
    }
    let (first, rest) = ds.split_at(1);
    format!("{sign}{first}.{rest}*^{}", exp - 1)
}

/// Evaluate `e` to `digits` significant digits.
pub fn evaluate(e: &Expr, digits: usize) -> Outcome {
    let mag = numeval(e, &[])
        .filter(|v| v.is_finite() && *v != 0.0)
        .map(|v| v.abs().log10().floor() as i64);
    let lead_zeros = mag.map_or(0, |m| (-m).max(0)) as u32;
    let int_digits = mag.map_or(0, |m| (m + 1).max(0)) as u32;
    let mut base = digits as u32 + 12 + lead_zeros;
    for _ in 0..3 {
        let run = |p: u32| -> Option<(BigInt, u32)> {
            let ctx = Ctx::new(p)?;
            Some((ctx.eval(e, 0)?, p))
        };
        let Some((v1, p1)) = run(base) else {
            return Outcome::Unsupported;
        };
        let Some((v2, p2)) = run(base + 24 + int_digits) else {
            return Outcome::Unreliable;
        };
        // The value must keep digits beyond the ones asked for, or cancellation ate them.
        let kept = v1.abs().to_string().len() as i64;
        let ok_size = !v1.is_zero() && kept >= digits as i64 + 6;
        let a = significant(&v1, p1, digits);
        let b = significant(&v2, p2, digits);
        if ok_size {
            if let (Some(a), Some(b)) = (a, b) {
                if a == b {
                    return Outcome::Digits(format(a.0, &a.1, a.2));
                }
            }
        }
        base += 40 + int_digits;
    }
    Outcome::Unreliable
}

/// The expression a confirmed result is stored as: `BigReal["3.14159...", digits]`.
pub fn big_real(text: String, digits: usize) -> Expr {
    Expr::app("BigReal", vec![Expr::Str(text), Expr::int(digits as i64)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn n(src: &str, d: usize) -> Outcome {
        let e = parse(src).unwrap_or_else(|_| Expr::sym("ParseError"));
        evaluate(&e, d)
    }

    fn digits(src: &str, d: usize) -> String {
        match n(src, d) {
            Outcome::Digits(s) => s,
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn pi_and_e_to_fifty_digits() {
        assert_eq!(
            digits("Pi", 50),
            "3.1415926535897932384626433832795028841971693993751"
        );
        assert_eq!(
            digits("E", 50),
            "2.7182818284590452353602874713526624977572470937000"
        );
    }

    #[test]
    fn square_root_and_golden_ratio() {
        assert_eq!(
            digits("Power[2, 1/2]", 40),
            "1.414213562373095048801688724209698078570"
        );
        assert_eq!(digits("GoldenRatio", 30), "1.61803398874989484820458683437");
    }

    #[test]
    fn exponential_and_logarithm() {
        // exp(1) agrees with E; log(2) is the well-known constant.
        assert_eq!(
            digits("Log[2]", 40),
            "0.6931471805599453094172321214581765680755"
        );
        assert_eq!(digits("Exp[1]", 30), digits("E", 30));
        assert_eq!(
            digits("Log[Exp[7/3]]", 30),
            "2.33333333333333333333333333333"
        );
    }

    #[test]
    fn trigonometry() {
        assert_eq!(
            digits("Sin[1]", 40),
            "0.8414709848078965066525023216302989996226"
        );
        assert_eq!(
            digits("Cos[1]", 40),
            "0.5403023058681397174009366074429766037323"
        );
        assert_eq!(
            digits("ArcTan[1]", 40),
            "0.7853981633974483096156608458198757210493"
        );
        // A large argument needs Pi to more digits than the answer.
        assert_eq!(digits("Sin[10^20]", 20), "-0.64525128526578084421");
    }

    /// Values produced by mpmath at 80 digits, used only as an outside reference.
    #[test]
    fn agrees_with_an_independent_library() {
        let cases = [
            ("Sin[10^5]", 30, "0.0357487979720165093164705006958"),
            ("Cos[10^30]", 30, "-0.995931194405395702394248587997"),
            ("Tan[2]", 30, "-2.18503986326151899164330610231"),
            ("ArcTan[-1, -1]", 30, "-2.35619449019234492884698253746"),
            (
                "Exp[Pi Sqrt[163]]",
                40,
                "262537412640768743.9999999999992500725972",
            ),
            ("Power[2, 3/7]", 30, "1.34590019263235613194283260375"),
            ("ArcCos[7/10]", 30, "0.795398830184143555490968338925"),
            ("Pi - 355/113", 25, "-2.667641890624223123689329*^-7"),
            ("Sinh[3]", 30, "10.0178749274099018989745936195"),
        ];
        for (src, d, want) in cases {
            assert_eq!(digits(src, d), want, "{src}");
        }
    }

    #[test]
    fn two_thousand_digits_of_pi_end_where_they_should() {
        // The whole string was compared with mpmath once; the test keeps the prefix and length.
        let s = digits("Pi", 2000);
        assert!(s.starts_with("3.14159265358979323846264338327950288419716939937510582097494459"));
        assert_eq!(s.len(), 2001);
    }

    #[test]
    fn big_and_small_values_keep_their_digits() {
        assert_eq!(
            digits("Exp[100]", 30),
            "2.68811714181613544841262555158*^43"
        );
        assert_eq!(digits("Exp[-50]", 25), "1.928749847963917783017343*^-22");
    }

    #[test]
    fn cancellation_is_refused_not_invented() {
        // Exactly zero at every precision: there are no digits to give.
        assert_ne!(
            n("Plus[Exp[1], Times[-1, E]]", 20),
            Outcome::Digits("0".into())
        );
        // exp(-1000) * exp(1000) = 1, but exp(-1000) underflows the working precision.
        let r = n("Times[Exp[-1000], Exp[1000]]", 20);
        assert!(
            matches!(r, Outcome::Unsupported | Outcome::Unreliable),
            "{r:?}"
        );
    }

    #[test]
    fn unsupported_things_are_reported() {
        assert_eq!(n("Gamma[1/3]", 30), Outcome::Unsupported);
        assert_eq!(n("x + 1", 30), Outcome::Unsupported);
        assert_eq!(n("Log[-1]", 30), Outcome::Unsupported);
    }
}
