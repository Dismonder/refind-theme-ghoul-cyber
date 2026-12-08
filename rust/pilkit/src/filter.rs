//! `ImageFilter.GaussianBlur` (`BoxBlur.c`) and `ImageFilter.MinFilter` (`RankFilter.c`).

use crate::image::{Error, Image, Mode, Result, value_err};

#[allow(clippy::too_many_arguments)]
fn line_box_blur(
    line_in: &[u8],
    line_out: &mut [u8],
    nch: usize,
    lastx: i32,
    radius: i32,
    edge_a: i32,
    edge_b: i32,
    ww: u32,
    fw: u32,
) {
    let px = |i: i32, c: usize| line_in[i as usize * nch + c] as i32;
    let mut acc = [0u32; 4];
    let mut save = |x: i32, acc: &[u32; 4], left: i32, right: i32| {
        for c in 0..nch {
            let bulk = acc[c]
                .wrapping_mul(ww)
                .wrapping_add(((px(left, c) + px(right, c)) as u32).wrapping_mul(fw));
            line_out[x as usize * nch + c] = (bulk.wrapping_add(1 << 23) >> 24) as u8;
        }
    };
    let move_acc = |acc: &mut [u32; 4], sub: i32, add: i32| {
        for c in 0..nch {
            acc[c] = acc[c].wrapping_add((px(add, c) - px(sub, c)) as u32);
        }
    };
    for (c, a) in acc.iter_mut().enumerate().take(nch) {
        *a = (px(0, c) * (radius + 1)) as u32;
    }
    for x in 0..edge_a - 1 {
        for c in 0..nch {
            acc[c] = acc[c].wrapping_add(px(x, c) as u32);
        }
    }
    for c in 0..nch {
        acc[c] = acc[c].wrapping_add((px(lastx, c) * (radius - edge_a + 1)) as u32);
    }
    if edge_a <= edge_b {
        for x in 0..edge_a {
            move_acc(&mut acc, 0, x + radius);
            save(x, &acc, 0, x + radius + 1);
        }
        for x in edge_a..edge_b {
            move_acc(&mut acc, x - radius - 1, x + radius);
            save(x, &acc, x - radius - 1, x + radius + 1);
        }
        for x in edge_b..=lastx {
            move_acc(&mut acc, x - radius - 1, lastx);
            save(x, &acc, x - radius - 1, lastx);
        }
    } else {
        for x in 0..edge_b {
            move_acc(&mut acc, 0, x + radius);
            save(x, &acc, 0, x + radius + 1);
        }
        for x in edge_b..edge_a {
            move_acc(&mut acc, 0, lastx);
            save(x, &acc, 0, lastx);
        }
        for x in edge_a..=lastx {
            move_acc(&mut acc, x - radius - 1, lastx);
            save(x, &acc, x - radius - 1, lastx);
        }
    }
}

/// `ImagingHorizontalBoxBlur` (rows are independent, so in-place equals out-of-place).
fn horizontal_box_blur(src: &Image, float_radius: f32) -> Image {
    let nch = src.mode.bands();
    let radius = float_radius as i32;
    let ww = (16_777_216u32 as f32 / (float_radius * 2.0 + 1.0)) as u32;
    let fw = 16_777_216u32.wrapping_sub(((radius * 2 + 1) as u32).wrapping_mul(ww)) / 2;
    let xs = src.width as i32;
    let edge_a = (radius + 1).min(xs);
    let edge_b = (xs - radius - 1).max(0);
    let mut out = src.clone();
    if src.width == 0 {
        return out;
    }
    let stride = src.width * nch;
    for y in 0..src.height {
        let (li, lo) = (
            &src.data[y * stride..(y + 1) * stride],
            &mut out.data[y * stride..(y + 1) * stride],
        );
        line_box_blur(li, lo, nch, xs - 1, radius, edge_a, edge_b, ww, fw);
    }
    out
}

fn box_blur(im: &Image, xradius: f32, yradius: f32, n: i32) -> Result<Image> {
    if im.width == 0 || im.height == 0 {
        return Ok(im.clone());
    }
    if n < 1 {
        return value_err("number of passes must be greater than zero");
    }
    if xradius < 0.0 || yradius < 0.0 {
        return value_err("radius must be >= 0");
    }
    let mut out = im.clone();
    if xradius != 0.0 {
        out = horizontal_box_blur(im, xradius);
        for _ in 1..n {
            out = horizontal_box_blur(&out, xradius);
        }
    }
    if yradius != 0.0 {
        let mut t = if xradius == 0.0 {
            im.transpose(5)?
        } else {
            out.transpose(5)?
        };
        for _ in 0..n {
            t = horizontal_box_blur(&t, yradius);
        }
        out = t.transpose(5)?;
    }
    Ok(out)
}

fn gaussian_blur_radius(radius: f32, passes: i32) -> f32 {
    let sigma2: f32 = radius * radius / passes as f32;
    let l_big: f32 = (12.0f64 * sigma2 as f64 + 1.0).sqrt() as f32;
    let l: f32 = ((l_big as f64 - 1.0) / 2.0).floor() as f32;
    let mut a: f32 = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * sigma2);
    a /= 6.0 * (sigma2 - (l + 1.0) * (l + 1.0));
    l + a
}

/// `image.filter(ImageFilter.GaussianBlur(radius))` (3 passes, same radius on both axes).
pub fn gaussian_blur(im: &Image, radius: f64) -> Result<Image> {
    if radius == 0.0 {
        return Ok(im.clone());
    }
    let r = radius as f32;
    let rr = gaussian_blur_radius(r, 3);
    box_blur(im, rr, rr, 3)
}

/// `image.filter(ImageFilter.MinFilter(size))`: minimum over a `size` x `size` window with the
/// edge pixels replicated (`expand` followed by rank 0).
pub fn min_filter(im: &Image, size: usize) -> Result<Image> {
    if size.is_multiple_of(2) {
        return Err(Error::Value("bad filter size".into()));
    }
    if im.mode == Mode::Hsv {
        return Err(Error::Mode("min_filter supports L, RGB, RGBA".into()));
    }
    let b = im.mode.bands();
    let m = (size / 2) as i64;
    let (w, h) = (im.width as i64, im.height as i64);
    let mut out = im.clone();
    for y in 0..h {
        for x in 0..w {
            for c in 0..b {
                let mut v = 255u8;
                for yy in (y - m)..=(y + m) {
                    for xx in (x - m)..=(x + m) {
                        let (cx, cy) = (xx.clamp(0, w - 1) as usize, yy.clamp(0, h - 1) as usize);
                        v = v.min(im.data[(cy * im.width + cx) * b + c]);
                    }
                }
                out.data[(y as usize * im.width + x as usize) * b + c] = v;
            }
        }
    }
    Ok(out)
}
