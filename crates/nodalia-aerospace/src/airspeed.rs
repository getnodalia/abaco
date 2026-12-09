// SPDX-License-Identifier: MIT OR Apache-2.0
//! Airspeed conversions through the isentropic pitot relations: Mach, true (TAS), calibrated
//! (CAS) and equivalent (EAS) airspeed at a given altitude.

use crate::atmosphere::{self, A0, GAMMA, P0, RHO0};
use crate::error::{finite, positive, AeroError, Result};

/// Impact pressure `qc` (Pa) behind the pitot shock for Mach `m` at static pressure `p`.
pub fn impact_pressure(m: f64, p: f64) -> Result<f64> {
    finite(m, "Mach number")?;
    positive(p, "static pressure")?;
    if m < 0.0 {
        return Err(AeroError::InvalidInput(
            "the Mach number is negative".into(),
        ));
    }
    let g = GAMMA;
    let q = if m <= 1.0 {
        (1.0 + 0.5 * (g - 1.0) * m * m).powf(g / (g - 1.0)) - 1.0
    } else {
        // Rayleigh pitot formula.
        ((g + 1.0) * m * m / 2.0).powf(g / (g - 1.0))
            / ((2.0 * g * m * m - (g - 1.0)) / (g + 1.0)).powf(1.0 / (g - 1.0))
            - 1.0
    };
    Ok(p * q)
}

/// Mach number from impact pressure `qc` and static pressure `p` (inverts [`impact_pressure`]).
pub fn mach_from_impact(qc: f64, p: f64) -> Result<f64> {
    finite(qc, "impact pressure")?;
    positive(p, "static pressure")?;
    if qc < 0.0 {
        return Err(AeroError::InvalidInput(
            "the impact pressure is negative".into(),
        ));
    }
    let ratio = qc / p;
    let g = GAMMA;
    let sub = ((ratio + 1.0).powf((g - 1.0) / g) - 1.0) * 2.0 / (g - 1.0);
    if sub <= 1.0 {
        return Ok(sub.max(0.0).sqrt());
    }
    // Supersonic: monotone in M, bracket and bisect.
    let (mut lo, mut hi) = (1.0, 2.0);
    while impact_pressure(hi, p)? < qc {
        hi *= 2.0;
        if hi > 1.0e3 {
            return Err(AeroError::OutOfRange {
                what: "impact pressure ratio",
                value: ratio,
                min: 0.0,
                max: 1.0e9,
            });
        }
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if impact_pressure(mid, p)? < qc {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// All the speeds of one flight condition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speeds {
    /// Mach number.
    pub mach: f64,
    /// True airspeed, m/s.
    pub tas: f64,
    /// Calibrated airspeed, m/s.
    pub cas: f64,
    /// Equivalent airspeed, m/s.
    pub eas: f64,
    /// Dynamic pressure `½ρV²`, Pa.
    pub dynamic_pressure: f64,
}

/// The speeds for a true airspeed `tas` (m/s) at geometric altitude `h` (m), `delta_t` kelvin
/// warmer than the standard day.
pub fn from_tas(tas: f64, h: f64, delta_t: f64) -> Result<Speeds> {
    finite(tas, "true airspeed")?;
    if tas < 0.0 {
        return Err(AeroError::InvalidInput("the airspeed is negative".into()));
    }
    let air = atmosphere::at(h, delta_t)?;
    let mach = tas / air.speed_of_sound;
    let qc = impact_pressure(mach, air.pressure)?;
    let cas = A0 * mach_from_impact(qc, P0)?;
    Ok(Speeds {
        mach,
        tas,
        cas,
        eas: tas * (air.density / RHO0).sqrt(),
        dynamic_pressure: 0.5 * air.density * tas * tas,
    })
}

/// The speeds for a Mach number at altitude.
pub fn from_mach(mach: f64, h: f64, delta_t: f64) -> Result<Speeds> {
    finite(mach, "Mach number")?;
    let air = atmosphere::at(h, delta_t)?;
    from_tas(mach * air.speed_of_sound, h, delta_t)
}

/// The speeds for a calibrated airspeed (m/s) at altitude.
pub fn from_cas(cas: f64, h: f64, delta_t: f64) -> Result<Speeds> {
    finite(cas, "calibrated airspeed")?;
    if cas < 0.0 {
        return Err(AeroError::InvalidInput("the airspeed is negative".into()));
    }
    let air = atmosphere::at(h, delta_t)?;
    let qc = impact_pressure(cas / A0, P0)?;
    let mach = mach_from_impact(qc, air.pressure)?;
    from_tas(mach * air.speed_of_sound, h, delta_t)
}

/// The speeds for an equivalent airspeed (m/s) at altitude.
pub fn from_eas(eas: f64, h: f64, delta_t: f64) -> Result<Speeds> {
    finite(eas, "equivalent airspeed")?;
    if eas < 0.0 {
        return Err(AeroError::InvalidInput("the airspeed is negative".into()));
    }
    let air = atmosphere::at(h, delta_t)?;
    from_tas(eas * (RHO0 / air.density).sqrt(), h, delta_t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn at_sea_level_on_a_standard_day_all_speeds_agree() {
        for tas in [10.0, 100.0, 250.0, 330.0] {
            let s = from_tas(tas, 0.0, 0.0).unwrap();
            close(s.cas, tas, 1e-6 * tas.max(1.0) * 10.0);
            close(s.eas, tas, 0.002 * tas);
            close(s.mach, tas / 340.294, 1e-6);
        }
    }

    #[test]
    fn mach_08_at_11_km() {
        // a = 295.07 m/s, so TAS = 236.06 m/s; EAS = TAS √(ρ/ρ0) = 128.7 m/s; the pitot gives
        // qc/p = 1.128^3.5 − 1 = 0.5243, qc = 11 866 Pa, and CAS = 136.4 m/s (hand calculation).
        let s = from_mach(0.8, crate::atmosphere::geometric(11_000.0), 0.0).unwrap();
        close(s.tas, 236.06, 0.05);
        close(s.eas, 128.66, 0.1);
        // Compressibility makes CAS exceed EAS.
        assert!(s.cas > s.eas && s.cas < s.tas);
        close(s.cas, 136.4, 0.3);
        // q = ½ρV² = ½ · 0.36392 · 236.06² = 10 140 Pa.
        close(s.dynamic_pressure, 10_140.0, 20.0);
    }

    #[test]
    fn conversions_invert_each_other_subsonic_and_supersonic() {
        for h in [0.0, 3_000.0, 11_000.0, 20_000.0] {
            for mach in [0.1, 0.5, 0.9, 1.0, 1.2, 2.0, 3.0] {
                let s = from_mach(mach, h, 0.0).unwrap();
                close(from_cas(s.cas, h, 0.0).unwrap().mach, mach, 1e-6);
                close(from_eas(s.eas, h, 0.0).unwrap().mach, mach, 1e-9);
                close(from_tas(s.tas, h, 0.0).unwrap().mach, mach, 1e-12);
            }
        }
    }

    #[test]
    fn impact_pressure_is_continuous_across_mach_one() {
        let below = impact_pressure(0.999_999, 101_325.0).unwrap();
        let above = impact_pressure(1.000_001, 101_325.0).unwrap();
        close(below, above, 1.0);
        // Mach 1: qc/p = 0.8929.
        close(impact_pressure(1.0, 1.0).unwrap(), 0.892_9, 1e-4);
        // Mach 2: the stagnation-pressure ratio across the normal shock is 5.640, so qc/p = 4.640.
        close(impact_pressure(2.0, 1.0).unwrap(), 4.640, 1e-3);
    }

    #[test]
    fn errors() {
        assert!(from_tas(-1.0, 0.0, 0.0).is_err());
        assert!(from_tas(f64::NAN, 0.0, 0.0).is_err());
        assert!(from_tas(100.0, 99_000.0, 0.0).is_err());
        assert!(impact_pressure(-1.0, 1.0).is_err());
        assert!(mach_from_impact(-1.0, 1.0).is_err());
        assert!(mach_from_impact(1e30, 1.0).is_err());
    }
}
