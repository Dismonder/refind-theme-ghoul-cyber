//! `Image.resize` (`Resample.c`, 8 bits per channel path) plus the RGBA premultiply wrapper.

use crate::image::{Error, Image, Mode, Result, clip8_macro, muldiv255, value_err};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resample {
    Box,
    Bilinear,
    Bicubic,
    Lanczos,
}

const PRECISION_BITS: i32 = 32 - 8 - 2;

fn filter_fn(f: Resample, x: f64) -> f64 {
    match f {
        Resample::Box => {
            if x > -0.5 && x <= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        Resample::Bilinear => {
            let x = x.abs();
            if x < 1.0 { 1.0 - x } else { 0.0 }
        }
        Resample::Bicubic => {
            const A: f64 = -0.5;
            let x = x.abs();
            if x < 1.0 {
                ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
            } else if x < 2.0 {
                (((x - 5.0) * x + 8.0) * x - 4.0) * A
            } else {
                0.0
            }
        }
        Resample::Lanczos => {
            fn sinc(x: f64) -> f64 {
                if x == 0.0 {
                    1.0
                } else {
                    let x = x * PI;
                    x.sin() / x
                }
            }
            if (-3.0..3.0).contains(&x) {
                sinc(x) * sinc(x / 3.0)
            } else {
                0.0
            }
        }
    }
}

fn support(f: Resample) -> f64 {
    match f {
        Resample::Box => 0.5,
        Resample::Bilinear => 1.0,
        Resample::Bicubic => 2.0,
        Resample::Lanczos => 3.0,
    }
}

#[inline]
fn clip8(v: i32) -> u8 {
    (v >> PRECISION_BITS).clamp(0, 255) as u8
}

struct Coeffs {
    ksize: usize,
    bounds: Vec<(i32, i32)>,
    kk: Vec<i32>,
}

/// `precompute_coeffs` + `normalize_coeffs_8bpc`.
fn precompute(in_size: usize, in0: f32, in1: f32, out_size: usize, f: Resample) -> Coeffs {
    let scale = (in1 - in0) as f64 / out_size as f64;
    let filterscale = scale.max(1.0);
    let sup = support(f) * filterscale;
    let ksize = sup.ceil() as usize * 2 + 1;
    let mut kk = vec![0f64; out_size * ksize];
    let mut bounds = Vec::with_capacity(out_size);
    for xx in 0..out_size {
        let center = in0 as f64 + (xx as f64 + 0.5) * scale;
        let ss = 1.0 / filterscale;
        let mut xmin = (center - sup + 0.5) as i32;
        if xmin < 0 {
            xmin = 0;
        }
        let mut xmax = (center + sup + 0.5) as i32;
        if xmax > in_size as i32 {
            xmax = in_size as i32;
        }
        xmax -= xmin;
        let k = &mut kk[xx * ksize..(xx + 1) * ksize];
        let mut ww = 0.0;
        for x in 0..xmax.max(0) as usize {
            let w = filter_fn(f, (x as f64 + xmin as f64 - center + 0.5) * ss);
            k[x] = w;
            ww += w;
        }
        for v in k.iter_mut().take(xmax.max(0) as usize) {
            if ww != 0.0 {
                *v /= ww;
            }
        }
        bounds.push((xmin, xmax));
    }
    let kk = kk
        .iter()
        .map(|&v| {
            if v < 0.0 {
                (-0.5 + v * (1 << PRECISION_BITS) as f64) as i32
            } else {
                (0.5 + v * (1 << PRECISION_BITS) as f64) as i32
            }
        })
        .collect();
    Coeffs { ksize, bounds, kk }
}

fn horizontal(src: &Image, row0: usize, rows: usize, out_w: usize, c: &Coeffs) -> Image {
    let b = src.mode.bands();
    let mut out = Image::zeroed(src.mode, out_w, rows);
    for yy in 0..rows {
        let row = &src.data[(yy + row0) * src.width * b..(yy + row0 + 1) * src.width * b];
        for xx in 0..out_w {
            let (xmin, xmax) = c.bounds[xx];
            let k = &c.kk[xx * c.ksize..];
            for ch in 0..b {
                let mut ss: i32 = 1 << (PRECISION_BITS - 1);
                for x in 0..xmax as usize {
                    ss = ss.wrapping_add((row[(x + xmin as usize) * b + ch] as i32).wrapping_mul(k[x]));
                }
                out.data[(yy * out_w + xx) * b + ch] = clip8(ss);
            }
        }
    }
    out
}

fn vertical(src: &Image, out_h: usize, c: &Coeffs) -> Image {
    let b = src.mode.bands();
    let w = src.width;
    let mut out = Image::zeroed(src.mode, w, out_h);
    for yy in 0..out_h {
        let (ymin, ymax) = c.bounds[yy];
        let k = &c.kk[yy * c.ksize..];
        for xx in 0..w {
            for ch in 0..b {
                let mut ss: i32 = 1 << (PRECISION_BITS - 1);
                for y in 0..ymax as usize {
                    ss = ss.wrapping_add((src.data[((y + ymin as usize) * w + xx) * b + ch] as i32).wrapping_mul(k[y]));
                }
                out.data[(yy * w + xx) * b + ch] = clip8(ss);
            }
        }
    }
    out
}

/// `ImagingResampleInner` (box already converted to f32 like `PyArg_ParseTuple("f")`).
fn resample(im: &Image, xsize: usize, ysize: usize, f: Resample, bx: [f32; 4]) -> Image {
    let need_h = xsize != im.width || bx[0] != 0.0 || bx[2] != xsize as f32;
    let need_v = ysize != im.height || bx[1] != 0.0 || bx[3] != ysize as f32;
    let ch = precompute(im.width, bx[0], bx[2], xsize, f);
    let mut cv = precompute(im.height, bx[1], bx[3], ysize, f);
    let ybox_first = cv.bounds[0].0;
    let ybox_last = cv.bounds[ysize - 1].0 + cv.bounds[ysize - 1].1;
    let tmp;
    let mut src = im;
    if need_h {
        for b in cv.bounds.iter_mut() {
            b.0 -= ybox_first;
        }
        tmp = horizontal(src, ybox_first as usize, (ybox_last - ybox_first) as usize, xsize, &ch);
        src = &tmp;
    }
    if need_v {
        return vertical(src, ysize, &cv);
    }
    src.clone()
}

fn premultiply(im: &Image) -> Image {
    let mut out = im.clone();
    for p in out.data.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = muldiv255(*c as u32, a) as u8;
        }
    }
    out
}

fn unpremultiply(im: &Image) -> Image {
    let mut out = im.clone();
    for p in out.data.chunks_exact_mut(4) {
        let a = p[3] as i32;
        if a == 255 || a == 0 {
            continue;
        }
        for c in &mut p[..3] {
            *c = clip8_macro((255 * *c as i32) / a);
        }
    }
    out
}

impl Image {
    /// `Image.resize(size, resample, box)`; `bbox` defaults to the whole image.
    pub fn resize(&self, width: usize, height: usize, filter: Resample, bbox: Option<[f64; 4]>) -> Result<Image> {
        let full = [0.0, 0.0, self.width as f64, self.height as f64];
        let bbox = bbox.unwrap_or(full);
        if width == self.width && height == self.height && bbox == full {
            return Ok(self.clone());
        }
        if self.mode == Mode::Rgba {
            let pre = premultiply(self);
            return Ok(unpremultiply(&pre.resize_core(width, height, filter, bbox)?));
        }
        if self.mode == Mode::Hsv {
            return Err(Error::Mode("resize supports L, RGB, RGBA".into()));
        }
        self.resize_core(width, height, filter, bbox)
    }

    fn resize_core(&self, width: usize, height: usize, filter: Resample, bbox: [f64; 4]) -> Result<Image> {
        if width < 1 || height < 1 {
            return value_err("height and width must be > 0");
        }
        let bx = [bbox[0] as f32, bbox[1] as f32, bbox[2] as f32, bbox[3] as f32];
        if bx[0] < 0.0 || bx[1] < 0.0 {
            return value_err("box offset can't be negative");
        }
        if bx[2] > self.width as f32 || bx[3] > self.height as f32 {
            return value_err("box can't exceed original image size");
        }
        if bx[2] - bx[0] < 0.0 || bx[3] - bx[1] < 0.0 {
            return value_err("box can't be empty");
        }
        if bx[0] - (bx[0] as i32) as f32 == 0.0
            && bx[2] - bx[0] == width as f32
            && bx[1] - (bx[1] as i32) as f32 == 0.0
            && bx[3] - bx[1] == height as f32
        {
            return self.crop([bx[0] as i32, bx[1] as i32, bx[2] as i32, bx[3] as i32]);
        }
        Ok(resample(self, width, height, filter, bx))
    }
}
