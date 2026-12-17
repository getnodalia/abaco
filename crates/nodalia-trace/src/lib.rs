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
//! The calculation trace contract shared by the Nodalia engineering apps.
//!
//! An engine **records** what it computed; a UI, a report or an assistant only **reads** the
//! trace. Nothing in this crate generates steps, so an explanation can never contain an
//! intermediate result the engine did not calculate. Every step carries its [`Provenance`]
//! (analytic, numerical, empirical, experimental or AI-assisted) and the recorder refuses an
//! AI-assisted step that claims a numeric result.
//!
//! ```
//! use nodalia_trace::{Provenance, Quantity, Step, Trace};
//! let mut t = Trace::new("abaco", "0.22.0");
//! t.record(Step::new("s1", Provenance::Analytic, "Dynamic pressure")
//!     .formula("fluids.bernoulli.dynamic_pressure")
//!     .input("rho", Quantity::new(1.225, "kg/m^3"))
//!     .input("V", Quantity::new(100.0, "m/s"))
//!     .output("q", Quantity::new(6125.0, "Pa")))?;
//! assert_eq!(t.steps().len(), 1);
//! # Ok::<(), nodalia_trace::TraceError>(())
//! ```

use serde::{Deserialize, Serialize};

/// This crate's version, recorded with every trace so a report can name the contract it used.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Version of the serialised trace format.
pub const FORMAT_VERSION: u32 = 1;
/// Most steps one trace keeps. Further steps are counted in `dropped_steps`, never lost silently.
pub const MAX_STEPS: usize = 10_000;
/// Longest text field accepted, in bytes.
pub const MAX_TEXT: usize = 4096;

/// How a result was obtained. The five kinds are never merged into one another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// Closed-form development from stated assumptions.
    Analytic,
    /// Solved numerically (iteration, discretisation, quadrature).
    Numerical,
    /// Empirical correlation or fitted approximation, valid only in its stated range.
    Empirical,
    /// Measured or tabulated experimental data.
    Experimental,
    /// Interpretation produced by an AI assistant. Never a numeric engine result.
    AiAssisted,
}

/// A number with its unit expression (coherent SI unless the step says otherwise).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quantity {
    /// The value.
    pub value: f64,
    /// Unit expression, `""` for dimensionless.
    pub unit: String,
}

impl Quantity {
    /// A quantity from a value and a unit expression.
    pub fn new(value: f64, unit: &str) -> Self {
        Quantity {
            value,
            unit: unit.to_string(),
        }
    }
}

/// One thing the engine did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// Unique id inside the trace.
    pub id: String,
    /// How the result was obtained.
    pub provenance: Provenance,
    /// Human label.
    pub label: String,
    /// Stable formula id from the knowledge library, when one was used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// Numerical method name (`newton-raphson`, `rk45`, `lu`), when one was used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Inputs by symbol.
    #[serde(default)]
    pub inputs: Vec<(String, Quantity)>,
    /// Outputs by symbol. Empty for AI-assisted steps.
    #[serde(default)]
    pub outputs: Vec<(String, Quantity)>,
    /// Free notes (hypotheses applied, range checks).
    #[serde(default)]
    pub notes: Vec<String>,
}

impl Step {
    /// Start a step.
    pub fn new(id: &str, provenance: Provenance, label: &str) -> Self {
        Step {
            id: id.to_string(),
            provenance,
            label: label.to_string(),
            formula: None,
            method: None,
            inputs: Vec::new(),
            outputs: Vec::new(),
            notes: Vec::new(),
        }
    }
    /// Name the knowledge-library formula used.
    pub fn formula(mut self, id: &str) -> Self {
        self.formula = Some(id.to_string());
        self
    }
    /// Name the numerical method used.
    pub fn method(mut self, name: &str) -> Self {
        self.method = Some(name.to_string());
        self
    }
    /// Add an input.
    pub fn input(mut self, symbol: &str, q: Quantity) -> Self {
        self.inputs.push((symbol.to_string(), q));
        self
    }
    /// Add an output.
    pub fn output(mut self, symbol: &str, q: Quantity) -> Self {
        self.outputs.push((symbol.to_string(), q));
        self
    }
    /// Add a note.
    pub fn note(mut self, text: &str) -> Self {
        self.notes.push(text.to_string());
        self
    }
}

/// How an iterative method ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Convergence {
    /// Id of the step this belongs to.
    pub step: String,
    /// Criterion in words (`‖r‖₂ / ‖b‖₂ < tol`).
    pub criterion: String,
    /// Tolerance asked for.
    pub tolerance: f64,
    /// Value reached at the end.
    pub achieved: f64,
    /// Iterations used.
    pub iterations: u64,
    /// Whether the criterion was met.
    pub converged: bool,
    /// Residual history, possibly decimated (see `history_stride`).
    #[serde(default)]
    pub history: Vec<f64>,
    /// Every n-th iteration is in `history` (1 = all).
    #[serde(default = "one")]
    pub history_stride: u64,
}

fn one() -> u64 {
    1
}

/// Severity of a warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Worth knowing.
    Info,
    /// The result may be wrong or outside the model's range.
    Warning,
    /// The result must be verified before use.
    MustVerify,
}

/// A warning the engine raised.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    /// Severity.
    pub severity: Severity,
    /// What happened.
    pub message: String,
}

/// Errors from recording.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum TraceError {
    /// A step id was used twice.
    #[error("step id `{0}` is already in the trace")]
    DuplicateStep(String),
    /// A value was NaN or infinite.
    #[error("step `{step}`: `{symbol}` is not a finite number")]
    NotFinite {
        /// Step id.
        step: String,
        /// Symbol of the offending value.
        symbol: String,
    },
    /// An AI-assisted step tried to carry numeric outputs.
    #[error("step `{0}` is AI-assisted and cannot carry numeric outputs: an interpretation is not an engine result")]
    AiWithOutputs(String),
    /// A text field is too long.
    #[error("a text field of step `{0}` exceeds {MAX_TEXT} bytes")]
    TextTooLong(String),
    /// A convergence record names a step that is not in the trace.
    #[error("convergence refers to unknown step `{0}`")]
    UnknownStep(String),
    /// A step id was empty.
    #[error("step ids cannot be empty")]
    EmptyId,
}

/// The recorded account of one calculation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    /// Trace format version.
    pub format: u32,
    /// Engine that produced it (`abaco`, `vortia-fem`).
    pub engine: String,
    /// Engine version.
    pub engine_version: String,
    steps: Vec<Step>,
    /// Hypotheses the model rests on.
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// Boundary conditions, loads and other conditions that took part.
    #[serde(default)]
    pub conditions: Vec<String>,
    /// Convergence records of iterative steps.
    #[serde(default)]
    pub convergence: Vec<Convergence>,
    /// Warnings.
    #[serde(default)]
    pub warnings: Vec<Warning>,
    /// Known limits of the model.
    #[serde(default)]
    pub limitations: Vec<String>,
    /// Checks the user should still make.
    #[serde(default)]
    pub verify: Vec<String>,
    /// Steps that did not fit under [`MAX_STEPS`].
    #[serde(default)]
    pub dropped_steps: u64,
}

impl Trace {
    /// An empty trace for an engine.
    pub fn new(engine: &str, engine_version: &str) -> Self {
        Trace {
            format: FORMAT_VERSION,
            engine: engine.to_string(),
            engine_version: engine_version.to_string(),
            steps: Vec::new(),
            assumptions: Vec::new(),
            conditions: Vec::new(),
            convergence: Vec::new(),
            warnings: Vec::new(),
            limitations: Vec::new(),
            verify: Vec::new(),
            dropped_steps: 0,
        }
    }

    /// The recorded steps, in order.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Record a step after checking it.
    pub fn record(&mut self, step: Step) -> Result<(), TraceError> {
        if step.id.is_empty() {
            return Err(TraceError::EmptyId);
        }
        if self.steps.iter().any(|s| s.id == step.id) {
            return Err(TraceError::DuplicateStep(step.id));
        }
        if step.provenance == Provenance::AiAssisted && !step.outputs.is_empty() {
            return Err(TraceError::AiWithOutputs(step.id));
        }
        let long = |s: &str| s.len() > MAX_TEXT;
        if long(&step.label) || step.notes.iter().any(|n| long(n)) {
            return Err(TraceError::TextTooLong(step.id));
        }
        for (sym, q) in step.inputs.iter().chain(step.outputs.iter()) {
            if !q.value.is_finite() {
                return Err(TraceError::NotFinite {
                    step: step.id,
                    symbol: sym.clone(),
                });
            }
        }
        if self.steps.len() >= MAX_STEPS {
            self.dropped_steps = self.dropped_steps.saturating_add(1);
            return Ok(());
        }
        self.steps.push(step);
        Ok(())
    }

    /// Record how an iterative step ended. The step must already be in the trace.
    pub fn record_convergence(&mut self, c: Convergence) -> Result<(), TraceError> {
        if !self.steps.iter().any(|s| s.id == c.step) {
            return Err(TraceError::UnknownStep(c.step));
        }
        if !c.converged {
            self.warnings.push(Warning {
                severity: Severity::MustVerify,
                message: format!(
                    "step `{}` did not converge: reached {:e} against tolerance {:e} in {} iterations",
                    c.step, c.achieved, c.tolerance, c.iterations
                ),
            });
        }
        self.convergence.push(c);
        Ok(())
    }

    /// Add a warning.
    pub fn warn(&mut self, severity: Severity, message: &str) {
        self.warnings.push(Warning {
            severity,
            message: message.to_string(),
        });
    }

    /// Steps of one provenance, so a UI can show "analytic" and "numerical" apart.
    pub fn by_provenance(&self, p: Provenance) -> impl Iterator<Item = &Step> {
        self.steps.iter().filter(move |s| s.provenance == p)
    }

    /// Whether anything in the trace asks the user to verify before relying on it.
    pub fn needs_verification(&self) -> bool {
        !self.verify.is_empty()
            || self
                .warnings
                .iter()
                .any(|w| w.severity == Severity::MustVerify)
    }

    /// Serialise as JSON.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Read a trace back. A trace written by a newer format is refused, never half-read.
    pub fn from_json(src: &str) -> Result<Trace, String> {
        let t: Trace = serde_json::from_str(src).map_err(|e| e.to_string())?;
        if t.format > FORMAT_VERSION {
            return Err(format!(
                "trace format {} is newer than this reader ({})",
                t.format, FORMAT_VERSION
            ));
        }
        Ok(t)
    }

    /// A plain Markdown rendering for reports. Only recorded data appears in it.
    pub fn to_markdown(&self) -> String {
        let mut o = format!(
            "### Calculation trace ({} {})\n\n",
            self.engine, self.engine_version
        );
        let kinds = [
            (Provenance::Analytic, "analytic"),
            (Provenance::Numerical, "numerical"),
            (Provenance::Empirical, "empirical"),
            (Provenance::Experimental, "experimental"),
            (Provenance::AiAssisted, "AI-assisted interpretation"),
        ];
        for s in &self.steps {
            let tag = kinds
                .iter()
                .find(|(k, _)| *k == s.provenance)
                .map_or("", |(_, n)| *n);
            o.push_str(&format!("- **{}** [{}] {}", s.id, tag, s.label));
            if let Some(f) = &s.formula {
                o.push_str(&format!(" · formula `{f}`"));
            }
            if let Some(m) = &s.method {
                o.push_str(&format!(" · method `{m}`"));
            }
            o.push('\n');
            for (n, q) in &s.inputs {
                o.push_str(&format!("  - in {n} = {} {}\n", q.value, q.unit));
            }
            for (n, q) in &s.outputs {
                o.push_str(&format!("  - out {n} = {} {}\n", q.value, q.unit));
            }
            for note in &s.notes {
                o.push_str(&format!("  - note: {note}\n"));
            }
        }
        for c in &self.convergence {
            o.push_str(&format!(
                "\nConvergence of `{}`: {} (tolerance {:e}, reached {:e}, {} iterations, {})\n",
                c.step,
                c.criterion,
                c.tolerance,
                c.achieved,
                c.iterations,
                if c.converged {
                    "converged"
                } else {
                    "NOT converged"
                }
            ));
        }
        for (title, list) in [
            ("Assumptions", &self.assumptions),
            ("Conditions", &self.conditions),
            ("Limitations", &self.limitations),
            ("To verify", &self.verify),
        ] {
            if !list.is_empty() {
                o.push_str(&format!("\n{title}:\n"));
                for i in list {
                    o.push_str(&format!("- {i}\n"));
                }
            }
        }
        for w in &self.warnings {
            o.push_str(&format!("\nWarning ({:?}): {}\n", w.severity, w.message));
        }
        if self.dropped_steps > 0 {
            o.push_str(&format!(
                "\n{} further steps were not recorded (limit {}).\n",
                self.dropped_steps, MAX_STEPS
            ));
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: &str) -> Step {
        Step::new(id, Provenance::Analytic, "x").output("y", Quantity::new(1.0, "m"))
    }

    #[test]
    fn duplicate_and_empty_ids_are_refused() {
        let mut t = Trace::new("e", "1");
        t.record(step("a")).unwrap();
        assert_eq!(
            t.record(step("a")),
            Err(TraceError::DuplicateStep("a".into()))
        );
        assert_eq!(t.record(step("")), Err(TraceError::EmptyId));
    }

    #[test]
    fn ai_steps_cannot_carry_numbers() {
        let mut t = Trace::new("e", "1");
        let s =
            Step::new("a", Provenance::AiAssisted, "reading").output("y", Quantity::new(1.0, ""));
        assert_eq!(t.record(s), Err(TraceError::AiWithOutputs("a".into())));
        let ok = Step::new("b", Provenance::AiAssisted, "reading").note("the residual flattened");
        assert!(t.record(ok).is_ok());
    }

    #[test]
    fn non_finite_values_are_refused() {
        let mut t = Trace::new("e", "1");
        let s = Step::new("a", Provenance::Numerical, "x").input("n", Quantity::new(f64::NAN, ""));
        assert!(matches!(t.record(s), Err(TraceError::NotFinite { .. })));
    }

    #[test]
    fn step_count_is_bounded_and_counted() {
        let mut t = Trace::new("e", "1");
        for i in 0..MAX_STEPS + 3 {
            t.record(step(&format!("s{i}"))).unwrap();
        }
        assert_eq!(t.steps().len(), MAX_STEPS);
        assert_eq!(t.dropped_steps, 3);
    }

    #[test]
    fn unconverged_step_forces_verification() {
        let mut t = Trace::new("e", "1");
        t.record(Step::new("n", Provenance::Numerical, "newton").method("newton-raphson"))
            .unwrap();
        t.record_convergence(Convergence {
            step: "n".into(),
            criterion: "|f| < tol".into(),
            tolerance: 1e-10,
            achieved: 1e-3,
            iterations: 50,
            converged: false,
            history: vec![1.0, 0.1],
            history_stride: 1,
        })
        .unwrap();
        assert!(t.needs_verification());
        assert!(t.to_markdown().contains("NOT converged"));
        assert_eq!(
            t.record_convergence(Convergence {
                step: "zz".into(),
                criterion: String::new(),
                tolerance: 0.0,
                achieved: 0.0,
                iterations: 0,
                converged: true,
                history: vec![],
                history_stride: 1
            }),
            Err(TraceError::UnknownStep("zz".into()))
        );
    }

    #[test]
    fn json_round_trip_and_newer_format_refused() {
        let mut t = Trace::new("e", "1");
        t.record(step("a").formula("f.id")).unwrap();
        t.assumptions.push("small deflections".into());
        let back = Trace::from_json(&t.to_json().unwrap()).unwrap();
        assert_eq!(back, t);
        let newer = t
            .to_json()
            .unwrap()
            .replace("\"format\": 1", "\"format\": 99");
        assert!(Trace::from_json(&newer).is_err());
        assert!(Trace::from_json("{not json").is_err());
    }

    #[test]
    fn markdown_separates_provenance() {
        let mut t = Trace::new("e", "1");
        t.record(step("a")).unwrap();
        t.record(Step::new("b", Provenance::Empirical, "Dittus-Boelter"))
            .unwrap();
        let md = t.to_markdown();
        assert!(md.contains("[analytic]") && md.contains("[empirical]"));
        assert_eq!(t.by_provenance(Provenance::Empirical).count(), 1);
    }

    #[test]
    fn markdown_keeps_the_notes_of_a_step() {
        let mut t = Trace::new("e", "1");
        t.record(step("a").note("seed 4, 1000 trials")).unwrap();
        assert!(t.to_markdown().contains("note: seed 4, 1000 trials"));
    }
}
