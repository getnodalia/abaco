// SPDX-License-Identifier: MIT OR Apache-2.0
//! Vector calculus in orthogonal coordinates: `Grad`, `Div`, `Curl` and `Laplacian`.
//!
//! Each coordinate system is described by its scale factors `h_i` (the length of a step in the
//! `i`-th coordinate). With them the operators have one formula for every system, and the
//! components are the physical ones, as the Wolfram Language gives them:
//!
//! * `Grad f = (1/h_i) ∂_i f`
//! * `Div v = 1/H Σ ∂_i (H/h_i v_i)` with `H = Π h_i`
//! * `Laplacian f = 1/H Σ ∂_i (H/h_i² ∂_i f)`
//! * `Curl v` in three dimensions: `1/(h_j h_k) (∂_j (h_k v_k) − ∂_k (h_j v_j))`, cyclic.

use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

/// The coordinate variables and their scale factors; `None` for an unknown system or a count
/// that does not fit it.
fn system(vars: &[Expr], name: Option<&str>) -> Option<Vec<Expr>> {
    let one = Expr::int(1);
    let v = |i: usize| vars.get(i).cloned();
    let h = match name.unwrap_or("Cartesian") {
        "Cartesian" => vec![one; vars.len()],
        "Polar" if vars.len() == 2 => vec![one, v(0)?],
        "Cylindrical" if vars.len() == 3 => vec![one.clone(), v(0)?, one],
        "Spherical" if vars.len() == 3 => {
            let s = Expr::app("Sin", vec![v(1)?]);
            vec![one, v(0)?, Expr::app("Times", vec![v(0)?, s])]
        }
        _ => return None,
    };
    // A variable is a symbol or an application such as `x[t]`, which `D` treats as one.
    let variable = |x: &Expr| {
        x.as_sym().is_some()
            || (matches!(x, Expr::App(h, a) if (h.as_sym().is_some() || h.is_head("InterpolatingFunction")) && a.len() == 1)
                && !x.is_list())
    };
    if vars.is_empty() || vars.len() > 3 || !vars.iter().all(variable) {
        return None;
    }
    Some(h)
}

impl Kernel {
    fn d_of(&mut self, e: &Expr, x: &Expr) -> Res<Expr> {
        self.ev("D", vec![e.clone(), x.clone()])
    }

    fn times(&mut self, parts: Vec<Expr>) -> Res<Expr> {
        self.ev("Times", parts)
    }

    fn over(&mut self, a: Expr, b: &Expr) -> Res<Expr> {
        let inv = self.ev("Power", vec![b.clone(), Expr::int(-1)])?;
        self.times(vec![a, inv])
    }

    fn total(&mut self, parts: Vec<Expr>) -> Res<Expr> {
        let s = self.ev("Plus", parts)?;
        self.ev("Expand", vec![s])
    }

    pub(crate) fn vector_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        // The nabla written out: `Subscript[Del, {x, y}] \[Cross] v` is the curl, `... . v` the
        // divergence and `... f` the gradient.
        if let ([nabla, v], "Cross" | "Dot") = (a, name) {
            if nabla.is_head("Subscript") && nabla.args().len() == 2 {
                if let (Some("Del"), vars) = (nabla.args()[0].as_sym(), &nabla.args()[1]) {
                    let op = if name == "Cross" { "Curl" } else { "Div" };
                    let call = Expr::app(op, vec![v.clone(), vars.clone()]);
                    let r = self.eval(&call)?;
                    if !r.is_head(op) {
                        return Ok(Some(r));
                    }
                }
            }
        }
        if !matches!(name, "Grad" | "Div" | "Curl" | "Laplacian") || !(2..=3).contains(&a.len()) {
            return Ok(None);
        }
        let (f, vars) = (&a[0], &a[1]);
        if !vars.is_list() {
            return Ok(None);
        }
        let sys = match a.get(2) {
            None => None,
            Some(Expr::Str(s)) => Some(s.as_str()),
            Some(_) => return Ok(None),
        };
        let Some(h) = system(vars.args(), sys) else {
            return Ok(None);
        };
        let vs = vars.args();
        let n = vs.len();
        let big_h = self.times(h.clone())?;
        match name {
            "Grad" => {
                if f.is_list() {
                    // The Jacobian: row `i` is the gradient of component `i`.
                    if sys.is_some_and(|s| s != "Cartesian") {
                        return Ok(None);
                    }
                    let mut rows = Vec::new();
                    for c in f.args() {
                        if c.is_list() {
                            return Ok(None);
                        }
                        let mut row = Vec::new();
                        for x in vs {
                            row.push(self.d_of(c, x)?);
                        }
                        rows.push(Expr::list(row));
                    }
                    return Ok(Some(Expr::list(rows)));
                }
                let mut out = Vec::new();
                for (x, hi) in vs.iter().zip(&h) {
                    let d = self.d_of(f, x)?;
                    out.push(self.over(d, hi)?);
                }
                Ok(Some(Expr::list(out)))
            }
            "Laplacian" => {
                if f.is_list() {
                    let mut out = Vec::new();
                    for c in f.args() {
                        let mut call = vec![c.clone(), vars.clone()];
                        call.extend(a.get(2).cloned());
                        out.push(self.ev("Laplacian", call)?);
                    }
                    return Ok(Some(Expr::list(out)));
                }
                let mut terms = Vec::new();
                for (x, hi) in vs.iter().zip(&h) {
                    let d = self.d_of(f, x)?;
                    let h2 = self.times(vec![hi.clone(), hi.clone()])?;
                    let w = self.over(big_h.clone(), &h2)?;
                    let inner = self.times(vec![w, d])?;
                    terms.push(self.d_of(&inner, x)?);
                }
                let s = self.total(terms)?;
                let r = self.over(s, &big_h)?;
                Ok(Some(self.ev("Expand", vec![r])?))
            }
            "Div" => {
                if !f.is_list() || f.args().len() != n {
                    return Ok(None);
                }
                let mut terms = Vec::new();
                for ((x, hi), c) in vs.iter().zip(&h).zip(f.args()) {
                    let w = self.over(big_h.clone(), hi)?;
                    let inner = self.times(vec![w, c.clone()])?;
                    terms.push(self.d_of(&inner, x)?);
                }
                let s = self.total(terms)?;
                let r = self.over(s, &big_h)?;
                Ok(Some(self.ev("Expand", vec![r])?))
            }
            _ => {
                // Curl
                if !f.is_list() || f.args().len() != n {
                    return Ok(None);
                }
                let c = f.args();
                // ∂_j (h_k v_k) − ∂_k (h_j v_j), over h_j h_k.
                let part = |k: &mut Kernel, j: usize, i: usize| -> Res<Expr> {
                    let hv = k.times(vec![h[i].clone(), c[i].clone()])?;
                    k.d_of(&hv, &vs[j])
                };
                if n == 2 {
                    let a1 = part(self, 0, 1)?;
                    let a2 = part(self, 1, 0)?;
                    let neg = self.times(vec![Expr::int(-1), a2])?;
                    let s = self.total(vec![a1, neg])?;
                    let hh = self.times(vec![h[0].clone(), h[1].clone()])?;
                    let r = self.over(s, &hh)?;
                    return Ok(Some(self.ev("Expand", vec![r])?));
                }
                if n != 3 {
                    return Ok(None);
                }
                let mut out = Vec::new();
                for (i, j, k) in [(0, 1, 2), (1, 2, 0), (2, 0, 1)] {
                    let p = part(self, j, k)?;
                    let q = part(self, k, j)?;
                    let neg = self.times(vec![Expr::int(-1), q])?;
                    let s = self.total(vec![p, neg])?;
                    let hh = self.times(vec![h[j].clone(), h[k].clone()])?;
                    let r = self.over(s, &hh)?;
                    let _ = i;
                    out.push(self.ev("Expand", vec![r])?);
                }
                Ok(Some(Expr::list(out)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::kernel::Kernel;
    use crate::parse::parse;

    fn run(src: &str) -> String {
        let mut k = Kernel::new();
        let e = parse(src).expect("parses");
        k.eval(&e).expect("evaluates").display()
    }

    #[test]
    fn cartesian_operators() {
        assert_eq!(run("Grad[x^2 y, {x, y}]"), "{2 x y, x^2}");
        assert_eq!(run("Div[{x y, y z, z x}, {x, y, z}]"), "x + y + z");
        assert_eq!(run("Curl[{y, -x, 0}, {x, y, z}]"), "{0, 0, -2}");
        assert_eq!(run("Laplacian[x^2 + y^2 + z^2, {x, y, z}]"), "6");
    }

    #[test]
    fn cylindrical_laplacian_of_a_radial_function() {
        // 1/r d/dr (r f') = f'' + f'/r
        assert_eq!(
            run("Laplacian[f[r], {r, t, z}, \"Cylindrical\"]"),
            "f'[r]/r + f''[r]"
        );
        // ln r is harmonic in the plane.
        assert_eq!(run("Laplacian[Log[r], {r, t}, \"Polar\"]"), "0");
    }

    #[test]
    fn spherical_operators() {
        // r^2 has Laplacian 6 in three dimensions; 1/r is harmonic away from the origin.
        assert_eq!(run("Laplacian[r^2, {r, t, p}, \"Spherical\"]"), "6");
        assert_eq!(run("Laplacian[1/r, {r, t, p}, \"Spherical\"]"), "0");
        // div of the radial field r^2 e_r is 4 r.
        assert_eq!(run("Div[{r^2, 0, 0}, {r, t, p}, \"Spherical\"]"), "4 r");
    }

    #[test]
    fn a_bad_call_stays_unevaluated() {
        assert_eq!(run("Div[{1, 2}, {x, y, z}]"), "Div[{1, 2}, {x, y, z}]");
        assert_eq!(
            run("Grad[f, {x, y}, \"Nope\"]"),
            "Grad[f, {x, y}, \"Nope\"]"
        );
    }
}
