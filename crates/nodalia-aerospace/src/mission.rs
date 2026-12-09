// SPDX-License-Identifier: MIT OR Apache-2.0
//! Interplanetary transfer search ("porkchop" plots): for each pair of departure and arrival dates,
//! the heliocentric Lambert arc between the two planets and the hyperbolic excess speeds it needs
//! at each end. The planet positions come from [`crate::ephemeris`], so the maturity of the
//! results is that of a low-precision ephemeris: good for choosing a launch window, not for
//! flying one.

use crate::bodies;
use crate::ephemeris::{planet_state, Planet};
use crate::error::{AeroError, Result};
use crate::lambert::{solve, Direction};
use crate::vec3 as v3;

/// The most date pairs one search accepts (each is a Lambert solve and two ephemeris evaluations).
pub const MAX_PAIRS: usize = 250_000;

/// Hyperbolic excess speeds of the zero-revolution heliocentric transfer from `from` at
/// `jd_dep` to `to` at `jd_arr` (Julian dates, TDB), m/s: `(departure, arrival)`.
pub fn transfer_excess(from: Planet, to: Planet, jd_dep: f64, jd_arr: f64) -> Result<(f64, f64)> {
    if jd_arr <= jd_dep {
        return Err(AeroError::InvalidInput(
            "the arrival date must be after the departure date".into(),
        ));
    }
    let (r1, v1) = planet_state(from, jd_dep)?;
    let (r2, v2) = planet_state(to, jd_arr)?;
    let lam = solve(
        bodies::SUN.mu,
        r1,
        r2,
        (jd_arr - jd_dep) * 86_400.0,
        Direction::Prograde,
    )?;
    Ok((v3::norm(v3::sub(lam.v1, v1)), v3::norm(v3::sub(lam.v2, v2))))
}

/// The search over a grid of dates. The results are `arrivals × departures`, column-major (one
/// column per departure date): the excess speed at departure and the one at arrival, with `NaN`
/// where the arrival is not after the departure or no transfer exists.
pub fn porkchop(
    from: Planet,
    to: Planet,
    departures: &[f64],
    arrivals: &[f64],
) -> Result<(Vec<f64>, Vec<f64>)> {
    if from == to {
        return Err(AeroError::InvalidInput(
            "the departure and arrival bodies are the same; a transfer needs two different bodies"
                .into(),
        ));
    }
    let pairs = departures.len().saturating_mul(arrivals.len());
    if pairs == 0 || pairs > MAX_PAIRS {
        return Err(AeroError::InvalidInput(format!(
            "the search needs between 1 and {MAX_PAIRS} date pairs, got {pairs}"
        )));
    }
    let mut dep_v = Vec::with_capacity(pairs);
    let mut arr_v = Vec::with_capacity(pairs);
    for &d in departures {
        for &a in arrivals {
            match transfer_excess(from, to, d, a) {
                Ok((vd, va)) => {
                    dep_v.push(vd);
                    arr_v.push(va);
                }
                // A date outside the ephemeris is the caller's error; the rest is "no transfer".
                Err(e @ (AeroError::OutOfRange { .. } | AeroError::NonFinite(_))) => return Err(e),
                Err(_) => {
                    dep_v.push(f64::NAN);
                    arr_v.push(f64::NAN);
                }
            }
        }
    }
    Ok((dep_v, arr_v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::julian_date;

    #[test]
    fn earth_mars_2020_window_is_in_the_summer_and_costs_what_the_missions_paid() {
        let jd0 = julian_date(2020, 6, 1, 0, 0, 0.0).unwrap();
        let departures: Vec<f64> = (0..120).map(|k| jd0 + f64::from(k)).collect();
        let arrivals: Vec<f64> = (0..160).map(|k| jd0 + 150.0 + 2.0 * f64::from(k)).collect();
        let (dv, va) = porkchop(Planet::Earth, Planet::Mars, &departures, &arrivals).unwrap();
        let na = arrivals.len();
        let mut best = (f64::INFINITY, 0, 0);
        for (k, v) in dv.iter().enumerate() {
            if v.is_finite() && *v < best.0 {
                best = (*v, k / na, k % na);
            }
        }
        let c3 = (best.0 / 1e3).powi(2);
        // The 2020 launches (Perseverance, Tianwen-1, Hope) left with C3 of 10 to 20 km²/s²; the
        // ideal coplanar Hohmann value is 8.7.
        assert!(c3 > 8.5 && c3 < 20.0, "C3 = {c3}");
        let launch = departures[best.1];
        // Days after 1 June: the window is July and August.
        let offset = launch - jd0;
        assert!(
            (30.0..=92.0).contains(&offset),
            "launch {offset} days after 1 June"
        );
        let tof = arrivals[best.2] - launch;
        assert!(tof > 150.0 && tof < 330.0, "tof = {tof}");
        // The arrival excess at the best point is a few km/s.
        let vinf_arr = va[best.1 * na + best.2] / 1e3;
        assert!(vinf_arr > 1.5 && vinf_arr < 6.0, "{vinf_arr}");
    }

    #[test]
    fn dates_that_cannot_make_a_transfer_are_nan_and_bad_dates_are_errors() {
        let (d, a) = porkchop(
            Planet::Earth,
            Planet::Venus,
            &[2_459_000.5],
            &[2_458_000.5, 2_459_100.5],
        )
        .unwrap();
        assert!(d[0].is_nan() && a[0].is_nan());
        assert!(d[1].is_finite() && d[1] > 1_000.0);
        assert!(porkchop(Planet::Earth, Planet::Venus, &[], &[1.0]).is_err());
        assert!(porkchop(Planet::Earth, Planet::Venus, &[3.0e6], &[3.0e6 + 100.0]).is_err());
        assert!(transfer_excess(Planet::Earth, Planet::Mars, 2_459_000.5, 2_459_000.5).is_err());
    }

    #[test]
    fn a_search_that_is_too_big_is_refused() {
        let dep = vec![2_459_000.5; 600];
        let arr = vec![2_459_300.5; 600];
        assert!(porkchop(Planet::Earth, Planet::Mars, &dep, &arr).is_err());
    }
}
