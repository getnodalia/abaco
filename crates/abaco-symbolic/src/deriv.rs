// SPDX-License-Identifier: MIT OR Apache-2.0
//! Symbolic differentiation.

use crate::algebra::contains_expr;
use crate::arith::{add, mul, pow};
use crate::error::{Error, Res};
use crate::expr::Expr;

fn app(name: &str, args: Vec<Expr>) -> Expr {
    Expr::app(name, args)
}

fn m1() -> Expr {
    Expr::int(-1)
}

fn half() -> Expr {
    use crate::bigint::BigInt;
    crate::rational::Q::new(BigInt::from_i64(1), BigInt::from_i64(2))
        .map_or_else(|| Expr::int(0), Expr::from_q)
}

/// The derivative of `e` with respect to `x` (the variable may be any expression).
pub fn deriv(e: &Expr, x: &Expr) -> Res<Expr> {
    deriv_depth(e, x, 0)
}

fn deriv_depth(e: &Expr, x: &Expr, depth: u32) -> Res<Expr> {
    if depth > 300 {
        return Err(Error::Recursion(300));
    }
    if e == x {
        return Ok(Expr::int(1));
    }
    if !contains_expr(e, x) {
        return Ok(Expr::int(0));
    }
    let Expr::App(h, a) = e else {
        return Ok(Expr::int(0));
    };
    let d = |t: &Expr| deriv_depth(t, x, depth + 1);
    let name = h.as_sym();
    if name == Some("List") {
        return Ok(Expr::list(a.iter().map(d).collect::<Res<Vec<_>>>()?));
    }
    match (name, a.as_slice()) {
        (Some("Plus"), _) => {
            let mut ts = Vec::with_capacity(a.len());
            for t in a {
                ts.push(d(t)?);
            }
            add(ts)
        }
        (Some("Times"), _) => {
            let mut ts = Vec::with_capacity(a.len());
            for i in 0..a.len() {
                let di = d(&a[i])?;
                if di.is_zero() {
                    continue;
                }
                let mut fs: Vec<Expr> = a
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, f)| f.clone())
                    .collect();
                fs.push(di);
                ts.push(mul(fs)?);
            }
            add(ts)
        }
        (Some("Power"), [b, p]) => {
            let (b_has, p_has) = (contains_expr(b, x), contains_expr(p, x));
            if !p_has {
                // p b^(p-1) b'
                let db = d(b)?;
                let pm1 = add(vec![p.clone(), m1()])?;
                return mul(vec![p.clone(), pow(b, &pm1)?, db]);
            }
            let dp = d(p)?;
            if !b_has {
                // b^p Log[b] p'
                return mul(vec![e.clone(), app("Log", vec![b.clone()]), dp]);
            }
            let db = d(b)?;
            // b^p (p' Log[b] + p b'/b)
            let t1 = mul(vec![dp, app("Log", vec![b.clone()])])?;
            let t2 = mul(vec![p.clone(), db, pow(b, &m1())?])?;
            mul(vec![e.clone(), add(vec![t1, t2])?])
        }
        (Some(f), [u]) => {
            let du = d(u)?;
            if du.is_zero() {
                return Ok(Expr::int(0));
            }
            let outer: Expr = match f {
                "Exp" => e.clone(),
                "Sin" => app("Cos", vec![u.clone()]),
                "Cos" => mul(vec![m1(), app("Sin", vec![u.clone()])])?,
                "Tan" => pow(&app("Sec", vec![u.clone()]), &Expr::int(2))?,
                "Cot" => mul(vec![
                    m1(),
                    pow(&app("Csc", vec![u.clone()]), &Expr::int(2))?,
                ])?,
                "Sec" => mul(vec![e.clone(), app("Tan", vec![u.clone()])])?,
                "Csc" => mul(vec![m1(), e.clone(), app("Cot", vec![u.clone()])])?,
                "Sinh" => app("Cosh", vec![u.clone()]),
                "Cosh" => app("Sinh", vec![u.clone()]),
                "Tanh" => pow(&app("Sech", vec![u.clone()]), &Expr::int(2))?,
                "Coth" => mul(vec![
                    m1(),
                    pow(&app("Csch", vec![u.clone()]), &Expr::int(2))?,
                ])?,
                "Sech" => mul(vec![m1(), e.clone(), app("Tanh", vec![u.clone()])])?,
                "Csch" => mul(vec![m1(), e.clone(), app("Coth", vec![u.clone()])])?,
                "Log" => pow(u, &m1())?,
                "ArcSin" => pow(
                    &add(vec![Expr::int(1), mul(vec![m1(), pow(u, &Expr::int(2))?])?])?,
                    &mul(vec![m1(), half()])?,
                )?,
                "ArcCos" => mul(vec![
                    m1(),
                    pow(
                        &add(vec![Expr::int(1), mul(vec![m1(), pow(u, &Expr::int(2))?])?])?,
                        &mul(vec![m1(), half()])?,
                    )?,
                ])?,
                "ArcTan" => pow(&add(vec![Expr::int(1), pow(u, &Expr::int(2))?])?, &m1())?,
                "ArcCot" => mul(vec![
                    m1(),
                    pow(&add(vec![Expr::int(1), pow(u, &Expr::int(2))?])?, &m1())?,
                ])?,
                "ArcSinh" => pow(
                    &add(vec![Expr::int(1), pow(u, &Expr::int(2))?])?,
                    &mul(vec![m1(), half()])?,
                )?,
                "ArcCosh" => pow(
                    &add(vec![mul(vec![m1(), Expr::int(1)])?, pow(u, &Expr::int(2))?])?,
                    &mul(vec![m1(), half()])?,
                )?,
                "ArcTanh" => pow(
                    &add(vec![Expr::int(1), mul(vec![m1(), pow(u, &Expr::int(2))?])?])?,
                    &m1(),
                )?,
                "Abs" => app("Sign", vec![u.clone()]),
                "Sign" => Expr::int(0),
                "Floor" | "Ceiling" | "Round" => Expr::int(0),
                "Erf" => mul(vec![
                    Expr::int(2),
                    pow(&Expr::sym("Pi"), &mul(vec![m1(), half()])?)?,
                    pow(&Expr::sym("E"), &mul(vec![m1(), pow(u, &Expr::int(2))?])?)?,
                ])?,
                "Erfc" => mul(vec![
                    Expr::int(-2),
                    pow(&Expr::sym("Pi"), &mul(vec![m1(), half()])?)?,
                    pow(&Expr::sym("E"), &mul(vec![m1(), pow(u, &Expr::int(2))?])?)?,
                ])?,
                "Gamma" => mul(vec![
                    e.clone(),
                    app("PolyGamma", vec![Expr::int(0), u.clone()]),
                ])?,
                "Factorial" => mul(vec![
                    e.clone(),
                    app(
                        "PolyGamma",
                        vec![Expr::int(0), add(vec![u.clone(), Expr::int(1)])?],
                    ),
                ])?,
                _ => {
                    // Unknown function of one argument: Derivative[1][f][u].
                    let head = derivative_head(h, vec![Expr::int(1)]);
                    Expr::App(Box::new(head), vec![u.clone()])
                }
            };
            mul(vec![outer, du])
        }
        (Some("Log"), [b, u]) => {
            // Log[b, u] = Log[u] / Log[b]
            let q = mul(vec![
                app("Log", vec![u.clone()]),
                pow(&app("Log", vec![b.clone()]), &m1())?,
            ])?;
            deriv_depth(&q, x, depth + 1)
        }
        (Some("ArcTan"), [p, q]) => {
            // ArcTan[x, y]: derivative of the angle of the point (x, y).
            let (dp, dq) = (d(p)?, d(q)?);
            let den = add(vec![pow(p, &Expr::int(2))?, pow(q, &Expr::int(2))?])?;
            mul(vec![
                add(vec![
                    mul(vec![p.clone(), dq])?,
                    mul(vec![m1(), q.clone(), dp])?,
                ])?,
                pow(&den, &m1())?,
            ])
        }
        // Leibniz's rule for an integral with limits that depend on the variable.
        (Some("Integrate"), [f, spec])
            if spec.is_list()
                && spec.args().len() == 3
                && spec.args()[0].as_sym().is_some()
                && spec.args()[0] != *x =>
        {
            let var = spec.args()[0].as_sym().unwrap_or_default();
            let (lo, hi) = (&spec.args()[1], &spec.args()[2]);
            let mut terms = vec![
                mul(vec![f.subst(var, hi), d(hi)?])?,
                mul(vec![m1(), f.subst(var, lo), d(lo)?])?,
            ];
            let inner = d(f)?;
            if !inner.is_zero() {
                terms.push(Expr::app("Integrate", vec![inner, spec.clone()]));
            }
            add(terms)
        }
        (Some("Sum" | "Product" | "Integrate"), _) => {
            Err(Error::msg("cannot differentiate this form"))
        }
        _ => {
            // Several arguments or an unknown head: partial derivatives of an unknown function.
            let mut ts = Vec::new();
            for (i, arg) in a.iter().enumerate() {
                let da = d(arg)?;
                if da.is_zero() {
                    continue;
                }
                let mut orders = vec![Expr::int(0); a.len()];
                orders[i] = Expr::int(1);
                let head = derivative_head(h, orders);
                ts.push(mul(vec![Expr::App(Box::new(head), a.clone()), da])?);
            }
            add(ts)
        }
    }
}

/// The head `Derivative[orders][f]` for the derivative of `h[...]` with respect to the
/// arguments counted in `orders`; when `h` is already `Derivative[old][f]` the orders add up.
fn derivative_head(h: &Expr, orders: Vec<Expr>) -> Expr {
    if let Expr::App(d, fs) = h {
        if d.is_head("Derivative") && fs.len() == 1 && d.args().len() == orders.len() {
            let sums: Option<Vec<Expr>> = d
                .args()
                .iter()
                .zip(&orders)
                .map(|(a, b)| {
                    let (a, b) = (a.as_i64()?, b.as_i64()?);
                    let k = a.checked_add(b).filter(|k| (0..1000).contains(k))?;
                    Some(Expr::int(k))
                })
                .collect();
            if let Some(sums) = sums {
                return Expr::App(Box::new(app("Derivative", sums)), fs.clone());
            }
        }
    }
    Expr::App(Box::new(app("Derivative", orders)), vec![h.clone()])
}
