//! `Image.open(path).convert("RGBA")` and `Image.save(path, "PNG")` on top of the `png` crate and the
//! bit-exact libjpeg-turbo port in [`crate::jpeg`].

use crate::image::{Error, Image, Mode, Result, check_pixel_limit};
use std::path::Path;

/// A decoded file: RGBA pixels plus the EXIF orientation tag (0x0112), when present.
pub struct Loaded {
    pub image: Image,
    pub exif_orientation: Option<u16>,
}

/// Reads the orientation tag from raw TIFF/EXIF data (with or without the `Exif\0\0` prefix).
pub fn exif_orientation(data: &[u8]) -> Option<u16> {
    let t = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    let le = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16at = |o: usize| -> Option<u16> {
        let b: [u8; 2] = t.get(o..o + 2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32at = |o: usize| -> Option<u32> {
        let b: [u8; 4] = t.get(o..o + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    if u16at(2)? != 42 {
        return None;
    }
    let ifd = u32at(4)? as usize;
    let n = u16at(ifd)? as usize;
    for i in 0..n {
        let e = ifd + 2 + i * 12;
        if u16at(e)? == 0x0112 {
            return u16at(e + 8);
        }
    }
    None
}

fn decode_png(bytes: &[u8]) -> Result<Loaded> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().map_err(|e| Error::Decode(e.to_string()))?;
    let (iw, ih) = reader.info().size();
    check_pixel_limit(iw as usize, ih as usize)?;
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| Error::Decode("image too large".into()))?
    ];
    let frame = reader.next_frame(&mut buf).map_err(|e| Error::Decode(e.to_string()))?;
    let (w, h) = (frame.width as usize, frame.height as usize);
    let raw = &buf[..frame.buffer_size()];
    // 16 bits per sample: Pillow keeps the high byte, except for plain 16-bit gray (mode I;16),
    // which it clips to 255 when converting to RGBA.
    let narrowed: Vec<u8>;
    let px: &[u8] = if frame.bit_depth == png::BitDepth::Sixteen {
        let gray = frame.color_type == png::ColorType::Grayscale;
        narrowed = raw
            .chunks_exact(2)
            .map(|p| {
                if gray && p[0] != 0 {
                    255
                } else if gray {
                    p[1]
                } else {
                    p[0]
                }
            })
            .collect();
        &narrowed
    } else {
        raw
    };
    let data: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Indexed => return Err(Error::Decode("palette was not expanded".into())),
    };
    let exif = reader.info().exif_metadata.as_ref().and_then(|e| exif_orientation(e));
    Ok(Loaded {
        image: Image::from_raw(Mode::Rgba, w, h, data)?,
        exif_orientation: exif,
    })
}

fn decode_jpeg(bytes: &[u8]) -> Result<Loaded> {
    let j = crate::jpeg::decode(bytes)?;
    let data: Vec<u8> = if j.channels == 3 {
        j.data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
    } else {
        j.data.iter().flat_map(|&g| [g, g, g, 255]).collect()
    };
    Ok(Loaded {
        image: Image::from_raw(Mode::Rgba, j.width, j.height, data)?,
        exif_orientation: j.exif.as_deref().and_then(exif_orientation),
    })
}

/// `Image.open(...).convert("RGBA")` from memory (PNG or JPEG, detected by magic bytes).
pub fn decode_rgba(bytes: &[u8]) -> Result<Loaded> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(bytes)
    } else {
        Err(Error::Decode("cannot identify image file".into()))
    }
}

pub fn open_rgba(path: &Path) -> Result<Loaded> {
    let bytes = std::fs::read(path).map_err(|e| Error::Io(format!("{}: {e}", path.display())))?;
    decode_rgba(&bytes)
}

/// `image.convert("RGBA").save(path, format="PNG")` into memory (no gamma/sRGB chunks).
pub fn encode_png(image: &Image) -> Result<Vec<u8>> {
    let rgba = image.convert(Mode::Rgba)?;
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, rgba.width as u32, rgba.height as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Balanced);
        let mut w = enc.write_header().map_err(|e| Error::Io(e.to_string()))?;
        w.write_image_data(&rgba.data).map_err(|e| Error::Io(e.to_string()))?;
    }
    Ok(out)
}

pub fn save_png(image: &Image, path: &Path) -> Result<()> {
    std::fs::write(path, encode_png(image)?).map_err(|e| Error::Io(format!("{}: {e}", path.display())))
}
