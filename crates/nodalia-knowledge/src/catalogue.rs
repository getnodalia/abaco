// SPDX-License-Identifier: MIT OR Apache-2.0
//! The standard catalogue. Every entry carries its sources, assumptions and reference examples,
//! and `Library::check` runs them all.

use crate::{pos, var, Example, Formula, Source, Variable};
use nodalia_trace::Provenance::{Analytic, Empirical};
use std::f64::consts::PI;

const TEXT_FLUIDS: Source = Source {
    citation: "White, F. M., Fluid Mechanics, McGraw-Hill, ch. 1 and 3",
};
const TEXT_ANDERSON: Source = Source {
    citation: "Anderson, J. D., Modern Compressible Flow, McGraw-Hill, ch. 3",
};
const ISA: Source = Source {
    citation: "ISO 2533:1975 / U.S. Standard Atmosphere 1976, troposphere layer",
};
const VALLADO: Source = Source {
    citation: "Vallado, D. A., Fundamentals of Astrodynamics and Applications, Microcosm, ch. 6",
};
const BEER: Source = Source {
    citation: "Gere & Goodno, Mechanics of Materials, Cengage, appendix G (beam deflections)",
};
const INCROPERA: Source = Source {
    citation: "Incropera et al., Fundamentals of Heat and Mass Transfer, Wiley, ch. 1-3",
};
const ELECTRIC: Source = Source {
    citation: "Horowitz & Hill, The Art of Electronics, Cambridge UP, ch. 1",
};

const ISA_T0: f64 = 288.15;
const ISA_P0: f64 = 101_325.0;
const ISA_LAPSE: f64 = 0.0065;
const ISA_G: f64 = 9.80665;
const ISA_R: f64 = 287.053;

fn hohmann_dv1_dv2(mu: f64, r1: f64, r2: f64) -> (f64, f64) {
    let at = (r1 + r2) / 2.0;
    let v1 = (mu / r1).sqrt();
    let v2 = (mu / r2).sqrt();
    let vt1 = (mu * (2.0 / r1 - 1.0 / at)).sqrt();
    let vt2 = (mu * (2.0 / r2 - 1.0 / at)).sqrt();
    ((vt1 - v1).abs(), (v2 - vt2).abs())
}

static REYNOLDS: Formula = Formula {
    id: "fluids.reynolds.number",
    revision: 1,
    title: "Reynolds number",
    expression: "Re = rho * V * L / mu",
    provenance: Analytic,
    inputs: &[
        pos("rho", "density", "kg/m^3"),
        var("V", "speed", "m/s"),
        pos("L", "length", "m"),
        pos("mu", "dynamic viscosity", "Pa*s"),
    ],
    output_symbol: "Re",
    output_unit: "",
    sources: &[TEXT_FLUIDS],
    assumptions: &[
        "Uniform fluid properties",
        "Characteristic length chosen by the caller",
    ],
    accuracy: "",
    eval: |i| i[0] * i[1] * i[2] / i[3],
    examples: &[Example {
        label: "water 1 m/s, 0.1 m: Re = 1e5",
        inputs: &[1000.0, 1.0, 0.1, 1.0e-3],
        expected: 1.0e5,
        rel_tol: 1e-12,
    }],
    extra_domain: None,
};

static DYNAMIC_PRESSURE: Formula = Formula {
    id: "fluids.bernoulli.dynamic_pressure",
    revision: 1,
    title: "Dynamic pressure",
    expression: "q = 1/2 * rho * V^2",
    provenance: Analytic,
    inputs: &[pos("rho", "density", "kg/m^3"), var("V", "speed", "m/s")],
    output_symbol: "q",
    output_unit: "Pa",
    sources: &[TEXT_FLUIDS],
    assumptions: &[
        "Incompressible flow (Bernoulli)",
        "Valid for compressible flow only at low Mach number",
    ],
    accuracy: "",
    eval: |i| 0.5 * i[0] * i[1] * i[1],
    examples: &[Example {
        label: "sea-level air at 100 m/s: 6125 Pa",
        inputs: &[1.225, 100.0],
        expected: 6125.0,
        rel_tol: 1e-12,
    }],
    extra_domain: None,
};

static ISENTROPIC_T: Formula = Formula {
    id: "compressible.isentropic.total_temperature_ratio",
    revision: 1,
    title: "Isentropic total to static temperature ratio",
    expression: "T0/T = 1 + (gamma - 1)/2 * M^2",
    provenance: Analytic,
    inputs: &[
        Variable {
            symbol: "gamma",
            name: "heat capacity ratio",
            unit: "",
            min: 1.0,
            max: f64::INFINITY,
            exclusive_min: true,
        },
        Variable {
            symbol: "M",
            name: "Mach number",
            unit: "",
            min: 0.0,
            max: f64::INFINITY,
            exclusive_min: false,
        },
    ],
    output_symbol: "T0/T",
    output_unit: "",
    sources: &[TEXT_ANDERSON],
    assumptions: &[
        "Calorically perfect gas",
        "Adiabatic reversible (isentropic) flow",
    ],
    accuracy: "",
    eval: |i| 1.0 + (i[0] - 1.0) / 2.0 * i[1] * i[1],
    examples: &[Example {
        label: "gamma 1.4, M 2: 1.8",
        inputs: &[1.4, 2.0],
        expected: 1.8,
        rel_tol: 1e-12,
    }],
    extra_domain: None,
};

static ISA_T: Formula = Formula {
    id: "atmosphere.isa.temperature_troposphere",
    revision: 1,
    title: "ISA temperature in the troposphere",
    expression: "T = 288.15 - 0.0065 * h  (0 <= h <= 11000 m)",
    provenance: Analytic,
    inputs: &[Variable {
        symbol: "h",
        name: "geopotential altitude",
        unit: "m",
        min: 0.0,
        max: 11_000.0,
        exclusive_min: false,
    }],
    output_symbol: "T",
    output_unit: "K",
    sources: &[ISA],
    assumptions: &[
        "Standard day (no deviation)",
        "Geopotential altitude",
        "Constant lapse rate 6.5 K/km",
    ],
    accuracy: "",
    eval: |i| ISA_T0 - ISA_LAPSE * i[0],
    examples: &[Example {
        label: "5000 m: 255.65 K",
        inputs: &[5000.0],
        expected: 255.65,
        rel_tol: 1e-9,
    }],
    extra_domain: None,
};

static ISA_P: Formula = Formula {
    id: "atmosphere.isa.pressure_troposphere",
    revision: 1,
    title: "ISA pressure in the troposphere",
    expression: "p = 101325 * (T/288.15)^(g/(L*R)), T = 288.15 - 0.0065*h",
    provenance: Analytic,
    inputs: &[Variable {
        symbol: "h",
        name: "geopotential altitude",
        unit: "m",
        min: 0.0,
        max: 11_000.0,
        exclusive_min: false,
    }],
    output_symbol: "p",
    output_unit: "Pa",
    sources: &[ISA],
    assumptions: &[
        "Standard day (no deviation)",
        "Hydrostatic equilibrium, ideal gas",
        "Constant lapse rate 6.5 K/km",
    ],
    accuracy: "",
    eval: |i| ISA_P0 * ((ISA_T0 - ISA_LAPSE * i[0]) / ISA_T0).powf(ISA_G / (ISA_LAPSE * ISA_R)),
    examples: &[Example {
        label: "11000 m: 22632.06 Pa (published table)",
        inputs: &[11_000.0],
        expected: 22_632.06,
        rel_tol: 2e-6,
    }],
    extra_domain: None,
};

static VIS_VIVA: Formula = Formula {
    id: "orbital.vis_viva.speed",
    revision: 1,
    title: "Vis-viva orbital speed",
    expression: "v = sqrt(mu * (2/r - 1/a))",
    provenance: Analytic,
    inputs: &[
        pos("mu", "gravitational parameter", "m^3/s^2"),
        pos("r", "orbital radius", "m"),
        pos("a", "semi-major axis", "m"),
    ],
    output_symbol: "v",
    output_unit: "m/s",
    sources: &[VALLADO],
    assumptions: &[
        "Two-body problem, point masses",
        "Elliptic orbit (a > 0, r <= 2a)",
    ],
    accuracy: "",
    eval: |i| (i[0] * (2.0 / i[1] - 1.0 / i[2])).sqrt(),
    examples: &[Example {
        label: "circular LEO r = a = 6678.137 km: 7725.76 m/s",
        inputs: &[3.986004418e14, 6_678_137.0, 6_678_137.0],
        expected: 7725.760232,
        rel_tol: 1e-8,
    }],
    extra_domain: Some(|i| {
        if i[1] > 2.0 * i[2] {
            Some("r > 2a: the point is not on a bound orbit")
        } else {
            None
        }
    }),
};

static HOHMANN_DV: Formula = Formula {
    id: "orbital.hohmann.delta_v_total",
    revision: 1,
    title: "Hohmann transfer total delta-v",
    expression:
        "dv = |v_t1 - v_c1| + |v_c2 - v_t2| with vis-viva on the transfer ellipse a_t = (r1 + r2)/2",
    provenance: Analytic,
    inputs: &[
        pos("mu", "gravitational parameter", "m^3/s^2"),
        pos("r1", "initial circular radius", "m"),
        pos("r2", "final circular radius", "m"),
    ],
    output_symbol: "dv",
    output_unit: "m/s",
    sources: &[VALLADO],
    assumptions: &[
        "Coplanar circular orbits",
        "Impulsive burns",
        "Two-body problem",
    ],
    accuracy: "",
    eval: |i| {
        let (a, b) = hohmann_dv1_dv2(i[0], i[1], i[2]);
        a + b
    },
    examples: &[Example {
        label: "LEO 300 km to GEO: about 3.89 km/s (textbook value)",
        inputs: &[3.986004418e14, 6_678_137.0, 42_164_169.0],
        expected: 3892.557,
        rel_tol: 1e-6,
    }],
    extra_domain: None,
};

static HOHMANN_T: Formula = Formula {
    id: "orbital.hohmann.transfer_time",
    revision: 1,
    title: "Hohmann transfer time of flight",
    expression: "t = pi * sqrt(a_t^3 / mu), a_t = (r1 + r2)/2",
    provenance: Analytic,
    inputs: &[
        pos("mu", "gravitational parameter", "m^3/s^2"),
        pos("r1", "initial circular radius", "m"),
        pos("r2", "final circular radius", "m"),
    ],
    output_symbol: "t",
    output_unit: "s",
    sources: &[VALLADO],
    assumptions: &[
        "Coplanar circular orbits",
        "Impulsive burns",
        "Two-body problem",
    ],
    accuracy: "",
    eval: |i| PI * (((i[1] + i[2]) / 2.0).powi(3) / i[0]).sqrt(),
    examples: &[Example {
        label: "LEO 300 km to GEO: about 5.28 h",
        inputs: &[3.986004418e14, 6_678_137.0, 42_164_169.0],
        expected: 18_990.23,
        rel_tol: 1e-6,
    }],
    extra_domain: None,
};

static BEAM_SS: Formula = Formula {
    id: "structures.beam.simply_supported_uniform_deflection",
    revision: 1,
    title: "Mid-span deflection, simply supported beam, uniform load",
    expression: "delta = 5 * w * L^4 / (384 * E * I)",
    provenance: Analytic,
    inputs: &[
        var("w", "load per length", "kg/s^2"),
        pos("L", "span", "m"),
        pos("E", "Young modulus", "Pa"),
        pos("I", "second moment of area", "m^4"),
    ],
    output_symbol: "delta",
    output_unit: "m",
    sources: &[BEER],
    assumptions: &[
        "Euler-Bernoulli beam (shear deformation ignored)",
        "Linear elastic, small deflections",
        "Prismatic section",
    ],
    accuracy: "",
    eval: |i| 5.0 * i[0] * i[1].powi(4) / (384.0 * i[2] * i[3]),
    examples: &[Example {
        label: "w 1 kN/m, L 2 m, E 200 GPa, I 1e-6 m4: 1.0417 mm",
        inputs: &[1000.0, 2.0, 200e9, 1.0e-6],
        expected: 1.0416667e-3,
        rel_tol: 1e-6,
    }],
    extra_domain: None,
};

static BEAM_CANT: Formula = Formula {
    id: "structures.beam.cantilever_tip_load_deflection",
    revision: 1,
    title: "Tip deflection, cantilever, end point load",
    expression: "delta = P * L^3 / (3 * E * I)",
    provenance: Analytic,
    inputs: &[
        var("P", "tip load", "kg*m/s^2"),
        pos("L", "length", "m"),
        pos("E", "Young modulus", "Pa"),
        pos("I", "second moment of area", "m^4"),
    ],
    output_symbol: "delta",
    output_unit: "m",
    sources: &[BEER],
    assumptions: &[
        "Euler-Bernoulli beam (shear deformation ignored)",
        "Linear elastic, small deflections",
        "Prismatic section",
    ],
    accuracy: "",
    eval: |i| i[0] * i[1].powi(3) / (3.0 * i[2] * i[3]),
    examples: &[Example {
        label: "P 1 kN, L 2 m, E 200 GPa, I 1e-6 m4: 13.333 mm",
        inputs: &[1000.0, 2.0, 200e9, 1.0e-6],
        expected: 0.0133333333,
        rel_tol: 1e-6,
    }],
    extra_domain: None,
};

static EULER: Formula = Formula {
    id: "structures.column.euler_critical_load",
    revision: 1,
    title: "Euler critical buckling load",
    expression: "Pcr = pi^2 * E * I / (K * L)^2",
    provenance: Analytic,
    inputs: &[
        pos("E", "Young modulus", "Pa"),
        pos("I", "minimum second moment of area", "m^4"),
        pos("K", "effective length factor", ""),
        pos("L", "length", "m"),
    ],
    output_symbol: "Pcr",
    output_unit: "kg*m/s^2",
    sources: &[BEER],
    assumptions: &[
        "Perfectly straight, elastic, prismatic column",
        "Slender column (critical stress below the proportional limit)",
        "No imperfections",
    ],
    accuracy: "",
    eval: |i| PI * PI * i[0] * i[1] / (i[2] * i[3]).powi(2),
    examples: &[Example {
        label: "E 200 GPa, I 1e-8 m4, K 1, L 2 m: 4934.8 N",
        inputs: &[200e9, 1.0e-8, 1.0, 2.0],
        expected: 4934.8022,
        rel_tol: 1e-7,
    }],
    extra_domain: None,
};

static WALL: Formula = Formula {
    id: "thermal.conduction.plane_wall_heat_rate",
    revision: 1,
    title: "Steady conduction through a plane wall",
    expression: "q = k * A * dT / L",
    provenance: Analytic,
    inputs: &[
        pos("k", "thermal conductivity", "kg*m/(s^3*K)"),
        pos("A", "area", "m^2"),
        var("dT", "temperature difference", "K"),
        pos("L", "thickness", "m"),
    ],
    output_symbol: "q",
    output_unit: "kg*m^2/s^3",
    sources: &[INCROPERA],
    assumptions: &[
        "Steady, one-dimensional conduction",
        "Constant conductivity",
        "No internal heat generation",
    ],
    accuracy: "",
    eval: |i| i[0] * i[1] * i[2] / i[3],
    examples: &[Example {
        label: "k 0.8 W/mK, 10 m2, 20 K, 0.2 m: 800 W",
        inputs: &[0.8, 10.0, 20.0, 0.2],
        expected: 800.0,
        rel_tol: 1e-12,
    }],
    extra_domain: None,
};

static RC: Formula = Formula {
    id: "circuits.rc.time_constant",
    revision: 1,
    title: "RC time constant",
    expression: "tau = R * C",
    provenance: Analytic,
    inputs: &[
        pos("R", "resistance", "kg*m^2/(s^3*A^2)"),
        pos("C", "capacitance", "s^4*A^2/(kg*m^2)"),
    ],
    output_symbol: "tau",
    output_unit: "s",
    sources: &[ELECTRIC],
    assumptions: &["Ideal linear resistor and capacitor", "First-order circuit"],
    accuracy: "",
    eval: |i| i[0] * i[1],
    examples: &[Example {
        label: "10 kOhm, 100 nF: 1 ms",
        inputs: &[1.0e4, 1.0e-7],
        expected: 1.0e-3,
        rel_tol: 1e-12,
    }],
    extra_domain: None,
};

static LC: Formula = Formula {
    id: "circuits.lc.resonant_frequency",
    revision: 1,
    title: "LC resonant frequency",
    expression: "f0 = 1 / (2 * pi * sqrt(L * C))",
    provenance: Analytic,
    inputs: &[
        pos("L", "inductance", "kg*m^2/(s^2*A^2)"),
        pos("C", "capacitance", "s^4*A^2/(kg*m^2)"),
    ],
    output_symbol: "f0",
    output_unit: "1/s",
    sources: &[ELECTRIC],
    assumptions: &[
        "Ideal linear inductor and capacitor",
        "Series or parallel resonance of the lossless circuit",
    ],
    accuracy: "",
    eval: |i| 1.0 / (2.0 * PI * (i[0] * i[1]).sqrt()),
    examples: &[Example {
        label: "1 mH, 1 uF: 5032.92 Hz",
        inputs: &[1.0e-3, 1.0e-6],
        expected: 5032.9212,
        rel_tol: 1e-8,
    }],
    extra_domain: None,
};

static DITTUS: Formula = Formula {
    id: "thermal.convection.dittus_boelter_nusselt_heating",
    revision: 1,
    title: "Dittus-Boelter Nusselt number (fluid being heated)",
    expression: "Nu = 0.023 * Re^0.8 * Pr^0.4",
    provenance: Empirical,
    inputs: &[Variable { symbol: "Re", name: "Reynolds number", unit: "", min: 1.0e4, max: f64::INFINITY, exclusive_min: false }, Variable { symbol: "Pr", name: "Prandtl number", unit: "", min: 0.6, max: 160.0, exclusive_min: false }],
    output_symbol: "Nu",
    output_unit: "",
    sources: &[Source { citation: "Incropera et al., Fundamentals of Heat and Mass Transfer, Wiley, eq. 8.60 (Dittus and Boelter, 1930)" }],
    assumptions: &["Fully developed turbulent flow in a smooth circular tube", "Moderate wall-to-fluid temperature difference", "L/D >= 10"],
    accuracy: "Typically within about 25 percent of measurements; use Gnielinski for better accuracy",
    eval: |i| 0.023 * i[0].powf(0.8) * i[1].powf(0.4),
    examples: &[Example { label: "Re 1e5, Pr 0.7: hand calculation 0.023*10^4*0.8669 = 199.4", inputs: &[1.0e5, 0.7], expected: 199.4, rel_tol: 5e-4 }],
    extra_domain: None,
};

/// Every formula in the standard catalogue.
pub fn all() -> Vec<&'static Formula> {
    vec![
        &REYNOLDS,
        &DYNAMIC_PRESSURE,
        &ISENTROPIC_T,
        &ISA_T,
        &ISA_P,
        &VIS_VIVA,
        &HOHMANN_DV,
        &HOHMANN_T,
        &BEAM_SS,
        &BEAM_CANT,
        &EULER,
        &WALL,
        &RC,
        &LC,
        &DITTUS,
    ]
}
