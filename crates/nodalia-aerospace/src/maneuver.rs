// SPDX-License-Identifier: MIT OR Apache-2.0
//! Impulsive orbital maneuvers between circular orbits: Hohmann and bi-elliptic transfers, plane
//! changes (alone and combined), patched-conic interplanetary transfers and the burns that go with
//! them. All speeds are m/s, radii m, times s.

use crate::error::{finite, positive, AeroError, Result};
use std::f64::consts::PI;

/// A two-burn transfer between circular orbits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hohmann {
    /// First burn, signed along the velocity (positive when raising the orbit).
    pub dv1: f64,
    /// Second burn, signed along the velocity.
    pub dv2: f64,
    /// Total cost `|dv1| + |dv2|`.
    pub total: f64,
    /// Transfer time (half the transfer ellipse's period).
    pub time: f64,
    /// Semi-major axis of the transfer ellipse.
    pub a_transfer: f64,
}

/// The Hohmann transfer from a circular orbit of radius `r1` to one of radius `r2`, coplanar.
pub fn hohmann(mu: f64, r1: f64, r2: f64) -> Result<Hohmann> {
    positive(mu, "gravitational parameter")?;
    positive(r1, "initial radius")?;
    positive(r2, "final radius")?;
    let a = 0.5 * (r1 + r2);
    let v1c = (mu / r1).sqrt();
    let v2c = (mu / r2).sqrt();
    let dv1 = (mu * (2.0 / r1 - 1.0 / a)).sqrt() - v1c;
    let dv2 = v2c - (mu * (2.0 / r2 - 1.0 / a)).sqrt();
    Ok(Hohmann {
        dv1,
        dv2,
        total: dv1.abs() + dv2.abs(),
        time: PI * (a.powi(3) / mu).sqrt(),
        a_transfer: a,
    })
}

/// A three-burn bi-elliptic transfer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiElliptic {
    /// Burn at `r1` onto the first ellipse.
    pub dv1: f64,
    /// Burn at the intermediate apoapsis `rb` onto the second ellipse.
    pub dv2: f64,
    /// Burn at `r2` to circularise.
    pub dv3: f64,
    /// Total cost.
    pub total: f64,
    /// Total transfer time.
    pub time: f64,
}

/// The bi-elliptic transfer from `r1` to `r2` through the intermediate apoapsis `rb`
/// (which must be at least `max(r1, r2)`).
pub fn bielliptic(mu: f64, r1: f64, r2: f64, rb: f64) -> Result<BiElliptic> {
    positive(mu, "gravitational parameter")?;
    positive(r1, "initial radius")?;
    positive(r2, "final radius")?;
    positive(rb, "intermediate apoapsis")?;
    if rb < r1.max(r2) {
        return Err(AeroError::InvalidInput(format!(
            "the intermediate apoapsis {rb} m must be at least the larger orbit radius {} m",
            r1.max(r2)
        )));
    }
    let a1 = 0.5 * (r1 + rb);
    let a2 = 0.5 * (r2 + rb);
    let dv1 = (mu * (2.0 / r1 - 1.0 / a1)).sqrt() - (mu / r1).sqrt();
    let dv2 = (mu * (2.0 / rb - 1.0 / a2)).sqrt() - (mu * (2.0 / rb - 1.0 / a1)).sqrt();
    let dv3 = (mu / r2).sqrt() - (mu * (2.0 / r2 - 1.0 / a2)).sqrt();
    Ok(BiElliptic {
        dv1,
        dv2,
        dv3,
        total: dv1.abs() + dv2.abs() + dv3.abs(),
        time: PI * ((a1.powi(3) / mu).sqrt() + (a2.powi(3) / mu).sqrt()),
    })
}

/// The speed change of a pure plane change of `di` radians at orbital speed `v`.
pub fn plane_change(v: f64, di: f64) -> Result<f64> {
    positive(v, "speed")?;
    finite(di, "inclination change")?;
    Ok(2.0 * v * (di.abs() / 2.0).sin())
}

/// The cheapest single burn that changes both the speed from `v1` to `v2` and the plane by `di`.
pub fn combined_plane_change(v1: f64, v2: f64, di: f64) -> Result<f64> {
    positive(v1, "initial speed")?;
    positive(v2, "final speed")?;
    finite(di, "inclination change")?;
    Ok((v1 * v1 + v2 * v2 - 2.0 * v1 * v2 * di.cos())
        .max(0.0)
        .sqrt())
}

/// A Hohmann transfer with the inclination change `di` folded into the apoapsis burn (the
/// cheaper place when raising an orbit, where the speed is lowest). Returns the same shape as
/// [`hohmann`] with the second burn replaced by the combined magnitude in `dv2`.
pub fn hohmann_with_plane_change(mu: f64, r1: f64, r2: f64, di: f64) -> Result<Hohmann> {
    let h = hohmann(mu, r1, r2)?;
    let a = h.a_transfer;
    // Burn where the transfer ellipse meets the orbit it is not leaving: the far end of the arc.
    let (r_far, v_arc, v_orbit) = if r2 >= r1 {
        (r2, (mu * (2.0 / r2 - 1.0 / a)).sqrt(), (mu / r2).sqrt())
    } else {
        (r1, (mu * (2.0 / r1 - 1.0 / a)).sqrt(), (mu / r1).sqrt())
    };
    let _ = r_far;
    let combined = combined_plane_change(v_arc, v_orbit, di)?;
    if r2 >= r1 {
        Ok(Hohmann {
            dv2: combined,
            total: h.dv1.abs() + combined,
            ..h
        })
    } else {
        // Lowering: the plane change belongs to the first burn at the larger orbit.
        let first = combined_plane_change((mu / r1).sqrt(), v_arc, di)?;
        Ok(Hohmann {
            dv1: first,
            total: first + h.dv2.abs(),
            ..h
        })
    }
}

/// Heliocentric Hohmann transfer between two circular, coplanar planetary orbits, in the
/// patched-conic approximation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interplanetary {
    /// Hyperbolic excess speed leaving the departure planet.
    pub v_inf_departure: f64,
    /// Hyperbolic excess speed arriving at the target.
    pub v_inf_arrival: f64,
    /// Flight time, s.
    pub time: f64,
    /// Phase angle the target must lead the departure planet by at departure, rad.
    pub phase_angle: f64,
    /// Synodic period of the two planets, s.
    pub synodic_period: f64,
}

/// Patched-conic Hohmann transfer around a star with gravitational parameter `mu_sun` between
/// circular orbits of radius `r1` (departure) and `r2` (target).
pub fn interplanetary_hohmann(mu_sun: f64, r1: f64, r2: f64) -> Result<Interplanetary> {
    let h = hohmann(mu_sun, r1, r2)?;
    let (n1, n2) = ((mu_sun / r1.powi(3)).sqrt(), (mu_sun / r2.powi(3)).sqrt());
    let phase = n2.mul_add(-h.time, PI);
    let synodic = if (n1 - n2).abs() > 0.0 {
        2.0 * PI / (n1 - n2).abs()
    } else {
        f64::INFINITY
    };
    Ok(Interplanetary {
        v_inf_departure: h.dv1.abs(),
        v_inf_arrival: h.dv2.abs(),
        time: h.time,
        phase_angle: phase,
        synodic_period: synodic,
    })
}

/// The burn from a circular parking orbit of radius `r_park` around a planet (gravitational
/// parameter `mu`) that leaves on a hyperbola with excess speed `v_inf`. The same magnitude
/// captures into that orbit when arriving with `v_inf` (periapsis burn).
pub fn escape_burn(mu: f64, r_park: f64, v_inf: f64) -> Result<f64> {
    positive(mu, "gravitational parameter")?;
    positive(r_park, "parking-orbit radius")?;
    finite(v_inf, "excess speed")?;
    Ok((v_inf * v_inf + 2.0 * mu / r_park).sqrt() - (mu / r_park).sqrt())
}

/// Radius of a body's sphere of influence about a primary: `a (m/M)^{2/5}`.
pub fn sphere_of_influence(a: f64, mu_body: f64, mu_primary: f64) -> Result<f64> {
    positive(a, "orbital radius")?;
    positive(mu_body, "body gravitational parameter")?;
    positive(mu_primary, "primary gravitational parameter")?;
    Ok(a * (mu_body / mu_primary).powf(0.4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::{EARTH, MARS, SUN};

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn leo_to_geo_hohmann() {
        // 300 km circular parking orbit to the geostationary radius 42 164 km:
        // Δv1 ≈ 2.426 km/s, Δv2 ≈ 1.467 km/s, flight time ≈ 5.28 h (textbook values).
        let h = hohmann(EARTH.mu, 6_678_137.0, 42_164_000.0).unwrap();
        close(h.dv1, 2426.0, 5.0);
        close(h.dv2, 1467.0, 5.0);
        close(h.total, 3893.0, 8.0);
        close(h.time / 3600.0, 5.28, 0.02);
    }

    #[test]
    fn hohmann_down_has_negative_burns_and_equal_cost() {
        let up = hohmann(EARTH.mu, 7.0e6, 4.0e7).unwrap();
        let down = hohmann(EARTH.mu, 4.0e7, 7.0e6).unwrap();
        assert!(down.dv1 < 0.0 && down.dv2 < 0.0);
        close(up.total, down.total, 1e-6);
        close(up.time, down.time, 1e-6);
        assert_eq!(hohmann(EARTH.mu, 7.0e6, 7.0e6).unwrap().total, 0.0);
    }

    #[test]
    fn bielliptic_beats_hohmann_only_beyond_a_radius_ratio_of_about_15_6() {
        let r1 = 7.0e6;
        // Ratio 10: Hohmann is cheaper than even a very high bi-elliptic.
        let h10 = hohmann(EARTH.mu, r1, 10.0 * r1).unwrap().total;
        let b10 = bielliptic(EARTH.mu, r1, 10.0 * r1, 1.0e4 * r1)
            .unwrap()
            .total;
        assert!(h10 < b10);
        // Ratio 20: bi-elliptic wins.
        let h20 = hohmann(EARTH.mu, r1, 20.0 * r1).unwrap().total;
        let b20 = bielliptic(EARTH.mu, r1, 20.0 * r1, 1.0e3 * r1)
            .unwrap()
            .total;
        assert!(b20 < h20);
        // With rb = r2 the bi-elliptic degenerates into the Hohmann transfer.
        let b = bielliptic(EARTH.mu, r1, 3.0 * r1, 3.0 * r1).unwrap();
        close(
            b.total,
            hohmann(EARTH.mu, r1, 3.0 * r1).unwrap().total,
            1e-6,
        );
        assert!(bielliptic(EARTH.mu, r1, 3.0 * r1, 2.0 * r1).is_err());
    }

    #[test]
    fn plane_changes() {
        // 28.5° at geostationary speed 3.0747 km/s.
        close(
            plane_change(3074.7, 28.5_f64.to_radians()).unwrap(),
            1513.0,
            3.0,
        );
        assert_eq!(plane_change(7000.0, 0.0).unwrap(), 0.0);
        // Combined with equal speeds it is the pure plane change; with di = 0 it is |Δv|.
        close(
            combined_plane_change(3000.0, 3000.0, 0.3).unwrap(),
            plane_change(3000.0, 0.3).unwrap(),
            1e-9,
        );
        close(
            combined_plane_change(3000.0, 4000.0, 0.0).unwrap(),
            1000.0,
            1e-9,
        );
        // Splitting the inclination between two burns never costs more than doing it all at once
        // in the cheap place, and a combined burn beats separate burns.
        let h = hohmann(EARTH.mu, 6_678_137.0, 42_164_000.0).unwrap();
        let hc =
            hohmann_with_plane_change(EARTH.mu, 6_678_137.0, 42_164_000.0, 28.5_f64.to_radians())
                .unwrap();
        assert!(hc.total < h.total + plane_change(3074.7, 28.5_f64.to_radians()).unwrap());
        assert!(hc.total > h.total);
        assert!(plane_change(-1.0, 0.1).is_err());
        assert!(plane_change(1.0, f64::NAN).is_err());
    }

    #[test]
    fn earth_to_mars() {
        // Textbook: v∞ at departure 2.943 km/s, at arrival 2.648 km/s, 258.8 days,
        // synodic period 779.9 days, departure burn from a 300 km orbit ≈ 3.6 km/s.
        let r_earth = 1.495_978_707e11;
        let r_mars = 2.2794e11;
        let t = interplanetary_hohmann(SUN.mu, r_earth, r_mars).unwrap();
        close(t.v_inf_departure, 2943.0, 10.0);
        close(t.v_inf_arrival, 2648.0, 10.0);
        close(t.time / 86_400.0, 258.8, 0.5);
        close(t.synodic_period / 86_400.0, 779.9, 2.0);
        close(t.phase_angle.to_degrees(), 44.4, 0.5);
        let burn = escape_burn(EARTH.mu, 6_678_137.0, t.v_inf_departure).unwrap();
        close(burn, 3590.0, 30.0);
        // Capture into a 300 km circular Mars orbit costs less than leaving Earth did.
        let capture = escape_burn(MARS.mu, MARS.radius + 300e3, t.v_inf_arrival).unwrap();
        assert!(capture > 1500.0 && capture < 3000.0);
    }

    #[test]
    fn sphere_of_influence_of_the_earth() {
        // 9.25e8 m about the Sun at 1 AU.
        let r = sphere_of_influence(1.495_978_707e11, EARTH.mu, SUN.mu).unwrap();
        close(r / 1e9, 0.925, 0.01);
    }

    #[test]
    fn maneuvers_reject_nonsense() {
        assert!(hohmann(EARTH.mu, 0.0, 7e6).is_err());
        assert!(hohmann(-1.0, 7e6, 8e6).is_err());
        assert!(hohmann(EARTH.mu, f64::NAN, 8e6).is_err());
        assert!(escape_burn(EARTH.mu, -5.0, 1000.0).is_err());
    }
}
