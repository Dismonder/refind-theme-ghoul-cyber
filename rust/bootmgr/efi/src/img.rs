//! PNG loading: every file is decoded at most once and shrunk by the theme scale factor.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use bootmgr_core::boot::image_dims_ok;
use bootmgr_core::gfx::{Rgba, downscale};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;

use crate::{serial, vol};

pub struct Image {
    pub w: usize,
    pub h: usize,
    /// Straight-alpha RGBA, `w * h * 4` bytes.
    pub data: Vec<u8>,
}

impl Image {
    pub fn rgba(&self) -> Rgba<'_> {
        Rgba {
            w: self.w,
            h: self.h,
            data: &self.data,
        }
    }

    fn shrunk(self, k: usize) -> Image {
        if k <= 1 {
            return self;
        }
        let (w, h, data) = downscale(&self.rgba(), k);
        Image { w, h, data }
    }
}

fn decoder(bytes: &[u8]) -> zune_png::PngDecoder<ZCursor<&[u8]>> {
    // The CRC check costs time and the file lives on the volume we boot from anyway.
    let opts = DecoderOptions::default()
        .png_set_add_alpha_channel(true)
        .png_set_strip_to_8bit(true)
        .png_set_confirm_crc(false);
    zune_png::PngDecoder::new_with_options(ZCursor::new(bytes), opts)
}

/// Width and height from the PNG header, without decoding the pixels.
pub fn size(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut d = decoder(bytes);
    d.decode_headers().ok()?;
    d.dimensions().filter(|&(w, h)| image_dims_ok(w, h))
}

/// Decodes a PNG into RGBA. Any colour type the decoder can turn into 8-bit RGBA or
/// grey+alpha is accepted; everything else is an error, never a panic.
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    let mut d = decoder(bytes);
    d.decode_headers().map_err(|e| format!("{e:?}"))?;
    let (w, h) = d.dimensions().ok_or("no dimensions")?;
    if !image_dims_ok(w, h) {
        return Err(format!("image {w}x{h} is over the size limit"));
    }
    let cs = d.colorspace().ok_or("no colour space")?;
    let n = d.output_buffer_size().ok_or("size overflow")?;
    if w == 0 || h == 0 || n != w * h * cs.num_components() {
        return Err(format!("unexpected PNG layout {w}x{h} {cs:?} {n} bytes"));
    }
    // Fallible allocation: running out of memory is a missing image, not a panic.
    let mut data = Vec::new();
    data.try_reserve_exact(n)
        .map_err(|_| format!("out of memory for {w}x{h}"))?;
    data.resize(n, 0);
    d.decode_into(&mut data).map_err(|e| format!("{e:?}"))?;
    match cs {
        ColorSpace::RGBA => Ok(Image { w, h, data }),
        ColorSpace::LumaA => {
            let mut rgba = Vec::new();
            rgba.try_reserve_exact(w * h * 4)
                .map_err(|_| format!("out of memory for {w}x{h}"))?;
            for p in data.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
            Ok(Image { w, h, data: rgba })
        }
        other => Err(format!("unsupported colour space {other:?}")),
    }
}

/// Decodes `bytes` (the content of `path`, used for messages) and shrinks it by `k`.
pub fn from_bytes(path: &str, bytes: &[u8], k: usize) -> Option<Image> {
    match decode(bytes) {
        Ok(img) => {
            serial::lap(&format!("decode {path} ({}x{})", img.w, img.h));
            let img = img.shrunk(k);
            if k > 1 {
                serial::lap(&format!("shrink x{k} to {}x{}", img.w, img.h));
            }
            Some(img)
        }
        Err(e) => {
            log::warn!("{path}: PNG decode failed: {e}");
            None
        }
    }
}

/// Reads and decodes one file; `k` is the integer shrink factor.
pub fn load_file(fs: &mut uefi::fs::FileSystem, path: &str, k: usize) -> Option<Image> {
    serial::lap("(other)");
    let bytes = vol::read(fs, path)?;
    serial::lap(&format!("read {path} ({} KiB)", bytes.len() / 1024));
    from_bytes(path, &bytes, k)
}

/// Decoded icons, each file path decoded once.
pub struct Images {
    all: Vec<Image>,
    by_path: BTreeMap<String, Option<usize>>,
    k: usize,
}

impl Images {
    pub fn new(k: usize) -> Self {
        Self {
            all: Vec::new(),
            by_path: BTreeMap::new(),
            k,
        }
    }

    /// Index of the decoded image for `path`, `None` when it is missing or broken (remembered,
    /// so a bad file is not read again for every entry that names it).
    pub fn load(&mut self, fs: &mut uefi::fs::FileSystem, path: &str) -> Option<usize> {
        let key = path.to_ascii_lowercase();
        if let Some(&hit) = self.by_path.get(&key) {
            return hit;
        }
        let idx = load_file(fs, path, self.k).map(|img| {
            self.all.push(img);
            self.all.len() - 1
        });
        if idx.is_none() {
            log::warn!("image not available: {path}");
        }
        self.by_path.insert(key, idx);
        idx
    }

    pub fn get(&self, i: Option<usize>) -> Option<Rgba<'_>> {
        i.and_then(|i| self.all.get(i)).map(Image::rgba)
    }

    pub fn count(&self) -> usize {
        self.all.len()
    }
}
