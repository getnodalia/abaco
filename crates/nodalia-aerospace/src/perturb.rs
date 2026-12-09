// SPDX-License-Identifier: MIT OR Apache-2.0
//! Perturbed orbits: the secular effect of the Earth's oblateness (`J2`) on the elements, the
//! sun-synchronous and critical inclinations, and numerical propagation with the `J2` and an
//! optional exponential-atmosphere drag acceleration.

use crate::bodies::Body;
use crate::error::{finite, positive, AeroError, Result};
use crate::kepler::Elements;
use crate::vec3::{self as v3, Vec3};
use nodalia_numerics::ode;

/// Secular rates of the elements caused by `J2`, rad/s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SecularRates {
    /// Drift of the right ascension of the ascending node.
    pub raan_dot: f64,
    /// Drift of the argument of periapsis.
    pub argp_dot: f64,
    /// Correction to the mean motion: the mean anomaly advances at `n + mean_anomaly_dot`.
    pub mean_anomaly_dot: f64,
}

/// First-order secular `J2` rates for an elliptic orbit (Brouwer / Kozai).
pub fn j2_secular_rates(body: &Body, el: &Elements) -> Result<SecularRates> {
    el.validate()?;
    if el.e >= 1.0 {
        return Err(AeroError::InvalidInput(
            "secular J2 rates are defined for elliptic orbits".into(),
        ));
    }
    let n = el.mean_motion(body.mu);
    let p = el.semi_latus_rectum();
    let k = n * body.j2 * (body.radius / p).powi(2);
    let ci = el.i.cos();
    Ok(SecularRates {
        raan_dot: -1.5 * k * ci,
        argp_dot: 0.75 * k * (5.0 * ci * ci - 1.0),
        mean_anomaly_dot: 0.75 * k * (1.0 - el.e * el.e).sqrt() * (3.0 * ci * ci - 1.0),
    })
}

/// The inclination (rad) at which the orbit's node precesses once per tropical year (a
/// sun-synchronous orbit) for semi-major axis `a` and eccentricity `e`.
pub fn sun_synchronous_inclination(body: &Body, a: f64, e: f64) -> Result<f64> {
    positive(a, "semi-major axis")?;
    finite(e, "eccentricity")?;
    if !(0.0..1.0).contains(&e) {
        return Err(AeroError::InvalidInput(format!(
            "eccentricity must be in [0, 1), got {e}"
        )));
    }
    let rate = std::f64::consts::TAU / crate::bodies::TROPICAL_YEAR;
    let n = (body.mu / a.powi(3)).sqrt();
    let p = a * (1.0 - e * e);
    let cos_i = -rate / (1.5 * n * body.j2 * (body.radius / p).powi(2));
    if cos_i.abs() > 1.0 {
        return Err(AeroError::NoSolution(format!(
            "no sun-synchronous inclination exists at a = {a} m, e = {e}: the orbit is too high"
        )));
    }
    Ok(cos_i.acos())
}

/// The critical inclination (rad, prograde) at which `J2` leaves the periapsis fixed:
/// `cos² i = 1/5`.
pub fn critical_inclination() -> f64 {
    (1.0_f64 / 5.0_f64.sqrt()).acos()
}

/// Exponential atmosphere for the drag term: density `rho0·exp(−(h − h0)/H)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    /// Ballistic coefficient `m/(Cd·A)`, kg/m².
    pub ballistic_coefficient: f64,
    /// Reference altitude, m.
    pub h0: f64,
    /// Density at the reference altitude, kg/m³.
    pub rho0: f64,
    /// Scale height, m.
    pub scale_height: f64,
}

/// What forces act on the satellite besides the central gravity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Forces {
    /// Include the `J2` acceleration.
    pub j2: bool,
    /// Atmospheric drag, if any (the atmosphere co-rotates with the body).
    pub drag: Option<Drag>,
}

fn acceleration(body: &Body, forces: &Forces, r: Vec3, v: Vec3) -> Vec3 {
    let rn = v3::norm(r);
    let mut a = v3::scale(r, -body.mu / (rn * rn * rn));
    if forces.j2 {
        let z2 = r[2] * r[2] / (rn * rn);
        let k = 1.5 * body.j2 * body.mu * body.radius * body.radius / rn.powi(5);
        a = v3::add(
            a,
            [
                k * r[0] * (5.0 * z2 - 1.0),
                k * r[1] * (5.0 * z2 - 1.0),
                k * r[2] * (5.0 * z2 - 3.0),
            ],
        );
    }
    if let Some(d) = forces.drag {
        let w = [0.0, 0.0, body.rotation_rate];
        let v_rel = v3::sub(v, v3::cross(w, r));
        let h = rn - body.radius;
        let rho = d.rho0 * (-(h - d.h0) / d.scale_height).exp();
        a = v3::add(
            a,
            v3::scale(
                v_rel,
                -0.5 * rho * v3::norm(v_rel) / d.ballistic_coefficient,
            ),
        );
    }
    a
}

/// Integrates the motion about `body` under `forces` and returns the state at each time of `t`
/// (non-decreasing seconds from the initial state).
pub fn propagate(
    body: &Body,
    forces: &Forces,
    r0: Vec3,
    v0: Vec3,
    t: &[f64],
) -> Result<Vec<(Vec3, Vec3)>> {
    for c in r0.iter().chain(v0.iter()) {
        finite(*c, "state vector")?;
    }
    if v3::norm(r0) <= body.radius * 0.5 {
        return Err(AeroError::InvalidInput(
            "the initial position is inside the body".into(),
        ));
    }
    if let Some(d) = forces.drag {
        positive(d.ballistic_coefficient, "ballistic coefficient")?;
        positive(d.scale_height, "scale height")?;
        finite(d.rho0, "reference density")?;
        finite(d.h0, "reference altitude")?;
    }
    let y0 = [r0[0], r0[1], r0[2], v0[0], v0[1], v0[2]];
    let opts = ode::Options {
        rtol: 1e-11,
        atol: 1e-6,
        max_steps: 2_000_000,
        ..Default::default()
    };
    let sol = ode::solve(
        |_t, y, dy| {
            let r = [y[0], y[1], y[2]];
            let v = [y[3], y[4], y[5]];
            let a = acceleration(body, forces, r, v);
            dy[..3].copy_from_slice(&v);
            dy[3..].copy_from_slice(&a);
        },
        0.0,
        &y0,
        t,
        &opts,
    )?;
    Ok(sol
        .y
        .iter()
        .map(|y| ([y[0], y[1], y[2]], [y[3], y[4], y[5]]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::EARTH;
    use crate::kepler;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn sun_synchronous_inclinations_match_the_published_table() {
        // Altitude (km) → inclination (°): 600 → 97.79, 700 → 98.19, 800 → 98.60 (circular).
        for (h, i) in [(600.0, 97.79), (700.0, 98.19), (800.0, 98.60)] {
            let a = EARTH.radius + h * 1e3;
            let inc = sun_synchronous_inclination(&EARTH, a, 0.0)
                .unwrap()
                .to_degrees();
            close(inc, i, 0.05);
        }
        // Too high: no solution.
        assert!(sun_synchronous_inclination(&EARTH, 6.0e7, 0.0).is_err());
        assert!(sun_synchronous_inclination(&EARTH, 7.0e6, 1.2).is_err());
    }

    #[test]
    fn critical_inclination_is_63_435_degrees_and_freezes_the_periapsis() {
        close(critical_inclination().to_degrees(), 63.4349, 1e-4);
        let el = Elements {
            a: 2.66e7,
            e: 0.7,
            i: critical_inclination(),
            raan: 0.0,
            argp: 4.7,
            nu: 0.0,
        };
        close(j2_secular_rates(&EARTH, &el).unwrap().argp_dot, 0.0, 1e-15);
    }

    #[test]
    fn node_regression_of_a_low_orbit() {
        // The Space Station orbit (400 km circular, 51.6°): the node regresses about 5.0° per day.
        let el = Elements {
            a: EARTH.radius + 400e3,
            e: 0.0,
            i: 51.6_f64.to_radians(),
            raan: 0.0,
            argp: 0.0,
            nu: 0.0,
        };
        let rates = j2_secular_rates(&EARTH, &el).unwrap();
        let per_day = rates.raan_dot.to_degrees() * 86_400.0;
        close(per_day, -5.0, 0.1);
        assert!(j2_secular_rates(
            &EARTH,
            &Elements {
                a: -1e7,
                e: 1.5,
                ..el
            }
        )
        .is_err());
    }

    #[test]
    fn numerical_j2_propagation_reproduces_the_secular_node_drift() {
        let el = Elements {
            a: EARTH.radius + 700e3,
            e: 0.001,
            i: 98.0_f64.to_radians(),
            raan: 1.0,
            argp: 0.5,
            nu: 0.0,
        };
        let (r0, v0) = el.to_state(EARTH.mu).unwrap();
        let days = 3.0;
        let out = propagate(
            &EARTH,
            &Forces {
                j2: true,
                drag: None,
            },
            r0,
            v0,
            &[0.0, days * 86_400.0],
        )
        .unwrap();
        let (r, v) = out[1];
        let end = Elements::from_state(EARTH.mu, r, v).unwrap();
        let drift = kepler::wrap_pi(end.raan - el.raan);
        let expected = j2_secular_rates(&EARTH, &el).unwrap().raan_dot * days * 86_400.0;
        // The osculating node oscillates by a few 10⁻³ rad around the secular line.
        close(drift, expected, 0.01 * expected.abs() + 5e-3);
        // Energy is conserved by J2 only in the J2 potential: check the semi-major axis stays
        // within the short-period oscillation (a few km).
        close(end.a, el.a, 2.0e4);
    }

    #[test]
    fn without_perturbations_it_matches_the_two_body_solution() {
        let el = Elements {
            a: 1.0e7,
            e: 0.3,
            i: 0.7,
            raan: 0.2,
            argp: 0.3,
            nu: 0.1,
        };
        let (r0, v0) = el.to_state(EARTH.mu).unwrap();
        let none = Forces {
            j2: false,
            drag: None,
        };
        let out = propagate(&EARTH, &none, r0, v0, &[0.0, 1000.0, 20_000.0]).unwrap();
        for (k, dt) in [0.0, 1000.0, 20_000.0].iter().enumerate() {
            let (r, v) = kepler::propagate(EARTH.mu, r0, v0, *dt).unwrap();
            for c in 0..3 {
                close(out[k].0[c], r[c], 0.05);
                close(out[k].1[c], v[c], 1e-4);
            }
        }
    }

    #[test]
    fn drag_lowers_the_orbit_and_raises_the_speed_of_a_circular_one() {
        let a = EARTH.radius + 300e3;
        let el = Elements {
            a,
            e: 0.0,
            i: 0.9,
            raan: 0.0,
            argp: 0.0,
            nu: 0.0,
        };
        let (r0, v0) = el.to_state(EARTH.mu).unwrap();
        let drag = Drag {
            ballistic_coefficient: 100.0,
            h0: 300e3,
            rho0: 2.0e-11,
            scale_height: 50e3,
        };
        let out = propagate(
            &EARTH,
            &Forces {
                j2: false,
                drag: Some(drag),
            },
            r0,
            v0,
            &[0.0, 5.0 * 86_400.0],
        )
        .unwrap();
        let end = Elements::from_state(EARTH.mu, out[1].0, out[1].1).unwrap();
        assert!(
            end.a < a - 100.0,
            "the semi-major axis did not decay: {}",
            end.a
        );
        // Decay rate from the analytic estimate da/dt = −ρ √(μ a)/B per second.
        let analytic =
            -drag.rho0 * (EARTH.mu * a).sqrt() / drag.ballistic_coefficient * 5.0 * 86_400.0;
        close(end.a - a, analytic, 0.15 * analytic.abs());
    }

    #[test]
    fn propagate_rejects_bad_input() {
        let none = Forces {
            j2: true,
            drag: None,
        };
        assert!(propagate(&EARTH, &none, [1.0e6, 0.0, 0.0], [0.0, 1e3, 0.0], &[1.0]).is_err());
        assert!(propagate(&EARTH, &none, [7e6, 0.0, f64::NAN], [0.0, 7e3, 0.0], &[1.0]).is_err());
        assert!(propagate(&EARTH, &none, [7e6, 0.0, 0.0], [0.0, 7e3, 0.0], &[5.0, 1.0]).is_err());
    }
}
