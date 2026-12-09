// SPDX-License-Identifier: MIT OR Apache-2.0
//! Aircraft performance with a parabolic drag polar `CD = CD0 + K CL²`: stall, best-glide and
//! best-range speeds, Breguet range and endurance, steady climb, level-flight power and thrust
//! required, turn performance, and the classical approximations for the phugoid.

use crate::bodies::G0;
use crate::error::{finite, positive, AeroError, Result};

/// A wing-body described by what performance needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aircraft {
    /// Weight (mass × g0), N.
    pub weight: f64,
    /// Reference wing area, m².
    pub area: f64,
    /// Zero-lift drag coefficient.
    pub cd0: f64,
    /// Induced-drag factor `K = 1/(π e AR)`.
    pub k: f64,
    /// Maximum lift coefficient.
    pub cl_max: f64,
}

impl Aircraft {
    /// Checks every parameter is finite and positive.
    pub fn validate(&self) -> Result<()> {
        positive(self.weight, "weight")?;
        positive(self.area, "wing area")?;
        positive(self.cd0, "CD0")?;
        positive(self.k, "induced-drag factor K")?;
        positive(self.cl_max, "CLmax")?;
        Ok(())
    }

    /// The induced-drag factor from aspect ratio and Oswald efficiency.
    pub fn k_from(aspect_ratio: f64, oswald: f64) -> Result<f64> {
        positive(aspect_ratio, "aspect ratio")?;
        positive(oswald, "Oswald efficiency")?;
        Ok(1.0 / (std::f64::consts::PI * oswald * aspect_ratio))
    }

    /// Weight of a mass in kg.
    pub fn weight_of(mass: f64) -> Result<f64> {
        positive(mass, "mass")?;
        Ok(mass * G0)
    }

    /// Drag coefficient at lift coefficient `cl`.
    pub fn cd(&self, cl: f64) -> f64 {
        self.cd0 + self.k * cl * cl
    }

    /// Stall speed (m/s) in level flight at air density `rho`, load factor `n`.
    pub fn stall_speed(&self, rho: f64, n: f64) -> Result<f64> {
        self.validate()?;
        positive(rho, "density")?;
        positive(n, "load factor")?;
        Ok((2.0 * n * self.weight / (rho * self.area * self.cl_max)).sqrt())
    }

    /// Maximum lift-to-drag ratio `1/(2√(CD0 K))`.
    pub fn max_lift_to_drag(&self) -> Result<f64> {
        self.validate()?;
        Ok(1.0 / (2.0 * (self.cd0 * self.k).sqrt()))
    }

    /// Lift coefficient for best `L/D`: `√(CD0/K)`.
    pub fn cl_best_glide(&self) -> Result<f64> {
        self.validate()?;
        Ok((self.cd0 / self.k).sqrt())
    }

    /// Speed (m/s) in level flight at lift coefficient `cl` and density `rho`.
    pub fn speed_at(&self, cl: f64, rho: f64) -> Result<f64> {
        self.validate()?;
        positive(cl, "lift coefficient")?;
        positive(rho, "density")?;
        Ok((2.0 * self.weight / (rho * self.area * cl)).sqrt())
    }

    /// Drag (N) in level flight at speed `v` and density `rho`.
    pub fn drag(&self, v: f64, rho: f64) -> Result<f64> {
        self.validate()?;
        positive(v, "speed")?;
        positive(rho, "density")?;
        let q = 0.5 * rho * v * v;
        let cl = self.weight / (q * self.area);
        Ok(q * self.area * self.cd(cl))
    }

    /// Power required (W) in level flight at speed `v`.
    pub fn power_required(&self, v: f64, rho: f64) -> Result<f64> {
        Ok(self.drag(v, rho)? * v)
    }

    /// Steady rate of climb (m/s) with thrust `thrust` (N) at speed `v`: `V (T − D)/W`
    /// (small climb angles).
    pub fn rate_of_climb(&self, thrust: f64, v: f64, rho: f64) -> Result<f64> {
        finite(thrust, "thrust")?;
        Ok(v * (thrust - self.drag(v, rho)?) / self.weight)
    }

    /// Steady glide ratio `L/D` achieved at speed `v` (level-flight CL used for the lift).
    pub fn lift_to_drag_at(&self, v: f64, rho: f64) -> Result<f64> {
        Ok(self.weight / self.drag(v, rho)?)
    }

    /// Steady turn at bank angle `phi`: load factor, radius (m) and rate (rad/s) at speed `v`.
    pub fn turn(&self, v: f64, phi: f64) -> Result<(f64, f64, f64)> {
        positive(v, "speed")?;
        finite(phi, "bank angle")?;
        if phi.abs() >= std::f64::consts::FRAC_PI_2 {
            return Err(AeroError::OutOfRange {
                what: "bank angle (rad)",
                value: phi,
                min: -std::f64::consts::FRAC_PI_2,
                max: std::f64::consts::FRAC_PI_2,
            });
        }
        let n = 1.0 / phi.cos();
        let rate = G0 * phi.tan() / v;
        Ok((n, v / rate.abs().max(1e-300), rate))
    }
}

/// Breguet range (m) of a jet: `(V/c)(L/D) ln(W0/W1)`, with `c` the thrust-specific fuel
/// consumption in 1/s (weight of fuel per second per newton of thrust).
pub fn breguet_range_jet(v: f64, tsfc: f64, l_over_d: f64, w0: f64, w1: f64) -> Result<f64> {
    positive(v, "speed")?;
    positive(tsfc, "thrust-specific fuel consumption")?;
    positive(l_over_d, "lift-to-drag ratio")?;
    check_weights(w0, w1)?;
    Ok(v / tsfc * l_over_d * (w0 / w1).ln())
}

/// Breguet range (m) of a propeller aircraft: `(η/(c_p))(L/D) ln(W0/W1)`, with `cp` the
/// power-specific fuel consumption in 1/m (weight of fuel per joule of shaft power).
pub fn breguet_range_prop(eta: f64, cp: f64, l_over_d: f64, w0: f64, w1: f64) -> Result<f64> {
    positive(eta, "propeller efficiency")?;
    positive(cp, "power-specific fuel consumption")?;
    positive(l_over_d, "lift-to-drag ratio")?;
    check_weights(w0, w1)?;
    Ok(eta / cp * l_over_d * (w0 / w1).ln())
}

/// Jet endurance (s) at constant `L/D`: `(1/c)(L/D) ln(W0/W1)`.
pub fn endurance_jet(tsfc: f64, l_over_d: f64, w0: f64, w1: f64) -> Result<f64> {
    positive(tsfc, "thrust-specific fuel consumption")?;
    positive(l_over_d, "lift-to-drag ratio")?;
    check_weights(w0, w1)?;
    Ok(l_over_d / tsfc * (w0 / w1).ln())
}

fn check_weights(w0: f64, w1: f64) -> Result<()> {
    positive(w0, "initial weight")?;
    positive(w1, "final weight")?;
    if w1 > w0 {
        return Err(AeroError::InvalidInput(
            "the final weight exceeds the initial weight".into(),
        ));
    }
    Ok(())
}

/// Lanchester's phugoid approximation for level flight at speed `v` with lift-to-drag ratio
/// `l_over_d`: natural frequency `g√2/V` and damping ratio `1/(√2 L/D)`.
pub fn phugoid(v: f64, l_over_d: f64) -> Result<(f64, f64)> {
    positive(v, "speed")?;
    positive(l_over_d, "lift-to-drag ratio")?;
    Ok((G0 * 2f64.sqrt() / v, 1.0 / (2f64.sqrt() * l_over_d)))
}

/// The short-period approximation from dimensional derivatives `Zα` (m/s², per rad, i.e.
/// `Z_w U0`), `Mα`, `Mq` and `Mα̇` (1/s² and 1/s) at forward speed `u0`: returns
/// `(ωn, ζ)`. Requires a stable pitch stiffness.
pub fn short_period(
    u0: f64,
    z_alpha: f64,
    m_alpha: f64,
    m_q: f64,
    m_alpha_dot: f64,
) -> Result<(f64, f64)> {
    positive(u0, "speed")?;
    for (v, n) in [
        (z_alpha, "Zα"),
        (m_alpha, "Mα"),
        (m_q, "Mq"),
        (m_alpha_dot, "Mα̇"),
    ] {
        finite(v, n)?;
    }
    let wn2 = z_alpha * m_q / u0 - m_alpha;
    if wn2 <= 0.0 {
        return Err(AeroError::NoSolution(
            "the short-period mode is statically unstable (ωn² would be negative)".into(),
        ));
    }
    let wn = wn2.sqrt();
    let zeta = -(z_alpha / u0 + m_q + m_alpha_dot) / (2.0 * wn);
    Ok((wn, zeta))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::RHO0;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    fn light_plane() -> Aircraft {
        // A 1 100 kg four-seat aircraft: S = 16.2 m², AR 7.5, e 0.8, CD0 0.027, CLmax 1.6.
        Aircraft {
            weight: 1100.0 * G0,
            area: 16.2,
            cd0: 0.027,
            k: Aircraft::k_from(7.5, 0.8).unwrap(),
            cl_max: 1.6,
        }
    }

    #[test]
    fn stall_and_best_glide() {
        let a = light_plane();
        // Vs = √(2W/(ρ S CLmax)) = √(2·10 787/(1.225·16.2·1.6)) = 26.1 m/s.
        close(a.stall_speed(RHO0, 1.0).unwrap(), 26.07, 0.05);
        // At n = 2 the stall speed rises by √2.
        close(
            a.stall_speed(RHO0, 2.0).unwrap() / a.stall_speed(RHO0, 1.0).unwrap(),
            2f64.sqrt(),
            1e-12,
        );
        let ld = a.max_lift_to_drag().unwrap();
        close(ld, 1.0 / (2.0 * (0.027 * a.k).sqrt()), 1e-12);
        // At CL* the induced and parasite drags are equal, and L/D there is the maximum.
        let cl = a.cl_best_glide().unwrap();
        close(a.k * cl * cl, a.cd0, 1e-12);
        let v = a.speed_at(cl, RHO0).unwrap();
        close(a.lift_to_drag_at(v, RHO0).unwrap(), ld, 1e-9);
        // Any other speed does worse.
        assert!(a.lift_to_drag_at(v * 1.2, RHO0).unwrap() < ld);
        assert!(a.lift_to_drag_at(v * 0.8, RHO0).unwrap() < ld);
    }

    #[test]
    fn minimum_power_is_slower_than_minimum_drag_by_the_fourth_root_of_three() {
        let a = light_plane();
        let v_md = a.speed_at(a.cl_best_glide().unwrap(), RHO0).unwrap();
        // Minimum power sits at CL = √(3 CD0/K), V_mp = V_md / 3^{1/4}.
        let v_mp = v_md / 3f64.powf(0.25);
        let p = |v: f64| a.power_required(v, RHO0).unwrap();
        assert!(p(v_mp) < p(v_mp * 1.02));
        assert!(p(v_mp) < p(v_mp * 0.98));
    }

    #[test]
    fn climb_and_turn() {
        let a = light_plane();
        let v = 45.0;
        let d = a.drag(v, RHO0).unwrap();
        close(a.rate_of_climb(d, v, RHO0).unwrap(), 0.0, 1e-9);
        assert!(a.rate_of_climb(2.0 * d, v, RHO0).unwrap() > 0.0);
        // 60° bank: n = 2, rate = g tan φ / V.
        let (n, r, w) = a.turn(60.0, 60_f64.to_radians()).unwrap();
        close(n, 2.0, 1e-12);
        close(w, G0 * 3f64.sqrt() / 60.0, 1e-12);
        close(r, 60.0 / w, 1e-9);
        assert!(a.turn(60.0, 2.0).is_err());
    }

    #[test]
    fn breguet() {
        // 800 km/h-ish jet: V = 230 m/s, c = 0.6 /h, L/D = 17, W0/W1 = 1.25 → 230/(0.6/3600)·17·ln 1.25.
        let r = breguet_range_jet(230.0, 0.6 / 3600.0, 17.0, 1.25e5, 1.0e5).unwrap();
        close(
            r / 1e3,
            230.0 / (0.6 / 3600.0) * 17.0 * 1.25_f64.ln() / 1e3,
            1e-6,
        );
        // Propeller form: η = 0.8, cp = 0.5 lb/hp/h in SI ≈ 8.2e-8 /m.
        let p = breguet_range_prop(0.8, 8.2e-8, 12.0, 1.0e4, 9.0e3).unwrap();
        close(p, 0.8 / 8.2e-8 * 12.0 * (10.0_f64 / 9.0).ln(), 1e-3);
        close(
            endurance_jet(1.7e-4, 15.0, 2.0, 1.0).unwrap(),
            15.0 / 1.7e-4 * 2f64.ln(),
            1e-6,
        );
        assert!(breguet_range_jet(230.0, 1e-4, 17.0, 1.0, 2.0).is_err());
        assert!(breguet_range_jet(0.0, 1e-4, 17.0, 2.0, 1.0).is_err());
    }

    #[test]
    fn phugoid_and_short_period() {
        let (w, z) = phugoid(100.0, 15.0).unwrap();
        close(w, 0.138_7, 1e-3);
        close(z, 0.047_1, 1e-3);
        // A short period built to have ωn = 3 rad/s, ζ = 0.5 (u0 = 100, Zα = −200 → Zα/u0 = −2).
        let u0 = 100.0;
        let z_a = -200.0;
        // ωn² = Zα Mq/u0 − Mα with Mq = −1.5, Mα = −(9 − 3) = −6 ... solved below.
        let m_q = -1.5;
        let m_alpha = z_a * m_q / u0 - 9.0;
        let m_ad = -(2.0 * 0.5 * 3.0) - (z_a / u0 + m_q);
        let (wn, ze) = short_period(u0, z_a, m_alpha, m_q, m_ad).unwrap();
        close(wn, 3.0, 1e-12);
        close(ze, 0.5, 1e-12);
        assert!(short_period(u0, z_a, 100.0, m_q, 0.0).is_err());
    }
}
