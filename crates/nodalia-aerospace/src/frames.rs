// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reference frames and geometry on the Earth: sidereal time, the Earth-fixed rotation (about the
//! pole only in [`eci_to_ecef`]; with IAU 1976 precession and truncated IAU 1980 nutation in
//! [`eci_to_ecef_precise`]; no polar motion in either), WGS 84 geodetic coordinates, look angles
//! from a ground station, coverage footprints and Walker constellations.

use crate::bodies::EARTH;
use crate::error::{finite, positive, AeroError, Result};
use crate::kepler::{wrap_2pi, Elements};
use crate::vec3::{self as v3, Mat3, Vec3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// WGS 84 semi-major axis, m.
pub const WGS84_A: f64 = 6_378_137.0;
/// WGS 84 flattening.
pub const WGS84_F: f64 = 1.0 / 298.257_223_563;
/// Julian date of the J2000.0 epoch (2000-01-01 12:00 TT).
pub const J2000: f64 = 2_451_545.0;

/// Julian date of a Gregorian calendar date and UT time (valid 1901–2099 and beyond for the
/// proleptic calendar: the Fliegel–Van Flandern integer form).
pub fn julian_date(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: f64,
) -> Result<f64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return Err(AeroError::InvalidInput(
            "the date or time is out of range".into(),
        ));
    }
    finite(second, "seconds")?;
    if !(0.0..61.0).contains(&second) {
        return Err(AeroError::InvalidInput("seconds must be in [0, 61)".into()));
    }
    let (y, m, d) = (year as i64, month as i64, day as i64);
    let a = (m - 14) / 12;
    let jdn = (1461 * (y + 4800 + a)) / 4 - (3 * ((y + 4900 + a) / 100)) / 4
        + (367 * (m - 2 - 12 * a)) / 12
        + d
        - 32075;
    Ok(jdn as f64 - 0.5 + (hour as f64 + (minute as f64 + second / 60.0) / 60.0) / 24.0)
}

/// Greenwich mean sidereal time, rad in `[0, 2π)`, for a Julian date in UT1 (IAU 1982 model).
pub fn gmst(jd_ut1: f64) -> Result<f64> {
    finite(jd_ut1, "Julian date")?;
    let d = jd_ut1 - J2000;
    let t = d / 36_525.0;
    let deg =
        280.460_618_37 + 360.985_647_366_29 * d + 0.000_387_933 * t * t - t * t * t / 38_710_000.0;
    Ok(wrap_2pi(deg.to_radians()))
}

/// Rotation matrix taking inertial (ECI) coordinates to Earth-fixed (ECEF) at sidereal angle `theta`.
pub fn eci_to_ecef_matrix(theta: f64) -> Mat3 {
    v3::rot_z(theta)
}

/// ECI position to ECEF position at Julian date `jd_ut1`.
pub fn eci_to_ecef(r_eci: Vec3, jd_ut1: f64) -> Result<Vec3> {
    let m = eci_to_ecef_matrix(gmst(jd_ut1)?);
    Ok(v3::mat_vec(&m, r_eci))
}

/// ECEF position to ECI position at Julian date `jd_ut1`.
pub fn ecef_to_eci(r_ecef: Vec3, jd_ut1: f64) -> Result<Vec3> {
    let m = eci_to_ecef_matrix(gmst(jd_ut1)?);
    Ok(v3::mat_t_vec(&m, r_ecef))
}

/// Julian centuries of 36 525 days since J2000.0. Precession and nutation take the UT1 Julian date
/// as if it were TT: the 69 s between them move the result by less than a millimetre at the
/// surface.
fn centuries(jd: f64) -> Result<f64> {
    finite(jd, "Julian date")?;
    Ok((jd - J2000) / 36_525.0)
}

const ARCSEC: f64 = PI / (180.0 * 3600.0);

/// Mean obliquity of the ecliptic (IAU 1976), rad, at Julian date `jd` (TT, taken as UT1).
pub fn mean_obliquity(jd: f64) -> Result<f64> {
    let t = centuries(jd)?;
    Ok((84_381.448 - 46.8150 * t - 0.000_59 * t * t + 0.001_813 * t * t * t) * ARCSEC)
}

/// Precession from J2000 to the mean equator and equinox of date (IAU 1976, Lieske): the matrix
/// that takes J2000 coordinates to mean-of-date coordinates.
pub fn precession_matrix(jd: f64) -> Result<Mat3> {
    let t = centuries(jd)?;
    let zeta = (2306.2181 * t + 0.30188 * t * t + 0.017_998 * t * t * t) * ARCSEC;
    let z = (2306.2181 * t + 1.09468 * t * t + 0.018_203 * t * t * t) * ARCSEC;
    let theta = (2004.3109 * t - 0.42665 * t * t - 0.041_833 * t * t * t) * ARCSEC;
    Ok(v3::mat_mul(
        &v3::rot_z(-z),
        &v3::mat_mul(&v3::rot_y(theta), &v3::rot_z(-zeta)),
    ))
}

/// One row of [`NUTATION`]: `(D, M, M′, F, Ω, Δψ, Δψ rate, Δε, Δε rate)`.
type NutationTerm = (i8, i8, i8, i8, i8, f64, f64, f64, f64);

/// Terms of the IAU 1980 nutation series (the 49 largest): multipliers of the Delaunay arguments
/// `D, M, M′, F, Ω` and the coefficients of `Δψ` and `Δε` in units of 0.0001″, with their
/// per-century rates.
#[rustfmt::skip]
const NUTATION: &[NutationTerm] = &[
    (0, 0, 0, 0, 1, -171996.0, -174.2, 92025.0, 8.9),
    (-2, 0, 0, 2, 2, -13187.0, -1.6, 5736.0, -3.1),
    (0, 0, 0, 2, 2, -2274.0, -0.2, 977.0, -0.5),
    (0, 0, 0, 0, 2, 2062.0, 0.2, -895.0, 0.5),
    (0, 1, 0, 0, 0, 1426.0, -3.4, 54.0, -0.1),
    (0, 0, 1, 0, 0, 712.0, 0.1, -7.0, 0.0),
    (-2, 1, 0, 2, 2, -517.0, 1.2, 224.0, -0.6),
    (0, 0, 0, 2, 1, -386.0, -0.4, 200.0, 0.0),
    (0, 0, 1, 2, 2, -301.0, 0.0, 129.0, -0.1),
    (-2, -1, 0, 2, 2, 217.0, -0.5, -95.0, 0.3),
    (-2, 0, 1, 0, 0, -158.0, 0.0, 0.0, 0.0),
    (-2, 0, 0, 2, 1, 129.0, 0.1, -70.0, 0.0),
    (0, 0, -1, 2, 2, 123.0, 0.0, -53.0, 0.0),
    (2, 0, 0, 0, 0, 63.0, 0.0, 0.0, 0.0),
    (0, 0, 1, 0, 1, 63.0, 0.1, -33.0, 0.0),
    (2, 0, -1, 2, 2, -59.0, 0.0, 26.0, 0.0),
    (0, 0, -1, 0, 1, -58.0, -0.1, 32.0, 0.0),
    (0, 0, 1, 2, 1, -51.0, 0.0, 27.0, 0.0),
    (-2, 0, 2, 0, 0, 48.0, 0.0, 0.0, 0.0),
    (0, 0, -2, 2, 1, 46.0, 0.0, -24.0, 0.0),
    (2, 0, 0, 2, 2, -38.0, 0.0, 16.0, 0.0),
    (0, 0, 2, 2, 2, -31.0, 0.0, 13.0, 0.0),
    (0, 0, 2, 0, 0, 29.0, 0.0, 0.0, 0.0),
    (-2, 0, 1, 2, 2, 29.0, 0.0, -12.0, 0.0),
    (0, 0, 0, 2, 0, 26.0, 0.0, 0.0, 0.0),
    (-2, 0, 0, 2, 0, -22.0, 0.0, 0.0, 0.0),
    (0, 0, -1, 2, 1, 21.0, 0.0, -10.0, 0.0),
    (0, 2, 0, 0, 0, 17.0, -0.1, 0.0, 0.0),
    (2, 0, -1, 0, 1, 16.0, 0.0, -8.0, 0.0),
    (-2, 2, 0, 2, 2, -16.0, 0.1, 7.0, 0.0),
    (0, 1, 0, 0, 1, -15.0, 0.0, 9.0, 0.0),
    (-2, 0, 1, 0, 1, -13.0, 0.0, 7.0, 0.0),
    (0, -1, 0, 0, 1, -12.0, 0.0, 6.0, 0.0),
    (0, 0, 2, -2, 0, 11.0, 0.0, 0.0, 0.0),
    (2, 0, -1, 2, 1, -10.0, 0.0, 5.0, 0.0),
    (2, 0, 1, 2, 2, -8.0, 0.0, 3.0, 0.0),
    (0, 1, 0, 2, 2, 7.0, 0.0, 0.0, 0.0),
    (-2, 1, 1, 0, 0, -7.0, 0.0, 0.0, 0.0),
    (0, -1, 0, 2, 2, -7.0, 0.0, 3.0, 0.0),
    (2, 0, 0, 2, 1, -7.0, 0.0, 3.0, 0.0),
    (2, 0, 1, 0, 0, 6.0, 0.0, 0.0, 0.0),
    (-2, 0, 2, 2, 2, 6.0, 0.0, -3.0, 0.0),
    (-2, 0, 1, 2, 1, 6.0, 0.0, -3.0, 0.0),
    (2, 0, -2, 0, 1, -6.0, 0.0, 3.0, 0.0),
    (2, 0, 0, 0, 1, -6.0, 0.0, 3.0, 0.0),
    (0, -1, 1, 0, 0, 5.0, 0.0, 0.0, 0.0),
    (-2, -1, 0, 2, 1, -5.0, 0.0, 3.0, 0.0),
    (-2, 0, 0, 0, 1, -5.0, 0.0, 3.0, 0.0),
    (0, 0, 2, 2, 1, -5.0, 0.0, 3.0, 0.0),
];

/// Nutation in longitude and in obliquity, rad: `(Δψ, Δε)` from the 49 largest terms of the IAU
/// 1980 series. The terms left out sum to a few milliarcseconds (under a centimetre at the
/// surface of the Earth).
pub fn nutation_angles(jd: f64) -> Result<(f64, f64)> {
    let t = centuries(jd)?;
    let arg = |c: [f64; 4]| (c[0] + t * (c[1] + t * (c[2] + t * c[3]))).to_radians();
    let d = arg([297.850_36, 445_267.111_480, -0.001_914_2, 1.0 / 189_474.0]);
    let m = arg([357.527_72, 35_999.050_340, -0.000_160_3, -1.0 / 300_000.0]);
    let mp = arg([134.962_98, 477_198.867_398, 0.008_697_2, 1.0 / 56_250.0]);
    let f = arg([93.271_91, 483_202.017_538, -0.003_682_5, 1.0 / 327_270.0]);
    let om = arg([125.044_52, -1_934.136_261, 0.002_070_8, 1.0 / 450_000.0]);
    let (mut dpsi, mut deps) = (0.0, 0.0);
    for &(kd, km, kmp, kf, kom, ps, pst, es, est) in NUTATION.iter() {
        let a = f64::from(kd) * d
            + f64::from(km) * m
            + f64::from(kmp) * mp
            + f64::from(kf) * f
            + f64::from(kom) * om;
        dpsi += (ps + pst * t) * a.sin();
        deps += (es + est * t) * a.cos();
    }
    Ok((dpsi * 1e-4 * ARCSEC, deps * 1e-4 * ARCSEC))
}

/// Nutation from the mean to the true equator and equinox of date.
pub fn nutation_matrix(jd: f64) -> Result<Mat3> {
    let eps = mean_obliquity(jd)?;
    let (dpsi, deps) = nutation_angles(jd)?;
    Ok(v3::mat_mul(
        &v3::rot_x(-(eps + deps)),
        &v3::mat_mul(&v3::rot_z(-dpsi), &v3::rot_x(eps)),
    ))
}

/// Greenwich apparent sidereal time, rad in `[0, 2π)`: the mean time plus the equation of the
/// equinoxes (with the 1982 complementary terms).
pub fn gast(jd_ut1: f64) -> Result<f64> {
    let (dpsi, _) = nutation_angles(jd_ut1)?;
    let eps = mean_obliquity(jd_ut1)?;
    let t = centuries(jd_ut1)?;
    let om = (125.044_52 - 1_934.136_261 * t).to_radians();
    let eq = dpsi * eps.cos() + (0.002_64 * om.sin() + 0.000_063 * (2.0 * om).sin()) * ARCSEC;
    Ok(wrap_2pi(gmst(jd_ut1)? + eq))
}

/// The full rotation from J2000 inertial to Earth-fixed coordinates: precession, nutation and
/// the apparent sidereal angle. Polar motion is not applied (the Earth-fixed frame is the
/// pseudo-Earth-fixed frame, within about 10 m of ITRF at the surface).
pub fn eci_to_ecef_precise_matrix(jd_ut1: f64) -> Result<Mat3> {
    let pn = v3::mat_mul(&nutation_matrix(jd_ut1)?, &precession_matrix(jd_ut1)?);
    Ok(v3::mat_mul(&v3::rot_z(gast(jd_ut1)?), &pn))
}

/// J2000 inertial position to Earth-fixed, with precession and nutation.
pub fn eci_to_ecef_precise(r_eci: Vec3, jd_ut1: f64) -> Result<Vec3> {
    Ok(v3::mat_vec(&eci_to_ecef_precise_matrix(jd_ut1)?, r_eci))
}

/// Earth-fixed position to J2000 inertial, with precession and nutation.
pub fn ecef_to_eci_precise(r_ecef: Vec3, jd_ut1: f64) -> Result<Vec3> {
    Ok(v3::mat_t_vec(&eci_to_ecef_precise_matrix(jd_ut1)?, r_ecef))
}

/// Geodetic latitude, longitude (rad) and height above the WGS 84 ellipsoid (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geodetic {
    /// Latitude, rad in `[−π/2, π/2]`.
    pub lat: f64,
    /// Longitude, rad in `(−π, π]`.
    pub lon: f64,
    /// Height above the ellipsoid, m.
    pub height: f64,
}

fn e2() -> f64 {
    WGS84_F * (2.0 - WGS84_F)
}

/// ECEF position of a geodetic point.
pub fn geodetic_to_ecef(g: Geodetic) -> Result<Vec3> {
    finite(g.lat, "latitude")?;
    finite(g.lon, "longitude")?;
    finite(g.height, "height")?;
    if g.lat.abs() > FRAC_PI_2 + 1e-12 {
        return Err(AeroError::OutOfRange {
            what: "latitude (rad)",
            value: g.lat,
            min: -FRAC_PI_2,
            max: FRAC_PI_2,
        });
    }
    let (sl, cl) = g.lat.sin_cos();
    let n = WGS84_A / (1.0 - e2() * sl * sl).sqrt();
    Ok([
        (n + g.height) * cl * g.lon.cos(),
        (n + g.height) * cl * g.lon.sin(),
        (n * (1.0 - e2()) + g.height) * sl,
    ])
}

/// Geodetic coordinates of an ECEF position (iterative, accurate to well under a millimetre).
pub fn ecef_to_geodetic(r: Vec3) -> Result<Geodetic> {
    for c in r {
        finite(c, "position")?;
    }
    let p = r[0].hypot(r[1]);
    let lon = r[1].atan2(r[0]);
    if p < 1e-9 && r[2].abs() < 1e-9 {
        return Err(AeroError::InvalidInput(
            "the position is the centre of the Earth".into(),
        ));
    }
    let mut lat = r[2].atan2(p * (1.0 - e2()));
    let mut h = 0.0;
    for _ in 0..20 {
        let sl = lat.sin();
        let n = WGS84_A / (1.0 - e2() * sl * sl).sqrt();
        h = if lat.cos().abs() > 1e-9 {
            p / lat.cos() - n
        } else {
            r[2].abs() / sl.abs() - n * (1.0 - e2())
        };
        let new = r[2].atan2(p * (1.0 - e2() * n / (n + h)));
        if (new - lat).abs() < 1e-14 {
            lat = new;
            break;
        }
        lat = new;
    }
    Ok(Geodetic {
        lat,
        lon,
        height: h,
    })
}

/// Azimuth (from north, clockwise), elevation and range of a target as seen from a ground station.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LookAngles {
    /// Azimuth, rad in `[0, 2π)`.
    pub azimuth: f64,
    /// Elevation above the local horizontal plane, rad.
    pub elevation: f64,
    /// Straight-line distance, m.
    pub range: f64,
}

/// Look angles from `station` to a target at ECEF position `target`.
pub fn look_angles(station: Geodetic, target: Vec3) -> Result<LookAngles> {
    let s = geodetic_to_ecef(station)?;
    for c in target {
        finite(c, "target position")?;
    }
    let d = v3::sub(target, s);
    let (sl, cl) = station.lat.sin_cos();
    let (so, co) = station.lon.sin_cos();
    let east = -so * d[0] + co * d[1];
    let north = -sl * co * d[0] - sl * so * d[1] + cl * d[2];
    let up = cl * co * d[0] + cl * so * d[1] + sl * d[2];
    let range = v3::norm(d);
    if range == 0.0 {
        return Err(AeroError::InvalidInput(
            "the target is at the station".into(),
        ));
    }
    Ok(LookAngles {
        azimuth: wrap_2pi(east.atan2(north)),
        elevation: (up / range).clamp(-1.0, 1.0).asin(),
        range,
    })
}

/// Earth central half-angle of the coverage circle of a satellite at altitude `h` for a minimum
/// elevation `min_el` (spherical Earth of radius `radius`).
pub fn coverage_half_angle(h: f64, min_el: f64, radius: f64) -> Result<f64> {
    positive(radius, "radius")?;
    finite(h, "altitude")?;
    finite(min_el, "minimum elevation")?;
    if h <= 0.0 {
        return Err(AeroError::InvalidInput(
            "the altitude must be positive".into(),
        ));
    }
    if !(0.0..FRAC_PI_2).contains(&min_el) {
        return Err(AeroError::InvalidInput(
            "the minimum elevation must be in [0, π/2)".into(),
        ));
    }
    Ok(FRAC_PI_2 - min_el - (radius * min_el.cos() / (radius + h)).asin())
}

/// The ground point under a satellite (ECEF position): geodetic latitude and longitude.
pub fn sub_satellite_point(r_ecef: Vec3) -> Result<Geodetic> {
    let g = ecef_to_geodetic(r_ecef)?;
    Ok(g)
}

/// A Walker delta constellation `i: t/p/f`: `t` satellites in `p` equally spaced planes with
/// relative phasing `f`, all at semi-major axis `a` and inclination `i`.
pub fn walker_delta(
    a: f64,
    inclination: f64,
    t: usize,
    p: usize,
    f: usize,
) -> Result<Vec<Elements>> {
    positive(a, "semi-major axis")?;
    finite(inclination, "inclination")?;
    if t == 0 || p == 0 || !t.is_multiple_of(p) {
        return Err(AeroError::InvalidInput(format!(
            "a Walker pattern needs t divisible by p (got t = {t}, p = {p})"
        )));
    }
    if f >= p {
        return Err(AeroError::InvalidInput(format!(
            "the phasing f must be below the number of planes ({f} >= {p})"
        )));
    }
    if t > 100_000 {
        return Err(AeroError::InvalidInput("at most 100 000 satellites".into()));
    }
    let s = t / p;
    let mut out = Vec::with_capacity(t);
    for plane in 0..p {
        let raan = wrap_2pi(TAU * plane as f64 / p as f64);
        for k in 0..s {
            let nu = wrap_2pi(TAU * k as f64 / s as f64 + TAU * (f * plane) as f64 / t as f64);
            out.push(Elements {
                a,
                e: 0.0,
                i: inclination,
                raan,
                argp: 0.0,
                nu,
            });
        }
    }
    Ok(out)
}

/// Geostationary orbit radius, m.
pub fn geostationary_radius() -> f64 {
    (EARTH.mu / (EARTH.rotation_rate * EARTH.rotation_rate)).cbrt()
}

/// Angle between two directions, rad.
pub fn angle_between(a: Vec3, b: Vec3) -> Result<f64> {
    let (na, nb) = (v3::norm(a), v3::norm(b));
    if na == 0.0 || nb == 0.0 {
        return Err(AeroError::InvalidInput("a vector has zero length".into()));
    }
    Ok(v3::cross(a, b)
        .iter()
        .map(|x| x * x)
        .sum::<f64>()
        .sqrt()
        .atan2(v3::dot(a, b)))
}

#[allow(dead_code)]
const _: f64 = PI;

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn julian_dates() {
        close(
            julian_date(2000, 1, 1, 12, 0, 0.0).unwrap(),
            2_451_545.0,
            1e-9,
        );
        close(
            julian_date(1987, 4, 10, 19, 21, 0.0).unwrap(),
            2_446_896.306_25,
            1e-6,
        );
        close(
            julian_date(2026, 12, 9, 0, 0, 0.0).unwrap(),
            2_461_383.5,
            1e-9,
        );
        assert!(julian_date(2000, 13, 1, 0, 0, 0.0).is_err());
        assert!(julian_date(2000, 1, 1, 25, 0, 0.0).is_err());
    }

    // Vallado, Fundamentals of Astrodynamics and Applications, example 3-5:
    // 1992-08-20 12:14:00 UT1 → GMST = 152.578 787 810°.
    #[test]
    fn sidereal_time_textbook_example() {
        let jd = julian_date(1992, 8, 20, 12, 14, 0.0).unwrap();
        close(gmst(jd).unwrap().to_degrees(), 152.578_787_810, 1e-6);
        close(gmst(J2000).unwrap().to_degrees(), 280.460_618_37, 1e-6);
    }

    // Meeus, Astronomical Algorithms, example 22.a: 1987 April 10, 0h TD.
    #[test]
    fn nutation_and_obliquity_meeus_example() {
        let jd = 2_446_895.5;
        let (dpsi, deps) = nutation_angles(jd).unwrap();
        close(dpsi / ARCSEC, -3.788, 0.01);
        close(deps / ARCSEC, 9.443, 0.01);
        close(mean_obliquity(jd).unwrap() / ARCSEC, 84_387.407, 0.001);
    }

    // Vallado, example 3-15: 2004 April 6, 07:51:28.386 UTC (ΔUT1 = −0.4399619 s, TT = UTC + 64.184 s).
    // The book's J2000 vector and its true-of-date and pseudo-Earth-fixed results are reproduced to a
    // few metres (the book also applies observed corrections of 0.05″ that are not applied here).
    #[test]
    fn precession_nutation_and_sidereal_angle_vallado_example() {
        let r_j2000 = [5102.508958e3, 6123.011401e3, 6378.136928e3];
        let jd_tt = julian_date(2004, 4, 6, 7, 52, 32.570009).unwrap();
        let tod = v3::mat_vec(
            &v3::mat_mul(
                &nutation_matrix(jd_tt).unwrap(),
                &precession_matrix(jd_tt).unwrap(),
            ),
            r_j2000,
        );
        for (g, w) in tod
            .iter()
            .zip([5094.5147804e3, 6127.3664612e3, 6380.3445328e3])
        {
            close(*g, w, 5.0);
        }
        let jd_ut1 = julian_date(2004, 4, 6, 7, 51, 28.386009 - 0.4399619).unwrap();
        let pef = eci_to_ecef_precise(r_j2000, jd_ut1).unwrap();
        for (g, w) in pef
            .iter()
            .zip([-1033.4750313e3, 7901.3055856e3, 6380.3445328e3])
        {
            close(*g, w, 5.0);
        }
        let back = ecef_to_eci_precise(pef, jd_ut1).unwrap();
        for k in 0..3 {
            close(back[k], r_j2000[k], 1e-6);
        }
    }

    #[test]
    fn precession_is_identity_at_j2000_and_a_rotation_elsewhere() {
        let p0 = precession_matrix(J2000).unwrap();
        for i in 0..3 {
            for j in 0..3 {
                close(p0[i][j], v3::IDENTITY[i][j], 1e-12);
            }
        }
        let jd = J2000 + 36_525.0;
        let p = precession_matrix(jd).unwrap();
        let ppt = v3::mat_mul(&p, &v3::transpose(&p));
        for i in 0..3 {
            for j in 0..3 {
                close(ppt[i][j], v3::IDENTITY[i][j], 1e-12);
            }
        }
        // A century of precession moves the pole by about 2004″ (the angle θ).
        close(
            p[2][2].acos() / ARCSEC,
            2004.3109 - 0.42665 - 0.041_833,
            0.5,
        );
        assert!(precession_matrix(f64::NAN).is_err());
        assert!(nutation_angles(f64::INFINITY).is_err());
    }

    #[test]
    fn ecef_eci_round_trip_and_pole_is_invariant() {
        let jd = julian_date(2026, 3, 1, 6, 30, 15.0).unwrap();
        let r = [7.0e6, -2.0e6, 3.0e6];
        let e = eci_to_ecef(r, jd).unwrap();
        let back = ecef_to_eci(e, jd).unwrap();
        for k in 0..3 {
            close(back[k], r[k], 1e-6);
        }
        close(v3::norm(e), v3::norm(r), 1e-6);
        close(e[2], r[2], 1e-9);
    }

    #[test]
    fn geodetic_round_trip_and_known_points() {
        // Equator on the prime meridian: x = a. Pole: z = b = a(1 − f).
        let eq = geodetic_to_ecef(Geodetic {
            lat: 0.0,
            lon: 0.0,
            height: 0.0,
        })
        .unwrap();
        close(eq[0], WGS84_A, 1e-6);
        let pole = geodetic_to_ecef(Geodetic {
            lat: FRAC_PI_2,
            lon: 0.0,
            height: 0.0,
        })
        .unwrap();
        close(pole[2], WGS84_A * (1.0 - WGS84_F), 1e-6);
        for &(lat, lon, h) in &[
            (0.7, 1.2, 100.0),
            (-1.2, -2.5, 20_000.0),
            (0.0, 3.0, 0.0),
            (1.5, 0.1, 400_000.0),
            (-0.3, 0.0, -50.0),
        ] {
            let r = geodetic_to_ecef(Geodetic {
                lat,
                lon,
                height: h,
            })
            .unwrap();
            let g = ecef_to_geodetic(r).unwrap();
            close(g.lat, lat, 1e-11);
            close(g.lon, lon, 1e-11);
            close(g.height, h, 1e-5);
        }
        // Over the pole.
        let g = ecef_to_geodetic([0.0, 0.0, 7.0e6]).unwrap();
        close(g.lat, FRAC_PI_2, 1e-12);
        close(g.height, 7.0e6 - WGS84_A * (1.0 - WGS84_F), 1e-3);
        assert!(geodetic_to_ecef(Geodetic {
            lat: 2.0,
            lon: 0.0,
            height: 0.0
        })
        .is_err());
        assert!(ecef_to_geodetic([0.0; 3]).is_err());
        assert!(ecef_to_geodetic([f64::NAN, 0.0, 0.0]).is_err());
    }

    #[test]
    fn look_angles_overhead_and_cardinal_directions() {
        let st = Geodetic {
            lat: 0.5,
            lon: 0.3,
            height: 0.0,
        };
        let s = geodetic_to_ecef(st).unwrap();
        // A point 500 km straight up (along the ellipsoid normal) is at 90° elevation.
        let up = geodetic_to_ecef(Geodetic {
            height: 500e3,
            ..st
        })
        .unwrap();
        let l = look_angles(st, up).unwrap();
        close(l.elevation, FRAC_PI_2, 1e-9);
        close(l.range, 500e3, 1e-3);
        // A point due north on the horizon plane (small latitude change) has azimuth ≈ 0.
        let north = geodetic_to_ecef(Geodetic {
            lat: 0.5 + 0.05,
            lon: 0.3,
            height: 0.0,
        })
        .unwrap();
        let l = look_angles(st, north).unwrap();
        close(l.azimuth.min(TAU - l.azimuth), 0.0, 1e-3);
        assert!(l.elevation < 0.0); // the surface curves away
        let east = geodetic_to_ecef(Geodetic {
            lat: 0.5,
            lon: 0.3 + 0.05,
            height: 0.0,
        })
        .unwrap();
        close(look_angles(st, east).unwrap().azimuth, FRAC_PI_2, 0.03);
        assert!(look_angles(st, s).is_err());
    }

    #[test]
    fn coverage_circle() {
        // 800 km at 0° elevation: λ = acos(R/(R+h)) = 27.9° for a 6378 km sphere.
        let l = coverage_half_angle(800e3, 0.0, 6_378_137.0).unwrap();
        close(
            l.to_degrees(),
            (6_378_137.0_f64 / 7_178_137.0).acos().to_degrees(),
            1e-9,
        );
        // A higher mask shrinks it.
        assert!(coverage_half_angle(800e3, 10_f64.to_radians(), 6_378_137.0).unwrap() < l);
        assert!(coverage_half_angle(-1.0, 0.0, 6.4e6).is_err());
        assert!(coverage_half_angle(8e5, 2.0, 6.4e6).is_err());
    }

    #[test]
    fn walker_pattern() {
        // The Galileo pattern 56°: 24/3/1 at a = 29 600 km.
        let sats = walker_delta(2.96e7, 56_f64.to_radians(), 24, 3, 1).unwrap();
        assert_eq!(sats.len(), 24);
        close(sats[0].raan, 0.0, 1e-12);
        close(sats[8].raan, TAU / 3.0, 1e-12);
        // Within a plane satellites are 45° apart.
        close(sats[1].nu - sats[0].nu, TAU / 8.0, 1e-12);
        // Plane phasing: f · 360°/t = 15° for plane 1.
        close(sats[8].nu, 15_f64.to_radians(), 1e-12);
        assert!(walker_delta(2.96e7, 1.0, 10, 3, 1).is_err());
        assert!(walker_delta(2.96e7, 1.0, 9, 3, 3).is_err());
        assert!(walker_delta(-1.0, 1.0, 9, 3, 1).is_err());
    }

    #[test]
    fn geostationary_radius_is_42164_km() {
        close(geostationary_radius() / 1e3, 42_164.0, 1.0);
        close(
            angle_between([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap(),
            FRAC_PI_2,
            1e-15,
        );
        assert!(angle_between([0.0; 3], [1.0, 0.0, 0.0]).is_err());
    }
}
