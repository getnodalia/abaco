// SPDX-License-Identifier: MIT OR Apache-2.0
//! Time scales: UTC, TAI, TT and TDB as Julian dates. UTC is tied to TAI by the leap seconds the
//! IERS announced from 1972 on; TT is TAI plus a fixed 32.184 s; TDB differs from TT by a periodic
//! term of under two milliseconds.
//!
//! The leap-second table ends with the 1 January 2017 step (TAI − UTC = 37 s). A date after that is
//! given the same 37 s, which is right until the next leap second is announced; the table has to
//! be extended when that happens. A Julian date cannot express the extra second of a leap-second
//! day, so UTC is taken as continuous within a day.

use crate::error::{finite, AeroError, Result};

/// TT − TAI, seconds (fixed by definition).
pub const TT_MINUS_TAI: f64 = 32.184;

/// `(Julian date of 00:00 UTC on the day the step takes effect, TAI − UTC in seconds from then on)`.
const LEAP_SECONDS: [(f64, f64); 28] = [
    (2_441_317.5, 10.0), // 1972-01-01
    (2_441_499.5, 11.0), // 1972-07-01
    (2_441_683.5, 12.0), // 1973-01-01
    (2_442_048.5, 13.0), // 1974-01-01
    (2_442_413.5, 14.0), // 1975-01-01
    (2_442_778.5, 15.0), // 1976-01-01
    (2_443_144.5, 16.0), // 1977-01-01
    (2_443_509.5, 17.0), // 1978-01-01
    (2_443_874.5, 18.0), // 1979-01-01
    (2_444_239.5, 19.0), // 1980-01-01
    (2_444_786.5, 20.0), // 1981-07-01
    (2_445_151.5, 21.0), // 1982-07-01
    (2_445_516.5, 22.0), // 1983-07-01
    (2_446_247.5, 23.0), // 1985-07-01
    (2_447_161.5, 24.0), // 1988-01-01
    (2_447_892.5, 25.0), // 1990-01-01
    (2_448_257.5, 26.0), // 1991-01-01
    (2_448_804.5, 27.0), // 1992-07-01
    (2_449_169.5, 28.0), // 1993-07-01
    (2_449_534.5, 29.0), // 1994-07-01
    (2_450_083.5, 30.0), // 1996-01-01
    (2_450_630.5, 31.0), // 1997-07-01
    (2_451_179.5, 32.0), // 1999-01-01
    (2_453_736.5, 33.0), // 2006-01-01
    (2_454_832.5, 34.0), // 2009-01-01
    (2_456_109.5, 35.0), // 2012-07-01
    (2_457_204.5, 36.0), // 2015-07-01
    (2_457_754.5, 37.0), // 2017-01-01
];

/// TAI − UTC in seconds at the Julian date `jd_utc`. Before 1972 UTC had no leap seconds in this
/// form, so that is an error.
pub fn tai_minus_utc(jd_utc: f64) -> Result<f64> {
    finite(jd_utc, "Julian date")?;
    let first = LEAP_SECONDS[0].0;
    if jd_utc < first {
        return Err(AeroError::OutOfRange {
            what: "UTC Julian date",
            value: jd_utc,
            min: first,
            max: f64::INFINITY,
        });
    }
    let mut dat = LEAP_SECONDS[0].1;
    for (start, value) in LEAP_SECONDS {
        if jd_utc >= start {
            dat = value;
        }
    }
    Ok(dat)
}

/// Julian date in TAI for a Julian date in UTC.
pub fn utc_to_tai(jd_utc: f64) -> Result<f64> {
    Ok(jd_utc + tai_minus_utc(jd_utc)? / 86_400.0)
}

/// Julian date in TT for a Julian date in UTC.
pub fn utc_to_tt(jd_utc: f64) -> Result<f64> {
    Ok(jd_utc + (tai_minus_utc(jd_utc)? + TT_MINUS_TAI) / 86_400.0)
}

/// TDB − TT in seconds: the leading periodic terms of the Fairhead–Bretagnon series (amplitude
/// 1.657 ms, from the Earth's orbital eccentricity, and 14 µs), good to about 30 µs.
pub fn tdb_minus_tt(jd_tt: f64) -> Result<f64> {
    finite(jd_tt, "Julian date")?;
    let g = (357.53 + 0.985_600_28 * (jd_tt - 2_451_545.0)).to_radians();
    Ok(0.001_657 * g.sin() + 0.000_014 * (2.0 * g).sin())
}

/// Julian date in TDB for a Julian date in TT.
pub fn tt_to_tdb(jd_tt: f64) -> Result<f64> {
    Ok(jd_tt + tdb_minus_tt(jd_tt)? / 86_400.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::julian_date;

    #[test]
    fn leap_seconds_step_on_the_published_dates() {
        let jd = |y, m, d| julian_date(y, m, d, 0, 0, 0.0).unwrap();
        assert_eq!(tai_minus_utc(jd(1972, 1, 1)).unwrap(), 10.0);
        assert_eq!(tai_minus_utc(jd(1972, 6, 30)).unwrap(), 10.0);
        assert_eq!(tai_minus_utc(jd(1972, 7, 1)).unwrap(), 11.0);
        assert_eq!(tai_minus_utc(jd(1998, 12, 31)).unwrap(), 31.0);
        assert_eq!(tai_minus_utc(jd(1999, 1, 1)).unwrap(), 32.0);
        assert_eq!(tai_minus_utc(jd(2016, 12, 31)).unwrap(), 36.0);
        assert_eq!(tai_minus_utc(jd(2017, 1, 1)).unwrap(), 37.0);
        assert_eq!(tai_minus_utc(jd(2026, 12, 9)).unwrap(), 37.0);
        // Every Julian date in the table is a midnight, and the steps are one second each.
        for w in LEAP_SECONDS.windows(2) {
            assert!((w[1].1 - w[0].1 - 1.0).abs() < 1e-12);
            assert!(w[1].0 > w[0].0);
        }
    }

    #[test]
    fn utc_before_1972_is_refused() {
        let jd = julian_date(1971, 12, 31, 0, 0, 0.0).unwrap();
        assert!(matches!(
            tai_minus_utc(jd),
            Err(AeroError::OutOfRange { .. })
        ));
        assert!(tai_minus_utc(f64::NAN).is_err());
    }

    #[test]
    fn tt_is_sixty_nine_seconds_ahead_of_utc_in_2020() {
        // TT − UTC = 37 + 32.184 s.
        let jd = julian_date(2020, 7, 30, 12, 0, 0.0).unwrap();
        let dt = (utc_to_tt(jd).unwrap() - jd) * 86_400.0;
        assert!((dt - 69.184).abs() < 1e-4, "{dt}");
        let dt = (utc_to_tai(jd).unwrap() - jd) * 86_400.0;
        assert!((dt - 37.0).abs() < 1e-4);
    }

    #[test]
    fn tdb_stays_within_two_milliseconds_of_tt() {
        let mut worst = 0.0f64;
        let mut jd = 2_451_545.0;
        while jd < 2_451_545.0 + 366.0 {
            worst = worst.max(tdb_minus_tt(jd).unwrap().abs());
            jd += 1.0;
        }
        // The annual term peaks at 1.657 ms, when the mean anomaly g is a quarter turn: 93.4 days
        // after J2000.
        assert!(worst > 1.6e-3 && worst < 1.7e-3, "{worst}");
        let peak = tdb_minus_tt(2_451_545.0 + 93.4).unwrap();
        assert!(peak > 1.65e-3, "{peak}");
    }
}
