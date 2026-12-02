// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Manipulate[body, {u, lo, hi}, ...]`: an expression that is re-evaluated as its controls
//! move.
//!
//! The kernel keeps the expression held. [`Kernel::manipulate_controls`] reads the control
//! specifications (their bounds are evaluated, so `{t, 0, tint}` follows `tint`), and
//! [`Kernel::manipulate_eval`] runs the body once for a set of control values. What draws the
//! controls and calls this on every change is the window; the kernel only knows how to answer.
//!
//! Supported controls: `{u, lo, hi}`, `{u, lo, hi, step}`, `{{u, init}, lo, hi, ...}`,
//! `{{u, init, "label"}, ...}`, a list of choices `{u, {a, b, c}}`, and the trailing options
//! `Slider`, `Animator`, `Trigger` (a slider with a play button) and `AnimationRate -> r`.

use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

/// Most controls one `Manipulate` may have.
const MAX_CONTROLS: usize = 16;

/// What a control picks.
#[derive(Clone, Debug, PartialEq)]
pub enum ControlKind {
    /// A number between `lo` and `hi`, in steps of `step` when there is one.
    Range { lo: f64, hi: f64, step: Option<f64> },
    /// One of a list: the text shown and the value it stands for.
    Choice(Vec<(String, Expr)>),
}

/// One control of a `Manipulate`.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    /// The variable it sets.
    pub name: String,
    /// What the window shows beside it (the variable's name unless one was given).
    pub label: String,
    pub kind: ControlKind,
    /// The starting value (the index, for a choice).
    pub init: f64,
    /// The variable is an integer (`{i, 1, 17, 1}`), not a real.
    pub integer: bool,
    /// The control has a play button (`Trigger`, `Animator`).
    pub animate: bool,
    /// Play speed, in the control's units per second (`AnimationRate`).
    pub rate: f64,
}

impl Control {
    /// The expression the variable takes for the control position `v`.
    pub fn value_expr(&self, v: f64) -> Expr {
        match &self.kind {
            ControlKind::Choice(items) => {
                let last = items.len().saturating_sub(1);
                let i = if v.is_finite() && v > 0.0 {
                    (v.round() as usize).min(last)
                } else {
                    0
                };
                items.get(i).map_or_else(Expr::null, |c| c.1.clone())
            }
            ControlKind::Range { lo, hi, .. } => {
                let v = if v.is_finite() {
                    v.clamp(*lo, *hi)
                } else {
                    *lo
                };
                if self.integer {
                    Expr::int(v.round() as i64)
                } else {
                    Expr::Real(v)
                }
            }
        }
    }
}

impl Kernel {
    /// The controls of a `Manipulate[...]` expression; `None` when it is not one or a
    /// specification is not understood.
    pub fn manipulate_controls(&mut self, e: &Expr) -> Res<Option<Vec<Control>>> {
        if !e.is_head("Manipulate") {
            return Ok(None);
        }
        let mut controls = Vec::new();
        for spec in e.args().iter().skip(1) {
            if !spec.is_list() {
                continue;
            }
            if controls.len() >= MAX_CONTROLS {
                return Ok(None);
            }
            match self.control(spec)? {
                Some(c) => controls.push(c),
                None => return Ok(None),
            }
        }
        Ok(Some(controls))
    }

    fn control(&mut self, spec: &Expr) -> Res<Option<Control>> {
        let parts = spec.args();
        let Some(var) = parts.first() else {
            return Ok(None);
        };
        // `u`, `{u, init}` or `{u, init, label}`.
        let (name, init, label) = match var.as_sym() {
            Some(n) => (n.to_string(), None, n.to_string()),
            None if var.is_list() => {
                let v = var.args();
                let Some(n) = v.first().and_then(Expr::as_sym) else {
                    return Ok(None);
                };
                let label = v.get(2).map_or_else(
                    || n.to_string(),
                    |l| match l {
                        Expr::Str(s) => s.clone(),
                        other => other.display(),
                    },
                );
                (n.to_string(), v.get(1).cloned(), label)
            }
            None => return Ok(None),
        };
        let mut animate = false;
        let mut rate = 1.0;
        let mut rest: Vec<&Expr> = Vec::new();
        for p in &parts[1..] {
            match (p.as_sym(), p.is_head("Rule")) {
                (Some("Trigger" | "Animator"), _) => animate = true,
                (Some("Slider" | "Setter" | "Checkbox" | "Manipulator" | "Automatic"), _) => {}
                (_, true) => {
                    if p.args().first().and_then(Expr::as_sym) == Some("AnimationRate") {
                        if let Some(r) = self.number(&p.args()[1])?.filter(|r| *r > 0.0) {
                            rate = r;
                        }
                    }
                }
                _ => rest.push(p),
            }
        }
        // A list of choices.
        if let [choices] = rest.as_slice() {
            if choices.is_list() && !choices.args().is_empty() {
                let items: Vec<(String, Expr)> = choices
                    .args()
                    .iter()
                    .take(256)
                    .map(|c| (c.display(), c.clone()))
                    .collect();
                let start = match &init {
                    Some(i) => {
                        let i = self.eval(i)?;
                        items.iter().position(|c| c.1 == i).unwrap_or(0)
                    }
                    None => 0,
                };
                return Ok(Some(Control {
                    name,
                    label,
                    kind: ControlKind::Choice(items),
                    init: start as f64,
                    integer: false,
                    animate: false,
                    rate,
                }));
            }
        }
        // A range: `lo, hi` or `lo, hi, step`.
        if rest.len() < 2 || rest.len() > 3 {
            return Ok(None);
        }
        let mut vals = Vec::new();
        let mut exact = true;
        for r in &rest {
            let v = self.eval(r)?;
            exact &= v.as_i64().is_some();
            match self.number(&v)? {
                Some(x) => vals.push(x),
                None => return Ok(None),
            }
        }
        let (lo, hi) = (vals[0], vals[1]);
        let step = vals.get(2).copied().filter(|s| *s > 0.0);
        if hi.partial_cmp(&lo) != Some(std::cmp::Ordering::Greater) {
            return Ok(None);
        }
        let start = match &init {
            Some(i) => {
                let i = self.eval(i)?;
                exact &= i.as_i64().is_some();
                self.number(&i)?.unwrap_or(lo)
            }
            None => lo,
        };
        Ok(Some(Control {
            name,
            label,
            kind: ControlKind::Range { lo, hi, step },
            init: start.clamp(lo, hi),
            integer: exact && step.is_some(),
            animate,
            rate,
        }))
    }

    fn number(&mut self, e: &Expr) -> Res<Option<f64>> {
        let v = self.eval(e)?;
        let v = self.eval(&Expr::app("N", vec![v]))?;
        Ok(v.as_f64().filter(|x| x.is_finite()))
    }

    /// Run the body of `manipulate` with each control set to the matching entry of `values`.
    pub fn manipulate_eval(
        &mut self,
        manipulate: &Expr,
        controls: &[Control],
        values: &[f64],
    ) -> Res<Expr> {
        let mut body = manipulate
            .args()
            .first()
            .cloned()
            .unwrap_or_else(Expr::null);
        for (c, v) in controls.iter().zip(values) {
            body = body.subst(&c.name, &c.value_expr(*v));
        }
        self.eval(&body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(k: &mut Kernel, src: &str) -> Vec<Control> {
        let e = k.eval_str(src).expect("parses");
        k.manipulate_controls(&e).expect("reads").expect("controls")
    }

    #[test]
    fn a_range_with_integer_bounds_gives_integers() {
        let mut k = Kernel::new();
        let c = controls(
            &mut k,
            "Manipulate[i^2, {{i, 5, \"Amplitud\"}, 1, 17, 1, Slider}]",
        );
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].label, "Amplitud");
        assert_eq!(c[0].init, 5.0);
        assert!(c[0].integer);
        assert_eq!(c[0].value_expr(7.0), Expr::int(7));
        let m = k
            .eval_str("Manipulate[i^2, {i, 1, 17, 1}]")
            .expect("parses");
        assert_eq!(
            k.manipulate_eval(&m, &c, &[7.0]).expect("runs"),
            Expr::int(49)
        );
    }

    #[test]
    fn bounds_follow_the_definitions_and_trigger_animates() {
        let mut k = Kernel::new();
        k.eval_str("tint = 10").expect("sets");
        let c = controls(
            &mut k,
            "Manipulate[t, {{t, 0, \"\"}, 0, tint, AnimationRate -> 2, Trigger}]",
        );
        assert!(c[0].animate);
        assert_eq!(c[0].rate, 2.0);
        assert!(!c[0].integer);
        assert_eq!(
            c[0].kind,
            ControlKind::Range {
                lo: 0.0,
                hi: 10.0,
                step: None
            }
        );
    }

    #[test]
    fn choices_pick_by_index() {
        let mut k = Kernel::new();
        let m = k
            .eval_str("Manipulate[f[n], {n, {a, b, c}}]")
            .expect("parses");
        let c = k.manipulate_controls(&m).expect("reads").expect("controls");
        assert_eq!(c[0].init, 0.0);
        let v = k.manipulate_eval(&m, &c, &[2.0]).expect("runs");
        assert_eq!(v.display(), "f[c]");
    }

    #[test]
    fn a_bad_specification_is_not_a_manipulate() {
        let mut k = Kernel::new();
        let m = k.eval_str("Manipulate[x, {x, 3, 1}]").expect("parses");
        assert_eq!(k.manipulate_controls(&m).expect("reads"), None);
        let m = k.eval_str("Plot[x, {x, 0, 1}]").expect("parses");
        assert_eq!(k.manipulate_controls(&m).expect("reads"), None);
    }
}
