// SPDX-License-Identifier: MIT OR Apache-2.0
//! Plotting commands. They record what was asked for in `Interp::figures` and announce a
//! change with [`Event::Figure`]; the host draws it.

use std::sync::Arc;

use super::{arity, is_flag, num, one, real_arg, str_arg, Bf, Out};
use crate::error::{err, Result};
use crate::interp::{Event, Interp};
use crate::plot::{Axes, Figure, Kind, Series, Surface, TimeAxis};
use crate::time::{Kind as Of, TimeArr, DAY};
use crate::value::{Arr, Value};

/// Most series one command may add (a matrix of columns plots one series per column).
const MAX_SERIES: usize = 2_000;
/// Most cells in a subplot grid.
const MAX_CELLS: usize = 64;

fn changed(i: &mut Interp) {
    let n = i.figures.current;
    i.emit(Event::Figure(n));
}

/// Property names accepted (and mostly ignored) after the data of a plot command.
fn is_property(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "displayname"
            | "linewidth"
            | "color"
            | "marker"
            | "linestyle"
            | "markersize"
            | "markerfacecolor"
            | "markeredgecolor"
            | "facecolor"
            | "edgecolor"
            | "facealpha"
            | "filled"
    )
}

/// The `x` and `y` pieces for each series of one `(x, y)` pair; matrices plot by column.
fn split_series(
    x: Option<&Arr<f64>>,
    y: &Arr<f64>,
    name: &str,
) -> Result<Vec<(Vec<f64>, Vec<f64>)>> {
    let cols: Vec<Vec<f64>> = if y.is_vector() || y.is_empty() {
        vec![y.d.clone().into_vec()]
    } else {
        (0..y.c).map(|j| y.column(j)).collect()
    };
    if cols.len() > MAX_SERIES {
        return err(
            "Abaco:limit",
            format!(
                "`{name}`: {} series is more than the limit of {MAX_SERIES}",
                cols.len()
            ),
        );
    }
    let mut out = Vec::with_capacity(cols.len());
    for (j, ycol) in cols.into_iter().enumerate() {
        let xs: Vec<f64> = match x {
            None => (1..=ycol.len()).map(|k| k as f64).collect(),
            Some(x) if x.is_vector() || x.is_empty() => x.d.clone().into_vec(),
            Some(x) if x.r == y.r && x.c == y.c => x.column(j),
            Some(x) => x.d.clone().into_vec(),
        };
        if xs.len() != ycol.len() {
            return err(
                "Abaco:size",
                format!(
                    "`{name}`: x has {} values but y has {}; they must match",
                    xs.len(),
                    ycol.len()
                ),
            );
        }
        out.push((xs, ycol));
    }
    Ok(out)
}

struct Parsed {
    series: Vec<Series>,
    x: Option<TimeAxis>,
    y: Option<TimeAxis>,
}

/// The day 1 January 1970 as a serial date number.
const EPOCH: f64 = 719_529.0;

/// The values of one argument as they go on an axis, and what they stand for.
fn coordinates(v: &Value, name: &str) -> Result<(Arr<f64>, Option<TimeAxis>)> {
    let Value::Time(t) = v else {
        return Ok((v.to_real()?, None));
    };
    if t.kind == Of::Calendar {
        return err(
            "Abaco:type",
            format!("`{name}`: a calendar duration has no fixed length to draw"),
        );
    }
    let axis = TimeAxis {
        kind: t.kind,
        format: t.format.clone(),
        serial: false,
    };
    Ok((t.v.clone(), Some(axis)))
}

fn same_scale(a: Option<&TimeAxis>, b: Option<&TimeAxis>) -> bool {
    a.map(|t| t.kind) == b.map(|t| t.kind)
}

fn scale_name(t: Option<&TimeAxis>) -> &'static str {
    match t.map(|t| t.kind) {
        None => "numbers",
        Some(Of::Datetime) => "dates",
        Some(_) => "durations",
    }
}

fn mixed<T>(name: &str, had: Option<&TimeAxis>, new: Option<&TimeAxis>) -> Result<T> {
    err(
        "Abaco:type",
        format!(
            "`{name}`: this axis holds {}, so {} cannot go on it",
            scale_name(had),
            scale_name(new)
        ),
    )
}

/// Reads `plot(x1, y1, spec1, x2, y2, ..., 'Prop', value)` style arguments.
fn parse_xy(args: &[Value], kind: Kind, name: &str) -> Result<Parsed> {
    let mut series = Vec::new();
    let mut label = String::new();
    let mut k = 0;
    let mut pending: Vec<(Vec<f64>, Vec<f64>, String)> = Vec::new();
    let mut scales: Option<[Option<TimeAxis>; 2]> = None;
    let mut agree = |x: Option<TimeAxis>, y: Option<TimeAxis>| -> Result<()> {
        let [had_x, had_y] = scales.get_or_insert_with(|| [x.clone(), y.clone()]);
        if !same_scale(had_x.as_ref(), x.as_ref()) {
            return mixed(name, had_x.as_ref(), x.as_ref());
        }
        if !same_scale(had_y.as_ref(), y.as_ref()) {
            return mixed(name, had_y.as_ref(), y.as_ref());
        }
        Ok(())
    };
    while k < args.len() {
        match &args[k] {
            Value::Str(s) if is_property(s) && k + 1 < args.len() => {
                if s.eq_ignore_ascii_case("displayname") {
                    if let Value::Str(l) = &args[k + 1] {
                        label = l.clone();
                    }
                }
                k += 2;
            }
            Value::Str(s) => {
                return err(
                    "Abaco:argument",
                    format!("`{name}`: unexpected text `{s}`; a line style such as 'r--o' must follow the data it styles"),
                );
            }
            Value::Cplx(z) if !matches!(args.get(k + 1), Some(v) if !matches!(v, Value::Str(_))) => {
                let re: Vec<f64> = z.d.iter().map(|c| c.re).collect();
                let im: Vec<f64> = z.d.iter().map(|c| c.im).collect();
                let spec = spec_at(args, k + 1);
                k += 1 + usize::from(!spec.is_empty());
                agree(None, None)?;
                pending.push((re, im, spec));
            }
            first => {
                let (a, a_is) = coordinates(first, name)?;
                let second = args.get(k + 1).filter(|v| !matches!(v, Value::Str(_)));
                match second {
                    Some(v) => {
                        let (b, b_is) = coordinates(v, name)?;
                        agree(a_is, b_is)?;
                        let spec = spec_at(args, k + 2);
                        for (xs, ys) in split_series(Some(&a), &b, name)? {
                            pending.push((xs, ys, spec.clone()));
                        }
                        k += 2 + usize::from(!spec.is_empty());
                    }
                    None => {
                        agree(None, a_is)?;
                        let spec = spec_at(args, k + 1);
                        for (xs, ys) in split_series(None, &a, name)? {
                            pending.push((xs, ys, spec.clone()));
                        }
                        k += 1 + usize::from(!spec.is_empty());
                    }
                }
            }
        }
        if pending.len() > MAX_SERIES {
            return err(
                "Abaco:limit",
                format!("`{name}`: more than {MAX_SERIES} series in one call"),
            );
        }
    }
    if pending.is_empty() {
        return err("Abaco:arity", format!("`{name}` needs data to draw"));
    }
    for (x, y, spec) in pending {
        series.push(Series {
            kind,
            x,
            y,
            z: Vec::new(),
            spec,
            label: String::new(),
        });
    }
    if !label.is_empty() {
        if let Some(last) = series.last_mut() {
            last.label = label;
        }
    }
    let [x, y] = scales.unwrap_or_default();
    if y.is_some() && matches!(kind, Kind::Bar | Kind::Stem) {
        return err(
            "Abaco:type",
            format!(
                "`{name}`: the heights are {}; they must be numbers",
                scale_name(y.as_ref())
            ),
        );
    }
    Ok(Parsed { series, x, y })
}

/// The line-spec text at `args[k]`, when it is one (not a property name).
fn spec_at(args: &[Value], k: usize) -> String {
    match args.get(k) {
        Some(Value::Str(s)) if !is_property(s) => s.clone(),
        _ => String::new(),
    }
}

/// The axes commands draw into, cleared first unless `hold on`.
fn target(i: &mut Interp) -> &mut Axes {
    let fig = i.figures.cur();
    let hold = fig.hold;
    let ax = fig.ax();
    if !hold {
        *ax = Axes::default();
    }
    ax
}

fn draw_series(i: &mut Interp, mut parsed: Parsed, xlog: bool, ylog: bool, name: &str) -> Out {
    let ax = target(i);
    if (xlog || ax.xlog) && parsed.x.is_some() || (ylog || ax.ylog) && parsed.y.is_some() {
        return err(
            "Abaco:type",
            format!("`{name}`: times cannot go on a logarithmic axis"),
        );
    }
    if ax.series.is_empty() && ax.surfaces.is_empty() {
        ax.xtime = parsed.x;
        ax.ytime = parsed.y;
    } else {
        // what `datetick` turned into dates goes on taking serial numbers
        for (axis, new, horizontal) in [(&ax.xtime, &parsed.x, true), (&ax.ytime, &parsed.y, false)]
        {
            if new.is_none() && axis.as_ref().is_some_and(|t| t.serial) {
                for s in &mut parsed.series {
                    for v in if horizontal { &mut s.x } else { &mut s.y } {
                        *v = (*v - EPOCH) * DAY;
                    }
                }
            } else if !same_scale(axis.as_ref(), new.as_ref()) {
                return mixed(name, axis.as_ref(), new.as_ref());
            }
        }
    }
    ax.series.extend(parsed.series);
    ax.xlog |= xlog;
    ax.ylog |= ylog;
    changed(i);
    Ok(vec![])
}

fn plot_kind(i: &mut Interp, a: &[Value], kind: Kind, name: &str, xlog: bool, ylog: bool) -> Out {
    let parsed = parse_xy(a, kind, name)?;
    draw_series(i, parsed, xlog, ylog, name)
}

fn f_plot(i: &mut Interp, a: &[Value], _: usize) -> Out {
    plot_kind(i, a, Kind::Line, "plot", false, false)
}

fn f_semilogx(i: &mut Interp, a: &[Value], _: usize) -> Out {
    plot_kind(i, a, Kind::Line, "semilogx", true, false)
}

fn f_semilogy(i: &mut Interp, a: &[Value], _: usize) -> Out {
    plot_kind(i, a, Kind::Line, "semilogy", false, true)
}

fn f_loglog(i: &mut Interp, a: &[Value], _: usize) -> Out {
    plot_kind(i, a, Kind::Line, "loglog", true, true)
}

fn f_scatter(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, usize::MAX, "scatter")?;
    // scatter(x, y, size, color): size and colour are accepted and ignored.
    let data: Vec<Value> = a.iter().take(2).cloned().collect();
    let spec = a.iter().skip(2).find_map(|v| match v {
        Value::Str(s) if !is_property(s) && s != "filled" => Some(Value::text(s.clone())),
        _ => None,
    });
    let mut args = data;
    args.extend(spec);
    plot_kind(i, &args, Kind::Scatter, "scatter", false, false)
}

fn f_stem(i: &mut Interp, a: &[Value], _: usize) -> Out {
    plot_kind(i, a, Kind::Stem, "stem", false, false)
}

fn f_stairs(i: &mut Interp, a: &[Value], _: usize) -> Out {
    plot_kind(i, a, Kind::Stairs, "stairs", false, false)
}

fn f_bar(i: &mut Interp, a: &[Value], _: usize) -> Out {
    plot_kind(i, a, Kind::Bar, "bar", false, false)
}

fn f_plot3(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "plot3")?;
    let x = real_arg(a, 0, "plot3")?;
    let y = real_arg(a, 1, "plot3")?;
    let z = real_arg(a, 2, "plot3")?;
    if x.len() != y.len() || x.len() != z.len() {
        return err(
            "Abaco:size",
            format!(
                "`plot3`: x, y and z must have the same number of values, got {}, {} and {}",
                x.len(),
                y.len(),
                z.len()
            ),
        );
    }
    let spec = super::str_arg(a, 3, "plot3")
        .map(String::from)
        .unwrap_or_default();
    let ax = target(i);
    ax.series.push(Series {
        kind: Kind::Line3,
        x: x.d.into_vec(),
        y: y.d.into_vec(),
        z: z.d.into_vec(),
        spec,
        label: String::new(),
    });
    changed(i);
    Ok(vec![])
}

/// `plotearth([unit])`: draws the Earth as a wireframe of parallels (every 30°, from −60° to 60°,
/// with the equator) and meridians (every 30°) in the current 3-D axes, using the WGS 84 equatorial
/// radius. `unit` is `'km'` (the default) or `'m'`. It adds to the axes as `hold on` does, so an
/// orbit drawn after it appears around the globe.
fn f_plotearth(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 0, 1, "plotearth")?;
    let scale = match a.first() {
        None => 1.0e-3,
        Some(_) if is_flag(a, 0, "km") => 1.0e-3,
        Some(_) if is_flag(a, 0, "m") => 1.0,
        Some(_) => return err("Abaco:argument", "`plotearth`: the unit is 'km' or 'm'"),
    };
    let radius = 6_378_137.0 * scale;
    let steps = 90;
    let at = |lat: f64, lon: f64| {
        [
            radius * lat.cos() * lon.cos(),
            radius * lat.cos() * lon.sin(),
            radius * lat.sin(),
        ]
    };
    let gap = [f64::NAN; 3];
    let mut pts: Vec<[f64; 3]> = Vec::new();
    for lat_deg in (-60..=60).step_by(30) {
        for k in 0..=steps {
            pts.push(at(
                f64::from(lat_deg).to_radians(),
                std::f64::consts::TAU * f64::from(k) / f64::from(steps),
            ));
        }
        pts.push(gap);
    }
    for lon_deg in (0..180).step_by(30) {
        // A whole great circle through both poles.
        let lon0 = f64::from(lon_deg).to_radians();
        for k in 0..=steps {
            let t = std::f64::consts::TAU * f64::from(k) / f64::from(steps);
            pts.push(if t <= std::f64::consts::PI {
                at(std::f64::consts::FRAC_PI_2 - t, lon0)
            } else {
                at(t - 1.5 * std::f64::consts::PI, lon0 + std::f64::consts::PI)
            });
        }
        pts.push(gap);
    }
    let x: Vec<f64> = pts.iter().map(|p| p[0]).collect();
    let y: Vec<f64> = pts.iter().map(|p| p[1]).collect();
    let z: Vec<f64> = pts.iter().map(|p| p[2]).collect();
    let ax = target(i);
    ax.series.push(Series {
        kind: Kind::Line3,
        x,
        y,
        z,
        spec: "k".into(),
        label: String::new(),
    });
    changed(i);
    Ok(vec![])
}

fn f_hist(i: &mut Interp, a: &[Value], nargout: usize) -> Out {
    arity(a, 1, 2, "hist")?;
    let data: Vec<f64> = real_arg(a, 0, "hist")?
        .d
        .into_iter()
        .filter(|x| x.is_finite())
        .collect();
    let centers: Vec<f64> = match a.get(1) {
        Some(v) => {
            let b = v.to_real()?;
            if b.is_scalar() {
                bin_centers(&data, count_arg(b.d[0])?)
            } else {
                b.d.into_vec()
            }
        }
        None => bin_centers(&data, 10),
    };
    let counts = bin_counts(&data, &centers);
    if nargout > 0 {
        return Ok(vec![Value::row(counts), Value::row(centers)]);
    }
    let ax = target(i);
    ax.series.push(Series {
        kind: Kind::Hist,
        x: centers,
        y: counts,
        z: Vec::new(),
        spec: String::new(),
        label: String::new(),
    });
    changed(i);
    Ok(vec![])
}

fn count_arg(x: f64) -> Result<usize> {
    if !x.is_finite() || !(1.0..=100_000.0).contains(&x) || x.fract() != 0.0 {
        return err(
            "Abaco:value",
            format!("the number of bins must be a whole number from 1 to 100000, got {x}"),
        );
    }
    Ok(x as usize)
}

fn bin_centers(data: &[f64], n: usize) -> Vec<f64> {
    let (lo, hi) = data
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), &x| {
            (l.min(x), h.max(x))
        });
    if !lo.is_finite() {
        return (0..n).map(|k| k as f64 + 0.5).collect();
    }
    let (lo, hi) = if hi > lo {
        (lo, hi)
    } else {
        (lo - 0.5, hi + 0.5)
    };
    let w = (hi - lo) / n as f64;
    (0..n).map(|k| lo + (k as f64 + 0.5) * w).collect()
}

/// Counts values into the bins whose midpoints are `centers` (the same rule MATLAB's
/// `hist` uses: a value belongs to the nearest centre, ties go up).
fn bin_counts(data: &[f64], centers: &[f64]) -> Vec<f64> {
    let mut counts = vec![0.0; centers.len()];
    if centers.is_empty() {
        return counts;
    }
    let edges: Vec<f64> = centers.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
    for &x in data {
        let k = edges.partition_point(|&e| e <= x);
        if let Some(c) = counts.get_mut(k) {
            *c += 1.0;
        }
    }
    counts
}

// ---------- surfaces ----------

fn grid_axis(v: &Arr<f64>, along_rows: bool, n: usize, name: &str) -> Result<Vec<f64>> {
    let xs = if v.is_vector() {
        v.d.clone()
    } else if along_rows {
        v.row_vec(0).into()
    } else {
        v.column(0).into()
    };
    if xs.len() != n {
        return err("Abaco:size", format!("`{name}`: the grid coordinates have {} values but the data has {n} in that direction", xs.len()));
    }
    Ok(xs.into_vec())
}

/// Full vertex coordinates when `v` is a matrix as large as `z`: a parametric surface.
fn full_grid(v: &Arr<f64>, z: &Arr<f64>) -> Option<Vec<f64>> {
    if v.r == z.r && v.c == z.c && z.r > 1 && z.c > 1 {
        let mut out = Vec::with_capacity(v.d.len());
        for r in 0..v.r {
            out.extend(v.row_vec(r));
        }
        Some(out)
    } else {
        None
    }
}

fn surface(i: &mut Interp, a: &[Value], flat: bool, name: &str) -> Out {
    arity(a, 1, 4, name)?;
    let nums: Vec<&Value> = a.iter().filter(|v| !matches!(v, Value::Str(_))).collect();
    let (x, y, z, xg, yg) = match nums.as_slice() {
        [z] => {
            let z = z.to_real()?;
            (
                (1..=z.c).map(|k| k as f64).collect::<Vec<_>>(),
                (1..=z.r).map(|k| k as f64).collect::<Vec<_>>(),
                z,
                Vec::new(),
                Vec::new(),
            )
        }
        [x, y, z, ..] => {
            let (x, y, z) = (x.to_real()?, y.to_real()?, z.to_real()?);
            // `surf(X, Y, Z)` with X and Y as full matrices is a parametric surface (a sphere, a
            // torus, a ground track): each vertex has its own x and y. Heat maps and contours
            // stay on a rectilinear grid, as in MATLAB.
            let parametric = if flat || x.is_vector() || y.is_vector() {
                None
            } else {
                full_grid(&x, &z).zip(full_grid(&y, &z))
            };
            match parametric {
                Some((xg, yg)) => (
                    (1..=z.c).map(|k| k as f64).collect(),
                    (1..=z.r).map(|k| k as f64).collect(),
                    z,
                    xg,
                    yg,
                ),
                None => (
                    grid_axis(&x, true, z.c, name)?,
                    grid_axis(&y, false, z.r, name)?,
                    z,
                    Vec::new(),
                    Vec::new(),
                ),
            }
        }
        _ => return err("Abaco:arity", format!("`{name}` takes Z, or X, Y and Z")),
    };
    if z.r < 2 || z.c < 2 {
        return err(
            "Abaco:size",
            format!(
                "`{name}` needs a matrix of at least 2 by 2, got {}x{}",
                z.r, z.c
            ),
        );
    }
    let mut zr = Vec::with_capacity(z.d.len());
    for r in 0..z.r {
        zr.extend(z.row_vec(r));
    }
    let ax = target(i);
    ax.surfaces.push(Surface {
        x,
        y,
        z: zr,
        flat,
        xg,
        yg,
    });
    changed(i);
    Ok(vec![])
}

fn f_surf(i: &mut Interp, a: &[Value], _: usize) -> Out {
    surface(i, a, false, "surf")
}

fn f_mesh(i: &mut Interp, a: &[Value], _: usize) -> Out {
    surface(i, a, false, "mesh")
}

fn f_contour(i: &mut Interp, a: &[Value], _: usize) -> Out {
    surface(i, a, true, "contour")
}

fn f_imagesc(i: &mut Interp, a: &[Value], _: usize) -> Out {
    surface(i, a, true, "imagesc")
}

fn f_fplot(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 3, "fplot")?;
    let (lo, hi) = match a.get(1) {
        Some(v) => {
            let r = v.to_real()?;
            match r.d.as_slice() {
                [lo, hi] if lo.is_finite() && hi.is_finite() && lo < hi => (*lo, *hi),
                _ => return err("Abaco:value", "`fplot` needs an interval [a b] with a < b"),
            }
        }
        None => (-5.0, 5.0),
    };
    let n = 400usize;
    let xs: Vec<f64> = (0..n)
        .map(|k| lo + (hi - lo) * k as f64 / (n - 1) as f64)
        .collect();
    let ys = eval_function(i, &a[0], &xs)?;
    let ax = target(i);
    ax.series.push(Series {
        kind: Kind::Line,
        x: xs,
        y: ys,
        z: Vec::new(),
        spec: String::new(),
        label: String::new(),
    });
    changed(i);
    Ok(vec![])
}

fn eval_function(i: &mut Interp, f: &Value, xs: &[f64]) -> Result<Vec<f64>> {
    let call = |i: &mut Interp, args: Vec<Value>| -> Result<Value> {
        match f {
            Value::Str(name) => i
                .call_function(name, args, 1)?
                .into_iter()
                .next()
                .ok_or_else(|| {
                    crate::error::Error::new("Abaco:function", "the function returned nothing")
                }),
            other => i.call1(other, args),
        }
    };
    // Try the whole vector at once, which is fast for vectorised functions.
    if let Ok(v) = call(i, vec![Value::row(xs.to_vec())]) {
        if let Ok(r) = v.to_real() {
            if r.len() == xs.len() {
                return Ok(r.d.into_vec());
            }
        }
    }
    let mut out = Vec::with_capacity(xs.len());
    for &x in xs {
        i.charge(1)?;
        let v = call(i, vec![Value::num(x)])?;
        out.push(v.scalar_f64("the value of the plotted function")?);
    }
    Ok(out)
}

// ---------- labels, limits and layout ----------

fn text_command(i: &mut Interp, a: &[Value], name: &str, set: fn(&mut Axes, String)) -> Out {
    arity(a, 1, usize::MAX, name)?;
    let text = match &a[0] {
        Value::Str(s) => s.clone(),
        Value::Num(_) => super::text::sprintf("%g", &a[..1])?,
        Value::Cell(c) => {
            c.d.iter()
                .filter_map(|v| {
                    if let Value::Str(s) = v {
                        Some(s.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        other => {
            return err(
                "Abaco:type",
                format!("`{name}` needs text, got {}", other.describe()),
            )
        }
    };
    set(i.figures.cur().ax(), text);
    changed(i);
    Ok(vec![])
}

fn f_title(i: &mut Interp, a: &[Value], _: usize) -> Out {
    text_command(i, a, "title", |ax, s| ax.title = s)
}

fn f_xlabel(i: &mut Interp, a: &[Value], _: usize) -> Out {
    text_command(i, a, "xlabel", |ax, s| ax.xlabel = s)
}

fn f_ylabel(i: &mut Interp, a: &[Value], _: usize) -> Out {
    text_command(i, a, "ylabel", |ax, s| ax.ylabel = s)
}

fn f_zlabel(i: &mut Interp, a: &[Value], _: usize) -> Out {
    text_command(i, a, "zlabel", |ax, s| ax.zlabel = s)
}

fn f_legend(i: &mut Interp, a: &[Value], _: usize) -> Out {
    let labels: Vec<String> = match a {
        [Value::Cell(c)] => {
            c.d.iter()
                .filter_map(|v| {
                    if let Value::Str(s) = v {
                        Some(s.clone())
                    } else {
                        None
                    }
                })
                .collect()
        }
        _ => a
            .iter()
            .filter_map(|v| {
                if let Value::Str(s) = v {
                    Some(s.clone())
                } else {
                    None
                }
            })
            .collect(),
    };
    let ax = i.figures.cur().ax();
    if is_flag(a, 0, "off") || is_flag(a, 0, "hide") {
        ax.legend = false;
    } else {
        ax.legend = true;
        let labels: Vec<String> = labels
            .into_iter()
            .filter(|l| {
                !matches!(l.as_str(), "on" | "show" | "Location" | "location")
                    && !l.ends_with("outside")
                    && !is_location(l)
            })
            .collect();
        for (s, l) in ax.series.iter_mut().zip(labels) {
            s.label = l;
        }
    }
    changed(i);
    Ok(vec![])
}

fn is_location(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "north"
            | "south"
            | "east"
            | "west"
            | "northeast"
            | "northwest"
            | "southeast"
            | "southwest"
            | "best"
            | "bestoutside"
    )
}

fn toggle(args: &[Value], current: bool, name: &str) -> Result<bool> {
    match args.first() {
        None => Ok(!current),
        Some(Value::Str(s)) if s.eq_ignore_ascii_case("on") => Ok(true),
        Some(Value::Str(s)) if s.eq_ignore_ascii_case("off") => Ok(false),
        Some(other) => err(
            "Abaco:argument",
            format!("`{name}` takes `on` or `off`, got {}", other.describe()),
        ),
    }
}

fn f_grid(i: &mut Interp, a: &[Value], _: usize) -> Out {
    let ax = i.figures.cur().ax();
    ax.grid = toggle(a, ax.grid, "grid")?;
    changed(i);
    Ok(vec![])
}

fn f_hold(i: &mut Interp, a: &[Value], _: usize) -> Out {
    let fig = i.figures.cur();
    fig.hold = toggle(a, fig.hold, "hold")?;
    Ok(vec![])
}

fn limits_arg(v: &Value, on: Option<&TimeAxis>, name: &str) -> Result<Option<(f64, f64)>> {
    if let Value::Str(s) = v {
        if matches!(s.as_str(), "auto" | "tight") {
            return Ok(None);
        }
        return err(
            "Abaco:argument",
            format!("`{name}` takes [min max] or `auto`, got `{s}`"),
        );
    }
    let (mut r, is) = coordinates(v, name)?;
    if is.is_none() && on.is_some_and(|t| t.serial) {
        r = r.map(|v| (v - EPOCH) * DAY);
    } else if !same_scale(on, is.as_ref()) {
        return mixed(name, on, is.as_ref());
    }
    match r.d.as_slice() {
        [lo, hi] if lo < hi && !lo.is_nan() && !hi.is_nan() => Ok(Some((*lo, *hi))),
        _ => err(
            "Abaco:value",
            format!("`{name}` needs two values with min < max"),
        ),
    }
}

fn data_range(ax: &Axes, horizontal: bool) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for s in &ax.series {
        for &v in if horizontal { &s.x } else { &s.y } {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    if lo.is_finite() {
        (lo, hi)
    } else {
        (0.0, 1.0)
    }
}

fn lim_command(i: &mut Interp, a: &[Value], nargout: usize, horizontal: bool, name: &str) -> Out {
    arity(a, 0, 1, name)?;
    let ax = i.figures.cur().ax();
    if let Some(v) = a.first() {
        let on = if horizontal { &ax.xtime } else { &ax.ytime };
        let l = limits_arg(v, on.as_ref(), name)?;
        if horizontal {
            ax.xlim = l;
        } else {
            ax.ylim = l;
        }
        changed(i);
        return Ok(vec![]);
    }
    let (lo, hi) =
        if horizontal { ax.xlim } else { ax.ylim }.unwrap_or_else(|| data_range(ax, horizontal));
    if nargout == 0 {
        return Ok(vec![]);
    }
    match if horizontal { &ax.xtime } else { &ax.ytime } {
        Some(t) if t.serial => one(Value::row(vec![lo / DAY + EPOCH, hi / DAY + EPOCH])),
        Some(t) => one(Value::Time(Arc::new(TimeArr {
            kind: t.kind,
            v: Arr::row(vec![lo, hi]),
            cal: None,
            format: t.format.clone(),
        }))),
        None => one(Value::row(vec![lo, hi])),
    }
}

/// `datetick(axis, format, 'keeplimits', 'keepticks')`: the axis holds serial date numbers; show
/// them as dates.
fn f_datetick(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 0, 4, "datetick")?;
    let mut horizontal = true;
    let mut format = String::new();
    for (k, v) in a.iter().enumerate() {
        match v {
            Value::Str(s) if matches!(s.as_str(), "keeplimits" | "keepticks") => {}
            Value::Str(s) if k == 0 && matches!(s.as_str(), "x" | "y") => horizontal = s == "x",
            Value::Str(s) => format = from_datestr(s)?,
            v => {
                let n = v.scalar_f64("the format number")?;
                let Some((_, f)) = DATE_FORMS.iter().find(|(k, _)| f64::from(*k) == n) else {
                    return err(
                        "Abaco:argument",
                        "`datetick` has no format with that number; give it as text, such as 'dd/mm'",
                    );
                };
                format = from_datestr(f)?;
            }
        }
    }
    let ax = i.figures.cur().ax();
    let (axis, log, limits) = if horizontal {
        (&mut ax.xtime, ax.xlog, &mut ax.xlim)
    } else {
        (&mut ax.ytime, ax.ylog, &mut ax.ylim)
    };
    if log || !ax.surfaces.is_empty() || ax.series.iter().any(|s| s.kind == Kind::Line3) {
        return err(
            "Abaco:value",
            "`datetick` works on the straight axes of a two-dimensional plot",
        );
    }
    match axis {
        Some(t) if t.kind == Of::Datetime => t.format = format,
        Some(_) => return err("Abaco:type", "`datetick`: this axis holds durations"),
        None => {
            *axis = Some(TimeAxis {
                kind: Of::Datetime,
                format,
                serial: true,
            });
            let day = |v: f64| (v - EPOCH) * DAY;
            *limits = limits.map(|(a, b)| (day(a), day(b)));
            for s in &mut ax.series {
                for v in if horizontal { &mut s.x } else { &mut s.y } {
                    *v = day(*v);
                }
            }
        }
    }
    changed(i);
    Ok(vec![])
}

/// The numbered forms of `datestr` that make sense on an axis.
const DATE_FORMS: &[(u8, &str)] = &[
    (0, "dd-mmm-yyyy HH:MM:SS"),
    (1, "dd-mmm-yyyy"),
    (2, "mm/dd/yy"),
    (3, "mmm"),
    (5, "mm"),
    (6, "mm/dd"),
    (7, "dd"),
    (8, "ddd"),
    (10, "yyyy"),
    (11, "yy"),
    (12, "mmmyy"),
    (13, "HH:MM:SS"),
    (15, "HH:MM"),
    (19, "dd/mm"),
    (20, "dd/mm/yy"),
    (23, "mm/dd/yyyy"),
    (24, "dd/mm/yyyy"),
    (26, "yyyy/mm/dd"),
    (28, "mmmyyyy"),
    (29, "yyyy-mm-dd"),
    (31, "yyyy-mm-dd HH:MM:SS"),
];

/// A `datestr` format in the letters of a datetime: there `mm` is the month and `MM` the minutes.
fn from_datestr(f: &str) -> Result<String> {
    const WORDS: &[(&str, &str)] = &[
        ("yyyy", "uuuu"),
        ("yy", "yy"),
        ("mmmm", "MMMM"),
        ("mmm", "MMM"),
        ("mm", "MM"),
        ("dddd", "eeee"),
        ("ddd", "eee"),
        ("dd", "dd"),
        ("HH", "HH"),
        ("MM", "mm"),
        ("SS", "ss"),
        ("FFF", "SSS"),
        ("PM", "a"),
        ("AM", "a"),
    ];
    let half = f.contains("PM") || f.contains("AM");
    let mut out = String::new();
    let mut rest = f;
    while let Some(c) = rest.chars().next() {
        if let Some((from, to)) = WORDS.iter().find(|(from, _)| rest.starts_with(from)) {
            out.push_str(if half && *from == "HH" { "hh" } else { to });
            rest = &rest[from.len()..];
        } else if c.is_ascii_alphabetic() || c == '\'' {
            return err(
                "Abaco:argument",
                format!("`datetick` does not know the format '{f}'; use letters such as yyyy, mm, dd, HH and MM"),
            );
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    crate::time::check_format(Of::Datetime, &out)?;
    Ok(out)
}

fn f_xlim(i: &mut Interp, a: &[Value], n: usize) -> Out {
    lim_command(i, a, n, true, "xlim")
}

fn f_ylim(i: &mut Interp, a: &[Value], n: usize) -> Out {
    lim_command(i, a, n, false, "ylim")
}

/// `view(az, el)`, `view([az el])`, `view(2)` (from above) and `view(3)` (the default angle).
fn f_view(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "view")?;
    let nums: Vec<f64> = match a {
        [v] => v.to_real()?.d.into_vec(),
        [az, el] => vec![az.scalar_f64("azimuth")?, el.scalar_f64("elevation")?],
        _ => Vec::new(),
    };
    let view =
        match nums.as_slice() {
            [2.0] => (0.0, 90.0),
            [3.0] => (-37.5, 30.0),
            [az, el] if az.is_finite() && el.is_finite() && el.abs() <= 90.0 => (*az, *el),
            _ => return err(
                "Abaco:argument",
                "`view` takes azimuth and elevation in degrees (elevation within ±90), or 2 or 3",
            ),
        };
    i.figures.cur().ax().view = Some(view);
    changed(i);
    Ok(vec![])
}

fn f_axis(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 0, 1, "axis")?;
    let ax = i.figures.cur().ax();
    match a.first() {
        None => {}
        Some(Value::Str(s)) => match s.as_str() {
            "equal" | "square" | "image" => ax.equal = true,
            "normal" => ax.equal = false,
            "tight" | "auto" => {
                ax.xlim = None;
                ax.ylim = None;
            }
            "on" | "off" | "xy" | "ij" | "manual" | "vis3d" | "fill" => {}
            other => return err("Abaco:argument", format!("`axis` does not know `{other}`; try equal, tight, auto or [xmin xmax ymin ymax]")),
        },
        Some(v) => {
            let mut r = v.to_real()?;
            if let [x0, x1, y0, y1, ..] = r.d.as_mut_slice() {
                for (axis, ends) in [(&ax.xtime, [x0, x1]), (&ax.ytime, [y0, y1])] {
                    match axis {
                        None => {}
                        Some(t) if t.serial => ends.into_iter().for_each(|v| *v = (*v - EPOCH) * DAY),
                        Some(_) => {
                            return err(
                                "Abaco:type",
                                "`axis` takes numbers, but an axis holds times; use `xlim` and `ylim`",
                            )
                        }
                    }
                }
            }
            match r.d.as_slice() {
                [x0, x1, y0, y1, ..] if x0 < x1 && y0 < y1 => {
                    ax.xlim = Some((*x0, *x1));
                    ax.ylim = Some((*y0, *y1));
                }
                _ => return err("Abaco:value", "`axis` needs [xmin xmax ymin ymax] with min < max"),
            }
        }
    }
    changed(i);
    Ok(vec![])
}

fn f_figure(i: &mut Interp, a: &[Value], nargout: usize) -> Out {
    arity(a, 0, 1, "figure")?;
    let n = match a.first() {
        None => i.figures.list.iter().map(|(k, _)| *k).max().unwrap_or(0) + 1,
        Some(Value::Str(s)) => s.trim().parse::<usize>().map_err(|_| {
            crate::error::Error::new(
                "Abaco:argument",
                format!("`figure` needs a figure number, got `{s}`"),
            )
        })?,
        Some(v) => v.scalar_usize("the figure number")?,
    };
    if n == 0 || n > 1000 {
        return err("Abaco:value", "figure numbers go from 1 to 1000");
    }
    i.figures.select(n);
    changed(i);
    if nargout > 0 {
        return num(n as f64);
    }
    Ok(vec![])
}

fn f_gcf(i: &mut Interp, _: &[Value], _: usize) -> Out {
    i.figures.cur();
    num(i.figures.current as f64)
}

fn f_close(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 0, 1, "close")?;
    let which = match a.first() {
        None => (i.figures.current != 0).then_some(i.figures.current),
        Some(Value::Str(s)) if s == "all" => None,
        Some(Value::Str(s)) => Some(s.trim().parse::<usize>().map_err(|_| {
            crate::error::Error::new(
                "Abaco:argument",
                format!("`close` takes a figure number or `all`, got `{s}`"),
            )
        })?),
        Some(v) => Some(v.scalar_usize("the figure number")?),
    };
    if a.is_empty() && which.is_none() {
        return Ok(vec![]);
    }
    let closing = which.unwrap_or(0);
    i.figures.close(which);
    i.emit(Event::Figure(closing));
    Ok(vec![])
}

fn f_clf(i: &mut Interp, _: &[Value], _: usize) -> Out {
    let fig = i.figures.cur();
    *fig = Figure::default();
    changed(i);
    Ok(vec![])
}

fn f_cla(i: &mut Interp, _: &[Value], _: usize) -> Out {
    *i.figures.cur().ax() = Axes::default();
    changed(i);
    Ok(vec![])
}

fn f_subplot(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 3, "subplot")?;
    let (r, c, k) = match a {
        [v] => {
            let n = v.scalar_usize("the subplot code")?;
            if !(111..=999).contains(&n) {
                return err(
                    "Abaco:value",
                    "`subplot(rck)` takes a three-digit code such as 212",
                );
            }
            (n / 100, (n / 10) % 10, n % 10)
        }
        [r, c, k] => (
            r.scalar_usize("the rows")?,
            c.scalar_usize("the columns")?,
            k.scalar_usize("the cell")?,
        ),
        _ => {
            return err(
                "Abaco:arity",
                "`subplot` takes (rows, cols, cell) or a three-digit code",
            )
        }
    };
    if r == 0 || c == 0 || r * c > MAX_CELLS {
        return err(
            "Abaco:value",
            format!("`subplot` grids hold from 1 to {MAX_CELLS} cells, got {r}x{c}"),
        );
    }
    if k == 0 || k > r * c {
        return err(
            "Abaco:index",
            format!("`subplot` cell {k} is outside a {r}x{c} grid"),
        );
    }
    let fig = i.figures.cur();
    if fig.rows != r || fig.cols != c {
        fig.rows = r;
        fig.cols = c;
        fig.axes.resize(r * c, Axes::default());
    }
    fig.current = k - 1;
    changed(i);
    Ok(vec![])
}

/// Commands that are accepted so that scripts written for other environments run.
fn f_ignored(_: &mut Interp, _: &[Value], _: usize) -> Out {
    Ok(vec![])
}

fn f_saveas(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 3, "saveas")?;
    let _ = str_arg(a, a.len().saturating_sub(1).min(1), "saveas")?;
    i.warn("`saveas` does not write files from a script; use Export in the plot window instead");
    Ok(vec![])
}

pub const TABLE: &[(&str, Bf)] = &[
    ("axis", f_axis),
    ("bar", f_bar),
    ("box", f_ignored),
    ("cla", f_cla),
    ("clf", f_clf),
    ("close", f_close),
    ("colorbar", f_ignored),
    ("colormap", f_ignored),
    ("contour", f_contour),
    ("datetick", f_datetick),
    ("figure", f_figure),
    ("fplot", f_fplot),
    ("gcf", f_gcf),
    ("grid", f_grid),
    ("hist", f_hist),
    ("histogram", f_hist),
    ("hold", f_hold),
    ("imagesc", f_imagesc),
    ("legend", f_legend),
    ("loglog", f_loglog),
    ("mesh", f_mesh),
    ("pcolor", f_contour),
    ("plot", f_plot),
    ("plot3", f_plot3),
    ("plotearth", f_plotearth),
    ("saveas", f_saveas),
    ("scatter", f_scatter),
    ("semilogx", f_semilogx),
    ("semilogy", f_semilogy),
    ("shading", f_ignored),
    ("stairs", f_stairs),
    ("stem", f_stem),
    ("subplot", f_subplot),
    ("surf", f_surf),
    ("title", f_title),
    ("view", f_view),
    ("xlabel", f_xlabel),
    ("xlim", f_xlim),
    ("ylabel", f_ylabel),
    ("ylim", f_ylim),
    ("zlabel", f_zlabel),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_counts_follow_the_nearest_centre() {
        let data = [1.0, 2.0, 2.0, 3.0, 9.0];
        let centers = bin_centers(&data, 4);
        let counts = bin_counts(&data, &centers);
        assert_eq!(counts.iter().sum::<f64>(), 5.0);
        assert_eq!(counts.len(), 4);
        assert_eq!(counts[3], 1.0);
    }

    #[test]
    fn matrix_y_plots_one_series_per_column() {
        let y = Arr::new(3, 2, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let s = split_series(None, &y, "plot").unwrap_or_default();
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].1, vec![4.0, 5.0, 6.0]);
        assert_eq!(s[0].0, vec![1.0, 2.0, 3.0]);
    }

    #[test]
    fn mismatched_lengths_are_an_error() {
        let x = Arr::row(vec![1.0, 2.0]);
        let y = Arr::row(vec![1.0, 2.0, 3.0]);
        assert!(split_series(Some(&x), &y, "plot").is_err());
    }
}
