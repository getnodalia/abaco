// SPDX-License-Identifier: MIT OR Apache-2.0
//! Every public entry point must return a result, never panic, whatever numbers it is given
//! (NaN, infinities, zeros, huge and tiny values).
#![allow(clippy::unwrap_used)]

use nodalia_aerospace::{
    airspeed, atmosphere,
    attitude::Quat,
    bodies,
    flight::{Loads, MassProperties},
    frames, kepler, lambert, maneuver, performance, rocket,
    trim::{self, Condition},
};
use proptest::prelude::*;

fn weird() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(0.0),
        Just(-0.0),
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
        Just(f64::MAX),
        Just(f64::MIN_POSITIVE),
        Just(1.0),
        Just(-1.0),
        -1.0e12..1.0e12f64,
        any::<f64>(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn atmosphere_and_airspeed(h in weird(), dt in weird(), v in weird()) {
        let _ = atmosphere::at(h, dt);
        let _ = atmosphere::pressure_altitude(v);
        let _ = atmosphere::density_altitude(v);
        let _ = airspeed::from_tas(v, h, dt);
        let _ = airspeed::from_cas(v, h, dt);
        let _ = airspeed::from_mach(v, h, dt);
        let _ = airspeed::from_eas(v, h, dt);
        let _ = airspeed::impact_pressure(v, h);
        let _ = airspeed::mach_from_impact(v, h);
    }

    #[test]
    fn kepler_family(a in weird(), b in weird(), c in weird(), d in weird(), e in weird(), f in weird()) {
        let _ = kepler::eccentric_from_mean(a, b);
        let _ = kepler::hyperbolic_from_mean(a, b);
        let _ = kepler::mean_from_true(a, b);
        let _ = kepler::true_from_mean(a, b);
        let _ = kepler::propagate(a, [b, c, d], [e, f, c], d);
        let _ = kepler::Elements::from_state(a, [b, c, d], [e, f, a]);
        let el = kepler::Elements { a, e: b, i: c, raan: d, argp: e, nu: f };
        let _ = el.to_state(bodies::EARTH.mu);
        let _ = el.advance(bodies::EARTH.mu, c);
        let _ = el.period(bodies::EARTH.mu);
        let _ = kepler::vis_viva(a, b, c);
        let _ = lambert::solve(a, [b, c, d], [e, f, a], d, lambert::Direction::Prograde);
        let _ = lambert::solve(bodies::EARTH.mu, [7e6, 0.0, 0.0], [b, c, d], e, lambert::Direction::Retrograde);
    }

    #[test]
    fn maneuvers_rockets_and_performance(a in weird(), b in weird(), c in weird(), d in weird()) {
        let _ = maneuver::hohmann(a, b, c);
        let _ = maneuver::bielliptic(a, b, c, d);
        let _ = maneuver::plane_change(a, b);
        let _ = maneuver::combined_plane_change(a, b, c);
        let _ = maneuver::hohmann_with_plane_change(a, b, c, d);
        let _ = maneuver::interplanetary_hohmann(a, b, c);
        let _ = maneuver::escape_burn(a, b, c);
        let _ = rocket::delta_v(a, b, c);
        let _ = rocket::mass_ratio(a, b);
        let _ = rocket::optimal_payload_ratio(a, b, c, 3);
        let _ = performance::breguet_range_jet(a, b, c, d, a);
        let _ = performance::phugoid(a, b);
        let _ = performance::short_period(a, b, c, d, a);
        let plane = performance::Aircraft { weight: a, area: b, cd0: c, k: d, cl_max: a };
        let _ = plane.stall_speed(b, c);
        let _ = plane.drag(a, b);
        let _ = plane.turn(a, b);
    }

    #[test]
    fn frames_and_attitude(a in weird(), b in weird(), c in weird()) {
        let _ = frames::gmst(a);
        let _ = frames::geodetic_to_ecef(frames::Geodetic { lat: a, lon: b, height: c });
        let _ = frames::ecef_to_geodetic([a, b, c]);
        let _ = frames::look_angles(frames::Geodetic { lat: 0.1, lon: 0.2, height: 0.0 }, [a, b, c]);
        let _ = frames::coverage_half_angle(a, b, c);
        let _ = frames::walker_delta(a, b, 6, 3, 1);
        let _ = Quat([a, b, c, a]).normalized();
        let _ = Quat::from_axis_angle([a, b, c], a);
        let _ = Quat::from_euler321(a, b, c);
        let _ = Quat([a, b, c, a]).to_euler321();
    }

    #[test]
    fn trim_never_panics(
        v in weird(), gamma in weird(), turn in weird(), beta in weird(), h in weird(),
        mass in weird(), k in weird(), c0 in weird(), c1 in weird(),
        free in proptest::collection::vec(0usize..6, 0..6),
    ) {
        let mp = MassProperties {
            mass,
            inertia: [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]],
        };
        let cond = Condition { airspeed: v, gamma, turn_rate: turn, beta, altitude: h };
        let controls = [c0, c1, 0.0, 0.0];
        // Loads that are linear in the state and the controls, with whatever gain `k` is.
        let loads = |x: &[f64], u: &[f64]| Loads {
            force: [k * x[0] + u[1], k * x[1], k * x[2] - u[0]],
            moment: [k * x[7], k * x[8] + u[0], k * x[9]],
        };
        let _ = trim::trim(&mp, &cond, &controls, &free, &[], loads);
        let _ = trim::trim(&mp, &cond, &controls, &[0, 1], &[(c0, c1), (-1.0, 1.0)], loads);
    }
}

#[test]
fn walker_rejects_absurd_sizes_without_allocating() {
    assert!(frames::walker_delta(7e6, 1.0, usize::MAX - usize::MAX % 3, 3, 1).is_err());
}
