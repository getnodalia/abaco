// SPDX-License-Identifier: MIT OR Apache-2.0
//! Functions that make dates and durations, and what the general functions do with them.
//!
//! [`call`] runs first when an argument holds times. What only moves or chooses elements runs on
//! the milliseconds and the answer becomes times again; a function that is in no list here sees
//! the times themselves and refuses them if it needs numbers.

use super::{arity, boolean, one, Bf, Out};
use crate::ast::BinOp;
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::ops::MAX_ELEMENTS;
use crate::time::{
    self, add_months, day_name, find_name, moment, month_name, parts, step_between, unit_ms, Kind,
    Parts, TimeArr, DAY, DAYS, YEAR,
};
use crate::value::{Arr, Value};

type Res = Result<Option<Vec<Value>>>;

fn some(v: Value) -> Res {
    Ok(Some(vec![v]))
}

fn wrap(kind: Kind, v: Arr<f64>, format: &str) -> Result<Value> {
    Ok(match kind {
        Kind::Datetime => TimeArr::moments(v, format)?,
        _ => TimeArr::lengths(v, format),
    }
    .value())
}

fn word(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) => Some(s.to_ascii_lowercase()),
        _ => None,
    }
}

/// Splits trailing `'Name', value` pairs off the arguments.
fn options<'a>(
    a: &'a [Value],
    known: &[&'static str],
) -> (&'a [Value], Vec<(&'static str, &'a Value)>) {
    let mut end = a.len();
    let mut out = Vec::new();
    while end >= 2 {
        let Some(Value::Str(s)) = a.get(end - 2) else {
            break;
        };
        let Some(name) = known.iter().find(|k| k.eq_ignore_ascii_case(s)) else {
            break;
        };
        if let Some(v) = a.get(end - 1) {
            out.push((*name, v));
        }
        end -= 2;
    }
    out.reverse();
    (a.get(..end).unwrap_or(a), out)
}

fn text_option(o: &[(&'static str, &Value)], name: &str) -> Result<Option<String>> {
    match o.iter().find(|(n, _)| *n == name) {
        Some((_, v)) => Ok(Some(v.as_str(&format!("the {name}"))?.to_string())),
        None => Ok(None),
    }
}

/// Repeats single values so that every array has the same shape.
fn same_shape(a: &[Value], name: &str) -> Result<(usize, usize, Vec<Arr<f64>>)> {
    let all = a
        .iter()
        .map(Value::to_real)
        .collect::<Result<Vec<Arr<f64>>>>()?;
    let (r, c) = all
        .iter()
        .find(|x| x.d.len() != 1)
        .map_or((1, 1), |x| (x.r, x.c));
    if all.iter().any(|x| x.d.len() != 1 && (x.r, x.c) != (r, c)) {
        return err(
            "Abaco:size",
            format!("`{name}` needs arrays of one size, or single values"),
        );
    }
    let all = all
        .into_iter()
        .map(|x| match x.d.as_slice() {
            [v] => Arr::filled(r, c, *v),
            _ => x,
        })
        .collect();
    Ok((r, c, all))
}

/// Builds times from their parts, given as one array each or as the columns of a matrix.
fn from_parts(a: &[Value], name: &str, f: &dyn Fn(&[f64]) -> f64) -> Result<Arr<f64>> {
    let (r, c, all) = match a {
        [m] => {
            let m = m.to_real()?;
            let cols = (0..m.c).map(|j| Arr::col(m.column(j))).collect();
            (m.r, 1, cols)
        }
        _ => same_shape(a, name)?,
    };
    let d = (0..r * c)
        .map(|k| {
            let p: Vec<f64> = all
                .iter()
                .map(|x| x.d.get(k).copied().unwrap_or(f64::NAN))
                .collect();
            f(&p)
        })
        .collect();
    Ok(Arr { r, c, d })
}

fn whole(a: &[Value], upto: usize, name: &str) -> Result<()> {
    for v in a.iter().take(upto) {
        if v.to_real()?
            .d
            .iter()
            .any(|x| x.is_finite() && x.fract() != 0.0)
        {
            return err(
                "Abaco:domain",
                format!("`{name}` needs whole years, months, days, hours and minutes; only the seconds may have a fraction"),
            );
        }
    }
    Ok(())
}

// ---------- making times ----------

/// `datetime`, `datetime(y, m, d, …)`, `datetime(text, 'InputFormat', f)`,
/// `datetime(x, 'ConvertFrom', type)`.
fn f_datetime(_: &mut Interp, a: &[Value], _: usize) -> Out {
    let (a, o) = options(
        a,
        &["InputFormat", "Format", "ConvertFrom", "TimeZone", "Locale"],
    );
    if let Some(z) = text_option(&o, "TimeZone")? {
        time::check_zone(&z)?;
    }
    if let Some(l) = text_option(&o, "Locale")? {
        if !l.to_ascii_lowercase().starts_with("en") {
            return err(
                "Abaco:unsupported",
                "`datetime` reads the names of months and days in English only",
            );
        }
    }
    let format = match text_option(&o, "Format")? {
        Some(f) => time::named_format(Kind::Datetime, &f)?,
        None => String::new(),
    };
    let input = text_option(&o, "InputFormat")?;
    if let Some(from) = text_option(&o, "ConvertFrom")? {
        let [x] = a else {
            return err("Abaco:arity", "`datetime`: ConvertFrom converts one array");
        };
        let ms = convert_from(&x.to_real()?, &from)?;
        return one(TimeArr::moments(ms, &format)?.value());
    }
    let mut t = match a {
        [] => TimeArr::moments(Arr::scalar(time::now()), "")?,
        [Value::Time(t)] if t.kind == Kind::Datetime => (**t).clone(),
        [Value::Str(s)] if input.is_none() && relative(s).is_some() => {
            let day = (time::now() / DAY).floor() * DAY;
            let ms = match relative(s) {
                Some(Some(days)) => day + days * DAY,
                _ => time::now(),
            };
            TimeArr::moments(Arr::scalar(ms), "")?
        }
        [v @ (Value::Str(_) | Value::Cell(_))] => {
            time::from_text(Kind::Datetime, v, input.as_deref())?
        }
        [m] if m.is_numeric_like() && !matches!(m.dims().1, 3 | 6) => {
            return err(
                "Abaco:argument",
                "`datetime` of one numeric array needs the columns year, month, day (and hour, minute, second), or 'ConvertFrom' with what the numbers count",
            )
        }
        [_] | [_, _, _] | [_, _, _, _, _, _] | [_, _, _, _, _, _, _] => {
            if let [m] = a {
                let m = m.to_real()?;
                let cut = m.d.get(..m.r * m.c.min(5)).unwrap_or(&[]);
                whole(&[Value::row(cut.to_vec())], 1, "datetime")?;
            } else {
                whole(a, 5, "datetime")?;
            }
            let ms = from_parts(a, "datetime", &|p| {
                let at = |k: usize| p.get(k).copied().unwrap_or(0.0);
                moment([at(0), at(1), at(2), at(3), at(4), at(5)]) + at(6)
            })?;
            TimeArr::moments(ms, "")?
        }
        _ => {
            return err(
                "Abaco:arity",
                "`datetime` takes a text, or year, month, day and then hour, minute, second and milliseconds",
            )
        }
    };
    if !format.is_empty() || o.iter().any(|(n, _)| *n == "Format") {
        t.format = format;
    }
    one(t.value())
}

/// The words `datetime` knows: how many days from today, or the present moment.
fn relative(s: &str) -> Option<Option<f64>> {
    match s.to_ascii_lowercase().as_str() {
        "now" => Some(None),
        "today" => Some(Some(0.0)),
        "yesterday" => Some(Some(-1.0)),
        "tomorrow" => Some(Some(1.0)),
        _ => None,
    }
}

/// The day numbers that other systems count from 1970, and the resolution they keep.
fn epoch(kind: &str) -> Option<f64> {
    Some(match kind {
        "datenum" => 719_529.0,
        "excel" | "excel1900" => 25_569.0,
        "excel1904" => 24_107.0,
        "juliandate" => 2_440_587.5,
        "modifiedjuliandate" => 40_587.0,
        _ => return None,
    })
}

/// `ms`, or the whole millisecond beside it when the number it came from, worth `size`
/// milliseconds, cannot tell the two apart.
fn whole_ms(ms: f64, size: f64) -> f64 {
    let near = ms.round();
    if (ms - near).abs() <= 2.0 * f64::EPSILON * size.abs() {
        near
    } else {
        ms
    }
}

fn convert_from(x: &Arr<f64>, from: &str) -> Result<Arr<f64>> {
    let kind = from.to_ascii_lowercase();
    if let Some(e) = epoch(&kind) {
        return Ok(x.map(|&v| whole_ms((v - e) * DAY, v.abs().max(e) * DAY)));
    }
    match kind.as_str() {
        "posixtime" => Ok(x.map(|v| whole_ms(v * 1000.0, v * 1000.0))),
        "yyyymmdd" => {
            let read = |v: f64| {
                let (y, m, d) = ((v / 1e4).floor(), (v / 100.0).floor() % 100.0, v % 100.0);
                let ms = moment([y, m, d, 0.0, 0.0, 0.0]);
                let good = parts(ms).is_some_and(|p| (p.m as f64, p.d as f64) == (m, d));
                (good || v.is_nan()).then_some(ms)
            };
            if let Some(bad) = x.d.iter().find(|v| read(**v).is_none()) {
                return err("Abaco:date", format!("{bad} is not a date written as yyyymmdd"));
            }
            Ok(x.map(|&v| read(v).unwrap_or(f64::NAN)))
        }
        _ => err(
            "Abaco:value",
            format!("`datetime` cannot convert from '{from}' (datenum, posixtime, excel, excel1904, juliandate, modifiedjuliandate, yyyymmdd)"),
        ),
    }
}

fn convert_to(t: &TimeArr, to: &str) -> Result<Value> {
    let kind = to.to_ascii_lowercase();
    if let Some(e) = epoch(&kind) {
        return Ok(Value::Num(t.v.map(|x| x / DAY + e)));
    }
    Ok(match kind.as_str() {
        "posixtime" => Value::Num(t.v.map(|x| x / 1000.0)),
        "yyyymmdd" => Value::Num(t.v.map(|&x| {
            parts(x).map_or(f64::NAN, |p| (p.y * 10_000 + p.m * 100 + p.d) as f64)
        })),
        "datevec" => Value::Num(vectors(t)),
        _ => {
            return err(
                "Abaco:value",
                format!("`convertTo` does not know '{to}' (datenum, posixtime, excel, excel1904, juliandate, modifiedjuliandate, yyyymmdd, datevec)"),
            )
        }
    })
}

/// One row `[year month day hour minute second]` per element.
fn vectors(t: &TimeArr) -> Arr<f64> {
    let names = ["Year", "Month", "Day", "Hour", "Minute", "Second"];
    let d: Vec<f64> = if t.kind == Kind::Datetime {
        names
            .iter()
            .filter_map(|n| time::part_of(t, n))
            .flat_map(|a| a.d)
            .collect()
    } else {
        let zero = t.v.d.iter().map(|x| x * 0.0);
        let clock = clock_parts(t);
        zero.clone()
            .chain(zero.clone())
            .chain(zero)
            .chain(clock.into_iter().flat_map(|a| a.d))
            .collect()
    };
    Arr {
        r: t.v.d.len(),
        c: 6,
        d: d.into(),
    }
}

/// Hours, minutes and seconds of a length of time.
fn clock_parts(t: &TimeArr) -> [Arr<f64>; 3] {
    let s = |x: f64| ((x * 1000.0).round() / 1000.0) % 60_000.0 / 1000.0;
    [
        t.v.map(|x| (x / 3_600_000.0).trunc()),
        t.v.map(|x| ((x % 3_600_000.0) / 60_000.0).trunc()),
        t.v.map(|&x| s(x)),
    ]
}

/// `duration(h, m, s, ms)`, `duration([h m s])`, `duration('01:30:00')`.
fn f_duration(_: &mut Interp, a: &[Value], _: usize) -> Out {
    let (a, o) = options(a, &["InputFormat", "Format"]);
    let format = match text_option(&o, "Format")? {
        Some(f) => time::named_format(Kind::Duration, &f)?,
        None => String::new(),
    };
    let input = text_option(&o, "InputFormat")?;
    if let Some(f) = &input {
        time::check_format(Kind::Duration, f)?;
    }
    let mut t = match a {
        [Value::Time(t)] if t.kind == Kind::Duration => (**t).clone(),
        [v @ (Value::Str(_) | Value::Cell(_))] => {
            time::from_text(Kind::Duration, v, input.as_deref())?
        }
        [m] if m.dims().1 != 3 => {
            return err(
                "Abaco:argument",
                "`duration` of one array needs the columns hours, minutes and seconds; use hours(x), minutes(x) or seconds(x) for one unit",
            )
        }
        [_] | [_, _, _] | [_, _, _, _] => TimeArr::lengths(
            from_parts(a, "duration", &|p| {
                let at = |k: usize| p.get(k).copied().unwrap_or(0.0);
                at(0) * 3_600_000.0 + at(1) * 60_000.0 + at(2) * 1000.0 + at(3)
            })?,
            "",
        ),
        _ => {
            return err(
                "Abaco:arity",
                "`duration` takes a text, or hours, minutes, seconds and milliseconds",
            )
        }
    };
    if !format.is_empty() {
        t.format = format;
    }
    one(t.value())
}

/// `calendarDuration(y, m, d, h, mi, s)`.
fn f_calendar_duration(_: &mut Interp, a: &[Value], _: usize) -> Out {
    let (a, o) = options(a, &["Format"]);
    if let Some(f) = text_option(&o, "Format")? {
        time::check_format(Kind::Calendar, &f)?;
    }
    let n = match a {
        [m] => m.dims().1,
        a => a.len(),
    };
    if !matches!(n, 3 | 6) {
        return err(
            "Abaco:arity",
            "`calendarDuration` takes years, months, days and then hours, minutes and seconds",
        );
    }
    whole(a, 3, "calendarDuration")?;
    let pick = |f: &dyn Fn(&[f64]) -> f64| from_parts(a, "calendarDuration", f);
    fn at(p: &[f64], k: usize) -> f64 {
        p.get(k).copied().unwrap_or(0.0)
    }
    one(TimeArr::steps(
        pick(&|p| at(p, 0) * 12.0 + at(p, 1))?,
        pick(&|p| at(p, 2))?,
        pick(&|p| at(p, 3) * 3_600_000.0 + at(p, 4) * 60_000.0 + at(p, 5) * 1000.0)?,
    )
    .value())
}

/// `hours(x)`: numbers become a duration, and a duration becomes numbers.
fn unit(a: &[Value], name: &str, ms: f64, format: &str) -> Out {
    arity(a, 1, 1, name)?;
    match a.first() {
        Some(Value::Time(t)) if t.kind == Kind::Duration => one(Value::Num(t.v.map(|x| x / ms))),
        Some(v) if v.is_numeric_like() && !matches!(v, Value::Str(_)) => {
            let v = v.to_real()?.map(|x| x * ms);
            one(TimeArr::lengths(v, format).value())
        }
        Some(v) => err(
            "Abaco:type",
            format!("`{name}` takes numbers or a duration, not {}", v.describe()),
        ),
        None => err("Abaco:arity", format!("`{name}` needs an argument")),
    }
}

fn f_years(_: &mut Interp, a: &[Value], _: usize) -> Out {
    unit(a, "years", YEAR, "y")
}
fn f_days(_: &mut Interp, a: &[Value], _: usize) -> Out {
    unit(a, "days", DAY, "d")
}
fn f_hours(_: &mut Interp, a: &[Value], _: usize) -> Out {
    unit(a, "hours", unit_ms('h'), "h")
}
fn f_minutes(_: &mut Interp, a: &[Value], _: usize) -> Out {
    unit(a, "minutes", unit_ms('m'), "m")
}
fn f_seconds(_: &mut Interp, a: &[Value], _: usize) -> Out {
    unit(a, "seconds", 1000.0, "s")
}
fn f_milliseconds(_: &mut Interp, a: &[Value], _: usize) -> Out {
    unit(a, "milliseconds", 1.0, "s")
}

/// `calmonths(x)`: whole numbers become calendar steps, and steps become numbers.
fn cal_unit(a: &[Value], name: &str, by: f64, months: bool) -> Out {
    arity(a, 1, 1, name)?;
    match a.first() {
        Some(Value::Time(t)) if t.kind == Kind::Calendar => {
            let Some(c) = &t.cal else {
                return err("Abaco:internal", "unreachable calendar duration");
            };
            let part = usize::from(!months);
            if !months && c[0].d.iter().any(|m| *m != 0.0 && !m.is_nan()) {
                return err(
                    "Abaco:value",
                    format!("`{name}`: months have no fixed number of days; use split(d, {{'months', 'days', 'time'}})"),
                );
            }
            one(Value::Num(
                c.get(part)
                    .map_or_else(Arr::empty, |v| v.map(|x| (x / by).trunc())),
            ))
        }
        Some(v) if v.is_numeric_like() && !matches!(v, Value::Str(_)) => {
            let v = v.to_real()?;
            if v.d.iter().any(|x| x.is_infinite() || x.fract() != 0.0) {
                return err(
                    "Abaco:domain",
                    format!("`{name}` needs whole numbers; hours(x) and days(x) take fractions"),
                );
            }
            let zero = v.map(|x| x * 0.0);
            let v = v.map(|x| x * by);
            let (m, d) = if months {
                (v, zero.clone())
            } else {
                (zero.clone(), v)
            };
            one(TimeArr::steps(m, d, zero).value())
        }
        Some(v) => err(
            "Abaco:type",
            format!(
                "`{name}` takes whole numbers or a calendar duration, not {}",
                v.describe()
            ),
        ),
        None => err("Abaco:arity", format!("`{name}` needs an argument")),
    }
}

fn f_calyears(_: &mut Interp, a: &[Value], _: usize) -> Out {
    cal_unit(a, "calyears", 12.0, true)
}
fn f_calquarters(_: &mut Interp, a: &[Value], _: usize) -> Out {
    cal_unit(a, "calquarters", 3.0, true)
}
fn f_calmonths(_: &mut Interp, a: &[Value], _: usize) -> Out {
    cal_unit(a, "calmonths", 1.0, true)
}
fn f_calweeks(_: &mut Interp, a: &[Value], _: usize) -> Out {
    cal_unit(a, "calweeks", 7.0, false)
}
fn f_caldays(_: &mut Interp, a: &[Value], _: usize) -> Out {
    cal_unit(a, "caldays", 1.0, false)
}

/// `NaT`, `NaT(n)`, `NaT(r, c)`.
fn f_nat(_: &mut Interp, a: &[Value], _: usize) -> Out {
    let (r, c) = match a {
        [] => (1, 1),
        [n] if n.numel() == 1 => {
            let n = n.scalar_usize("the size of `NaT`")?;
            (n, n)
        }
        [s] if s.numel() == 2 => {
            let s = s.to_real()?;
            let at = |k: usize| {
                Value::num(s.d.get(k).copied().unwrap_or(0.0)).scalar_usize("the size of `NaT`")
            };
            (at(0)?, at(1)?)
        }
        [r, c] => (
            r.scalar_usize("the size of `NaT`")?,
            c.scalar_usize("the size of `NaT`")?,
        ),
        _ => return err("Abaco:arity", "`NaT` takes the number of rows and columns"),
    };
    if r.saturating_mul(c) > MAX_ELEMENTS {
        return err("Abaco:limit", "the array would be too large");
    }
    one(TimeArr::moments(Arr::filled(r, c, f64::NAN), "")?.value())
}

fn is_kind(a: &[Value], kind: Kind) -> Out {
    arity(a, 1, 1, "isdatetime")?;
    boolean(matches!(a.first(), Some(Value::Time(t)) if t.kind == kind))
}
fn f_isdatetime(_: &mut Interp, a: &[Value], _: usize) -> Out {
    is_kind(a, Kind::Datetime)
}
fn f_isduration(_: &mut Interp, a: &[Value], _: usize) -> Out {
    is_kind(a, Kind::Duration)
}
fn f_iscalendarduration(_: &mut Interp, a: &[Value], _: usize) -> Out {
    is_kind(a, Kind::Calendar)
}

// ---------- general functions given times ----------

/// What moves, repeats or lays out elements, for every kind.
const SHAPE: &[&str] = &[
    "reshape",
    "repmat",
    "repelem",
    "circshift",
    "flip",
    "fliplr",
    "flipud",
    "rot90",
    "permute",
    "squeeze",
    "diag",
];

/// What orders or chooses elements by size: dates and durations.
const CHOOSE: &[&str] = &[
    "sort",
    "min",
    "max",
    "mink",
    "maxk",
    "cummin",
    "cummax",
    "mode",
    "unique",
    "union",
    "intersect",
    "setdiff",
    "setxor",
    "bounds",
    "fillmissing",
    "sortrows",
];

/// What answers with plain numbers or logicals from the order of the elements.
const ASK: &[&str] = &["ismember", "issorted", "histcounts", "discretize"];

/// Arithmetic that a duration has and a date does not.
const LENGTHS_ONLY: &[&str] = &["sum", "cumsum", "abs"];

/// Averages, which keep the class.
const AVERAGES: &[&str] = &["mean", "median"];

/// Measures of spread: a duration for either.
const SPREADS: &[&str] = &["diff", "std", "range", "iqr", "mad"];

/// The arguments with every array of times as milliseconds from `origin`.
fn plain(kind: Kind, args: &[Value], origin: f64, name: &str) -> Result<Vec<Value>> {
    args.iter()
        .map(|v| match v {
            Value::Time(t) if t.kind == kind => Ok(Value::Num(t.v.map(|x| x - origin))),
            Value::Time(t) => err(
                "Abaco:type",
                format!("`{name}` mixes a {} and a {}", kind.name(), t.kind.name()),
            ),
            Value::Typed(t) => Ok(t.v.clone()),
            other => Ok(other.clone()),
        })
        .collect()
}

fn run(i: &mut Interp, name: &str, args: Vec<Value>, nargout: usize) -> Result<Vec<Value>> {
    i.call_function(name, args, nargout)
}

/// A moment near all the others, so that sums of dates keep their digits.
fn origin(t: &TimeArr) -> f64 {
    if t.kind != Kind::Datetime {
        return 0.0;
    }
    let first = t.v.d.iter().copied().find(|x| x.is_finite()).unwrap_or(0.0);
    (first / DAY).floor() * DAY
}

/// Handles a call that has an argument holding times; `None` leaves it to the rest.
pub fn call(i: &mut Interp, name: &str, a: &[Value], nargout: usize) -> Res {
    let Some(first) = a.iter().find_map(|v| match v {
        Value::Time(t) => Some(t.clone()),
        _ => None,
    }) else {
        return Ok(None);
    };
    let kind = first.kind;
    let fmt = first.format.as_str();
    if SHAPE.contains(&name) {
        // the array is the first argument, and the others say how to lay it out
        let Some((Value::Time(t), rest)) = a.split_first() else {
            return err(
                "Abaco:type",
                format!("`{name}` takes numbers after its array"),
            );
        };
        let rest = plain(Kind::Calendar, rest, 0.0, name)?;
        let parts = |v: &Value, i: &mut Interp| {
            let mut args = vec![v.clone()];
            args.extend(rest.iter().cloned());
            run(i, name, args, 1)
        };
        // `map` takes no interpreter: each part is moved in turn
        let mut moved = Vec::new();
        for part in std::iter::once(&t.v).chain(t.cal.iter().flat_map(|c| c.iter())) {
            let out = parts(&Value::Num(part.clone()), i)?;
            match out.first() {
                Some(v) => moved.push(v.to_real()?),
                None => return err("Abaco:internal", "a part of a time was lost"),
            }
        }
        let mut moved = moved.into_iter();
        let (v, m, d) = (moved.next(), moved.next(), moved.next());
        let mut out = (**t).clone();
        out.v = v.unwrap_or_else(Arr::empty);
        out.cal = match (m, d) {
            (Some(m), Some(d)) => Some(Box::new([m, d])),
            _ => None,
        };
        return some(out.value());
    }
    if let Some(out) = common(i, name, a, nargout, &first)? {
        return Ok(Some(out));
    }
    if kind == Kind::Calendar {
        return calendar(name, a, nargout, &first);
    }
    if CHOOSE.contains(&name) || ASK.contains(&name) {
        // text among the data is read as times
        let two = matches!(
            name,
            "min"
                | "max"
                | "union"
                | "intersect"
                | "setdiff"
                | "setxor"
                | "ismember"
                | "discretize"
        );
        let mut args = a.to_vec();
        if two && a.len() >= 2 {
            for v in args.iter_mut().take(2) {
                let empty = matches!(v, Value::Num(_)) && v.is_empty();
                if time::is_time(v) || empty || (word(Some(v)).is_some() && name == "discretize") {
                    continue;
                }
                match time::as_kind(kind, v)? {
                    Some(t) => *v = t.value(),
                    None => {
                        return err(
                            "Abaco:type",
                            format!(
                                "`{name}` cannot compare a {} with {}",
                                kind.name(),
                                v.describe()
                            ),
                        )
                    }
                }
            }
        }
        if name == "fillmissing" {
            // the value that takes the place of the missing ones
            if let (Some("constant"), Some(v)) = (word(a.get(1)).as_deref(), args.get_mut(2)) {
                if let Some(t) = time::as_kind(kind, v)? {
                    *v = t.value();
                }
            }
        }
        let mut out = run(i, name, plain(kind, &args, 0.0, name)?, nargout)?;
        let times = match name {
            _ if ASK.contains(&name) => 0,
            "bounds" => 2,
            _ => 1,
        };
        let edges = name == "histcounts";
        for (k, v) in out.iter_mut().enumerate() {
            if k < times || (edges && k == 1) {
                *v = wrap(kind, v.to_real()?, fmt)?;
            }
        }
        return Ok(Some(out));
    }
    if AVERAGES.contains(&name) || SPREADS.contains(&name) {
        let from = origin(&first);
        let out = run(i, name, plain(kind, a, from, name)?, 1)?;
        let Some(v) = out.first() else {
            return Ok(Some(out));
        };
        let v = v.to_real()?;
        return some(if AVERAGES.contains(&name) {
            wrap(kind, v.map(|x| x + from), fmt)?
        } else {
            let f = if kind == Kind::Duration { fmt } else { "" };
            TimeArr::lengths(v, f).value()
        });
    }
    if kind == Kind::Duration {
        if let Some(out) = lengths(i, name, a, &first)? {
            return Ok(Some(out));
        }
    } else if name == "datestr" {
        // only the dates may be times: anything else would come back here for ever
        let [Value::Time(t), rest @ ..] = a else {
            return err(
                "Abaco:type",
                "`datestr` takes dates, then a format as text or a number",
            );
        };
        if rest.iter().any(|v| matches!(v, Value::Time(_))) {
            return err(
                "Abaco:type",
                "`datestr` takes its format as text or a number",
            );
        }
        let mut args = vec![convert_to(t, "datenum")?];
        args.extend(rest.iter().cloned());
        return run(i, name, args, nargout).map(Some);
    } else if let Some(out) = moments(name, a, nargout, &first)? {
        return Ok(Some(out));
    }
    if LENGTHS_ONLY.contains(&name) || matches!(name, "var" | "prod" | "sqrt" | "round" | "isnan") {
        return err(
            "Abaco:type",
            match name {
                "isnan" => "`isnan` is for numbers; use isnat or ismissing for dates".to_string(),
                _ => format!("`{name}` has no meaning for a {}", kind.name()),
            },
        );
    }
    interpolate(i, name, a)
}

/// What every kind of time answers.
fn common(i: &mut Interp, name: &str, a: &[Value], nargout: usize, first: &TimeArr) -> Res {
    Ok(Some(vec![match (name, a) {
        ("isnat" | "ismissing", [Value::Time(t)]) => {
            if name == "isnat" && t.kind != Kind::Datetime {
                return err("Abaco:type", "`isnat` is for dates; use isnan or ismissing");
            }
            Value::Bool(t.missing())
        }
        ("isnan", [Value::Time(t)]) if t.kind == Kind::Duration => Value::Bool(t.missing()),
        ("isfinite", [Value::Time(t)]) => Value::Bool(t.v.map(|x| x.is_finite())),
        ("isinf", [Value::Time(t)]) => Value::Bool(t.v.map(|x| x.is_infinite())),
        ("char" | "string" | "cellstr" | "num2str" | "mat2str", [Value::Time(t), rest @ ..]) => {
            let texts = match rest {
                [] => t.texts(),
                [f, ..] => {
                    let f = time::named_format(t.kind, f.as_str("the format")?)?;
                    let mut t = (**t).clone();
                    t.format = f;
                    t.texts()
                }
            };
            match <[String; 1]>::try_from(texts) {
                Ok([s]) if name != "cellstr" => Value::Str(s),
                Ok([s]) => Value::Cell(Arr::scalar(Value::Str(s))),
                Err(_) if matches!(name, "char" | "num2str" | "mat2str") => {
                    return err(
                        "Abaco:size",
                        format!("`{name}` writes one time as text; use cellstr(t) for an array"),
                    )
                }
                Err(texts) => Value::Cell(Arr {
                    r: t.v.r,
                    c: t.v.c,
                    d: texts.into_iter().map(Value::Str).collect(),
                }),
            }
        }
        ("isbetween", [t, lo, hi, rest @ ..]) => {
            let how = word(rest.first()).unwrap_or_else(|| "closed".into());
            let (left, right) = match how.as_str() {
                "closed" => (BinOp::Ge, BinOp::Le),
                "open" => (BinOp::Gt, BinOp::Lt),
                "openleft" | "closedright" => (BinOp::Gt, BinOp::Le),
                "openright" | "closedleft" => (BinOp::Ge, BinOp::Lt),
                _ => {
                    return err(
                        "Abaco:value",
                        "`isbetween`: the interval is closed, open, openleft or openright",
                    )
                }
            };
            let (x, y) = (
                crate::ops::binary(left, t, lo)?,
                crate::ops::binary(right, t, hi)?,
            );
            crate::ops::binary(BinOp::And, &x, &y)?
        }
        ("colon", [x, y]) => time::range(x, &Value::num(1.0), y)?,
        ("colon", [x, s, y]) => time::range(x, s, y)?,
        ("linspace", [x, y, rest @ ..]) if first.kind != Kind::Calendar => {
            let n = match rest.first() {
                Some(n) => n.scalar_usize("the number of points")?,
                None => 100,
            };
            let end = |v: &Value| match time::as_kind(first.kind, v)? {
                Some(t) if t.v.d.len() == 1 => Ok(t.v.d.first().copied().unwrap_or(f64::NAN)),
                _ => err(
                    "Abaco:type",
                    "`linspace` runs between two times of one kind",
                ),
            };
            let (x, y) = (end(x)?, end(y)?);
            let args = vec![Value::num(0.0), Value::num(y - x), Value::num(n as f64)];
            let out = run(i, "linspace", args, 1)?;
            let v = out.first().map_or(Ok(Arr::empty()), Value::to_real)?;
            wrap(first.kind, v.map(|o| x + o), &first.format)?
        }
        (
            "plus" | "minus" | "times" | "rdivide" | "mtimes" | "mrdivide" | "eq" | "ne" | "lt"
            | "le" | "gt" | "ge",
            [x, y],
        ) => {
            let op = match name {
                "plus" => BinOp::Add,
                "minus" => BinOp::Sub,
                "times" => BinOp::ElemMul,
                "rdivide" => BinOp::ElemDiv,
                "mtimes" => BinOp::Mul,
                "mrdivide" => BinOp::Div,
                "eq" => BinOp::Eq,
                "ne" => BinOp::Ne,
                "lt" => BinOp::Lt,
                "le" => BinOp::Le,
                "gt" => BinOp::Gt,
                _ => BinOp::Ge,
            };
            crate::ops::binary(op, x, y)?
        }
        ("cat", [d, parts @ ..]) => match d.scalar_usize("the dimension")? {
            1 => crate::index::concat(parts, false)?,
            2 => crate::index::concat(parts, true)?,
            _ => {
                return err(
                    "Abaco:unsupported",
                    "times are joined along dimension 1 or 2",
                )
            }
        },
        ("hms", [Value::Time(t)]) if t.kind != Kind::Calendar => {
            let part = |n: &str| time::part_of(t, n).unwrap_or_else(Arr::empty);
            let [h, m, s] = match t.kind {
                Kind::Datetime => [part("Hour"), part("Minute"), part("Second")],
                _ => clock_parts(t),
            };
            if nargout > 1 {
                return Ok(Some(vec![Value::Num(h), Value::Num(m), Value::Num(s)]));
            }
            Value::Num(h)
        }
        _ => return Ok(None),
    }]))
}

// ---------- durations ----------

fn lengths(i: &mut Interp, name: &str, a: &[Value], first: &TimeArr) -> Res {
    let fmt = first.format.as_str();
    let kind = Kind::Duration;
    if LENGTHS_ONLY.contains(&name) || matches!(name, "mod" | "rem") {
        if matches!(name, "mod" | "rem") && !a.iter().all(time::is_time) {
            return err("Abaco:type", format!("`{name}` needs two durations"));
        }
        let out = run(i, name, plain(kind, a, 0.0, name)?, 1)?;
        return match out.first() {
            Some(v) => some(wrap(kind, v.to_real()?, fmt)?),
            None => Ok(None),
        };
    }
    match (name, a) {
        ("sign", [Value::Time(t)]) => some(Value::Num(t.v.map(|x| {
            if *x == 0.0 {
                0.0
            } else {
                x.signum()
            }
        }))),
        ("round" | "floor" | "ceil" | "fix", [Value::Time(t), rest @ ..]) => {
            let by = match word(rest.first()).as_deref() {
                None if rest.is_empty() => 1000.0,
                Some("seconds") => 1000.0,
                Some("minutes") => unit_ms('m'),
                Some("hours") => unit_ms('h'),
                Some("days") => DAY,
                Some("years") => YEAR,
                _ => {
                    return err(
                        "Abaco:value",
                        format!("`{name}`: the unit is seconds, minutes, hours, days or years"),
                    )
                }
            };
            let f = |x: f64| match name {
                "round" => x.round(),
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                _ => x.trunc(),
            };
            some(wrap(kind, t.v.map(|x| f(x / by) * by), fmt)?)
        }
        ("datevec", [Value::Time(t)]) => some(Value::Num(vectors(t))),
        ("datenum", [Value::Time(t)]) => some(Value::Num(t.v.map(|x| x / DAY))),
        _ => Ok(None),
    }
}

// ---------- calendar durations ----------

fn calendar(name: &str, a: &[Value], nargout: usize, first: &TimeArr) -> Res {
    match (name, a) {
        ("split", [Value::Time(t), units]) => {
            let units = crate::table::texts(units, "a unit")?;
            let mut left: Vec<(f64, f64, f64)> = (0..t.v.d.len()).map(|k| t.step_at(k)).collect();
            let mut out = Vec::new();
            for u in &units {
                let shape = |d: Vec<f64>| Arr {
                    r: t.v.r,
                    c: t.v.c,
                    d: d.into(),
                };
                let u = u.to_ascii_lowercase();
                if u == "time" {
                    out.push(
                        TimeArr::lengths(shape(left.iter().map(|x| x.2).collect()), "").value(),
                    );
                    continue;
                }
                let Some((months, by)) = calendar_unit(&u) else {
                    return err("Abaco:value", format!("`split` does not know the unit '{u}' (years, quarters, months, weeks, days, time)"));
                };
                let mut d = Vec::with_capacity(left.len());
                for x in &mut left {
                    let part = if months { &mut x.0 } else { &mut x.1 };
                    let n = (*part / by).trunc();
                    *part -= n * by;
                    d.push(n);
                }
                out.push(Value::Num(shape(d)));
            }
            if left.iter().any(|x| x.0 != 0.0 && !x.0.is_nan())
                && !units
                    .iter()
                    .any(|u| calendar_unit(&u.to_ascii_lowercase()).is_some_and(|u| u.0))
            {
                return err(
                    "Abaco:value",
                    "`split`: the calendar duration has months; ask for 'months' too",
                );
            }
            if nargout > out.len() {
                return err("Abaco:arity", "`split` gives one output per unit");
            }
            Ok(Some(out))
        }
        ("time", [Value::Time(t)]) => some(TimeArr::lengths(t.v.clone(), "").value()),
        (n, _) if CHOOSE.contains(&n) || AVERAGES.contains(&n) || SPREADS.contains(&n) => err(
            "Abaco:type",
            format!(
                "`{name}` cannot order {}: a month has no fixed length",
                Value::Time(std::sync::Arc::new(first.clone())).describe()
            ),
        ),
        ("sum" | "cumsum", [Value::Time(t), rest @ ..]) => {
            let _ = rest;
            err(
                "Abaco:unsupported",
                format!(
                    "`{name}` of a {} is not available; add the parts with calmonths and caldays",
                    t.kind.name()
                ),
            )
        }
        _ => Ok(None),
    }
}

/// Whether a unit counts months, and how many months or days it has.
fn calendar_unit(u: &str) -> Option<(bool, f64)> {
    Some(match u {
        "years" | "year" => (true, 12.0),
        "quarters" | "quarter" => (true, 3.0),
        "months" | "month" => (true, 1.0),
        "weeks" | "week" => (false, 7.0),
        "days" | "day" => (false, 1.0),
        _ => return None,
    })
}

// ---------- dates ----------

/// One number per moment, or NaN for `NaT`.
fn each(t: &TimeArr, f: impl Fn(&Parts) -> i64) -> Value {
    Value::Num(t.v.map(|&x| parts(x).map_or(f64::NAN, |p| f(&p) as f64)))
}

/// One name per moment.
fn names(t: &TimeArr, f: impl Fn(&Parts) -> String) -> Value {
    let one = |x: &f64| Value::Str(parts(*x).map_or_else(String::new, |p| f(&p)));
    Value::Cell(t.v.map(one))
}

fn first_letters(s: &str) -> String {
    s.get(..3).unwrap_or(s).to_string()
}

/// The ISO 8601 week: weeks start on Monday and the first has the first Thursday.
fn iso_week(p: &Parts) -> i64 {
    let monday0 = (p.day + 3).rem_euclid(7);
    let thursday = p.day - monday0 + 3;
    let (y, _, _) = time::civil_from_days(thursday);
    (thursday - time::days_from_civil(y, 1, 1)) / 7 + 1
}

fn moments(name: &str, a: &[Value], nargout: usize, first: &TimeArr) -> Res {
    let t = match a.first() {
        Some(Value::Time(t)) if t.kind == Kind::Datetime => t.clone(),
        _ if matches!(name, "between") => std::sync::Arc::new(first.clone()),
        _ => return Ok(None),
    };
    let how = word(a.get(1));
    let unknown = |known: &str| -> Res {
        err(
            "Abaco:value",
            format!(
                "`{name}` does not know '{}' ({known})",
                how.as_deref().unwrap_or("")
            ),
        )
    };
    let part = |n: &str| time::part_of(&t, n).map(Value::Num).map(|v| vec![v]);
    match name {
        "year" => Ok(part("Year")),
        "hour" => Ok(part("Hour")),
        "minute" => Ok(part("Minute")),
        "second" => match how.as_deref() {
            None | Some("secondofminute") => Ok(part("Second")),
            Some("secondofday") => some(Value::Num(
                t.v.map(|&x| parts(x).map_or(f64::NAN, |p| p.ms / 1000.0)),
            )),
            _ => unknown("secondofminute, secondofday"),
        },
        "quarter" => some(each(&t, |p| (p.m + 2) / 3)),
        "month" => match how.as_deref() {
            None | Some("monthofyear") => Ok(part("Month")),
            Some("name") => some(names(&t, |p| month_name(p.m).to_string())),
            Some("shortname") => some(names(&t, |p| first_letters(month_name(p.m)))),
            _ => unknown("monthofyear, name, shortname"),
        },
        "day" => match how.as_deref() {
            None | Some("dayofmonth") => Ok(part("Day")),
            Some("dayofweek") => some(each(&t, Parts::weekday)),
            Some("iso-dayofweek") => some(each(&t, |p| (p.day + 3).rem_euclid(7) + 1)),
            Some("dayofyear") => some(each(&t, Parts::yearday)),
            Some("dayofquarter") => some(each(&t, |p| {
                p.day - time::days_from_civil(p.y, (p.m - 1) / 3 * 3 + 1, 1) + 1
            })),
            Some("name") => some(names(&t, |p| day_name(p.weekday()).to_string())),
            Some("shortname") => some(names(&t, |p| first_letters(day_name(p.weekday())))),
            _ => unknown(
                "dayofmonth, dayofweek, iso-dayofweek, dayofyear, dayofquarter, name, shortname",
            ),
        },
        "week" => match how.as_deref() {
            // weeks start on Sunday, and the first one has 1 January
            None | Some("weekofyear") => some(each(&t, |p| {
                (p.yearday() - 1 + (time::days_from_civil(p.y, 1, 1) + 4).rem_euclid(7)) / 7 + 1
            })),
            Some("weekofmonth") => some(each(&t, |p| {
                (p.d - 1 + (time::days_from_civil(p.y, p.m, 1) + 4).rem_euclid(7)) / 7 + 1
            })),
            Some("iso-weekofyear") => some(each(&t, iso_week)),
            _ => unknown("weekofyear, weekofmonth, iso-weekofyear"),
        },
        "weekday" => {
            let mut out = vec![each(&t, Parts::weekday)];
            if nargout > 1 {
                let long = how.as_deref() == Some("long");
                out.push(
                    match names(&t, |p| {
                        let n = day_name(p.weekday());
                        if long {
                            n.to_string()
                        } else {
                            first_letters(n)
                        }
                    }) {
                        Value::Cell(c) if c.d.len() == 1 => {
                            c.d.into_iter().next().unwrap_or_else(|| Value::text(""))
                        }
                        v => v,
                    },
                );
            }
            Ok(Some(out))
        }
        "isweekend" => {
            some(Value::Bool(t.v.map(|&x| {
                parts(x).is_some_and(|p| matches!(p.weekday(), 1 | 7))
            })))
        }
        "ymd" => {
            let get = |n: &str| Value::Num(time::part_of(&t, n).unwrap_or_else(Arr::empty));
            Ok(Some(vec![get("Year"), get("Month"), get("Day")]))
        }
        "timeofday" => {
            some(TimeArr::lengths(t.v.map(|&x| parts(x).map_or(f64::NAN, |p| p.ms)), "").value())
        }
        "datevec" => {
            let v = vectors(&t);
            if nargout <= 1 {
                return some(Value::Num(v));
            }
            Ok(Some((0..6).map(|j| Value::col(v.column(j))).collect()))
        }
        "datenum" | "posixtime" | "juliandate" | "yyyymmdd" if a.len() == 1 => {
            some(convert_to(&t, name)?)
        }
        "exceltime" => some(convert_to(
            &t,
            match how.as_deref() {
                None | Some("1900") => "excel",
                Some("1904") => "excel1904",
                _ => return unknown("1900, 1904"),
            },
        )?),
        "convertto" | "convertTo" => match a {
            [_, to] => some(convert_to(&t, to.as_str("what to convert to")?)?),
            _ => err(
                "Abaco:arity",
                "`convertTo` takes dates and what to convert them to",
            ),
        },
        "dateshift" => some(dateshift(&t, a)?.value()),
        "between" => some(between(a)?.value()),
        "caldiff" => {
            let n = t.v.d.len();
            if t.v.r != 1 && t.v.c != 1 {
                return err("Abaco:size", "`caldiff` takes a vector of dates");
            }
            let units = Units::read(a.get(1), name)?;
            let steps: Vec<(f64, f64, f64)> =
                t.v.d
                    .windows(2)
                    .map(|w| match w {
                        [x, y] => units.step(*x, *y),
                        _ => (f64::NAN, f64::NAN, f64::NAN),
                    })
                    .collect();
            let (r, c) = if t.v.r == 1 {
                (1, n.saturating_sub(1))
            } else {
                (n.saturating_sub(1), 1)
            };
            some(steps_of(r, c, &steps).value())
        }
        _ => Ok(None),
    }
}

/// The units a calendar difference is given in.
struct Units {
    months: i64,
    days: i64,
    time: bool,
}

impl Units {
    fn read(v: Option<&Value>, name: &str) -> Result<Units> {
        let Some(v) = v else {
            return Ok(Units {
                months: 1,
                days: 1,
                time: true,
            });
        };
        let mut u = Units {
            months: 0,
            days: 0,
            time: false,
        };
        for s in crate::table::texts(v, "a unit")? {
            let low = s.to_ascii_lowercase();
            // the smallest unit asked for decides
            let least = |old: i64, new: f64| {
                let new = new as i64;
                if old == 0 {
                    new
                } else {
                    old.min(new)
                }
            };
            match calendar_unit(&low) {
                Some((true, by)) => u.months = least(u.months, by),
                Some((false, by)) => u.days = least(u.days, by),
                None if low == "time" => u.time = true,
                None => {
                    return err(
                        "Abaco:value",
                        format!("`{name}` does not know the unit '{s}' (years, quarters, months, weeks, days, time)"),
                    )
                }
            }
        }
        Ok(u)
    }

    fn step(&self, x: f64, y: f64) -> (f64, f64, f64) {
        step_between(x, y, self.months, self.days, self.time)
    }
}

fn steps_of(r: usize, c: usize, s: &[(f64, f64, f64)]) -> TimeArr {
    let arr = |f: fn(&(f64, f64, f64)) -> f64| Arr {
        r,
        c,
        d: s.iter().map(f).collect(),
    };
    TimeArr::steps(arr(|x| x.0), arr(|x| x.1), arr(|x| x.2))
}

/// `between(t1, t2, units)`: the calendar step that leads from one to the other.
fn between(a: &[Value]) -> Result<TimeArr> {
    arity(a, 2, 3, "between")?;
    let units = Units::read(a.get(2), "between")?;
    let read = |v: &Value| match time::as_kind(Kind::Datetime, v)? {
        Some(t) => Ok(Value::Num(t.v)),
        None => err(
            "Abaco:type",
            format!("`between` takes dates, not {}", v.describe()),
        ),
    };
    let ends = a.iter().take(2).map(read).collect::<Result<Vec<_>>>()?;
    let (r, c, all) = same_shape(&ends, "between")?;
    let at = |i: usize, k: usize| {
        all.get(i)
            .and_then(|x| x.d.get(k))
            .copied()
            .unwrap_or(f64::NAN)
    };
    let steps: Vec<_> = (0..r * c).map(|k| units.step(at(0, k), at(1, k))).collect();
    Ok(steps_of(r, c, &steps))
}

/// How many units away `dateshift` looks.
enum Rule {
    By(f64),
    Nearest,
}

fn rule(v: Option<&Value>, usual: f64) -> Result<Rule> {
    Ok(match v {
        None => Rule::By(usual),
        Some(Value::Str(s)) => match s.to_ascii_lowercase().as_str() {
            "current" => Rule::By(0.0),
            "next" => Rule::By(1.0),
            "previous" => Rule::By(-1.0),
            "nearest" => Rule::Nearest,
            _ => {
                return err(
                    "Abaco:value",
                    format!("`dateshift`: the rule is current, next, previous, nearest or a whole number, not '{s}'"),
                )
            }
        },
        Some(v) => {
            let n = v.scalar_f64("the rule of `dateshift`")?;
            if n.fract() != 0.0 || n.abs() > 1e8 {
                return err("Abaco:domain", "`dateshift` moves by whole units");
            }
            Rule::By(n)
        }
    })
}

/// The start of the unit `n` units after the one `x` is in.
fn unit_start(x: f64, unit: &str, n: f64) -> Option<f64> {
    let p = parts(x)?;
    let start = |m: i64| {
        let first = time::days_from_civil(m.div_euclid(12), m.rem_euclid(12) + 1, 1);
        add_months(first as f64 * DAY, 0.0)
    };
    let month = p.y * 12 + p.m - 1;
    let k = n as i64;
    let day = p.day as f64 * DAY;
    let floor = |by: f64| day + (p.ms / by).floor() * by + n * by;
    Some(match unit {
        "year" => start((p.y + k) * 12),
        "quarter" => start((month.div_euclid(3) + k) * 3),
        "month" => start(month + k),
        "week" => (p.day - p.weekday() + 1 + 7 * k) as f64 * DAY,
        "day" => day + n * DAY,
        "hour" => floor(unit_ms('h')),
        "minute" => floor(unit_ms('m')),
        "second" => floor(1000.0),
        _ => return None,
    })
}

/// `dateshift(t, 'start' | 'end', unit, rule)` and `dateshift(t, 'dayofweek', day, rule)`.
fn dateshift(t: &TimeArr, a: &[Value]) -> Result<TimeArr> {
    arity(a, 3, 4, "dateshift")?;
    let how = word(a.get(1)).unwrap_or_default();
    let moved = match how.as_str() {
        "start" | "end" => {
            let unit = word(a.get(2)).unwrap_or_default();
            let unit = unit.strip_suffix('s').unwrap_or(&unit);
            if unit_start(0.0, unit, 0.0).is_none() {
                return err(
                    "Abaco:value",
                    format!("`dateshift` does not know the unit '{unit}' (year, quarter, month, week, day, hour, minute, second)"),
                );
            }
            // the end of a month is its last day; the end of a day is the next midnight
            let back = if how == "end" && matches!(unit, "year" | "quarter" | "month" | "week") {
                DAY
            } else {
                0.0
            };
            let after = if how == "end" { 1.0 } else { 0.0 };
            let place = |x: f64, n: f64| unit_start(x, unit, n + after).map(|s| s - back);
            let rule = rule(a.get(3), 0.0)?;
            t.v.map(|&x| {
                match rule {
                    Rule::By(n) => place(x, n),
                    Rule::Nearest => nearest(x, [-1.0, 0.0, 1.0].map(|n| place(x, n))),
                }
                .unwrap_or(x)
            })
        }
        "dayofweek" => {
            let days: Vec<i64> = match a.get(2) {
                Some(Value::Str(s)) => match s.to_ascii_lowercase().as_str() {
                    "weekday" => vec![2, 3, 4, 5, 6],
                    "weekend" => vec![1, 7],
                    s => match find_name(&DAYS, s) {
                        Some(d) => vec![d],
                        None => {
                            return err("Abaco:value", format!("`dateshift`: '{s}' is not a day of the week"))
                        }
                    },
                },
                Some(v) => {
                    let d = v.scalar_f64("the day of the week")?;
                    if !(1.0..=7.0).contains(&d) || d.fract() != 0.0 {
                        return err(
                            "Abaco:domain",
                            "`dateshift`: the day of the week goes from 1 (Sunday) to 7",
                        );
                    }
                    vec![d as i64]
                }
                None => Vec::new(),
            };
            let rule = rule(a.get(3), 1.0)?;
            // the nth day of that name from `x` on (or back), `x` itself being the first
            let find = |x: f64, n: f64| -> Option<f64> {
                let p = parts(x)?;
                let fits = |k: i64| days.contains(&((p.day + k + 4).rem_euclid(7) + 1));
                if n == 0.0 {
                    let start = 1 - p.weekday();
                    return (start..start + 7).find(|&k| fits(k)).map(|k| x + k as f64 * DAY);
                }
                let step = if n > 0.0 { 1 } else { -1 };
                let in_week = days.len() as f64;
                let weeks = ((n.abs() - 1.0) / in_week).floor();
                let mut left = n.abs() - 1.0 - weeks * in_week;
                let mut k = 0;
                loop {
                    if fits(k) {
                        if left == 0.0 {
                            break;
                        }
                        left -= 1.0;
                    }
                    k += step;
                }
                Some(x + (k as f64 + weeks * 7.0 * step as f64) * DAY)
            };
            t.v.map(|&x| {
                match rule {
                    Rule::By(n) => find(x, n),
                    Rule::Nearest => nearest(x, [find(x, -1.0), find(x, 1.0), None]),
                }
                .unwrap_or(x)
            })
        }
        _ => {
            return err(
                "Abaco:value",
                format!("`dateshift` moves to the 'start' or 'end' of a unit, or to a 'dayofweek', not to '{how}'"),
            )
        }
    };
    TimeArr::moments(moved, &t.format)
}

/// The place closest to `x`; the later one of two at the same distance.
fn nearest(x: f64, places: [Option<f64>; 3]) -> Option<f64> {
    places
        .into_iter()
        .flatten()
        .fold(None, |best: Option<f64>, p| match best {
            Some(b) if (b - x).abs() < (p - x).abs() => Some(b),
            _ => Some(p),
        })
}

// ---------- functions of time ----------

/// `interp1(t, v, tq)` and `trapz(t, y)` with times on either axis.
fn interpolate(i: &mut Interp, name: &str, a: &[Value]) -> Res {
    if name != "interp1" {
        return Ok(None);
    }
    let [x, v, q, rest @ ..] = a else {
        return err(
            "Abaco:arity",
            "`interp1` with times takes x, v and the points to look up",
        );
    };
    let mut args = Vec::with_capacity(a.len());
    let from = match (x, q) {
        (Value::Time(x), q) => {
            let from = origin(x);
            let Some(q) = time::as_kind(x.kind, q)? else {
                return err(
                    "Abaco:type",
                    format!(
                        "`interp1` looks up a {}, not {}",
                        x.kind.name(),
                        q.describe()
                    ),
                );
            };
            args.push(Value::Num(x.v.map(|x| x - from)));
            Some((q, from))
        }
        _ => {
            args.push(x.clone());
            None
        }
    };
    let out = match v {
        Value::Time(t) => {
            args.push(Value::Num(t.v.map(|x| x - origin(t))));
            Some(t)
        }
        v => {
            args.push(v.clone());
            None
        }
    };
    args.push(match from {
        Some((q, from)) => Value::Num(q.v.map(|x| x - from)),
        None => q.clone(),
    });
    args.extend(rest.iter().cloned());
    let got = run(i, name, args, 1)?;
    match (got.first(), out) {
        (Some(v), Some(t)) => some(wrap(
            t.kind,
            v.to_real()?.map(|x| x + origin(t)),
            &t.format,
        )?),
        (Some(v), None) => some(v.clone()),
        _ => Ok(None),
    }
}

/// A function of dates given something else: text is read as dates.
fn on_dates(i: &mut Interp, name: &str, a: &[Value], nargout: usize) -> Out {
    if a.iter().any(time::is_time) {
        // `call` saw these arguments and had no answer
        return err(
            "Abaco:type",
            format!(
                "`{name}` cannot take {}",
                a.iter().map(Value::describe).collect::<Vec<_>>().join(", ")
            ),
        );
    }
    let mut args = a.to_vec();
    match args.first_mut() {
        Some(v @ (Value::Str(_) | Value::Cell(_))) => {
            *v = time::from_text(Kind::Datetime, v, None)?.value();
            run(i, name, args, nargout)
        }
        Some(v) => err(
            "Abaco:type",
            format!(
                "`{name}` takes dates, not {}; make them with datetime",
                v.describe()
            ),
        ),
        None => err("Abaco:arity", format!("`{name}` needs dates")),
    }
}

macro_rules! on_dates {
    ($($name:literal),*) => {
        &[$(($name, |i, a, n| on_dates(i, $name, a, n))),*]
    };
}

/// Functions that only dates have.
pub const OF_DATES: &[(&str, Bf)] = on_dates![
    "year",
    "quarter",
    "month",
    "week",
    "day",
    "hour",
    "minute",
    "second",
    "ymd",
    "hms",
    "timeofday",
    "isweekend",
    "isnat",
    "dateshift",
    "between",
    "caldiff",
    "isbetween",
    "posixtime",
    "exceltime",
    "yyyymmdd",
    "convertTo"
];

/// The functions of this module.
pub const TABLE: &[(&str, Bf)] = &[
    ("datetime", f_datetime),
    ("duration", f_duration),
    ("calendarDuration", f_calendar_duration),
    ("years", f_years),
    ("days", f_days),
    ("hours", f_hours),
    ("minutes", f_minutes),
    ("seconds", f_seconds),
    ("milliseconds", f_milliseconds),
    ("calyears", f_calyears),
    ("calquarters", f_calquarters),
    ("calmonths", f_calmonths),
    ("calweeks", f_calweeks),
    ("caldays", f_caldays),
    ("NaT", f_nat),
    ("isdatetime", f_isdatetime),
    ("isduration", f_isduration),
    ("iscalendarduration", f_iscalendarduration),
];
