// SPDX-License-Identifier: MIT OR Apache-2.0
//! A function of a script, called again and again with numeric signals: what a MATLAB Function
//! block needs. The first function in the source is the one called; the others it defines are
//! helpers it may use.

use crate::ast::StmtKind;
use crate::error::{err, Result};
use crate::interp::{Interp, Limits};
use crate::parser::parse;
use crate::value::{Arr, Value};

/// A function ready to be called with signals.
pub struct ScriptFunction {
    interp: Interp,
    name: String,
    n_in: usize,
    n_out: usize,
    in_names: Vec<String>,
    out_names: Vec<String>,
}

impl ScriptFunction {
    /// Parses `src` and takes its first function as the one to call. Each call may take up to
    /// `max_steps` evaluation steps; the function cannot touch files.
    pub fn new(src: &str, max_steps: u64) -> Result<ScriptFunction> {
        let program = parse(src)?;
        let Some(first) = program.stmts.iter().find_map(|s| match &s.kind {
            StmtKind::Func(f) => Some(f.clone()),
            _ => None,
        }) else {
            return err("Abaco:syntax", "the source defines no function");
        };
        if first.params.iter().any(|p| p == "varargin")
            || first.outputs.iter().any(|p| p == "varargout")
        {
            return err(
                "Abaco:syntax",
                "a function with varargin or varargout has no fixed ports",
            );
        }
        let mut interp = Interp::with_limits(Limits {
            max_steps,
            files: false,
            ..Limits::default()
        });
        interp.define_functions(src)?;
        Ok(ScriptFunction {
            interp,
            name: first.name.clone(),
            n_in: first.params.len(),
            n_out: first.outputs.len(),
            in_names: first.params.clone(),
            out_names: first.outputs.clone(),
        })
    }

    /// The function's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The names of its inputs.
    pub fn input_names(&self) -> &[String] {
        &self.in_names
    }

    /// The names of its outputs.
    pub fn output_names(&self) -> &[String] {
        &self.out_names
    }

    /// Calls the function. Each input is a signal: a scalar when it has one element, a column
    /// otherwise. Each output comes back flattened column by column. Only real numbers and
    /// logicals are signals.
    pub fn call(&mut self, inputs: &[&[f64]]) -> Result<Vec<Vec<f64>>> {
        if inputs.len() != self.n_in {
            return err(
                "Abaco:arity",
                format!(
                    "`{}` takes {} input{}, but {} signal{} arrive",
                    self.name,
                    self.n_in,
                    if self.n_in == 1 { "" } else { "s" },
                    inputs.len(),
                    if inputs.len() == 1 { "" } else { "s" }
                ),
            );
        }
        self.interp.reset_budget();
        let args: Vec<Value> = inputs
            .iter()
            .map(|s| Value::Num(Arr::new(s.len(), 1, s.to_vec())))
            .collect();
        let outs = self
            .interp
            .call_function(&self.name, args, self.n_out.max(1))?;
        if outs.len() < self.n_out {
            return err(
                "Abaco:output",
                format!(
                    "`{}` returned {} of its {} outputs",
                    self.name,
                    outs.len(),
                    self.n_out
                ),
            );
        }
        outs.into_iter()
            .take(self.n_out)
            .zip(&self.out_names)
            .map(|(v, name)| match v {
                Value::Num(a) => Ok(a.d.into_vec()),
                Value::Bool(a) => Ok(a.d.iter().map(|b| f64::from(u8::from(*b))).collect()),
                _ => err(
                    "Abaco:type",
                    format!("the output `{name}` is not a real number or a logical value"),
                ),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_the_first_function_with_signals() {
        let mut f = ScriptFunction::new(
            "function [s, d] = fcn(a, b)\n%#codegen\ns = a + b;\nd = helper(a) - b;\nend\nfunction y = helper(x)\ny = 2*x;\nend\n",
            10_000,
        )
        .unwrap();
        assert_eq!(f.name(), "fcn");
        let out = f.call(&[&[1.0, 2.0, 3.0], &[1.0, 1.0, 1.0]]).unwrap();
        assert_eq!(out[0], vec![2.0, 3.0, 4.0]);
        assert_eq!(out[1], vec![1.0, 3.0, 5.0]);
    }

    #[test]
    fn a_matrix_result_comes_back_column_by_column() {
        let mut f = ScriptFunction::new("function y = f(u)\ny = [u 2*u; 3 4];\n", 10_000).unwrap();
        assert_eq!(f.call(&[&[1.0]]).unwrap()[0], vec![1.0, 3.0, 2.0, 4.0]);
    }

    #[test]
    fn errors_say_what_went_wrong() {
        assert!(ScriptFunction::new("x = 1;", 100).is_err());
        let mut f = ScriptFunction::new("function y = f(u)\ny = u(5);\n", 1000).unwrap();
        assert!(f.call(&[&[1.0]]).is_err());
        let mut g = ScriptFunction::new("function y = f(u)\ny = u;\n", 1000).unwrap();
        assert!(g.call(&[]).is_err());
        let mut h = ScriptFunction::new("function y = f(u)\nwhile true\nend\n", 1000).unwrap();
        assert!(h.call(&[&[1.0]]).is_err());
        // The budget is per call: the function is usable again afterwards.
        let mut k =
            ScriptFunction::new("function y = f(u)\nfor i=1:50\nend\ny = u;\n", 400).unwrap();
        for _ in 0..20 {
            assert_eq!(k.call(&[&[2.0]]).unwrap()[0], vec![2.0]);
        }
    }
}
