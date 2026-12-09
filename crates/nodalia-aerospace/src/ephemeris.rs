// SPDX-License-Identifier: MIT OR Apache-2.0
//! Low-precision analytic ephemerides of the Sun, the Moon and the planets.
//!
//! * The planets use the mean Keplerian elements and their linear rates published by the Solar
//!   System Dynamics group of the Jet Propulsion Laboratory ("Keplerian Elements for Approximate
//!   Positions of the Major Planets", the table for 1800 AD to 2050 AD). Positions are heliocentric
//!   in the mean ecliptic and equinox of J2000. The Earth–Moon barycentre comes straight from the
//!   table; the Earth itself is the barycentre corrected with the Moon's position.
//! * The Moon is a short series in the style of the simple lunar theory: a Keplerian orbit with
//!   the large periodic perturbations in longitude, latitude and distance.
//! * The Sun is the Earth seen from the Sun, with the opposite sign.
//!
//! This is an ephemeris for mission *design* (launch windows, phasing, plots), not for navigation:
//! see the accuracies measured in the tests. Velocities are the Keplerian velocities of the mean
//! orbit (the rates of the elements are ignored), and for the Moon a central difference of the
//! series. Julian dates are TDB (use [`crate::timescales`] to get there from UTC). Positions are in
//! metres and velocities in m/s.

use crate::bodies;
use crate::error::{finite, AeroError, Result};
use crate::frames::J2000;
use crate::kepler::{eccentric_from_mean, wrap_2pi};
use crate::vec3::{self as v3, Vec3};

/// Astronomical unit, metres (IAU 2012).
pub const AU: f64 = 149_597_870_700.0;

/// First and last Julian date the planetary elements are defined for (1800-01-01 to 2050-01-01).
pub const VALID_JD: (f64, f64) = (2_378_496.5, 2_469_807.5);

/// A body that has an ephemeris here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Planet {
    /// Mercury.
    Mercury,
    /// Venus.
    Venus,
    /// The Earth's centre (the barycentre corrected with the Moon).
    Earth,
    /// The Earth–Moon barycentre.
    EarthMoonBarycentre,
    /// Mars.
    Mars,
    /// Jupiter.
    Jupiter,
    /// Saturn.
    Saturn,
    /// Uranus.
    Uranus,
    /// Neptune.
    Neptune,
}

impl Planet {
    /// The planet with this (lower-case) name; `emb` is the Earth–Moon barycentre.
    pub fn by_name(name: &str) -> Option<Planet> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "mercury" => Planet::Mercury,
            "venus" => Planet::Venus,
            "earth" => Planet::Earth,
            "emb" | "earth-moon barycentre" | "earth-moon barycenter" => {
                Planet::EarthMoonBarycentre
            }
            "mars" => Planet::Mars,
            "jupiter" => Planet::Jupiter,
            "saturn" => Planet::Saturn,
            "uranus" => Planet::Uranus,
            "neptune" => Planet::Neptune,
            _ => return None,
        })
    }
}

/// Mean elements at J2000 and their rates per Julian century: `a` (au), `e`, `I`, `L`, `ϖ`, `Ω`
/// (degrees), each as `[value at J2000, rate per century]`.
struct Table {
    a: [f64; 2],
    e: [f64; 2],
    i: [f64; 2],
    l: [f64; 2],
    peri: [f64; 2],
    node: [f64; 2],
}

const MERCURY: Table = Table {
    a: [0.387_099_27, 0.000_000_37],
    e: [0.205_635_93, 0.000_019_06],
    i: [7.004_979_02, -0.005_947_49],
    l: [252.250_323_50, 149_472.674_111_75],
    peri: [77.457_796_28, 0.160_476_89],
    node: [48.330_765_93, -0.125_340_81],
};
const VENUS: Table = Table {
    a: [0.723_335_66, 0.000_003_90],
    e: [0.006_776_72, -0.000_041_07],
    i: [3.394_676_05, -0.000_788_90],
    l: [181.979_099_50, 58_517.815_387_29],
    peri: [131.602_467_18, 0.002_683_29],
    node: [76.679_842_55, -0.277_694_18],
};
const EARTH_MOON: Table = Table {
    a: [1.000_002_61, 0.000_005_62],
    e: [0.016_711_23, -0.000_043_92],
    i: [-0.000_015_31, -0.012_946_68],
    l: [100.464_571_66, 35_999.372_449_81],
    peri: [102.937_681_93, 0.323_273_64],
    node: [0.0, 0.0],
};
const MARS: Table = Table {
    a: [1.523_710_34, 0.000_018_47],
    e: [0.093_394_10, 0.000_078_82],
    i: [1.849_691_42, -0.008_131_31],
    l: [-4.553_432_05, 19_140.302_684_99],
    peri: [-23.943_629_59, 0.444_410_88],
    node: [49.559_538_91, -0.292_573_43],
};
const JUPITER: Table = Table {
    a: [5.202_887_00, -0.000_116_07],
    e: [0.048_386_24, -0.000_132_53],
    i: [1.304_396_95, -0.001_837_14],
    l: [34.396_440_51, 3_034.746_127_75],
    peri: [14.728_479_83, 0.212_526_68],
    node: [100.473_909_09, 0.204_691_06],
};
const SATURN: Table = Table {
    a: [9.536_675_94, -0.001_250_60],
    e: [0.053_861_79, -0.000_509_91],
    i: [2.485_991_87, 0.001_936_09],
    l: [49.954_244_23, 1_222.493_622_01],
    peri: [92.598_878_31, -0.418_972_16],
    node: [113.662_424_48, -0.288_677_94],
};
const URANUS: Table = Table {
    a: [19.189_164_64, -0.001_961_76],
    e: [0.047_257_44, -0.000_043_97],
    i: [0.772_637_83, -0.002_429_39],
    l: [313.238_104_51, 428.482_027_85],
    peri: [170.954_276_30, 0.408_052_81],
    node: [74.016_925_03, 0.042_405_89],
};
const NEPTUNE: Table = Table {
    a: [30.069_922_76, 0.000_262_91],
    e: [0.008_590_48, 0.000_051_05],
    i: [1.770_043_47, 0.000_353_72],
    l: [-55.120_029_69, 218.459_453_25],
    peri: [44.964_762_27, -0.322_414_64],
    node: [131.784_225_74, -0.005_086_64],
};

fn check_date(jd: f64) -> Result<()> {
    finite(jd, "Julian date")?;
    if jd < VALID_JD.0 || jd > VALID_JD.1 {
        return Err(AeroError::OutOfRange {
            what: "Julian date for the ephemeris (1800 to 2050)",
            value: jd,
            min: VALID_JD.0,
            max: VALID_JD.1,
        });
    }
    Ok(())
}

/// Heliocentric state of the body whose mean elements are `t`, ecliptic J2000, m and m/s.
fn keplerian_state(t: &Table, jd: f64) -> Result<(Vec3, Vec3)> {
    let c = (jd - J2000) / 36_525.0;
    let at = |p: [f64; 2]| p[0] + p[1] * c;
    let a = at(t.a) * AU;
    let e = at(t.e);
    let inc = at(t.i).to_radians();
    let node = at(t.node).to_radians();
    let peri_long = at(t.peri).to_radians();
    let arg = peri_long - node;
    let mean = wrap_2pi((at(t.l).to_radians()) - peri_long);
    // Mean motion from the rate of the mean longitude, minus that of the perihelion longitude.
    let n = (t.l[1] - t.peri[1]).to_radians() / (36_525.0 * 86_400.0);
    let ea = eccentric_from_mean(mean, e)?;
    let (se, ce) = ea.sin_cos();
    let b = (1.0 - e * e).sqrt();
    let edot = n / (1.0 - e * ce);
    let p_orb = [a * (ce - e), a * b * se, 0.0];
    let v_orb = [-a * se * edot, a * b * ce * edot, 0.0];
    // Perifocal to ecliptic: Rz(Ω) Rx(i) Rz(ω), written for the active rotation.
    let rot = v3::mat_mul(
        &v3::transpose(&v3::rot_z(node)),
        &v3::mat_mul(
            &v3::transpose(&v3::rot_x(inc)),
            &v3::transpose(&v3::rot_z(arg)),
        ),
    );
    Ok((v3::mat_vec(&rot, p_orb), v3::mat_vec(&rot, v_orb)))
}

/// Series of the Moon's geocentric position in the ecliptic of date, in Earth radii.
fn moon_position_of_date(jd: f64) -> Result<Vec3> {
    let d = jd - 2_451_543.5;
    let deg = |x: f64| x.to_radians();
    let n = deg(125.1228 - 0.052_953_808_3 * d);
    let inc = deg(5.1454);
    let w = deg(318.0634 + 0.164_357_322_3 * d);
    let a = 60.2666;
    let e = 0.054_900;
    let m = deg(115.3654 + 13.064_992_950_9 * d);
    let ms = deg(356.0470 + 0.985_600_258_5 * d);
    let ws = deg(282.9404 + 4.709_35e-5 * d);
    let lm = m + w + n;
    let ls = ms + ws;
    let dd = lm - ls;
    let f = lm - n;
    let ea = eccentric_from_mean(wrap_2pi(m), e)?;
    let (se, ce) = ea.sin_cos();
    let xv = a * (ce - e);
    let yv = a * (1.0 - e * e).sqrt() * se;
    let nu = yv.atan2(xv);
    let r = xv.hypot(yv);
    let (sn, cn) = n.sin_cos();
    let (sw, cw) = (nu + w).sin_cos();
    let (si, ci) = inc.sin_cos();
    let x = r * (cn * cw - sn * sw * ci);
    let y = r * (sn * cw + cn * sw * ci);
    let z = r * sw * si;
    let mut lon = y.atan2(x);
    let mut lat = z.atan2(x.hypot(y));
    let mut dist = r;
    // The largest periodic terms (degrees for the angles, Earth radii for the distance).
    lon += deg(-1.274 * (m - 2.0 * dd).sin() + 0.658 * (2.0 * dd).sin()
        - 0.186 * ms.sin()
        - 0.059 * (2.0 * m - 2.0 * dd).sin()
        - 0.057 * (m - 2.0 * dd + ms).sin()
        + 0.053 * (m + 2.0 * dd).sin()
        + 0.046 * (2.0 * dd - ms).sin()
        + 0.041 * (m - ms).sin()
        - 0.035 * dd.sin()
        - 0.031 * (m + ms).sin()
        - 0.015 * (2.0 * f - 2.0 * dd).sin()
        + 0.011 * (m - 4.0 * dd).sin());
    lat += deg(-0.173 * (f - 2.0 * dd).sin()
        - 0.055 * (m - f - 2.0 * dd).sin()
        - 0.046 * (m + f - 2.0 * dd).sin()
        + 0.033 * (f + 2.0 * dd).sin()
        + 0.017 * (2.0 * m + f).sin());
    dist += -0.58 * (m - 2.0 * dd).cos() - 0.46 * (2.0 * dd).cos();
    // From the equinox of date to that of J2000: precession in longitude.
    lon -= deg(1.396_971 * d / 36_525.0);
    Ok([
        dist * lat.cos() * lon.cos(),
        dist * lat.cos() * lon.sin(),
        dist * lat.sin(),
    ])
}

/// Geocentric state of the Moon, ecliptic J2000, m and m/s.
pub fn moon_state(jd: f64) -> Result<(Vec3, Vec3)> {
    check_date(jd)?;
    let re = bodies::EARTH.radius;
    let p = v3::scale(moon_position_of_date(jd)?, re);
    // Central difference of the series over ±5 minutes.
    let h = 300.0 / 86_400.0;
    let (a, b) = (
        moon_position_of_date(jd - h)?,
        moon_position_of_date(jd + h)?,
    );
    Ok((p, v3::scale(v3::sub(b, a), re / (2.0 * 300.0))))
}

/// Heliocentric state of a planet, ecliptic J2000, m and m/s.
pub fn planet_state(planet: Planet, jd_tdb: f64) -> Result<(Vec3, Vec3)> {
    check_date(jd_tdb)?;
    let table = match planet {
        Planet::Mercury => &MERCURY,
        Planet::Venus => &VENUS,
        Planet::Earth | Planet::EarthMoonBarycentre => &EARTH_MOON,
        Planet::Mars => &MARS,
        Planet::Jupiter => &JUPITER,
        Planet::Saturn => &SATURN,
        Planet::Uranus => &URANUS,
        Planet::Neptune => &NEPTUNE,
    };
    let (r, v) = keplerian_state(table, jd_tdb)?;
    if planet != Planet::Earth {
        return Ok((r, v));
    }
    // Earth = barycentre − (m_moon / (m_earth + m_moon)) × (Moon − Earth).
    let (rm, vm) = moon_state(jd_tdb)?;
    let k = bodies::MOON.mu / (bodies::EARTH.mu + bodies::MOON.mu);
    Ok((v3::sub(r, v3::scale(rm, k)), v3::sub(v, v3::scale(vm, k))))
}

/// Geocentric state of the Sun, ecliptic J2000, m and m/s.
pub fn sun_state(jd_tdb: f64) -> Result<(Vec3, Vec3)> {
    let (r, v) = planet_state(Planet::Earth, jd_tdb)?;
    Ok((v3::scale(r, -1.0), v3::scale(v, -1.0)))
}

/// Mean obliquity of the ecliptic at J2000, radians (84 381.448″).
pub const OBLIQUITY_J2000: f64 = 84_381.448 * std::f64::consts::PI / (180.0 * 3600.0);

/// Rotates a vector from the J2000 ecliptic to the J2000 mean equator (the frame of the planetary
/// ephemerides of the Jet Propulsion Laboratory to within a few tens of milliarcseconds).
pub fn ecliptic_to_equatorial(v: Vec3) -> Vec3 {
    v3::mat_vec(&v3::rot_x(-OBLIQUITY_J2000), v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earth_is_one_astronomical_unit_from_the_sun_and_moves_at_thirty_kilometres_a_second() {
        let (r, v) = planet_state(Planet::EarthMoonBarycentre, J2000).unwrap();
        let au = v3::norm(r) / AU;
        assert!((au - 0.983).abs() < 0.001, "{au}"); // early January: near perihelion
        let speed = v3::norm(v);
        assert!(speed > 29_000.0 && speed < 31_000.0, "{speed}");
        // Heliocentric longitude of the barycentre at J2000 is the mean longitude of the table
        // less the equation of centre: a hundred degrees, within a few.
        let lon = r[1].atan2(r[0]).to_degrees().rem_euclid(360.0);
        assert!((lon - 100.0).abs() < 1.0, "{lon}");
    }

    #[test]
    fn vis_viva_holds_for_every_planet() {
        // The velocity is the mean-orbit one, so the energy gives back the semi-major axis to within
        // the mismatch between the table's mean motion and the Sun's GM alone (0.4 % for Neptune).
        for (p, a_au) in [
            (Planet::Mercury, 0.387),
            (Planet::Venus, 0.723),
            (Planet::Mars, 1.524),
            (Planet::Jupiter, 5.203),
            (Planet::Saturn, 9.537),
            (Planet::Uranus, 19.19),
            (Planet::Neptune, 30.07),
        ] {
            let (r, v) = planet_state(p, 2_459_000.5).unwrap();
            let eps = 0.5 * v3::dot(v, v) - bodies::SUN.mu / v3::norm(r);
            let a = -bodies::SUN.mu / (2.0 * eps) / AU;
            assert!((a - a_au).abs() / a_au < 1e-2, "{p:?} {a}");
        }
    }

    #[test]
    fn the_moon_is_where_the_series_says_and_stays_at_lunar_distance() {
        let (r, v) = moon_state(2_459_000.5).unwrap();
        let d = v3::norm(r);
        assert!(d > 356_000e3 && d < 407_000e3, "{d}");
        let s = v3::norm(v);
        assert!(s > 900.0 && s < 1_100.0, "{s}");
        // The Moon is within about 5.3 degrees of the ecliptic.
        let lat = (r[2] / d).asin().to_degrees().abs();
        assert!(lat < 5.4, "{lat}");
    }

    #[test]
    fn the_sun_is_opposite_the_earth() {
        let jd = 2_458_850.5;
        let (re, ve) = planet_state(Planet::Earth, jd).unwrap();
        let (rs, vs) = sun_state(jd).unwrap();
        for k in 0..3 {
            assert_eq!(rs[k], -re[k]);
            assert_eq!(vs[k], -ve[k]);
        }
    }

    #[test]
    fn earth_and_barycentre_differ_by_the_moon_share() {
        let jd = 2_458_850.5;
        let (re, _) = planet_state(Planet::Earth, jd).unwrap();
        let (rb, _) = planet_state(Planet::EarthMoonBarycentre, jd).unwrap();
        let off = v3::norm(v3::sub(re, rb));
        // The barycentre is 4 670 km from the Earth's centre on average, 4 930 km at most.
        assert!(off > 4.4e6 && off < 5.0e6, "{off}");
    }

    #[test]
    fn dates_outside_the_tables_and_unknown_names_are_refused() {
        assert!(matches!(
            planet_state(Planet::Mars, 2_500_000.0),
            Err(AeroError::OutOfRange { .. })
        ));
        assert!(planet_state(Planet::Mars, f64::NAN).is_err());
        assert!(moon_state(2_000_000.0).is_err());
        assert_eq!(Planet::by_name("Mars"), Some(Planet::Mars));
        assert_eq!(Planet::by_name("pluto"), None);
    }

    #[test]
    fn the_equatorial_frame_tilts_the_pole_by_the_obliquity() {
        let z = ecliptic_to_equatorial([0.0, 0.0, 1.0]);
        assert!((z[2] - OBLIQUITY_J2000.cos()).abs() < 1e-12);
        assert!(
            (z[1] + OBLIQUITY_J2000.sin()).abs() < 1e-12
                || (z[1] - OBLIQUITY_J2000.sin()).abs() < 1e-12
        );
    }

    /// Reference positions (km, J2000 mean equator): heliocentric for the planets, geocentric for
    /// the Moon, from the analytic ephemeris of the ERFA library (as used by astropy), with the
    /// tolerance in km that this module is held to (the largest of seven dates 1941 to 2049,
    /// with a margin).
    const REFERENCE: [(&str, f64, [f64; 3], f64); 27] = [
        (
            "mercury",
            2451545.0,
            [-19461452.2, -59927863.5, -29992674.5],
            6000.0,
        ),
        (
            "mercury",
            2459061.0,
            [38545171.3, 26714213.7, 10275182.6],
            6000.0,
        ),
        (
            "mercury",
            2469000.5,
            [41795771.1, 23473550.2, 8211403.3],
            6000.0,
        ),
        (
            "venus",
            2451545.0,
            [-107456417.6, -6922854.7, 3686230.9],
            12000.0,
        ),
        (
            "venus",
            2459061.0,
            [103993396.1, -26288818.3, -18408548.0],
            12000.0,
        ),
        (
            "venus",
            2469000.5,
            [41656871.3, 91716053.5, 38641473.5],
            12000.0,
        ),
        (
            "earth",
            2451545.0,
            [-26499029.7, 132757417.6, 57556717.0],
            10000.0,
        ),
        (
            "earth",
            2459061.0,
            [92451117.3, -110540163.9, -47919287.2],
            10000.0,
        ),
        (
            "earth",
            2469000.5,
            [137402471.8, 53204557.3, 23058821.1],
            10000.0,
        ),
        (
            "mars",
            2451545.0,
            [208046536.7, 215100.5, -5525821.0],
            90000.0,
        ),
        (
            "mars",
            2459061.0,
            [185094953.1, -81558765.3, -42404029.0],
            90000.0,
        ),
        (
            "mars",
            2469000.5,
            [-203535728.6, 127810929.1, 64104697.1],
            90000.0,
        ),
        (
            "jupiter",
            2451545.0,
            [598624867.9, 409315250.3, 160883533.4],
            2_800_000.0,
        ),
        (
            "jupiter",
            2459061.0,
            [306264800.3, -647029817.3, -284792819.6],
            2_800_000.0,
        ),
        (
            "jupiter",
            2469000.5,
            [504047282.9, 509968881.0, 206325339.5],
            2_800_000.0,
        ),
        (
            "saturn",
            2451545.0,
            [958114861.8, 923806561.8, 340253197.5],
            6_000_000.0,
        ),
        (
            "saturn",
            2459061.0,
            [717793200.9, -1203422062.9, -527969889.1],
            6_000_000.0,
        ),
        (
            "saturn",
            2469000.5,
            [108601518.3, -1383688971.7, -576246725.2],
            6_000_000.0,
        ),
        (
            "uranus",
            2451545.0,
            [2159005400.0, -1871009922.2, -850038395.4],
            2_300_000.0,
        ),
        (
            "uranus",
            2459061.0,
            [2352810544.1, 1658053038.6, 692870075.4],
            2_300_000.0,
        ),
        (
            "uranus",
            2469000.5,
            [-2515058503.0, 979030408.3, 464369107.2],
            2_300_000.0,
        ),
        (
            "neptune",
            2451545.0,
            [2515043152.0, -3437761451.8, -1469710826.9],
            2_200_000.0,
        ),
        (
            "neptune",
            2459061.0,
            [4394418180.8, -750717150.7, -416666464.6],
            2_200_000.0,
        ),
        (
            "neptune",
            2469000.5,
            [2903375758.8, 3158417153.0, 1220488924.9],
            2_200_000.0,
        ),
        ("moon", 2451545.0, [-291605.5, -266715.2, -76099.0], 800.0),
        ("moon", 2459061.0, [-90180.0, -337947.6, -138636.4], 800.0),
        ("moon", 2469000.5, [-361604.5, 53493.5, -10264.3], 800.0),
    ];

    #[test]
    fn positions_agree_with_the_analytic_ephemeris_of_erfa() {
        for (name, jd, expected, tol_km) in REFERENCE {
            let (r, _) = match name {
                "moon" => moon_state(jd).unwrap(),
                n => planet_state(Planet::by_name(n).unwrap(), jd).unwrap(),
            };
            let r = ecliptic_to_equatorial(r);
            let miss = v3::norm(v3::sub(r, expected.map(|c| c * 1e3))) / 1e3;
            assert!(
                miss < tol_km,
                "{name} at {jd}: {miss:.0} km off (limit {tol_km})"
            );
        }
    }
}
