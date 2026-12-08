//! `PIL.ImageEnhance.Brightness` / `Color`: blend of a degenerate image and the original.

use crate::image::{Image, Mode, Result, blend, l24};

/// `ImageEnhance.Brightness(im).enhance(factor)`.
pub fn brightness(im: &Image, factor: f64) -> Result<Image> {
    let mut degenerate = Image::zeroed(im.mode, im.width, im.height);
    if im.mode == Mode::Rgba {
        for (d, s) in degenerate.data.chunks_exact_mut(4).zip(im.data.chunks_exact(4)) {
            d[3] = s[3];
        }
    }
    blend(&degenerate, im, factor)
}

/// `ImageEnhance.Color(im).enhance(factor)`: the degenerate image is the grayscale (`L` or `LA`)
/// version converted back to the image's mode.
pub fn color(im: &Image, factor: f64) -> Result<Image> {
    let mut degenerate = im.clone();
    let b = im.mode.bands();
    if matches!(im.mode, Mode::Rgb | Mode::Rgba) {
        for p in degenerate.data.chunks_exact_mut(b) {
            let l = l24(p[0], p[1], p[2]);
            p[..3].copy_from_slice(&[l, l, l]);
        }
    }
    blend(&degenerate, im, factor)
}
