// SPDX-License-Identifier: MIT OR Apache-2.0
//! `NDSolve`, `NDSolveValue` and `ParametricNDSolveValue`: numerical solution of ordinary
//! differential equations, with `WhenEvent` for events.
//!
//! The equations are turned into a first-order system. Every unknown `y` of highest derivative
//! order `m` becomes `m` state components (`y`, `y'`, ..., `y^(m-1)`); the highest derivatives
//! are solved from the equations at every right-hand-side evaluation by Newton's method, which
//! is exact in one step when they enter linearly, as they do in nearly every ODE. The system is
//! integrated by the Dormand–Prince pair of `nodalia-numerics` with dense output, and the
//! solution is returned as `InterpolatingFunction` objects (cubic Hermite through the accepted
//! steps, using the derivatives of the system, so the interpolation error stays below the
//! solver's own).
//!
//! `WhenEvent[condition, action]` is located on the solver's continuous extension. The action is
//! evaluated by the kernel with the time and the state substituted: `"StopIntegration"` ends the
//! run, rules such as `y[t] -> -0.9 y[t]` reset the state, anything else (`AppendTo[list, t]`,
//! `period = t`) runs for its effect. The integration then restarts from the event.

use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::ifun::IFun;
use crate::kernel::Kernel;
use crate::numeric::{numeval, Compiled};
use nodalia_numerics::ivp;

const MAX_RESTARTS: usize = 200_000;
const MAX_STATE: usize = 400;
/// The span used for `{t, t0, Infinity}`: the run is expected to end at a `"StopIntegration"`.
const INFINITE_SPAN: f64 = 1e4;

struct Unknown {
    name: String,
    /// The order of the highest derivative; the state holds the orders below it.
    order: usize,
    discrete: bool,
    /// Symbol names standing for `y`, `y'`, ... up to and including `order`.
    syms: Vec<String>,
    /// The first state component of this unknown.
    offset: usize,
}

struct Event {
    /// Zero-crossing function, over the state symbols and the time.
    g: Expr,
    direction: i8,
    action: Expr,
}

struct Problem {
    t: String,
    unknowns: Vec<Unknown>,
    residuals: Vec<Expr>,
    events: Vec<Event>,
    dim: usize,
}

/// Most components of a vector unknown.
const MAX_VECTOR: usize = 16;

/// Replace `r[t]` and `Derivative[k][r][t]` for the vector unknowns by lists of their component
/// functions `r$1[t]`, `r$2[t]`, ...
fn vector_subst(e: &Expr, vectors: &[(String, usize)]) -> Expr {
    if let Some((name, k, arg)) = func_app(e) {
        if let Some((_, w)) = vectors.iter().find(|(n, _)| n == name) {
            return Expr::list(
                (1..=*w)
                    .map(|i| {
                        let f = Expr::sym(&format!("{name}${i}"));
                        let head = if k == 0 {
                            f
                        } else {
                            Expr::App(
                                Box::new(Expr::app("Derivative", vec![Expr::int(k as i64)])),
                                vec![f],
                            )
                        };
                        Expr::App(Box::new(head), vec![arg.clone()])
                    })
                    .collect(),
            );
        }
    }
    match e {
        Expr::App(h, a) => Expr::App(
            Box::new(match &**h {
                Expr::Sym(_) => (**h).clone(),
                other => vector_subst(other, vectors),
            }),
            a.iter().map(|x| vector_subst(x, vectors)).collect(),
        ),
        _ => e.clone(),
    }
}

/// `(name, derivative order, argument)` of `y[x]` or `Derivative[k][y][x]`.
fn func_app(e: &Expr) -> Option<(&str, usize, &Expr)> {
    let Expr::App(h, args) = e else {
        return None;
    };
    let [arg] = args.as_slice() else {
        return None;
    };
    match &**h {
        Expr::Sym(n) => Some((n, 0, arg)),
        Expr::App(d, fs) if d.is_head("Derivative") && fs.len() == 1 && d.args().len() == 1 => {
            let k = usize::try_from(d.args()[0].as_i64()?)
                .ok()
                .filter(|k| *k <= 20)?;
            Some((fs[0].as_sym()?, k, arg))
        }
        _ => None,
    }
}

/// The names `f` of the applications `f[t]` and `Derivative[k][f][t]` in `e`.
fn collect_unknowns(e: &Expr, t: &str, out: &mut Vec<String>) {
    if let Some((name, _, arg)) = func_app(e) {
        if arg.as_sym() == Some(t) && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    if let Expr::App(h, a) = e {
        if !matches!(**h, Expr::Sym(_)) {
            collect_unknowns(h, t, out);
        }
        for x in a {
            collect_unknowns(x, t, out);
        }
    }
}

/// The names that an equation ties to the unknowns: a derivative `f'[t]`, or a condition
/// `f[0] == v`. A built-in such as the `Cos` of `Cos[t]` is neither, so it is not mistaken for
/// an unknown function.
fn anchored_names(e: &Expr, t: &str, out: &mut Vec<String>) {
    if let Some((name, k, _)) = func_app(e) {
        if k > 0 && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    if e.is_head_n("Equal", 2) {
        for side in e.args() {
            if let Some((name, _, arg)) = func_app(side) {
                if !arg.contains_sym(t) && !out.iter().any(|n| n == name) {
                    out.push(name.to_string());
                }
            }
        }
    }
    if let Expr::App(h, a) = e {
        if !matches!(**h, Expr::Sym(_)) {
            anchored_names(h, t, out);
        }
        for x in a {
            anchored_names(x, t, out);
        }
    }
}

/// `values`, one for each entry of `template` flattened, nested back as the lists of `template`.
fn nest_like(template: &Expr, values: &mut impl Iterator<Item = Expr>) -> Expr {
    if template.is_list() {
        Expr::list(
            template
                .args()
                .iter()
                .map(|t| nest_like(t, values))
                .collect(),
        )
    } else {
        values.next().unwrap_or_else(Expr::null)
    }
}

/// The symbols the actions of the `WhenEvent`s in `e` assign.
fn set_by_events(e: &Expr) -> Vec<String> {
    fn walk(e: &Expr, inside: bool, out: &mut Vec<String>) {
        let Expr::App(h, args) = e else {
            return;
        };
        if inside && h.as_sym() == Some("Set") {
            if let Some(n) = args.first().and_then(Expr::as_sym) {
                out.push(n.to_string());
            }
        }
        let inside = inside || h.as_sym() == Some("WhenEvent");
        for a in args {
            walk(a, inside, out);
        }
    }
    let mut out = Vec::new();
    walk(e, false, &mut out);
    out
}

fn flatten_list(e: &Expr, out: &mut Vec<Expr>) {
    if e.is_list() {
        for x in e.args() {
            flatten_list(x, out);
        }
    } else if e.is_head("Equal") && e.args().len() > 2 {
        // `x[0] == y[0] == 0` states each of the others equal to the last.
        if let Some((last, rest)) = e.args().split_last() {
            for x in rest {
                out.push(Expr::app("Equal", vec![x.clone(), last.clone()]));
            }
        }
    } else {
        out.push(e.clone());
    }
}

impl Problem {
    fn unknown(&self, name: &str) -> Option<usize> {
        self.unknowns.iter().position(|u| u.name == name)
    }

    /// Replace `y[t]` and `Derivative[k][y][t]` by the symbols that stand for them.
    fn symbolise(&self, e: &Expr) -> Res<Expr> {
        if let Some((name, k, arg)) = func_app(e) {
            if let Some(u) = self.unknown(name) {
                if arg.as_sym() == Some(self.t.as_str()) {
                    return match self.unknowns[u].syms.get(k) {
                        Some(s) => Ok(Expr::sym(s)),
                        None => Err(Error::msg(format!(
                            "NDSolve: the derivative of order {k} of {name} cannot be used here"
                        ))),
                    };
                }
            }
        }
        match e {
            Expr::App(h, a) => {
                let h2 = match &**h {
                    Expr::Sym(_) => (**h).clone(),
                    other => self.symbolise(other)?,
                };
                let mut args = Vec::with_capacity(a.len());
                for x in a {
                    args.push(self.symbolise(x)?);
                }
                Ok(Expr::App(Box::new(h2), args))
            }
            _ => Ok(e.clone()),
        }
    }

    /// The orders of every unknown that occur in `e`.
    fn scan_orders(&self, e: &Expr, orders: &mut [usize]) {
        if let Some((name, k, arg)) = func_app(e) {
            if let Some(u) = self.unknown(name) {
                if arg.contains_sym(&self.t) {
                    if let Some(o) = orders.get_mut(u) {
                        *o = (*o).max(k);
                    }
                    return;
                }
            }
        }
        if let Expr::App(h, a) = e {
            if !matches!(**h, Expr::Sym(_)) {
                self.scan_orders(h, orders);
            }
            for x in a {
                self.scan_orders(x, orders);
            }
        }
    }
}

/// Solves `A h = -F` by Gaussian elimination with partial pivoting.
fn solve_linear(a: &mut [Vec<f64>], b: &mut [f64]) -> Option<()> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs().partial_cmp(&1e-300) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                let pivot_row: Vec<f64> = a[c][c..n].to_vec();
                for (x, v) in a[r][c..n].iter_mut().zip(pivot_row) {
                    *x -= f * v;
                }
                b[r] -= f * b[c];
            }
        }
    }
    for c in (0..n).rev() {
        let mut s = b[c];
        for k in c + 1..n {
            s -= a[c][k] * b[k];
        }
        b[c] = s / a[c][c];
    }
    Some(())
}

/// The right-hand side of the first-order system and the event functions.
struct Rhs<'p> {
    p: &'p Problem,
    /// The last solved highest derivatives, the starting point of the next Newton solve.
    h: Vec<f64>,
    /// The equations, prepared for the order of [`Rhs::bindings`].
    residuals: Vec<Compiled>,
    /// The event that just fired, its time: its function is held at zero there.
    fired: Option<(f64, usize)>,
}

impl<'p> Rhs<'p> {
    fn new(p: &'p Problem) -> Rhs<'p> {
        let n = p.unknowns.iter().filter(|u| !u.discrete).count();
        let mut rhs = Rhs {
            p,
            h: vec![0.0; n],
            residuals: Vec::new(),
            fired: None,
        };
        let names: Vec<&str> = rhs.bindings(0.0, &[], &[]).iter().map(|v| v.0).collect();
        rhs.residuals = p
            .residuals
            .iter()
            .map(|r| Compiled::new(r, &names))
            .collect();
        rhs
    }

    /// The values bound to the symbols, for a state and highest derivatives `h`.
    fn bindings<'a>(&'a self, t: f64, y: &[f64], h: &[f64]) -> Vec<(&'a str, f64)> {
        let mut v: Vec<(&str, f64)> = Vec::with_capacity(y.len() + h.len() + 1);
        v.push((self.p.t.as_str(), t));
        let mut hi = 0;
        for u in &self.p.unknowns {
            for k in 0..u.order {
                v.push((
                    u.syms[k].as_str(),
                    y.get(u.offset + k).copied().unwrap_or(f64::NAN),
                ));
            }
            if u.discrete {
                v.push((u.syms[u.order].as_str(), 0.0));
            } else {
                v.push((
                    u.syms[u.order].as_str(),
                    h.get(hi).copied().unwrap_or(f64::NAN),
                ));
                hi += 1;
            }
        }
        v
    }

    fn residual(&self, t: f64, y: &[f64], h: &[f64], out: &mut [f64]) -> bool {
        let vars = self.bindings(t, y, h);
        for (o, r) in out.iter_mut().zip(&self.residuals) {
            match r.eval(&vars) {
                Some(v) if v.is_finite() => *o = v,
                _ => return false,
            }
        }
        true
    }

    /// Solve the equations for the highest derivatives at `(t, y)`.
    fn solve_h(&mut self, t: f64, y: &[f64]) -> Option<Vec<f64>> {
        let n = self.h.len();
        let mut h = self.h.clone();
        if n == 0 {
            return Some(h);
        }
        let mut f0 = vec![0.0; n];
        let mut f1 = vec![0.0; n];
        for _ in 0..30 {
            if !self.residual(t, y, &h, &mut f0) {
                return None;
            }
            let mut a = vec![vec![0.0; n]; n];
            for j in 0..n {
                let step = 1.0 + 1e-3 * h[j].abs();
                let mut hj = h.clone();
                hj[j] += step;
                if !self.residual(t, y, &hj, &mut f1) {
                    return None;
                }
                for i in 0..n {
                    a[i][j] = (f1[i] - f0[i]) / step;
                }
            }
            let mut d: Vec<f64> = f0.iter().map(|v| -v).collect();
            solve_linear(&mut a, &mut d)?;
            let mut moved = 0.0f64;
            for j in 0..n {
                h[j] += d[j];
                moved = moved.max(d[j].abs() / (1.0 + h[j].abs()));
            }
            if !h.iter().all(|v| v.is_finite()) {
                return None;
            }
            if moved < 1e-13 {
                break;
            }
            // A linear system is solved exactly by one step: the next residual is round-off.
            if self.residual(t, y, &h, &mut f0) {
                let scale = f0.iter().map(|v| v.abs()).fold(0.0, f64::max);
                let ref_scale = d.iter().map(|v| v.abs()).fold(1.0, f64::max);
                if scale <= 1e-12 * ref_scale {
                    break;
                }
            }
        }
        self.h = h.clone();
        Some(h)
    }

    /// `dy/dt` for the state `y`.
    fn derivative(&mut self, t: f64, y: &[f64], dy: &mut [f64]) -> bool {
        let Some(h) = self.solve_h(t, y) else {
            return false;
        };
        let mut hi = 0;
        for u in &self.p.unknowns {
            for k in 0..u.order {
                let target = u.offset + k;
                dy[target] = if k + 1 < u.order {
                    y.get(u.offset + k + 1).copied().unwrap_or(f64::NAN)
                } else if u.discrete {
                    0.0
                } else {
                    h.get(hi).copied().unwrap_or(f64::NAN)
                };
            }
            if !u.discrete {
                hi += 1;
            }
        }
        true
    }

    fn event_values(&mut self, t: f64, y: &[f64]) -> Vec<f64> {
        let n = self.p.events.len();
        let Some(h) = self.solve_h(t, y) else {
            return vec![f64::NAN; n];
        };
        let mut out = Vec::with_capacity(n);
        {
            let vars = self.bindings(t, y, &h);
            for ev in &self.p.events {
                out.push(numeval(&ev.g, &vars).unwrap_or(f64::NAN));
            }
        }
        if let Some((te, i)) = self.fired {
            if t == te {
                if let Some(g) = out.get_mut(i) {
                    if g.abs() < 1e-7 {
                        *g = 0.0;
                    }
                }
            }
        }
        out
    }
}

type EventFn<'a> = dyn FnMut(f64, &[f64]) -> Vec<f64> + 'a;

enum Outcome {
    Continue,
    Stop,
}

impl Kernel {
    pub(crate) fn ndsolve_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match name {
            "NDSolve" | "NDSolveValue" if a.len() >= 3 => self.ndsolve(a, name == "NDSolve"),
            "ParametricNDSolveValue" if a.len() >= 4 => {
                if !a[3].is_list() {
                    return Ok(None);
                }
                // The parameters are renamed inside, so that replacing `θ` in an expression that
                // holds this function does not reach into it.
                let mut eqs = a[0].clone();
                let mut spec = a[1].clone();
                let mut trange = a[2].clone();
                let mut params = Vec::with_capacity(a[3].args().len());
                for p in a[3].args() {
                    let Some(name) = p.as_sym() else {
                        return Ok(None);
                    };
                    let inner = Expr::sym(&format!("{name}$par"));
                    eqs = eqs.subst(name, &inner);
                    spec = spec.subst(name, &inner);
                    trange = trange.subst(name, &inner);
                    params.push(inner);
                }
                Ok(Some(Expr::app(
                    "ParametricFunction",
                    vec![
                        eqs,
                        spec,
                        trange,
                        Expr::list(params),
                        Expr::list(a[4..].to_vec()),
                    ],
                )))
            }
            _ => Ok(None),
        }
    }

    /// `per[amp]` for `per = ParametricNDSolveValue[eqs, expr, {t, t0, t1}, {amp}]`.
    pub(crate) fn apply_parametric(&mut self, head: &Expr, args: &[Expr]) -> Res<Option<Expr>> {
        let [eqs, spec, trange, params, opts] = head.args() else {
            return Ok(None);
        };
        if !params.is_list() || params.args().len() != args.len() {
            return Ok(None);
        }
        let mut eqs = eqs.clone();
        let mut trange = trange.clone();
        let mut spec = spec.clone();
        // With a symbolic parameter (`per[θ]`) the call stays as written, for a plot or a
        // search to put numbers in later.
        for v in args {
            if self.num_arg(v)?.is_none() {
                return Ok(None);
            }
        }
        for (p, v) in params.args().iter().zip(args) {
            let Some(p) = p.as_sym() else {
                return Ok(None);
            };
            eqs = eqs.subst(p, v);
            trange = trange.subst(p, v);
            spec = spec.subst(p, v);
        }
        // What an event sets (`tend = t`) is only known once the run has been made: a value left
        // by the previous run must not stand in for it in `x[tend]`.
        for name in set_by_events(&eqs) {
            self.own.remove(&name);
        }
        // A stale value of a symbol set by an event must not survive a run that never fires it.
        if let Some(s) = spec.as_sym() {
            self.own.remove(s);
        }
        let mut call = vec![eqs, spec, trange];
        call.extend(opts.args().iter().cloned());
        Ok(Some(self.eval(&Expr::app("NDSolveValue", call))?))
    }

    fn num_arg(&mut self, e: &Expr) -> Res<Option<f64>> {
        let v = self.eval(&Expr::app("N", vec![e.clone()]))?;
        Ok(numeval(&v, &[]))
    }

    /// `NDSolve` for an unknown whose initial value is a list (`r'[t] == f[r[t]], r[0] == {1, 2}`):
    /// one scalar unknown per component, the equations threaded over them, and the answer put
    /// back together as a function that returns the list.
    fn ndsolve_vector(&mut self, a: &[Expr], as_rules: bool) -> Res<Option<Expr>> {
        let tr = &a[2];
        let Some(tname) = tr.args().first().and_then(Expr::as_sym).map(str::to_string) else {
            return Ok(None);
        };
        let mut eq_items = Vec::new();
        flatten_list(&a[0], &mut eq_items);
        let mut vectors: Vec<(String, usize)> = Vec::new();
        for it in &eq_items {
            if !it.is_head_n("Equal", 2) {
                continue;
            }
            for (f, v) in [
                (&it.args()[0], &it.args()[1]),
                (&it.args()[1], &it.args()[0]),
            ] {
                let Some((name, _, arg)) = func_app(f) else {
                    continue;
                };
                if arg.contains_sym(&tname) || vectors.iter().any(|(n, _)| n == name) {
                    continue;
                }
                let v = self.eval(v)?;
                if v.is_list() && (2..=MAX_VECTOR).contains(&v.args().len()) {
                    vectors.push((name.to_string(), v.args().len()));
                }
            }
        }
        if vectors.is_empty() {
            return Ok(None);
        }
        let mut eqs: Vec<Expr> = Vec::new();
        for it in &eq_items {
            // An event keeps its condition and action as written, over the components.
            if it.is_head("WhenEvent") {
                let mut event = vector_subst(it, &vectors);
                // `Last[r[t]] == 0` is about one component: work that out now.
                if let Expr::App(_, args) = &mut event {
                    if let Some(cond) = args.first_mut() {
                        *cond = self.eval(cond)?;
                    }
                }
                eqs.push(event);
                continue;
            }
            let m = vector_subst(it, &vectors);
            if m.is_head_n("Equal", 2) {
                let l = self.eval(&m.args()[0])?;
                let r = self.eval(&m.args()[1])?;
                let width = if l.is_list() {
                    l.args().len()
                } else if r.is_list() {
                    r.args().len()
                } else {
                    0
                };
                if width > 0 {
                    for i in 0..width {
                        let pick = |e: &Expr| {
                            if !e.is_list() {
                                return Some(e.clone());
                            }
                            let x = e.args().get(i)?;
                            // `{0, -g} - k r'[t]` threads before `r` is known to be a vector,
                            // so each row holds the whole vector: take its own component.
                            if x.is_list() && x.args().len() == width {
                                x.args().get(i).cloned()
                            } else {
                                Some(x.clone())
                            }
                        };
                        let (Some(li), Some(ri)) = (pick(&l), pick(&r)) else {
                            return Err(Error::msg(
                                "NDSolve: the two sides of a vector equation differ in length",
                            ));
                        };
                        eqs.push(Expr::app("Equal", vec![li, ri]));
                    }
                    continue;
                }
                eqs.push(Expr::app("Equal", vec![l, r]));
            } else {
                eqs.push(m);
            }
        }
        // The requested expressions; a bare vector name becomes its components.
        let mut spec_in = Vec::new();
        flatten_list(&a[1], &mut spec_in);
        let mut flat: Vec<Expr> = Vec::new();
        let mut widths: Vec<Option<usize>> = Vec::new();
        // For the requested expressions that are lists: (position, number of values).
        let mut items_of: Vec<(usize, usize)> = Vec::new();
        for s in &spec_in {
            match s
                .as_sym()
                .and_then(|n| vectors.iter().find(|(v, _)| v == n))
            {
                Some((n, w)) => {
                    for i in 1..=*w {
                        flat.push(Expr::sym(&format!("{n}${i}")));
                    }
                    widths.push(Some(*w));
                }
                None => {
                    let v = vector_subst(s, &vectors);
                    // A vector expression such as `r[10]` gives one value per component.
                    let mut items = Vec::new();
                    flatten_list(&v, &mut items);
                    items_of.push((widths.len(), if v.is_list() { items.len() } else { 0 }));
                    if v.is_list() {
                        flat.extend(items);
                    } else {
                        flat.push(v);
                    }
                    widths.push(None);
                }
            }
        }
        let mut args = vec![Expr::list(eqs), Expr::list(flat), a[2].clone()];
        args.extend(a[3..].iter().cloned());
        let Some(solved) = self.ndsolve(&args, false)? else {
            return Ok(None);
        };
        let values = solved.args().to_vec();
        let mut at = 0;
        let mut mapped: Vec<Expr> = Vec::new();
        for w in &widths {
            match w {
                Some(w) => {
                    let parts: Vec<Expr> = values
                        .get(at..at + w)
                        .map(<[Expr]>::to_vec)
                        .unwrap_or_default();
                    at += w;
                    let x = Expr::sym("x$vec");
                    let body = Expr::list(
                        parts
                            .into_iter()
                            .map(|f| Expr::App(Box::new(f), vec![x.clone()]))
                            .collect(),
                    );
                    mapped.push(Expr::app("Function", vec![Expr::list(vec![x]), body]));
                }
                None => {
                    let k = items_of
                        .iter()
                        .find(|(i, _)| *i == mapped.len())
                        .map_or(0, |(_, k)| *k);
                    if k > 0 {
                        let parts: Vec<Expr> = values
                            .get(at..at + k)
                            .map(<[Expr]>::to_vec)
                            .unwrap_or_default();
                        at += k;
                        mapped.push(Expr::list(parts));
                    } else {
                        mapped.push(values.get(at).cloned().unwrap_or_else(Expr::null));
                        at += 1;
                    }
                }
            }
        }
        if as_rules {
            let rules: Vec<Expr> = spec_in
                .iter()
                .zip(mapped)
                .map(|(s, v)| Expr::app("Rule", vec![s.clone(), v]))
                .collect();
            Ok(Some(Expr::list(vec![Expr::list(rules)])))
        } else if !a[1].is_list() {
            Ok(mapped.into_iter().next())
        } else {
            Ok(Some(nest_like(&a[1], &mut mapped.into_iter())))
        }
    }

    fn ndsolve(&mut self, a: &[Expr], as_rules: bool) -> Res<Option<Expr>> {
        if let Some(r) = self.ndsolve_vector(a, as_rules)? {
            return Ok(Some(r));
        }
        // The independent variable and the span.
        let tr = &a[2];
        if !tr.is_list() || !(2..=3).contains(&tr.args().len()) {
            return Ok(None);
        }
        let Some(tname) = tr.args()[0].as_sym().map(str::to_string) else {
            return Ok(None);
        };
        // With a symbolic end (`{t, 10 - τ, 10}`) the call stays as written, for a plot to put
        // numbers in.
        for bound in tr.args().get(1..).unwrap_or_default() {
            if self.num_arg(bound)?.is_none() {
                return Ok(None);
            }
        }
        // The unknowns are the functions of the time variable that the equations mention.
        let mut spec_items = Vec::new();
        flatten_list(&a[1], &mut spec_items);
        let mut eq_items = Vec::new();
        flatten_list(&a[0], &mut eq_items);
        let mut names: Vec<String> = Vec::new();
        for it in &eq_items {
            if !it.is_head("WhenEvent") {
                collect_unknowns(it, &tname, &mut names);
            }
        }
        {
            let mut anchored: Vec<String> = Vec::new();
            for it in &eq_items {
                if !it.is_head("WhenEvent") {
                    anchored_names(it, &tname, &mut anchored);
                }
            }
            for s in &spec_items {
                match func_app(s) {
                    Some((n, _, _)) => anchored.push(n.to_string()),
                    None => {
                        if let Some(n) = s.as_sym() {
                            anchored.push(n.to_string());
                        }
                    }
                }
            }
            names.retain(|n| anchored.contains(n));
        }
        // Options.
        let mut discrete: Vec<String> = Vec::new();
        let mut max_step: Option<f64> = None;
        for o in &a[3..] {
            if o.is_head_n("Rule", 2) {
                match o.args()[0].as_sym() {
                    Some("DiscreteVariables") => {
                        let mut items = Vec::new();
                        flatten_list(&o.args()[1], &mut items);
                        for d in items {
                            if let Some((n, _, _)) = func_app(&d) {
                                discrete.push(n.to_string());
                            } else if let Some(n) = d.as_sym() {
                                discrete.push(n.to_string());
                            }
                        }
                    }
                    Some("MaxStepSize") => {
                        max_step = self.num_arg(&o.args()[1])?.filter(|v| *v > 0.0)
                    }
                    _ => {}
                }
            }
        }
        // Equations, initial conditions and events. `{x'[t], y'[t]} == {...}` is one equation
        // for each component.
        let mut items = Vec::with_capacity(eq_items.len());
        for it in eq_items {
            if it.is_head_n("Equal", 2) && it.args().iter().any(Expr::is_list) {
                let l = self.eval(&it.args()[0])?;
                let r = self.eval(&it.args()[1])?;
                if l.is_list() && r.is_list() && l.args().len() == r.args().len() {
                    for (l, r) in l.args().iter().zip(r.args()) {
                        items.push(Expr::app("Equal", vec![l.clone(), r.clone()]));
                    }
                    continue;
                }
            }
            items.push(it);
        }
        let mut p = Problem {
            t: tname.clone(),
            unknowns: Vec::new(),
            residuals: Vec::new(),
            events: Vec::new(),
            dim: 0,
        };
        for d in &discrete {
            if !names.contains(d) {
                names.push(d.clone());
            }
        }
        for n in &names {
            p.unknowns.push(Unknown {
                name: n.clone(),
                order: 1,
                discrete: discrete.contains(n),
                syms: Vec::new(),
                offset: 0,
            });
        }
        if p.unknowns.is_empty() {
            return Ok(None);
        }
        let mut ics: Vec<(usize, usize, f64, f64)> = Vec::new(); // (unknown, order, time, value)
        let mut dynamic: Vec<Expr> = Vec::new();
        let mut when: Vec<(Expr, Expr)> = Vec::new();
        for it in &items {
            if it.is_head("WhenEvent") && it.args().len() >= 2 {
                when.push((it.args()[0].clone(), it.args()[1].clone()));
                continue;
            }
            if !it.is_head_n("Equal", 2) {
                if matches!(it.as_sym(), Some("True")) {
                    continue;
                }
                return Err(Error::msg(format!(
                    "NDSolve: {} is not an equation",
                    it.input_form()
                )));
            }
            let (l, r) = (&it.args()[0], &it.args()[1]);
            let ic =
                |k: &mut Kernel, f: &Expr, v: &Expr| -> Res<Option<(usize, usize, f64, f64)>> {
                    let Some((n, ord, arg)) = func_app(f) else {
                        return Ok(None);
                    };
                    let Some(u) = p.unknown(n) else {
                        return Ok(None);
                    };
                    if arg.contains_sym(&p.t) {
                        return Ok(None);
                    }
                    let (Some(tv), Some(val)) = (k.num_arg(arg)?, k.num_arg(v)?) else {
                        return Ok(None);
                    };
                    Ok(Some((u, ord, tv, val)))
                };
            if let Some(i) = ic(self, l, r)? {
                ics.push(i);
            } else if let Some(i) = ic(self, r, l)? {
                ics.push(i);
            } else {
                dynamic.push(it.clone());
            }
        }
        // Orders.
        let mut orders = vec![0usize; p.unknowns.len()];
        for eq in &dynamic {
            p.scan_orders(eq, &mut orders);
        }
        for (u, o) in orders.iter().enumerate() {
            if p.unknowns[u].discrete {
                p.unknowns[u].order = 1;
            } else if *o == 0 {
                return Err(Error::msg(format!(
                    "NDSolve: {} appears without a derivative; algebraic and differential-algebraic equations are not supported",
                    p.unknowns[u].name
                )));
            } else {
                p.unknowns[u].order = *o;
            }
        }
        let mut off = 0;
        for u in p.unknowns.iter_mut() {
            u.offset = off;
            off += u.order;
            u.syms = (0..=u.order).map(|k| format!("{}$ND{k}", u.name)).collect();
        }
        p.dim = off;
        if p.dim == 0 || p.dim > MAX_STATE {
            return Err(Error::msg(
                "NDSolve: the system has no unknowns or is too large",
            ));
        }
        let free: Vec<usize> = (0..p.unknowns.len())
            .filter(|u| !p.unknowns[*u].discrete)
            .collect();
        if dynamic.len() != free.len() {
            return Err(Error::msg(format!(
                "NDSolve: {} differential equations for {} unknown functions",
                dynamic.len(),
                free.len()
            )));
        }
        for eq in &dynamic {
            let diff = crate::arith::sub(&eq.args()[0], &eq.args()[1])?;
            p.residuals.push(p.symbolise(&diff)?);
        }
        // Events.
        for (cond, action) in when {
            let (g, dir) = match (cond.head_name(), cond.args()) {
                (Some("Equal"), [l, r]) => (crate::arith::sub(l, r)?, 0),
                (Some("Less" | "LessEqual"), [l, r]) => (crate::arith::sub(l, r)?, -1),
                (Some("Greater" | "GreaterEqual"), [l, r]) => (crate::arith::sub(l, r)?, 1),
                _ => {
                    return Err(Error::msg(
                        "NDSolve: an event must be an equation or an inequality",
                    ))
                }
            };
            p.events.push(Event {
                g: p.symbolise(&g)?,
                direction: dir,
                action,
            });
        }
        // Span and initial state.
        let t0 = match tr.args().get(2) {
            Some(_) => self.num_arg(&tr.args()[1])?,
            None => ics.first().map(|i| i.2),
        };
        let t1 = self.num_arg(tr.args().last().unwrap_or(&Expr::int(0)))?;
        let (Some(t0), Some(mut t1)) = (t0, t1) else {
            return Ok(None);
        };
        if t1.is_nan() || t0.is_nan() || t0.is_infinite() {
            return Err(Error::msg("NDSolve: the time span must be real numbers"));
        }
        let infinite = t1.is_infinite() && t1 > t0;
        if infinite {
            t1 = t0 + INFINITE_SPAN;
        }
        // A span of no length (a loop that starts where it ends) has the initial state as its answer.
        let eps = 1e-10 * (1.0 + t0.abs());
        let tiny = !infinite && t1 - t0 <= eps && t1 - t0 >= -eps;
        if !tiny && t1.partial_cmp(&t0) != Some(std::cmp::Ordering::Greater) {
            return Err(Error::msg("NDSolve: the end time must be after the start"));
        }
        let mut state = vec![f64::NAN; p.dim];
        for (u, ord, tv, val) in &ics {
            if (tv - t0).abs() > 1e-9 * (1.0 + t0.abs()) {
                return Err(Error::msg(
                    "NDSolve: initial conditions must be given at the start time",
                ));
            }
            let un = &p.unknowns[*u];
            if *ord < un.order {
                state[un.offset + ord] = *val;
            }
        }
        for u in &p.unknowns {
            for k in 0..u.order {
                if state[u.offset + k].is_nan() {
                    return Err(Error::msg(format!(
                        "NDSolve: no initial condition for the derivative of order {k} of {}",
                        u.name
                    )));
                }
            }
        }
        let span = t1 - t0;
        // The answer is only the final state (`r[10]` at the end of the span), not a function to
        // draw: the solver's own steps are enough, where a curve needs the span cut into many
        // pieces to interpolate.
        let mut pointwise = !spec_items.is_empty();
        for s in &spec_items {
            // At the end of the span, where the solver's own last step is the answer.
            let numeric_arg = match func_app(s) {
                Some((_, _, arg)) => self
                    .num_arg(arg)?
                    .is_some_and(|v| (v - t1).abs() <= 1e-9 * (1.0 + t1.abs())),
                None => false,
            };
            pointwise &= numeric_arg;
        }
        let max_step = max_step.unwrap_or(if infinite {
            0.05
        } else if pointwise {
            span
        } else {
            span / 400.0
        });

        // Integrate, segment by segment, between events.
        let cancel = self.cancel_flag();
        let mut rhs = Rhs::new(&p);
        let mut nodes_t: Vec<f64> = Vec::new();
        let mut nodes_y: Vec<Vec<f64>> = Vec::new();
        let mut nodes_d: Vec<Vec<f64>> = Vec::new();
        let mut t_cur = t0;
        let mut restarts = 0usize;
        if tiny {
            let mut dy = vec![0.0; p.dim];
            if !rhs.derivative(t0, &state, &mut dy) {
                return Err(Error::msg(
                    "NDSolve: the equations could not be solved for the highest derivatives (singular or not real)",
                ));
            }
            let next: Vec<f64> = state.iter().zip(&dy).map(|(y, d)| y + d * eps).collect();
            nodes_t.extend([t0, t0 + eps]);
            nodes_y.extend([state.clone(), next]);
            nodes_d.extend([dy.clone(), dy]);
        }
        loop {
            if tiny {
                break;
            }
            let specs: Vec<ivp::EventSpec> = p
                .events
                .iter()
                .map(|e| ivp::EventSpec {
                    terminal: true,
                    direction: e.direction,
                })
                .collect();
            let opts = ivp::Options {
                rtol: 1e-9,
                atol: 1e-11,
                max_step,
                max_steps: if infinite { 400_000 } else { 2_000_000 },
                cancel: Some(&cancel),
                ..ivp::Options::default()
            };
            let sol = {
                let rhs_cell = std::cell::RefCell::new(&mut rhs);
                let mut f = |t: f64, y: &[f64], dy: &mut [f64]| {
                    if !rhs_cell.borrow_mut().derivative(t, y, dy) {
                        dy.iter_mut().for_each(|v| *v = f64::NAN);
                    }
                };
                let mut g = |t: f64, y: &[f64]| rhs_cell.borrow_mut().event_values(t, y);
                let ev: Option<(&mut EventFn<'_>, &[ivp::EventSpec])> = if specs.is_empty() {
                    None
                } else {
                    Some((&mut g, specs.as_slice()))
                };
                ivp::solve(&mut f, ev, (t_cur, t1), &state, None, &opts)
            };
            let sol = sol.map_err(|e| Error::msg(format!("NDSolve: {e}")))?;
            for (t, y) in sol.t.iter().zip(&sol.y) {
                let mut dy = vec![0.0; p.dim];
                if !rhs.derivative(*t, y, &mut dy) {
                    return Err(Error::msg(
                        "NDSolve: the equations could not be solved for the highest derivatives (singular or not real)",
                    ));
                }
                // A restart repeats the last row of the previous segment: keep one copy of a
                // row that did not change.
                if nodes_t.last() == Some(t) && nodes_y.last() == Some(y) {
                    continue;
                }
                nodes_t.push(*t);
                nodes_y.push(y.clone());
                nodes_d.push(dy);
            }
            if !sol.stopped {
                break;
            }
            let Some(hit) = sol.events.last() else {
                break;
            };
            restarts += 1;
            if restarts > MAX_RESTARTS {
                return Err(Error::msg("NDSolve: too many events"));
            }
            let (new_state, outcome) =
                self.run_event_action(&p, hit.index, hit.t, &hit.y, &mut rhs)?;
            state = new_state;
            t_cur = hit.t;
            rhs.fired = Some((hit.t, hit.index));
            if matches!(outcome, Outcome::Stop) {
                break;
            }
            if t_cur >= t1 {
                break;
            }
        }
        if infinite && nodes_t.last().is_some_and(|t| *t >= t1) {
            return Err(Error::msg(
                "NDSolve: the integration did not reach a \"StopIntegration\" event",
            ));
        }
        if nodes_t.len() < 2 {
            return Err(Error::msg(
                "NDSolve: the solution has fewer than two points",
            ));
        }
        // One interpolating function per unknown.
        let mut funs: Vec<Expr> = Vec::new();
        for u in &p.unknowns {
            let f = IFun::new(
                nodes_t.clone(),
                nodes_y.iter().map(|y| y[u.offset]).collect(),
                nodes_d.iter().map(|d| d[u.offset]).collect(),
            )?;
            funs.push(f.to_expr());
        }
        // The answer, in the form the caller asked for.
        let mut mapped = Vec::new();
        for s in &spec_items {
            let m = self.map_solution(s, &p, &funs);
            mapped.push((s.clone(), self.eval(&m)?));
        }
        let single = !a[1].is_list();
        if as_rules {
            let rules: Vec<Expr> = mapped
                .into_iter()
                .map(|(s, v)| Expr::app("Rule", vec![s, v]))
                .collect();
            Ok(Some(Expr::list(vec![Expr::list(rules)])))
        } else if single {
            Ok(mapped.into_iter().next().map(|(_, v)| v))
        } else {
            Ok(Some(nest_like(
                &a[1],
                &mut mapped.into_iter().map(|(_, v)| v),
            )))
        }
    }

    /// Replace the unknowns in the requested expression by their interpolating functions.
    fn map_solution(&self, e: &Expr, p: &Problem, funs: &[Expr]) -> Expr {
        if let Some((name, k, arg)) = func_app(e) {
            if let Some(u) = p.unknown(name) {
                let head = if k == 0 {
                    funs[u].clone()
                } else {
                    Expr::App(
                        Box::new(Expr::app("Derivative", vec![Expr::int(k as i64)])),
                        vec![funs[u].clone()],
                    )
                };
                return Expr::App(Box::new(head), vec![arg.clone()]);
            }
        }
        match e {
            Expr::Sym(n) => match p.unknown(n) {
                Some(u) => funs[u].clone(),
                None => e.clone(),
            },
            Expr::App(h, a) => Expr::App(
                Box::new(match &**h {
                    Expr::Sym(_) => (**h).clone(),
                    other => self.map_solution(other, p, funs),
                }),
                a.iter().map(|x| self.map_solution(x, p, funs)).collect(),
            ),
            _ => e.clone(),
        }
    }

    /// Run the action of event `idx` at time `t` and state `y`; the new state and what to do.
    fn run_event_action(
        &mut self,
        p: &Problem,
        idx: usize,
        t: f64,
        y: &[f64],
        rhs: &mut Rhs<'_>,
    ) -> Res<(Vec<f64>, Outcome)> {
        let Some(ev) = p.events.get(idx) else {
            return Ok((y.to_vec(), Outcome::Continue));
        };
        let h = rhs
            .solve_h(t, y)
            .ok_or_else(|| Error::msg("NDSolve: cannot evaluate the state at the event"))?;
        let mut state = y.to_vec();
        let mut outcome = Outcome::Continue;
        // The values of y, y', ... at the event, by symbol.
        let mut values: Vec<(String, f64)> = Vec::new();
        {
            let vars = rhs.bindings(t, y, &h);
            for (n, v) in vars {
                values.push((n.to_string(), v));
            }
        }
        let substituted = substitute_state(&ev.action, p, &values, t);
        let result = self.eval(&substituted)?;
        let mut results = Vec::new();
        flatten_list(&result, &mut results);
        for r in results {
            match &r {
                Expr::Str(s) if s == "StopIntegration" => outcome = Outcome::Stop,
                Expr::Str(_) => {}
                _ if r.is_head_n("Rule", 2) || r.is_head_n("RuleDelayed", 2) => {
                    let lhs = &r.args()[0];
                    let Some((name, k, _)) = func_app(lhs) else {
                        continue;
                    };
                    let Some(u) = p.unknown(name) else {
                        continue;
                    };
                    let un = &p.unknowns[u];
                    if k >= un.order {
                        return Err(Error::msg(
                            "NDSolve: an event can only reset the state, not its highest derivative",
                        ));
                    }
                    let Some(v) = self.num_arg(&r.args()[1])? else {
                        return Err(Error::msg(
                            "NDSolve: the reset value of an event is not a real number",
                        ));
                    };
                    state[un.offset + k] = v;
                }
                _ => {}
            }
        }
        // Whatever the action did, the next derivative must be solved afresh.
        rhs.h = h;
        Ok((state, outcome))
    }
}

/// Put the numeric time and state into an event action. The left-hand side of a rule that
/// names a state function is kept, since it says which variable is reset.
fn substitute_state(e: &Expr, p: &Problem, values: &[(String, f64)], t: f64) -> Expr {
    if let Some((name, k, arg)) = func_app(e) {
        if let Some(u) = p.unknown(name) {
            if arg.as_sym() == Some(p.t.as_str()) {
                if let Some(sym) = p.unknowns[u].syms.get(k) {
                    if let Some((_, v)) = values.iter().find(|(n, _)| n == sym) {
                        return Expr::Real(*v);
                    }
                }
            }
        }
    }
    match e {
        Expr::Sym(s) if *s == p.t => Expr::Real(t),
        Expr::App(h, a) => {
            let keep_lhs = (e.is_head_n("Rule", 2) || e.is_head_n("RuleDelayed", 2))
                && func_app(&a[0]).is_some_and(|(n, _, _)| p.unknown(n).is_some());
            let args: Vec<Expr> = a
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    if keep_lhs && i == 0 {
                        x.clone()
                    } else {
                        substitute_state(x, p, values, t)
                    }
                })
                .collect();
            let head = match &**h {
                Expr::Sym(_) => (**h).clone(),
                other => substitute_state(other, p, values, t),
            };
            Expr::App(Box::new(head), args)
        }
        _ => e.clone(),
    }
}
