// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ephemerides, time scales and launch-window search on top of `nodalia-aerospace`:
//! `planetpos`, `moonpos`, `sunpos`, `taiminusutc`, `utc2tt`, `tt2tdb` and `porkchop`.
//!
//! Julian dates are TDB for the ephemerides (see `utc2tt` and `tt2tdb` to get there from UTC),
//! positions are metres and velocities m/s, as columns, in the J2000 ecliptic unless `'equatorial'`
//! is given (the J2000 mean equator, the frame the other aerospace functions use for inertial
//! vectors).

use super::{arity, is_flag, real_arg, str_arg, Bf, Out};
use crate::error::{err, Error, Result};
use crate::interp::Interp;
use crate::value::{Arr, Value};
use nodalia_aerospace::ephemeris::{self, Planet};
use nodalia_aerospace::{mission, timescales, AeroError};

const MAX_DATES: usize = 1_000_000;

fn ae(name: &str, e: AeroError) -> Error {
    Error::new("Abaco:aerospace", format!("`{name}`: {e}"))
}

/// Whether the optional frame argument at `i` asks for the equatorial frame.
fn equatorial(a: &[Value], i: usize, name: &str) -> Result<bool> {
    match a.get(i) {
        None => Ok(false),
        Some(_) if is_flag(a, i, "equatorial") => Ok(true),
        Some(_) if is_flag(a, i, "ecliptic") => Ok(false),
        Some(_) => err(
            "Abaco:aerospace",
            format!("`{name}`: the optional frame is 'ecliptic' or 'equatorial'"),
        ),
    }
}

fn planet(a: &[Value], i: usize, name: &str) -> Result<Planet> {
    let s = str_arg(a, i, name)?;
    Planet::by_name(s).ok_or_else(|| {
        Error::new(
            "Abaco:aerospace",
            format!(
                "`{name}`: unknown body '{s}'; use mercury, venus, earth, emb, mars, jupiter, saturn, uranus or neptune"
            ),
        )
    })
}

/// Evaluates `f` at every date and returns the positions and velocities as 3×n matrices.
fn states(
    name: &str,
    jds: &Arr<f64>,
    eq: bool,
    f: impl Fn(f64) -> nodalia_aerospace::Result<([f64; 3], [f64; 3])>,
) -> Out {
    if jds.d.len() > MAX_DATES / 6 {
        return err("Abaco:size", format!("`{name}`: too many dates"));
    }
    let n = jds.d.len();
    let mut rr = Vec::with_capacity(3 * n);
    let mut vv = Vec::with_capacity(3 * n);
    for &jd in &jds.d {
        let (mut r, mut v) = f(jd).map_err(|e| ae(name, e))?;
        if eq {
            r = ephemeris::ecliptic_to_equatorial(r);
            v = ephemeris::ecliptic_to_equatorial(v);
        }
        rr.extend_from_slice(&r);
        vv.extend_from_slice(&v);
    }
    Ok(vec![Value::mat(3, n, rr), Value::mat(3, n, vv)])
}

/// `[r, v] = planetpos(name, jd[, frame])`: heliocentric position and velocity of a planet.
fn f_planetpos(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "planetpos")?;
    let p = planet(a, 0, "planetpos")?;
    let jds = real_arg(a, 1, "planetpos")?;
    let eq = equatorial(a, 2, "planetpos")?;
    states("planetpos", &jds, eq, |jd| ephemeris::planet_state(p, jd))
}

/// `[r, v] = moonpos(jd[, frame])`: geocentric position and velocity of the Moon.
fn f_moonpos(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "moonpos")?;
    let jds = real_arg(a, 0, "moonpos")?;
    let eq = equatorial(a, 1, "moonpos")?;
    states("moonpos", &jds, eq, ephemeris::moon_state)
}

/// `[r, v] = sunpos(jd[, frame])`: geocentric position and velocity of the Sun.
fn f_sunpos(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "sunpos")?;
    let jds = real_arg(a, 0, "sunpos")?;
    let eq = equatorial(a, 1, "sunpos")?;
    states("sunpos", &jds, eq, ephemeris::sun_state)
}

fn map(name: &str, x: &Arr<f64>, f: impl Fn(f64) -> nodalia_aerospace::Result<f64>) -> Out {
    let d =
        x.d.iter()
            .map(|&v| f(v).map_err(|e| ae(name, e)))
            .collect::<Result<Vec<f64>>>()?;
    Ok(vec![Value::Num(Arr::new(x.r, x.c, d))])
}

/// `dat = taiminusutc(jd_utc)`: TAI − UTC in seconds.
fn f_taiminusutc(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "taiminusutc")?;
    map(
        "taiminusutc",
        &real_arg(a, 0, "taiminusutc")?,
        timescales::tai_minus_utc,
    )
}

/// `jd_tt = utc2tt(jd_utc)`.
fn f_utc2tt(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "utc2tt")?;
    map("utc2tt", &real_arg(a, 0, "utc2tt")?, timescales::utc_to_tt)
}

/// `jd_tdb = tt2tdb(jd_tt)`.
fn f_tt2tdb(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "tt2tdb")?;
    map("tt2tdb", &real_arg(a, 0, "tt2tdb")?, timescales::tt_to_tdb)
}

/// `[vdep, varr] = porkchop(from, to, departures, arrivals)`: the hyperbolic excess speeds (m/s) of
/// the zero-revolution prograde heliocentric transfer for every pair of dates, as matrices with
/// one row per arrival date and one column per departure date; `NaN` where there is no transfer.
fn f_porkchop(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 4, "porkchop")?;
    let from = planet(a, 0, "porkchop")?;
    let to = planet(a, 1, "porkchop")?;
    let dep = real_arg(a, 2, "porkchop")?;
    let arr = real_arg(a, 3, "porkchop")?;
    let (vd, va) = mission::porkchop(from, to, &dep.d, &arr.d).map_err(|e| ae("porkchop", e))?;
    let (r, c) = (arr.d.len(), dep.d.len());
    Ok(vec![Value::mat(r, c, vd), Value::mat(r, c, va)])
}

pub(super) const TABLE: &[(&str, Bf)] = &[
    ("moonpos", f_moonpos),
    ("planetpos", f_planetpos),
    ("porkchop", f_porkchop),
    ("sunpos", f_sunpos),
    ("taiminusutc", f_taiminusutc),
    ("tt2tdb", f_tt2tdb),
    ("utc2tt", f_utc2tt),
];
