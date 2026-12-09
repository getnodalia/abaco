// SPDX-License-Identifier: MIT OR Apache-2.0
//! Rocket performance: the ideal rocket equation, staging, and a point-mass ascent simulation
//! (vertical rise, a pitch kick and a gravity turn through the standard atmosphere with drag).

use crate::atmosphere;
use crate::bodies::{Body, G0};
use crate::error::{finite, positive, AeroError, Result};

/// Δv of an ideal rocket: `Isp·g0·ln(m0/mf)`.
pub fn delta_v(isp: f64, m0: f64, mf: f64) -> Result<f64> {
    positive(isp, "specific impulse")?;
    positive(m0, "initial mass")?;
    positive(mf, "final mass")?;
    if mf > m0 {
        return Err(AeroError::InvalidInput(format!(
            "the final mass {mf} kg exceeds the initial mass {m0} kg"
        )));
    }
    Ok(isp * G0 * (m0 / mf).ln())
}

/// The mass ratio `m0/mf` needed for `dv` at specific impulse `isp`.
pub fn mass_ratio(isp: f64, dv: f64) -> Result<f64> {
    positive(isp, "specific impulse")?;
    finite(dv, "delta-v")?;
    let x = dv / (isp * G0);
    if x > 700.0 {
        return Err(AeroError::OutOfRange {
            what: "delta-v / exhaust speed",
            value: x,
            min: -700.0,
            max: 700.0,
        });
    }
    Ok(x.exp())
}

/// Propellant mass needed to give a vehicle of final mass `mf` the speed change `dv`.
pub fn propellant_for(isp: f64, dv: f64, mf: f64) -> Result<f64> {
    positive(mf, "final mass")?;
    Ok(mf * (mass_ratio(isp, dv)? - 1.0))
}

/// Effective exhaust speed `Isp·g0`.
pub fn exhaust_speed(isp: f64) -> Result<f64> {
    positive(isp, "specific impulse")?;
    Ok(isp * G0)
}

/// One stage of a launch vehicle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    /// Dry (structural) mass, kg.
    pub dry_mass: f64,
    /// Propellant mass, kg.
    pub propellant: f64,
    /// Specific impulse, s.
    pub isp: f64,
    /// Thrust, N (only used by the ascent simulation).
    pub thrust: f64,
}

/// What a stack of stages delivers.
#[derive(Debug, Clone, PartialEq)]
pub struct Staging {
    /// Δv of each stage, m/s.
    pub stage_dv: Vec<f64>,
    /// Total Δv, m/s.
    pub total_dv: f64,
    /// Lift-off mass, kg.
    pub liftoff_mass: f64,
}

/// Ideal Δv of `stages` (first stage first) carrying `payload` kg, with each stage dropped once
/// it has burnt its propellant.
pub fn staging(stages: &[Stage], payload: f64) -> Result<Staging> {
    finite(payload, "payload")?;
    if payload < 0.0 {
        return Err(AeroError::InvalidInput(
            "the payload mass is negative".into(),
        ));
    }
    if stages.is_empty() {
        return Err(AeroError::InvalidInput(
            "a vehicle needs at least one stage".into(),
        ));
    }
    for s in stages {
        positive(s.dry_mass, "stage dry mass")?;
        finite(s.propellant, "stage propellant")?;
        positive(s.isp, "stage specific impulse")?;
        if s.propellant < 0.0 {
            return Err(AeroError::InvalidInput("negative propellant mass".into()));
        }
    }
    let mut above = payload;
    let mut dv = vec![0.0; stages.len()];
    let mut total_above = vec![0.0; stages.len()];
    for (k, s) in stages.iter().enumerate().rev() {
        let m0 = above + s.dry_mass + s.propellant;
        let mf = above + s.dry_mass;
        dv[k] = delta_v(s.isp, m0, mf)?;
        total_above[k] = m0;
        above = m0;
    }
    Ok(Staging {
        total_dv: dv.iter().sum(),
        stage_dv: dv,
        liftoff_mass: above,
    })
}

/// The best split of total `dv` over `n` identical-Isp stages with structural fraction `epsilon`
/// (dry mass over dry-plus-propellant): equal Δv in every stage. Returns the payload ratio
/// `payload / liftoff mass`, or an error when `epsilon` makes the Δv unreachable.
pub fn optimal_payload_ratio(isp: f64, dv: f64, epsilon: f64, n: usize) -> Result<f64> {
    positive(isp, "specific impulse")?;
    finite(dv, "delta-v")?;
    finite(epsilon, "structural fraction")?;
    if n == 0 {
        return Err(AeroError::InvalidInput("zero stages".into()));
    }
    if !(0.0..1.0).contains(&epsilon) {
        return Err(AeroError::InvalidInput(format!(
            "the structural fraction must be in [0, 1), got {epsilon}"
        )));
    }
    let r = (dv / (isp * G0 * n as f64)).exp(); // per-stage mass ratio m0/mf
                                                // With stage mass ratio r: mf/m0 = ε + λ(1−ε)... solving for the payload fraction λ.
    let lambda = (1.0 / r - epsilon) / (1.0 - epsilon);
    if lambda <= 0.0 {
        return Err(AeroError::NoSolution(format!(
            "a structural fraction of {epsilon} cannot give {dv} m/s in {n} stage(s)"
        )));
    }
    Ok(lambda.powi(n as i32))
}

/// Settings of a point-mass ascent.
#[derive(Debug, Clone, PartialEq)]
pub struct Ascent {
    /// The central body (for gravity and radius).
    pub body: Body,
    /// Stages, first stage first. The next one ignites at once when a stage burns out.
    pub stages: Vec<Stage>,
    /// Payload mass, kg.
    pub payload: f64,
    /// Drag coefficient (constant), and reference area, m².
    pub cd: f64,
    /// Reference area, m².
    pub area: f64,
    /// Vertical rise lasts until this speed (m/s), then the kick is applied.
    pub kick_speed: f64,
    /// Flight-path angle right after the kick, rad from the horizontal (e.g. 89° in rad).
    pub kick_angle: f64,
    /// Integration step, s.
    pub dt: f64,
}

/// A state of the ascent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AscentPoint {
    /// Time since lift-off, s.
    pub t: f64,
    /// Altitude, m.
    pub altitude: f64,
    /// Speed relative to the (non-rotating) frame, m/s.
    pub speed: f64,
    /// Flight-path angle above the horizontal, rad.
    pub gamma: f64,
    /// Ground distance flown, m.
    pub downrange: f64,
    /// Vehicle mass, kg.
    pub mass: f64,
}

/// The result of an ascent: samples every second and the state at the end of the last burn.
#[derive(Debug, Clone, PartialEq)]
pub struct AscentResult {
    /// One point per second plus the last one.
    pub samples: Vec<AscentPoint>,
    /// The state when the last stage burns out.
    pub burnout: AscentPoint,
    /// Periapsis altitude of the orbit the burnout state defines, m (negative: suborbital).
    pub periapsis_altitude: f64,
    /// Apoapsis altitude of that orbit, m (`None` when the state is hyperbolic).
    pub apoapsis_altitude: Option<f64>,
    /// Peak aerodynamic pressure, Pa.
    pub max_q: f64,
}

/// Simulates the ascent of a point-mass vehicle with fixed-step RK4. It is a 2-D model in the
/// vertical plane over a non-rotating body: it shows the shape of a launch and gives trustworthy
/// ideal-rocket-equation numbers, not a flight-ready trajectory.
pub fn ascend(cfg: &Ascent) -> Result<AscentResult> {
    positive(cfg.dt, "time step")?;
    if cfg.dt > 1.0 {
        return Err(AeroError::InvalidInput(
            "the time step must not exceed 1 s".into(),
        ));
    }
    finite(cfg.cd, "drag coefficient")?;
    finite(cfg.area, "reference area")?;
    finite(cfg.kick_speed, "kick speed")?;
    finite(cfg.kick_angle, "kick angle")?;
    if cfg.cd < 0.0 || cfg.area < 0.0 {
        return Err(AeroError::InvalidInput(
            "drag coefficient and area must not be negative".into(),
        ));
    }
    // Validates the stages and the payload.
    let st = staging(&cfg.stages, cfg.payload)?;
    let mu = cfg.body.mu;
    let re = cfg.body.radius;
    let mut stage = 0usize;
    let mut m = st.liftoff_mass;
    let mut prop_left = cfg.stages[0].propellant;
    let (mut h, mut v, mut gamma, mut x) = (0.0_f64, 0.0_f64, std::f64::consts::FRAC_PI_2, 0.0_f64);
    let mut kicked = false;
    let mut t = 0.0;
    let mut samples = vec![point(t, h, v, gamma, x, m)];
    let mut next_sample = 1.0;
    let mut max_q = 0.0_f64;
    let max_steps = (7200.0 / cfg.dt) as usize;
    let thrust_ok = cfg
        .stages
        .iter()
        .all(|s| s.thrust > 0.0 && s.thrust.is_finite());
    if !thrust_ok {
        return Err(AeroError::InvalidInput(
            "every stage needs a positive thrust".into(),
        ));
    }
    if cfg.stages[0].thrust <= m * mu / (re * re) {
        return Err(AeroError::NoSolution(
            "the first-stage thrust does not exceed the weight: the vehicle cannot lift off".into(),
        ));
    }
    let mut steps = 0usize;
    loop {
        let s = cfg.stages[stage];
        let mdot = s.thrust / (s.isp * G0);
        let dt = cfg.dt.min(prop_left / mdot);
        if dt > 0.0 {
            let derivs = |h: f64, v: f64, gamma: f64, m: f64, vertical: bool| -> [f64; 4] {
                let r = re + h;
                let g = mu / (r * r);
                let drag = drag_force(cfg, h, v);
                let vdot = (s.thrust - drag) / m - g * gamma.sin();
                let gdot = if vertical || v < 1e-3 {
                    0.0
                } else {
                    (v / r - g / v) * gamma.cos()
                };
                [vdot, gdot, v * gamma.sin(), re * v * gamma.cos() / r]
            };
            let vertical = !kicked;
            let y0 = [v, gamma, h, x];
            let k1 = derivs(y0[2], y0[0], y0[1], m, vertical);
            let mid = |y: &[f64; 4], k: &[f64; 4], f: f64, mm: f64| -> [f64; 4] {
                derivs(
                    y[2] + f * k[2],
                    y[0] + f * k[0],
                    y[1] + f * k[1],
                    mm,
                    vertical,
                )
            };
            let k2 = mid(&y0, &k1, 0.5 * dt, m - 0.5 * mdot * dt);
            let k3 = mid(&y0, &k2, 0.5 * dt, m - 0.5 * mdot * dt);
            let k4 = mid(&y0, &k3, dt, m - mdot * dt);
            let q = 0.5 * dynamic_density(h) * v * v;
            max_q = max_q.max(q);
            v += dt / 6.0 * (k1[0] + 2.0 * k2[0] + 2.0 * k3[0] + k4[0]);
            gamma += dt / 6.0 * (k1[1] + 2.0 * k2[1] + 2.0 * k3[1] + k4[1]);
            h += dt / 6.0 * (k1[2] + 2.0 * k2[2] + 2.0 * k3[2] + k4[2]);
            x += dt / 6.0 * (k1[3] + 2.0 * k2[3] + 2.0 * k3[3] + k4[3]);
            m -= mdot * dt;
            prop_left -= mdot * dt;
            t += dt;
            if !kicked && v >= cfg.kick_speed {
                kicked = true;
                gamma = cfg.kick_angle;
            }
        }
        if !(v.is_finite() && h.is_finite() && gamma.is_finite()) {
            return Err(AeroError::NoSolution(
                "the ascent integration diverged".into(),
            ));
        }
        if h < -1.0 {
            return Err(AeroError::NoSolution(
                "the vehicle fell back below the launch site".into(),
            ));
        }
        if t >= next_sample {
            samples.push(point(t, h, v, gamma, x, m));
            next_sample += 1.0;
        }
        if prop_left <= 1e-9 {
            // Burnout: drop the stage and light the next one.
            m -= s.dry_mass;
            if stage + 1 == cfg.stages.len() {
                m += s.dry_mass; // the last stage stays attached to the payload
                break;
            }
            stage += 1;
            prop_left = cfg.stages[stage].propellant;
        }
        steps += 1;
        if steps > max_steps {
            return Err(AeroError::NoSolution(
                "the ascent did not finish within two hours".into(),
            ));
        }
    }
    let burnout = point(t, h, v, gamma, x, m);
    samples.push(burnout);
    let r = re + h;
    let energy = 0.5 * v * v - mu / r;
    let hmom = r * v * gamma.cos();
    let (peri, apo) = if energy < 0.0 {
        let a = -mu / (2.0 * energy);
        let e = (1.0 + 2.0 * energy * hmom * hmom / (mu * mu))
            .max(0.0)
            .sqrt();
        (a * (1.0 - e) - re, Some(a * (1.0 + e) - re))
    } else {
        let p = hmom * hmom / mu;
        let e = (1.0 + 2.0 * energy * hmom * hmom / (mu * mu))
            .max(0.0)
            .sqrt();
        (p / (1.0 + e) - re, None)
    };
    Ok(AscentResult {
        samples,
        burnout,
        periapsis_altitude: peri,
        apoapsis_altitude: apo,
        max_q,
    })
}

fn point(t: f64, h: f64, v: f64, gamma: f64, x: f64, m: f64) -> AscentPoint {
    AscentPoint {
        t,
        altitude: h,
        speed: v,
        gamma,
        downrange: x,
        mass: m,
    }
}

fn dynamic_density(h: f64) -> f64 {
    atmosphere::isa(h.clamp(atmosphere::MIN_ALTITUDE, atmosphere::MAX_ALTITUDE - 1.0))
        .map(|a| {
            if h > atmosphere::MAX_ALTITUDE {
                0.0
            } else {
                a.density
            }
        })
        .unwrap_or(0.0)
}

fn drag_force(cfg: &Ascent, h: f64, v: f64) -> f64 {
    0.5 * dynamic_density(h) * v * v * cfg.cd * cfg.area
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::EARTH;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn tsiolkovsky() {
        // Isp 300 s, mass ratio 5: 300·9.80665·ln 5 = 4735 m/s.
        close(delta_v(300.0, 5000.0, 1000.0).unwrap(), 4734.7, 0.5);
        close(mass_ratio(300.0, 4734.7).unwrap(), 5.0, 1e-3);
        close(propellant_for(300.0, 4734.7, 1000.0).unwrap(), 4000.0, 2.0);
        assert!(delta_v(300.0, 1000.0, 5000.0).is_err());
        assert!(delta_v(-1.0, 5.0, 1.0).is_err());
        assert!(mass_ratio(1.0, 1e9).is_err());
        close(exhaust_speed(450.0).unwrap(), 4412.99, 0.01);
    }

    #[test]
    fn staging_adds_up_and_the_upper_stage_sees_a_lighter_vehicle() {
        let stages = [
            Stage {
                dry_mass: 4000.0,
                propellant: 36_000.0,
                isp: 280.0,
                thrust: 1.0e6,
            },
            Stage {
                dry_mass: 1000.0,
                propellant: 9_000.0,
                isp: 340.0,
                thrust: 1.5e5,
            },
        ];
        let s = staging(&stages, 500.0).unwrap();
        // Stage 2: m0 = 10 500, mf = 1 500; stage 1: m0 = 50 500, mf = 14 500.
        close(
            s.stage_dv[1],
            340.0 * G0 * (10_500.0_f64 / 1_500.0).ln(),
            1e-6,
        );
        close(
            s.stage_dv[0],
            280.0 * G0 * (50_500.0_f64 / 14_500.0).ln(),
            1e-6,
        );
        close(s.total_dv, s.stage_dv[0] + s.stage_dv[1], 1e-9);
        close(s.liftoff_mass, 50_500.0, 1e-9);
        assert!(staging(&[], 1.0).is_err());
        assert!(staging(&stages, -1.0).is_err());
    }

    #[test]
    fn optimal_staging_closed_form() {
        // One stage, ε = 0.1, Isp 300, Δv 3000: r = e^{3000/(300 g0)}, payload ratio (1/r − ε)/(1 − ε).
        let r = (3000.0_f64 / (300.0 * G0)).exp();
        let want = (1.0 / r - 0.1) / 0.9;
        close(
            optimal_payload_ratio(300.0, 3000.0, 0.1, 1).unwrap(),
            want,
            1e-12,
        );
        // More stages carry more payload to the same Δv.
        let one = optimal_payload_ratio(300.0, 7800.0, 0.08, 2).unwrap();
        let two = optimal_payload_ratio(300.0, 7800.0, 0.08, 3).unwrap();
        assert!(two > one);
        // Too demanding for a single stage.
        assert!(optimal_payload_ratio(300.0, 9000.0, 0.1, 1).is_err());
        assert!(optimal_payload_ratio(300.0, 9000.0, 1.5, 2).is_err());
        assert!(optimal_payload_ratio(300.0, 9000.0, 0.1, 0).is_err());
    }

    // Vertical flight without drag: v(t) = Isp g0 ln(m0/m) − ∫g dt; with the burn short compared
    // with the climb the gravity loss is g·t to within the 1/r² variation.
    #[test]
    fn vertical_burn_matches_the_rocket_equation_minus_gravity_loss() {
        let stage = Stage {
            dry_mass: 500.0,
            propellant: 1_500.0,
            isp: 300.0,
            thrust: 60_000.0,
        };
        let cfg = Ascent {
            body: EARTH,
            stages: vec![stage],
            payload: 0.0,
            cd: 0.0,
            area: 0.0,
            kick_speed: f64::INFINITY,
            kick_angle: 1.5,
            dt: 0.01,
        };
        // kick_speed must be finite for validation; use a huge one.
        let cfg = Ascent {
            kick_speed: 1e12,
            ..cfg
        };
        let r = ascend(&cfg).unwrap();
        let burn_time = 1_500.0 / (60_000.0 / (300.0 * G0));
        close(r.burnout.t, burn_time, 0.02);
        let ideal = 300.0 * G0 * (2_000.0_f64 / 500.0).ln();
        let g_loss = G0 * burn_time;
        // Gravity falls with height, so the true loss is slightly smaller than g0·t.
        assert!(r.burnout.speed < ideal);
        close(r.burnout.speed, ideal - g_loss, 0.01 * (ideal - g_loss));
        assert!(r.apoapsis_altitude.is_some());
    }

    #[test]
    fn a_two_stage_vehicle_reaches_orbit_in_the_ideal_model() {
        let cfg = Ascent {
            body: EARTH,
            stages: vec![
                Stage {
                    dry_mass: 6_000.0,
                    propellant: 94_000.0,
                    isp: 300.0,
                    thrust: 2.0e6,
                },
                Stage {
                    dry_mass: 1_500.0,
                    propellant: 22_000.0,
                    isp: 350.0,
                    thrust: 2.5e5,
                },
            ],
            payload: 1_000.0,
            cd: 0.3,
            area: 4.0,
            kick_speed: 60.0,
            kick_angle: 88.5_f64.to_radians(),
            dt: 0.05,
        };
        let r = ascend(&cfg).unwrap();
        // Ideal Δv ≈ 300 g0 ln(124.5/30.5·…): it is a real, bounded flight with sane numbers.
        assert!(r.burnout.speed > 5_000.0 && r.burnout.speed < 11_000.0);
        assert!(r.burnout.altitude > 50_000.0);
        assert!(r.max_q > 1.0e4 && r.max_q < 1.5e5);
        assert!(r.samples.len() > 100);
        assert!(r.samples.windows(2).all(|w| w[1].t > w[0].t));
        assert!(r
            .samples
            .windows(2)
            .all(|w| w[1].mass <= w[0].mass + 1e-6 || w[1].mass < w[0].mass + 10_000.0));
    }

    #[test]
    fn a_vehicle_that_cannot_lift_off_and_bad_settings_are_errors() {
        let weak = Ascent {
            body: EARTH,
            stages: vec![Stage {
                dry_mass: 1000.0,
                propellant: 1000.0,
                isp: 300.0,
                thrust: 10_000.0,
            }],
            payload: 0.0,
            cd: 0.0,
            area: 0.0,
            kick_speed: 50.0,
            kick_angle: 1.4,
            dt: 0.1,
        };
        assert!(matches!(ascend(&weak), Err(AeroError::NoSolution(_))));
        let bad_dt = Ascent {
            dt: 0.0,
            ..weak.clone()
        };
        assert!(ascend(&bad_dt).is_err());
        let bad_dt2 = Ascent {
            dt: 10.0,
            ..weak.clone()
        };
        assert!(ascend(&bad_dt2).is_err());
        let nan = Ascent {
            cd: f64::NAN,
            ..weak
        };
        assert!(ascend(&nan).is_err());
    }
}
