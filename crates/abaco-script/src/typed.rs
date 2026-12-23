// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integer classes and `single`.
//!
//! A [`TypedArr`] is an ordinary array plus its class. The numbers are held as `f64`, which
//! represents every `single` and every integer of up to 32 bits exactly. Integers of 64 bits
//! are exact up to 2^53 and wherever `f64` can hold them; an operation whose 64-bit result has
//! no exact `f64` is refused with an error instead of losing its low bits. The two largest
//! values, `intmax('int64')` and `intmax('uint64')`, are held as the power of two one above
//! them, which no other value of the class can be.
//!
//! The rules are MATLAB's: integer results are rounded to the nearest (halves away from zero)
//! and saturate at the ends of the class; an integer class wins over `single`, and `single`
//! over `double`; two integer classes do not mix. A `single` result is computed in `double`
//! and rounded once, so sums of many `single` values can differ from a program that rounds at
//! every step (they are closer to the true value).

use crate::ast::{BinOp, UnOp};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::value::{Arr, Value};
use num_complex::Complex64;
use std::sync::Arc;

pub use abaco_formats::mat::NumClass;

/// 2^53: whole numbers up to here are exact in `f64`.
const EXACT: f64 = 9_007_199_254_740_992.0;

/// An array of an integer class or `single`.
#[derive(Clone, Debug, PartialEq)]
pub struct TypedArr {
    /// The class; never `double`.
    pub class: NumClass,
    /// The numbers: `Value::Num`, `Value::Nd`, or `Value::Cplx` for `single` only.
    pub v: Value,
}

/// The smallest and largest value of an integer class; `None` for `single` and `double`.
pub fn limits(class: NumClass) -> Option<(i128, i128)> {
    Some(match class {
        NumClass::Int8 => (i8::MIN.into(), i8::MAX.into()),
        NumClass::UInt8 => (0, u8::MAX.into()),
        NumClass::Int16 => (i16::MIN.into(), i16::MAX.into()),
        NumClass::UInt16 => (0, u16::MAX.into()),
        NumClass::Int32 => (i32::MIN.into(), i32::MAX.into()),
        NumClass::UInt32 => (0, u32::MAX.into()),
        NumClass::Int64 => (i64::MIN.into(), i64::MAX.into()),
        NumClass::UInt64 => (0, u64::MAX.into()),
        NumClass::Single | NumClass::Double => return None,
    })
}

/// `true` for the integer classes.
pub fn is_int(class: NumClass) -> bool {
    limits(class).is_some()
}

fn is_wide(class: NumClass) -> bool {
    matches!(class, NumClass::Int64 | NumClass::UInt64)
}

/// One number rounded and saturated to `class`.
fn fit(class: NumClass, x: f64) -> f64 {
    match limits(class) {
        Some((lo, hi)) => {
            if x.is_nan() {
                0.0
            } else {
                // adding zero turns -0 into 0, which integers do not have
                x.round().clamp(lo as f64, hi as f64) + 0.0
            }
        }
        None if class == NumClass::Single => f64::from(x as f32),
        None => x,
    }
}

/// The exact integer a stored number stands for.
fn decode(class: NumClass, x: f64) -> i128 {
    match limits(class) {
        Some((lo, hi)) => (x as i128).clamp(lo, hi),
        None => x as i128,
    }
}

/// An exact integer saturated and stored, or an error when `f64` cannot hold it.
fn encode(class: NumClass, r: i128) -> Result<f64> {
    let Some((lo, hi)) = limits(class) else {
        return Ok(r as f64);
    };
    let r = r.clamp(lo, hi);
    let x = r as f64;
    if r == hi || x as i128 == r {
        Ok(x)
    } else {
        inexact(class)
    }
}

/// `true` when `v` holds 64-bit integers past 2^53 other than the ends of the class, which a
/// reader may have rounded.
pub fn beyond_exact(class: NumClass, v: &Value) -> bool {
    let Some((lo, hi)) = limits(class).filter(|_| is_wide(class)) else {
        return false;
    };
    crate::nd::as_nd(v).is_ok_and(|a| {
        a.d.iter()
            .any(|&x| x.abs() > EXACT && x != lo as f64 && x != hi as f64)
    })
}

fn inexact<T>(class: NumClass) -> Result<T> {
    err(
        "Abaco:precision",
        format!(
            "this {} result is beyond 2^53 and cannot be held exactly; Ábaco stores 64-bit integers with 53 significant bits",
            class.name()
        ),
    )
}

fn map(v: &Value, f: impl Fn(f64) -> f64) -> Result<Value> {
    Ok(match v {
        Value::Nd(a) => Value::Nd(Arc::new(crate::nd::NdArr {
            dims: a.dims.clone(),
            d: a.d.iter().map(|&x| f(x)).collect(),
            logical: false,
        })),
        other => Value::Num(other.to_real()?.map(|&x| f(x))),
    })
}

fn wrap(class: NumClass, v: Value) -> Value {
    if class == NumClass::Double {
        v
    } else {
        Value::Typed(Arc::new(TypedArr { class, v }))
    }
}

/// The array `v`, made of elements of `t`, with the class of `t`.
pub fn with_values(t: &TypedArr, v: Value) -> Value {
    wrap(t.class, v)
}

/// `v` converted to `class`, as `int8(v)` or `single(v)` do.
pub fn cast(class: NumClass, v: &Value) -> Result<Value> {
    let v = plain(v);
    if let Value::Cplx(a) = &v {
        if is_int(class) {
            return err(
                "Abaco:unsupported",
                format!(
                    "a complex value cannot be converted to {}: use real() first",
                    class.name()
                ),
            );
        }
        let f = |x: f64| fit(class, x);
        return Ok(wrap(
            class,
            Value::Cplx(a.map(|z| Complex64::new(f(z.re), f(z.im)))),
        ));
    }
    if !v.is_numeric_like() {
        return err(
            "Abaco:type",
            format!("cannot convert {} to {}", v.describe(), class.name()),
        );
    }
    Ok(wrap(class, map(&v, |x| fit(class, x))?))
}

/// The value without its class: the same numbers as `double`.
pub fn plain(v: &Value) -> Value {
    match v {
        Value::Typed(t) => t.v.clone(),
        other => other.clone(),
    }
}

/// The class of a typed value.
pub fn class_of(v: &Value) -> Option<NumClass> {
    match v {
        Value::Typed(t) => Some(t.class),
        _ => None,
    }
}

/// The class that wins when values meet: the first integer class, then `single`.
pub fn common(vals: &[Value]) -> Option<NumClass> {
    let mut found = None;
    for c in vals.iter().filter_map(class_of) {
        if is_int(c) {
            return Some(c);
        }
        found = Some(c);
    }
    found
}

/// The numbers for display: `single` values become the shortest decimal that names them, so
/// `format long` does not show digits a `single` does not have.
pub fn shown(t: &TypedArr) -> Value {
    if t.class != NumClass::Single {
        return t.v.clone();
    }
    let short = |x: f64| (x as f32).to_string().parse::<f64>().unwrap_or(x);
    match &t.v {
        Value::Cplx(a) => Value::Cplx(a.map(|z| Complex64::new(short(z.re), short(z.im)))),
        other => map(other, short).unwrap_or_else(|_| other.clone()),
    }
}

/// The digits of the largest 64-bit value, when a scalar holds it: its stored `f64` is one
/// higher.
pub fn max_text(class: NumClass, x: f64) -> Option<String> {
    let (_, hi) = limits(class)?;
    (is_wide(class) && x == hi as f64).then(|| hi.to_string())
}

/// Every digit of each element of an integer matrix; `None` for `single` and N-d arrays.
pub fn digits(t: &TypedArr) -> Option<Arr<String>> {
    match &t.v {
        Value::Num(a) if is_int(t.class) => Some(a.map(|&x| decode(t.class, x).to_string())),
        _ => None,
    }
}

/// Every digit of an integer scalar.
pub fn scalar_digits(t: &TypedArr) -> Option<String> {
    digits(t).filter(Arr::is_scalar)?.d.into_iter().next()
}

// ---------- operators ----------

/// The class of `a op b`, or an error when the classes do not mix.
fn operand_class(op: BinOp, a: &Value, b: &Value) -> Result<NumClass> {
    let int = |v: &Value| class_of(v).filter(|&c| is_int(c));
    let symbol = crate::ops::op_symbol(op);
    match (int(a), int(b)) {
        (Some(x), Some(y)) if x != y => err(
            "Abaco:type",
            format!(
                "`{symbol}` cannot combine {} with {}: convert one of them first",
                x.name(),
                y.name()
            ),
        ),
        (Some(x), Some(_)) => Ok(x),
        (Some(x), None) | (None, Some(x)) => {
            let other = if int(a).is_some() { b } else { a };
            if other.numel() == 1 {
                return Ok(x);
            }
            err(
                "Abaco:type",
                format!(
                    "`{symbol}` combines {} with a scalar or with another {}, not with {}: convert the array with {}()",
                    x.name(),
                    x.name(),
                    other.describe(),
                    x.name()
                ),
            )
        }
        (None, None) => Ok(NumClass::Single),
    }
}

/// `a op b` when either side is typed.
pub fn binary(op: BinOp, a: &Value, b: &Value) -> Result<Value> {
    let (x, y) = (plain(a), plain(b));
    match op {
        BinOp::Eq
        | BinOp::Ne
        | BinOp::Lt
        | BinOp::Le
        | BinOp::Gt
        | BinOp::Ge
        | BinOp::And
        | BinOp::Or => return crate::ops::binary(op, &x, &y),
        _ => {}
    }
    if !(x.is_numeric_like() && y.is_numeric_like()) {
        return crate::ops::binary(op, &x, &y);
    }
    let class = operand_class(op, a, b)?;
    if !is_int(class) {
        return cast(class, &crate::ops::binary(op, &x, &y)?);
    }
    let elementwise = match op {
        BinOp::Mul if a.numel() == 1 || b.numel() == 1 => BinOp::ElemMul,
        BinOp::Div if b.numel() == 1 => BinOp::ElemDiv,
        BinOp::LDiv if a.numel() == 1 => BinOp::ElemLDiv,
        BinOp::Pow if a.numel() == 1 && b.numel() == 1 => BinOp::ElemPow,
        BinOp::Mul | BinOp::Div | BinOp::LDiv | BinOp::Pow => {
            return err(
                "Abaco:type",
                format!(
                    "matrix `{}` is not defined for {}: use `.{}` for element-wise, or convert with double()",
                    crate::ops::op_symbol(op),
                    class.name(),
                    crate::ops::op_symbol(op)
                ),
            )
        }
        other => other,
    };
    if is_wide(class) {
        return wide(class, elementwise, &x, &y);
    }
    let r = crate::ops::binary(elementwise, &x, &y)?;
    if matches!(r, Value::Cplx(_)) {
        return err(
            "Abaco:type",
            format!(
                "a negative {} with a fractional exponent gives a complex result; convert with double() first",
                class.name()
            ),
        );
    }
    cast(class, &r)
}

/// Rounded quotient of whole numbers, halves away from zero; `None` when `q` is zero.
fn divide(p: i128, q: i128) -> Option<i128> {
    let quotient = p.checked_div(q)?;
    let rest = p.checked_rem(q)?;
    let up = rest.unsigned_abs() >= q.unsigned_abs() - rest.unsigned_abs();
    let sign = if (p < 0) == (q < 0) { 1 } else { -1 };
    Some(if rest != 0 && up {
        quotient + sign
    } else {
        quotient
    })
}

/// 64-bit arithmetic: exact on whole operands, refused when the result has no exact `f64`.
fn wide(class: NumClass, op: BinOp, a: &Value, b: &Value) -> Result<Value> {
    let one = |x: f64, y: f64| -> Result<f64> {
        let whole = |v: f64| v.is_finite() && v.fract() == 0.0 && v.abs() < 1.9e19;
        if whole(x) && whole(y) {
            let (p, q) = (decode(class, x), decode(class, y));
            // a double operand may lie outside the class: only what the class holds is decoded
            let (p, q) = (
                if p as f64 == x { p } else { x as i128 },
                if q as f64 == y { q } else { y as i128 },
            );
            let exact = match op {
                BinOp::Add => Some(p + q),
                BinOp::Sub => Some(p - q),
                BinOp::ElemMul => p.checked_mul(q),
                BinOp::ElemDiv => divide(p, q),
                BinOp::ElemLDiv => divide(q, p),
                BinOp::ElemPow => u32::try_from(q).ok().and_then(|n| p.checked_pow(n)),
                _ => None,
            };
            if let Some(r) = exact {
                return encode(class, r);
            }
        }
        let r = match op {
            BinOp::Add => x + y,
            BinOp::Sub => x - y,
            BinOp::ElemMul => x * y,
            BinOp::ElemDiv => x / y,
            BinOp::ElemLDiv => y / x,
            _ => x.powf(y),
        };
        rounded(class, r)
    };
    let (a, b) = (crate::nd::as_nd(a)?, crate::nd::as_nd(b)?);
    let failed = std::cell::RefCell::new(None);
    let (dims, d) = crate::nd::zip(&a, &b, |x, y| {
        one(x, y).unwrap_or_else(|e| {
            failed.borrow_mut().get_or_insert(e);
            0.0
        })
    })?;
    match failed.into_inner() {
        Some(e) => Err(e),
        None => Ok(wrap(class, crate::nd::make(dims, d, false)?)),
    }
}

/// The result of 64-bit arithmetic with a fraction, which is computed in `f64`; refused beyond
/// 2^51, where `f64` no longer has the digits to round it.
fn rounded(class: NumClass, x: f64) -> Result<f64> {
    let r = fit(class, x);
    let saturated = limits(class).is_some_and(|(lo, hi)| x <= lo as f64 || x >= hi as f64);
    if is_wide(class) && r.abs() > EXACT / 4.0 && !saturated {
        return inexact(class);
    }
    Ok(r)
}

/// A unary operator on a typed value.
pub fn unary(op: UnOp, t: &TypedArr) -> Result<Value> {
    match op {
        UnOp::Pos => Ok(wrap(t.class, t.v.clone())),
        UnOp::Not => crate::ops::unary(op, &t.v),
        UnOp::Neg if is_wide(t.class) => wide(t.class, BinOp::Sub, &Value::num(0.0), &t.v),
        UnOp::Neg => cast(t.class, &crate::ops::unary(op, &t.v)?),
    }
}

/// `start:step:stop` when a bound is typed.
pub fn range(a: &Value, step: Option<&Value>, b: &Value) -> Result<Value> {
    let mut ends = vec![a.clone(), b.clone()];
    ends.extend(step.cloned());
    let class = common(&ends).unwrap_or(NumClass::Double);
    let st = step.map_or(Ok(1.0), |s| s.scalar_f64("the step of a range"))?;
    let (x, y) = (
        a.scalar_f64("the start of a range")?,
        b.scalar_f64("the end of a range")?,
    );
    if is_int(class) && (x.fract() != 0.0 || st.fract() != 0.0) {
        return err(
            "Abaco:range",
            format!("a range of {} needs a whole start and step", class.name()),
        );
    }
    cast(class, &crate::interp::make_range(x, st, y)?)
}

// ---------- indexing and joining ----------

/// `target(args) = rhs` when either side is typed. The target keeps its class; an empty
/// `[]` takes the class of what is stored.
pub fn assign(target: &mut Value, args: &[crate::index::Sel], rhs: &Value) -> Result<()> {
    let fresh = target.is_empty() && matches!(target, Value::Num(_));
    let class = match class_of(target) {
        Some(c) => Some(c),
        None if fresh => class_of(rhs),
        None => None,
    };
    let Some(class) = class else {
        return crate::index::assign_value(target, args, &plain(rhs));
    };
    if !rhs.is_numeric_like() {
        return err(
            "Abaco:type",
            format!(
                "cannot store {} into a {} array",
                rhs.describe(),
                class.name()
            ),
        );
    }
    let value = plain(&cast(class, rhs)?);
    if let Value::Typed(t) = target {
        return crate::index::assign_value(&mut std::sync::Arc::make_mut(t).v, args, &value);
    }
    let mut inner = plain(target);
    crate::index::assign_value(&mut inner, args, &value)?;
    *target = wrap(class, inner);
    Ok(())
}

/// `[a, b]` or `[a; b]` when some part is typed.
pub fn concat(vals: &[Value], horizontal: bool) -> Result<Value> {
    if vals.iter().any(|v| matches!(v, Value::Cell(_))) {
        // the parts become cells and keep their class
        let parts: Vec<Value> = vals
            .iter()
            .map(|v| match v {
                Value::Cell(_) => v.clone(),
                other => Value::Cell(Arr::scalar(other.clone())),
            })
            .collect();
        return crate::index::concat(&parts, horizontal);
    }
    let parts: Vec<Value> = vals.iter().map(plain).collect();
    let joined = crate::index::concat(&parts, horizontal)?;
    match common(vals) {
        Some(c) if !matches!(joined, Value::Str(_)) => cast(c, &joined),
        _ => Ok(joined),
    }
}

// ---------- built-in functions ----------

type Res = Result<Option<Vec<Value>>>;

fn some(v: Value) -> Res {
    Ok(Some(vec![v]))
}

/// Built-ins that see the typed value itself: they ask for its class, hold it, or are defined
/// through the operators and indexing above.
const AS_IS: &[&str] = &[
    "arrayfun",
    "assert",
    "cast",
    "cell",
    "cell2mat",
    "cellfun",
    "class",
    "clear",
    "ctranspose",
    "deal",
    "disp",
    "display",
    "error",
    "feval",
    "fprintf",
    "func2str",
    "getfield",
    "horzcat",
    "input",
    "int16",
    "int2str",
    "int32",
    "int64",
    "int8",
    "intmax",
    "intmin",
    "isa",
    "isequal",
    "isequaln",
    "isfield",
    "isfloat",
    "isinteger",
    "isnumeric",
    "isreal",
    "minus",
    "mtimes",
    "mat2str",
    "num2cell",
    "num2str",
    "plus",
    "power",
    "printf",
    "rdivide",
    "save",
    "setfield",
    "single",
    "sprintf",
    "struct",
    "swapbytes",
    "structfun",
    "times",
    "transpose",
    "typecast",
    "uint16",
    "uint32",
    "uint64",
    "uint8",
    "vertcat",
    "warning",
    "who",
    "whos",
];

/// Built-ins that move, choose or repeat elements, or change one without losing digits: the
/// class stays on the first output.
const MOVING: &[&str] = &[
    "abs",
    "blkdiag",
    "cat",
    "ceil",
    "circshift",
    "conj",
    "cummax",
    "cummin",
    "diag",
    "factorial",
    "fix",
    "flip",
    "fliplr",
    "flipud",
    "floor",
    "full",
    "hankel",
    "imag",
    "intersect",
    "ipermute",
    "max",
    "maxk",
    "min",
    "mink",
    "mode",
    "nonzeros",
    "perms",
    "permute",
    "real",
    "repelem",
    "repmat",
    "reshape",
    "rot90",
    "round",
    "setdiff",
    "setxor",
    "sign",
    "sort",
    "sortrows",
    "squeeze",
    "toeplitz",
    "tril",
    "triu",
    "union",
    "unique",
];

/// Built-ins whose every output has the class of the input.
const MOVING_ALL: &[&str] = &["meshgrid", "ndgrid", "bounds"];

/// Arithmetic that keeps the class and saturates; 64-bit input is checked by [`safe_in_f64`].
const ARITHMETIC: &[&str] = &[
    "cumprod", "cumsum", "diff", "dot", "gcd", "idivide", "kron", "lcm", "median",
];

/// Functions MATLAB defines for `single` and `double` only.
const FLOAT_ONLY: &[&str] = &[
    "acos", "acosd", "acosh", "acot", "acotd", "acoth", "acsc", "acscd", "acsch", "airy", "asec",
    "asecd", "asech", "asin", "asind", "asinh", "atan", "atan2", "atan2d", "atand", "atanh",
    "besseli", "besselj", "besselk", "bessely", "chol", "cond", "cos", "cosd", "cosh", "cospi",
    "cot", "cotd", "coth", "csc", "cscd", "csch", "det", "eig", "erf", "erfc", "erfcinv", "erfcx",
    "erfinv", "exp", "expint", "expm", "expm1", "gamma", "gammaln", "hypot", "inv", "lgamma",
    "log", "log10", "log1p", "log2", "logm", "lu", "norm", "null", "orth", "pinv", "psi", "qr",
    "rcond", "realsqrt", "sec", "secd", "sech", "sin", "sind", "sinh", "sinpi", "sqrt", "sqrtm",
    "std", "svd", "tan", "tand", "tanh", "var",
];

/// More functions that return `single` for `single` input; with [`FLOAT_ONLY`], [`MOVING`] and
/// [`ARITHMETIC`]. Any other function returns what it returns for `double`.
const SINGLE_TOO: &[&str] = &[
    "angle",
    "cbrt",
    "compan",
    "complex",
    "conv",
    "corr",
    "corrcoef",
    "cov",
    "cross",
    "cumtrapz",
    "deconv",
    "deg2rad",
    "detrend",
    "fft",
    "fft2",
    "fftshift",
    "filter",
    "geomean",
    "gradient",
    "ifft",
    "ifft2",
    "ifftshift",
    "interp1",
    "interp2",
    "iqr",
    "kurtosis",
    "linsolve",
    "linspace",
    "logspace",
    "mad",
    "mean",
    "nthroot",
    "poly",
    "polyder",
    "polyfit",
    "polyint",
    "polyval",
    "pow2",
    "prod",
    "rad2deg",
    "range",
    "rescale",
    "rms",
    "roots",
    "sinc",
    "skewness",
    "sum",
    "trace",
    "trapz",
    "unwrap",
    "vander",
    "xcorr",
    "zscore",
];

/// Bit operations.
const BITS: &[&str] = &["bitand", "bitor", "bitshift", "bitxor"];

fn word(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::Str(s)) => Some(s),
        _ => None,
    }
}

/// Runs a built-in on plain arguments.
fn run(interp: &mut Interp, name: &str, args: &[Value], nargout: usize) -> Result<Vec<Value>> {
    match crate::builtins::call(interp, name, args, nargout)? {
        Some(out) => Ok(out),
        None => err("Abaco:undefined", format!("`{name}` is not defined")),
    }
}

/// Puts a computed result into `class`.
fn settle(class: NumClass, v: &Value) -> Result<Value> {
    if is_wide(class) && crate::nd::as_nd(v)?.d.iter().any(|x| x.abs() >= EXACT) {
        return inexact(class);
    }
    cast(class, v)
}

/// `true` when `name` cannot lose low bits computing with these 64-bit integers in `f64`: a
/// bound on every partial result stays under 2^53.
fn safe_in_f64(name: &str, args: &[Value]) -> Result<bool> {
    let (mut total, mut largest) = (0.0f64, 0.0f64);
    for v in args.iter().filter(|v| v.is_numeric_like()) {
        for x in &crate::nd::as_nd(v)?.d {
            total += x.abs();
            largest = largest.max(x.abs());
        }
    }
    let bound = match name {
        "cumsum" | "diff" | "sum" => total,
        "dot" => total * largest,
        "median" => 2.0 * largest,
        _ => largest,
    };
    Ok(bound < EXACT)
}

/// The class named by the last argument of a creator (`'int8'`, or `'like', x`), with the
/// arguments before it.
fn asked_class(args: &[Value]) -> Option<(NumClass, &[Value])> {
    if let [rest @ .., Value::Str(like), Value::Typed(t)] = args {
        if like.eq_ignore_ascii_case("like") {
            return Some((t.class, rest));
        }
    }
    if let [rest @ .., Value::Str(name)] = args {
        return NumClass::from_name(name).map(|c| (c, rest));
    }
    None
}

/// Handles the calls that make or take integers and `single`; `None` leaves the call to the
/// rest of the library.
pub fn call(interp: &mut Interp, name: &str, args: &[Value], nargout: usize) -> Res {
    match name {
        "zeros" | "ones" | "eye" | "rand" | "randn" | "randi" | "nan" | "NaN" | "inf" | "Inf" => {
            if let Some((class, rest)) = asked_class(args) {
                let out = run(interp, name, rest, 1)?;
                return match out.first() {
                    Some(v) => some(cast(class, v)?),
                    None => Ok(None),
                };
            }
        }
        "eps" | "realmax" | "realmin" | "flintmax" => {
            if let Some(v) = single_constant(name, args)? {
                return some(v);
            }
        }
        "colon" if (2..=3).contains(&args.len()) && common(args).is_some() => {
            let (step, last) = match args {
                [_, s, b] => (Some(s), b),
                [_, b] => (None, b),
                _ => return Ok(None),
            };
            return some(range(&args[0], step, last)?);
        }
        _ => {}
    }
    let Some(class) = common(args) else {
        // `bitshift(6, 5, 'uint8')`: doubles treated as integers of a class
        if let (true, [a, b, Value::Str(s)]) = (BITS.contains(&name), args) {
            return match NumClass::from_name(s).filter(|&c| is_int(c)) {
                Some(c) => {
                    if crate::nd::as_nd(a)?.d.iter().any(|&x| fit(c, x) != x) {
                        return err(
                            "Abaco:value",
                            format!("`{name}` needs whole numbers in the range of {s}"),
                        );
                    }
                    let out = bits(name, &[cast(c, a)?, b.clone()], c)?;
                    some(plain(&out))
                }
                None => err(
                    "Abaco:type",
                    format!("`{name}`: `{s}` is not an integer class"),
                ),
            };
        }
        return Ok(None);
    };
    // what is not built in is a file of the person's or a library function
    if BITS.contains(&name) && is_int(class) {
        return some(bits(name, args, class)?);
    }
    if AS_IS.contains(&name) || crate::builtins::lookup(name).is_none() {
        return Ok(None);
    }
    let bare: Vec<Value> = args.iter().map(plain).collect();
    let int = is_int(class);
    match name {
        "mod" | "rem" => {
            let class = operand_class(BinOp::Add, arg(args, 0, name)?, arg(args, 1, name)?)?;
            if is_wide(class) {
                return some(wide_remainder(class, name == "mod", &bare[0], &bare[1])?);
            }
            let out = run(interp, name, &bare, 1)?;
            return some(cast(class, &out.first().cloned().unwrap_or_default())?);
        }
        "idivide" if is_wide(class) => return some(wide_idivide(class, args)?),
        "idivide" if !int => {
            return err("Abaco:type", "`idivide` needs an integer class argument");
        }
        "sum" | "prod" if int => {
            // `double` unless the call asks for the class of the input
            let native = word(args.last()) == Some("native");
            let kept: Vec<Value> = bare
                .into_iter()
                .filter(|v| !matches!(word(Some(v)), Some("native" | "default" | "double")))
                .collect();
            let out = run(interp, name, &kept, nargout)?;
            return match out.first() {
                Some(_) if native && is_wide(class) && !safe_in_f64(name, args)? => inexact(class),
                Some(v) if native => some(settle(class, v)?),
                _ => Ok(Some(out)),
            };
        }
        _ => {}
    }
    if int && FLOAT_ONLY.contains(&name) {
        return err(
            "Abaco:type",
            format!(
                "`{name}` is not defined for {}: convert with double() or single()",
                class.name()
            ),
        );
    }
    if is_wide(class) && ARITHMETIC.contains(&name) && !safe_in_f64(name, &bare)? {
        return inexact(class);
    }
    let mut out = run(interp, name, &bare, nargout)?;
    let count = out.len();
    let kept = if MOVING.contains(&name) || ARITHMETIC.contains(&name) {
        1
    } else if MOVING_ALL.contains(&name)
        || (!int && (FLOAT_ONLY.contains(&name) || SINGLE_TOO.contains(&name)))
    {
        count
    } else {
        0
    };
    for v in out.iter_mut().take(kept) {
        if !matches!(v, Value::Num(_) | Value::Nd(_) | Value::Cplx(_)) {
            continue;
        }
        *v = if ARITHMETIC.contains(&name) {
            settle(class, v)?
        } else {
            cast(class, v)?
        };
    }
    Ok(Some(out))
}

/// Functions of the library that see typed values: the operators written as functions and the
/// checks of a value's class.
const LIBRARY_AS_IS: &[&str] = &[
    "and",
    "bsxfun",
    "compose",
    "eq",
    "ge",
    "gt",
    "le",
    "lt",
    "mat2cell",
    "mldivide",
    "mpower",
    "mrdivide",
    "ne",
    "not",
    "or",
    "orderfields",
    "pagetranspose",
    "reallog",
    "realpow",
    "uminus",
    "uplus",
    "validateattributes",
];

/// Functions of the library that return elements of their first argument.
const LIBRARY_MOVING: &[&str] = &[
    "fillmissing",
    "maxk",
    "mink",
    "nanmax",
    "nanmedian",
    "nanmin",
    "rmmissing",
    "rmoutliers",
    "standardizeMissing",
    "topkrows",
    "uniquetol",
];

/// Functions of the library that return `single` for `single` input.
const LIBRARY_SINGLE: &[&str] = &[
    "cart2pol",
    "cart2sph",
    "del2",
    "geomean",
    "harmmean",
    "legendre",
    "lscov",
    "lsqminnorm",
    "moment",
    "nanmean",
    "nanstd",
    "nansum",
    "nanvar",
    "normalize",
    "pagemtimes",
    "pol2cart",
    "polyarea",
    "rref",
    "sph2cart",
    "trimmean",
    "vecnorm",
    "xcov",
];

/// The arguments of a library function, which computes in `double`, and the class to give its
/// outputs: `(class, how many outputs)`.
pub fn library_call(name: &str, args: &mut [Value]) -> Option<(NumClass, usize)> {
    let class = common(args)?;
    if LIBRARY_AS_IS.contains(&name) || name.starts_with("mustBe") {
        return None;
    }
    for v in args.iter_mut() {
        *v = plain(v);
    }
    if LIBRARY_MOVING.contains(&name) {
        Some((class, 1))
    } else if class == NumClass::Single && LIBRARY_SINGLE.contains(&name) {
        Some((class, usize::MAX))
    } else {
        None
    }
}

/// Gives the first `count` numeric outputs the class.
pub fn retype(outs: &mut [Value], class: NumClass, count: usize) -> Result<()> {
    for v in outs.iter_mut().take(count) {
        if matches!(v, Value::Num(_) | Value::Nd(_) | Value::Cplx(_)) {
            *v = cast(class, v)?;
        }
    }
    Ok(())
}

fn f_cast(interp: &mut Interp, args: &[Value], _: usize) -> Result<Vec<Value>> {
    Ok(cast_call(interp, args)?.unwrap_or_default())
}

fn f_typecast(_: &mut Interp, args: &[Value], _: usize) -> Result<Vec<Value>> {
    Ok(vec![typecast(args)?])
}

fn f_intmax(_: &mut Interp, args: &[Value], _: usize) -> Result<Vec<Value>> {
    Ok(vec![int_limit("intmax", args)?])
}

fn f_intmin(_: &mut Interp, args: &[Value], _: usize) -> Result<Vec<Value>> {
    Ok(vec![int_limit("intmin", args)?])
}

/// `swapbytes(x)`: each element with its bytes in the opposite order.
fn f_swapbytes(_: &mut Interp, args: &[Value], _: usize) -> Result<Vec<Value>> {
    let v = arg(args, 0, "swapbytes")?;
    let class = class_of(v).unwrap_or(NumClass::Double);
    if !v.is_numeric_like() || matches!(plain(v), Value::Cplx(_)) {
        return err(
            "Abaco:type",
            format!("`swapbytes` needs real numbers, got {}", v.describe()),
        );
    }
    let mut a = crate::nd::as_nd(v)?;
    for x in &mut a.d {
        let mut bytes = Vec::with_capacity(8);
        to_bytes(class, *x, &mut bytes);
        bytes.reverse();
        *x = from_bytes(class, &bytes)?;
    }
    Ok(vec![wrap(class, crate::nd::make(a.dims, a.d, false)?)])
}

pub(crate) const BUILTINS: &[(&str, crate::builtins::Bf)] = &[
    ("cast", f_cast),
    ("intmax", f_intmax),
    ("intmin", f_intmin),
    ("swapbytes", f_swapbytes),
    ("typecast", f_typecast),
];

fn arg<'a>(args: &'a [Value], i: usize, name: &str) -> Result<&'a Value> {
    match args.get(i) {
        Some(v) => Ok(v),
        None => err(
            "Abaco:arity",
            format!("`{name}` is missing argument {}", i + 1),
        ),
    }
}

fn cast_call(interp: &mut Interp, args: &[Value]) -> Res {
    let v = arg(args, 0, "cast")?;
    if let [_, Value::Str(like), p] = args {
        if like.eq_ignore_ascii_case("like") {
            return match class_of(p) {
                Some(c) => some(cast(c, v)?),
                None => run(interp, p.class(), &[plain(v)], 1).map(Some),
            };
        }
    }
    let Some(target) = word(args.get(1)) else {
        return err(
            "Abaco:type",
            "`cast` needs a class name as its second argument",
        );
    };
    match NumClass::from_name(target) {
        Some(c) => some(cast(c, v)?),
        None if matches!(target, "logical" | "char") => {
            run(interp, target, &[plain(v)], 1).map(Some)
        }
        None => err(
            "Abaco:type",
            format!("`cast`: `{target}` is not a numeric class"),
        ),
    }
}

/// `intmax`, `intmin`: the ends of a class given by name or by a value of it.
fn int_limit(name: &str, args: &[Value]) -> Result<Value> {
    let class = match args {
        [] => Some(NumClass::Int32),
        [Value::Str(s)] => NumClass::from_name(s),
        [v] => class_of(v),
        _ => None,
    };
    let Some((class, (lo, hi))) = class.and_then(|c| limits(c).map(|l| (c, l))) else {
        return err(
            "Abaco:type",
            format!("`{name}` needs an integer class: int8 … int64 or uint8 … uint64"),
        );
    };
    let v = if name == "intmax" { hi } else { lo };
    Ok(wrap(class, Value::num(v as f64)))
}

/// `eps`, `realmax`, `realmin` and `flintmax` for `single`.
fn single_constant(name: &str, args: &[Value]) -> Result<Option<Value>> {
    let single = NumClass::Single;
    let named = match args {
        [Value::Str(s)] => match NumClass::from_name(s) {
            Some(NumClass::Single) => true,
            Some(NumClass::Double) => return Ok(Some(constant(name, false))),
            _ => {
                return err(
                    "Abaco:type",
                    format!("`{name}` knows 'single' and 'double'"),
                )
            }
        },
        [Value::Typed(t)] if t.class == single => {
            if name == "eps" {
                let spacing = |x: f64| {
                    let x = (x as f32).abs();
                    if x.is_finite() {
                        // the step up, except at the largest value, where there is none
                        let step = x.next_up() - x;
                        f64::from(if step.is_finite() {
                            step
                        } else {
                            x - x.next_down()
                        })
                    } else {
                        f64::NAN
                    }
                };
                return Ok(Some(wrap(single, map(&t.v, spacing)?)));
            }
            true
        }
        [Value::Typed(t)] => {
            return err(
                "Abaco:type",
                format!("`{name}` is not defined for {}", t.class.name()),
            )
        }
        _ => return Ok(None),
    };
    Ok(named.then(|| wrap(single, constant(name, true))))
}

fn constant(name: &str, single: bool) -> Value {
    Value::num(match (name, single) {
        ("eps", true) => f64::from(f32::EPSILON),
        ("eps", false) => f64::EPSILON,
        ("realmax", true) => f64::from(f32::MAX),
        ("realmax", false) => f64::MAX,
        ("realmin", true) => f64::from(f32::MIN_POSITIVE),
        ("realmin", false) => f64::MIN_POSITIVE,
        (_, true) => 16_777_216.0,
        (_, false) => EXACT,
    })
}

/// `idivide` of 64-bit integers, exact.
fn wide_idivide(class: NumClass, args: &[Value]) -> Result<Value> {
    let (a, b) = (arg(args, 0, "idivide")?, arg(args, 1, "idivide")?);
    operand_class(BinOp::Div, a, b)?;
    let how = word(args.get(2)).unwrap_or("fix");
    if !matches!(how, "fix" | "floor" | "ceil" | "round") {
        return err(
            "Abaco:value",
            "`idivide` rounds with 'fix', 'floor', 'ceil' or 'round'",
        );
    }
    let (a, b) = (crate::nd::as_nd(a)?, crate::nd::as_nd(b)?);
    if a.d.iter().chain(&b.d).any(|&x| fit(class, x) != x) {
        return err(
            "Abaco:value",
            format!(
                "`idivide` needs whole numbers in the range of {}",
                class.name()
            ),
        );
    }
    let (dims, d) = crate::nd::zip(&a, &b, |x, y| {
        let (p, q) = (decode(class, x), decode(class, y));
        let r = match (p.checked_div(q), p.checked_rem(q)) {
            (Some(quotient), Some(rest)) => {
                let negative = (p < 0) != (q < 0);
                match how {
                    "floor" if rest != 0 && negative => quotient - 1,
                    "ceil" if rest != 0 && !negative => quotient + 1,
                    "round" => divide(p, q).unwrap_or(quotient),
                    _ => quotient,
                }
            }
            // division by zero saturates, and 0/0 is 0
            _ => p.signum() * i128::from(u64::MAX),
        };
        encode(class, r).unwrap_or(f64::NAN)
    })?;
    if d.iter().any(|x| x.is_nan()) {
        return inexact(class);
    }
    Ok(wrap(class, crate::nd::make(dims, d, false)?))
}

fn wide_remainder(class: NumClass, floored: bool, a: &Value, b: &Value) -> Result<Value> {
    let (a, b) = (crate::nd::as_nd(a)?, crate::nd::as_nd(b)?);
    let (dims, d) = crate::nd::zip(&a, &b, |x, y| {
        let (p, q) = (decode(class, x), decode(class, y));
        let r = if q == 0 {
            p
        } else if floored {
            let r = p % q;
            if r != 0 && (r < 0) != (q < 0) {
                r + q
            } else {
                r
            }
        } else {
            p % q
        };
        encode(class, r).unwrap_or(f64::NAN)
    })?;
    if d.iter().any(|x| x.is_nan()) {
        return inexact(class);
    }
    Ok(wrap(class, crate::nd::make(dims, d, false)?))
}

/// Bit operations on the two's complement pattern of the class.
fn bits(name: &str, args: &[Value], class: NumClass) -> Result<Value> {
    let same = |v: Option<&Value>| word(v).is_none_or(|s| s == class.name());
    if !(2..=3).contains(&args.len()) || !same(args.get(2)) {
        return err(
            "Abaco:arity",
            format!(
                "`{name}` needs two arguments, and a class name only if it is {}",
                class.name()
            ),
        );
    }
    let shift = name == "bitshift";
    if !shift {
        operand_class(BinOp::Add, &args[0], &args[1])?;
    } else if class_of(&args[0]) != Some(class) {
        return err("Abaco:type", "`bitshift`: the shift must be a double");
    }
    let width = class.size() as u32 * 8;
    let mask = (1i128 << width) - 1;
    let signed = limits(class).is_some_and(|(lo, _)| lo < 0);
    let back = |r: i128| {
        let r = r & mask;
        if signed && r >> (width - 1) != 0 {
            r - (1i128 << width)
        } else {
            r
        }
    };
    let (a, b) = (
        crate::nd::as_nd(&plain(&args[0]))?,
        crate::nd::as_nd(&plain(&args[1]))?,
    );
    if b.d.iter().any(|x| x.fract() != 0.0 || !x.is_finite()) {
        return err("Abaco:value", format!("`{name}` needs whole numbers"));
    }
    if !shift && a.d.iter().chain(&b.d).any(|&x| fit(class, x) != x) {
        return err(
            "Abaco:value",
            format!(
                "`{name}`: a number is outside the range of {}",
                class.name()
            ),
        );
    }
    let (dims, d) = crate::nd::zip(&a, &b, |x, y| {
        let p = decode(class, x);
        let r = if shift {
            let k = y.abs().min(127.0) as u32;
            if y >= 0.0 {
                if k >= width {
                    0
                } else {
                    p << k
                }
            } else {
                p >> k
            }
        } else {
            let q = decode(class, y);
            match name {
                "bitand" => p & q,
                "bitor" => p | q,
                _ => p ^ q,
            }
        };
        encode(class, back(r)).unwrap_or(f64::NAN)
    })?;
    if d.iter().any(|x| x.is_nan()) {
        return inexact(class);
    }
    Ok(wrap(class, crate::nd::make(dims, d, false)?))
}

/// The bytes of one number, least significant first.
fn to_bytes(class: NumClass, x: f64, out: &mut Vec<u8>) {
    match class {
        NumClass::Double => out.extend(x.to_le_bytes()),
        NumClass::Single => out.extend((x as f32).to_le_bytes()),
        _ => out.extend(decode(class, x).to_le_bytes().iter().take(class.size())),
    }
}

fn from_bytes(class: NumClass, b: &[u8]) -> Result<f64> {
    let raw = b
        .iter()
        .rev()
        .fold(0u64, |acc, &x| (acc << 8) | u64::from(x));
    Ok(match class {
        NumClass::Double => f64::from_bits(raw),
        NumClass::Single => f64::from(f32::from_bits(raw as u32)),
        NumClass::Int8 => f64::from(raw as u8 as i8),
        NumClass::Int16 => f64::from(raw as u16 as i16),
        NumClass::Int32 => f64::from(raw as u32 as i32),
        NumClass::Int64 => return encode(class, i128::from(raw as i64)),
        _ => return encode(class, i128::from(raw)),
    })
}

/// `typecast(x, class)`: the same bytes read as another class.
fn typecast(args: &[Value]) -> Result<Value> {
    let v = arg(args, 0, "typecast")?;
    let to = match args.get(1..) {
        Some([Value::Str(s)]) => NumClass::from_name(s),
        Some([Value::Str(like), p]) if like.eq_ignore_ascii_case("like") => {
            Some(class_of(p).unwrap_or(NumClass::Double))
        }
        _ => None,
    };
    let Some(to) = to else {
        return err(
            "Abaco:type",
            "`typecast` needs a class name: single, double, int8 … int64 or uint8 … uint64",
        );
    };
    let from = match v {
        Value::Typed(t) => t.class,
        Value::Num(_) => NumClass::Double,
        other => {
            return err(
                "Abaco:type",
                format!("`typecast` needs real numbers, got {}", other.describe()),
            )
        }
    };
    let a = v.to_real()?;
    if a.r != 1 && a.c != 1 {
        return err("Abaco:size", "`typecast` needs a scalar or a vector");
    }
    let mut bytes = Vec::with_capacity(a.d.len() * from.size());
    for &x in &a.d {
        to_bytes(from, x, &mut bytes);
    }
    if bytes.len() % to.size() != 0 {
        return err(
            "Abaco:size",
            format!(
                "`typecast`: {} bytes do not fill whole {} values of {} bytes",
                bytes.len(),
                to.name(),
                to.size()
            ),
        );
    }
    let d: Vec<f64> = bytes
        .chunks(to.size())
        .map(|b| from_bytes(to, b))
        .collect::<Result<_>>()?;
    let out = if a.r == 1 {
        Value::row(d)
    } else {
        Value::col(d)
    };
    Ok(wrap(to, out))
}
