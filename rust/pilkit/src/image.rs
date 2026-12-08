//! `Image`: the subset of `PIL.Image.Image` the theme builder uses (modes L, RGB, RGBA, HSV).
//!
//! Pillow stores RGB/RGBA/HSV as 4 bytes per pixel; here a pixel holds exactly `bands()` bytes.
//! Every integer expression below is copied from Pillow 12.1.1 `libImaging` (see `reference/`).

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Value(String),
    Mode(String),
    Io(String),
    Decode(String),
    Font(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Value(s) => write!(f, "ValueError: {s}"),
            Error::Mode(s) => write!(f, "ModeError: {s}"),
            Error::Io(s) => write!(f, "IoError: {s}"),
            Error::Decode(s) => write!(f, "DecodeError: {s}"),
            Error::Font(s) => write!(f, "FontError: {s}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Pillow's `Image.MAX_IMAGE_PIXELS` (`1024 * 1024 * 1024 // 4 // 3`); the builder never changes it.
const MAX_IMAGE_PIXELS: u64 = 89_478_485;

/// `Image._decompression_bomb_check`, error case: a header claiming more than twice the limit is
/// refused before any buffer is allocated (between 1x and 2x Pillow only warns, so decoding goes on).
pub(crate) fn check_pixel_limit(width: usize, height: usize) -> Result<()> {
    let pixels = (width.max(1) as u64).saturating_mul(height.max(1) as u64);
    if pixels > 2 * MAX_IMAGE_PIXELS {
        return Err(Error::Decode(format!(
            "Image size ({pixels} pixels) exceeds limit of {} pixels, could be decompression bomb DOS attack.",
            2 * MAX_IMAGE_PIXELS
        )));
    }
    Ok(())
}

/// `a * b * c` for a buffer length, as an error instead of an overflow.
pub(crate) fn buffer_len(a: usize, b: usize, c: usize) -> Result<usize> {
    a.checked_mul(b)
        .and_then(|n| n.checked_mul(c))
        .ok_or_else(|| Error::Decode("image too large".into()))
}

pub(crate) fn value_err<T>(msg: &str) -> Result<T> {
    Err(Error::Value(msg.to_string()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    L,
    Rgb,
    Rgba,
    Hsv,
}

impl Mode {
    pub fn bands(self) -> usize {
        match self {
            Mode::L => 1,
            Mode::Rgb | Mode::Hsv => 3,
            Mode::Rgba => 4,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::L => "L",
            Mode::Rgb => "RGB",
            Mode::Rgba => "RGBA",
            Mode::Hsv => "HSV",
        }
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        Some(match name {
            "L" => Mode::L,
            "RGB" => Mode::Rgb,
            "RGBA" => Mode::Rgba,
            "HSV" => Mode::Hsv,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub mode: Mode,
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

/// `CLIP8` of `_imaging.c getink`.
fn clip8(v: i64) -> u8 {
    v.clamp(0, 255) as u8
}

/// Pillow's `getink` for the modes we support: packs a colour into 4 ink bytes.
/// L takes one value; RGB/HSV take 3 or 4; RGBA takes 3 or 4 (alpha defaults to 255).
pub fn getink(mode: Mode, color: &[i32]) -> Result<[u8; 4]> {
    let c = |i: usize| clip8(color[i] as i64);
    match mode {
        Mode::L => {
            if color.len() != 1 {
                return Err(Error::Value("color must be int or single-element tuple".into()));
            }
            Ok([c(0), 0, 0, 0])
        }
        _ => {
            if color.len() != 3 && color.len() != 4 {
                return Err(Error::Value(
                    "color must be int, or tuple of one, three or four elements".into(),
                ));
            }
            let a = if color.len() == 4 { c(3) } else { 255 };
            Ok([c(0), c(1), c(2), a])
        }
    }
}

#[inline]
pub(crate) fn div255_shift(a: u32) -> u32 {
    ((a >> 8) + a) >> 8
}

/// `MULDIV255(a, b)`.
#[inline]
pub(crate) fn muldiv255(a: u32, b: u32) -> u32 {
    div255_shift(a * b + 128)
}

/// `BLEND(mask, in1, in2)`.
#[inline]
pub(crate) fn blend8(mask: u32, in1: u32, in2: u32) -> u8 {
    div255_shift(in1 * (255 - mask) + in2 * mask + 128) as u8
}

/// `CLIP8` macro of ImagingUtils.h on an int.
#[inline]
pub(crate) fn clip8_macro(v: i32) -> u8 {
    if v <= 0 {
        0
    } else if v < 256 {
        v as u8
    } else {
        255
    }
}

impl Image {
    /// `Image.new(mode, size, color)`.
    pub fn new(mode: Mode, width: usize, height: usize, color: &[i32]) -> Result<Image> {
        let ink = getink(mode, color)?;
        Ok(Image::filled(mode, width, height, ink))
    }

    pub(crate) fn filled(mode: Mode, width: usize, height: usize, ink: [u8; 4]) -> Image {
        let b = mode.bands();
        let mut data = Vec::with_capacity(width * height * b);
        for _ in 0..width * height {
            data.extend_from_slice(&ink[..b]);
        }
        Image {
            mode,
            width,
            height,
            data,
        }
    }

    pub(crate) fn zeroed(mode: Mode, width: usize, height: usize) -> Image {
        Image {
            mode,
            width,
            height,
            data: vec![0; width * height * mode.bands()],
        }
    }

    /// `Image.frombytes(mode, size, data)`.
    pub fn from_raw(mode: Mode, width: usize, height: usize, data: Vec<u8>) -> Result<Image> {
        if buffer_len(width, height, mode.bands())? != data.len() {
            return value_err("not enough image data");
        }
        Ok(Image {
            mode,
            width,
            height,
            data,
        })
    }

    #[inline]
    pub(crate) fn idx(&self, x: usize, y: usize) -> usize {
        (y * self.width + x) * self.mode.bands()
    }

    pub fn getpixel(&self, x: usize, y: usize) -> &[u8] {
        let i = self.idx(x, y);
        &self.data[i..i + self.mode.bands()]
    }

    /// `putpixel` (out-of-range coordinates are an error in Pillow; here they are ignored by the
    /// caller's bounds check, so this panics like slice indexing would).
    pub fn putpixel(&mut self, x: usize, y: usize, color: &[i32]) -> Result<()> {
        let ink = getink(self.mode, color)?;
        let b = self.mode.bands();
        let i = self.idx(x, y);
        self.data[i..i + b].copy_from_slice(&ink[..b]);
        Ok(())
    }

    /// `Image.crop(box)` (out-of-range areas become all-zero).
    pub fn crop(&self, bbox: [i32; 4]) -> Result<Image> {
        if bbox[2] < bbox[0] {
            return value_err("Coordinate 'right' is less than 'left'");
        }
        if bbox[3] < bbox[1] {
            return value_err("Coordinate 'lower' is less than 'upper'");
        }
        let (sx0, sy0, sx1, sy1) = (bbox[0] as i64, bbox[1] as i64, bbox[2] as i64, bbox[3] as i64);
        let w = (sx1 - sx0).max(0) as usize;
        let h = (sy1 - sy0).max(0) as usize;
        let mut out = Image::zeroed(self.mode, w, h);
        let b = self.mode.bands();
        for y in 0..h as i64 {
            let sy = sy0 + y;
            if sy < 0 || sy >= self.height as i64 {
                continue;
            }
            let x_lo = (-sx0).max(0);
            let x_hi = (self.width as i64 - sx0).min(w as i64);
            if x_hi <= x_lo {
                continue;
            }
            let src = ((sy as usize) * self.width + (sx0 + x_lo) as usize) * b;
            let dst = (y as usize * w + x_lo as usize) * b;
            let n = (x_hi - x_lo) as usize * b;
            out.data[dst..dst + n].copy_from_slice(&self.data[src..src + n]);
        }
        Ok(out)
    }

    pub fn getchannel(&self, band: usize) -> Result<Image> {
        let b = self.mode.bands();
        if band >= b {
            return value_err("band index out of range");
        }
        let data = self.data.chunks_exact(b).map(|p| p[band]).collect();
        Ok(Image {
            mode: Mode::L,
            width: self.width,
            height: self.height,
            data,
        })
    }

    pub fn split(&self) -> Vec<Image> {
        (0..self.mode.bands())
            .map(|i| self.getchannel(i).expect("band in range"))
            .collect()
    }

    /// `Image.merge(mode, bands)`.
    pub fn merge(mode: Mode, bands: &[&Image]) -> Result<Image> {
        let b = mode.bands();
        if bands.len() != b {
            return value_err("wrong number of bands");
        }
        let (w, h) = (bands[0].width, bands[0].height);
        if bands.iter().any(|i| i.mode != Mode::L || i.width != w || i.height != h) {
            return value_err("mode mismatch");
        }
        let mut data = vec![0u8; w * h * b];
        for (k, band) in bands.iter().enumerate() {
            for (i, v) in band.data.iter().enumerate() {
                data[i * b + k] = *v;
            }
        }
        Ok(Image {
            mode,
            width: w,
            height: h,
            data,
        })
    }

    /// `Image.putalpha(alpha)` for an `L` alpha band; RGB becomes RGBA first.
    pub fn putalpha(&mut self, alpha: &Image) -> Result<()> {
        if alpha.mode != Mode::L || alpha.width != self.width || alpha.height != self.height {
            return value_err("alpha band must be an L image of the same size");
        }
        if self.mode == Mode::Rgb {
            *self = self.convert(Mode::Rgba)?;
        }
        if self.mode != Mode::Rgba {
            return Err(Error::Mode("putalpha supports RGB and RGBA".into()));
        }
        for (px, a) in self.data.chunks_exact_mut(4).zip(&alpha.data) {
            px[3] = *a;
        }
        Ok(())
    }

    /// `Image.point(table)` where `table` has 256 entries (applied to every band) or
    /// `256 * bands` entries.
    pub fn point(&self, table: &[u8]) -> Result<Image> {
        let b = self.mode.bands();
        if table.len() != 256 && table.len() != 256 * b {
            return value_err("point table must have 256 or 256 * bands entries");
        }
        let mut out = self.clone();
        for (i, v) in out.data.iter_mut().enumerate() {
            let band = i % b;
            let t = if table.len() == 256 { 0 } else { band * 256 };
            *v = table[t + *v as usize];
        }
        Ok(out)
    }

    /// `Image.getbbox()` (alpha only when the image has alpha). `None` when empty.
    pub fn getbbox(&self) -> Option<[i32; 4]> {
        let b = self.mode.bands();
        let ch = |p: &[u8]| -> bool {
            match self.mode {
                Mode::Rgba => p[3] != 0,
                _ => p.iter().any(|v| *v != 0),
            }
        };
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for y in 0..self.height {
            for x in 0..self.width {
                let i = (y * self.width + x) * b;
                if ch(&self.data[i..i + b]) {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        if x0 == usize::MAX {
            None
        } else {
            Some([x0 as i32, y0 as i32, x1 as i32, y1 as i32])
        }
    }

    /// `Image.getextrema()` of a single-band image.
    pub fn getextrema(&self) -> Result<(u8, u8)> {
        if self.mode != Mode::L {
            return Err(Error::Mode("getextrema supports L".into()));
        }
        let min = self.data.iter().copied().min().unwrap_or(0);
        let max = self.data.iter().copied().max().unwrap_or(0);
        Ok((min, max))
    }

    /// `Image.transpose(method)`; `method` uses Pillow's numbering
    /// (0 flip LR, 1 flip TB, 2 rot90, 3 rot180, 4 rot270, 5 transpose, 6 transverse).
    pub fn transpose(&self, method: u8) -> Result<Image> {
        let (w, h, b) = (self.width, self.height, self.mode.bands());
        let (ow, oh) = if matches!(method, 2 | 4 | 5 | 6) {
            (h, w)
        } else {
            (w, h)
        };
        let mut out = Image::zeroed(self.mode, ow, oh);
        for y in 0..h {
            for x in 0..w {
                let (ox, oy) = match method {
                    0 => (w - 1 - x, y),
                    1 => (x, h - 1 - y),
                    2 => (y, w - 1 - x),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (h - 1 - y, x),
                    5 => (y, x),
                    6 => (h - 1 - y, w - 1 - x),
                    _ => return value_err("bad transpose method"),
                };
                let s = (y * w + x) * b;
                let d = (oy * ow + ox) * b;
                out.data[d..d + b].copy_from_slice(&self.data[s..s + b]);
            }
        }
        Ok(out)
    }

    /// `Image.convert(mode)` for the pairs the builder uses.
    pub fn convert(&self, mode: Mode) -> Result<Image> {
        if mode == self.mode {
            return Ok(self.clone());
        }
        let n = self.width * self.height;
        let mut out = Image::zeroed(mode, self.width, self.height);
        let sb = self.mode.bands();
        let db = mode.bands();
        for i in 0..n {
            let s = &self.data[i * sb..(i + 1) * sb];
            let d = &mut out.data[i * db..(i + 1) * db];
            match (self.mode, mode) {
                (Mode::L, Mode::Rgb) => d.copy_from_slice(&[s[0], s[0], s[0]]),
                (Mode::L, Mode::Rgba) => d.copy_from_slice(&[s[0], s[0], s[0], 255]),
                (Mode::Rgb | Mode::Rgba, Mode::L) => d[0] = l24(s[0], s[1], s[2]),
                (Mode::Rgb, Mode::Rgba) => d.copy_from_slice(&[s[0], s[1], s[2], 255]),
                (Mode::Rgba, Mode::Rgb) => d.copy_from_slice(&s[..3]),
                (Mode::Rgb | Mode::Rgba, Mode::Hsv) => d.copy_from_slice(&rgb2hsv(s[0], s[1], s[2])),
                (Mode::Hsv, Mode::Rgb) => d.copy_from_slice(&hsv2rgb(s[0], s[1], s[2])),
                (Mode::Hsv, Mode::Rgba) => {
                    let c = hsv2rgb(s[0], s[1], s[2]);
                    d.copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
                (a, b) => {
                    return Err(Error::Mode(format!(
                        "conversion {} to {} is not ported",
                        a.name(),
                        b.name()
                    )));
                }
            }
        }
        Ok(out)
    }

    /// `Image.paste(source_image, box, mask)` with a 2-tuple box `(x, y)` and an optional L mask.
    pub fn paste_image(&mut self, src: &Image, pos: (i32, i32), mask: Option<&Image>) -> Result<()> {
        let b = src.mode.bands();
        self.paste_region(
            src,
            [pos.0, pos.1, pos.0 + src.width as i32, pos.1 + src.height as i32],
            mask,
            b,
        )
    }

    fn paste_region(&mut self, src: &Image, region: [i32; 4], mask: Option<&Image>, b: usize) -> Result<()> {
        if src.mode != self.mode {
            return Err(Error::Mode("paste requires matching modes".into()));
        }
        if let Some(m) = mask {
            if m.mode != Mode::L {
                return Err(Error::Mode("only L masks are ported".into()));
            }
            if m.width != src.width || m.height != src.height {
                return value_err("images do not match");
            }
        }
        let [mut dx0, mut dy0, dx1, dy1] = region;
        let mut xsize = dx1 - dx0;
        let mut ysize = dy1 - dy0;
        let (mut sx0, mut sy0) = (0i32, 0i32);
        if dx0 < 0 {
            xsize += dx0;
            sx0 = -dx0;
            dx0 = 0;
        }
        if dx0 + xsize > self.width as i32 {
            xsize = self.width as i32 - dx0;
        }
        if dy0 < 0 {
            ysize += dy0;
            sy0 = -dy0;
            dy0 = 0;
        }
        if dy0 + ysize > self.height as i32 {
            ysize = self.height as i32 - dy0;
        }
        if xsize <= 0 || ysize <= 0 {
            return Ok(());
        }
        for y in 0..ysize as usize {
            for x in 0..xsize as usize {
                let si = ((sy0 as usize + y) * src.width + sx0 as usize + x) * b;
                let di = self.idx(dx0 as usize + x, dy0 as usize + y);
                match mask {
                    None => self.data[di..di + b].copy_from_slice(&src.data[si..si + b]),
                    Some(m) => {
                        let a = m.data[(sy0 as usize + y) * m.width + sx0 as usize + x] as u32;
                        for k in 0..b {
                            self.data[di + k] = blend8(a, self.data[di + k] as u32, src.data[si + k] as u32);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// `Image.paste(color, box, mask)` (`ImagingFill2`). `bbox` is the 4-item box; the mask (when
    /// given) must have the size of the box.
    pub fn paste_color(&mut self, color: &[i32], bbox: [i32; 4], mask: Option<&Image>) -> Result<()> {
        let ink = getink(self.mode, color)?;
        self.fill2(ink, bbox, mask)
    }

    pub(crate) fn fill2(&mut self, ink: [u8; 4], region: [i32; 4], mask: Option<&Image>) -> Result<()> {
        let [mut dx0, mut dy0, dx1, dy1] = region;
        let mut xsize = dx1 - dx0;
        let mut ysize = dy1 - dy0;
        if let Some(m) = mask {
            if m.mode != Mode::L {
                return Err(Error::Mode("only L masks are ported".into()));
            }
            if xsize != m.width as i32 || ysize != m.height as i32 {
                return value_err("images do not match");
            }
        }
        let (mut sx0, mut sy0) = (0i32, 0i32);
        if dx0 < 0 {
            xsize += dx0;
            sx0 = -dx0;
            dx0 = 0;
        }
        if dx0 + xsize > self.width as i32 {
            xsize = self.width as i32 - dx0;
        }
        if dy0 < 0 {
            ysize += dy0;
            sy0 = -dy0;
            dy0 = 0;
        }
        if dy0 + ysize > self.height as i32 {
            ysize = self.height as i32 - dy0;
        }
        if xsize <= 0 || ysize <= 0 {
            return Ok(());
        }
        let b = self.mode.bands();
        let alpha_channel = self.mode == Mode::Rgba;
        for y in 0..ysize as usize {
            for x in 0..xsize as usize {
                let di = self.idx(dx0 as usize + x, dy0 as usize + y);
                match mask {
                    None => self.data[di..di + b].copy_from_slice(&ink[..b]),
                    Some(m) => {
                        let mv = m.data[(sy0 as usize + y) * m.width + sx0 as usize + x] as i32;
                        for k in 0..b {
                            let mut cm = mv;
                            if alpha_channel && k != 3 && cm != 0 {
                                // 255 - (255 - m) * (1 - (255 - out[3]) / 255)
                                cm = 255 - (255 - cm) * (1 - (255 - self.data[di + 3] as i32) / 255);
                            }
                            self.data[di + k] = blend8(cm as u32, self.data[di + k] as u32, ink[k] as u32);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// In-place `Image.alpha_composite(im, dest)` (source offset (0, 0)): composites `src` onto the
    /// region at `dest`; the part outside this image is cropped away by `paste`.
    pub fn alpha_composite_at(&mut self, src: &Image, dest: (i32, i32)) -> Result<()> {
        let region = [dest.0, dest.1, dest.0 + src.width as i32, dest.1 + src.height as i32];
        let background = if region == [0, 0, self.width as i32, self.height as i32] {
            self.clone()
        } else {
            self.crop(region)?
        };
        let result = alpha_composite(&background, src)?;
        self.paste_image(&result, dest, None)
    }

    /// In-place `Image.alpha_composite(im)` for same-sized RGBA images.
    pub fn alpha_composite(&mut self, src: &Image) -> Result<()> {
        *self = alpha_composite(self, src)?;
        Ok(())
    }
}

#[inline]
pub(crate) fn l24(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 19595 + g as u32 * 38470 + b as u32 * 7471 + 0x8000) >> 16) as u8
}

fn rgb2hsv(r: u8, g: u8, b: u8) -> [u8; 3] {
    let maxc = r.max(g).max(b);
    let minc = r.min(g).min(b);
    if minc == maxc {
        return [0, 0, maxc];
    }
    let cr = (maxc as i32 - minc as i32) as f32;
    let s = cr / maxc as f32;
    let rc = (maxc as i32 - r as i32) as f32 / cr;
    let gc = (maxc as i32 - g as i32) as f32 / cr;
    let bc = (maxc as i32 - b as i32) as f32 / cr;
    let h: f32 = if r == maxc {
        bc - gc
    } else if g == maxc {
        (2.0f64 + rc as f64 - bc as f64) as f32
    } else {
        (4.0f64 + gc as f64 - rc as f64) as f32
    };
    let h = ((h as f64 / 6.0 + 1.0) % 1.0) as f32;
    [
        clip8_macro((h as f64 * 255.0) as i32),
        clip8_macro((s as f64 * 255.0) as i32),
        maxc,
    ]
}

fn hsv2rgb(h: u8, s: u8, v: u8) -> [u8; 3] {
    if s == 0 {
        return [v, v, v];
    }
    let hf = h as f32 as f64;
    let i = (hf * 6.0 / 255.0).floor() as i32;
    let f = (hf * 6.0 / 255.0 - i as f32 as f64) as f32;
    let fs = ((s as f32) as f64 / 255.0) as f32;
    let vf = v as f32 as f64;
    let p = (vf * (1.0 - fs as f64)).round() as i32;
    let q = (vf * (1.0 - (fs * f) as f64)).round() as i32;
    let t = (vf * (1.0 - fs as f64 * (1.0 - f as f64))).round() as i32;
    let (up, uq, ut) = (clip8_macro(p), clip8_macro(q), clip8_macro(t));
    match i % 6 {
        0 => [v, ut, up],
        1 => [uq, v, up],
        2 => [up, v, ut],
        3 => [up, uq, v],
        4 => [ut, up, v],
        _ => [v, up, uq],
    }
}

/// `Image.alpha_composite(dst, src)` (straight alpha, `AlphaComposite.c`).
pub fn alpha_composite(dst: &Image, src: &Image) -> Result<Image> {
    if dst.mode != Mode::Rgba || src.mode != Mode::Rgba {
        return Err(Error::Mode("alpha_composite needs RGBA images".into()));
    }
    if dst.width != src.width || dst.height != src.height {
        return value_err("images do not match");
    }
    let mut out = dst.clone();
    for (o, s) in out.data.chunks_exact_mut(4).zip(src.data.chunks_exact(4)) {
        if s[3] == 0 {
            continue; // output = dst
        }
        let (sa, da) = (s[3] as u32, o[3] as u32);
        let blend = da * (255 - sa);
        let outa255 = sa * 255 + blend;
        let coef1 = sa * 255 * 255 * 128 / outa255;
        let coef2 = 255 * 128 - coef1;
        for k in 0..3 {
            let tmp = s[k] as u32 * coef1 + o[k] as u32 * coef2;
            o[k] = (div255_shift(tmp + (0x80 << 7)) >> 7) as u8;
        }
        o[3] = div255_shift(outa255 + 0x80) as u8;
    }
    Ok(out)
}

/// `Image.blend(im1, im2, alpha)` (`Blend.c`, float arithmetic).
pub fn blend(im1: &Image, im2: &Image, alpha: f64) -> Result<Image> {
    if im1.mode != im2.mode || im1.width != im2.width || im1.height != im2.height {
        return value_err("images do not match");
    }
    let alpha = alpha as f32;
    if alpha == 0.0 {
        return Ok(im1.clone());
    }
    if alpha == 1.0 {
        return Ok(im2.clone());
    }
    let mut out = im1.clone();
    for (o, b) in out.data.iter_mut().zip(&im2.data) {
        let a = *o as i32;
        let d = *b as i32 - a;
        *o = if (0.0..=1.0).contains(&alpha) {
            (a as f32 + alpha * d as f32) as u8
        } else {
            let t = a as f32 + alpha * d as f32;
            if t <= 0.0 {
                0
            } else if t >= 255.0 {
                255
            } else {
                t as u8
            }
        };
    }
    Ok(out)
}

/// `Image.composite(image1, image2, mask)`: `image2` with `image1` pasted through the L mask.
pub fn composite(image1: &Image, image2: &Image, mask: &Image) -> Result<Image> {
    let mut out = image2.clone();
    out.paste_image(image1, (0, 0), Some(mask))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_limit_matches_pillow_error_case() {
        // 1x..2x of MAX_IMAGE_PIXELS only warns in Pillow, so it must still decode.
        assert!(check_pixel_limit(13_000, 10_000).is_ok());
        assert!(check_pixel_limit(89_478_485 * 2, 1).is_ok());
        assert!(check_pixel_limit(89_478_485 * 2 + 1, 1).is_err());
        assert!(buffer_len(usize::MAX, 2, 1).is_err());
    }
}
