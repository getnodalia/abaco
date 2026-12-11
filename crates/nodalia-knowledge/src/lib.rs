// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]
//! A small, versioned library of engineering formulas shared by the Nodalia apps.
//!
//! Each [`Formula`] has a stable id, the expression in text, its variables with SI units, its
//! sources, the assumptions it needs, the domain where it is valid, a deterministic
//! implementation and reference examples. [`Library::check`] verifies that the catalogue is
//! consistent (units parse and are coherent SI, examples sit inside their domain and reproduce
//! their expected values), and [`Library::eval`] refuses inputs outside the domain instead of
//! returning a plausible wrong number. Evaluation can record a step in a
//! [`nodalia_trace::Trace`], so an explanation always names the formula that produced a value.
//!
//! The library is deliberately a list of focused modules ([`catalogue`]), not one monolith:
//! an engine depends on this crate only for the formulas it uses.
//!
//! Ids never change meaning. A change of result or domain bumps the formula's `revision` and
//! keeps the old one reachable through [`Library::get_revision`] when it is superseded.

pub mod catalogue;

use nodalia_trace::{Provenance, Quantity, Step, Trace};
use nodalia_units::Unit;

/// Version of the library crate (recorded with results).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A variable of a formula, in coherent SI.
#[derive(Clone, Copy, Debug)]
pub struct Variable {
    /// Symbol used in the expression.
    pub symbol: &'static str,
    /// Name.
    pub name: &'static str,
    /// Coherent SI unit expression, `""` for dimensionless.
    pub unit: &'static str,
    /// Smallest valid value (inclusive), `f64::NEG_INFINITY` when unbounded.
    pub min: f64,
    /// Largest valid value (inclusive), `f64::INFINITY` when unbounded.
    pub max: f64,
    /// Whether the lower bound itself is excluded (a divisor that must be > 0).
    pub exclusive_min: bool,
}

/// Where a formula comes from.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    /// Citation (author, title, edition, section or standard number).
    pub citation: &'static str,
}

/// A reference example: inputs in the formula's variable order and the expected output.
#[derive(Clone, Copy, Debug)]
pub struct Example {
    /// What the example represents and where its expected value comes from.
    pub label: &'static str,
    /// Inputs in SI.
    pub inputs: &'static [f64],
    /// Expected output in SI.
    pub expected: f64,
    /// Relative tolerance the expected value is quoted to.
    pub rel_tol: f64,
}

/// A check over several inputs; returns the reason when the combination is invalid.
pub type DomainCheck = fn(&[f64]) -> Option<&'static str>;

/// One formula.
#[derive(Clone, Copy, Debug)]
pub struct Formula {
    /// Stable id, `discipline.topic.name`.
    pub id: &'static str,
    /// Revision of this formula's result and domain.
    pub revision: u32,
    /// Title.
    pub title: &'static str,
    /// Expression as text.
    pub expression: &'static str,
    /// How the relation was obtained.
    pub provenance: Provenance,
    /// Inputs.
    pub inputs: &'static [Variable],
    /// Output symbol.
    pub output_symbol: &'static str,
    /// Output unit (coherent SI).
    pub output_unit: &'static str,
    /// Sources.
    pub sources: &'static [Source],
    /// Hypotheses the relation rests on.
    pub assumptions: &'static [&'static str],
    /// Uncertainty or accuracy statement (required for non-analytic formulas).
    pub accuracy: &'static str,
    /// Deterministic implementation. Called only with inputs inside the domain.
    pub eval: fn(&[f64]) -> f64,
    /// Reference examples.
    pub examples: &'static [Example],
    /// Extra validity condition over several inputs, returning a message when violated.
    pub extra_domain: Option<DomainCheck>,
}

/// Errors from the library.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum KnowledgeError {
    /// Unknown formula id.
    #[error("no formula with id `{0}`")]
    Unknown(String),
    /// Wrong number of inputs.
    #[error("`{id}` takes {expected} inputs, got {got}")]
    Arity {
        /// Formula id.
        id: String,
        /// Expected count.
        expected: usize,
        /// Given count.
        got: usize,
    },
    /// An input is outside the validity domain.
    #[error("`{id}`: {symbol} = {value} is outside its valid range ({range})")]
    OutOfDomain {
        /// Formula id.
        id: String,
        /// Variable symbol.
        symbol: String,
        /// Value given.
        value: f64,
        /// Valid range text.
        range: String,
    },
    /// A combination of inputs is invalid.
    #[error("`{id}`: {reason}")]
    Combination {
        /// Formula id.
        id: String,
        /// Why.
        reason: String,
    },
    /// The result is not a finite number.
    #[error("`{0}` produced a non-finite result")]
    NotFinite(String),
    /// The catalogue is inconsistent.
    #[error("catalogue check failed: {0}")]
    Catalogue(String),
    /// Recording into the trace failed.
    #[error("trace: {0}")]
    Trace(String),
}

/// A set of formulas.
pub struct Library {
    formulas: Vec<&'static Formula>,
}

impl Library {
    /// The standard catalogue shipped with this crate.
    pub fn standard() -> Library {
        Library {
            formulas: catalogue::all(),
        }
    }

    /// A library of chosen formulas (for tests and for institutions' own catalogues).
    pub fn from(formulas: Vec<&'static Formula>) -> Library {
        Library { formulas }
    }

    /// All formulas.
    pub fn all(&self) -> &[&'static Formula] {
        &self.formulas
    }

    /// The newest revision of a formula.
    pub fn get(&self, id: &str) -> Option<&'static Formula> {
        self.formulas
            .iter()
            .copied()
            .filter(|f| f.id == id)
            .max_by_key(|f| f.revision)
    }

    /// A specific revision.
    pub fn get_revision(&self, id: &str, revision: u32) -> Option<&'static Formula> {
        self.formulas
            .iter()
            .copied()
            .find(|f| f.id == id && f.revision == revision)
    }

    /// Evaluate a formula on SI inputs, refusing anything outside its domain.
    pub fn eval(&self, id: &str, inputs: &[f64]) -> Result<f64, KnowledgeError> {
        let f = self
            .get(id)
            .ok_or_else(|| KnowledgeError::Unknown(id.to_string()))?;
        f.apply(inputs)
    }

    /// Evaluate and record the step (formula id, revision, inputs, output, assumptions) in a trace.
    pub fn eval_traced(
        &self,
        trace: &mut Trace,
        step_id: &str,
        id: &str,
        inputs: &[f64],
    ) -> Result<f64, KnowledgeError> {
        let f = self
            .get(id)
            .ok_or_else(|| KnowledgeError::Unknown(id.to_string()))?;
        let out = f.apply(inputs)?;
        let mut step = Step::new(step_id, f.provenance, f.title)
            .formula(&format!("{}@{}", f.id, f.revision))
            .output(f.output_symbol, Quantity::new(out, f.output_unit));
        for (v, x) in f.inputs.iter().zip(inputs) {
            step = step.input(v.symbol, Quantity::new(*x, v.unit));
        }
        for a in f.assumptions {
            if !trace.assumptions.iter().any(|t| t == a) {
                trace.assumptions.push((*a).to_string());
            }
        }
        trace
            .record(step)
            .map_err(|e| KnowledgeError::Trace(e.to_string()))?;
        Ok(out)
    }

    /// Verify the whole catalogue: ids, units, sources, domains and every reference example.
    pub fn check(&self) -> Result<(), KnowledgeError> {
        let bad = |m: String| Err(KnowledgeError::Catalogue(m));
        for (i, f) in self.formulas.iter().enumerate() {
            if self.formulas[..i]
                .iter()
                .any(|g| g.id == f.id && g.revision == f.revision)
            {
                return bad(format!("duplicate id/revision {}@{}", f.id, f.revision));
            }
            if !valid_id(f.id) {
                return bad(format!(
                    "`{}` is not a valid id (discipline.topic.name, lowercase)",
                    f.id
                ));
            }
            if f.revision == 0
                || f.sources.is_empty()
                || f.examples.is_empty()
                || f.assumptions.is_empty()
            {
                return bad(format!(
                    "`{}` needs revision >= 1, a source, an assumption and an example",
                    f.id
                ));
            }
            if f.provenance != Provenance::Analytic && f.accuracy.is_empty() {
                return bad(format!(
                    "`{}` is not analytic and must state its accuracy",
                    f.id
                ));
            }
            for u in f.inputs.iter().map(|v| v.unit).chain([f.output_unit]) {
                let unit = Unit::parse(if u.is_empty() { "1" } else { u }).map_err(|e| {
                    KnowledgeError::Catalogue(format!("`{}`: unit `{u}`: {e}", f.id))
                })?;
                if (unit.scale() - 1.0).abs() > 1e-12 {
                    return bad(format!("`{}`: unit `{u}` is not coherent SI", f.id));
                }
            }
            for ex in f.examples {
                let got = f.apply(ex.inputs).map_err(|e| {
                    KnowledgeError::Catalogue(format!(
                        "`{}` example `{}` is outside its own domain: {e}",
                        f.id, ex.label
                    ))
                })?;
                let err = (got - ex.expected).abs() / ex.expected.abs().max(f64::MIN_POSITIVE);
                if err > ex.rel_tol {
                    return bad(format!(
                        "`{}` example `{}`: got {got}, expected {} (relative error {err:e} > {:e})",
                        f.id, ex.label, ex.expected, ex.rel_tol
                    ));
                }
            }
        }
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    parts.len() >= 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
}

impl Formula {
    /// Evaluate on SI inputs with domain checking.
    pub fn apply(&self, inputs: &[f64]) -> Result<f64, KnowledgeError> {
        if inputs.len() != self.inputs.len() {
            return Err(KnowledgeError::Arity {
                id: self.id.into(),
                expected: self.inputs.len(),
                got: inputs.len(),
            });
        }
        for (v, &x) in self.inputs.iter().zip(inputs) {
            let low_ok = if v.exclusive_min {
                x > v.min
            } else {
                x >= v.min
            };
            if !x.is_finite() || !low_ok || x > v.max {
                let lo = if v.exclusive_min { "(" } else { "[" };
                return Err(KnowledgeError::OutOfDomain {
                    id: self.id.into(),
                    symbol: v.symbol.into(),
                    value: x,
                    range: format!("{lo}{}, {}]", v.min, v.max),
                });
            }
        }
        if let Some(check) = self.extra_domain {
            if let Some(reason) = check(inputs) {
                return Err(KnowledgeError::Combination {
                    id: self.id.into(),
                    reason: reason.into(),
                });
            }
        }
        let out = (self.eval)(inputs);
        if out.is_finite() {
            Ok(out)
        } else {
            Err(KnowledgeError::NotFinite(self.id.into()))
        }
    }
}

/// Shorthand for an unbounded variable.
pub(crate) const fn var(symbol: &'static str, name: &'static str, unit: &'static str) -> Variable {
    Variable {
        symbol,
        name,
        unit,
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        exclusive_min: false,
    }
}

/// Shorthand for a strictly positive variable.
pub(crate) const fn pos(symbol: &'static str, name: &'static str, unit: &'static str) -> Variable {
    Variable {
        symbol,
        name,
        unit,
        min: 0.0,
        max: f64::INFINITY,
        exclusive_min: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_catalogue_is_consistent_and_reproduces_its_examples() {
        Library::standard().check().unwrap();
    }

    #[test]
    fn domain_violations_are_errors_not_numbers() {
        let lib = Library::standard();
        assert!(matches!(
            lib.eval("fluids.reynolds.number", &[1000.0, 1.0, 0.1, 0.0]),
            Err(KnowledgeError::OutOfDomain { .. })
        ));
        assert!(matches!(
            lib.eval("fluids.reynolds.number", &[1000.0, f64::NAN, 0.1, 1e-3]),
            Err(KnowledgeError::OutOfDomain { .. })
        ));
        assert!(matches!(
            lib.eval("fluids.reynolds.number", &[1.0]),
            Err(KnowledgeError::Arity { .. })
        ));
        assert!(matches!(
            lib.eval("nope.nope.nope", &[]),
            Err(KnowledgeError::Unknown(_))
        ));
        // ISA troposphere formula is only valid up to 11 km
        assert!(lib
            .eval("atmosphere.isa.pressure_troposphere", &[12_000.0])
            .is_err());
    }

    #[test]
    fn traced_evaluation_names_formula_and_revision() {
        let lib = Library::standard();
        let mut t = Trace::new("test", "0");
        let q = lib
            .eval_traced(
                &mut t,
                "s1",
                "fluids.bernoulli.dynamic_pressure",
                &[1.225, 100.0],
            )
            .unwrap();
        assert!((q - 6125.0).abs() < 1e-9);
        let s = &t.steps()[0];
        assert_eq!(
            s.formula.as_deref(),
            Some("fluids.bernoulli.dynamic_pressure@1")
        );
        assert_eq!(s.provenance, Provenance::Analytic);
        assert!(!t.assumptions.is_empty());
        // a failed evaluation records nothing
        assert!(lib
            .eval_traced(
                &mut t,
                "s2",
                "fluids.bernoulli.dynamic_pressure",
                &[-1.0, 1.0]
            )
            .is_err());
        assert_eq!(t.steps().len(), 1);
    }

    #[test]
    fn hohmann_is_symmetric_and_zero_for_equal_radii() {
        let lib = Library::standard();
        let mu = 3.986004418e14;
        let a = lib
            .eval("orbital.hohmann.delta_v_total", &[mu, 7.0e6, 4.2e7])
            .unwrap();
        let b = lib
            .eval("orbital.hohmann.delta_v_total", &[mu, 4.2e7, 7.0e6])
            .unwrap();
        assert!((a - b).abs() / a < 1e-12);
        let z = lib
            .eval("orbital.hohmann.delta_v_total", &[mu, 7.0e6, 7.0e6])
            .unwrap();
        assert!(z.abs() < 1e-9);
    }

    #[test]
    fn a_broken_catalogue_is_detected() {
        static BAD: Formula = Formula {
            id: "Bad.Id",
            revision: 1,
            title: "bad",
            expression: "y = x",
            provenance: Provenance::Analytic,
            inputs: &[var("x", "x", "")],
            output_symbol: "y",
            output_unit: "",
            sources: &[Source { citation: "n/a" }],
            assumptions: &["none"],
            accuracy: "",
            eval: |i| i[0],
            examples: &[Example {
                label: "e",
                inputs: &[1.0],
                expected: 1.0,
                rel_tol: 1e-12,
            }],
            extra_domain: None,
        };
        assert!(Library::from(vec![&BAD]).check().is_err());
        static WRONG: Formula = Formula {
            id: "a.b.c",
            examples: &[Example {
                label: "e",
                inputs: &[1.0],
                expected: 2.0,
                rel_tol: 1e-9,
            }],
            ..BAD
        };
        assert!(Library::from(vec![&WRONG]).check().is_err());
        static NONCOHERENT: Formula = Formula {
            id: "a.b.c",
            output_unit: "km",
            ..BAD
        };
        assert!(Library::from(vec![&NONCOHERENT]).check().is_err());
    }
}
