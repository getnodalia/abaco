// SPDX-License-Identifier: MIT OR Apache-2.0
//! The aerospace functions of Ábaco Script against published values and closed forms
//! (the engine's own tests are in `nodalia-aerospace`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Value};

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
}

fn num(i: &Interp, name: &str) -> f64 {
    let v = i.get(name).unwrap_or_else(|| panic!("no variable {name}"));
    let d = v.to_real().unwrap().d;
    assert_eq!(d.len(), 1, "{name} = {d:?}");
    d[0]
}

fn vecs(i: &Interp, name: &str) -> Vec<f64> {
    i.get(name)
        .cloned()
        .unwrap_or(Value::empty())
        .to_real()
        .unwrap()
        .d
        .into_vec()
}

fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
}

fn fails(src: &str) -> String {
    let mut i = Interp::new();
    i.run(src).expect_err("should fail").message
}

#[test]
fn standard_atmosphere_matches_the_published_table() {
    let i = run("[T, a, P, rho, nu] = stdatm([0 10000]);");
    // Sea level then 10 km geometric.
    let t = vecs(&i, "T");
    near(t[0], 288.15, 1e-9);
    near(vecs(&i, "P")[0], 101_325.0, 1e-6);
    near(vecs(&i, "rho")[0], 1.225, 3e-4);
    near(vecs(&i, "a")[0], 340.294, 2e-3);
    // The 1976 table by geometric altitude: 10 000 m gives T = 223.252 K, P = 26 499.9 Pa.
    near(t[1], 223.252, 0.01);
    near(vecs(&i, "P")[1], 26_499.9, 0.5);
    let j = run("[T, a, P, rho] = stdatm(5000, 15);");
    near(num(&j, "T"), 255.676 + 15.0, 0.01);
}

#[test]
fn airspeed_conversions() {
    let i = run("s = airspeed('mach', 0.8, 11000 / 1.0017); m = s.mach; cas = s.cas; eas = s.eas; tas = s.tas;");
    near(num(&i, "m"), 0.8, 1e-12);
    assert!(num(&i, "cas") < num(&i, "tas") && num(&i, "eas") < num(&i, "cas"));
    let j =
        run("s = airspeed('cas', 150, 5000); back = airspeed('tas', s.tas, 5000); c = back.cas;");
    near(num(&j, "c"), 150.0, 1e-6);
    assert!(fails("airspeed('speed', 1, 0)").contains("'mach', 'tas', 'cas' or 'eas'"));
}

#[test]
fn kepler_and_state_vectors_round_trip() {
    let i = run("[E, nu] = kepler(1.0, 0.3); res = E - 0.3*sin(E) - 1.0;");
    near(num(&i, "res"), 0.0, 1e-13);
    let j = run("[r, v] = coe2rv(7.0e6, 0.1, 0.9, 1.0, 2.0, 3.0);
         c = rv2coe(r, v);
         a = c.a; e = c.e; inc = c.i; raan = c.raan; w = c.argp; nu = c.nu;
         T = c.period;");
    near(num(&j, "a"), 7.0e6, 1e-3);
    near(num(&j, "e"), 0.1, 1e-12);
    near(num(&j, "inc"), 0.9, 1e-12);
    near(num(&j, "raan"), 1.0, 1e-12);
    near(num(&j, "w"), 2.0, 1e-12);
    near(num(&j, "nu"), 3.0, 1e-12);
    // 2π√(a³/μ) with the Earth's μ.
    near(
        num(&j, "T"),
        2.0 * std::f64::consts::PI * (7.0e6_f64.powi(3) / 3.986_004_418e14).sqrt(),
        1e-6,
    );
    // The six elements can be given as one vector, and the central body by name.
    let k = run("[r, v] = coe2rv([3.8e8 0.05 0.1 0 0 0], 'moon'); sp = norm(v);");
    assert!(num(&k, "sp") > 0.0);
}

#[test]
fn two_body_propagation_returns_after_a_period() {
    let i = run("a = 6778137; [r0, v0] = coe2rv(a, 0, 0.9, 0.3, 0, 0);
         T = orbperiod(a);
         [r, v] = orbitprop(r0, v0, [0 T/4 T]);
         err = norm(r(:,3) - r0); quarter = r0' * r(:,2) / a^2;");
    near(num(&i, "T"), 5553.6, 0.1);
    near(num(&i, "err"), 0.0, 1e-3);
    near(num(&i, "quarter"), 0.0, 1e-9);
}

#[test]
fn numerical_propagation_with_j2_regresses_the_node() {
    let i = run("a = 6378137 + 400e3; inc = 51.6*pi/180;
         [r0, v0] = coe2rv(a, 0.0005, inc, 0, 0, 0);
         opts.j2 = 1;
         [r, v] = orbitprop(r0, v0, [0 86400], opts);
         c = rv2coe(r(:,2), v(:,2)); drift = c.raan; drift = drift - 2*pi*(drift > pi);
         [rd, wd, md] = j2rates(a, 0.0005, inc);");
    // About −5° per day.
    near(num(&i, "drift"), num(&i, "rd") * 86_400.0, 0.003);
    near(num(&i, "drift") * 180.0 / std::f64::consts::PI, -5.0, 0.15);
    assert!(
        fails("orbitprop([7e6;0;0],[0;7500;0],[10 5],struct('j2',1))").contains("non-decreasing")
    );
}

#[test]
fn lambert_textbook_example_and_a_propagation_check() {
    let i = run(
        "[v1, v2] = lambert([5000;10000;2100]*1e3, [-14600;2500;7000]*1e3, 3600, 3.986e14);
         [r, v] = orbitprop([5000;10000;2100]*1e3, v1, 3600, 3.986e14);
         miss = norm(r - [-14600;2500;7000]*1e3);",
    );
    let v1 = vecs(&i, "v1");
    for (g, w) in v1.iter().zip([-5992.5, 1925.4, 3245.6]) {
        near(*g, w, 1.0);
    }
    near(num(&i, "miss"), 0.0, 50.0);
    assert!(fails("lambert([7e6;0;0],[-7e6;0;0],3000)").contains("collinear"));
}

#[test]
fn multi_revolution_lambert_flies_to_the_target_on_both_branches() {
    let i = run("r1 = [7e6; 0; 0]; r2 = [0; 9e6; 1e6];
         T = 2*pi*sqrt(8e6^3/3.986004418e14); dt = 2.6*T;
         n = lambertrevs(r1, r2, dt);
         [a1, b1] = lambertn(r1, r2, dt, 2, 'left');
         [a2, b2] = lambertn(r1, r2, dt, 2, 'right');
         [rl, vl] = orbitprop(r1, a1, dt);
         [rr, vr] = orbitprop(r1, a2, dt);
         missl = norm(rl - r2); missr = norm(rr - r2); apart = norm(a1 - a2);");
    assert!(num(&i, "n") >= 2.0);
    near(num(&i, "missl"), 0.0, 1000.0);
    near(num(&i, "missr"), 0.0, 1000.0);
    assert!(num(&i, "apart") > 1.0);
    assert!(fails("lambertn([7e6;0;0],[0;9e6;0],2000,1)").contains("shorter"));
    assert!(fails("lambertn([7e6;0;0],[0;9e6;0],2000,1.5)").contains("whole number"));
    assert!(fails("lambertn([7e6;0;0],[0;9e6;0],2000,-1)").contains("whole number"));
}

#[test]
fn precise_frames_match_the_textbook_example() {
    let i = run("jd = juliandate(2004,4,6,7,51,28.386009-0.4399619);
         rj = [5102.508958e3; 6123.011401e3; 6378.136928e3];
         pef = eci2ecef(jd, rj, 'precise');
         back = ecef2eci(jd, pef, 'precise');
         plain = eci2ecef(jd, rj);
         P = precession(jd); [dpsi, deps, eps] = nutation(2446895.5);
         g = gast(jd); m = gmst(jd);
         err = norm(pef - [-1033.4750313e3; 7901.3055856e3; 6380.3445328e3]);
         round = norm(back - rj); gap = norm(pef - plain);
         dpsi_as = dpsi*180/pi*3600; deps_as = deps*180/pi*3600; orth = norm(P*P' - eye(3));");
    near(num(&i, "err"), 0.0, 5.0);
    near(num(&i, "round"), 0.0, 1e-5);
    near(num(&i, "dpsi_as"), -3.788, 0.01);
    near(num(&i, "deps_as"), 9.443, 0.01);
    near(num(&i, "orth"), 0.0, 1e-12);
    // Precession and nutation move the result by a few kilometres after four years.
    assert!(num(&i, "gap") > 1000.0);
    assert!((num(&i, "g") - num(&i, "m")).abs() < 1e-3);
    assert!(fails("eci2ecef(2451545,[7e6;0;0],'fast')").contains("'precise'"));
}

#[test]
fn sgp4_reproduces_the_verification_vectors_and_refuses_bad_sets() {
    let setup = "l1 = '1 00005U 58002B   00179.78495062  .00000023  00000-0  28098-4 0  4753';
         l2 = '2 00005  34.2682 348.7242 1859667 331.7664  19.3264 10.82419157413667';";
    let i = run(&format!(
        "{setup}
         s = tleread(l1, l2);
         [r, v] = sgp4(l1, l2, [0 360]);
         [re, ve] = sgp4(l1, l2, [0 360], 'ecef');
         r0 = r(:,1); v1 = v(:,2); per = s.period; ecc = s.ecc;
         same_radius = abs(norm(re(:,2)) - norm(r(:,2)));
         ecef_speed_gap = abs(norm(ve(:,1)) - norm(v(:,1)));"
    ));
    let r0 = vecs(&i, "r0");
    for (g, w) in r0.iter().zip([7022465.29266, -1400082.96755, 39.95155]) {
        near(*g, w, 0.05);
    }
    let v1 = vecs(&i, "v1");
    for (g, w) in v1.iter().zip([4741.887409, -4151.817765, -2093.935425]) {
        near(*g, w, 1e-3);
    }
    near(num(&i, "ecc"), 0.1859667, 1e-12);
    near(num(&i, "per"), 86400.0 / 10.82419157, 1e-3);
    near(num(&i, "same_radius"), 0.0, 1e-6);
    // The Earth-fixed speed differs from the inertial one by the rotation of the frame.
    assert!(num(&i, "ecef_speed_gap") > 100.0);
    let e = fails(&format!("{setup} sgp4(l1, l2, 0, 'sun')"));
    assert!(e.contains("'teme' or 'ecef'"), "{e}");
    let e = fails(&format!("{setup} tleread(l1, l1)"));
    assert!(e.contains("tleread"), "{e}");
    let e = fails(&format!(
        "{setup} l2 = strrep(l2, '10.82419157', ' 1.00270000'); sgp4(l1, l2, 0)"
    ));
    assert!(e.contains("checksum") || e.contains("deep"), "{e}");
}

#[test]
fn maneuvers() {
    let i = run("h = hohmann(6678137, 42164000); dv1 = h.dv1; dv2 = h.dv2; tof = h.tof;");
    near(num(&i, "dv1"), 2426.0, 5.0);
    near(num(&i, "dv2"), 1467.0, 5.0);
    near(num(&i, "tof") / 3600.0, 5.28, 0.02);
    let j = run("d = planechange(3074.7, 28.5*pi/180); sso = ssoinc(6378137 + 600e3) * 180/pi;");
    near(num(&j, "d"), 1513.0, 3.0);
    near(num(&j, "sso"), 97.79, 0.05);
    let k = run("b = bielliptic(7e6, 1.4e8, 1e10); h = hohmann(7e6, 1.4e8); win = b.dv < h.dv;");
    assert_eq!(num(&k, "win"), 1.0);
    let m = run("h = hohmann(1.5e11, 2.3e11, 'sun'); dv = h.dv;");
    assert!(num(&m, "dv") > 1000.0);
    assert!(fails("hohmann(1, 2, 'pluto')").contains("unknown body"));
}

#[test]
fn rockets() {
    let i = run("dv = rocketdv(300, 5000, 1000); [r, p] = rocketmass(300, dv, 1000);");
    near(num(&i, "dv"), 4734.7, 0.5);
    near(num(&i, "r"), 5.0, 1e-9);
    near(num(&i, "p"), 4000.0, 1e-6);
    let j = run(
        "s = staging([280 340], [4000 1000], [36000 9000], 500); d = s.dv; m = s.liftoff_mass;",
    );
    near(num(&j, "m"), 50_500.0, 1e-9);
    near(
        num(&j, "d"),
        280.0 * 9.80665 * (50_500.0_f64 / 14_500.0).ln()
            + 340.0 * 9.80665 * (10_500.0_f64 / 1_500.0).ln(),
        1e-6,
    );
    assert!(fails("rocketdv(300, 1000, 5000)").contains("exceeds"));
}

#[test]
fn time_frames_and_coverage() {
    let i = run(
        "jd = juliandate(1992, 8, 20, 12, 14, 0); g = gmst(jd) * 180/pi;
         xyz = lla2ecef(0, 0, 0); back = ecef2lla([xyz; 1e6 2e6 6e6]);
         [az, el, rng] = lookangles([0 0 0], lla2ecef(0, 0, 500e3));
         half = coverage(800e3, 0);",
    );
    near(num(&i, "g"), 152.578_787_81, 1e-5);
    near(vecs(&i, "xyz")[0], 6_378_137.0, 1e-6);
    let back = vecs(&i, "back");
    near(back[0], 0.0, 1e-9);
    near(vecs(&i, "el")[0], 90.0, 1e-9);
    near(vecs(&i, "rng")[0], 500e3, 1e-3);
    near(
        num(&i, "half"),
        (6_378_137.0_f64 / 7_178_137.0).acos().to_degrees(),
        1e-9,
    );
    let j = run("W = walker(2.96e7, 56, 24, 3, 1); n = size(W, 1);");
    near(num(&j, "n"), 24.0, 0.0);
}

#[test]
fn aircraft_helpers() {
    let i = run("[wn, z] = phugoid(100, 15); [ld, cl] = ldmax(0.027, 0.0425); vs = stallspeed(1100*9.80665, 16.2, 1.6, 1.225);");
    near(num(&i, "wn"), 0.1387, 1e-3);
    near(num(&i, "z"), 0.0471, 1e-3);
    near(
        num(&i, "ld"),
        1.0 / (2.0 * (0.027_f64 * 0.0425).sqrt()),
        1e-12,
    );
    near(num(&i, "vs"), 26.07, 0.05);
}

#[test]
fn errors_name_the_function_and_the_problem() {
    assert!(fails("stdatm(90000)").contains("stdatm"));
    assert!(fails("coe2rv(7e6, 1, 0, 0, 0, 0)").contains("coe2rv"));
    assert!(fails("kepler(1, 1)").contains("kepler"));
    assert!(fails("orbitprop([1;2], [1;2;3], 1)").contains("three elements"));
}

#[test]
fn plotearth_adds_a_wireframe_to_the_3d_axes() {
    let mut i = Interp::new();
    i.run("plotearth(); hold on; plot3([7000 7100], [0 100], [0 50]);")
        .unwrap();
    let ax = i.figures.cur().ax();
    assert_eq!(ax.series.len(), 2);
    let globe = &ax.series[0];
    // Radius in kilometres by default: every finite point lies on the WGS 84 equatorial sphere.
    let mut finite = 0;
    for k in 0..globe.x.len() {
        if globe.x[k].is_nan() {
            continue;
        }
        finite += 1;
        let r = (globe.x[k].powi(2) + globe.y[k].powi(2) + globe.z[k].powi(2)).sqrt();
        near(r, 6378.137, 1e-6);
    }
    assert!(finite > 400);
    let mut j = Interp::new();
    j.run("plotearth('m');").unwrap();
    let g = &j.figures.cur().ax().series[0];
    near(
        g.x.iter()
            .copied()
            .find(|v| !v.is_nan())
            .unwrap_or(0.0)
            .abs(),
        6.378_137e6 * (-60.0_f64).to_radians().cos(),
        1.0,
    );
    assert!(fails("plotearth('miles')").contains("plotearth"));
}

// ---- ephemerides, time scales and launch windows ------------------------------------------

const AU: f64 = 1.495_978_707e11;

#[test]
fn planets_sit_where_their_orbits_put_them() {
    // 2020-01-04 is near the Earth's perihelion: about 0.9833 AU from the Sun, moving at about 30.3 km/s.
    let i = run(
        "jd = juliandate(2020, 1, 4); [r, v] = planetpos('earth', jd); d = norm(r); s = norm(v);",
    );
    near(num(&i, "d") / AU, 0.9833, 2e-3);
    near(num(&i, "s") / 1e3, 30.3, 0.2);
    // The ecliptic frame keeps the Earth in the plane (z within a few thousand km); the equatorial one tilts it.
    let j = run(
        "jd = juliandate(2020, 7, 1); [re] = planetpos('earth', jd); [rq] = planetpos('earth', jd, 'equatorial'); \
         a = norm(re) - norm(rq); z = re(3); zq = rq(3);",
    );
    near(num(&j, "a"), 0.0, 1.0);
    assert!(num(&j, "z").abs() < 2.0e7);
    assert!(num(&j, "zq").abs() > 1.0e10); // 0.4 * 1 AU * sin(lon) is far larger
                                           // Several dates give 3-by-n matrices.
    let k = run("[r, v] = planetpos('mars', juliandate(2020, 1, 1) + (0:2)); n = size(r, 2); m = size(v, 1);");
    near(num(&k, "n"), 3.0, 0.0);
    near(num(&k, "m"), 3.0, 0.0);
}

#[test]
fn the_moon_and_the_sun_are_at_their_distances() {
    let i = run(
        "jd = juliandate(2020, 1, 1) + (0:0.5:30); [r, v] = moonpos(jd); d = sqrt(sum(r.^2)); \
         lo = min(d); hi = max(d); [rs, vs] = sunpos(juliandate(2020, 7, 4)); ds = norm(rs);",
    );
    // The lunar distance stays between perigee and apogee limits (356 400 and 406 700 km).
    assert!(num(&i, "lo") > 3.5e8 && num(&i, "hi") < 4.1e8);
    // The Sun is at its farthest (about 1.0167 AU) in early July.
    near(num(&i, "ds") / AU, 1.0167, 2e-3);
}

#[test]
fn time_scales_use_the_published_offsets() {
    let i = run(
        "jd = juliandate(2020, 1, 1); dat = taiminusutc(jd); tt = utc2tt(jd); dt = (tt - jd) * 86400; \
         tdb = tt2tdb(tt); ddb = abs(tdb - tt) * 86400;",
    );
    near(num(&i, "dat"), 37.0, 0.0);
    near(num(&i, "dt"), 69.184, 1e-3);
    assert!(num(&i, "ddb") < 2.0e-3);
    // Leap seconds step on the published dates.
    let j =
        run("a = taiminusutc(juliandate(2016, 12, 31)); b = taiminusutc(juliandate(2017, 1, 1));");
    near(num(&j, "b") - num(&j, "a"), 1.0, 0.0);
    // Vectors keep their shape.
    let k = run(
        "x = utc2tt([2459000.5 2459001.5; 2459002.5 2459003.5]); r = size(x, 1); c = size(x, 2);",
    );
    near(num(&k, "r"), 2.0, 0.0);
    near(num(&k, "c"), 2.0, 0.0);
}

#[test]
fn ephemeris_and_time_errors_say_what_to_fix() {
    assert!(fails("planetpos('pluto', 2459000.5)").contains("unknown body"));
    assert!(fails("planetpos('earth', 2459000.5, 'galactic')").contains("frame"));
    assert!(fails("planetpos('earth', 1.0e9)").contains("planetpos"));
    assert!(fails("moonpos(NaN)").contains("moonpos"));
    assert!(fails("taiminusutc(2400000.5)").contains("taiminusutc"));
    assert!(fails("porkchop('earth', 'earth', 2459000.5, 2459300.5)").contains("different bodies"));
}

#[test]
fn porkchop_finds_the_2020_mars_window() {
    let i = run(
        "jd0 = juliandate(2020, 5, 1); dep = jd0 + (0:4:160); arr = jd0 + 120 + (0:6:300); \
         [vd, va] = porkchop('earth', 'mars', dep, arr); c3 = (vd / 1e3).^2; \
         [best, k] = min(c3(:)); [ia, id] = ind2sub(size(c3), k); \
         nr = size(vd, 1); nc = size(vd, 2); late = dep(id) - jd0; fly = arr(ia) - dep(id);",
    );
    near(num(&i, "nr"), 51.0, 0.0);
    near(num(&i, "nc"), 41.0, 0.0);
    // The missions of 2020 launched in July and spent about 7 months en route, at C3 of 9 to 15.
    assert!(
        num(&i, "best") > 8.0 && num(&i, "best") < 16.0,
        "{}",
        num(&i, "best")
    );
    assert!(num(&i, "late") > 50.0 && num(&i, "late") < 100.0);
    assert!(num(&i, "fly") > 150.0 && num(&i, "fly") < 260.0);
    // Arriving before leaving is not a transfer.
    let j = run("[vd, va] = porkchop('earth', 'mars', 2459000.5, 2458900.5); n = isnan(vd);");
    near(num(&j, "n"), 1.0, 0.0);
}

#[test]
fn sdp4_propagates_deep_space_sets() {
    // A Molniya-type set (12-hour resonance) and a geostationary one (24-hour resonance); the
    // reference states come from an independent implementation of the same model.
    let i = run(
        "l1 = '1 00001U 00001A   20100.50000000  .00000000  00000-0 00000-0 0  999 0';
         l2 = '2 00001  63.4000 120.0000 7400000 270.0000  10.0000  2.00614000    14';
         [r, v] = sgp4(l1, l2, [0 720 10000]);
         s = tleread(l1, l2); per = s.period / 60;
         g1 = '1 00003U 00001A   20300.50000000  .00000000  00000-0 00000-0 0  999 4';
         g2 = '2 00003   0.0500  75.0000 0001000 100.0000 200.0000  1.00270000    17';
         rg = sgp4(g1, g2, 1440); apogee = max(sqrt(sum(r.^2))); gperiod = tleread(g1, g2).period / 60;",
    );
    let r = vecs(&i, "r");
    for (g, w) in r
        .iter()
        .skip(3)
        .take(3)
        .zip([-4520762.206909, 9513056.558995, -1638490.543265])
    {
        near(*g, w, 1e-2);
    }
    for (g, w) in r
        .iter()
        .skip(6)
        .take(3)
        .zip([5770815.420043, -11150549.763912, 680288.333592])
    {
        near(*g, w, 1e-2);
    }
    near(num(&i, "per"), 1440.0 / 2.00614, 1e-3);
    let rg = vecs(&i, "rg");
    for (g, w) in rg
        .iter()
        .zip([40545021.055828, 11588761.385028, -23310.340486])
    {
        near(*g, w, 1e-2);
    }
    assert!(num(&i, "gperiod") > 1430.0);
}
