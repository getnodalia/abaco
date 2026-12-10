// SPDX-License-Identifier: MIT OR Apache-2.0
//! Inherited sample times of an imported diagram.
//!
//! A discrete block whose sample time is `-1` takes it from the blocks that drive it. When the
//! model has a fixed step that is the step; with a variable-step solver the rate has to come from
//! the diagram. This pass finds the rates that are certain: a block inherits a rate only when
//! every signal that reaches it is discrete (or constant, which has no rate), and at least one is
//! discrete; several rates must be whole multiples of the fastest, which is the one it takes.
//! Continuous blocks, sources without a rate, subsystems and library links never give a rate, so a
//! block fed by them stays unresolved and the importer refuses it with its usual message.

use std::collections::HashMap;

use abaco_formats::simulink::SimSystem;

use super::{expr, Workspace};

/// Blocks that carry their own `SampleTime`.
const EXPLICIT: &[&str] = &[
    "UnitDelay",
    "ZeroOrderHold",
    "Delay",
    "DiscreteIntegrator",
    "DiscreteTransferFcn",
    "DiscreteZeroPole",
    "DiscreteStateSpace",
    "DiscreteFilter",
    "DiscreteDerivative",
];

/// Blocks whose output is continuous, whatever drives them.
const CONTINUOUS: &[&str] = &[
    "Integrator",
    "TransferFcn",
    "ZeroPole",
    "StateSpace",
    "Derivative",
    "TransportDelay",
    "VariableTransportDelay",
    "Reference",
    "S-Function",
    "ModelReference",
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Rate {
    /// A discrete signal with this period.
    Discrete(f64),
    /// A constant: it has no rate and does not constrain one.
    Constant,
}

/// What the pass found in one system.
pub(super) struct Rates {
    /// The period each block runs at, by block name, where it is certain.
    pub blocks: HashMap<String, f64>,
    /// The rates reaching each input of each subsystem, by block name.
    pub sub_in: HashMap<String, Vec<Option<Rate>>>,
    /// The rate of each output of the system.
    pub out: Vec<Option<Rate>>,
}

/// The rates of `sys`, given the rates of the signals that reach its inputs (empty at the top).
pub(super) fn infer(sys: &SimSystem, ws: &Workspace, in_rates: &[Option<Rate>]) -> Rates {
    infer_at(sys, ws, in_rates, 0)
}

fn infer_at(sys: &SimSystem, ws: &Workspace, in_rates: &[Option<Rate>], depth: usize) -> Rates {
    let mut rates: HashMap<&str, Rate> = HashMap::new();
    let mut port = 0usize;
    for b in &sys.blocks {
        match b.block_type.as_str() {
            "Constant" => {
                rates.insert(&b.name, Rate::Constant);
            }
            "Inport" => {
                port += 1;
                let n = b
                    .param("Port")
                    .and_then(|t| t.trim().trim_matches('"').parse::<usize>().ok())
                    .unwrap_or(port);
                if let Some(Some(r)) = n.checked_sub(1).and_then(|i| in_rates.get(i)) {
                    rates.insert(&b.name, *r);
                }
            }
            t if EXPLICIT.contains(&t) => {
                if let Some(ts) = explicit(b.param("SampleTime"), ws) {
                    rates.insert(&b.name, Rate::Discrete(ts));
                }
            }
            _ => {}
        }
    }
    // The signals that reach each block: (source block, source port).
    let mut sources: HashMap<(&str, usize), (&str, usize)> = HashMap::new();
    let mut fed: HashMap<&str, usize> = HashMap::new();
    for l in &sys.lines {
        sources.insert((l.dst.0.as_str(), l.dst.1), (l.src.0.as_str(), l.src.1));
        let n = fed.entry(l.dst.0.as_str()).or_insert(0);
        *n = (*n).max(l.dst.1);
    }
    let mut sub_out: HashMap<&str, Vec<Option<Rate>>> = HashMap::new();
    let mut sub_in: HashMap<String, Vec<Option<Rate>>> = HashMap::new();
    let rate_of = |rates: &HashMap<&str, Rate>,
                   sub_out: &HashMap<&str, Vec<Option<Rate>>>,
                   src: (&str, usize)| match sub_out.get(src.0) {
        Some(o) => o.get(src.1.saturating_sub(1)).copied().flatten(),
        None => rates.get(src.0).copied(),
    };
    for _ in 0..sys.blocks.len().saturating_add(2) {
        let mut changed = false;
        for b in &sys.blocks {
            let n = fed.get(b.name.as_str()).copied().unwrap_or(0);
            let ins: Vec<Option<Rate>> = (1..=n)
                .map(|k| {
                    sources
                        .get(&(b.name.as_str(), k))
                        .and_then(|s| rate_of(&rates, &sub_out, *s))
                })
                .collect();
            if b.block_type == "SubSystem" {
                let Some(inner) = b.system.as_ref().filter(|_| depth < 16) else {
                    continue;
                };
                if sub_in.get(&b.name) == Some(&ins) {
                    continue;
                }
                let r = infer_at(inner, ws, &ins, depth + 1);
                sub_out.insert(&b.name, r.out);
                sub_in.insert(b.name.clone(), ins);
                changed = true;
                continue;
            }
            if rates.contains_key(b.name.as_str()) || CONTINUOUS.contains(&b.block_type.as_str()) {
                continue;
            }
            if n == 0 || ins.iter().any(Option::is_none) {
                continue;
            }
            let found: Vec<Rate> = ins.iter().flatten().copied().collect();
            if let Some(r) = combine(&found) {
                rates.insert(&b.name, r);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut out: Vec<Option<Rate>> = Vec::new();
    let mut port = 0usize;
    for b in sys.blocks.iter().filter(|b| b.block_type == "Outport") {
        port += 1;
        let n = b
            .param("Port")
            .and_then(|t| t.trim().trim_matches('"').parse::<usize>().ok())
            .unwrap_or(port);
        if (1..=4096).contains(&n) {
            if out.len() < n {
                out.resize(n, None);
            }
            out[n - 1] = rates.get(b.name.as_str()).copied();
        }
    }
    let blocks = rates
        .into_iter()
        .filter_map(|(n, r)| match r {
            Rate::Discrete(t) => Some((n.to_string(), t)),
            Rate::Constant => None,
        })
        .collect();
    Rates {
        blocks,
        sub_in,
        out,
    }
}

/// A positive, finite period written in the file, if it is one.
fn explicit(text: Option<&str>, ws: &Workspace) -> Option<f64> {
    let m = expr::eval(text?.trim(), ws).ok()?;
    match m.data.as_slice() {
        [c] if c.1 == 0.0 && c.0 > 0.0 && c.0.is_finite() => Some(c.0),
        _ => None,
    }
}

/// The rate of a block fed by `inputs`, when they agree.
fn combine(inputs: &[Rate]) -> Option<Rate> {
    let mut fastest: Option<f64> = None;
    for r in inputs {
        if let Rate::Discrete(t) = r {
            fastest = Some(fastest.map_or(*t, |f| f.min(*t)));
        }
    }
    let f = fastest?;
    let multiples = inputs.iter().all(|r| match r {
        Rate::Discrete(t) => {
            let k = t / f;
            (k - k.round()).abs() < 1e-9 * k.max(1.0)
        }
        Rate::Constant => true,
    });
    multiples.then_some(Rate::Discrete(f))
}
