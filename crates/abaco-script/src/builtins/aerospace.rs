// SPDX-License-Identifier: MIT OR Apache-2.0
//! Aeronautics and spaceflight on top of `nodalia-aerospace`: the standard atmosphere and
//! airspeeds, aircraft performance, orbital mechanics (Kepler, state vectors, Lambert,
//! maneuvers, perturbed propagation), rockets, time and Earth frames, look angles and coverage.
//!
//! Units are SI (m, s, rad) except where a function says degrees (the geodetic and look-angle
//! helpers, as in MATLAB's aerospace functions). Vectors are returned as columns. The central
//! body of an orbital function is the last optional argument: a gravitational parameter in
//! m³/s², or the name of a body (`'earth'`, `'moon'`, `'mars'`, …); the default is the Earth.

use super::{arg, arity, is_flag, one, real_arg, scalar_arg, str_arg, Bf, Out};
use crate::error::{err, Error, Result};
use crate::interp::Interp;
use crate::value::{Arr, StructV, Value};
use nodalia_aerospace::{
    airspeed, atmosphere, bodies, frames, kepler, lambert, maneuver, performance, perturb, rocket,
    sgp4, AeroError,
};

const MAX_ELEMENTS: usize = 1_000_000;

fn ae(name: &str, e: AeroError) -> Error {
    Error::new("Abaco:aerospace", format!("`{name}`: {e}"))
}

fn vec3(args: &[Value], i: usize, name: &str) -> Result<[f64; 3]> {
    let a = real_arg(args, i, name)?;
    match a.d.as_slice() {
        [x, y, z] => Ok([*x, *y, *z]),
        _ => err(
            "Abaco:size",
            format!(
                "`{name}`: argument {} must have three elements, got {}",
                i + 1,
                Value::Num(a).describe()
            ),
        ),
    }
}

fn col3(v: [f64; 3]) -> Value {
    Value::col(v.to_vec())
}

fn central_body(args: &[Value], i: usize, name: &str) -> Result<bodies::Body> {
    match args.get(i) {
        None => Ok(bodies::EARTH),
        Some(Value::Str(s)) => bodies::by_name(s).ok_or_else(|| {
            Error::new(
                "Abaco:aerospace",
                format!(
                    "`{name}`: unknown body '{s}' (known: {})",
                    bodies::ALL
                        .iter()
                        .map(|b| b.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        }),
        Some(v) => {
            let mu = v.scalar_f64(&format!("the gravitational parameter of `{name}`"))?;
            Ok(bodies::Body {
                name: "custom",
                mu,
                radius: f64::NAN,
                j2: 0.0,
                rotation_rate: 0.0,
            })
        }
    }
}

fn central_mu(args: &[Value], i: usize, name: &str) -> Result<f64> {
    Ok(central_body(args, i, name)?.mu)
}

/// Applies `f` to every element, keeping the shape.
fn map(a: &Arr<f64>, mut f: impl FnMut(f64) -> Result<f64>) -> Result<Arr<f64>> {
    let mut d = Vec::with_capacity(a.d.len());
    for &x in &a.d {
        d.push(f(x)?);
    }
    Ok(Arr::new(a.r, a.c, d))
}

fn check_len(n: usize, name: &str) -> Result<()> {
    if n > MAX_ELEMENTS {
        return err(
            "Abaco:size",
            format!("`{name}`: at most {MAX_ELEMENTS} points"),
        );
    }
    Ok(())
}

// ---------- atmosphere, airspeed, aircraft ----------

fn f_stdatm(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "stdatm")?;
    let h = real_arg(a, 0, "stdatm")?;
    let dt = if a.len() > 1 {
        scalar_arg(a, 1, "stdatm")?
    } else {
        0.0
    };
    check_len(h.d.len(), "stdatm")?;
    let mut cols: [Vec<f64>; 5] = Default::default();
    for &x in &h.d {
        let air = atmosphere::at(x, dt).map_err(|e| ae("stdatm", e))?;
        cols[0].push(air.temperature);
        cols[1].push(air.speed_of_sound);
        cols[2].push(air.pressure);
        cols[3].push(air.density);
        cols[4].push(air.kinematic_viscosity());
    }
    Ok(cols
        .into_iter()
        .map(|c| Value::Num(Arr::new(h.r, h.c, c)))
        .collect())
}

fn f_geopotential(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "geopotential")?;
    one(Value::Num(map(&real_arg(a, 0, "geopotential")?, |h| {
        Ok(atmosphere::geopotential(h))
    })?))
}

fn f_pressalt(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "pressalt")?;
    one(Value::Num(map(&real_arg(a, 0, "pressalt")?, |p| {
        atmosphere::pressure_altitude(p).map_err(|e| ae("pressalt", e))
    })?))
}

fn f_airspeed(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "airspeed")?;
    let kind = str_arg(a, 0, "airspeed")?.to_ascii_lowercase();
    let v = scalar_arg(a, 1, "airspeed")?;
    let h = scalar_arg(a, 2, "airspeed")?;
    let dt = if a.len() > 3 {
        scalar_arg(a, 3, "airspeed")?
    } else {
        0.0
    };
    let s = match kind.as_str() {
        "mach" => airspeed::from_mach(v, h, dt),
        "tas" => airspeed::from_tas(v, h, dt),
        "cas" => airspeed::from_cas(v, h, dt),
        "eas" => airspeed::from_eas(v, h, dt),
        other => {
            return err(
                "Abaco:aerospace",
                format!(
                "`airspeed`: the first argument is 'mach', 'tas', 'cas' or 'eas', got '{other}'"
            ),
            )
        }
    }
    .map_err(|e| ae("airspeed", e))?;
    let mut st = StructV::default();
    st.set("mach", Value::num(s.mach));
    st.set("tas", Value::num(s.tas));
    st.set("cas", Value::num(s.cas));
    st.set("eas", Value::num(s.eas));
    st.set("q", Value::num(s.dynamic_pressure));
    one(Value::Struct(Box::new(st)))
}

fn f_stallspeed(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 5, "stallspeed")?;
    let plane = performance::Aircraft {
        weight: scalar_arg(a, 0, "stallspeed")?,
        area: scalar_arg(a, 1, "stallspeed")?,
        cd0: 0.02,
        k: 0.05,
        cl_max: scalar_arg(a, 2, "stallspeed")?,
    };
    let n = if a.len() > 4 {
        scalar_arg(a, 4, "stallspeed")?
    } else {
        1.0
    };
    let v = plane
        .stall_speed(scalar_arg(a, 3, "stallspeed")?, n)
        .map_err(|e| ae("stallspeed", e))?;
    one(Value::num(v))
}

fn f_ldmax(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "ldmax")?;
    let plane = performance::Aircraft {
        weight: 1.0,
        area: 1.0,
        cd0: scalar_arg(a, 0, "ldmax")?,
        k: scalar_arg(a, 1, "ldmax")?,
        cl_max: 1.0,
    };
    let ld = plane.max_lift_to_drag().map_err(|e| ae("ldmax", e))?;
    let cl = plane.cl_best_glide().map_err(|e| ae("ldmax", e))?;
    Ok(vec![Value::num(ld), Value::num(cl)])
}

fn f_breguet(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 5, 5, "breguet")?;
    let r = performance::breguet_range_jet(
        scalar_arg(a, 0, "breguet")?,
        scalar_arg(a, 1, "breguet")?,
        scalar_arg(a, 2, "breguet")?,
        scalar_arg(a, 3, "breguet")?,
        scalar_arg(a, 4, "breguet")?,
    )
    .map_err(|e| ae("breguet", e))?;
    one(Value::num(r))
}

fn f_phugoid(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "phugoid")?;
    let (wn, z) = performance::phugoid(scalar_arg(a, 0, "phugoid")?, scalar_arg(a, 1, "phugoid")?)
        .map_err(|e| ae("phugoid", e))?;
    Ok(vec![Value::num(wn), Value::num(z)])
}

fn f_shortperiod(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 5, 5, "shortperiod")?;
    let (wn, z) = performance::short_period(
        scalar_arg(a, 0, "shortperiod")?,
        scalar_arg(a, 1, "shortperiod")?,
        scalar_arg(a, 2, "shortperiod")?,
        scalar_arg(a, 3, "shortperiod")?,
        scalar_arg(a, 4, "shortperiod")?,
    )
    .map_err(|e| ae("shortperiod", e))?;
    Ok(vec![Value::num(wn), Value::num(z)])
}

// ---------- orbits ----------

fn f_kepler(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "kepler")?;
    let m = real_arg(a, 0, "kepler")?;
    let e = scalar_arg(a, 1, "kepler")?;
    check_len(m.d.len(), "kepler")?;
    let (mut big, mut nu) = (Vec::new(), Vec::new());
    for &x in &m.d {
        if e < 1.0 {
            let ea = kepler::eccentric_from_mean(x, e).map_err(|er| ae("kepler", er))?;
            big.push(ea);
            nu.push(kepler::true_from_eccentric(ea, e));
        } else {
            let f = kepler::hyperbolic_from_mean(x, e).map_err(|er| ae("kepler", er))?;
            big.push(f);
            nu.push(kepler::true_from_mean(x, e).map_err(|er| ae("kepler", er))?);
        }
    }
    Ok(vec![
        Value::Num(Arr::new(m.r, m.c, big)),
        Value::Num(Arr::new(m.r, m.c, nu)),
    ])
}

fn elements_from(a: &[Value], name: &str) -> Result<(kepler::Elements, usize)> {
    let first = real_arg(a, 0, name)?;
    if first.d.len() == 6 {
        let d = &first.d;
        return Ok((
            kepler::Elements {
                a: d[0],
                e: d[1],
                i: d[2],
                raan: d[3],
                argp: d[4],
                nu: d[5],
            },
            1,
        ));
    }
    Ok((
        kepler::Elements {
            a: scalar_arg(a, 0, name)?,
            e: scalar_arg(a, 1, name)?,
            i: scalar_arg(a, 2, name)?,
            raan: scalar_arg(a, 3, name)?,
            argp: scalar_arg(a, 4, name)?,
            nu: scalar_arg(a, 5, name)?,
        },
        6,
    ))
}

fn f_coe2rv(_: &mut Interp, a: &[Value], _: usize) -> Out {
    if a.is_empty() {
        return arity(a, 1, 7, "coe2rv").map(|_| vec![]);
    }
    let (el, used) = elements_from(a, "coe2rv")?;
    arity(a, used, used + 1, "coe2rv")?;
    let mu = central_mu(a, used, "coe2rv")?;
    let (r, v) = el.to_state(mu).map_err(|e| ae("coe2rv", e))?;
    Ok(vec![col3(r), col3(v)])
}

fn f_rv2coe(_: &mut Interp, a: &[Value], nargout: usize) -> Out {
    arity(a, 2, 3, "rv2coe")?;
    let (r, v) = (vec3(a, 0, "rv2coe")?, vec3(a, 1, "rv2coe")?);
    let mu = central_mu(a, 2, "rv2coe")?;
    let el = kepler::Elements::from_state(mu, r, v).map_err(|e| ae("rv2coe", e))?;
    if nargout > 1 {
        return Ok(vec![
            Value::num(el.a),
            Value::num(el.e),
            Value::num(el.i),
            Value::num(el.raan),
            Value::num(el.argp),
            Value::num(el.nu),
        ]);
    }
    let mut s = StructV::default();
    for (k, x) in [
        ("a", el.a),
        ("e", el.e),
        ("i", el.i),
        ("raan", el.raan),
        ("argp", el.argp),
        ("nu", el.nu),
    ] {
        s.set(k, Value::num(x));
    }
    s.set("p", Value::num(el.semi_latus_rectum()));
    s.set("rp", Value::num(el.periapsis()));
    s.set(
        "ra",
        Value::num(if el.e < 1.0 {
            el.apoapsis()
        } else {
            f64::INFINITY
        }),
    );
    s.set("period", Value::num(el.period(mu).unwrap_or(f64::INFINITY)));
    one(Value::Struct(Box::new(s)))
}

fn f_orbitprop(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "orbitprop")?;
    let (r0, v0) = (vec3(a, 0, "orbitprop")?, vec3(a, 1, "orbitprop")?);
    let t = real_arg(a, 2, "orbitprop")?;
    check_len(t.d.len(), "orbitprop")?;
    let mut states = Vec::with_capacity(t.d.len());
    match a.get(3) {
        Some(Value::Struct(opts)) => {
            let body = match opts.get("central") {
                Some(v) => central_body(std::slice::from_ref(v), 0, "orbitprop")?,
                None => bodies::EARTH,
            };
            let get = |k: &str| -> Result<Option<f64>> {
                opts.get(k)
                    .map(|v| v.scalar_f64(&format!("the option '{k}'")))
                    .transpose()
            };
            let j2 = get("j2")?.is_some_and(|x| x != 0.0);
            let drag = match get("bc")? {
                Some(bc) => Some(perturb::Drag {
                    ballistic_coefficient: bc,
                    h0: get("h0")?.unwrap_or(0.0),
                    rho0: get("rho0")?.unwrap_or(1.225),
                    scale_height: get("H")?.unwrap_or(8_500.0),
                }),
                None => None,
            };
            if !body.radius.is_finite() {
                return err(
                    "Abaco:aerospace",
                    "`orbitprop`: perturbations need a named body, not a bare gravitational parameter",
                );
            }
            // The integrator wants non-decreasing times from t = 0.
            if t.d.windows(2).any(|w| w[1] < w[0]) || t.d.iter().any(|&x| x < 0.0) {
                return err(
                    "Abaco:aerospace",
                    "`orbitprop`: with options the times must be non-negative and non-decreasing",
                );
            }
            states = perturb::propagate(&body, &perturb::Forces { j2, drag }, r0, v0, &t.d)
                .map_err(|e| ae("orbitprop", e))?;
        }
        other => {
            let mu = central_mu(
                std::slice::from_ref(&other.cloned().unwrap_or(Value::text("earth"))),
                0,
                "orbitprop",
            )?;
            for &dt in &t.d {
                states.push(kepler::propagate(mu, r0, v0, dt).map_err(|e| ae("orbitprop", e))?);
            }
        }
    }
    let n = states.len();
    let mut rr = Vec::with_capacity(3 * n);
    let mut vv = Vec::with_capacity(3 * n);
    for (r, v) in &states {
        rr.extend_from_slice(r);
        vv.extend_from_slice(v);
    }
    Ok(vec![Value::mat(3, n, rr), Value::mat(3, n, vv)])
}

fn f_lambert(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 5, "lambert")?;
    let (r1, r2) = (vec3(a, 0, "lambert")?, vec3(a, 1, "lambert")?);
    let dt = scalar_arg(a, 2, "lambert")?;
    let mut dir = lambert::Direction::Prograde;
    let mut central = None;
    for (k, v) in a.iter().enumerate().skip(3) {
        if is_flag(a, k, "retrograde") {
            dir = lambert::Direction::Retrograde;
        } else if is_flag(a, k, "prograde") {
            dir = lambert::Direction::Prograde;
        } else {
            central = Some(v.clone());
        }
    }
    let mu = match central {
        Some(c) => central_mu(&[c], 0, "lambert")?,
        None => bodies::EARTH.mu,
    };
    let t = lambert::solve(mu, r1, r2, dt, dir).map_err(|e| ae("lambert", e))?;
    Ok(vec![col3(t.v1), col3(t.v2)])
}

/// Reads the optional `'retrograde'`/`'prograde'` flag and central body that end a Lambert call.
fn lambert_tail(
    a: &[Value],
    from: usize,
    name: &str,
    mut branch: Option<&mut lambert::Branch>,
) -> Result<(lambert::Direction, f64)> {
    let mut dir = lambert::Direction::Prograde;
    let mut central = None;
    for (k, v) in a.iter().enumerate().skip(from) {
        if is_flag(a, k, "retrograde") {
            dir = lambert::Direction::Retrograde;
        } else if is_flag(a, k, "prograde") {
            dir = lambert::Direction::Prograde;
        } else if is_flag(a, k, "left") && branch.is_some() {
            if let Some(b) = branch.as_deref_mut() {
                *b = lambert::Branch::Left;
            }
        } else if is_flag(a, k, "right") && branch.is_some() {
            if let Some(b) = branch.as_deref_mut() {
                *b = lambert::Branch::Right;
            }
        } else {
            central = Some(v.clone());
        }
    }
    let mu = match central {
        Some(c) => central_mu(&[c], 0, name)?,
        None => bodies::EARTH.mu,
    };
    Ok((dir, mu))
}

/// `[v1, v2] = lambertn(r1, r2, dt, N[, 'left'|'right'][, 'retrograde'][, body])`: Lambert's
/// problem with `N` full revolutions (two solutions; `'right'` is the default branch).
fn f_lambertn(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 7, "lambertn")?;
    let (r1, r2) = (vec3(a, 0, "lambertn")?, vec3(a, 1, "lambertn")?);
    let dt = scalar_arg(a, 2, "lambertn")?;
    let n = scalar_arg(a, 3, "lambertn")?;
    if !(n.is_finite() && n >= 0.0 && n.fract() == 0.0 && n <= f64::from(lambert::MAX_REVOLUTIONS))
    {
        return err(
            "Abaco:aerospace",
            format!(
                "`lambertn`: the number of revolutions must be a whole number from 0 to {}",
                lambert::MAX_REVOLUTIONS
            ),
        );
    }
    let mut branch = lambert::Branch::Right;
    let (dir, mu) = lambert_tail(a, 4, "lambertn", Some(&mut branch))?;
    let t = lambert::solve_revolutions(mu, r1, r2, dt, dir, n as u32, branch)
        .map_err(|e| ae("lambertn", e))?;
    Ok(vec![col3(t.v1), col3(t.v2)])
}

/// `n = lambertrevs(r1, r2, dt[, 'retrograde'][, body])`: the most full revolutions that admit a
/// transfer in `dt` (0 when only the short transfer exists).
fn f_lambertrevs(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 5, "lambertrevs")?;
    let (r1, r2) = (vec3(a, 0, "lambertrevs")?, vec3(a, 1, "lambertrevs")?);
    let dt = scalar_arg(a, 2, "lambertrevs")?;
    let (dir, mu) = lambert_tail(a, 3, "lambertrevs", None)?;
    let n = lambert::max_revolutions(mu, r1, r2, dt, dir).map_err(|e| ae("lambertrevs", e))?;
    one(Value::num(f64::from(n)))
}

/// `s = tleread(line1, line2)`: reads a two-line element set (checksums are verified). Fields:
/// `catalog`, `epoch` (Julian date), `bstar`, `inc`, `raan`, `ecc`, `argp`, `M` (rad), `n` (rad/min)
/// and `period` (s).
fn f_tleread(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "tleread")?;
    let tle = sgp4::parse_tle(str_arg(a, 0, "tleread")?, str_arg(a, 1, "tleread")?)
        .map_err(|e| ae("tleread", e))?;
    let mut s = StructV::default();
    s.set("catalog", Value::num(f64::from(tle.catalog)));
    s.set("epoch", Value::num(tle.epoch_jd));
    s.set("bstar", Value::num(tle.bstar));
    s.set("inc", Value::num(tle.inclination));
    s.set("raan", Value::num(tle.raan));
    s.set("ecc", Value::num(tle.eccentricity));
    s.set("argp", Value::num(tle.arg_perigee));
    s.set("M", Value::num(tle.mean_anomaly));
    s.set("n", Value::num(tle.mean_motion));
    s.set(
        "period",
        Value::num(std::f64::consts::TAU / tle.mean_motion * 60.0),
    );
    one(Value::Struct(Box::new(s)))
}

/// `[r, v] = sgp4(line1, line2, tmin[, 'ecef'])`: SGP4 (SDP4 for periods of 225 minutes or more) position (m) and velocity (m/s), one column
/// per time `tmin` (minutes since the element-set epoch), in TEME or, with `'ecef'`, rotated to the
/// Earth-fixed frame by the sidereal angle.
fn f_sgp4(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "sgp4")?;
    let tle = sgp4::parse_tle(str_arg(a, 0, "sgp4")?, str_arg(a, 1, "sgp4")?)
        .map_err(|e| ae("sgp4", e))?;
    let model = sgp4::Sgp4::new(&tle).map_err(|e| ae("sgp4", e))?;
    let times = real_arg(a, 2, "sgp4")?;
    if times.d.len() > MAX_ELEMENTS / 6 {
        return err("Abaco:size", "`sgp4`: too many output times");
    }
    let ecef = match a.get(3) {
        None => false,
        Some(_) if is_flag(a, 3, "ecef") => true,
        Some(_) if is_flag(a, 3, "teme") => false,
        Some(_) => {
            return err(
                "Abaco:aerospace",
                "`sgp4`: the optional fourth argument is 'teme' or 'ecef'",
            )
        }
    };
    let n = times.d.len();
    let mut rr = Vec::with_capacity(3 * n);
    let mut vv = Vec::with_capacity(3 * n);
    for &t in &times.d {
        let (mut r, mut v) = model.propagate(t).map_err(|e| ae("sgp4", e))?;
        if ecef {
            let jd = model.epoch_jd() + t / 1440.0;
            r = frames::eci_to_ecef(r, jd).map_err(|e| ae("sgp4", e))?;
            // The velocity in the rotating frame also loses the frame's own motion.
            let w = bodies::EARTH.rotation_rate;
            let vr = frames::eci_to_ecef(v, jd).map_err(|e| ae("sgp4", e))?;
            v = [vr[0] + w * r[1], vr[1] - w * r[0], vr[2]];
        }
        rr.extend_from_slice(&r);
        vv.extend_from_slice(&v);
    }
    Ok(vec![Value::mat(3, n, rr), Value::mat(3, n, vv)])
}

fn f_hohmann(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "hohmann")?;
    let mu = central_mu(a, 2, "hohmann")?;
    let h = maneuver::hohmann(
        mu,
        scalar_arg(a, 0, "hohmann")?,
        scalar_arg(a, 1, "hohmann")?,
    )
    .map_err(|e| ae("hohmann", e))?;
    let mut s = StructV::default();
    s.set("dv1", Value::num(h.dv1));
    s.set("dv2", Value::num(h.dv2));
    s.set("dv", Value::num(h.total));
    s.set("tof", Value::num(h.time));
    s.set("a", Value::num(h.a_transfer));
    one(Value::Struct(Box::new(s)))
}

fn f_bielliptic(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "bielliptic")?;
    let mu = central_mu(a, 3, "bielliptic")?;
    let b = maneuver::bielliptic(
        mu,
        scalar_arg(a, 0, "bielliptic")?,
        scalar_arg(a, 1, "bielliptic")?,
        scalar_arg(a, 2, "bielliptic")?,
    )
    .map_err(|e| ae("bielliptic", e))?;
    let mut s = StructV::default();
    s.set("dv1", Value::num(b.dv1));
    s.set("dv2", Value::num(b.dv2));
    s.set("dv3", Value::num(b.dv3));
    s.set("dv", Value::num(b.total));
    s.set("tof", Value::num(b.time));
    one(Value::Struct(Box::new(s)))
}

fn f_planechange(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "planechange")?;
    let dv = maneuver::plane_change(
        scalar_arg(a, 0, "planechange")?,
        scalar_arg(a, 1, "planechange")?,
    )
    .map_err(|e| ae("planechange", e))?;
    one(Value::num(dv))
}

fn f_ssoinc(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 3, "ssoinc")?;
    let e = if a.len() > 1 {
        scalar_arg(a, 1, "ssoinc")?
    } else {
        0.0
    };
    let body = central_body(a, 2, "ssoinc")?;
    if !body.radius.is_finite() {
        return err("Abaco:aerospace", "`ssoinc` needs a named body");
    }
    let i = perturb::sun_synchronous_inclination(&body, scalar_arg(a, 0, "ssoinc")?, e)
        .map_err(|er| ae("ssoinc", er))?;
    one(Value::num(i))
}

fn f_visviva(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "visviva")?;
    let mu = central_mu(a, 2, "visviva")?;
    let v = kepler::vis_viva(
        mu,
        scalar_arg(a, 0, "visviva")?,
        scalar_arg(a, 1, "visviva")?,
    )
    .map_err(|e| ae("visviva", e))?;
    one(Value::num(v))
}

fn f_orbperiod(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "orbperiod")?;
    let mu = central_mu(a, 1, "orbperiod")?;
    let el = kepler::Elements {
        a: scalar_arg(a, 0, "orbperiod")?,
        e: 0.0,
        i: 0.0,
        raan: 0.0,
        argp: 0.0,
        nu: 0.0,
    };
    one(Value::num(el.period(mu).map_err(|e| ae("orbperiod", e))?))
}

fn f_j2rates(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "j2rates")?;
    let body = central_body(a, 3, "j2rates")?;
    if !body.radius.is_finite() {
        return err("Abaco:aerospace", "`j2rates` needs a named body");
    }
    let el = kepler::Elements {
        a: scalar_arg(a, 0, "j2rates")?,
        e: scalar_arg(a, 1, "j2rates")?,
        i: scalar_arg(a, 2, "j2rates")?,
        raan: 0.0,
        argp: 0.0,
        nu: 0.0,
    };
    let r = perturb::j2_secular_rates(&body, &el).map_err(|e| ae("j2rates", e))?;
    Ok(vec![
        Value::num(r.raan_dot),
        Value::num(r.argp_dot),
        Value::num(r.mean_anomaly_dot),
    ])
}

fn f_bodyconst(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "bodyconst")?;
    let body = central_body(a, 0, "bodyconst")?;
    let mut s = StructV::default();
    s.set("mu", Value::num(body.mu));
    s.set("radius", Value::num(body.radius));
    s.set("j2", Value::num(body.j2));
    s.set("omega", Value::num(body.rotation_rate));
    one(Value::Struct(Box::new(s)))
}

// ---------- rockets ----------

fn f_rocketdv(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 3, "rocketdv")?;
    let dv = rocket::delta_v(
        scalar_arg(a, 0, "rocketdv")?,
        scalar_arg(a, 1, "rocketdv")?,
        scalar_arg(a, 2, "rocketdv")?,
    )
    .map_err(|e| ae("rocketdv", e))?;
    one(Value::num(dv))
}

fn f_rocketmass(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "rocketmass")?;
    let isp = scalar_arg(a, 0, "rocketmass")?;
    let dv = scalar_arg(a, 1, "rocketmass")?;
    let ratio = rocket::mass_ratio(isp, dv).map_err(|e| ae("rocketmass", e))?;
    if a.len() == 3 {
        let prop = rocket::propellant_for(isp, dv, scalar_arg(a, 2, "rocketmass")?)
            .map_err(|e| ae("rocketmass", e))?;
        return Ok(vec![Value::num(ratio), Value::num(prop)]);
    }
    one(Value::num(ratio))
}

fn f_staging(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 4, "staging")?;
    let isp = real_arg(a, 0, "staging")?;
    let dry = real_arg(a, 1, "staging")?;
    let prop = real_arg(a, 2, "staging")?;
    if isp.d.len() != dry.d.len() || dry.d.len() != prop.d.len() {
        return err(
            "Abaco:size",
            "`staging`: isp, dry and prop need one entry per stage",
        );
    }
    let stages: Vec<rocket::Stage> = (0..isp.d.len())
        .map(|k| rocket::Stage {
            dry_mass: dry.d.get(k).copied().unwrap_or(0.0),
            propellant: prop.d.get(k).copied().unwrap_or(0.0),
            isp: isp.d.get(k).copied().unwrap_or(0.0),
            thrust: 1.0,
        })
        .collect();
    let s = rocket::staging(&stages, scalar_arg(a, 3, "staging")?).map_err(|e| ae("staging", e))?;
    let mut st = StructV::default();
    st.set("dv", Value::num(s.total_dv));
    st.set("stage_dv", Value::row(s.stage_dv));
    st.set("liftoff_mass", Value::num(s.liftoff_mass));
    one(Value::Struct(Box::new(st)))
}

// ---------- time, frames, coverage ----------

fn f_juliandate(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 6, "juliandate")?;
    let get = |i: usize| -> Result<f64> {
        if i < a.len() {
            scalar_arg(a, i, "juliandate")
        } else {
            Ok(0.0)
        }
    };
    let whole = |x: f64, what: &str| -> Result<i64> {
        if x.fract() == 0.0 && x.abs() < 1e7 {
            Ok(x as i64)
        } else {
            err(
                "Abaco:type",
                format!("`juliandate`: {what} must be a whole number"),
            )
        }
    };
    let jd = frames::julian_date(
        whole(get(0)?, "the year")? as i32,
        whole(get(1)?, "the month")?.clamp(0, 99) as u32,
        whole(get(2)?, "the day")?.clamp(0, 99) as u32,
        whole(get(3)?, "the hour")?.clamp(0, 99) as u32,
        whole(get(4)?, "the minute")?.clamp(0, 99) as u32,
        get(5)?,
    )
    .map_err(|e| ae("juliandate", e))?;
    one(Value::num(jd))
}

fn f_gmst(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "gmst")?;
    one(Value::Num(map(&real_arg(a, 0, "gmst")?, |jd| {
        frames::gmst(jd).map_err(|e| ae("gmst", e))
    })?))
}

/// `r = eci2ecef(jd, r_eci[, 'precise'])`: rotation about the pole by the mean sidereal angle, or
/// with `'precise'` the IAU 1976 precession and the truncated IAU 1980 nutation as well.
fn f_eci2ecef(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "eci2ecef")?;
    let jd = scalar_arg(a, 0, "eci2ecef")?;
    let r = vec3(a, 1, "eci2ecef")?;
    let out = if precise_flag(a, 2, "eci2ecef")? {
        frames::eci_to_ecef_precise(r, jd)
    } else {
        frames::eci_to_ecef(r, jd)
    };
    one(col3(out.map_err(|e| ae("eci2ecef", e))?))
}

/// `r = ecef2eci(jd, r_ecef[, 'precise'])`: the inverse of `eci2ecef`.
fn f_ecef2eci(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "ecef2eci")?;
    let jd = scalar_arg(a, 0, "ecef2eci")?;
    let r = vec3(a, 1, "ecef2eci")?;
    let out = if precise_flag(a, 2, "ecef2eci")? {
        frames::ecef_to_eci_precise(r, jd)
    } else {
        frames::ecef_to_eci(r, jd)
    };
    one(col3(out.map_err(|e| ae("ecef2eci", e))?))
}

fn precise_flag(a: &[Value], i: usize, name: &str) -> Result<bool> {
    if a.get(i).is_none() {
        return Ok(false);
    }
    if is_flag(a, i, "precise") {
        Ok(true)
    } else {
        err(
            "Abaco:aerospace",
            format!("`{name}`: the optional third argument is the string 'precise'"),
        )
    }
}

/// `theta = gast(jd)`: Greenwich apparent sidereal time, rad (mean time plus the equation of the
/// equinoxes).
fn f_gast(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "gast")?;
    one(Value::Num(map(&real_arg(a, 0, "gast")?, |jd| {
        frames::gast(jd).map_err(|e| ae("gast", e))
    })?))
}

/// `[dpsi, deps, eps] = nutation(jd)`: nutation in longitude and obliquity and the mean
/// obliquity, rad.
fn f_nutation(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "nutation")?;
    let jd = scalar_arg(a, 0, "nutation")?;
    let (dpsi, deps) = frames::nutation_angles(jd).map_err(|e| ae("nutation", e))?;
    let eps = frames::mean_obliquity(jd).map_err(|e| ae("nutation", e))?;
    Ok(vec![Value::num(dpsi), Value::num(deps), Value::num(eps)])
}

/// `P = precession(jd)`: the 3×3 matrix from J2000 to mean-of-date coordinates (IAU 1976).
fn f_precession(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "precession")?;
    let jd = scalar_arg(a, 0, "precession")?;
    let m = frames::precession_matrix(jd).map_err(|e| ae("precession", e))?;
    let mut d = Vec::with_capacity(9);
    for j in 0..3 {
        for row in &m {
            d.push(row[j]);
        }
    }
    one(Value::mat(3, 3, d))
}

/// An n×3 matrix (or a 3-element vector) as rows of three numbers.
fn rows3(v: &Value, name: &str) -> Result<(Vec<[f64; 3]>, bool)> {
    let a = v
        .to_real()
        .map_err(|e| Error::new(&e.id, format!("`{name}`: {}", e.message)))?;
    if a.c == 3 && a.r >= 1 {
        check_len(a.r, name)?;
        let rows = (0..a.r)
            .map(|i| [a.d[i], a.d[a.r + i], a.d[2 * a.r + i]])
            .collect();
        return Ok((rows, false));
    }
    if a.d.len() == 3 {
        return Ok((vec![[a.d[0], a.d[1], a.d[2]]], true));
    }
    err(
        "Abaco:size",
        format!("`{name}` needs an n-by-3 matrix, got {}", v.describe()),
    )
}

fn from_rows3(rows: Vec<[f64; 3]>) -> Value {
    let n = rows.len();
    let mut d = vec![0.0; 3 * n];
    for (i, r) in rows.iter().enumerate() {
        for k in 0..3 {
            d[k * n + i] = r[k];
        }
    }
    Value::mat(n, 3, d)
}

fn f_lla2ecef(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 3, "lla2ecef")?;
    let rows = if a.len() == 3 {
        vec![[
            scalar_arg(a, 0, "lla2ecef")?,
            scalar_arg(a, 1, "lla2ecef")?,
            scalar_arg(a, 2, "lla2ecef")?,
        ]]
    } else {
        rows3(arg(a, 0, "lla2ecef")?, "lla2ecef")?.0
    };
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let g = frames::Geodetic {
            lat: r[0].to_radians(),
            lon: r[1].to_radians(),
            height: r[2],
        };
        out.push(frames::geodetic_to_ecef(g).map_err(|e| ae("lla2ecef", e))?);
    }
    one(from_rows3(out))
}

fn f_ecef2lla(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "ecef2lla")?;
    let (rows, _) = rows3(&a[0], "ecef2lla")?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let g = frames::ecef_to_geodetic(r).map_err(|e| ae("ecef2lla", e))?;
        out.push([g.lat.to_degrees(), g.lon.to_degrees(), g.height]);
    }
    one(from_rows3(out))
}

fn f_lookangles(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "lookangles")?;
    let st = vec3(a, 0, "lookangles")?;
    let (targets, _) = rows3(&a[1], "lookangles")?;
    let station = frames::Geodetic {
        lat: st[0].to_radians(),
        lon: st[1].to_radians(),
        height: st[2],
    };
    let n = targets.len();
    let (mut az, mut el, mut rng) = (
        Vec::with_capacity(n),
        Vec::with_capacity(n),
        Vec::with_capacity(n),
    );
    for t in targets {
        let l = frames::look_angles(station, t).map_err(|e| ae("lookangles", e))?;
        az.push(l.azimuth.to_degrees());
        el.push(l.elevation.to_degrees());
        rng.push(l.range);
    }
    Ok(vec![Value::col(az), Value::col(el), Value::col(rng)])
}

fn f_coverage(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "coverage")?;
    let radius = if a.len() > 2 {
        scalar_arg(a, 2, "coverage")?
    } else {
        bodies::EARTH.radius
    };
    let l = frames::coverage_half_angle(
        scalar_arg(a, 0, "coverage")?,
        scalar_arg(a, 1, "coverage")?.to_radians(),
        radius,
    )
    .map_err(|e| ae("coverage", e))?;
    one(Value::num(l.to_degrees()))
}

fn f_walker(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 5, 5, "walker")?;
    let t = a[2].scalar_usize("the number of satellites")?;
    let p = a[3].scalar_usize("the number of planes")?;
    let f = a[4].scalar_usize("the phasing")?;
    let sats = frames::walker_delta(
        scalar_arg(a, 0, "walker")?,
        scalar_arg(a, 1, "walker")?.to_radians(),
        t,
        p,
        f,
    )
    .map_err(|e| ae("walker", e))?;
    let n = sats.len();
    let mut d = vec![0.0; 6 * n];
    for (i, s) in sats.iter().enumerate() {
        for (k, x) in [s.a, s.e, s.i, s.raan, s.argp, s.nu]
            .into_iter()
            .enumerate()
        {
            d[k * n + i] = x;
        }
    }
    one(Value::mat(n, 6, d))
}

pub const TABLE: &[(&str, Bf)] = &[
    ("airspeed", f_airspeed),
    ("bielliptic", f_bielliptic),
    ("bodyconst", f_bodyconst),
    ("breguet", f_breguet),
    ("coe2rv", f_coe2rv),
    ("coverage", f_coverage),
    ("ecef2eci", f_ecef2eci),
    ("ecef2lla", f_ecef2lla),
    ("eci2ecef", f_eci2ecef),
    ("geopotential", f_geopotential),
    ("gast", f_gast),
    ("gmst", f_gmst),
    ("nutation", f_nutation),
    ("precession", f_precession),
    ("hohmann", f_hohmann),
    ("sgp4", f_sgp4),
    ("tleread", f_tleread),
    ("stdatm", f_stdatm),
    ("j2rates", f_j2rates),
    ("juliandate", f_juliandate),
    ("kepler", f_kepler),
    ("lambert", f_lambert),
    ("lambertn", f_lambertn),
    ("lambertrevs", f_lambertrevs),
    ("ldmax", f_ldmax),
    ("lla2ecef", f_lla2ecef),
    ("lookangles", f_lookangles),
    ("orbitprop", f_orbitprop),
    ("orbperiod", f_orbperiod),
    ("phugoid", f_phugoid),
    ("planechange", f_planechange),
    ("pressalt", f_pressalt),
    ("rocketdv", f_rocketdv),
    ("rocketmass", f_rocketmass),
    ("rv2coe", f_rv2coe),
    ("shortperiod", f_shortperiod),
    ("ssoinc", f_ssoinc),
    ("stallspeed", f_stallspeed),
    ("staging", f_staging),
    ("visviva", f_visviva),
    ("walker", f_walker),
];
