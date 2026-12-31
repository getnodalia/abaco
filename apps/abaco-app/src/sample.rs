// SPDX-License-Identifier: MIT OR Apache-2.0
//! The documents to start from: a beam (the one a first launch opens), a circuit and a pendulum.
//! They show units, sliders, charts, a matrix solve and functions of one's own. The prose and the comments are interface text and follow the
//! language; the maths is the same in every language.

use crate::engine::CellSpec;
use crate::i18n::tr;

/// An example a person can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Example {
    Beam,
    Circuit,
    Pendulum,
}

impl Example {
    pub const ALL: [Example; 3] = [Example::Beam, Example::Circuit, Example::Pendulum];

    pub fn cells(self) -> Vec<CellSpec> {
        match self {
            Example::Beam => beam(),
            Example::Circuit => circuit(),
            Example::Pendulum => pendulum(),
        }
    }
}

fn text(words: &'static str) -> CellSpec {
    CellSpec::Text(tr(words).to_owned())
}

fn note(source: &str, comment: &'static str) -> CellSpec {
    CellSpec::Math(format!("{source}  # {}", tr(comment)))
}

fn math(source: &str) -> CellSpec {
    CellSpec::Math(source.to_owned())
}

/// The cells of the document the first launch opens, in page order.
pub fn cells() -> Vec<CellSpec> {
    beam()
}

fn beam() -> Vec<CellSpec> {
    vec![
        text("# A cantilever beam"),
        text("A solid steel section, fixed at one end and loaded at the other. The deflection at the tip and the stress at the wall are checked."),
        text("## Data"),
        note("L = 2.5 m", "length"),
        CellSpec::Math(format!(
            "P = 1.2 kN  # {} [0 .. 3]",
            tr("load at the tip")
        )),
        CellSpec::Math(format!(
            "b = 40 mm  # {}\nh = 80 mm  # {}",
            tr("width"),
            tr("height")
        )),
        note("E = 200 GPa", "Young's modulus"),
        text("## Deflection"),
        note("I = b * h^3 / 12 -> cm^4", "second moment of area"),
        note("delta_max = P * L^3 / (3 * E * I) -> mm", "deflection at the tip"),
        note("y(x) = -P * x^2 * (3 * L - x) / (6 * E * I) -> mm", "deflection at a distance from the wall"),
        note("plot(y, 0 m, L)", "deflection along the beam"),
        text("## Strength"),
        note("sigma_max = P * L * h / (2 * I) -> MPa", "stress at the wall"),
        note("n = 275 MPa / sigma_max", "safety factor"),
        text("## Conclusion"),
        note("sigma_max < 275 MPa", "the stress stays under the yield strength"),
        text("The beam works at {sigma_max} with a safety factor of {n}, and its tip goes down {delta_max}."),
    ]
}

fn circuit() -> Vec<CellSpec> {
    vec![
        text("# Mesh currents"),
        text("Kirchhoff's voltage law for a circuit with three loops is a linear system. `solve` returns the three loop currents."),
        text("## Data"),
        note("R = [10, -4, 0; -4, 14, -6; 0, -6, 11]", "resistances in ohms"),
        note("E = [12, 0, -5]", "loop voltages in volts"),
        text("## Currents"),
        note("i = solve(R, E) * 1 A", "loop currents"),
        note("U = R * i * 1 ohm -> V", "voltages, to check the solution"),
        text("## Power"),
        note("P_1 = 12 V * i[1] -> W", "power the first source gives"),
    ]
}

fn pendulum() -> Vec<CellSpec> {
    vec![
        text("# A pendulum"),
        text("The period of a pendulum depends only on its length, as long as it swings a little."),
        text("## Data"),
        CellSpec::Math(format!("len = 1 m  # {} [0.1 .. 3]", tr("length"))),
        text("## Period"),
        note("T(x) = 2 * pi * sqrt(x / g0) -> s", "period of a length"),
        note("T(len)", "period of this pendulum"),
        note("plot(T, 0.05 m, 3 m)", "period against length"),
        text("## A clock"),
        text("How long is the pendulum of a clock that beats once a second?"),
        math("beat(x) = T(x) - 2 s"),
        note(
            "root(beat, 0.5 m, 2 m)",
            "length for a period of two seconds",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Backend, Body, Outcome, Request};

    #[test]
    fn the_sample_evaluates_without_errors_in_both_languages() {
        for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Es] {
            crate::i18n::set(lang);
            for example in Example::ALL {
                let mut b = Backend::new();
                let r = b.handle(vec![Request::New {
                    cells: example.cells(),
                    digits: 5,
                }]);
                let failed: Vec<_> = r
                    .snapshot
                    .cells
                    .iter()
                    .filter_map(|c| match &c.body {
                        Body::Math {
                            source,
                            outcome: Outcome::Err { error, .. },
                            ..
                        } => Some((source.clone(), error.message.clone())),
                        _ => None,
                    })
                    .collect();
                assert!(failed.is_empty(), "{example:?} {lang:?}: {failed:?}");
                assert!(r.notices.is_empty());
                assert!(!r.snapshot.dirty);
            }
        }
        crate::i18n::set(crate::i18n::Lang::Es);
    }

    #[test]
    fn the_sample_gets_physically_sensible_numbers() {
        crate::i18n::set(crate::i18n::Lang::En);
        let mut b = Backend::new();
        let r = b.handle(vec![Request::New {
            cells: cells(),
            digits: 6,
        }]);
        let text = |name: &str| {
            r.snapshot
                .cells
                .iter()
                .find_map(|c| match &c.body {
                    Body::Math {
                        outcome:
                            Outcome::Ok {
                                value: Some(v),
                                defined,
                                ..
                            },
                        ..
                    } if defined.iter().any(|d| d == name) => Some(v.text.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        // delta = P L^3 / (3 E I), I = b h^3 / 12 = 1.70667e-6 m^4: 18.75 kN m^3 / 1.024e3 N m^2
        assert!(text("delta_max").ends_with(" mm"), "{}", text("delta_max"));
        let delta: f64 = text("delta_max").trim_end_matches(" mm").parse().unwrap();
        assert!((delta - 18.3105).abs() < 1e-3, "{delta}");
        let sigma: f64 = text("sigma_max").trim_end_matches(" MPa").parse().unwrap();
        assert!((sigma - 70.3125).abs() < 1e-3, "{sigma}");
        crate::i18n::set(crate::i18n::Lang::Es);
    }
}
