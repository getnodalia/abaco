// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two-line element sets and the SGP4 propagator for near-Earth objects (orbital period under
//! 225 minutes), written from the published model description in Hoots and Roehrich, *Spacetrack
//! Report No. 3* (1980), and the corrections in Vallado, Crawford, Hujsak and Kelso, *Revisiting
//! Spacetrack Report #3* (2006). The constants are WGS 72, as the model requires. Positions come
//! out in the TEME frame (true equator, mean equinox of date), in metres and metres per second.
//!
//! Deep-space objects (period of 225 minutes or more: geostationary, GPS, Molniya) need the
//! lunar-solar and resonance terms of SDP4 and are refused with a message, never propagated with
//! the near-Earth model.

use crate::error::{finite, AeroError, Result};
use crate::frames::julian_date;
use std::f64::consts::{PI, TAU};

// WGS 72 constants of the model.
const RE_KM: f64 = 6378.135;
const MU_KM3_S2: f64 = 398_600.8;
const J2: f64 = 0.001_082_616;
const J3: f64 = -0.000_002_538_81;
const J4: f64 = -0.000_001_655_97;
/// Earth radii per minute to the 3/2: `60 / sqrt(Re³/μ)`.
fn xke() -> f64 {
    60.0 / (RE_KM * RE_KM * RE_KM / MU_KM3_S2).sqrt()
}

/// A parsed two-line element set. Angles are in radians and the mean motion in radians per minute.
#[derive(Debug, Clone, PartialEq)]
pub struct Tle {
    /// NORAD catalogue number.
    pub catalog: u32,
    /// Epoch as a Julian date (UTC).
    pub epoch_jd: f64,
    /// Drag term `B*`, 1/Earth radii.
    pub bstar: f64,
    /// Inclination.
    pub inclination: f64,
    /// Right ascension of the ascending node.
    pub raan: f64,
    /// Eccentricity.
    pub eccentricity: f64,
    /// Argument of perigee.
    pub arg_perigee: f64,
    /// Mean anomaly.
    pub mean_anomaly: f64,
    /// Mean motion (Kozai), rad/min.
    pub mean_motion: f64,
}

fn checksum_ok(line: &str) -> bool {
    let b = line.as_bytes();
    let Some(&last) = b.get(68) else {
        return false;
    };
    if !last.is_ascii_digit() {
        return false;
    }
    let sum: u32 = b[..68]
        .iter()
        .map(|c| match c {
            b'0'..=b'9' => u32::from(c - b'0'),
            b'-' => 1,
            _ => 0,
        })
        .sum();
    sum % 10 == u32::from(last - b'0')
}

fn field<'a>(line: &'a str, from: usize, to: usize, what: &str) -> Result<&'a str> {
    line.get(from..to)
        .map(str::trim)
        .ok_or_else(|| AeroError::InvalidInput(format!("the element set has no {what} field")))
}

fn number(line: &str, from: usize, to: usize, what: &str) -> Result<f64> {
    let s = field(line, from, to, what)?;
    s.parse::<f64>()
        .map_err(|_| AeroError::InvalidInput(format!("the {what} field `{s}` is not a number")))
}

/// A field written as a signed mantissa with an implied decimal point and an exponent:
/// ` 28098-4` is `0.28098e-4`.
fn implied(line: &str, from: usize, to: usize, what: &str) -> Result<f64> {
    let s = field(line, from, to, what)?;
    let bad = || AeroError::InvalidInput(format!("the {what} field `{s}` is not a number"));
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1.0, r),
        None => (1.0, s.strip_prefix('+').unwrap_or(s)),
    };
    if rest.len() < 3 {
        return Err(bad());
    }
    let split = rest.len() - 2;
    let digits = rest.get(..split).ok_or_else(bad)?;
    let exp = rest.get(split..).ok_or_else(bad)?;
    let mantissa: f64 = format!("0.{digits}").parse().map_err(|_| bad())?;
    let exponent: i32 = exp.parse().map_err(|_| bad())?;
    Ok(sign * mantissa * 10f64.powi(exponent))
}

/// Parses the two 69-character lines of an element set and checks their checksums.
pub fn parse_tle(line1: &str, line2: &str) -> Result<Tle> {
    let (l1, l2) = (line1.trim_end(), line2.trim_end());
    if l1.len() != 69 || l2.len() != 69 || !l1.is_ascii() || !l2.is_ascii() {
        return Err(AeroError::InvalidInput(
            "each element-set line has 69 ASCII characters".into(),
        ));
    }
    if !l1.starts_with("1 ") || !l2.starts_with("2 ") {
        return Err(AeroError::InvalidInput(
            "the lines must start with `1 ` and `2 `".into(),
        ));
    }
    if !checksum_ok(l1) || !checksum_ok(l2) {
        return Err(AeroError::InvalidInput(
            "an element-set line fails its checksum".into(),
        ));
    }
    let catalog = field(l1, 2, 7, "catalogue number")?
        .parse::<u32>()
        .map_err(|_| AeroError::InvalidInput("the catalogue number is not a number".into()))?;
    if field(l2, 2, 7, "catalogue number")?.parse::<u32>().ok() != Some(catalog) {
        return Err(AeroError::InvalidInput(
            "the two lines describe different objects".into(),
        ));
    }
    let yy = number(l1, 18, 20, "epoch year")?;
    let year = if yy < 57.0 { 2000.0 + yy } else { 1900.0 + yy };
    let day = number(l1, 20, 32, "epoch day")?;
    if !(1.0..367.0).contains(&day) {
        return Err(AeroError::InvalidInput(
            "the epoch day is outside 1 to 366.99".into(),
        ));
    }
    let epoch_jd = julian_date(year as i32, 1, 1, 0, 0, 0.0)? + (day - 1.0);
    let bstar = implied(l1, 53, 61, "B*")?;
    let inclination = number(l2, 8, 16, "inclination")?.to_radians();
    let raan = number(l2, 17, 25, "node")?.to_radians();
    let ecc_digits = field(l2, 26, 33, "eccentricity")?;
    let eccentricity = format!("0.{ecc_digits}")
        .parse::<f64>()
        .map_err(|_| AeroError::InvalidInput("the eccentricity is not a number".into()))?;
    let arg_perigee = number(l2, 34, 42, "argument of perigee")?.to_radians();
    let mean_anomaly = number(l2, 43, 51, "mean anomaly")?.to_radians();
    let revs_per_day = number(l2, 52, 63, "mean motion")?;
    let mean_motion = revs_per_day * TAU / 1440.0;
    for (v, w) in [
        (inclination, "inclination"),
        (raan, "node"),
        (arg_perigee, "argument of perigee"),
        (mean_anomaly, "mean anomaly"),
    ] {
        finite(v, "element set")?;
        let _ = w;
    }
    if mean_motion.is_nan() || mean_motion <= 0.0 {
        return Err(AeroError::InvalidInput(
            "the mean motion must be positive".into(),
        ));
    }
    Ok(Tle {
        catalog,
        epoch_jd,
        bstar,
        inclination,
        raan,
        eccentricity,
        arg_perigee,
        mean_anomaly,
        mean_motion,
    })
}

/// The initialised near-Earth model of one element set.
#[derive(Debug, Clone)]
pub struct Sgp4 {
    epoch_jd: f64,
    bstar: f64,
    ecco: f64,
    argpo: f64,
    inclo: f64,
    mo: f64,
    nodeo: f64,
    no_unkozai: f64,
    isimp: bool,
    aycof: f64,
    con41: f64,
    cc1: f64,
    cc4: f64,
    cc5: f64,
    d2: f64,
    d3: f64,
    d4: f64,
    delmo: f64,
    eta: f64,
    argpdot: f64,
    omgcof: f64,
    sinmao: f64,
    t2cof: f64,
    t3cof: f64,
    t4cof: f64,
    t5cof: f64,
    x1mth2: f64,
    x7thm1: f64,
    mdot: f64,
    nodedot: f64,
    xlcof: f64,
    xmcof: f64,
    nodecf: f64,
}

impl Sgp4 {
    /// Initialises the model from an element set. Fails for deep-space objects and for element
    /// sets the model cannot represent.
    pub fn new(tle: &Tle) -> Result<Self> {
        let xke = xke();
        let j3oj2 = J3 / J2;
        let (ecco, inclo, mo, argpo, nodeo, bstar) = (
            tle.eccentricity,
            tle.inclination,
            tle.mean_anomaly,
            tle.arg_perigee,
            tle.raan,
            tle.bstar,
        );
        let no_kozai = tle.mean_motion;
        for (v, what) in [
            (ecco, "eccentricity"),
            (inclo, "inclination"),
            (mo, "mean anomaly"),
            (argpo, "argument of perigee"),
            (nodeo, "node"),
            (bstar, "B*"),
            (no_kozai, "mean motion"),
        ] {
            finite(v, what)?;
        }
        if !(0.0..1.0).contains(&ecco) {
            return Err(AeroError::InvalidInput(format!(
                "eccentricity {ecco} is outside [0, 1)"
            )));
        }
        let ss = 78.0 / RE_KM + 1.0;
        let qzms2t = ((120.0 - 78.0) / RE_KM).powi(4);
        let temp4 = 1.5e-12;

        let eccsq = ecco * ecco;
        let omeosq = 1.0 - eccsq;
        let rteosq = omeosq.sqrt();
        let cosio = inclo.cos();
        let cosio2 = cosio * cosio;
        let ak = (xke / no_kozai).powf(2.0 / 3.0);
        let d1 = 0.75 * J2 * (3.0 * cosio2 - 1.0) / (rteosq * omeosq);
        let mut del = d1 / (ak * ak);
        let adel = ak * (1.0 - del * del - del * (1.0 / 3.0 + 134.0 * del * del / 81.0));
        del = d1 / (adel * adel);
        let no_unkozai = no_kozai / (1.0 + del);
        let ao = (xke / no_unkozai).powf(2.0 / 3.0);
        let sinio = inclo.sin();
        let po = ao * omeosq;
        let con42 = 1.0 - 5.0 * cosio2;
        let con41 = -con42 - cosio2 - cosio2;
        let posq = po * po;
        let rp = ao * (1.0 - ecco);

        if TAU / no_unkozai >= 225.0 {
            return Err(AeroError::NoSolution(format!(
                "the orbital period is {:.1} min: SGP4 here is the near-Earth model (under 225 min); deep-space objects need SDP4, which is not implemented",
                TAU / no_unkozai
            )));
        }
        if rp < 1.0 {
            return Err(AeroError::NoSolution(
                "the perigee is below the surface of the Earth".into(),
            ));
        }
        let isimp = rp < 220.0 / RE_KM + 1.0;
        let mut sfour = ss;
        let mut qzms24 = qzms2t;
        let perige = (rp - 1.0) * RE_KM;
        if perige < 156.0 {
            sfour = if perige < 98.0 { 20.0 } else { perige - 78.0 };
            qzms24 = ((120.0 - sfour) / RE_KM).powi(4);
            sfour = sfour / RE_KM + 1.0;
        }
        let pinvsq = 1.0 / posq;
        let tsi = 1.0 / (ao - sfour);
        let eta = ao * ecco * tsi;
        let etasq = eta * eta;
        let eeta = ecco * eta;
        let psisq = (1.0 - etasq).abs();
        let coef = qzms24 * tsi.powi(4);
        let coef1 = coef / psisq.powf(3.5);
        let cc2 = coef1
            * no_unkozai
            * (ao * (1.0 + 1.5 * etasq + eeta * (4.0 + etasq))
                + 0.375 * J2 * tsi / psisq * con41 * (8.0 + 3.0 * etasq * (8.0 + etasq)));
        let cc1 = bstar * cc2;
        let cc3 = if ecco > 1.0e-4 {
            -2.0 * coef * tsi * j3oj2 * no_unkozai * sinio / ecco
        } else {
            0.0
        };
        let x1mth2 = 1.0 - cosio2;
        let cc4 = 2.0
            * no_unkozai
            * coef1
            * ao
            * omeosq
            * (eta * (2.0 + 0.5 * etasq) + ecco * (0.5 + 2.0 * etasq)
                - J2 * tsi / (ao * psisq)
                    * (-3.0 * con41 * (1.0 - 2.0 * eeta + etasq * (1.5 - 0.5 * eeta))
                        + 0.75
                            * x1mth2
                            * (2.0 * etasq - eeta * (1.0 + etasq))
                            * (2.0 * argpo).cos()));
        let cc5 = 2.0 * coef1 * ao * omeosq * (1.0 + 2.75 * (etasq + eeta) + eeta * etasq);
        let cosio4 = cosio2 * cosio2;
        let temp1 = 1.5 * J2 * pinvsq * no_unkozai;
        let temp2 = 0.5 * temp1 * J2 * pinvsq;
        let temp3 = -0.468_75 * J4 * pinvsq * pinvsq * no_unkozai;
        let mdot = no_unkozai
            + 0.5 * temp1 * rteosq * con41
            + 0.0625 * temp2 * rteosq * (13.0 - 78.0 * cosio2 + 137.0 * cosio4);
        let argpdot = -0.5 * temp1 * con42
            + 0.0625 * temp2 * (7.0 - 114.0 * cosio2 + 395.0 * cosio4)
            + temp3 * (3.0 - 36.0 * cosio2 + 49.0 * cosio4);
        let xhdot1 = -temp1 * cosio;
        let nodedot = xhdot1
            + (0.5 * temp2 * (4.0 - 19.0 * cosio2) + 2.0 * temp3 * (3.0 - 7.0 * cosio2)) * cosio;
        let omgcof = bstar * cc3 * argpo.cos();
        let xmcof = if ecco > 1.0e-4 {
            -(2.0 / 3.0) * coef * bstar / eeta
        } else {
            0.0
        };
        let nodecf = 3.5 * omeosq * xhdot1 * cc1;
        let t2cof = 1.5 * cc1;
        let xlcof = if (cosio + 1.0).abs() > 1.5e-12 {
            -0.25 * j3oj2 * sinio * (3.0 + 5.0 * cosio) / (1.0 + cosio)
        } else {
            -0.25 * j3oj2 * sinio * (3.0 + 5.0 * cosio) / temp4
        };
        let aycof = -0.5 * j3oj2 * sinio;
        let delmo = (1.0 + eta * mo.cos()).powi(3);
        let sinmao = mo.sin();
        let x7thm1 = 7.0 * cosio2 - 1.0;
        let (mut d2, mut d3, mut d4, mut t3cof, mut t4cof, mut t5cof) =
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        if !isimp {
            let cc1sq = cc1 * cc1;
            d2 = 4.0 * ao * tsi * cc1sq;
            let temp = d2 * tsi * cc1 / 3.0;
            d3 = (17.0 * ao + sfour) * temp;
            d4 = 0.5 * temp * ao * tsi * (221.0 * ao + 31.0 * sfour) * cc1;
            t3cof = d2 + 2.0 * cc1sq;
            t4cof = 0.25 * (3.0 * d3 + cc1 * (12.0 * d2 + 10.0 * cc1sq));
            t5cof = 0.2
                * (3.0 * d4 + 12.0 * cc1 * d3 + 6.0 * d2 * d2 + 15.0 * cc1sq * (2.0 * d2 + cc1sq));
        }
        Ok(Sgp4 {
            epoch_jd: tle.epoch_jd,
            bstar,
            ecco,
            argpo,
            inclo,
            mo,
            nodeo,
            no_unkozai,
            isimp,
            aycof,
            con41,
            cc1,
            cc4,
            cc5,
            d2,
            d3,
            d4,
            delmo,
            eta,
            argpdot,
            omgcof,
            sinmao,
            t2cof,
            t3cof,
            t4cof,
            t5cof,
            x1mth2,
            x7thm1,
            mdot,
            nodedot,
            xlcof,
            xmcof,
            nodecf,
        })
    }

    /// The epoch of the element set, as a Julian date.
    pub fn epoch_jd(&self) -> f64 {
        self.epoch_jd
    }

    /// Position (m) and velocity (m/s) in TEME `tsince` minutes after the epoch (negative before).
    pub fn propagate(&self, tsince: f64) -> Result<([f64; 3], [f64; 3])> {
        finite(tsince, "time since epoch")?;
        let xke = xke();
        let vkmpersec = RE_KM * xke / 60.0;
        let t = tsince;
        let xmdf = self.mo + self.mdot * t;
        let argpdf = self.argpo + self.argpdot * t;
        let nodedf = self.nodeo + self.nodedot * t;
        let mut argpm = argpdf;
        let mut mm = xmdf;
        let t2 = t * t;
        let nodem = nodedf + self.nodecf * t2;
        let mut tempa = 1.0 - self.cc1 * t;
        let mut tempe = self.bstar * self.cc4 * t;
        let mut templ = self.t2cof * t2;
        if !self.isimp {
            let delomg = self.omgcof * t;
            let delmtemp = 1.0 + self.eta * xmdf.cos();
            let delm = self.xmcof * (delmtemp.powi(3) - self.delmo);
            let temp = delomg + delm;
            mm = xmdf + temp;
            argpm = argpdf - temp;
            let t3 = t2 * t;
            let t4 = t3 * t;
            tempa = tempa - self.d2 * t2 - self.d3 * t3 - self.d4 * t4;
            tempe += self.bstar * self.cc5 * (mm.sin() - self.sinmao);
            templ += self.t3cof * t3 + t4 * (self.t4cof + t * self.t5cof);
        }
        let mut nm = self.no_unkozai;
        let mut em = self.ecco;
        let inclm = self.inclo;
        if nm <= 0.0 {
            return Err(AeroError::NoSolution(
                "the mean motion is not positive".into(),
            ));
        }
        let am = (xke / nm).powf(2.0 / 3.0) * tempa * tempa;
        nm = xke / am.powf(1.5);
        em -= tempe;
        if !(-0.001..1.0).contains(&em) {
            return Err(AeroError::NoSolution(format!(
                "the mean eccentricity {em} leaves the elliptical range at t = {t} min"
            )));
        }
        if em < 1.0e-6 {
            em = 1.0e-6;
        }
        mm += self.no_unkozai * templ;
        let xlm = mm + argpm + nodem;
        let nodem = nodem % TAU;
        let argpm = argpm % TAU;
        let xlm = xlm % TAU;
        let mm = (xlm - argpm - nodem) % TAU;
        let sinim = inclm.sin();
        let cosim = inclm.cos();
        let ep = em;
        let xincp = inclm;
        let argpp = argpm;
        let omegap = nodem;
        let mp = mm;
        let (sinip, cosip) = (sinim, cosim);

        let axnl = ep * argpp.cos();
        let temp = 1.0 / (am * (1.0 - ep * ep));
        let aynl = ep * argpp.sin() + temp * self.aycof;
        let xl = mp + argpp + omegap + temp * self.xlcof * axnl;
        let u = (xl - omegap) % TAU;
        let mut eo1 = u;
        let mut tem5 = 9999.9_f64;
        let mut ktr = 1;
        let (mut sineo1, mut coseo1) = (0.0, 1.0);
        while tem5.abs() >= 1.0e-12 && ktr <= 10 {
            sineo1 = eo1.sin();
            coseo1 = eo1.cos();
            tem5 = 1.0 - coseo1 * axnl - sineo1 * aynl;
            tem5 = (u - aynl * coseo1 + axnl * sineo1 - eo1) / tem5;
            if tem5.abs() >= 0.95 {
                tem5 = 0.95 * tem5.signum();
            }
            eo1 += tem5;
            ktr += 1;
        }
        if tem5.abs() >= 1.0e-9 {
            return Err(AeroError::NoConvergence {
                what: "Kepler's equation in SGP4",
                iterations: 10,
                residual: tem5.abs(),
            });
        }
        let ecose = axnl * coseo1 + aynl * sineo1;
        let esine = axnl * sineo1 - aynl * coseo1;
        let el2 = axnl * axnl + aynl * aynl;
        let pl = am * (1.0 - el2);
        if pl < 0.0 {
            return Err(AeroError::NoSolution(
                "the semi-latus rectum went negative: the element set has decayed".into(),
            ));
        }
        let rl = am * (1.0 - ecose);
        let rdotl = am.sqrt() * esine / rl;
        let rvdotl = pl.sqrt() / rl;
        let betal = (1.0 - el2).sqrt();
        let temp = esine / (1.0 + betal);
        let sinu = am / rl * (sineo1 - aynl - axnl * temp);
        let cosu = am / rl * (coseo1 - axnl + aynl * temp);
        let mut su = sinu.atan2(cosu);
        let sin2u = (cosu + cosu) * sinu;
        let cos2u = 1.0 - 2.0 * sinu * sinu;
        let temp = 1.0 / pl;
        let temp1 = 0.5 * J2 * temp;
        let temp2 = temp1 * temp;
        let mrt = rl * (1.0 - 1.5 * temp2 * betal * self.con41) + 0.5 * temp1 * self.x1mth2 * cos2u;
        su -= 0.25 * temp2 * self.x7thm1 * sin2u;
        let xnode = omegap + 1.5 * temp2 * cosip * sin2u;
        let xinc = xincp + 1.5 * temp2 * cosip * sinip * cos2u;
        let mvt = rdotl - nm * temp1 * self.x1mth2 * sin2u / xke;
        let rvdot = rvdotl + nm * temp1 * (self.x1mth2 * cos2u + 1.5 * self.con41) / xke;
        let (sinsu, cossu) = su.sin_cos();
        let (snod, cnod) = xnode.sin_cos();
        let (sini, cosi) = xinc.sin_cos();
        let (xmx, xmy) = (-snod * cosi, cnod * cosi);
        let u3 = [
            xmx * sinsu + cnod * cossu,
            xmy * sinsu + snod * cossu,
            sini * sinsu,
        ];
        let v3 = [
            xmx * cossu - cnod * sinsu,
            xmy * cossu - snod * sinsu,
            sini * cossu,
        ];
        if mrt < 1.0 {
            return Err(AeroError::NoSolution(
                "the satellite has decayed (its radius is below one Earth radius)".into(),
            ));
        }
        let mr = mrt * RE_KM;
        let mut r = [0.0; 3];
        let mut v = [0.0; 3];
        for k in 0..3 {
            r[k] = mr * u3[k] * 1000.0;
            v[k] = (mvt * u3[k] + rvdot * v3[k]) * vkmpersec * 1000.0;
        }
        if !(r.iter().chain(v.iter()).all(|x| x.is_finite())) {
            return Err(AeroError::NonFinite("SGP4 state"));
        }
        Ok((r, v))
    }
}

#[allow(dead_code)]
const _: f64 = PI;

#[cfg(test)]
mod tests {
    use super::*;

    // The first satellite of the SGP4 verification set (Vallado et al., 2006).
    const L1: &str = "1 00005U 58002B   00179.78495062  .00000023  00000-0  28098-4 0  4753";
    const L2: &str = "2 00005  34.2682 348.7242 1859667 331.7664  19.3264 10.82419157413667";

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn the_element_set_is_read() {
        let t = parse_tle(L1, L2).unwrap();
        assert_eq!(t.catalog, 5);
        close(t.bstar, 0.280_98e-4, 1e-12);
        close(t.eccentricity, 0.185_966_7, 1e-12);
        close(t.inclination.to_degrees(), 34.2682, 1e-9);
        close(t.mean_motion * 1440.0 / TAU, 10.824_191_57, 1e-9);
        // 2000, day 179.78495062.
        close(
            t.epoch_jd,
            julian_date(2000, 1, 1, 0, 0, 0.0).unwrap() + 178.784_950_62,
            1e-9,
        );
    }

    #[test]
    fn verification_vectors_at_epoch_and_six_hours() {
        let m = Sgp4::new(&parse_tle(L1, L2).unwrap()).unwrap();
        let (r, v) = m.propagate(0.0).unwrap();
        for (g, w) in r
            .iter()
            .zip([7022.46529266e3, -1400.08296755e3, 0.03995155e3])
        {
            close(*g, w, 0.01);
        }
        for (g, w) in v
            .iter()
            .zip([1.893_841_015e3, 6.405_893_759e3, 4.534_807_250e3])
        {
            close(*g, w, 1e-5);
        }
        let (r, v) = m.propagate(360.0).unwrap();
        for (g, w) in r
            .iter()
            .zip([-7154.03120202e3, -3783.17682504e3, -3536.19412294e3])
        {
            close(*g, w, 0.01);
        }
        for (g, w) in v
            .iter()
            .zip([4.741_887_409e3, -4.151_817_765e3, -2.093_935_425e3])
        {
            close(*g, w, 1e-5);
        }
    }

    // Appends the checksum digit to a 68-character line.
    fn with_checksum(body: &str) -> String {
        let sum: u32 = body
            .bytes()
            .map(|c| match c {
                b'0'..=b'9' => u32::from(c - b'0'),
                b'-' => 1,
                _ => 0,
            })
            .sum();
        format!("{body}{}", sum % 10)
    }

    #[test]
    fn a_geostationary_set_is_refused_as_deep_space() {
        let l2 =
            with_checksum("2 00005   0.0500  75.0000 0001000 100.0000 200.0000  1.00270000 1234");
        let l2 = &l2[..68.min(l2.len())];
        let l2 = with_checksum(&format!("{l2:<68}")[..68]);
        let t = parse_tle(L1, &l2).unwrap();
        close(t.mean_motion * 1440.0 / TAU, 1.0027, 1e-9);
        let e = Sgp4::new(&t).unwrap_err();
        assert!(e.to_string().contains("deep-space"), "{e}");
    }

    #[test]
    fn bad_element_sets_are_refused_with_a_reason() {
        assert!(parse_tle(L1, &L2.replace("10.82419157", "10.82419158")).is_err()); // checksum
        assert!(parse_tle(
            L1,
            "2 00006  34.2682 348.7242 1859667 331.7664  19.3264 10.82419157413667"
        )
        .is_err());
        assert!(parse_tle("1 00005U", L2).is_err());
        assert!(parse_tle(L1, L1).is_err());
        // A geostationary object is deep space.
        let mut t = parse_tle(L1, L2).unwrap();
        t.mean_motion = 1.0027 * TAU / 1440.0;
        t.eccentricity = 0.0001;
        assert!(matches!(Sgp4::new(&t), Err(AeroError::NoSolution(_))));
        t.eccentricity = 1.5;
        assert!(Sgp4::new(&t).is_err());
        let m = Sgp4::new(&parse_tle(L1, L2).unwrap()).unwrap();
        assert!(m.propagate(f64::NAN).is_err());
    }
}
