//! `PIL.ImageChops` (`Chops.c`): per-byte integer ops clipped to 0..=255.

use crate::image::{Error, Image, Result, value_err};

fn chop(a: &Image, b: &Image, op: impl Fn(i32, i32) -> i32) -> Result<Image> {
    if a.mode != b.mode {
        return Err(Error::Mode("images have different modes".into()));
    }
    if a.width != b.width || a.height != b.height {
        return value_err("images have different sizes");
    }
    let mut out = a.clone();
    for (o, y) in out.data.iter_mut().zip(&b.data) {
        *o = op(*o as i32, *y as i32).clamp(0, 255) as u8;
    }
    Ok(out)
}

pub fn lighter(a: &Image, b: &Image) -> Result<Image> {
    chop(a, b, |x, y| x.max(y))
}

pub fn multiply(a: &Image, b: &Image) -> Result<Image> {
    chop(a, b, |x, y| x * y / 255)
}

pub fn screen(a: &Image, b: &Image) -> Result<Image> {
    chop(a, b, |x, y| 255 - (255 - x) * (255 - y) / 255)
}

/// `ImageChops.subtract(a, b, scale, offset)`: `((a - b) / scale + offset)` in float, truncated.
pub fn subtract(a: &Image, b: &Image, scale: f64, offset: i32) -> Result<Image> {
    let scale = scale as f32;
    chop(a, b, |x, y| ((x - y) as f32 / scale + offset as f32) as i32)
}
