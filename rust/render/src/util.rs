//! Python arithmetic and thin `ImageDraw` helpers shared by the renderers.

use crate::error::Result;
use pilkit::draw::Draw;

pub type Pt = (f64, f64);

/// Python's `round(x)` for a float: round half to even, to an int.
pub fn round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Python's `//` for ints with a positive divisor.
pub fn floordiv(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}

pub fn flat(points: &[Pt]) -> Vec<f64> {
    points.iter().flat_map(|p| [p.0, p.1]).collect()
}

pub fn line(d: &mut Draw, points: &[Pt], fill: &[i32], width: i64) -> Result<()> {
    Ok(d.line(&flat(points), fill, width as i32)?)
}

pub fn line_curve(d: &mut Draw, points: &[Pt], fill: &[i32], width: i64) -> Result<()> {
    Ok(d.line_curve(&flat(points), fill, width as i32)?)
}

/// `draw.rectangle([a, b], fill=..., outline=..., width=...)`.
pub fn rect(d: &mut Draw, a: Pt, b: Pt, fill: Option<&[i32]>, outline: Option<&[i32]>, width: i64) -> Result<()> {
    Ok(d.rectangle(&[a.0, a.1, b.0, b.1], fill, outline, width as i32)?)
}

pub fn ellipse(d: &mut Draw, a: Pt, b: Pt, fill: Option<&[i32]>, outline: Option<&[i32]>, width: i64) -> Result<()> {
    Ok(d.ellipse(&[a.0, a.1, b.0, b.1], fill, outline, width as i32)?)
}

pub fn polygon(d: &mut Draw, points: &[Pt], fill: Option<&[i32]>, outline: Option<&[i32]>, width: i64) -> Result<()> {
    Ok(d.polygon(&flat(points), fill, outline, width as i32)?)
}

#[allow(clippy::too_many_arguments)]
pub fn arc(d: &mut Draw, a: Pt, b: Pt, start: f64, end: f64, fill: &[i32], width: i64) -> Result<()> {
    Ok(d.arc(&[a.0, a.1, b.0, b.1], start, end, fill, width as i32)?)
}

/// Integer-valued corner points of a rectangle, as `pt(...)` pairs give them.
pub fn ipt(p: (i64, i64)) -> Pt {
    (p.0 as f64, p.1 as f64)
}
