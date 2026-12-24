// SPDX-License-Identifier: MIT OR Apache-2.0
//! The pictures a notebook saved with its results: a `GraphicsBox` holding a raster, or a
//! `Graphics3DBox` holding the points of a surface, turned into a `Graphics` or `Graphics3D`
//! that can be drawn. It matters when the cell above cannot be computed again (its data came
//! from an online service, say).
//!
//! Large arrays are stored as `CompressedData["1:…"]`: base 64 around a zlib stream whose
//! content starts with `!boR`; a packed array is `e` (reals) or `n` (32-bit integers), its rank,
//! its dimensions and its values, little-endian; a picture's bytes are
//! `f RawArray["UnsignedInteger8", b]` with a `b` array of the same layout. Only those forms are
//! read; this was worked out from notebooks' own bytes and is checked on those shapes alone.

use crate::expr::Expr;
use crate::fieldplot::{surface, Grid};

/// Most bytes one compressed array may unpack to.
const MAX_UNPACKED: usize = 64 * 1024 * 1024;
/// Narrowest saved raster taken for a picture rather than an icon.
const MIN_SIDE: usize = 24;
/// Deepest box nesting searched.
const MAX_DEPTH: usize = 100;

/// An array of numbers with its shape.
struct Packed {
    dims: Vec<usize>,
    data: Vec<f64>,
}

/// The base 64 decoding of `text`, ignoring white space and line-continuation backslashes.
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\\' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

fn unpack(text: &str) -> Option<Packed> {
    let body = text.trim_start().strip_prefix("1:")?;
    let zipped = base64(body)?;
    let bytes =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&zipped, MAX_UNPACKED).ok()?;
    packed(&bytes)
}

fn packed(bytes: &[u8]) -> Option<Packed> {
    let rest = bytes.strip_prefix(b"!boR")?;
    // `RawArray["UnsignedInteger8", …]`: the bytes of an image.
    let rest = rest
        .strip_prefix(b"f\x02\0\0\0s\x08\0\0\0RawArrayS\x10\0\0\0UnsignedInteger8")
        .unwrap_or(rest);
    let (kind, rest) = rest.split_first()?;
    let width = match kind {
        b'e' => 8,
        b'n' => 4,
        b'b' => 1,
        _ => return None,
    };
    let int = |at: usize| -> Option<usize> {
        let b: [u8; 4] = rest.get(at..at.checked_add(4)?)?.try_into().ok()?;
        usize::try_from(i32::from_le_bytes(b)).ok()
    };
    let rank = int(0)?;
    if !(1..=4).contains(&rank) {
        return None;
    }
    let mut dims = Vec::with_capacity(rank);
    for k in 0..rank {
        dims.push(int(4 + 4 * k)?);
    }
    let count = dims.iter().try_fold(1usize, |t, d| t.checked_mul(*d))?;
    if count > MAX_UNPACKED / width {
        return None;
    }
    let values = rest.get(4 + 4 * rank..)?;
    if count.checked_mul(width) != Some(values.len()) {
        return None;
    }
    let data = values
        .chunks_exact(width)
        .filter_map(|c| match width {
            1 => c.first().map(|b| f64::from(*b)),
            8 => Some(f64::from_le_bytes(c.try_into().ok()?)),
            _ => Some(f64::from(i32::from_le_bytes(c.try_into().ok()?))),
        })
        .collect();
    Some(Packed { dims, data })
}

/// A numeric array written out as lists, or compressed.
fn array(e: &Expr) -> Option<Packed> {
    if e.is_head("CompressedData") {
        let Some(Expr::Str(s)) = e.args().first() else {
            return None;
        };
        return unpack(s);
    }
    let mut dims = Vec::new();
    let mut at = e;
    while at.is_list() && dims.len() < 4 {
        dims.push(at.args().len());
        at = at.args().first()?;
    }
    let count = dims.iter().try_fold(1usize, |t, d| t.checked_mul(*d))?;
    if dims.is_empty() || count > MAX_UNPACKED / 8 {
        return None;
    }
    let mut data = Vec::with_capacity(count);
    flatten(e, &dims, &mut data)?;
    Some(Packed { dims, data })
}

fn flatten(e: &Expr, dims: &[usize], out: &mut Vec<f64>) -> Option<()> {
    let Some((n, rest)) = dims.split_first() else {
        out.push(e.as_f64()?);
        return Some(());
    };
    if !e.is_list() || e.args().len() != *n {
        return None;
    }
    e.args().iter().try_for_each(|x| flatten(x, rest, out))
}

/// The first expression under `e` with the given head.
fn find<'a>(e: &'a Expr, head: &str, depth: usize) -> Option<&'a Expr> {
    if depth > MAX_DEPTH {
        return None;
    }
    if e.is_head(head) {
        return Some(e);
    }
    let Expr::App(_, args) = e else {
        return None;
    };
    args.iter().find_map(|a| find(a, head, depth + 1))
}

fn rule(name: &str, v: Expr) -> Expr {
    Expr::app("Rule", vec![Expr::sym(name), v])
}

/// The picture saved in the boxes of an output cell, if it is one of the kinds read here.
/// `input` is the code above it, which names the colour scheme of a surface.
pub(crate) fn saved_picture(content: &Expr, input: &str) -> Option<Expr> {
    // A surface first: the colour bar beside it is a raster of its own.
    if let Some(scene) = find(content, "Graphics3DBox", 0) {
        return saved_surface(scene, input);
    }
    saved_raster(find(content, "RasterBox", 0)?)
}

/// `RasterBox[data, {{x0, y0}, {x1, y1}}, {min, max}]`.
fn saved_raster(e: &Expr) -> Option<Expr> {
    let p = array(e.args().first()?)?;
    let (h, w, channels) = match p.dims.as_slice() {
        [h, w] => (*h, *w, 1),
        [h, w, c @ (1 | 3 | 4)] => (*h, *w, *c),
        _ => return None,
    };
    // The little icons in the summary boxes of data objects are rasters too.
    if h < MIN_SIDE || w < MIN_SIDE || w.checked_mul(h)? > 1_000_000 {
        return None;
    }
    let range = e
        .args()
        .get(2)
        .and_then(|r| Some((r.args().first()?.as_f64()?, r.args().get(1)?.as_f64()?)))
        .filter(|(a, b)| b > a)
        .unwrap_or((0.0, 1.0));
    // `{{0, h}, {w, 0}}` puts the first row at the top.
    let downwards = e.args().get(1).is_some_and(|c| {
        let y = |k: usize| c.args().get(k).and_then(|p| p.args().get(1)?.as_f64());
        matches!((y(0), y(1)), (Some(a), Some(b)) if a > b)
    });
    let level = |v: f64| Expr::Real(((v - range.0) / (range.1 - range.0)).clamp(0.0, 1.0));
    let mut cells = p.data.chunks_exact(channels);
    let mut rows = Vec::with_capacity(h);
    for _ in 0..h {
        let row = cells
            .by_ref()
            .take(w)
            .map(|c| match c {
                [r, g, b, ..] => Expr::list(vec![level(*r), level(*g), level(*b)]),
                [g, ..] => level(*g),
                [] => Expr::Real(0.0),
            })
            .collect();
        rows.push(Expr::list(row));
    }
    if downwards {
        rows.reverse();
    }
    let xy = |x: usize, y: usize| Expr::list(vec![Expr::int(x as i64), Expr::int(y as i64)]);
    let raster = Expr::app(
        "Raster",
        vec![Expr::list(rows), Expr::list(vec![xy(0, 0), xy(w, h)])],
    );
    Some(Expr::app(
        "Graphics",
        vec![
            Expr::list(vec![raster]),
            rule("AspectRatio", Expr::Real(h as f64 / w as f64)),
            rule(
                "PlotRange",
                Expr::list(vec![
                    Expr::list(vec![Expr::int(0), Expr::int(w as i64)]),
                    Expr::list(vec![Expr::int(0), Expr::int(h as i64)]),
                ]),
            ),
        ],
    ))
}

/// The points of a `GraphicsComplex3DBox` that form a regular grid, drawn as a surface again.
fn saved_surface(scene: &Expr, input: &str) -> Option<Expr> {
    let complex = find(scene, "GraphicsComplex3DBox", 0)?;
    let p = array(complex.args().first()?)?;
    let [n, 3] = p.dims.as_slice() else {
        return None;
    };
    let n = *n;
    let point = |i: usize| p.data.get(3 * i..3 * i + 3);
    let first_y = point(0)?.get(1).copied()?;
    let nx = (0..n)
        .take_while(|i| point(*i).is_some_and(|q| q.get(1) == Some(&first_y)))
        .count();
    if nx < 2 {
        return None;
    }
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let q = point(i)?;
        let column = point(i % nx)?;
        let row = point(i - i % nx)?;
        if q.first() != column.first() || q.get(1) != row.get(1) {
            break;
        }
        v.push(*q.get(2)?);
    }
    let ny = v.len() / nx;
    v.truncate(nx * ny);
    // Clipping adds points after the grid, but the grid has to be nearly all of them.
    if ny < 2 || v.len() < n / 10 * 9 {
        return None;
    }
    let mut opts = Vec::new();
    for scheme in [
        "HypsometricTints",
        "GreenBrownTerrain",
        "AlpineColors",
        "SandyTerrain",
        "DarkRainbow",
        "Rainbow",
    ] {
        if input.contains(&format!("\"{scheme}\"")) {
            opts.push(rule("ColorFunction", Expr::Str(scheme.to_owned())));
            break;
        }
    }
    let unscaled = input.split_whitespace().collect::<String>();
    if ["->False", "→False", "\\[Rule]False"]
        .iter()
        .any(|a| unscaled.contains(&format!("ColorFunctionScaling{a}")))
    {
        opts.push(rule("ColorFunctionScaling", Expr::sym("False")));
    }
    if let Some(ratios) = scene
        .args()
        .iter()
        .find(|o| o.is_head_n("Rule", 2) && o.args()[0].as_sym() == Some("BoxRatios"))
    {
        opts.push(ratios.clone());
    }
    Some(surface(&Grid { nx, ny, v }, &opts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compressed(kind: u8, dims: &[i32], values: &[u8]) -> Expr {
        let mut bytes = b"!boR".to_vec();
        bytes.push(kind);
        bytes.extend((dims.len() as i32).to_le_bytes());
        dims.iter().for_each(|d| bytes.extend(d.to_le_bytes()));
        bytes.extend_from_slice(values);
        let zipped = miniz_oxide::deflate::compress_to_vec_zlib(&bytes, 6);
        let abc = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::from("\n1:");
        for c in zipped.chunks(3) {
            let v = (0..3).fold(0u32, |v, i| (v << 8) | u32::from(*c.get(i).unwrap_or(&0)));
            for k in 0..4 {
                if k <= c.len() {
                    text.push(abc[(v >> (18 - 6 * k) & 63) as usize] as char);
                } else {
                    text.push('=');
                }
            }
        }
        Expr::app("CompressedData", vec![Expr::Str(text)])
    }

    fn reals(v: &[f64]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    #[test]
    fn a_saved_raster_and_a_saved_surface_are_read() {
        let pixels = reals(&[0.5; 24 * 30 * 3]);
        let raster = Expr::app("RasterBox", vec![compressed(b'e', &[24, 30, 3], &pixels)]);
        let pic = saved_picture(&Expr::app("GraphicsBox", vec![raster]), "").expect("raster");
        let data = crate::graphics::graphics_data(&pic).expect("drawable");
        assert!(matches!(
            data.items.first().map(|i| &i.shape),
            Some(crate::graphics::Shape::Image { w: 30, h: 24, .. })
        ));

        let points: Vec<f64> = (0..3)
            .flat_map(|y| (0..4).flat_map(move |x| [x as f64, y as f64, (x * y) as f64]))
            .collect();
        let complex = Expr::app(
            "GraphicsComplex3DBox",
            vec![compressed(b'e', &[12, 3], &reals(&points))],
        );
        let scene = Expr::app("Graphics3DBox", vec![complex]);
        let pic = saved_picture(&scene, "ColorFunction->\"AlpineColors\"").expect("surface");
        assert!(crate::graphics::graphics_data(&pic).is_some_and(|d| !d.items.is_empty()));
    }

    #[test]
    fn damaged_arrays_are_refused() {
        for bad in ["", "1:", "2:abc", "1:!!!!", "1:eJxzVEzKDwIAAzoBUg=="] {
            assert!(unpack(bad).is_none(), "{bad}");
        }
        // Dimensions that do not match the values.
        let short = compressed(b'e', &[1000, 3], &reals(&[1.0]));
        assert!(array(&short).is_none());
        let huge = compressed(b'e', &[i32::MAX, i32::MAX, i32::MAX], &[]);
        assert!(array(&huge).is_none());
        let negative = compressed(b'n', &[-1], &[]);
        assert!(array(&negative).is_none());
    }
}
