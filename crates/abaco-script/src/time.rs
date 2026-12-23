// SPDX-License-Identifier: MIT OR Apache-2.0
//! `datetime`, `duration` and `calendarDuration`: moments, lengths of time and steps on the
//! calendar.
//!
//! A [`TimeArr`] holds milliseconds as `f64`: since 1 January 1970 for a moment, as such for a
//! length. Today that resolves a quarter of a microsecond. A calendar step also counts whole
//! months and days, whose length depends on where they start. NaN is `NaT`. There are no time
//! zones: a moment is what a wall clock and a calendar show.

use std::sync::Arc;

use crate::ast::{BinOp, UnOp};
use crate::error::{err, Error, Result};
use crate::index::Sel;
use crate::ops::MAX_ELEMENTS;
use crate::value::{Arr, Value};

/// Milliseconds in a day.
pub const DAY: f64 = 86_400_000.0;
const HOUR: f64 = 3_600_000.0;
const MINUTE: f64 = 60_000.0;
/// Milliseconds in the mean Gregorian year of 365.2425 days.
pub const YEAR: f64 = 365.2425 * DAY;
/// How far from 1970 a moment may be: 100 million days, about 271 821 years.
const FARTHEST: f64 = 1e8 * DAY;

/// What an array of times holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Moments.
    Datetime,
    /// Lengths of time.
    Duration,
    /// Steps on the calendar.
    Calendar,
}

impl Kind {
    /// The class name.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Datetime => "datetime",
            Kind::Duration => "duration",
            Kind::Calendar => "calendarDuration",
        }
    }
}

/// An array of moments, lengths of time or calendar steps.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeArr {
    /// What the elements are.
    pub kind: Kind,
    /// Milliseconds.
    pub v: Arr<f64>,
    /// The months and the days of a calendar step.
    pub cal: Option<Box<[Arr<f64>; 2]>>,
    /// How the elements are written; empty for the usual way.
    pub format: String,
}

fn numbers(v: Value) -> Result<Arr<f64>> {
    match v {
        Value::Num(a) => Ok(a),
        other => other.to_real(),
    }
}

impl TimeArr {
    /// Moments from milliseconds since 1970; refused outside the calendar's reach.
    pub fn moments(v: Arr<f64>, format: &str) -> Result<TimeArr> {
        if v.d.iter().any(|x| x.abs() > FARTHEST) {
            return err(
                "Abaco:domain",
                "the date is out of reach: dates go about 271 000 years either side of 1970",
            );
        }
        Ok(TimeArr {
            kind: Kind::Datetime,
            v,
            cal: None,
            format: format.to_string(),
        })
    }

    /// Lengths of time from milliseconds.
    pub fn lengths(v: Arr<f64>, format: &str) -> TimeArr {
        TimeArr {
            kind: Kind::Duration,
            v,
            cal: None,
            format: format.to_string(),
        }
    }

    /// Calendar steps from arrays of one shape.
    pub fn steps(months: Arr<f64>, days: Arr<f64>, ms: Arr<f64>) -> TimeArr {
        TimeArr {
            kind: Kind::Calendar,
            v: ms,
            cal: Some(Box::new([months, days])),
            format: String::new(),
        }
    }

    /// As a value.
    pub fn value(self) -> Value {
        Value::Time(Arc::new(self))
    }

    /// Does the same to every part: what moves the milliseconds moves the months and days.
    pub fn map(&self, f: impl Fn(&Value) -> Result<Value>) -> Result<TimeArr> {
        let part = |a: &Arr<f64>| numbers(f(&Value::Num(a.clone()))?);
        Ok(TimeArr {
            kind: self.kind,
            v: part(&self.v)?,
            cal: match &self.cal {
                Some(c) => Some(Box::new([part(&c[0])?, part(&c[1])?])),
                None => None,
            },
            format: self.format.clone(),
        })
    }

    /// The months, days and milliseconds of element `k`.
    pub fn step_at(&self, k: usize) -> (f64, f64, f64) {
        let at = |a: &Arr<f64>| a.d.get(k).copied().unwrap_or(f64::NAN);
        match &self.cal {
            Some(c) => (at(&c[0]), at(&c[1]), at(&self.v)),
            None => (0.0, 0.0, at(&self.v)),
        }
    }

    /// Which elements are `NaT`.
    pub fn missing(&self) -> Arr<bool> {
        Arr {
            r: self.v.r,
            c: self.v.c,
            d: (0..self.v.d.len())
                .map(|k| {
                    let (m, d, t) = self.step_at(k);
                    m.is_nan() || d.is_nan() || t.is_nan()
                })
                .collect(),
        }
    }

    /// The format in use.
    pub fn shown_format(&self) -> &str {
        if !self.format.is_empty() {
            return &self.format;
        }
        match self.kind {
            Kind::Datetime if self.v.d.iter().all(|x| !x.is_finite() || x % DAY == 0.0) => {
                DATE_FORMAT
            }
            Kind::Datetime => MOMENT_FORMAT,
            Kind::Duration => "hh:mm:ss",
            Kind::Calendar => "ymdt",
        }
    }

    /// Every element as text.
    pub fn texts(&self) -> Vec<String> {
        self.texts_as(self.shown_format())
            .unwrap_or_else(|_| self.v.d.iter().map(|x| format!("{x} ms")).collect())
    }

    /// Every element as text in a given format.
    pub fn texts_as(&self, format: &str) -> Result<Vec<String>> {
        match self.kind {
            Kind::Datetime => {
                let toks = tokens(format)?;
                Ok(self.v.d.iter().map(|&x| write_moment(x, &toks)).collect())
            }
            Kind::Duration => {
                let f = LengthFormat::read(format)?;
                Ok(self.v.d.iter().map(|&x| f.write(x)).collect())
            }
            Kind::Calendar => Ok((0..self.v.d.len())
                .map(|k| write_step(self.step_at(k)))
                .collect()),
        }
    }

    /// Every element as text that reads back as the same time, to the microsecond.
    pub fn exact_texts(&self) -> Vec<String> {
        // the fewest digits of a second that lose nothing
        let digits = |x: f64| {
            let us = (x * 1000.0).round();
            if !us.is_finite() || us % 1e6 == 0.0 {
                0
            } else if us % 1e3 == 0.0 {
                3
            } else {
                6
            }
        };
        let n = self.v.d.iter().map(|&x| digits(x)).max().unwrap_or(0);
        let tail = if n == 0 {
            String::new()
        } else {
            format!(".{}", "S".repeat(n))
        };
        let format = match self.kind {
            Kind::Datetime if self.format.is_empty() && self.shown_format() == MOMENT_FORMAT => {
                Some(format!("{MOMENT_FORMAT}{tail}"))
            }
            Kind::Duration => Some(format!("hh:mm:ss{tail}")),
            _ => None,
        };
        let mut out = match format {
            Some(f) => self.texts_as(&f).unwrap_or_else(|_| self.texts()),
            None => self.texts(),
        };
        // what is missing is an empty field
        if self.kind != Kind::Calendar {
            for (text, x) in out.iter_mut().zip(&self.v.d) {
                if x.is_nan() {
                    text.clear();
                }
            }
        }
        out
    }

    /// The first element as text when there is one element.
    pub fn scalar_text(&self) -> Option<String> {
        if self.v.d.len() == 1 {
            self.texts().pop()
        } else {
            None
        }
    }
}

/// How a day is written.
pub const DATE_FORMAT: &str = "dd-MMM-uuuu";
/// How a moment is written.
pub const MOMENT_FORMAT: &str = "dd-MMM-uuuu HH:mm:ss";

// ---------- the calendar ----------

/// The day number (0 is 1 January 1970) of a date on the Gregorian calendar.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The year, month and day of a day number.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn month_length(y: i64, m: i64) -> i64 {
    match m {
        2 if y.rem_euclid(4) == 0 && (y.rem_euclid(100) != 0 || y.rem_euclid(400) == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A moment taken apart.
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    /// The year.
    pub y: i64,
    /// The month, 1 to 12.
    pub m: i64,
    /// The day of the month.
    pub d: i64,
    /// Days since 1 January 1970.
    pub day: i64,
    /// Milliseconds since midnight.
    pub ms: f64,
}

/// Takes a moment apart; `None` for `NaT`.
pub fn parts(ms: f64) -> Option<Parts> {
    if !ms.is_finite() || ms.abs() > FARTHEST + DAY {
        return None;
    }
    // to the tenth of a microsecond: past what `f64` holds for a date of these centuries
    let day = (ms / DAY).floor();
    let rest = ms - day * DAY;
    let snapped = (rest * 1e4).round() / 1e4;
    let rest = if (snapped - rest).abs() < 3e-4 && snapped < DAY {
        snapped
    } else {
        rest
    };
    let (y, m, d) = civil_from_days(day as i64);
    Some(Parts {
        y,
        m,
        d,
        day: day as i64,
        ms: rest,
    })
}

impl Parts {
    /// The hour.
    pub fn hour(&self) -> f64 {
        (self.ms / HOUR).floor()
    }

    /// The minute.
    pub fn minute(&self) -> f64 {
        ((self.ms % HOUR) / MINUTE).floor()
    }

    /// The second with its fraction.
    pub fn second(&self) -> f64 {
        (self.ms % MINUTE) / 1000.0
    }

    /// The day of the week; Sunday is 1.
    pub fn weekday(&self) -> i64 {
        (self.day + 4).rem_euclid(7) + 1
    }

    /// The day of the year.
    pub fn yearday(&self) -> i64 {
        self.day - days_from_civil(self.y, 1, 1) + 1
    }
}

/// Milliseconds since 1970 of a date and a time of day. The month carries into the year, and any
/// number of days, hours, minutes or seconds counts on.
pub fn moment(p: [f64; 6]) -> f64 {
    let [y, m, d, h, mi, s] = p;
    if p.iter().any(|x| !x.is_finite()) || y.abs() > 1e7 || m.abs() > 1e8 {
        return if p.iter().any(|x| x.is_nan()) {
            f64::NAN
        } else {
            f64::INFINITY
        };
    }
    let month = y * 12.0 + m - 1.0;
    let (y, m) = ((month / 12.0).floor(), month.rem_euclid(12.0) + 1.0);
    let first = days_from_civil(y as i64, m as i64, 1) as f64;
    // whole milliseconds first, so that a fraction of a second is not lost to the date
    (first + d - 1.0) * DAY + h * HOUR + mi * MINUTE + s * 1000.0
}

/// Adds whole months, staying inside the month reached: 31 January plus one is the last day of
/// February.
pub fn add_months(ms: f64, months: f64) -> f64 {
    let Some(p) = parts(ms) else { return ms };
    if months == 0.0 {
        return ms;
    }
    if !months.is_finite() || months.abs() > 1e8 {
        return if months.is_nan() {
            f64::NAN
        } else {
            f64::INFINITY
        };
    }
    let month = p.y * 12 + p.m - 1 + months as i64;
    let (y, m) = (month.div_euclid(12), month.rem_euclid(12) + 1);
    let d = p.d.min(month_length(y, m));
    let start = p.day as f64 * DAY;
    days_from_civil(y, m, d) as f64 * DAY + (ms - start)
}

/// A moment after a calendar step: the months first, then the days, then the time.
pub fn after(ms: f64, (months, days, time): (f64, f64, f64)) -> f64 {
    add_months(ms, months) + days * DAY + time
}

/// The calendar step from one moment to another, in whole units of those asked for; the months
/// in multiples of `months_by` (0 for none).
pub fn step_between(a: f64, b: f64, months_by: i64, days_by: i64, time: bool) -> (f64, f64, f64) {
    let (Some(p), Some(q)) = (parts(a), parts(b)) else {
        return (f64::NAN, f64::NAN, f64::NAN);
    };
    let sign = if b < a { -1 } else { 1 };
    let past = |x: f64| if sign > 0 { x > b } else { x < b };
    let mut months = 0;
    if months_by > 0 {
        let by = (q.y - p.y) * 12 + q.m - p.m;
        months = by / months_by * months_by;
        while months != 0 && past(add_months(a, months as f64)) {
            months -= sign * months_by;
        }
    }
    let mut rest = b - add_months(a, months as f64);
    let mut days = 0.0;
    if days_by > 0 {
        let by = days_by as f64;
        days = (rest / DAY / by).trunc() * by;
        rest -= days * DAY;
    }
    (months as f64, days, if time { rest } else { 0.0 })
}

// ---------- names ----------

/// The names of the months.
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// The names of the days, from Sunday.
pub const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn name_of(names: &'static [&'static str], k: i64) -> &'static str {
    usize::try_from(k - 1)
        .ok()
        .and_then(|k| names.get(k))
        .copied()
        .unwrap_or("")
}

/// The name of a month, 1 to 12.
pub fn month_name(m: i64) -> &'static str {
    name_of(&MONTHS, m)
}

/// The name of a day of the week, Sunday being 1.
pub fn day_name(d: i64) -> &'static str {
    name_of(&DAYS, d)
}

/// Which of `names` `s` writes, in full or as its first three letters.
pub fn find_name(names: &[&str], s: &str) -> Option<i64> {
    names
        .iter()
        .position(|n| {
            n.eq_ignore_ascii_case(s) || n.get(..3).is_some_and(|x| x.eq_ignore_ascii_case(s))
        })
        .map(|k| k as i64 + 1)
}

// ---------- the format of a moment ----------

enum Tok {
    Field(char, usize),
    Text(String),
}

fn tokens(format: &str) -> Result<Vec<Tok>> {
    let bad = |what: String| -> Result<Vec<Tok>> { err("Abaco:format", what) };
    let c: Vec<char> = format.chars().collect();
    if c.is_empty() {
        return bad("the format of a date is empty".into());
    }
    let mut out = Vec::new();
    let mut k = 0;
    while let Some(&ch) = c.get(k) {
        if ch == '\'' {
            let mut s = String::new();
            k += 1;
            if c.get(k) == Some(&'\'') {
                s.push('\'');
                k += 1;
            } else {
                loop {
                    match (c.get(k), c.get(k + 1)) {
                        (Some('\''), Some('\'')) => {
                            s.push('\'');
                            k += 2;
                        }
                        (Some('\''), _) => {
                            k += 1;
                            break;
                        }
                        (Some(&x), _) => {
                            s.push(x);
                            k += 1;
                        }
                        (None, _) => {
                            return bad(format!("the format `{format}` has a quote left open"))
                        }
                    }
                }
            }
            out.push(Tok::Text(s));
        } else if ch.is_ascii_alphabetic() {
            let n = c.iter().skip(k).take_while(|x| **x == ch).count();
            k += n;
            // `T` between the date and the time needs no quotes
            if ch == 'T' && n == 1 {
                out.push(Tok::Text("T".into()));
                continue;
            }
            let most = match ch {
                'y' | 'u' => 9,
                'M' | 'e' | 'E' | 'Q' => 4,
                'd' | 'H' | 'h' | 'm' | 's' => 2,
                'D' => 3,
                'S' => 9,
                'a' => 1,
                'z' | 'Z' | 'X' | 'x' | 'V' => {
                    return bad(format!(
                        "the format `{format}` asks for a time zone, and dates here have none; \
                         a letter that is only text goes in quotes, as in 'uuuu-MM-dd''T''HH:mm:ss''Z'''"
                    ))
                }
                _ => 0,
            };
            if n > most {
                return bad(format!(
                    "the format `{format}` has `{}`, which has no meaning in a date; use y M d D e Q H h m s S a, and quotes around text",
                    ch.to_string().repeat(n.min(20))
                ));
            }
            out.push(Tok::Field(ch, n));
        } else {
            out.push(Tok::Text(ch.to_string()));
            k += 1;
        }
    }
    Ok(out)
}

/// Checks a format for this kind of time.
pub fn check_format(kind: Kind, format: &str) -> Result<()> {
    match kind {
        Kind::Datetime => tokens(format).map(|_| ()),
        Kind::Duration => LengthFormat::read(format).map(|_| ()),
        Kind::Calendar => {
            let ok = !format.is_empty()
                && format
                    .chars()
                    .all(|c| matches!(c, 'y' | 'q' | 'm' | 'w' | 'd' | 't'));
            if ok {
                Ok(())
            } else {
                err(
                    "Abaco:format",
                    format!("`{format}` is not a format for a calendar duration (`ymdt`)"),
                )
            }
        }
    }
}

fn write_moment(ms: f64, toks: &[Tok]) -> String {
    if ms.is_nan() {
        return "NaT".into();
    }
    let Some(mut p) = parts(ms) else {
        return "NaT".into();
    };
    // to the microsecond, then cut: 11:59:59.9999999 is noon
    let mut us = (p.ms * 1000.0).round().max(0.0) as u64;
    if us >= 86_400_000_000 {
        us = 0;
        if let Some(next) = parts((p.day + 1) as f64 * DAY) {
            p = next;
        }
    }
    let (h, mi) = (us / 3_600_000_000, us / 60_000_000 % 60);
    let (s, frac) = (us / 1_000_000 % 60, us % 1_000_000);
    let mut out = String::new();
    for t in toks {
        let (c, n) = match t {
            Tok::Text(s) => {
                out.push_str(s);
                continue;
            }
            Tok::Field(c, n) => (*c, *n),
        };
        let named = |name: &str| match n {
            3 => name.get(..3).unwrap_or(name).to_string(),
            _ => name.to_string(),
        };
        out.push_str(&match c {
            'y' | 'u' if n == 2 => format!("{:02}", p.y.rem_euclid(100)),
            'y' | 'u' if p.y < 0 => format!("-{:0n$}", -p.y),
            'y' | 'u' => format!("{:0n$}", p.y),
            'M' if n >= 3 => named(month_name(p.m)),
            'M' => format!("{:0n$}", p.m),
            'd' => format!("{:0n$}", p.d),
            'D' => format!("{:0n$}", p.yearday()),
            'e' | 'E' if n >= 3 => named(day_name(p.weekday())),
            'E' => day_name(p.weekday()).get(..3).unwrap_or("").to_string(),
            'e' => format!("{:0n$}", p.weekday()),
            'Q' => format!("{:0n$}", (p.m + 2) / 3),
            'H' => format!("{h:0n$}"),
            'h' => format!("{:0n$}", (h + 11) % 12 + 1),
            'm' => format!("{mi:0n$}"),
            's' => format!("{s:0n$}"),
            'S' => format!("{frac:06}000").chars().take(n).collect(),
            _ => if h >= 12 { "PM" } else { "AM" }.to_string(),
        });
    }
    out
}

/// Reads a moment written in a format; `None` when the text does not follow it.
fn read_moment(s: &str, toks: &[Tok], this_year: i64) -> Option<f64> {
    let c: Vec<char> = s.trim().chars().collect();
    let mut k = 0;
    let (mut y, mut m, mut d) = (None, 1i64, 1i64);
    let (mut h, mut mi, mut sec, mut frac) = (0i64, 0i64, 0i64, 0.0f64);
    let (mut half, mut yearday, mut twelve) = (None, None, false);
    for (at, t) in toks.iter().enumerate() {
        let (f, n) = match t {
            Tok::Text(s) => {
                for x in s.chars() {
                    if c.get(k) != Some(&x) {
                        return None;
                    }
                    k += 1;
                }
                continue;
            }
            Tok::Field(f, n) => (*f, *n),
        };
        let letters =
            |k: usize| -> String { c.iter().skip(k).take_while(|x| x.is_alphabetic()).collect() };
        if (matches!(f, 'M' | 'e' | 'E') && n >= 3) || f == 'E' {
            let word = letters(k);
            let names: &[&str] = if f == 'M' { &MONTHS } else { &DAYS };
            let v = find_name(names, &word)?;
            if f == 'M' {
                m = v;
            }
            k += word.chars().count();
            continue;
        }
        if f == 'a' {
            let word: String = c.iter().skip(k).take(2).collect();
            half = Some(match word.to_ascii_lowercase().as_str() {
                "am" => false,
                "pm" => true,
                _ => return None,
            });
            k += 2;
            continue;
        }
        let negative = matches!(f, 'y' | 'u') && c.get(k) == Some(&'-');
        if negative {
            k += 1;
        }
        // digits run on unless another field of digits follows at once
        let packed = matches!(toks.get(at + 1), Some(Tok::Field(g, w)) if !(matches!(g, 'M' | 'e') && *w >= 3) && !matches!(g, 'E' | 'a'));
        let most = match f {
            'S' if packed => n,
            'S' => 9.min(n.max(1)),
            'y' | 'u' if n == 2 => 2,
            'y' | 'u' if packed => n.max(4),
            'y' | 'u' => 7,
            'D' => 3,
            _ => 2,
        };
        let digits: String = c
            .iter()
            .skip(k)
            .take(most)
            .take_while(|x| x.is_ascii_digit())
            .collect();
        if digits.is_empty() || (matches!(f, 'y' | 'u') && n == 4 && digits.len() < 4) {
            return None;
        }
        k += digits.len();
        let v: i64 = digits.parse().ok()?;
        match f {
            'y' | 'u' if n == 2 => {
                // the hundred years around this one
                let back = this_year - 50;
                y = Some(back + (v - back).rem_euclid(100));
            }
            'y' | 'u' => y = Some(if negative { -v } else { v }),
            'M' => m = v,
            'd' => d = v,
            'D' => yearday = Some(v),
            'H' => h = v,
            'h' => {
                h = v;
                twelve = true;
            }
            'm' => mi = v,
            's' => sec = v,
            'S' => frac = v as f64 / 10f64.powi(digits.len() as i32),
            _ => {}
        }
    }
    if k != c.len() {
        return None;
    }
    if twelve || half.is_some() {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if half == Some(true) { 12 } else { 0 };
    }
    let y = y.unwrap_or(this_year);
    let whole_day = h == 24 && mi == 0 && sec == 0 && frac == 0.0;
    if !(1..=12).contains(&m)
        || !(1..=month_length(y, m)).contains(&d)
        || !((0..24).contains(&h) || whole_day)
        || !(0..60).contains(&mi)
        || !(0..60).contains(&sec)
    {
        return None;
    }
    let day = match yearday {
        Some(n) => {
            let start = days_from_civil(y, 1, 1);
            if n < 1 || n > days_from_civil(y + 1, 1, 1) - start {
                return None;
            }
            start + n - 1
        }
        None => days_from_civil(y, m, d),
    };
    let ms = day as f64 * DAY + (h * 3_600_000 + mi * 60_000 + sec * 1000) as f64;
    // the microseconds as a whole number, so that .1 and .100 are the same moment
    Some(ms + (frac * 1e9).round() / 1e6)
}

/// The ways of writing a date that are recognised without being told.
const DATES: &[&str] = &[
    "uuuu-MM-dd",
    "uuuu/MM/dd",
    "dd-MMM-uuuu",
    "dd MMM uuuu",
    "MMM dd, uuuu",
    "MMM dd uuuu",
    "MMM-dd-uuuu",
    "MM/dd/uuuu",
    "dd/MM/uuuu",
    "dd.MM.uuuu",
];
const TIMES: &[&str] = &[
    "",
    " HH:mm:ss",
    " HH:mm",
    " HH:mm:ss.SSSSSSSSS",
    " hh:mm:ss a",
    " hh:mm a",
];
/// The way of writing a date whose first number is the month, and the one where it is the day.
const MONTH_FIRST: usize = 7;
const DAY_FIRST: usize = 8;

fn blank(s: &str) -> bool {
    let s = s.trim();
    s.is_empty() || s.eq_ignore_ascii_case("nat")
}

/// Reads one text with the date written the `way`th way and any time after it.
fn read_way(s: &str, way: usize, this_year: i64) -> Option<f64> {
    let date = DATES.get(way)?;
    let s = s.trim();
    // `2024-01-15T10:30` is the same as `2024-01-15 10:30`
    let bytes = s.as_bytes();
    let spaced;
    let s = if way == 0
        && bytes.get(10) == Some(&b'T')
        && s.is_char_boundary(10)
        && s.is_char_boundary(11)
    {
        spaced = format!("{} {}", s.get(..10)?, s.get(11..)?);
        spaced.as_str()
    } else {
        s
    };
    TIMES.iter().find_map(|t| {
        let toks = tokens(&format!("{date}{t}")).ok()?;
        read_moment(s, &toks, this_year)
    })
}

/// Reads texts as moments. Without a format, the way of writing them is found from all of them
/// together. A text that is not a date is `NaT`, and an error when none is.
pub fn read_texts(s: &[String], format: Option<&str>, this_year: i64) -> Result<Vec<f64>> {
    let read = |x: &String, f: &dyn Fn(&str) -> Option<f64>| {
        if blank(x) {
            Some(f64::NAN)
        } else {
            f(x)
        }
    };
    let first = s.iter().find(|x| !blank(x));
    let Some(first) = first else {
        return Ok(vec![f64::NAN; s.len()]);
    };
    let short = |s: &str| s.chars().take(60).collect::<String>();
    if let Some(f) = format {
        let toks = tokens(f)?;
        let got: Vec<Option<f64>> = s
            .iter()
            .map(|x| read(x, &|x| read_moment(x, &toks, this_year)))
            .collect();
        if !got.iter().flatten().any(|x| x.is_finite()) {
            return err(
                "Abaco:date",
                format!(
                    "the date '{}' does not follow the format '{f}'",
                    short(first)
                ),
            );
        }
        return Ok(got.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect());
    }
    let mut best: Option<(usize, Vec<Option<f64>>)> = None;
    for way in 0..DATES.len() {
        let got: Vec<Option<f64>> = s
            .iter()
            .map(|x| read(x, &|x| read_way(x, way, this_year)))
            .collect();
        let n = got.iter().flatten().filter(|x| x.is_finite()).count();
        if n > best.as_ref().map_or(0, |b| b.0) {
            best = Some((n, got));
        }
    }
    match best {
        Some((_, got)) => Ok(got.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect()),
        None => err(
            "Abaco:date",
            format!(
                "the date '{}' is not in a form that is recognised; give its format, as in datetime(text, 'InputFormat', 'dd/MM/uuuu')",
                short(first)
            ),
        ),
    }
}

/// A column of a file as moments or lengths of time: only when every text that is there reads
/// one way, and no other way gives other dates (`03/04/2024` stays text).
pub fn read_column(s: &[&str]) -> Option<TimeArr> {
    let first = s.iter().find(|x| !blank(x))?;
    if !first
        .trim()
        .starts_with(|c: char| c.is_ascii_alphanumeric())
    {
        return None;
    }
    let all = |f: &dyn Fn(&str) -> Option<f64>| -> Option<Vec<f64>> {
        f(first)?;
        s.iter()
            .map(|x| if blank(x) { Some(f64::NAN) } else { f(x) })
            .collect()
    };
    if let Some(v) = all(&|x| read_length(x, 3)) {
        return Some(TimeArr::lengths(Arr::col(v), ""));
    }
    for way in 0..DATES.len() {
        if let Some(v) = all(&|x| read_way(x, way, 2000)) {
            if way == MONTH_FIRST {
                let other = all(&|x| read_way(x, DAY_FIRST, 2000));
                if other.is_some_and(|w| {
                    w.iter()
                        .zip(&v)
                        .any(|(a, b)| a != b && !(a.is_nan() && b.is_nan()))
                }) {
                    return None;
                }
            }
            return TimeArr::moments(Arr::col(v), "").ok();
        }
    }
    None
}

// ---------- the format of a length of time ----------

struct LengthFormat {
    /// `y d h m s`, or `:` for a clock.
    unit: char,
    /// The number of fields of a clock, counted from the seconds; with `hh:mm`, `cut`.
    fields: usize,
    cut: bool,
    digits: usize,
}

impl LengthFormat {
    fn read(f: &str) -> Result<LengthFormat> {
        let (base, frac) = f.split_once('.').unwrap_or((f, ""));
        let digits = frac.len();
        let clock = |fields, cut| LengthFormat {
            unit: ':',
            fields,
            cut,
            digits,
        };
        let plain = frac.is_empty();
        let good = digits <= 9 && frac.chars().all(|c| c == 'S') && (plain != f.contains('.'));
        Ok(match base {
            "y" | "d" | "h" | "m" | "s" if plain && good => LengthFormat {
                unit: base.chars().next().unwrap_or('s'),
                fields: 0,
                cut: false,
                digits: 0,
            },
            "dd:hh:mm:ss" if good => clock(4, false),
            "hh:mm:ss" if good => clock(3, false),
            "mm:ss" if good => clock(2, false),
            "hh:mm" if plain && good => clock(3, true),
            _ => {
                return err(
                    "Abaco:format",
                    format!("`{f}` is not a format for a duration; use y, d, h, m, s, 'dd:hh:mm:ss', 'hh:mm:ss', 'mm:ss' or 'hh:mm', with .SSS for fractions of a second"),
                )
            }
        })
    }

    fn write(&self, ms: f64) -> String {
        if ms.is_nan() {
            return "NaN".into();
        }
        if self.unit != ':' {
            let x = ms / unit_ms(self.unit);
            let one = x == 1.0;
            let name = match self.unit {
                'y' => {
                    if one {
                        "yr"
                    } else {
                        "yrs"
                    }
                }
                'd' => {
                    if one {
                        "day"
                    } else {
                        "days"
                    }
                }
                'h' => "hr",
                'm' => "min",
                _ => "sec",
            };
            return format!("{} {name}", brief(x));
        }
        if ms.is_infinite() {
            return if ms > 0.0 { "Inf" } else { "-Inf" }.into();
        }
        let us = (ms.abs() * 1000.0).round();
        let s = (us / 1e6).floor();
        let frac = us - s * 1e6;
        let sign = if ms < 0.0 && us > 0.0 { "-" } else { "" };
        let (sec, min) = (s % 60.0, (s / 60.0).floor());
        let mut out = match self.fields {
            2 => format!("{min:02}:{sec:02}"),
            n => {
                let (m, h) = (min % 60.0, (min / 60.0).floor());
                let head = if n == 4 {
                    format!("{:02}:{:02}", (h / 24.0).floor(), h % 24.0)
                } else {
                    format!("{h:02}")
                };
                if self.cut {
                    format!("{head}:{m:02}")
                } else {
                    format!("{head}:{m:02}:{sec:02}")
                }
            }
        };
        if self.digits > 0 {
            let f = format!("{:06}000", frac as u64);
            out.push('.');
            out.extend(f.chars().take(self.digits));
        }
        format!("{sign}{out}")
    }
}

/// A number with five digits at most and no zeros at the end.
fn brief(x: f64) -> String {
    if x.is_infinite() {
        return if x > 0.0 { "Inf" } else { "-Inf" }.into();
    }
    let size = if x == 0.0 {
        0.0
    } else {
        x.abs().log10().floor()
    };
    if x.fract() == 0.0 && size < 15.0 {
        return format!("{x}");
    }
    if !(-5.0..15.0).contains(&size) {
        return format!("{x:.4e}");
    }
    let places = (4.0 - size).max(0.0) as usize;
    let s = format!("{x:.places$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// The milliseconds of a unit of a duration.
pub fn unit_ms(unit: char) -> f64 {
    match unit {
        'y' => YEAR,
        'd' => DAY,
        'h' => HOUR,
        'm' => MINUTE,
        _ => 1000.0,
    }
}

/// Reads `hh:mm:ss`, `dd:hh:mm:ss`, or with fewer than `least` 3 also `hh:mm`.
pub fn read_length(s: &str, least: usize) -> Option<f64> {
    let s = s.trim();
    let (sign, s) = match s.strip_prefix('-') {
        Some(r) => (-1.0, r),
        None => (1.0, s),
    };
    let f: Vec<&str> = s.split(':').collect();
    if f.len() < least.max(2) || f.len() > 4 {
        return None;
    }
    let mut x = Vec::with_capacity(4);
    for (k, p) in f.iter().enumerate() {
        let (whole, frac) = p.split_once('.').unwrap_or((p, "0"));
        let last = f.len() >= 3 && k + 1 == f.len();
        let digits =
            |s: &str| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit());
        if !digits(whole) || !digits(frac) || (p.contains('.') && !last) {
            return None;
        }
        x.push(p.parse::<f64>().ok()?);
    }
    let at = |k: usize| x.get(k).copied().unwrap_or(0.0);
    let (d, h, m, s) = match x.len() {
        2 => (0.0, at(0), at(1), 0.0),
        3 => (0.0, at(0), at(1), at(2)),
        _ => (at(0), at(1), at(2), at(3)),
    };
    if m >= 60.0 || s >= 60.0 || (x.len() == 4 && h >= 24.0) {
        return None;
    }
    let whole = d * DAY + h * HOUR + m * MINUTE + s.floor() * 1000.0;
    Some(sign * (whole + ((s - s.floor()) * 1e9).round() / 1e6))
}

fn write_step((months, days, ms): (f64, f64, f64)) -> String {
    if months.is_nan() || days.is_nan() || ms.is_nan() {
        return "NaT".into();
    }
    let mut out = Vec::new();
    let mut part = |x: f64, unit: &str| {
        if x != 0.0 {
            out.push(format!("{x}{unit}"));
        }
    };
    part((months / 12.0).trunc(), "y");
    part(months % 12.0, "mo");
    part(days, "d");
    if ms != 0.0 {
        let s = (ms % MINUTE) / 1000.0;
        out.push(format!(
            "{}h {}m {}s",
            (ms / HOUR).trunc(),
            ((ms % HOUR) / MINUTE).trunc(),
            (s * 1e6).round() / 1e6
        ));
    }
    if out.is_empty() {
        "0d".into()
    } else {
        out.join(" ")
    }
}

// ---------- reading values ----------

/// The times in a value, or an error naming what needs them.
pub fn of<'a>(v: &'a Value, what: &str) -> Result<&'a TimeArr> {
    match v {
        Value::Time(t) => Ok(t),
        other => err(
            "Abaco:type",
            format!(
                "{what} must be a date or a duration, got {}",
                other.describe()
            ),
        ),
    }
}

/// `true` when the value holds times.
pub fn is_time(v: &Value) -> bool {
    matches!(v, Value::Time(_))
}

fn this_year() -> i64 {
    parts(now()).map_or(2000, |p| p.y)
}

/// The present moment (UTC) in milliseconds.
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_micros() as f64 / 1000.0)
}

/// Text (or a cell of texts) as times of a kind.
pub fn from_text(kind: Kind, v: &Value, format: Option<&str>) -> Result<TimeArr> {
    let s = crate::table::texts(v, "a date")?;
    let (r, c) = match v {
        Value::Cell(a) => (a.r, a.c),
        _ => (s.len(), 1),
    };
    let d = match kind {
        Kind::Datetime => read_texts(&s, format, this_year())?,
        Kind::Duration => {
            let got: Vec<Option<f64>> = s
                .iter()
                .map(|x| {
                    if x.trim().is_empty() || x.eq_ignore_ascii_case("nan") {
                        return Some(f64::NAN);
                    }
                    match format {
                        Some("mm:ss") => read_length(&format!("0:{x}"), 3),
                        Some("hh:mm") => read_length(x, 2).filter(|_| x.matches(':').count() == 1),
                        Some("hh:mm:ss") => {
                            read_length(x, 3).filter(|_| x.matches(':').count() == 2)
                        }
                        _ => read_length(x, 2),
                    }
                })
                .collect();
            if let (Some(bad), true) = (
                s.iter()
                    .zip(&got)
                    .find(|(_, g)| g.is_none())
                    .map(|(s, _)| s),
                !got.iter().flatten().any(|x| x.is_finite()),
            ) {
                return err(
                    "Abaco:date",
                    format!(
                        "the duration '{}' is not in the form hh:mm:ss, dd:hh:mm:ss or hh:mm",
                        bad.chars().take(60).collect::<String>()
                    ),
                );
            }
            got.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect()
        }
        Kind::Calendar => {
            return err(
                "Abaco:type",
                "a calendar duration is not read from text; use caldays, calmonths or calyears",
            )
        }
    };
    let v = Arr { r, c, d: d.into() };
    match kind {
        Kind::Datetime => TimeArr::moments(v, ""),
        _ => Ok(TimeArr::lengths(v, "")),
    }
}

/// The value as times of `kind`, reading text where there is some. `None` when it is neither.
pub fn as_kind(kind: Kind, v: &Value) -> Result<Option<TimeArr>> {
    match v {
        Value::Time(t) if t.kind == kind => Ok(Some((**t).clone())),
        Value::Str(_) | Value::Cell(_) if kind != Kind::Calendar => {
            from_text(kind, v, None).map(Some)
        }
        _ => Ok(None),
    }
}

// ---------- operators ----------

fn num(v: Arr<f64>) -> Value {
    Value::Num(v)
}

/// Joins two arrays element by element, repeating a side of one row or column.
fn zip2(a: &Arr<f64>, b: &Arr<f64>, f: impl Fn(f64, f64) -> f64) -> Result<Arr<f64>> {
    let (x, y) = (
        crate::nd::as_nd(&num(a.clone()))?,
        crate::nd::as_nd(&num(b.clone()))?,
    );
    let (dims, d) = crate::nd::zip(&x, &y, f)?;
    numbers(crate::nd::make(dims, d, false)?)
}

/// `a op b` when either side holds times.
pub fn binary(op: BinOp, a: &Value, b: &Value) -> Result<Value> {
    let refuse = || -> Result<Value> {
        err(
            "Abaco:type",
            format!(
                "`{}` does not work between {} and {}",
                crate::ops::op_symbol(op),
                a.describe(),
                b.describe()
            ),
        )
    };
    let compares = matches!(
        op,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
    );
    let kind = |v: &Value| match v {
        Value::Time(t) => Some(t.kind),
        _ => None,
    };
    // text beside a time is read as one
    if let (Some(k), None) | (None, Some(k)) = (kind(a), kind(b)) {
        let text = |v: &Value| matches!(v, Value::Str(_) | Value::Cell(_));
        if text(a) || text(b) {
            let read = |v: &Value| -> Result<Value> {
                match (as_kind(k, v)?, v) {
                    (Some(t), _) => Ok(t.value()),
                    _ => err(
                        "Abaco:type",
                        format!("cannot read {} as a {}", v.describe(), k.name()),
                    ),
                }
            };
            let (x, y) = (read(a)?, read(b)?);
            return binary(op, &x, &y);
        }
    }
    let format = [a, b]
        .iter()
        .find_map(|v| match v {
            Value::Time(t) if !t.format.is_empty() => Some(t.format.clone()),
            _ => None,
        })
        .unwrap_or_default();
    // a plain number beside a time counts days
    let ms = |v: &Value| -> Result<Arr<f64>> {
        match v {
            Value::Time(t) => Ok(t.v.clone()),
            v if v.is_numeric_like() => Ok(v.to_real()?.map(|x| x * DAY)),
            v => err(
                "Abaco:type",
                format!("cannot use {} as a time", v.describe()),
            ),
        }
    };
    let plain = |v: &Value| !is_time(v) && v.is_numeric_like() && !matches!(v, Value::Str(_));
    let add = |minus: bool| {
        let (x, y) = (ms(a)?, ms(b)?);
        zip2(&x, &y, |p, q| if minus { p - q } else { p + q })
    };
    use Kind::{Calendar, Datetime, Duration};
    match (kind(a), kind(b)) {
        (Some(Calendar), other) | (other, Some(Calendar)) => {
            return calendar(op, a, b, other).unwrap_or_else(refuse)
        }
        _ => {}
    }
    if compares {
        let ok = kind(a) == kind(b) || kind(a) != Some(Datetime) && kind(b) != Some(Datetime);
        if !ok || !(is_time(a) || plain(a)) || !(is_time(b) || plain(b)) {
            return refuse();
        }
        return crate::ops::binary(op, &num(ms(a)?), &num(ms(b)?));
    }
    let one = a.numel() == 1 || b.numel() == 1;
    match (op, kind(a), kind(b)) {
        (BinOp::Sub, Some(Datetime), Some(Datetime)) => {
            Ok(TimeArr::lengths(add(true)?, "").value())
        }
        (BinOp::Add | BinOp::Sub, Some(Datetime), k) if k == Some(Duration) || plain(b) => {
            Ok(TimeArr::moments(add(op == BinOp::Sub)?, moment_format(a))?.value())
        }
        (BinOp::Add, k, Some(Datetime)) if k == Some(Duration) || plain(a) => {
            Ok(TimeArr::moments(add(false)?, moment_format(b))?.value())
        }
        (BinOp::Add | BinOp::Sub, x, y)
            if x != Some(Datetime)
                && y != Some(Datetime)
                && (x.is_some() || plain(a))
                && (y.is_some() || plain(b)) =>
        {
            Ok(TimeArr::lengths(add(op == BinOp::Sub)?, &format).value())
        }
        (BinOp::ElemDiv, Some(Duration), Some(Duration)) => {
            Ok(num(zip2(&ms(a)?, &ms(b)?, |x, y| x / y)?))
        }
        (BinOp::Div, Some(Duration), Some(Duration)) if b.numel() == 1 => {
            Ok(num(zip2(&ms(a)?, &ms(b)?, |x, y| x / y)?))
        }
        (BinOp::ElemMul | BinOp::Mul, Some(Duration), None)
            if plain(b) && (op == BinOp::ElemMul || one) =>
        {
            Ok(TimeArr::lengths(zip2(&ms(a)?, &b.to_real()?, |x, y| x * y)?, &format).value())
        }
        (BinOp::ElemMul | BinOp::Mul, None, Some(Duration))
            if plain(a) && (op == BinOp::ElemMul || one) =>
        {
            Ok(TimeArr::lengths(zip2(&a.to_real()?, &ms(b)?, |x, y| x * y)?, &format).value())
        }
        (BinOp::ElemDiv | BinOp::Div, Some(Duration), None)
            if plain(b) && (op == BinOp::ElemDiv || b.numel() == 1) =>
        {
            Ok(TimeArr::lengths(zip2(&ms(a)?, &b.to_real()?, |x, y| x / y)?, &format).value())
        }
        _ => refuse(),
    }
}

fn moment_format(v: &Value) -> &str {
    match v {
        Value::Time(t) => &t.format,
        _ => "",
    }
}

/// `a op b` when a side is a calendar step and `other` is the kind of the other side.
fn calendar(op: BinOp, a: &Value, b: &Value, other: Option<Kind>) -> Option<Result<Value>> {
    let minus = op == BinOp::Sub;
    let step = |v: &Value| -> Result<TimeArr> {
        match v {
            Value::Time(t) if t.kind == Kind::Calendar => Ok((**t).clone()),
            // a length of time, or a number of days
            v => {
                let zero = |a: &Arr<f64>| a.map(|_| 0.0);
                Ok(match v {
                    Value::Time(t) => TimeArr::steps(zero(&t.v), zero(&t.v), t.v.clone()),
                    v => {
                        let d = v.to_real()?;
                        TimeArr::steps(zero(&d), d.clone(), zero(&d))
                    }
                })
            }
        }
    };
    let is_moment = other == Some(Kind::Datetime);
    let numeric = |v: &Value| !is_time(v) && v.is_numeric_like() && !matches!(v, Value::Str(_));
    match op {
        BinOp::Add | BinOp::Sub if is_moment => {
            let (t, s) = match (a, b) {
                (Value::Time(t), s) if t.kind == Kind::Datetime => (t, s),
                (s, Value::Time(t)) if !minus => (t, s),
                _ => return None,
            };
            let Value::Time(s) = s else { return None };
            Some(shift(t, s, if minus { -1.0 } else { 1.0 }).map(TimeArr::value))
        }
        BinOp::Add | BinOp::Sub | BinOp::Eq | BinOp::Ne
            if [a, b].iter().all(|v| is_time(v) || numeric(v)) && !is_moment =>
        {
            Some((|| {
                let (x, y) = (step(a)?, step(b)?);
                let parts = |t: &TimeArr| {
                    let c = t.cal.as_deref();
                    [
                        c.map_or_else(Arr::empty, |c| c[0].clone()),
                        c.map_or_else(Arr::empty, |c| c[1].clone()),
                        t.v.clone(),
                    ]
                };
                let (p, q) = (parts(&x), parts(&y));
                if matches!(op, BinOp::Eq | BinOp::Ne) {
                    let mut same: Option<Value> = None;
                    for (p, q) in p.iter().zip(&q) {
                        let e = crate::ops::binary(BinOp::Eq, &num(p.clone()), &num(q.clone()))?;
                        same = Some(match same {
                            Some(s) => crate::ops::binary(BinOp::And, &s, &e)?,
                            None => e,
                        });
                    }
                    let same = same.unwrap_or_else(|| Value::boolean(false));
                    return if op == BinOp::Eq {
                        Ok(same)
                    } else {
                        crate::ops::unary(UnOp::Not, &same)
                    };
                }
                let join = |k: usize| zip2(&p[k], &q[k], |x, y| if minus { x - y } else { x + y });
                Ok(TimeArr::steps(join(0)?, join(1)?, join(2)?).value())
            })())
        }
        BinOp::ElemMul | BinOp::Mul if numeric(a) || numeric(b) => {
            if op == BinOp::Mul && a.numel() != 1 && b.numel() != 1 {
                return None;
            }
            let (s, n) = if numeric(a) { (b, a) } else { (a, b) };
            Some((|| {
                let n = n.to_real()?;
                if n.d.iter().any(|x| x.fract() != 0.0) {
                    return err(
                        "Abaco:domain",
                        "a calendar duration is multiplied by whole numbers",
                    );
                }
                step(s)?
                    .map(|v| zip2(&v.to_real()?, &n, |x, y| x * y).map(num))
                    .map(TimeArr::value)
            })())
        }
        _ => None,
    }
}

/// Moments moved by calendar steps, `times` steps each.
fn shift(t: &TimeArr, s: &TimeArr, times: f64) -> Result<TimeArr> {
    let count = |n: usize, a: &Arr<f64>| Arr {
        r: a.r,
        c: a.c,
        d: (0..n).map(|k| k as f64).collect(),
    };
    let (i, j) = (count(t.v.d.len(), &t.v), count(s.v.d.len(), &s.v));
    let at = |x: f64, y: f64| {
        let (m, d, ms) = s.step_at(y as usize);
        let from = t.v.d.get(x as usize).copied().unwrap_or(f64::NAN);
        after(from, (m * times, d * times, ms * times))
    };
    TimeArr::moments(zip2(&i, &j, at)?, &t.format)
}

/// A unary operator on times.
pub fn unary(op: UnOp, t: &TimeArr) -> Result<Value> {
    match op {
        UnOp::Pos => Ok(t.clone().value()),
        UnOp::Neg if t.kind != Kind::Datetime => {
            Ok(t.map(|v| crate::ops::unary(UnOp::Neg, v))?.value())
        }
        UnOp::Neg => err("Abaco:type", "a date has no negative"),
        UnOp::Not => err(
            "Abaco:type",
            format!("`~` needs numbers or logicals, not a {}", t.kind.name()),
        ),
    }
}

/// `a:step:b`; without a step, or with a number, in days.
pub fn range(a: &Value, step: &Value, b: &Value) -> Result<Value> {
    let kind = match (a, b) {
        (Value::Time(t), _) | (_, Value::Time(t)) => t.kind,
        _ => {
            return err(
                "Abaco:range",
                "a step of time needs a range between dates or durations",
            )
        }
    };
    if kind == Kind::Calendar {
        return err("Abaco:range", "a range runs between dates or durations");
    }
    let end = |v: &Value| -> Result<f64> {
        let t = match as_kind(kind, v)? {
            Some(t) => t,
            None if kind == Kind::Duration && v.is_numeric_like() => {
                TimeArr::lengths(v.to_real()?.map(|x| x * DAY), "")
            }
            None => {
                return err(
                    "Abaco:range",
                    format!("a range of {} cannot run to {}", kind.name(), v.describe()),
                )
            }
        };
        match t.v.d.as_slice() {
            [x] if x.is_finite() => Ok(*x),
            _ => err(
                "Abaco:range",
                "the ends of a range must be single times, not NaT",
            ),
        }
    };
    let (x, y) = (end(a)?, end(b)?);
    let format = moment_format(if is_time(a) { a } else { b });
    let done = |d: Vec<f64>| -> Result<Value> {
        let v = if d.is_empty() {
            Arr::new(1, 0, d)
        } else {
            Arr::row(d)
        };
        Ok(match kind {
            Kind::Datetime => TimeArr::moments(v, format)?,
            _ => TimeArr::lengths(v, format),
        }
        .value())
    };
    let by = match step {
        Value::Time(s) if s.kind == Kind::Calendar && kind == Kind::Datetime => {
            if s.v.d.len() != 1 {
                return err("Abaco:range", "the step of a range is one value");
            }
            let (m, d, t) = s.step_at(0);
            let up = after(x, (m, d, t)) - x;
            if up == 0.0 || up.is_nan() {
                return done(Vec::new());
            }
            let mut out = Vec::new();
            for k in 0.. {
                let k = f64::from(k);
                let v = after(x, (m * k, d * k, t * k));
                if v.is_nan() || (up > 0.0 && v > y) || (up < 0.0 && v < y) {
                    break;
                }
                if out.len() >= MAX_ELEMENTS {
                    return err("Abaco:limit", "the range has too many elements");
                }
                out.push(v);
            }
            return done(out);
        }
        Value::Time(s) if s.kind == Kind::Duration && s.v.d.len() == 1 => {
            s.v.d.first().copied().unwrap_or(f64::NAN)
        }
        v if v.is_numeric_like() && !matches!(v, Value::Str(_)) => {
            v.scalar_f64("the step of a range")? * DAY
        }
        v => {
            return err(
                "Abaco:range",
                format!("{} cannot be the step of this range", v.describe()),
            )
        }
    };
    let offsets = crate::interp::make_range(0.0, by, y - x)?.to_real()?;
    done(offsets.d.iter().map(|o| x + o).collect())
}

// ---------- indexing and joining ----------

/// `target(args) = rhs` when either side holds times.
pub fn assign(target: &mut Value, args: &[Sel], rhs: &Value) -> Result<()> {
    let mut old = match &*target {
        Value::Time(t) => (**t).clone(),
        v if v.is_empty() && matches!(v, Value::Num(_)) => match rhs {
            Value::Time(t) => t.map(|_| Ok(Value::empty()))?,
            _ => return err("Abaco:internal", "unreachable time assignment"),
        },
        v => {
            return err(
                "Abaco:type",
                format!("cannot store {} into {}", rhs.describe(), v.describe()),
            )
        }
    };
    let Some(new) = as_kind(old.kind, rhs)? else {
        return err(
            "Abaco:type",
            format!(
                "cannot store {} into a {} array",
                rhs.describe(),
                old.kind.name()
            ),
        );
    };
    let before = (old.v.r, old.v.c);
    // a place that nothing filled is NaT among dates
    let mut filled = num(old.v.map(|_| 1.0));
    let put = |to: &Arr<f64>, from: &Arr<f64>| -> Result<Arr<f64>> {
        let mut v = num(to.clone());
        crate::index::assign_value(&mut v, args, &num(from.clone()))?;
        numbers(v)
    };
    if let (Some(a), Some(b)) = (&mut old.cal, &new.cal) {
        a[0] = put(&a[0], &b[0])?;
        a[1] = put(&a[1], &b[1])?;
    }
    old.v = put(&old.v, &new.v)?;
    if old.kind == Kind::Datetime && before != (old.v.r, old.v.c) {
        crate::index::assign_value(&mut filled, args, &num(new.v.map(|_| 1.0)))?;
        for (x, f) in old.v.d.iter_mut().zip(&numbers(filled)?.d) {
            if *f == 0.0 {
                *x = f64::NAN;
            }
        }
    }
    *target = old.value();
    Ok(())
}

/// `[a, b]` or `[a; b]` when some part holds times.
pub fn concat(vals: &[Value], horizontal: bool) -> Result<Value> {
    if vals.iter().any(|v| matches!(v, Value::Cell(_))) {
        let parts: Vec<Value> = vals
            .iter()
            .map(|v| match v {
                Value::Cell(_) => v.clone(),
                other => Value::Cell(Arr::scalar(other.clone())),
            })
            .collect();
        return crate::index::concat(&parts, horizontal);
    }
    let Some(first) = vals.iter().find_map(|v| match v {
        Value::Time(t) => Some(t),
        _ => None,
    }) else {
        return err("Abaco:internal", "unreachable time joining");
    };
    let mut all = Vec::with_capacity(vals.len());
    for v in vals {
        if v.is_empty() && matches!(v, Value::Num(_)) {
            continue;
        }
        match as_kind(first.kind, v)? {
            Some(t) => all.push(t),
            None => {
                return err(
                    "Abaco:type",
                    format!(
                        "cannot join {} with a {} array",
                        v.describe(),
                        first.kind.name()
                    ),
                )
            }
        }
    }
    let join = |f: &dyn Fn(&TimeArr) -> Arr<f64>| -> Result<Arr<f64>> {
        let parts: Vec<Arr<f64>> = all.iter().map(f).collect();
        crate::index::cat_generic(&parts, horizontal)
    };
    let part = |k: usize| {
        move |t: &TimeArr| {
            t.cal
                .as_ref()
                .and_then(|c| c.get(k).cloned())
                .unwrap_or_else(Arr::empty)
        }
    };
    Ok(TimeArr {
        kind: first.kind,
        v: join(&|t| t.v.clone())?,
        cal: match first.kind {
            Kind::Calendar => Some(Box::new([join(&part(0))?, join(&part(1))?])),
            _ => None,
        },
        format: first.format.clone(),
    }
    .value())
}

/// Rows of an array of times; a row nobody has is `NaT`, or 0 for a length unless `missing`.
pub fn pick_rows(t: &TimeArr, rows: &[Option<usize>], missing: bool) -> Result<Value> {
    use crate::table::Fill;
    let fill = if missing || t.kind == Kind::Datetime {
        Fill::Missing
    } else {
        Fill::Default
    };
    Ok(t.map(|v| crate::table::pick_rows(v, rows, fill))?.value())
}

// ---------- properties ----------

const PROPERTIES: &[&str] = &[
    "Year", "Month", "Day", "Hour", "Minute", "Second", "Format", "TimeZone",
];

fn no_property<T>(t: &TimeArr, name: &str) -> Result<T> {
    let known = match t.kind {
        Kind::Datetime => PROPERTIES.join(", "),
        _ => "Format".to_string(),
    };
    Err(Error::new(
        "Abaco:field",
        format!("a {} has no property `{name}` ({known})", t.kind.name()),
    ))
}

/// A part of each moment as a number.
pub fn part_of(t: &TimeArr, name: &str) -> Option<Arr<f64>> {
    let f: fn(&Parts) -> f64 = match name {
        "Year" => |p| p.y as f64,
        "Month" => |p| p.m as f64,
        "Day" => |p| p.d as f64,
        "Hour" => Parts::hour,
        "Minute" => Parts::minute,
        "Second" => Parts::second,
        _ => return None,
    };
    Some(t.v.map(|&x| parts(x).map_or(f64::NAN, |p| f(&p))))
}

/// `t.name`.
pub fn property(t: &TimeArr, name: &str) -> Result<Value> {
    match name {
        "Format" => Ok(Value::text(t.shown_format())),
        "TimeZone" if t.kind == Kind::Datetime => Ok(Value::text("")),
        _ if t.kind == Kind::Datetime => match part_of(t, name) {
            Some(a) => Ok(num(a)),
            None => no_property(t, name),
        },
        _ => no_property(t, name),
    }
}

/// `t.name = v`.
pub fn set_property(t: &TimeArr, name: &str, v: &Value) -> Result<TimeArr> {
    let mut out = t.clone();
    match name {
        "Format" => {
            out.format = named_format(t.kind, v.as_str("the Format")?)?;
            Ok(out)
        }
        "TimeZone" if t.kind == Kind::Datetime => {
            check_zone(v.as_str("the TimeZone")?)?;
            Ok(out)
        }
        _ if t.kind == Kind::Datetime && PROPERTIES.contains(&name) => {
            let v = v.to_real()?;
            let whole = name != "Second";
            if whole && v.d.iter().any(|x| x.is_finite() && x.fract() != 0.0) {
                return err(
                    "Abaco:domain",
                    format!("the {name} of a date is a whole number"),
                );
            }
            let index = Arr {
                r: t.v.r,
                c: t.v.c,
                d: (0..t.v.d.len()).map(|k| k as f64).collect(),
            };
            let slot = PROPERTIES.iter().position(|p| *p == name).unwrap_or(0);
            let ms = zip2(&index, &v, |k, new| {
                let Some(p) = t.v.d.get(k as usize).and_then(|&x| parts(x)) else {
                    return f64::NAN;
                };
                let mut f = [
                    p.y as f64,
                    p.m as f64,
                    p.d as f64,
                    p.hour(),
                    p.minute(),
                    p.second(),
                ];
                if let Some(x) = f.get_mut(slot) {
                    *x = new;
                }
                moment(f)
            })?;
            if (ms.r, ms.c) != (t.v.r, t.v.c) {
                return err("Abaco:size", format!("the {name} needs one value per date"));
            }
            TimeArr::moments(ms, &t.format)
        }
        _ => no_property(t, name),
    }
}

/// A format as it is kept: `default` stands for the usual one.
pub fn named_format(kind: Kind, f: &str) -> Result<String> {
    Ok(match (kind, f) {
        (Kind::Datetime, "default") => String::new(),
        (Kind::Datetime, "defaultdate") => DATE_FORMAT.to_string(),
        _ => {
            check_format(kind, f)?;
            f.to_string()
        }
    })
}

/// Refuses a time zone, which dates here do not have.
pub fn check_zone(zone: &str) -> Result<()> {
    if zone.is_empty() || matches!(zone, "UTC" | "Z" | "+00:00") {
        return Ok(());
    }
    err(
        "Abaco:unsupported",
        format!("dates have no time zones here, so '{zone}' cannot be used; keep every date in one zone, such as UTC"),
    )
}

// ---------- axes ----------

/// Places to label an axis of times from `lo` to `hi` (milliseconds), about `target` of them,
/// with their texts.
pub fn ticks(kind: Kind, format: &str, lo: f64, hi: f64, target: usize) -> Vec<(f64, String)> {
    let span = hi - lo;
    if !span.is_finite() || span <= 0.0 || target == 0 || lo.abs() > FARTHEST || hi.abs() > FARTHEST
    {
        return Vec::new();
    }
    // a few more marks than asked for rather than half as many
    let raw = 0.7 * span / target as f64;
    // whole months and years, whose lengths differ
    if kind == Kind::Datetime && raw > 14.0 * DAY {
        let month = YEAR / 12.0;
        let by = [1i64, 2, 3, 6, 12, 24, 60, 120]
            .into_iter()
            .find(|&n| n as f64 * month >= raw)
            .unwrap_or_else(|| {
                let years = crate::plotmath::nice_ticks(0.0, span / YEAR, target);
                let step = years.get(1).map_or(1000.0, |x| x.max(1.0));
                (step * 12.0) as i64
            })
            .max(1);
        let Some(p) = parts(lo) else {
            return Vec::new();
        };
        let mut m = (p.y * 12 + p.m - 1).div_euclid(by) * by;
        let mut out = Vec::new();
        while out.len() < 1000 {
            let (y, mo) = (m.div_euclid(12), m.rem_euclid(12) + 1);
            let x = days_from_civil(y, mo, 1) as f64 * DAY;
            if x > hi {
                break;
            }
            if x >= lo {
                out.push(x);
            }
            m += by;
        }
        let short = if by >= 12 { "uuuu" } else { "MMM uuuu" };
        return label(kind, format, short, out);
    }
    const STEPS: &[f64] = &[
        1.0,
        2.0,
        5.0,
        10.0,
        20.0,
        50.0,
        100.0,
        200.0,
        500.0,
        1000.0,
        2000.0,
        5000.0,
        10_000.0,
        15_000.0,
        30_000.0,
        MINUTE,
        2.0 * MINUTE,
        5.0 * MINUTE,
        10.0 * MINUTE,
        15.0 * MINUTE,
        30.0 * MINUTE,
        HOUR,
        2.0 * HOUR,
        3.0 * HOUR,
        6.0 * HOUR,
        12.0 * HOUR,
        DAY,
        2.0 * DAY,
        7.0 * DAY,
        14.0 * DAY,
    ];
    let unit = match kind {
        Kind::Duration => format.chars().next().filter(|_| format.len() == 1),
        _ => None,
    };
    let out = match (unit, STEPS.iter().find(|s| **s >= raw)) {
        // `3 hr`: round numbers of the unit
        (Some(u), _) => {
            let by = unit_ms(u);
            crate::plotmath::nice_ticks(lo / by, hi / by, target)
                .iter()
                .map(|x| x * by)
                .collect()
        }
        (None, Some(&by)) if raw >= 1.0 => {
            let (a, b) = ((lo / by).ceil(), (hi / by).floor());
            let n = (b - a).clamp(-1.0, 1000.0) as i64;
            (0..=n).map(|k| (a + k as f64) * by).collect()
        }
        (None, _) => crate::plotmath::nice_ticks(lo, hi, target),
    };
    let whole = |by: f64| out.iter().all(|x| x % by == 0.0);
    let short = match kind {
        Kind::Datetime if whole(DAY) => "MMM dd",
        Kind::Datetime if whole(MINUTE) && span > DAY => "MMM dd, HH:mm",
        Kind::Datetime if whole(MINUTE) => "HH:mm",
        Kind::Datetime if whole(1000.0) => "HH:mm:ss",
        Kind::Datetime => "HH:mm:ss.SSS",
        _ if whole(1000.0) => "hh:mm:ss",
        _ => "hh:mm:ss.SSS",
    };
    label(kind, format, short, out)
}

fn label(kind: Kind, format: &str, short: &str, at: Vec<f64>) -> Vec<(f64, String)> {
    let v = Arr::row(at.clone());
    let t = TimeArr {
        kind,
        v,
        cal: None,
        format: String::new(),
    };
    let texts = t
        .texts_as(if format.is_empty() { short } else { format })
        .unwrap_or_default();
    at.into_iter().zip(texts).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_goes_both_ways() {
        for z in (-1_000_000..1_000_000).step_by(37) {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    #[test]
    fn a_month_after_the_31st_is_the_last_day() {
        let t = |y, m, d| moment([y, m, d, 0.0, 0.0, 0.0]);
        assert_eq!(add_months(t(2024.0, 1.0, 31.0), 1.0), t(2024.0, 2.0, 29.0));
        assert_eq!(
            add_months(t(2024.0, 3.0, 31.0), -13.0),
            t(2023.0, 2.0, 28.0)
        );
    }

    #[test]
    fn formats_that_mean_nothing_are_refused() {
        for f in ["", "yyyy-MM-dd'", "qqq", "HH:mm:ss Z", "MMMMM"] {
            assert!(tokens(f).is_err(), "{f}");
        }
        for f in ["", "x", "hh", "hh:mm.SS", "s.S", "hh:mm:ss."] {
            assert!(LengthFormat::read(f).is_err(), "{f}");
        }
    }

    #[test]
    fn an_ambiguous_column_stays_text() {
        assert!(read_column(&["03/04/2024", "05/06/2024"]).is_none());
        assert!(read_column(&["03/04/2024", "25/06/2024"]).is_some());
        assert!(read_column(&["03/04/2024", "05/26/2024"]).is_some());
        assert!(read_column(&["2024-01-02", "hello"]).is_none());
        assert!(read_column(&["", "NaT"]).is_none());
        assert_eq!(
            read_column(&["10:20:30", ""]).map(|t| t.kind),
            Some(Kind::Duration)
        );
    }

    #[test]
    fn axis_labels_fall_on_round_times() {
        let t = |y, m, d| moment([y, m, d, 0.0, 0.0, 0.0]);
        let got = ticks(
            Kind::Datetime,
            "",
            t(2024.0, 1.0, 10.0),
            t(2024.0, 7.0, 10.0),
            6,
        );
        let names: Vec<&str> = got.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(names.first(), Some(&"Feb 2024"));
        assert_eq!(got.len(), 6);
        for (lo, hi) in [
            (0.0, 1e-9),
            (0.0, 1e15),
            (1.0, 1.0),
            (f64::NAN, 1.0),
            (-8e15, 8e15),
        ] {
            for kind in [Kind::Datetime, Kind::Duration] {
                assert!(ticks(kind, "", lo, hi, 5).len() <= 1001);
            }
        }
    }
}
