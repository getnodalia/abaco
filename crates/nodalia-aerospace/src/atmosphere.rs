// SPDX-License-Identifier: MIT OR Apache-2.0
//! The U.S. Standard Atmosphere 1976 (identical to ISO 2533 below 32 km): temperature, pressure,
//! density, speed of sound and viscosity from sea level to 86 km geometric altitude, with an
//! optional temperature offset (ISA + ΔT) and conversions between geometric and geopotential
//! altitude.
//!
//! Layers are defined by the geopotential base heights and lapse rates of the standard; the base
//! pressures are integrated from sea level rather than typed in, and the tests compare them with
//! the published table.

use crate::error::{finite, AeroError, Result};

/// Sea-level standard temperature, K.
pub const T0: f64 = 288.15;
/// Sea-level standard pressure, Pa.
pub const P0: f64 = 101_325.0;
/// Sea-level standard density, kg/m³.
pub const RHO0: f64 = 1.225;
/// Sea-level speed of sound, m/s.
pub const A0: f64 = 340.294;
/// Specific gas constant of dry air, J/(kg·K) (`R*/M` with the 1976 values).
pub const R_AIR: f64 = 287.052_87;
/// Ratio of specific heats of air.
pub const GAMMA: f64 = 1.4;
/// Effective Earth radius used for geopotential altitude, m.
pub const R_EARTH_GEOPOTENTIAL: f64 = 6_356_766.0;
/// Sutherland's constants for dynamic viscosity: β (kg/(s·m·√K)) and S (K).
const SUTHERLAND_BETA: f64 = 1.458e-6;
const SUTHERLAND_S: f64 = 110.4;

/// Top of the model, geometric metres.
pub const MAX_ALTITUDE: f64 = 86_000.0;
/// Bottom of the model, geometric metres (the troposphere law is extended a little below zero).
pub const MIN_ALTITUDE: f64 = -5_000.0;

// Geopotential base heights (m) and lapse rates (K/m) of the seven layers.
const BASE_H: [f64; 8] = [
    0.0, 11_000.0, 20_000.0, 32_000.0, 47_000.0, 51_000.0, 71_000.0, 84_852.0,
];
const LAPSE: [f64; 7] = [-0.006_5, 0.0, 0.001, 0.002_8, 0.0, -0.002_8, -0.002];

/// The state of the air at one altitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Air {
    /// Temperature, K.
    pub temperature: f64,
    /// Pressure, Pa.
    pub pressure: f64,
    /// Density, kg/m³.
    pub density: f64,
    /// Speed of sound, m/s.
    pub speed_of_sound: f64,
    /// Dynamic viscosity, Pa·s.
    pub viscosity: f64,
    /// Gravitational acceleration at this altitude, m/s².
    pub gravity: f64,
}

impl Air {
    /// Kinematic viscosity, m²/s.
    pub fn kinematic_viscosity(&self) -> f64 {
        self.viscosity / self.density
    }
}

/// Geopotential altitude (m) of a geometric altitude (m).
pub fn geopotential(h_geometric: f64) -> f64 {
    R_EARTH_GEOPOTENTIAL * h_geometric / (R_EARTH_GEOPOTENTIAL + h_geometric)
}

/// Geometric altitude (m) of a geopotential altitude (m).
pub fn geometric(h_geopotential: f64) -> f64 {
    R_EARTH_GEOPOTENTIAL * h_geopotential / (R_EARTH_GEOPOTENTIAL - h_geopotential)
}

fn layer_of(h: f64) -> usize {
    (0..7).rev().find(|&k| h >= BASE_H[k]).unwrap_or(0)
}

/// Standard temperature (K) and pressure (Pa) at geopotential height `h` (m).
fn standard_tp(h: f64) -> (f64, f64) {
    let g0 = crate::bodies::G0;
    let mut t_base = T0;
    let mut p_base = P0;
    let top = layer_of(h);
    for k in 0..top {
        let dh = BASE_H[k + 1] - BASE_H[k];
        let (t1, p1) = step_layer(t_base, p_base, LAPSE[k], dh, g0);
        t_base = t1;
        p_base = p1;
    }
    step_layer(t_base, p_base, LAPSE[top], h - BASE_H[top], g0)
}

fn step_layer(t_b: f64, p_b: f64, lapse: f64, dh: f64, g0: f64) -> (f64, f64) {
    if lapse == 0.0 {
        (t_b, p_b * (-g0 * dh / (R_AIR * t_b)).exp())
    } else {
        let t = t_b + lapse * dh;
        (t, p_b * (t / t_b).powf(-g0 / (R_AIR * lapse)))
    }
}

/// The air at geometric altitude `h` metres (−5 000 to 86 000), `delta_t` kelvin warmer than
/// standard (the pressure is the standard one at that altitude, as in "ISA + ΔT" day tables).
pub fn at(h: f64, delta_t: f64) -> Result<Air> {
    finite(h, "altitude")?;
    finite(delta_t, "temperature offset")?;
    if !(MIN_ALTITUDE..=MAX_ALTITUDE).contains(&h) {
        return Err(AeroError::OutOfRange {
            what: "altitude (m)",
            value: h,
            min: MIN_ALTITUDE,
            max: MAX_ALTITUDE,
        });
    }
    let hg = geopotential(h);
    let (t_std, p) = standard_tp(hg);
    let t = t_std + delta_t;
    if t <= 0.0 {
        return Err(AeroError::InvalidInput(format!(
            "the temperature offset {delta_t} K gives a non-positive temperature at {h} m"
        )));
    }
    let density = p / (R_AIR * t);
    let a = (GAMMA * R_AIR * t).sqrt();
    let mu = SUTHERLAND_BETA * t.powf(1.5) / (t + SUTHERLAND_S);
    let r = R_EARTH_GEOPOTENTIAL / (R_EARTH_GEOPOTENTIAL + h);
    Ok(Air {
        temperature: t,
        pressure: p,
        density,
        speed_of_sound: a,
        viscosity: mu,
        gravity: crate::bodies::G0 * r * r,
    })
}

/// The standard atmosphere at geometric altitude `h` metres.
pub fn isa(h: f64) -> Result<Air> {
    at(h, 0.0)
}

/// Pressure altitude (geometric metres) for a static pressure `p` (Pa): the altitude at which the
/// standard atmosphere has that pressure.
pub fn pressure_altitude(p: f64) -> Result<f64> {
    crate::error::positive(p, "pressure")?;
    let p_top = isa(MAX_ALTITUDE)?.pressure;
    let p_bottom = isa(MIN_ALTITUDE)?.pressure;
    if p > p_bottom || p < p_top {
        return Err(AeroError::OutOfRange {
            what: "pressure (Pa)",
            value: p,
            min: p_top,
            max: p_bottom,
        });
    }
    // Pressure falls monotonically with altitude, so bisection is exact and safe.
    let (mut lo, mut hi) = (MIN_ALTITUDE, MAX_ALTITUDE);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if isa(mid)?.pressure > p {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo < 1e-9 {
            break;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// Density altitude (geometric metres) for a density `rho` (kg/m³) at the standard temperature.
pub fn density_altitude(rho: f64) -> Result<f64> {
    crate::error::positive(rho, "density")?;
    let top = isa(MAX_ALTITUDE)?.density;
    let bottom = isa(MIN_ALTITUDE)?.density;
    if rho > bottom || rho < top {
        return Err(AeroError::OutOfRange {
            what: "density (kg/m³)",
            value: rho,
            min: top,
            max: bottom,
        });
    }
    let (mut lo, mut hi) = (MIN_ALTITUDE, MAX_ALTITUDE);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if isa(mid)?.density > rho {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo < 1e-9 {
            break;
        }
    }
    Ok(0.5 * (lo + hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, rel: f64) {
        assert!(
            (a - b).abs() <= rel * b.abs(),
            "{a} differs from {b} by more than {rel}"
        );
    }

    #[test]
    fn sea_level() {
        let a = isa(0.0).unwrap();
        near(a.temperature, 288.15, 1e-12);
        near(a.pressure, 101_325.0, 1e-12);
        near(a.density, 1.225, 2e-4);
        near(a.speed_of_sound, 340.294, 1e-4);
        near(a.viscosity, 1.7894e-5, 2e-4);
        near(a.gravity, 9.80665, 1e-12);
    }

    // Published U.S. Standard Atmosphere 1976 values at geopotential base heights; geometric
    // altitudes are converted first. Pressures: 22 632.06, 5 474.889, 868.0187, 110.9063,
    // 66.93887, 3.956420, 0.3734 Pa.
    #[test]
    fn base_pressures_match_the_published_table() {
        let table = [
            (11_000.0, 216.65, 22_632.06),
            (20_000.0, 216.65, 5_474.889),
            (32_000.0, 228.65, 868.018_7),
            (47_000.0, 270.65, 110.906_3),
            (51_000.0, 270.65, 66.938_87),
            (71_000.0, 214.65, 3.956_420),
            (84_852.0, 186.946, 0.373_4),
        ];
        for (hg, t, p) in table {
            let a = isa(geometric(hg)).unwrap();
            near(a.temperature, t, 1e-5);
            // The table lists 4–7 digits; 1e-4 covers its rounding.
            near(a.pressure, p, 1e-4);
        }
    }

    #[test]
    fn density_and_sound_speed_at_known_altitudes() {
        // 11 km geopotential: rho = 0.36392 kg/m3, a = 295.07 m/s.
        let a = isa(geometric(11_000.0)).unwrap();
        near(a.density, 0.363_918, 1e-4);
        near(a.speed_of_sound, 295.069, 1e-4);
        // 20 km geopotential: rho = 0.088035.
        let b = isa(geometric(20_000.0)).unwrap();
        near(b.density, 0.088_035, 1e-4);
    }

    // The 1976 table is also printed by geometric altitude: 5 km → 255.676 K, 54 048.3 Pa;
    // 10 km → 223.252 K, 26 499.9 Pa; 20 km → 216.650 K, 5 529.3 Pa; 50 km → 270.65 K, 79.78 Pa.
    #[test]
    fn published_table_by_geometric_altitude() {
        for (z, t, p) in [
            (5_000.0, 255.676, 54_048.3),
            (10_000.0, 223.252, 26_499.9),
            (20_000.0, 216.650, 5_529.3),
            (50_000.0, 270.65, 79.78),
        ] {
            let a = isa(z).unwrap();
            near(a.temperature, t, 1e-5);
            near(a.pressure, p, 5e-4);
        }
    }

    #[test]
    fn geopotential_round_trip() {
        for h in [0.0, 1234.5, 11_000.0, 80_000.0] {
            assert!((geometric(geopotential(h)) - h).abs() < 1e-6);
        }
        near(geopotential(10_000.0), 9_984.31, 1e-5);
    }

    #[test]
    fn temperature_offset_changes_density_not_pressure() {
        let std = at(5_000.0, 0.0).unwrap();
        let hot = at(5_000.0, 15.0).unwrap();
        assert_eq!(std.pressure, hot.pressure);
        near(hot.temperature, std.temperature + 15.0, 1e-12);
        assert!(hot.density < std.density);
        near(
            hot.density * hot.temperature,
            std.density * std.temperature,
            1e-12,
        );
    }

    #[test]
    fn pressure_altitude_inverts_the_model() {
        for h in [
            -1000.0, 0.0, 3_000.0, 11_000.0, 30_000.0, 70_000.0, 85_000.0,
        ] {
            let p = isa(h).unwrap().pressure;
            assert!((pressure_altitude(p).unwrap() - h).abs() < 1e-3, "h = {h}");
            let rho = isa(h).unwrap().density;
            assert!((density_altitude(rho).unwrap() - h).abs() < 1e-3, "h = {h}");
        }
    }

    #[test]
    fn out_of_range_and_non_finite_are_errors() {
        assert!(matches!(isa(90_000.0), Err(AeroError::OutOfRange { .. })));
        assert!(matches!(isa(-6_000.0), Err(AeroError::OutOfRange { .. })));
        assert!(isa(f64::NAN).is_err());
        assert!(at(0.0, -300.0).is_err());
        assert!(pressure_altitude(-1.0).is_err());
        assert!(pressure_altitude(1e9).is_err());
    }

    #[test]
    fn monotonic_pressure_and_continuity_at_layer_boundaries() {
        let mut last = f64::MAX;
        let mut h = -5_000.0;
        while h <= 86_000.0 {
            let p = isa(h).unwrap().pressure;
            assert!(p < last);
            last = p;
            h += 250.0;
        }
        for hg in &BASE_H[1..7] {
            let h = geometric(*hg);
            let below = isa(h - 1e-6).unwrap();
            let above = isa(h + 1e-6).unwrap();
            near(below.temperature, above.temperature, 1e-9);
            near(below.pressure, above.pressure, 1e-9);
        }
    }
}
