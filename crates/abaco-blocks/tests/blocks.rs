// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Runs diagrams whose answers are known analytically and checks the solvers, the discrete
//! blocks, the events and the errors.

use abaco_blocks::*;

fn integ(init: f64) -> BlockKind {
    BlockKind::Integrator {
        initial: vec![init],
        lower: None,
        upper: None,
    }
}
fn scope() -> BlockKind {
    BlockKind::Scope { inputs: 1 }
}

/// `x' = -x`, `x(0) = 1`, logged by `scope`.
fn decay(method: Method, step: Option<f64>, rtol: f64) -> Model {
    let mut m = Model::new("decay");
    m.solver = SolverConfig {
        method,
        stop_time: 5.0,
        step,
        rtol,
        atol: rtol * 1e-3,
        ..SolverConfig::default()
    };
    m.add("int", integ(1.0)).unwrap();
    m.add("neg", BlockKind::Gain { gain: -1.0 }).unwrap();
    m.add("scope", scope()).unwrap();
    m.connect(("int", 0), ("neg", 0));
    m.connect(("neg", 0), ("int", 0));
    m.connect(("int", 0), ("scope", 0));
    m
}

fn last(r: &SimResult, name: &str) -> f64 {
    *r.signal(name).unwrap().data.last().unwrap()
}

#[test]
fn fixed_step_methods_converge_with_their_order() {
    // Global error at t = 5 for h = 0.1 against e^-5, and the ratio when h is halved.
    let exact = (-5.0f64).exp();
    for (method, order) in [
        (Method::Euler, 1.0),
        (Method::Heun, 2.0),
        (Method::Bs3, 3.0),
        (Method::Rk4, 4.0),
    ] {
        let e1 = (last(&simulate(&decay(method, Some(0.1), 1e-3)).unwrap(), "scope") - exact).abs();
        let e2 = (last(
            &simulate(&decay(method, Some(0.05), 1e-3)).unwrap(),
            "scope",
        ) - exact)
            .abs();
        let observed = (e1 / e2).log2();
        assert!(
            (observed - order).abs() < 0.35,
            "{method:?}: observed order {observed:.2}, expected {order}"
        );
    }
}

#[test]
fn variable_step_methods_meet_their_tolerance() {
    let exact = (-5.0f64).exp();
    for (method, rtol, bound) in [
        (Method::Dopri5, 1e-8, 1e-8),
        (Method::Bs23, 1e-6, 1e-5),
        (Method::Rosenbrock23, 1e-6, 1e-4),
    ] {
        let r = simulate(&decay(method, None, rtol)).unwrap();
        let err = (last(&r, "scope") - exact).abs();
        assert!(err < bound, "{method:?}: error {err:e}");
        assert!(r.time.windows(2).all(|w| w[1] > w[0]), "time must increase");
        assert_eq!(*r.time.last().unwrap(), 5.0);
    }
}

#[test]
fn second_order_system_matches_the_analytic_step_response() {
    // y'' + 2ζω y' + ω² y = ω² u, with ζ = 0.3, ω = 2: step response in closed form.
    let (zeta, w) = (0.3f64, 2.0f64);
    let mut m = Model::new("tf");
    m.solver = SolverConfig {
        stop_time: 6.0,
        rtol: 1e-9,
        atol: 1e-12,
        ..SolverConfig::default()
    };
    m.add(
        "u",
        BlockKind::Step {
            time: 0.0,
            before: 0.0,
            after: 1.0,
        },
    )
    .unwrap();
    m.add(
        "g",
        BlockKind::TransferFcn {
            num: vec![w * w],
            den: vec![1.0, 2.0 * zeta * w, w * w],
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("u", 0), ("g", 0));
    m.connect(("g", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    let s = r.signal("y").unwrap();
    let wd = w * (1.0 - zeta * zeta).sqrt();
    let mut worst = 0.0f64;
    for (i, &t) in r.time.iter().enumerate() {
        let exact = 1.0 - (-zeta * w * t).exp() * ((wd * t).cos() + zeta * w / wd * (wd * t).sin());
        worst = worst.max((s.row(i)[0] - exact).abs());
    }
    assert!(worst < 1e-7, "worst error {worst:e}");
}

#[test]
fn state_space_and_zero_pole_agree_with_the_transfer_function() {
    // 1/((s+1)(s+2)) three ways.
    let build = |kind: BlockKind| {
        let mut m = Model::new("x");
        m.solver.stop_time = 4.0;
        m.solver.rtol = 1e-9;
        m.solver.atol = 1e-12;
        m.add(
            "u",
            BlockKind::Step {
                time: 0.0,
                before: 0.0,
                after: 1.0,
            },
        )
        .unwrap();
        m.add("g", kind).unwrap();
        m.add("y", scope()).unwrap();
        m.connect(("u", 0), ("g", 0));
        m.connect(("g", 0), ("y", 0));
        simulate(&m).unwrap()
    };
    let tf = build(BlockKind::TransferFcn {
        num: vec![1.0],
        den: vec![1.0, 3.0, 2.0],
    });
    let zp = build(BlockKind::ZeroPole {
        zeros: vec![],
        poles: vec![[-1.0, 0.0], [-2.0, 0.0]],
        gain: 1.0,
    });
    let ss = build(BlockKind::StateSpace {
        a: vec![vec![0.0, 1.0], vec![-2.0, -3.0]],
        b: vec![vec![0.0], vec![1.0]],
        c: vec![vec![1.0, 0.0]],
        d: vec![vec![0.0]],
        x0: vec![],
    });
    // y(t) = 1/2 - e^-t + e^-2t / 2
    let exact = |t: f64| 0.5 - (-t).exp() + 0.5 * (-2.0 * t).exp();
    for r in [&tf, &zp, &ss] {
        let s = r.signal("y").unwrap();
        for (i, &t) in r.time.iter().enumerate() {
            assert!((s.row(i)[0] - exact(t)).abs() < 1e-7);
        }
    }
}

#[test]
fn complex_poles_must_be_conjugate_pairs() {
    let mut m = Model::new("zp");
    m.add("u", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add(
        "g",
        BlockKind::ZeroPole {
            zeros: vec![],
            poles: vec![[-1.0, 2.0]],
            gain: 1.0,
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("u", 0), ("g", 0));
    m.connect(("g", 0), ("y", 0));
    let e = simulate(&m).unwrap_err().to_string();
    assert!(e.contains("conjugate"), "{e}");
}

#[test]
fn stiff_problem_is_cheap_for_the_stiff_solver() {
    // y' = -k (y - cos t); y(0) = 0, k = 10⁴: the explicit method is limited by stability.
    let build = |method| {
        let mut m = Model::new("stiff");
        m.solver = SolverConfig {
            method,
            stop_time: 2.0,
            rtol: 1e-5,
            atol: 1e-8,
            ..SolverConfig::default()
        };
        m.add(
            "clk",
            BlockKind::Sine {
                amplitude: 1.0,
                frequency: 1.0,
                phase: std::f64::consts::FRAC_PI_2,
                bias: 0.0,
            },
        )
        .unwrap();
        m.add("sub", BlockKind::Sum { signs: "+-".into() }).unwrap();
        m.add("k", BlockKind::Gain { gain: 1.0e4 }).unwrap();
        m.add("int", integ(0.0)).unwrap();
        m.add("y", scope()).unwrap();
        // y' = k (cos t - y)
        m.connect(("clk", 0), ("sub", 0));
        m.connect(("int", 0), ("sub", 1));
        m.connect(("sub", 0), ("k", 0));
        m.connect(("k", 0), ("int", 0));
        m.connect(("int", 0), ("y", 0));
        simulate(&m).unwrap()
    };
    let stiff = build(Method::Rosenbrock23);
    let explicit = build(Method::Dopri5);
    let t = 2.0f64;
    // Exact: y = (k² cos t + k sin t)/(k²+1) - k²/(k²+1) e^(-k t)
    let k = 1.0e4f64;
    let exact =
        (k * k * t.cos() + k * t.sin()) / (k * k + 1.0) - k * k / (k * k + 1.0) * (-k * t).exp();
    assert!(
        (last(&stiff, "y") - exact).abs() < 2e-4,
        "{}",
        last(&stiff, "y") - exact
    );
    assert!(
        stiff.stats.steps * 3 < explicit.stats.steps,
        "stiff {} steps, explicit {}",
        stiff.stats.steps,
        explicit.stats.steps
    );
}

#[test]
fn discrete_blocks_sample_exactly() {
    // Ramp through a unit delay and a zero-order hold, Ts = 0.5.
    let mut m = Model::new("discrete");
    m.solver = SolverConfig {
        stop_time: 2.0,
        ..SolverConfig::default()
    };
    m.add("clk", BlockKind::Clock).unwrap();
    m.add("zoh", BlockKind::ZeroOrderHold { sample_time: 0.5 })
        .unwrap();
    m.add(
        "z",
        BlockKind::UnitDelay {
            initial: vec![-1.0],
            sample_time: 0.5,
        },
    )
    .unwrap();
    m.add("hold", scope()).unwrap();
    m.add("delayed", scope()).unwrap();
    m.connect(("clk", 0), ("zoh", 0));
    m.connect(("zoh", 0), ("z", 0));
    m.connect(("zoh", 0), ("hold", 0));
    m.connect(("z", 0), ("delayed", 0));
    let r = simulate(&m).unwrap();
    let at = |name: &str, t: f64| {
        let i = r
            .time
            .iter()
            .position(|&x| (x - t).abs() < 1e-12)
            .unwrap_or_else(|| panic!("no sample at {t}"));
        r.signal(name).unwrap().row(i)[0]
    };
    for k in 0..=4 {
        let t = 0.5 * k as f64;
        assert_eq!(at("hold", t), t, "the hold samples the clock at t = {t}");
        let expected = if k == 0 { -1.0 } else { 0.5 * (k - 1) as f64 };
        assert_eq!(at("delayed", t), expected);
    }
}

#[test]
fn discrete_integrator_rules_match_their_difference_equations() {
    // u = 1: forward y[n] = n·Ts; backward y[n] = (n+1)·Ts; trapezoidal y[n] = (n+1/2)·Ts.
    for (rule, f) in [
        (DiscreteRule::ForwardEuler, 0.0),
        (DiscreteRule::BackwardEuler, 1.0),
        (DiscreteRule::Trapezoidal, 0.5),
    ] {
        let mut m = Model::new("di");
        m.solver.stop_time = 1.0;
        m.add("one", BlockKind::Constant { value: vec![1.0] })
            .unwrap();
        m.add(
            "di",
            BlockKind::DiscreteIntegrator {
                rule,
                gain: 1.0,
                initial: 0.0,
                sample_time: 0.25,
            },
        )
        .unwrap();
        m.add("y", scope()).unwrap();
        m.connect(("one", 0), ("di", 0));
        m.connect(("di", 0), ("y", 0));
        let r = simulate(&m).unwrap();
        for (i, &t) in r.time.iter().enumerate() {
            let n = (t / 0.25 + 1e-9).floor();
            assert!(
                (r.signal("y").unwrap().row(i)[0] - (n + f) * 0.25).abs() < 1e-12,
                "{rule:?} at t = {t}"
            );
        }
    }
}

#[test]
fn discrete_transfer_function_follows_the_difference_equation() {
    // y[k] = 0.5 y[k-1] + u[k-1]  (H = 1/(z - 0.5)) for a unit step input.
    let mut m = Model::new("dtf");
    m.solver.stop_time = 6.0;
    m.add("u", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add(
        "h",
        BlockKind::DiscreteTransferFcn {
            num: vec![1.0],
            den: vec![1.0, -0.5],
            sample_time: 1.0,
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("u", 0), ("h", 0));
    m.connect(("h", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    // The output holds y[k] over [k, k+1) and changes only at the sample instants.
    let mut seq = vec![0.0f64];
    for k in 0..8 {
        seq.push(0.5 * seq[k] + 1.0);
    }
    for (k, &t) in r.time.iter().enumerate() {
        let n = (t + 1e-9).floor() as usize;
        assert!(
            (r.signal("y").unwrap().row(k)[0] - seq[n]).abs() < 1e-12,
            "y at t = {t}"
        );
    }
}

#[test]
fn saturation_is_located_exactly() {
    // ∫1 dt through a saturation at 0.5: the output's corner is at t = 0.5.
    let mut m = Model::new("sat");
    m.solver = SolverConfig {
        stop_time: 1.0,
        max_step: Some(0.3),
        ..SolverConfig::default()
    };
    m.add("one", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add("int", integ(0.0)).unwrap();
    m.add(
        "sat",
        BlockKind::Saturation {
            lower: -1.0,
            upper: 0.5,
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("one", 0), ("int", 0));
    m.connect(("int", 0), ("sat", 0));
    m.connect(("sat", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    assert!(r.stats.zero_crossings >= 1);
    let corner = r.time.iter().copied().find(|&t| (t - 0.5).abs() < 1e-9);
    assert!(
        corner.is_some(),
        "no recorded point at the saturation corner: {:?}",
        r.time
    );
}

#[test]
fn relay_switches_with_hysteresis() {
    // Sine into a relay (on at 0.5, off at -0.5): the output is high between the crossings.
    let mut m = Model::new("relay");
    m.solver = SolverConfig {
        stop_time: 4.0 * std::f64::consts::PI,
        ..SolverConfig::default()
    };
    m.add(
        "s",
        BlockKind::Sine {
            amplitude: 1.0,
            frequency: 1.0,
            phase: 0.0,
            bias: 0.0,
        },
    )
    .unwrap();
    m.add(
        "r",
        BlockKind::Relay {
            on_switch: 0.5,
            off_switch: -0.5,
            on_output: 1.0,
            off_output: 0.0,
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("s", 0), ("r", 0));
    m.connect(("r", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    let y = r.signal("y").unwrap();
    // Switches on at t = asin(0.5) = π/6, off at 2π - asin(0.5) ... = 7π/6 + ... : sin(t) = -0.5 at t = 7π/6.
    let on = std::f64::consts::PI / 6.0;
    let off = 7.0 * std::f64::consts::PI / 6.0;
    for (i, &t) in r.time.iter().enumerate() {
        let v = y.row(i)[0];
        if t > on + 1e-6 && t < off - 1e-6 {
            assert_eq!(v, 1.0, "relay should be on at t = {t}");
        }
        if t < on - 1e-6 {
            assert_eq!(v, 0.0, "relay should be off at t = {t}");
        }
    }
    assert!(r.stats.zero_crossings >= 3);
}

#[test]
fn step_switching_time_is_hit_exactly_and_not_smeared() {
    let mut m = Model::new("step");
    m.solver = SolverConfig {
        stop_time: 2.0,
        rtol: 1e-9,
        atol: 1e-12,
        ..SolverConfig::default()
    };
    m.add(
        "s",
        BlockKind::Step {
            time: 0.7,
            before: 0.0,
            after: 2.0,
        },
    )
    .unwrap();
    m.add("int", integ(0.0)).unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("s", 0), ("int", 0));
    m.connect(("int", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    // ∫ step = 2 (t - 0.7) after 0.7. The jump is landed on, so the error is round-off only.
    assert!(
        (last(&r, "y") - 2.0 * 1.3).abs() < 1e-12,
        "{}",
        last(&r, "y")
    );
}

#[test]
fn pulse_generator_integrates_to_its_area() {
    let mut m = Model::new("pulse");
    m.solver = SolverConfig {
        stop_time: 10.0,
        ..SolverConfig::default()
    };
    m.add(
        "p",
        BlockKind::Pulse {
            amplitude: 3.0,
            period: 1.0,
            duty: 25.0,
            delay: 0.0,
        },
    )
    .unwrap();
    m.add("int", integ(0.0)).unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("p", 0), ("int", 0));
    m.connect(("int", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    // 10 periods × 0.25 s × 3.
    assert!((last(&r, "y") - 7.5).abs() < 1e-9, "{}", last(&r, "y"));
}

#[test]
fn square_wave_integral_is_a_triangle() {
    let mut m = Model::new("square");
    m.solver = SolverConfig {
        stop_time: 3.0,
        ..SolverConfig::default()
    };
    m.add(
        "w",
        BlockKind::Wave {
            shape: WaveShape::Square,
            amplitude: 1.0,
            frequency: 1.0,
        },
    )
    .unwrap();
    m.add("int", integ(0.0)).unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("w", 0), ("int", 0));
    m.connect(("int", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    // +1 on [0, .5), -1 on [.5, 1): the integral peaks at 0.5 and returns to 0 at each period.
    let y = r.signal("y").unwrap();
    let at = |t: f64| {
        let i = r
            .time
            .iter()
            .position(|&x| (x - t).abs() < 1e-9)
            .unwrap_or(usize::MAX);
        y.row(i)[0]
    };
    assert!((at(0.5) - 0.5).abs() < 1e-9);
    assert!(at(1.0).abs() < 1e-9);
    assert!(at(2.0).abs() < 1e-9);
}

#[test]
fn transport_delay_delays_a_step() {
    let mut m = Model::new("delay");
    m.solver = SolverConfig {
        stop_time: 3.0,
        ..SolverConfig::default()
    };
    m.add(
        "s",
        BlockKind::Step {
            time: 0.5,
            before: 0.0,
            after: 1.0,
        },
    )
    .unwrap();
    m.add(
        "d",
        BlockKind::TransportDelay {
            delay: 1.0,
            initial: 0.0,
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("s", 0), ("d", 0));
    m.connect(("d", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    let y = r.signal("y").unwrap();
    for (i, &t) in r.time.iter().enumerate() {
        if t < 1.5 - 1e-3 {
            assert_eq!(y.row(i)[0], 0.0, "t = {t}");
        }
        if t > 1.5 + 1e-3 {
            assert_eq!(y.row(i)[0], 1.0, "t = {t}");
        }
    }
}

#[test]
fn pid_closed_loop_has_zero_steady_state_error_and_the_right_poles() {
    // Plant 1/(s+1) with PI control kp = 2, ki = 3: closed loop s² + 3s + 3, steady state 1.
    let mut m = Model::new("pid");
    m.solver = SolverConfig {
        stop_time: 20.0,
        rtol: 1e-8,
        atol: 1e-10,
        ..SolverConfig::default()
    };
    m.add("r", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add("e", BlockKind::Sum { signs: "+-".into() }).unwrap();
    m.add(
        "c",
        BlockKind::Pid {
            kp: 2.0,
            ki: 3.0,
            kd: 0.0,
            n: 100.0,
            initial: 0.0,
        },
    )
    .unwrap();
    m.add(
        "p",
        BlockKind::TransferFcn {
            num: vec![1.0],
            den: vec![1.0, 1.0],
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("r", 0), ("e", 0));
    m.connect(("p", 0), ("e", 1));
    m.connect(("e", 0), ("c", 0));
    m.connect(("c", 0), ("p", 0));
    m.connect(("p", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    assert!((last(&r, "y") - 1.0).abs() < 1e-6, "{}", last(&r, "y"));
    // Closed-loop T = (2s + 3)/(s² + 3s + 3); step response y = 1 - e^{-1.5t}(cos ωt + 0.5/ω... ) is checked
    // through the closed form of the underdamped step response with ζ = √3/2, ωn = √3.
    let (wn, zeta) = (3f64.sqrt(), 3f64.sqrt() / 2.0);
    let wd = wn * (1.0 - zeta * zeta).sqrt();
    let y = r.signal("y").unwrap();
    for (i, &t) in r.time.iter().enumerate() {
        // y(t) = 1 - e^{-σt}(cos wd t + b sin wd t), σ = 1.5; y'(0+) = 2 (the numerator's 2s) gives b.
        let sigma = zeta * wn;
        // y(0) = 0; y'(0) = 2 = σ - b·wd·... solve: derivative at 0 of -e^{-σt}(cos + b sin) = σ - b wd
        let b = (sigma - 2.0) / wd;
        let exact = 1.0 - (-sigma * t).exp() * ((wd * t).cos() + b * (wd * t).sin());
        assert!(
            (y.row(i)[0] - exact).abs() < 1e-5,
            "t = {t}: {} vs {exact}",
            y.row(i)[0]
        );
    }
}

#[test]
fn subsystems_goto_from_and_vectors() {
    // A subsystem computing 3u + 1, fed by a vector, split with Demux, rejoined with Mux.
    let mut inner = Model::new("affine");
    inner.add("in", BlockKind::Inport { index: 1 }).unwrap();
    inner.add("g", BlockKind::Gain { gain: 3.0 }).unwrap();
    inner.add("b", BlockKind::Bias { bias: 1.0 }).unwrap();
    inner.add("out", BlockKind::Outport { index: 1 }).unwrap();
    inner.connect(("in", 0), ("g", 0));
    inner.connect(("g", 0), ("b", 0));
    inner.connect(("b", 0), ("out", 0));
    let mut m = Model::new("outer");
    m.solver.stop_time = 1.0;
    m.add(
        "v",
        BlockKind::Constant {
            value: vec![1.0, 2.0, 3.0, 4.0],
        },
    )
    .unwrap();
    m.add("dm", BlockKind::Demux { outputs: 2 }).unwrap();
    m.add(
        "sub",
        BlockKind::Subsystem {
            model: Box::new(inner),
        },
    )
    .unwrap();
    m.add("tag", BlockKind::Goto { tag: "a".into() }).unwrap();
    m.add("from", BlockKind::From { tag: "a".into() }).unwrap();
    m.add("mux", BlockKind::Mux { inputs: 2 }).unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("v", 0), ("dm", 0));
    m.connect(("dm", 0), ("sub", 0));
    m.connect(("sub", 0), ("tag", 0));
    m.connect(("from", 0), ("mux", 0));
    m.connect(("dm", 1), ("mux", 1));
    m.connect(("mux", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    let y = r.signal("y").unwrap();
    assert_eq!(y.width, 4);
    assert_eq!(y.row(0), &[4.0, 7.0, 3.0, 4.0]);
}

#[test]
fn algebraic_loops_are_reported_with_the_blocks_in_them() {
    let mut m = Model::new("loop");
    m.add("a", BlockKind::Gain { gain: 2.0 }).unwrap();
    m.add("b", BlockKind::Gain { gain: 3.0 }).unwrap();
    m.connect(("a", 0), ("b", 0));
    m.connect(("b", 0), ("a", 0));
    let e = simulate(&m).unwrap_err();
    let text = e.to_string();
    assert!(matches!(e, BlockError::AlgebraicLoop(_)), "{text}");
    assert!(text.contains('a') && text.contains('b'));
}

#[test]
fn a_unit_delay_breaks_the_loop() {
    // y[k+1] = 0.5 y[k] + 1 → 2.
    let mut m = Model::new("fb");
    m.solver.stop_time = 40.0;
    m.add("one", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add("sum", BlockKind::Sum { signs: "++".into() }).unwrap();
    m.add(
        "z",
        BlockKind::UnitDelay {
            initial: vec![0.0],
            sample_time: 1.0,
        },
    )
    .unwrap();
    m.add("g", BlockKind::Gain { gain: 0.5 }).unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("one", 0), ("sum", 0));
    m.connect(("g", 0), ("sum", 1));
    m.connect(("sum", 0), ("z", 0));
    m.connect(("z", 0), ("g", 0));
    m.connect(("z", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    assert!((last(&r, "y") - 2.0).abs() < 1e-9);
}

#[test]
fn wiring_mistakes_name_the_block_and_the_port() {
    let mut m = Model::new("bad");
    m.add("sum", BlockKind::Sum { signs: "++".into() }).unwrap();
    m.add("c", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.connect(("c", 0), ("sum", 0));
    let e = simulate(&m).unwrap_err().to_string();
    assert!(e.contains("sum") && e.contains("input 2"), "{e}");

    let mut m = Model::new("bad2");
    m.add("c", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add("g", BlockKind::Gain { gain: 1.0 }).unwrap();
    m.connect(("c", 0), ("g", 0));
    m.connect(("c", 0), ("g", 0));
    assert!(simulate(&m).unwrap_err().to_string().contains("two lines"));

    let mut m = Model::new("bad3");
    m.add("c", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.connect(("c", 0), ("ghost", 0));
    assert!(simulate(&m).unwrap_err().to_string().contains("ghost"));

    let mut m = Model::new("bad4");
    m.add(
        "c",
        BlockKind::Constant {
            value: vec![1.0, 2.0],
        },
    )
    .unwrap();
    m.add(
        "tf",
        BlockKind::TransferFcn {
            num: vec![1.0],
            den: vec![1.0, 1.0],
        },
    )
    .unwrap();
    m.connect(("c", 0), ("tf", 0));
    assert!(simulate(&m).unwrap_err().to_string().contains("scalar"));
}

#[test]
fn a_non_finite_signal_is_reported_where_it_happens() {
    let mut m = Model::new("nan");
    m.add("c", BlockKind::Constant { value: vec![-1.0] })
        .unwrap();
    m.add(
        "log",
        BlockKind::Math {
            func: MathFunc::Log,
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("c", 0), ("log", 0));
    m.connect(("log", 0), ("y", 0));
    let e = simulate(&m).unwrap_err();
    assert!(
        matches!(&e, BlockError::NonFinite { block, .. } if block == "log"),
        "{e}"
    );
}

#[test]
fn stop_block_ends_the_run() {
    let mut m = Model::new("stop");
    m.solver.stop_time = 10.0;
    m.add("t", BlockKind::Clock).unwrap();
    m.add(
        "cmp",
        BlockKind::CompareConst {
            op: RelOp::Ge,
            value: 2.5,
        },
    )
    .unwrap();
    m.add("stop", BlockKind::Stop).unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("t", 0), ("cmp", 0));
    m.connect(("cmp", 0), ("stop", 0));
    m.connect(("t", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    assert_eq!(r.stopped_by.as_deref(), Some("stop"));
    let end = *r.time.last().unwrap();
    assert!((end - 2.5).abs() < 1e-6, "{end}");
}

#[test]
fn noise_repeats_with_its_seed_and_has_the_requested_moments() {
    let build = |seed| {
        let mut m = Model::new("noise");
        m.solver = SolverConfig {
            stop_time: 2000.0,
            method: Method::Euler,
            step: Some(1.0),
            ..SolverConfig::default()
        };
        m.add(
            "n",
            BlockKind::Noise {
                mean: 2.0,
                variance: 4.0,
                seed,
                sample_time: 1.0,
            },
        )
        .unwrap();
        m.add("y", scope()).unwrap();
        m.connect(("n", 0), ("y", 0));
        simulate(&m).unwrap()
    };
    let a = build(7);
    let b = build(7);
    let c = build(8);
    assert_eq!(a, b);
    assert_ne!(a.signal("y"), c.signal("y"));
    let v = a.signal("y").unwrap().column(0);
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64;
    assert!((mean - 2.0).abs() < 0.2, "mean {mean}");
    assert!((var - 4.0).abs() < 0.6, "variance {var}");
}

#[test]
fn integrator_limits_hold_the_state() {
    let mut m = Model::new("lim");
    m.solver.stop_time = 3.0;
    m.add("one", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add(
        "int",
        BlockKind::Integrator {
            initial: vec![0.0],
            lower: Some(-1.0),
            upper: Some(1.0),
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("one", 0), ("int", 0));
    m.connect(("int", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    assert!((last(&r, "y") - 1.0).abs() < 1e-9);
    assert!(r
        .signal("y")
        .unwrap()
        .data
        .iter()
        .all(|v| *v <= 1.0 + 1e-12));
}

#[test]
fn linearisation_recovers_the_transfer_function() {
    // u → [1/(s+1)] → [2/(s+3)] → y ; overall 2/((s+1)(s+3)).
    let mut m = Model::new("lin");
    m.add("u", BlockKind::Inport { index: 1 }).unwrap();
    m.add(
        "a",
        BlockKind::TransferFcn {
            num: vec![1.0],
            den: vec![1.0, 1.0],
        },
    )
    .unwrap();
    m.add(
        "b",
        BlockKind::TransferFcn {
            num: vec![2.0],
            den: vec![1.0, 3.0],
        },
    )
    .unwrap();
    m.add("y", BlockKind::Outport { index: 1 }).unwrap();
    m.connect(("u", 0), ("a", 0));
    m.connect(("a", 0), ("b", 0));
    m.connect(("b", 0), ("y", 0));
    let c = compile(&m).unwrap();
    let (x0, _) = c.initial_state();
    let ss = linearize(&c, 0.0, &x0, &[0.0]).unwrap();
    let (num, den) = nodalia_numerics::control::ss2tf(&ss).unwrap();
    let want_den = [1.0, 4.0, 3.0];
    for (a, b) in den.iter().zip(want_den) {
        assert!((a - b).abs() < 1e-6, "den {den:?}");
    }
    assert!(
        (num.last().copied().unwrap_or(0.0) - 2.0).abs() < 1e-6,
        "num {num:?}"
    );
}

#[test]
fn nonlinear_pendulum_linearises_about_the_bottom() {
    // θ'' = -sin θ + u: A = [[0,1],[-1,0]], B = [0,1]ᵀ, C = [1,0].
    let mut m = Model::new("pend");
    m.add("u", BlockKind::Inport { index: 1 }).unwrap();
    m.add("sum", BlockKind::Sum { signs: "+-".into() }).unwrap();
    m.add("w", integ(0.0)).unwrap();
    m.add("th", integ(0.0)).unwrap();
    m.add(
        "sin",
        BlockKind::Math {
            func: MathFunc::Sin,
        },
    )
    .unwrap();
    m.add("y", BlockKind::Outport { index: 1 }).unwrap();
    m.connect(("u", 0), ("sum", 0));
    m.connect(("sin", 0), ("sum", 1));
    m.connect(("sum", 0), ("w", 0));
    m.connect(("w", 0), ("th", 0));
    m.connect(("th", 0), ("sin", 0));
    m.connect(("th", 0), ("y", 0));
    let c = compile(&m).unwrap();
    let ss = linearize(&c, 0.0, &[0.0, 0.0], &[0.0]).unwrap();
    // States are ordered by block: w (angular velocity) then th.
    assert!((ss.a.get(0, 1).unwrap() + 1.0).abs() < 1e-6);
    assert!((ss.a.get(1, 0).unwrap() - 1.0).abs() < 1e-6);
    assert!((ss.b.get(0, 0).unwrap() - 1.0).abs() < 1e-6);
    assert!((ss.c.get(0, 1).unwrap() - 1.0).abs() < 1e-6);
}

#[test]
fn nonlinear_van_der_pol_conserves_the_limit_cycle_amplitude() {
    // μ = 1: the limit cycle has amplitude ≈ 2.0086 (Strogatz / Guckenheimer–Holmes).
    let mut m = Model::new("vdp");
    m.solver = SolverConfig {
        stop_time: 60.0,
        rtol: 1e-9,
        atol: 1e-11,
        ..SolverConfig::default()
    };
    m.add("v", integ(1.0)).unwrap(); // x' = v ... actually integrates x; see wiring
    m.add("w", integ(0.0)).unwrap();
    // x' = w ; w' = (1 - x²) w - x
    m.add(
        "sq",
        BlockKind::Math {
            func: MathFunc::Square,
        },
    )
    .unwrap();
    m.add("one", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add("om", BlockKind::Sum { signs: "+-".into() }).unwrap();
    m.add("p", BlockKind::Product { ops: "**".into() }).unwrap();
    m.add("dw", BlockKind::Sum { signs: "+-".into() }).unwrap();
    m.add("x", scope()).unwrap();
    m.connect(("w", 0), ("v", 0));
    m.connect(("v", 0), ("sq", 0));
    m.connect(("one", 0), ("om", 0));
    m.connect(("sq", 0), ("om", 1));
    m.connect(("om", 0), ("p", 0));
    m.connect(("w", 0), ("p", 1));
    m.connect(("p", 0), ("dw", 0));
    m.connect(("v", 0), ("dw", 1));
    m.connect(("dw", 0), ("w", 0));
    m.connect(("v", 0), ("x", 0));
    let r = simulate(&m).unwrap();
    let x = r.signal("x").unwrap().column(0);
    let tail = &x[x.len() / 2..];
    let peak = tail.iter().fold(0.0f64, |a, b| a.max(b.abs()));
    assert!((peak - 2.0086).abs() < 5e-3, "peak {peak}");
}

#[test]
fn json_round_trip_and_hostile_files() {
    let m = decay(Method::Dopri5, None, 1e-6);
    let text = m.to_json().unwrap();
    assert_eq!(Model::from_json(&text).unwrap(), m);
    // Scalars may be written as bare numbers or lists.
    let parsed = Model::from_json(
        r#"{"blocks":[{"name":"c","type":"Constant","value":[1,2]},{"name":"d","type":"Constant","value":3}],"lines":[]}"#,
    )
    .unwrap();
    assert!(
        matches!(&parsed.blocks[0].kind, BlockKind::Constant { value } if value == &[1.0, 2.0])
    );
    for bad in [
        "",
        "{",
        "[]",
        r#"{"blocks":[{"name":"x","type":"Nope"}]}"#,
        r#"{"solver":{"method":"magic"}}"#,
    ] {
        assert!(Model::from_json(bad).is_err(), "{bad}");
    }
    let huge = " ".repeat(model::MAX_FILE_BYTES + 1);
    assert!(Model::from_json(&huge).is_err());
}

#[test]
fn hostile_parameters_give_errors_not_panics() {
    let bad: Vec<BlockKind> = vec![
        BlockKind::TransferFcn {
            num: vec![],
            den: vec![],
        },
        BlockKind::TransferFcn {
            num: vec![1.0, 1.0, 1.0],
            den: vec![1.0],
        },
        BlockKind::TransferFcn {
            num: vec![f64::NAN],
            den: vec![1.0, 1.0],
        },
        BlockKind::StateSpace {
            a: vec![vec![1.0, 2.0]],
            b: vec![vec![1.0]],
            c: vec![vec![1.0]],
            d: vec![vec![0.0]],
            x0: vec![],
        },
        BlockKind::Lookup1D {
            x: vec![1.0, 0.0],
            y: vec![0.0, 1.0],
        },
        BlockKind::Selector { indices: vec![0] },
        BlockKind::Sum { signs: "x".into() },
        BlockKind::Demux { outputs: 0 },
        BlockKind::Delay {
            length: usize::MAX,
            initial: 0.0,
            sample_time: 1.0,
        },
        BlockKind::UnitDelay {
            initial: vec![],
            sample_time: 1.0,
        },
        BlockKind::UnitDelay {
            initial: vec![0.0],
            sample_time: 0.0,
        },
        BlockKind::Pulse {
            amplitude: 1.0,
            period: 0.0,
            duty: 50.0,
            delay: 0.0,
        },
        BlockKind::Pulse {
            amplitude: 1.0,
            period: 1e-9,
            duty: 50.0,
            delay: 0.0,
        },
        BlockKind::Table {
            times: vec![1.0, 0.0],
            values: vec![0.0, 0.0],
            hold: false,
        },
        BlockKind::Constant {
            value: vec![f64::INFINITY],
        },
        BlockKind::Saturation {
            lower: 1.0,
            upper: -1.0,
        },
        BlockKind::TransportDelay {
            delay: 0.0,
            initial: 0.0,
        },
        BlockKind::Integrator {
            initial: vec![0.0, 0.0],
            lower: None,
            upper: None,
        },
    ];
    for kind in bad {
        let mut m = Model::new("hostile");
        m.solver.stop_time = 10.0;
        m.add("src", BlockKind::Constant { value: vec![1.0] })
            .unwrap();
        m.add("b", kind.clone()).unwrap();
        m.connect(("src", 0), ("b", 0));
        let _ = simulate(&m); // must not panic; most are errors
        let mut e = Model::new("hostile");
        e.solver.stop_time = 10.0;
        e.add("b", kind.clone()).unwrap();
        let _ = simulate(&e);
    }
    // And a few that must be rejected with a message.
    let mut m = Model::new("x");
    m.solver.stop_time = 1.0;
    m.add(
        "b",
        BlockKind::Lookup1D {
            x: vec![1.0, 0.0],
            y: vec![0.0, 1.0],
        },
    )
    .unwrap();
    m.add("c", BlockKind::Constant { value: vec![0.0] })
        .unwrap();
    m.connect(("c", 0), ("b", 0));
    assert!(simulate(&m).is_err());
    let mut m = Model::new("x");
    m.solver.stop_time = -1.0;
    m.add("c", BlockKind::Constant { value: vec![0.0] })
        .unwrap();
    assert!(simulate(&m).unwrap_err().to_string().contains("stop time"));
}

#[test]
fn lookup_table_interpolates_and_clips() {
    let mut m = Model::new("lut");
    m.solver.stop_time = 3.0;
    m.add("t", BlockKind::Clock).unwrap();
    m.add(
        "lut",
        BlockKind::Lookup1D {
            x: vec![0.0, 1.0, 2.0],
            y: vec![0.0, 10.0, 0.0],
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("t", 0), ("lut", 0));
    m.connect(("lut", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    let y = r.signal("y").unwrap();
    for (i, &t) in r.time.iter().enumerate() {
        let want = if t <= 1.0 {
            10.0 * t
        } else if t <= 2.0 {
            10.0 * (2.0 - t)
        } else {
            0.0
        };
        assert!((y.row(i)[0] - want).abs() < 1e-12, "t = {t}");
    }
}

#[test]
fn the_bundled_servo_example_settles_on_its_reference() {
    // P gain 20, rate gain 2 on a double integrator: closed loop s² + 2s + 20, poles
    // -1 ± 4.36j, so after 5 s past the step the position is within the 2 % band of 1.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/servo.json");
    let text = std::fs::read_to_string(path).unwrap();
    let m = Model::from_json(&text).unwrap();
    let r = simulate(&m).unwrap();
    let p = last(&r, "Position");
    assert!((p - 1.0).abs() < 0.02, "final position {p}");
    // The torque limit (5) is reached right after the step: 20 × 1 > 5.
    let torque = r.signal("Torque").unwrap().column(0);
    assert!(torque.iter().any(|&u| (u - 5.0).abs() < 1e-12));
    assert!(torque.iter().all(|&u| u.abs() <= 5.0 + 1e-12));
}

#[test]
fn the_bundled_matlab_function_example_follows_its_hand_integrated_loop() {
    // y' = clip(2.5 (5 - y), -1, 1), switched off inside a 0.01 dead band: y climbs at rate 1
    // until the error is 0.4 (t = 4.6), decays as e^(-2.5 t) after that and stops at 4.99.
    // Integrated apart with forward Euler at h = 1e-5 in Python: 4.99000017 at t = 10.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/matlab-function.json");
    let m = Model::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
    let r = simulate(&m).unwrap();
    let y = r.signal("Position").unwrap();
    let at = |t: f64| {
        let i = r.time.iter().position(|&x| x >= t).unwrap();
        y.row(i)[0]
    };
    assert!((at(2.0) - 2.0).abs() < 1e-3, "ramp phase: {}", at(2.0));
    assert!(
        (last(&r, "Position") - 4.99).abs() < 2e-4,
        "{}",
        last(&r, "Position")
    );
    // The second output (the error) is as wide as the function made it: one value.
    assert_eq!(r.signal("Error").unwrap().width, 1);
}

#[test]
fn the_palette_offers_every_kind_with_valid_defaults() {
    let entries = palette();
    // Every entry parsed (a bad default would be dropped), and the categories are the listed ones.
    assert_eq!(
        entries.len(),
        72,
        "an entry failed to parse or was added without updating this"
    );
    for e in &entries {
        assert!(CATEGORIES.contains(&e.category), "{}", e.name);
        assert_eq!(e.kind.type_name(), e.name);
        assert!(e.kind.ports().is_some(), "{}", e.name);
    }
    // Names are unique.
    let mut names: Vec<_> = entries.iter().map(|e| e.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), entries.len());
}

#[test]
fn a_palette_block_runs_once_its_inputs_are_tied() {
    // Each default block, fed constants on every input and read by a terminator, compiles
    // (a Stop or Goto/From pair or a subsystem included) or fails with a message, never a panic.
    for e in palette() {
        let mut m = Model::new("one");
        m.solver.stop_time = 1.0;
        m.add("b", e.kind.clone()).unwrap();
        let (n_in, n_out) = e.kind.ports().unwrap();
        for i in 0..n_in {
            let name = format!("c{i}");
            let width = match e.name {
                "Demux" => 2,
                "RigidBody6Dof" => 6,
                "RigidBodyAttitude" | "AttitudePd" => 3,
                "QuatError" | "QuatToEuler" => 4,
                _ => 1,
            };
            m.add(
                name.as_str(),
                BlockKind::Constant {
                    value: vec![1.0; width],
                },
            )
            .unwrap();
            m.connect((name.as_str(), 0), ("b", i));
        }
        for o in 0..n_out {
            let name = format!("t{o}");
            m.add(name.as_str(), BlockKind::Terminator).unwrap();
            m.connect(("b", o), (name.as_str(), 0));
        }
        let r = simulate(&m);
        if let Err(e2) = &r {
            // A From with no Goto is the one legitimate refusal here.
            assert!(e.name == "From", "{}: {e2}", e.name);
        }
    }
}

#[test]
fn a_run_can_be_cancelled() {
    let mut m = decay(Method::Dopri5, None, 1e-6);
    m.solver.stop_time = 1e6;
    let c = compile(&m).unwrap();
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let opts = SimOptions {
        cancel: Some(flag),
        ..SimOptions::default()
    };
    assert_eq!(c.simulate(&opts).unwrap_err(), BlockError::Cancelled);
}

fn rigid_body_model(mass: f64, inertia: [f64; 3], load: Vec<f64>, stop: f64) -> Model {
    let mut m = Model::new("body");
    m.solver = SolverConfig {
        stop_time: stop,
        rtol: 1e-10,
        atol: 1e-10,
        ..SolverConfig::default()
    };
    m.add("load", BlockKind::Constant { value: load }).unwrap();
    m.add(
        "body",
        BlockKind::RigidBody6Dof {
            mass,
            inertia,
            initial: vec![],
        },
    )
    .unwrap();
    m.add("scope", scope()).unwrap();
    m.connect(("load", 0), ("body", 0));
    m.connect(("body", 0), ("scope", 0));
    m
}

#[test]
fn a_rigid_body_in_free_fall_follows_the_closed_form() {
    // No loads: down-axis acceleration g, so w = g t and zD = g t^2 / 2 (body axes level).
    let g = 9.80665;
    let r = simulate(&rigid_body_model(10.0, [1.0, 2.0, 3.0], vec![0.0; 6], 2.0)).unwrap();
    let s = r.signal("scope").unwrap();
    assert_eq!(s.width, 13);
    let last = s.row(s.rows() - 1);
    assert!((last[2] - 2.0 * g).abs() < 1e-6, "w = {}", last[2]);
    assert!((last[12] - 0.5 * g * 4.0).abs() < 1e-6, "zD = {}", last[12]);
    assert!((last[3] - 1.0).abs() < 1e-9, "the attitude stays level");
}

#[test]
fn a_rigid_body_hovers_when_the_load_carries_its_weight() {
    let g = 9.80665;
    let r = simulate(&rigid_body_model(
        10.0,
        [1.0, 2.0, 3.0],
        vec![0.0, 0.0, -10.0 * g, 0.0, 0.0, 0.0],
        5.0,
    ))
    .unwrap();
    let s = r.signal("scope").unwrap();
    let last = s.row(s.rows() - 1);
    assert!(last[2].abs() < 1e-7 && last[12].abs() < 1e-7, "{last:?}");
}

#[test]
fn a_rigid_body_spins_up_under_a_constant_moment() {
    // Iz = 2 kg m^2 and a 0.5 N m moment about z: r = 0.25 t.
    let r = simulate(&rigid_body_model(
        1.0,
        [2.0, 2.0, 2.0],
        vec![0.0, 0.0, -9.80665, 0.0, 0.0, 0.5],
        4.0,
    ))
    .unwrap();
    let s = r.signal("scope").unwrap();
    let last = s.row(s.rows() - 1);
    assert!((last[9] - 1.0).abs() < 1e-7, "r = {}", last[9]);
}

#[test]
fn a_rigid_body_refuses_nonsense_with_a_message() {
    let m = rigid_body_model(10.0, [1.0, 2.0, 3.0], vec![0.0; 3], 1.0);
    let e = simulate(&m).unwrap_err().to_string();
    assert!(e.contains("6 wide"), "{e}");
    for (mass, inertia, what) in [
        (0.0, [1.0, 1.0, 1.0], "mass"),
        (1.0, [1.0, 1.0, 5.0], "triangle"),
        (1.0, [1.0, -1.0, 1.0], "positive"),
    ] {
        let e = simulate(&rigid_body_model(mass, inertia, vec![0.0; 6], 1.0))
            .unwrap_err()
            .to_string();
        assert!(e.contains(what), "{e}");
    }
}

#[test]
fn a_rigid_body_has_no_simulink_block() {
    let m = rigid_body_model(1.0, [1.0, 1.0, 1.0], vec![0.0; 6], 1.0);
    let e = simulink::write_mdl(&m).unwrap_err().to_string();
    assert!(e.contains("six-degree-of-freedom"), "{e}");
}

// ───────────────────── attitude control ─────────────────────

use nodalia_aerospace::attitude::Quat;

fn cst(m: &mut Model, name: &str, value: Vec<f64>) {
    m.add(name, BlockKind::Constant { value }).unwrap();
}

fn axis_angle(axis: [f64; 3], angle: f64) -> Vec<f64> {
    Quat::from_axis_angle(axis, angle).unwrap().0.to_vec()
}

/// A body with a PD attitude law around it, slewing from rest to `target`; `scope` logs the
/// state `[q0 q1 q2 q3 p q r]` and `torque` the commanded torque.
fn slew_model(
    inertia: [f64; 3],
    target: Vec<f64>,
    kp: [f64; 3],
    kd: [f64; 3],
    limit: Option<f64>,
) -> Model {
    let mut m = Model::new("slew");
    m.solver = SolverConfig {
        stop_time: 40.0,
        rtol: 1e-9,
        atol: 1e-10,
        ..SolverConfig::default()
    };
    cst(&mut m, "cmd", target);
    m.add(
        "body",
        BlockKind::RigidBodyAttitude {
            inertia,
            initial: vec![],
        },
    )
    .unwrap();
    m.add(
        "q",
        BlockKind::Selector {
            indices: vec![1, 2, 3, 4],
        },
    )
    .unwrap();
    m.add(
        "w",
        BlockKind::Selector {
            indices: vec![5, 6, 7],
        },
    )
    .unwrap();
    m.add("err", BlockKind::QuatError).unwrap();
    m.add("law", BlockKind::AttitudePd { kp, kd, limit })
        .unwrap();
    m.add("scope", scope()).unwrap();
    m.add("torque", scope()).unwrap();
    m.connect(("body", 0), ("q", 0));
    m.connect(("body", 0), ("w", 0));
    m.connect(("cmd", 0), ("err", 0));
    m.connect(("q", 0), ("err", 1));
    m.connect(("err", 0), ("law", 0));
    m.connect(("w", 0), ("law", 1));
    m.connect(("law", 0), ("body", 0));
    m.connect(("body", 0), ("scope", 0));
    m.connect(("law", 0), ("torque", 0));
    m
}

#[test]
fn a_pd_slew_settles_on_the_commanded_attitude() {
    // A 100 degree slew about a skew axis of a body with three different inertias, critically
    // damped per axis (kp = I wn^2, kd = 2 I wn, wn = 0.8): the quaternion feedback law is
    // globally stable, so it must end on the target (either sign) with the rates at zero.
    let inertia = [2.0, 3.0, 4.0];
    let wn = 0.8;
    let kp = inertia.map(|i| i * wn * wn);
    let kd = inertia.map(|i| 2.0 * i * wn);
    let target = axis_angle([1.0, 2.0, -1.0], 100f64.to_radians());
    let r = simulate(&slew_model(inertia, target.clone(), kp, kd, None)).unwrap();
    let s = r.signal("scope").unwrap();
    let end = s.row(s.rows() - 1);
    let dot: f64 = end[..4].iter().zip(&target).map(|(a, b)| a * b).sum();
    assert!(
        dot.abs() > 1.0 - 1e-9,
        "quaternion dot with the target = {dot}"
    );
    assert!(
        end[4..7].iter().all(|v| v.abs() < 1e-6),
        "rates {:?}",
        &end[4..7]
    );
    let norm: f64 = end[..4].iter().map(|v| v * v).sum();
    assert!((norm - 1.0).abs() < 1e-8, "|q|^2 = {norm}");
}

#[test]
fn a_torque_limit_is_respected_and_the_slew_still_arrives() {
    let inertia = [2.0, 3.0, 4.0];
    let target = axis_angle([0.0, 0.0, 1.0], 2.0);
    let r = simulate(&slew_model(
        inertia,
        target.clone(),
        [4.0; 3],
        [8.0; 3],
        Some(0.5),
    ))
    .unwrap();
    let t = r.signal("torque").unwrap();
    let peak = t.data.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    assert!(peak <= 0.5 + 1e-12 && peak > 0.49, "peak torque {peak}");
    let s = r.signal("scope").unwrap();
    let end = s.row(s.rows() - 1);
    let dot: f64 = end[..4].iter().zip(&target).map(|(a, b)| a * b).sum();
    assert!(dot.abs() > 1.0 - 1e-6, "dot = {dot}");
}

#[test]
fn the_shorter_way_round_is_taken_whatever_the_sign_of_the_command() {
    // q and -q are one attitude; the error must not ask for a 360 degree detour.
    let mut errs = vec![];
    for sign in [1.0, -1.0] {
        let mut m = Model::new("err");
        let cmd: Vec<f64> = axis_angle([1.0, 0.0, 0.0], 0.3)
            .iter()
            .map(|v| sign * v)
            .collect();
        cst(&mut m, "cmd", cmd);
        cst(&mut m, "cur", vec![1.0, 0.0, 0.0, 0.0]);
        m.add("err", BlockKind::QuatError).unwrap();
        m.add("scope", scope()).unwrap();
        m.solver.stop_time = 0.1;
        m.connect(("cmd", 0), ("err", 0));
        m.connect(("cur", 0), ("err", 1));
        m.connect(("err", 0), ("scope", 0));
        let r = simulate(&m).unwrap();
        let s = r.signal("scope").unwrap();
        errs.push(s.row(0).to_vec());
    }
    assert!(
        (errs[0][0] - 2.0 * (0.15f64).sin()).abs() < 1e-12,
        "{:?}",
        errs[0]
    );
    for (p, q) in errs[0].iter().zip(&errs[1]).take(3) {
        assert!((p - q).abs() < 1e-12);
    }
}

#[test]
fn a_torque_free_body_conserves_momentum_and_energy() {
    // Spin about the intermediate axis with a small perturbation: the body tumbles, and Euler's
    // equations conserve |I w| and the kinetic energy; the quaternion stays unit.
    let inertia = [1.0, 2.0, 3.0];
    let mut m = Model::new("free");
    m.solver = SolverConfig {
        stop_time: 30.0,
        rtol: 1e-11,
        atol: 1e-12,
        ..SolverConfig::default()
    };
    cst(&mut m, "m", vec![0.0; 3]);
    m.add(
        "body",
        BlockKind::RigidBodyAttitude {
            inertia,
            initial: vec![1.0, 0.0, 0.0, 0.0, 0.05, 2.0, 0.05],
        },
    )
    .unwrap();
    m.add("scope", scope()).unwrap();
    m.connect(("m", 0), ("body", 0));
    m.connect(("body", 0), ("scope", 0));
    let r = simulate(&m).unwrap();
    let s = r.signal("scope").unwrap();
    let hk = |row: &[f64]| {
        let w = &row[4..7];
        let h: f64 = (0..3)
            .map(|k| (inertia[k] * w[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let e: f64 = (0..3).map(|k| 0.5 * inertia[k] * w[k] * w[k]).sum();
        (h, e)
    };
    let (h0, e0) = hk(s.row(0));
    let mut moved = 0.0f64;
    for i in 0..s.rows() {
        let row = s.row(i);
        let (h, e) = hk(row);
        assert!(
            (h - h0).abs() < 1e-7 * h0,
            "|H| drifted at row {i}: {h} vs {h0}"
        );
        assert!(
            (e - e0).abs() < 1e-7 * e0,
            "T drifted at row {i}: {e} vs {e0}"
        );
        let n: f64 = row[..4].iter().map(|v| v * v).sum();
        assert!((n - 1.0).abs() < 1e-7);
        moved = moved.max((row[5] - 2.0).abs());
    }
    assert!(
        moved > 0.5,
        "the intermediate axis should have tumbled (moved {moved})"
    );
}

#[test]
fn a_constant_torque_about_a_principal_axis_follows_the_closed_form() {
    // Iz = 2, Mz = 0.5: r = 0.25 t and the attitude is a rotation about z by 0.125 t^2.
    let mut m = Model::new("spin");
    m.solver = SolverConfig {
        stop_time: 4.0,
        rtol: 1e-11,
        atol: 1e-12,
        ..SolverConfig::default()
    };
    cst(&mut m, "m", vec![0.0, 0.0, 0.5]);
    m.add(
        "body",
        BlockKind::RigidBodyAttitude {
            inertia: [1.0, 1.5, 2.0],
            initial: vec![],
        },
    )
    .unwrap();
    m.add("scope", scope()).unwrap();
    m.connect(("m", 0), ("body", 0));
    m.connect(("body", 0), ("scope", 0));
    let r = simulate(&m).unwrap();
    let s = r.signal("scope").unwrap();
    let e = s.row(s.rows() - 1);
    let theta: f64 = 0.125 * 16.0;
    assert!((e[0] - (theta / 2.0).cos()).abs() < 1e-8, "q0 = {}", e[0]);
    assert!((e[3] - (theta / 2.0).sin()).abs() < 1e-8, "q3 = {}", e[3]);
    assert!((e[6] - 1.0).abs() < 1e-8, "r = {}", e[6]);
}

#[test]
fn quaternion_to_euler_matches_the_library_and_its_inverse() {
    let (roll, pitch, yaw) = (0.3, -0.5, 2.0);
    let q = Quat::from_euler321(roll, pitch, yaw).unwrap();
    let mut m = Model::new("euler");
    m.solver.stop_time = 0.1;
    cst(&mut m, "q", q.0.to_vec());
    m.add("e", BlockKind::QuatToEuler).unwrap();
    m.add("scope", scope()).unwrap();
    m.connect(("q", 0), ("e", 0));
    m.connect(("e", 0), ("scope", 0));
    let r = simulate(&m).unwrap();
    let e = r.signal("scope").unwrap().row(0).to_vec();
    for (got, want) in e.iter().zip([roll, pitch, yaw]) {
        assert!((got - want).abs() < 1e-12, "{e:?}");
    }
}

#[test]
fn the_attitude_blocks_refuse_wrong_widths_and_gains_with_a_message() {
    let mut m = Model::new("bad");
    cst(&mut m, "m", vec![0.0; 6]);
    m.add(
        "body",
        BlockKind::RigidBodyAttitude {
            inertia: [1.0; 3],
            initial: vec![],
        },
    )
    .unwrap();
    m.connect(("m", 0), ("body", 0));
    assert!(simulate(&m).unwrap_err().to_string().contains("3 wide"));

    for (kp, kd, limit, what) in [
        ([-1.0, 1.0, 1.0], [1.0; 3], None, "not negative"),
        ([1.0; 3], [1.0; 3], Some(0.0), "limit"),
    ] {
        let mut m = Model::new("bad2");
        cst(&mut m, "e", vec![0.0; 3]);
        cst(&mut m, "w", vec![0.0; 3]);
        m.add("law", BlockKind::AttitudePd { kp, kd, limit })
            .unwrap();
        m.add("t", BlockKind::Terminator).unwrap();
        m.connect(("e", 0), ("law", 0));
        m.connect(("w", 0), ("law", 1));
        m.connect(("law", 0), ("t", 0));
        assert!(simulate(&m).unwrap_err().to_string().contains(what));
    }

    for (inertia, initial, what) in [
        ([1.0, 1.0, 5.0], vec![], "triangle"),
        ([1.0; 3], vec![0.0; 7], "must not be zero"),
        ([1.0; 3], vec![1.0, 0.0], "7 values"),
    ] {
        let mut m = Model::new("bad3");
        cst(&mut m, "m", vec![0.0; 3]);
        m.add("body", BlockKind::RigidBodyAttitude { inertia, initial })
            .unwrap();
        m.connect(("m", 0), ("body", 0));
        assert!(
            simulate(&m).unwrap_err().to_string().contains(what),
            "{what}"
        );
    }
}

#[test]
fn the_attitude_blocks_have_no_simulink_block() {
    let mut m = Model::new("a");
    m.add("e", BlockKind::QuatToEuler).unwrap();
    let e = simulink::write_mdl(&m).unwrap_err().to_string();
    assert!(e.contains("Euler"), "{e}");
}

/// A block name and a port number.
type Port<'a> = (&'a str, usize);

/// Runs a diagram of constants through one block for a moment and returns what `y` shows last.
fn matrix_run(blocks: Vec<(&str, BlockKind)>, wires: &[(Port, Port)]) -> Result<Vec<f64>> {
    let mut m = Model::new("mat");
    m.solver = SolverConfig {
        stop_time: 0.1,
        step: Some(0.05),
        method: Method::Rk4,
        ..SolverConfig::default()
    };
    for (n, k) in blocks {
        m.add(n, k).unwrap();
    }
    m.add("y", scope()).unwrap();
    for (a, b) in wires {
        m.connect(*a, *b);
    }
    let r = simulate(&m)?;
    let y = r.signal("y").unwrap();
    Ok(y.row(y.rows() - 1).to_vec())
}

#[test]
fn matrix_product_follows_the_column_major_layout_of_simulink() {
    // A = [1 2 3; 4 5 6] (2x3), B = [7 8; 9 10; 11 12] (3x2); A·B = [58 64; 139 154].
    // Flat column-major: A = [1 4 2 5 3 6], B = [7 9 11 8 10 12], A·B = [58 139 64 154].
    let y = matrix_run(
        vec![
            (
                "a",
                BlockKind::Constant {
                    value: vec![1.0, 4.0, 2.0, 5.0, 3.0, 6.0],
                },
            ),
            (
                "b",
                BlockKind::Constant {
                    value: vec![7.0, 9.0, 11.0, 8.0, 10.0, 12.0],
                },
            ),
            ("ab", BlockKind::MatrixProduct { m: 2, n: 3, p: 2 }),
        ],
        &[
            (("a", 0), ("ab", 0)),
            (("b", 0), ("ab", 1)),
            (("ab", 0), ("y", 0)),
        ],
    )
    .unwrap();
    assert_eq!(y, vec![58.0, 139.0, 64.0, 154.0]);
}

#[test]
fn a_rotation_matrix_turns_a_vector_by_the_angle() {
    // R(90°)·[1 0]ᵀ = [0 1]ᵀ; R = [c -s; s c] flat column-major = [c s -s c].
    let (c, s) = (
        std::f64::consts::FRAC_PI_2.cos(),
        std::f64::consts::FRAC_PI_2.sin(),
    );
    let y = matrix_run(
        vec![
            (
                "r",
                BlockKind::Constant {
                    value: vec![c, s, -s, c],
                },
            ),
            (
                "v",
                BlockKind::Constant {
                    value: vec![1.0, 0.0],
                },
            ),
            ("rv", BlockKind::MatrixProduct { m: 2, n: 2, p: 1 }),
        ],
        &[
            (("r", 0), ("rv", 0)),
            (("v", 0), ("rv", 1)),
            (("rv", 0), ("y", 0)),
        ],
    )
    .unwrap();
    assert!(y[0].abs() < 1e-15 && (y[1] - 1.0).abs() < 1e-15, "{y:?}");
}

#[test]
fn transpose_swaps_rows_and_columns_and_twice_is_the_identity() {
    // A = [1 2 3; 4 5 6] column-major [1 4 2 5 3 6]; Aᵀ = [1 4; 2 5; 3 6] column-major [1 2 3 4 5 6].
    let a = vec![1.0, 4.0, 2.0, 5.0, 3.0, 6.0];
    let once = matrix_run(
        vec![
            ("a", BlockKind::Constant { value: a.clone() }),
            ("t", BlockKind::MatrixTranspose { rows: 2, cols: 3 }),
        ],
        &[(("a", 0), ("t", 0)), (("t", 0), ("y", 0))],
    )
    .unwrap();
    assert_eq!(once, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let twice = matrix_run(
        vec![
            ("a", BlockKind::Constant { value: a.clone() }),
            ("t", BlockKind::MatrixTranspose { rows: 2, cols: 3 }),
            ("u", BlockKind::MatrixTranspose { rows: 3, cols: 2 }),
        ],
        &[
            (("a", 0), ("t", 0)),
            (("t", 0), ("u", 0)),
            (("u", 0), ("y", 0)),
        ],
    )
    .unwrap();
    assert_eq!(twice, a);
}

#[test]
fn matrix_blocks_refuse_inputs_of_the_wrong_width() {
    let err = matrix_run(
        vec![
            (
                "a",
                BlockKind::Constant {
                    value: vec![1.0, 2.0, 3.0],
                },
            ),
            (
                "b",
                BlockKind::Constant {
                    value: vec![1.0, 2.0],
                },
            ),
            ("ab", BlockKind::MatrixProduct { m: 2, n: 2, p: 1 }),
        ],
        &[
            (("a", 0), ("ab", 0)),
            (("b", 0), ("ab", 1)),
            (("ab", 0), ("y", 0)),
        ],
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("needs inputs of width 4 and 2"),
        "{err}"
    );
    let err = matrix_run(
        vec![
            (
                "a",
                BlockKind::Constant {
                    value: vec![1.0, 2.0, 3.0],
                },
            ),
            ("t", BlockKind::MatrixTranspose { rows: 2, cols: 2 }),
        ],
        &[(("a", 0), ("t", 0)), (("t", 0), ("y", 0))],
    )
    .unwrap_err();
    assert!(err.to_string().contains("4 wide"), "{err}");
    let err = matrix_run(
        vec![
            (
                "a",
                BlockKind::Constant {
                    value: vec![1.0, 2.0],
                },
            ),
            ("t", BlockKind::MatrixTranspose { rows: 0, cols: 2 }),
        ],
        &[(("a", 0), ("t", 0)), (("t", 0), ("y", 0))],
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("a matrix dimension is zero"),
        "{err}"
    );
}

#[test]
fn absurd_matrix_sizes_are_errors_not_overflows() {
    for kind in [
        BlockKind::MatrixProduct {
            m: usize::MAX,
            n: 2,
            p: 2,
        },
        BlockKind::MatrixProduct {
            m: 2,
            n: usize::MAX,
            p: 2,
        },
        BlockKind::MatrixProduct {
            m: 100_000,
            n: 1,
            p: 100_000,
        },
        BlockKind::MatrixTranspose {
            rows: usize::MAX,
            cols: 2,
        },
    ] {
        let err = matrix_run(
            vec![
                (
                    "a",
                    BlockKind::Constant {
                        value: vec![1.0, 2.0],
                    },
                ),
                ("b", kind),
            ],
            &[(("a", 0), ("b", 0)), (("b", 0), ("y", 0))],
        )
        .unwrap_err();
        assert!(!err.to_string().is_empty());
    }
}

// ───────────── Rate Limiter ─────────────

#[test]
fn a_rate_limiter_follows_a_step_at_the_rising_slope_and_a_drop_at_the_falling_one() {
    // A step to 1 at t = 0 with a rising limit of 2/s sampled every 0.1 s: the output climbs 0.2 per
    // sample (the first one too, from the initial condition 0) and stops at 1. A later step down to
    // 0 falls 0.1 per sample at a falling limit of -1/s.
    let mut m = Model::new("rl");
    m.solver = SolverConfig {
        stop_time: 2.0,
        step: Some(0.1),
        method: Method::Rk4,
        ..SolverConfig::default()
    };
    m.add(
        "u",
        BlockKind::Step {
            time: 1.0,
            before: 1.0,
            after: 0.0,
        },
    )
    .unwrap();
    m.add(
        "rl",
        BlockKind::RateLimiter {
            rising: 2.0,
            falling: -1.0,
            initial: 0.0,
            sample_time: 0.1,
        },
    )
    .unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("u", 0), ("rl", 0));
    m.connect(("rl", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    let at = |t: f64| {
        let i = r
            .time
            .iter()
            .position(|&x| (x - t).abs() < 1e-9)
            .unwrap_or_else(|| panic!("no sample at {t}"));
        r.signal("y").unwrap().row(i)[0]
    };
    assert!((at(0.0) - 0.2).abs() < 1e-12, "first sample {}", at(0.0));
    assert!((at(0.3) - 0.8).abs() < 1e-12, "{}", at(0.3));
    assert!((at(0.5) - 1.0).abs() < 1e-12, "{}", at(0.5));
    assert!((at(0.9) - 1.0).abs() < 1e-12, "{}", at(0.9));
    // The input drops to 0 at t = 1: the output falls 0.1 per sample.
    assert!((at(1.1) - 0.8).abs() < 1e-9, "{}", at(1.1));
    assert!((at(1.5) - 0.4).abs() < 1e-9, "{}", at(1.5));
    assert!(at(2.0).abs() < 1e-9, "{}", at(2.0));
}

#[test]
fn a_rate_limiter_with_inverted_limits_is_refused() {
    let mut m = Model::new("rl");
    m.add(
        "rl",
        BlockKind::RateLimiter {
            rising: -1.0,
            falling: 1.0,
            initial: 0.0,
            sample_time: 0.1,
        },
    )
    .unwrap();
    m.add("g", BlockKind::Ground).unwrap();
    m.connect(("g", 0), ("rl", 0));
    let e = simulate(&m).unwrap_err().to_string();
    assert!(e.contains("slew rate"), "{e}");
}

#[test]
fn a_loop_with_no_anchor_but_a_demux_takes_one_element_per_output() {
    // gain → demux(2) → delay → mux(delay, 1) → gain: nothing but the demux says how wide the loop
    // is, and splitting into two outputs without widths means one element each. The mux is then 2
    // wide, which is what the demux needs to split: the guess is confirmed, not assumed.
    let mut m = Model::new("loop");
    m.solver = SolverConfig {
        stop_time: 0.3,
        step: Some(0.1),
        method: Method::Rk4,
        ..SolverConfig::default()
    };
    m.add("g", BlockKind::Gain { gain: 1.0 }).unwrap();
    m.add("d", BlockKind::Demux { outputs: 2 }).unwrap();
    m.add("z", BlockKind::ZeroOrderHold { sample_time: 0.1 })
        .unwrap();
    m.add("one", BlockKind::Constant { value: vec![1.0] })
        .unwrap();
    m.add("mx", BlockKind::Mux { inputs: 2 }).unwrap();
    m.add("t", BlockKind::Terminator).unwrap();
    m.add("y", scope()).unwrap();
    m.connect(("g", 0), ("d", 0));
    m.connect(("d", 0), ("z", 0));
    m.connect(("d", 1), ("t", 0));
    m.connect(("z", 0), ("mx", 0));
    m.connect(("one", 0), ("mx", 1));
    m.connect(("mx", 0), ("g", 0));
    m.connect(("mx", 0), ("y", 0));
    let r = simulate(&m).unwrap();
    assert_eq!(r.signal("y").unwrap().row(0).len(), 2);
}

#[test]
fn a_demux_guess_the_input_contradicts_is_an_error() {
    // The same loop with a three-wide constant in it cannot be split into two equal parts.
    let mut m = Model::new("loop");
    m.add("g", BlockKind::Gain { gain: 1.0 }).unwrap();
    m.add("d", BlockKind::Demux { outputs: 2 }).unwrap();
    m.add("z", BlockKind::ZeroOrderHold { sample_time: 0.1 })
        .unwrap();
    m.add(
        "three",
        BlockKind::Constant {
            value: vec![1.0, 2.0, 3.0],
        },
    )
    .unwrap();
    m.add("mx", BlockKind::Mux { inputs: 2 }).unwrap();
    m.add("t", BlockKind::Terminator).unwrap();
    m.connect(("g", 0), ("d", 0));
    m.connect(("d", 0), ("z", 0));
    m.connect(("d", 1), ("t", 0));
    m.connect(("z", 0), ("mx", 0));
    m.connect(("three", 0), ("mx", 1));
    m.connect(("mx", 0), ("g", 0));
    let e = simulate(&m).unwrap_err().to_string();
    assert!(
        e.contains("inconsistent") || e.contains("equal parts"),
        "{e}"
    );
}
