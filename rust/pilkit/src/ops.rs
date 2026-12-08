//! `PIL.ImageOps`: `fit`, `grayscale`, `exif_transpose`.

use crate::image::{Image, Mode, Result};
use crate::resize::Resample;

/// `ImageOps.fit(image, (width, height), method)` with default bleed 0 and centering (0.5, 0.5).
pub fn fit(image: &Image, width: usize, height: usize, method: Resample) -> Result<Image> {
    let (iw, ih) = (image.width as f64, image.height as f64);
    let (centering_x, centering_y) = (0.5f64, 0.5f64);
    let bleed_pixels = (0.0 * iw, 0.0 * ih);
    let live = (iw - bleed_pixels.0 * 2.0, ih - bleed_pixels.1 * 2.0);
    let live_ratio = live.0 / live.1;
    let out_ratio = width as f64 / height as f64;
    let (crop_w, crop_h) = if live_ratio == out_ratio {
        (live.0, live.1)
    } else if live_ratio >= out_ratio {
        (out_ratio * live.1, live.1)
    } else {
        (live.0, live.0 / out_ratio)
    };
    let crop_left = bleed_pixels.0 + (live.0 - crop_w) * centering_x;
    let crop_top = bleed_pixels.1 + (live.1 - crop_h) * centering_y;
    image.resize(
        width,
        height,
        method,
        Some([crop_left, crop_top, crop_left + crop_w, crop_top + crop_h]),
    )
}

/// `ImageOps.grayscale(image)`.
pub fn grayscale(image: &Image) -> Result<Image> {
    image.convert(Mode::L)
}

/// `ImageOps.exif_transpose(image)` given the EXIF orientation tag (0x0112) of the file.
pub fn exif_transpose(image: &Image, orientation: Option<u16>) -> Result<Image> {
    let method = match orientation {
        Some(2) => 0, // FLIP_LEFT_RIGHT
        Some(3) => 3, // ROTATE_180
        Some(4) => 1, // FLIP_TOP_BOTTOM
        Some(5) => 5, // TRANSPOSE
        Some(6) => 4, // ROTATE_270
        Some(7) => 6, // TRANSVERSE
        Some(8) => 2, // ROTATE_90
        _ => return Ok(image.clone()),
    };
    image.transpose(method)
}
