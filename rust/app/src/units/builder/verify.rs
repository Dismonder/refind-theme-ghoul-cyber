//! What the original does with Pillow when it validates a generated image: open it, decode it,
//! check the size and that the mode is RGBA (`validate_theme`, `build_and_deploy_theme.py:4228`).

use std::path::Path;

use deploy::files::ImageVerifier;
use deploy::sys::{Result, ThemeError};

pub struct PilkitVerifier;

/// The Pillow mode of a PNG header (`IHDR` colour type), as `Image.mode` names it.
fn png_mode(color_type: u8) -> &'static str {
    match color_type {
        0 => "L",
        2 => "RGB",
        3 => "P",
        4 => "LA",
        _ => "RGBA",
    }
}

/// `(width, height, mode)` from the file header, `None` when it is not a PNG.
fn png_header(bytes: &[u8]) -> Option<(i64, i64, &'static str)> {
    if bytes.len() < 26 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let be = |i: usize| {
        i64::from(u32::from_be_bytes([
            bytes[i],
            bytes[i + 1],
            bytes[i + 2],
            bytes[i + 3],
        ]))
    };
    Some((be(16), be(20), png_mode(bytes[25])))
}

impl ImageVerifier for PilkitVerifier {
    fn verify(&self, path: &Path, expected: (i64, i64)) -> Result<()> {
        let invalid = |why: String| {
            ThemeError::new(format!(
                "generated image is invalid: {}: {why}",
                path.display()
            ))
        };
        let bytes = std::fs::read(path).map_err(|e| invalid(deploy::sys::io_text(&e)))?;
        let (width, height, mode) = png_header(&bytes).unwrap_or_default();
        let loaded = pilkit::codec::decode_rgba(&bytes).map_err(|e| invalid(e.to_string()))?;
        let size = if mode.is_empty() {
            (loaded.image.width as i64, loaded.image.height as i64)
        } else {
            (width, height)
        };
        if size != expected {
            return Err(ThemeError::new(format!(
                "generated image has wrong size: {}: ({}, {}), expected ({}, {})",
                path.display(),
                size.0,
                size.1,
                expected.0,
                expected.1
            )));
        }
        if mode != "RGBA" {
            let actual = if mode.is_empty() { "RGB" } else { mode };
            return Err(ThemeError::new(format!(
                "generated image has wrong mode: {}: {actual}, expected RGBA",
                path.display()
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::PilkitVerifier;
    use deploy::files::ImageVerifier;

    fn png(width: u32, height: u32, color: png::ColorType) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let channels = match color {
            png::ColorType::Rgba => 4,
            _ => 3,
        };
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![7u8; (width * height) as usize * channels])
            .unwrap();
        drop(writer);
        out
    }

    #[test]
    fn checks_size_mode_and_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let ok = dir.path().join("ok.png");
        std::fs::write(&ok, png(4, 2, png::ColorType::Rgba)).unwrap();
        assert!(PilkitVerifier.verify(&ok, (4, 2)).is_ok());
        let size = PilkitVerifier.verify(&ok, (2, 2)).unwrap_err().message;
        assert!(size.contains("wrong size") && size.contains("(4, 2), expected (2, 2)"));
        let rgb = dir.path().join("rgb.png");
        std::fs::write(&rgb, png(4, 2, png::ColorType::Rgb)).unwrap();
        let mode = PilkitVerifier.verify(&rgb, (4, 2)).unwrap_err().message;
        assert!(mode.ends_with("RGB, expected RGBA"), "{mode}");
        let junk = dir.path().join("junk.png");
        std::fs::write(&junk, b"not an image").unwrap();
        let bad = PilkitVerifier.verify(&junk, (4, 2)).unwrap_err().message;
        assert!(bad.starts_with("generated image is invalid: "), "{bad}");
    }
}
