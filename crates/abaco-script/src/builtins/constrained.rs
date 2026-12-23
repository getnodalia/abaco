// SPDX-License-Identifier: MIT OR Apache-2.0
//! Optimisation under constraints: `quadprog`, `lsqlin`, `fmincon` and `intlinprog`.

use super::optimize::{matrix_rows, output_struct, read_options, shaped, start_point, OptionSet};
use super::{arg, arity, vec_arg, Bf, Out};
use crate::error::{err, Error, Result};
use crate::interp::Interp;
use crate::linalg::num_err;
use crate::value::{Arr, StructV, Value};
use nodalia_numerics::constrained::{
    self as con, Linear, MilpStatus, Multipliers, NlpStatus, QpStatus, Values,
};
use nodalia_numerics::Matrix;

/// `A, b, Aeq, beq, lb, ub` from position `from`, any of them missing or `[]`.
fn linear(a: &[Value], from: usize, n: usize, name: &str) -> Result<Linear> {
    let get = |k: usize| a.get(from + k).cloned().unwrap_or_else(Value::empty);
    let bound = |k: usize, fill: f64| -> Result<Vec<f64>> {
        let mut v = get(k).to_real()?.d;
        if v.len() > n {
            return err(
                "Abaco:size",
                format!("`{name}`: {} bounds for {n} variables", v.len()),
            );
        }
        // bounds given for the first variables only
        v.resize(n, fill);
        Ok(v.into_vec())
    };
    let l = Linear {
        a: matrix_rows(&get(0), n, name, "A")?,
        b: get(1).to_real()?.d.into_vec(),
        a_eq: matrix_rows(&get(2), n, name, "Aeq")?,
        b_eq: get(3).to_real()?.d.into_vec(),
        lb: bound(4, f64::NEG_INFINITY)?,
        ub: bound(5, f64::INFINITY)?,
    };
    for (rows, rhs, what) in [
        (l.a.len(), l.b.len(), "A and b"),
        (l.a_eq.len(), l.b_eq.len(), "Aeq and beq"),
    ] {
        if rows != rhs {
            return err(
                "Abaco:size",
                format!(
                    "`{name}`: {what} need the same number of rows, they have {rows} and {rhs}"
                ),
            );
        }
    }
    Ok(l)
}

fn lambda(m: Multipliers) -> StructV {
    let mut s = StructV::default();
    s.set("ineqlin", Value::col(m.ineq));
    s.set("eqlin", Value::col(m.eq));
    s.set("lower", Value::col(m.lower));
    s.set("upper", Value::col(m.upper));
    s
}

fn dense(m: &Arr<f64>) -> Result<Matrix> {
    let rows: Vec<Vec<f64>> = (0..m.r).map(|r| m.row_vec(r)).collect();
    Matrix::from_rows(&rows).map_err(num_err)
}

fn from_matrix(m: &Matrix) -> Value {
    let mut d = Vec::with_capacity(m.rows() * m.cols());
    for c in 0..m.cols() {
        d.extend(m.column(c).unwrap_or_default());
    }
    Value::mat(m.rows(), m.cols(), d)
}

const QP_METHOD: &str = "primal-dual interior point";

fn qp_flag(s: QpStatus) -> f64 {
    match s {
        QpStatus::Optimal => 1.0,
        QpStatus::Infeasible => -2.0,
        QpStatus::Unbounded => -3.0,
        QpStatus::NonConvex => -6.0,
    }
}

fn f_quadprog(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 10, "quadprog")?;
    let h = super::real_arg(a, 0, "quadprog")?;
    let n = h.c;
    let mut f = match a.get(1) {
        Some(v) => v.to_real()?.d,
        None => vec![].into(),
    };
    if f.is_empty() {
        f = vec![0.0; n].into();
    }
    let l = linear(a, 2, n, "quadprog")?;
    let s = con::quadprog(&dense(&h)?, &f, &l, Some(&i.cancel)).map_err(num_err)?;
    let found = s.status == QpStatus::Optimal;
    Ok(vec![
        if found {
            Value::col(s.x)
        } else {
            Value::empty()
        },
        if found {
            Value::num(s.fval)
        } else {
            Value::empty()
        },
        Value::num(qp_flag(s.status)),
        output_struct(s.iterations, 0, QP_METHOD),
        Value::Struct(Box::new(lambda(s.multipliers))),
    ])
}

/// `min ½‖Cx − d‖²` through its normal equations, so with the square of the conditioning of `C`.
fn f_lsqlin(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 10, "lsqlin")?;
    let c = super::real_arg(a, 0, "lsqlin")?;
    let d = vec_arg(a, 1, "lsqlin")?;
    let (m, n) = (c.r, c.c);
    if d.len() != m {
        return err(
            "Abaco:size",
            format!("`lsqlin`: C has {m} rows and d {} values", d.len()),
        );
    }
    let l = linear(a, 2, n, "lsqlin")?;
    let cm = dense(&c)?;
    let ct = cm.transpose();
    let h = ct.matmul(&cm).map_err(num_err)?;
    let g: Vec<f64> = ct
        .mul_vec(&d)
        .map_err(num_err)?
        .iter()
        .map(|v| -v)
        .collect();
    let s = con::quadprog(&h, &g, &l, Some(&i.cancel)).map_err(num_err)?;
    let flag = Value::num(qp_flag(s.status));
    let out = output_struct(s.iterations, 0, QP_METHOD);
    let lam = Value::Struct(Box::new(lambda(s.multipliers)));
    if s.status != QpStatus::Optimal {
        return Ok(vec![
            Value::empty(),
            Value::empty(),
            Value::empty(),
            flag,
            out,
            lam,
        ]);
    }
    let r: Vec<f64> = cm
        .mul_vec(&s.x)
        .map_err(num_err)?
        .iter()
        .zip(&d)
        .map(|(p, q)| p - q)
        .collect();
    Ok(vec![
        Value::col(s.x),
        Value::num(r.iter().map(|v| v * v).sum()),
        Value::col(r),
        flag,
        out,
        lam,
    ])
}

/// One positive number of an options struct, under any of its names.
fn option(a: &[Value], at: usize, names: &[&str], default: f64) -> Result<f64> {
    let Some(Value::Struct(s)) = a.get(at) else {
        return Ok(default);
    };
    for (k, v) in &s.fields {
        if names.iter().any(|n| k.eq_ignore_ascii_case(n)) {
            if let Value::Num(e) = v {
                if e.d.is_empty() {
                    continue;
                }
            }
            let x = v.scalar_f64(&format!("the option {k}"))?;
            if x.is_nan() || x <= 0.0 {
                return err("Abaco:domain", format!("the option {k} must be positive"));
            }
            return Ok(x);
        }
    }
    Ok(default)
}

fn f_fmincon(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 10, "fmincon")?;
    let x0 = start_point(a, 1, "fmincon")?;
    let n = x0.d.len();
    let l = linear(a, 2, n, "fmincon")?;
    let mut set = OptionSet {
        tol_x: 1e-10,
        tol_f: 1e-6,
        max_iter: 1000.0,
        max_evals: 1e6,
    };
    read_options(a, 9, &mut set)?;
    let tol_con = option(a, 9, &["TolCon", "ConstraintTolerance"], 1e-6)?;
    let f = arg(a, 0, "fmincon")?.clone();
    let nonlcon = a.get(8).cloned().filter(|v| match v {
        Value::Num(e) => !e.d.is_empty(),
        _ => true,
    });
    for (v, what) in [(Some(&f), "the objective"), (nonlcon.as_ref(), "nonlcon")] {
        if let Some(v) = v {
            if !matches!(v, Value::Fn(_) | Value::Str(_)) {
                return err(
                    "Abaco:type",
                    format!("`fmincon`: {what} must be a function, got {}", v.describe()),
                );
            }
        }
    }
    let cancel = i.cancel.clone();
    let mut failure: Option<Error> = None;
    let mut value = |x: &[f64]| -> Result<Values> {
        i.charge(1)?;
        i.check_cancel()?;
        let xv = shaped(x, &x0);
        let r = i.call1(&f, vec![xv.clone()])?.to_real()?;
        let [y] = r.d[..] else {
            return err(
                "Abaco:size",
                format!("the objective must return a scalar, got {}x{}", r.r, r.c),
            );
        };
        let mut out = Values {
            f: y,
            ..Values::default()
        };
        if let Some(g) = &nonlcon {
            let r = i.call_value(g, vec![xv], 2)?;
            let [c, ceq, ..] = &r[..] else {
                return err(
                    "Abaco:arity",
                    "`fmincon`: nonlcon must return [c, ceq]; use deal(c, []) in a handle",
                );
            };
            out.c = c.to_real()?.d.into_vec();
            out.ceq = ceq.to_real()?.d.into_vec();
        }
        Ok(out)
    };
    let r = con::fmincon(
        |x| {
            if failure.is_none() {
                match value(x) {
                    Ok(v) => return v,
                    Err(e) => failure = Some(e),
                }
            }
            Values {
                f: f64::NAN,
                ..Values::default()
            }
        },
        &x0.d,
        &l,
        tol_con,
        &set.build(&cancel),
    );
    if let Some(e) = failure {
        return Err(e);
    }
    let s = r.map_err(num_err)?;
    let flag = match s.status {
        NlpStatus::Optimal => 1.0,
        NlpStatus::Stalled => 2.0,
        NlpStatus::Budget => 0.0,
        NlpStatus::Infeasible => -2.0,
        NlpStatus::Unbounded => -3.0,
    };
    let Value::Struct(mut out) = output_struct(
        s.iterations,
        s.evaluations,
        "sequential quadratic programming",
    ) else {
        return err("Abaco:internal", "the output of `fmincon` is not a struct");
    };
    out.set("constrviolation", Value::num(s.violation.max(0.0)));
    out.set("firstorderopt", Value::num(s.optimality));
    let mut lam = lambda(s.multipliers);
    lam.set("ineqnonlin", Value::col(s.ineq_nonlinear));
    lam.set("eqnonlin", Value::col(s.eq_nonlinear));
    Ok(vec![
        shaped(&s.x, &x0),
        Value::num(s.values.f),
        Value::num(flag),
        Value::Struct(out),
        Value::Struct(Box::new(lam)),
        Value::col(s.gradient),
        from_matrix(&s.hessian),
    ])
}

fn f_intlinprog(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 10, "intlinprog")?;
    let c = vec_arg(a, 0, "intlinprog")?;
    let n = c.len();
    let mut whole = Vec::new();
    for v in a[1].to_real()?.d {
        if v.fract() != 0.0 || v < 1.0 || v > n as f64 {
            return err(
                "Abaco:index",
                format!("`intlinprog`: {v} is not one of the {n} variables"),
            );
        }
        whole.push(v as usize - 1);
    }
    // the options may take the place of the starting point, which is not needed
    let at = if matches!(a.get(8), Some(Value::Struct(_))) {
        8
    } else {
        9
    };
    let l = linear(a, 2, n, "intlinprog")?;
    let tol = option(a, at, &["IntegerTolerance", "TolInteger"], 1e-5)?.min(0.4);
    let nodes = option(a, at, &["MaxNodes"], 1e6)?;
    let s = con::intlinprog(
        &c,
        &whole,
        &l,
        tol,
        nodes.min(1e9) as usize,
        Some(&i.cancel),
    )
    .map_err(num_err)?;
    let flag = match s.status {
        MilpStatus::Optimal => 1.0,
        MilpStatus::Feasible => 2.0,
        MilpStatus::Exhausted => 0.0,
        MilpStatus::Infeasible => -2.0,
        MilpStatus::Unbounded => -3.0,
    };
    let mut out = StructV::default();
    out.set("numnodes", Value::num(s.nodes as f64));
    out.set("absolutegap", Value::num(s.fval - s.bound));
    out.set("algorithm", Value::text("branch and bound"));
    let found = !s.x.is_empty();
    Ok(vec![
        if found {
            Value::col(s.x)
        } else {
            Value::empty()
        },
        if found {
            Value::num(s.fval)
        } else {
            Value::empty()
        },
        Value::num(flag),
        Value::Struct(Box::new(out)),
    ])
}

pub const TABLE: &[(&str, Bf)] = &[
    ("fmincon", f_fmincon),
    ("intlinprog", f_intlinprog),
    ("lsqlin", f_lsqlin),
    ("quadprog", f_quadprog),
];
