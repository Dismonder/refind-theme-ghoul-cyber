//! `ImageFont.truetype` + `ImageDraw.text/textlength/textbbox`: Pillow's *basic* layout engine
//! (no Raqm) on top of FreeType (`_imagingft.c`).
//!
//! Glyph shapes come from the FreeType bundled with `freetype-rs` (2.13.3) whereas Pillow's wheel
//! ships 2.14.1, so glyph pixels can differ slightly; layout (`getlength`, `getbbox`) is integer
//! arithmetic on FreeType metrics and is expected to match exactly.

use crate::draw::{Color, Draw};
use crate::image::{Error, Image, Mode, Result, clip8_macro, getink, muldiv255, value_err};
use freetype::face::{KerningMode, LoadFlag};
use freetype::{Face, Library, RenderMode, StrokerLineCap, StrokerLineJoin, ffi};
use std::path::Path;

pub struct Font {
    lib: Library,
    face: Face,
}

struct GlyphInfo {
    index: u32,
    x_advance: i32,
}

#[inline]
fn pixel(x: i32) -> i32 {
    ((x + 32) & -64) >> 6
}

/// An `FT_Pos` (`c_long`: 32 bits on Windows, 64 on Linux) as `i32`; font metrics fit in 32 bits.
#[inline]
fn pos<T: Into<i64>>(value: T) -> i32 {
    value.into() as i32
}

fn ft<T>(r: freetype::FtResult<T>) -> Result<T> {
    r.map_err(|e| Error::Font(e.to_string()))
}

struct Layout {
    width: i32,
    height: i32,
    x_offset: i32,
    y_offset: i32,
}

impl Font {
    /// `ImageFont.truetype(path, size)` (face index 0, default encoding).
    pub fn truetype(path: &Path, size: f64) -> Result<Font> {
        Font::truetype_index(path, size, 0)
    }

    pub fn truetype_index(path: &Path, size: f64, index: isize) -> Result<Font> {
        if size <= 0.0 {
            return value_err("font size must be greater than 0");
        }
        let lib = ft(Library::init())?;
        // Read the file here and load the face from memory (as Pillow does for non-ASCII paths on
        // Windows): FreeType's path API takes a narrow string and cannot open such names. The face keeps
        // the bytes alive.
        let bytes = std::fs::read(path).map_err(|e| Error::Font(format!("cannot open resource: {e}")))?;
        let face = ft(lib.new_memory_face(bytes, index))?;
        let width = (size as f32 * 64.0) as isize;
        ft(face.set_char_size(width, width, 0, 0))?;
        Ok(Font { lib, face })
    }

    fn load_flags(mask: bool) -> LoadFlag {
        let _ = mask;
        LoadFlag::DEFAULT
    }

    /// `text_layout_fallback`.
    fn layout(&self, text: &str, flags: LoadFlag) -> Result<Vec<GlyphInfo>> {
        let kerning = self.face.has_kerning();
        let mut out: Vec<GlyphInfo> = Vec::new();
        let mut last_index = 0u32;
        for ch in text.chars() {
            let index = self.face.get_char_index(ch as usize).unwrap_or(0);
            ft(self.face.load_glyph(index, flags))?;
            if kerning
                && last_index != 0
                && index != 0
                && let Ok(delta) = self.face.get_kerning(last_index, index, KerningMode::KerningDefault)
                && let Some(prev) = out.last_mut()
            {
                prev.x_advance += pixel(pos(delta.x));
            }
            out.push(GlyphInfo {
                index,
                x_advance: pos(self.face.glyph().metrics().horiAdvance),
            });
            last_index = index;
        }
        Ok(out)
    }

    /// `FreeTypeFont.getlength(text)` (basic layout: a whole number of pixels, 26.6 / 64).
    pub fn getlength(&self, text: &str) -> Result<f64> {
        let glyphs = self.layout(text, LoadFlag::DEFAULT)?;
        Ok(glyphs.iter().map(|g| g.x_advance as i64).sum::<i64>() as f64 / 64.0)
    }

    fn bounding_box_and_anchors(&self, anchor: &str, glyphs: &[GlyphInfo], flags: LoadFlag) -> Result<Layout> {
        let (mut position, mut x_min, mut x_max, mut y_min, mut y_max) = (0i32, 0i32, 0i32, 0i32, 0i32);
        for g in glyphs {
            let px = pixel(position);
            let py = 0;
            position += g.x_advance;
            let advanced = pixel(position);
            if advanced > x_max {
                x_max = advanced;
            }
            ft(self.face.load_glyph(g.index, flags))?;
            let glyph = ft(self.face.glyph().get_glyph())?;
            let bbox = glyph.get_cbox(ffi::FT_GLYPH_BBOX_PIXELS);
            let (b_xmax, b_xmin, b_ymax, b_ymin) = (
                bbox.xMax as i32 + px,
                bbox.xMin as i32 + px,
                bbox.yMax as i32 + py,
                bbox.yMin as i32 + py,
            );
            x_max = x_max.max(b_xmax);
            x_min = x_min.min(b_xmin);
            y_max = y_max.max(b_ymax);
            y_min = y_min.min(b_ymin);
        }
        let a = anchor.as_bytes();
        if a.len() != 2 {
            return Err(Error::Value(format!("bad anchor specified: {anchor}")));
        }
        let metrics = self
            .face
            .size_metrics()
            .ok_or_else(|| Error::Font("no size metrics".into()))?;
        // FT_Pos is c_long: 32 bits on Windows, 64 on Linux; these values fit in 32 bits
        let (ascender, descender) = (pos(metrics.ascender), pos(metrics.descender));
        let (mut x_anchor, mut y_anchor) = (0, 0);
        if !glyphs.is_empty() {
            x_anchor = match a[0] {
                b'l' => 0,
                b'm' => pixel(position / 2),
                b'r' => pixel(position),
                _ => return Err(Error::Value(format!("bad anchor specified: {anchor}"))),
            };
            y_anchor = match a[1] {
                b'a' => pixel(ascender),
                b't' => y_max,
                b'm' => pixel((ascender + descender) / 2),
                b's' => 0,
                b'b' => y_min,
                b'd' => pixel(descender),
                _ => return Err(Error::Value(format!("bad anchor specified: {anchor}"))),
            };
        }
        Ok(Layout {
            width: x_max - x_min,
            height: y_max - y_min,
            x_offset: -x_anchor + x_min,
            y_offset: -(-y_anchor + y_max),
        })
    }

    /// `font.getsize(text, mode, ..., anchor)`: `((width, height), (x_offset, y_offset))`.
    #[allow(clippy::type_complexity)]
    pub fn getsize(&self, text: &str, anchor: Option<&str>) -> Result<((i32, i32), (i32, i32))> {
        let glyphs = self.layout(text, LoadFlag::DEFAULT)?;
        let l = self.bounding_box_and_anchors(anchor.unwrap_or("la"), &glyphs, LoadFlag::DEFAULT)?;
        Ok(((l.width, l.height), (l.x_offset, l.y_offset)))
    }

    /// `FreeTypeFont.getbbox(text, anchor=..., stroke_width=...)` -> `(left, top, right, bottom)`.
    pub fn getbbox(&self, text: &str, anchor: Option<&str>, stroke_width: f64) -> Result<[f64; 4]> {
        let ((w, h), (ox, oy)) = self.getsize(text, anchor)?;
        let (left, top) = (ox as f64 - stroke_width, oy as f64 - stroke_width);
        let (width, height) = (w as f64 + 2.0 * stroke_width, h as f64 + 2.0 * stroke_width);
        Ok([left, top, left + width, top + height])
    }

    /// `font.render(...)` as called by `getmask2`: returns the `L` coverage mask and its offset.
    pub fn getmask2(
        &self,
        text: &str,
        stroke_width: f64,
        stroke_filled: bool,
        anchor: Option<&str>,
        start: (f64, f64),
    ) -> Result<(Image, (i32, i32))> {
        let stroke_width = stroke_width as f32;
        let (x_start, y_start) = (start.0 as f32, start.1 as f32);
        let flags = if stroke_width != 0.0 {
            LoadFlag::NO_BITMAP
        } else {
            Self::load_flags(false)
        };
        let glyphs = self.layout(text, Self::load_flags(false))?;
        let l = self.bounding_box_and_anchors(anchor.unwrap_or("la"), &glyphs, flags)?;
        let mut width = l.width + (stroke_width * 2.0 + x_start).ceil() as i32;
        let mut height = l.height + (stroke_width * 2.0 + y_start).ceil() as i32;
        if width < 0 {
            width = 0;
        }
        if height < 0 {
            height = 0;
        }
        let x_offset = (l.x_offset as f32 - stroke_width).round() as i32;
        let y_offset = (l.y_offset as f32 - stroke_width).round() as i32;
        let mut mask = Image::zeroed(Mode::L, width as usize, height as usize);
        if glyphs.is_empty() || width == 0 || height == 0 {
            return Ok((mask, (x_offset, y_offset)));
        }
        let stroker = if stroke_width != 0.0 {
            let s = ft(self.lib.new_stroker())?;
            s.set(
                (stroke_width * 64.0).round() as ffi::FT_Fixed,
                StrokerLineCap::Round,
                StrokerLineJoin::Round,
                0,
            );
            Some(s)
        } else {
            None
        };
        // calculate x_min and y_max, must match getsize
        let (mut x, mut x_min, mut y_max) = (0i32, 0i32, 0i32);
        for g in &glyphs {
            let px = pixel(x);
            ft(self.face.load_glyph(g.index, flags | LoadFlag::RENDER))?;
            let slot = self.face.glyph();
            y_max = y_max.max(slot.bitmap_top());
            x_min = x_min.min(slot.bitmap_left() + px);
            x += g.x_advance;
        }
        // set pen position to text origin
        let mut x = ((-x_min as f32 + stroke_width + x_start) * 64.0).round() as i32;
        let y = ((-y_max as f32 + (-stroke_width) - y_start) * 64.0).round() as i32;
        let load = if stroker.is_none() {
            flags | LoadFlag::RENDER
        } else {
            flags
        };
        for g in &glyphs {
            let px = pixel(x);
            let py = pixel(y);
            ft(self.face.load_glyph(g.index, load))?;
            // the stroked glyph owns its bitmap buffer: keep it alive until the blit is done
            match &stroker {
                Some(s) => {
                    let glyph = ft(self.face.glyph().get_glyph())?;
                    let stroked = if stroke_filled {
                        ft(glyph.stroke_border(s, false))?
                    } else {
                        ft(glyph.stroke(s))?
                    };
                    let bg = ft(stroked.to_bitmap(RenderMode::Normal, Some(freetype::ffi::FT_Vector { x: 0, y: 0 })))?;
                    let mut yy = -(py + bg.top());
                    blit(&mut mask, &bg.bitmap(), px + bg.left(), &mut yy)?;
                }
                None => {
                    let slot = self.face.glyph();
                    let mut yy = -(py + slot.bitmap_top());
                    blit(&mut mask, &slot.bitmap(), px + slot.bitmap_left(), &mut yy)?;
                }
            }
            x += g.x_advance;
        }
        Ok((mask, (x_offset, y_offset)))
    }
}

/// Copies one glyph bitmap into the mask with Pillow's "over" rule for gray values.
fn blit(mask: &mut Image, bitmap: &freetype::Bitmap, xx: i32, yy: &mut i32) -> Result<()> {
    use freetype::bitmap::PixelMode;
    // FreeType 2.13.3 leaves pixel_mode NONE for empty glyphs (space); 2.14.1 reports GRAY. Nothing to draw.
    if bitmap.rows() == 0 || bitmap.width() == 0 {
        *yy += bitmap.rows().max(0);
        return Ok(());
    }
    let (scale, bits) = match ft(bitmap.pixel_mode())? {
        PixelMode::Mono => (255u32, 1usize),
        PixelMode::Gray2 => (255 / 3, 2),
        PixelMode::Gray4 => (255 / 15, 4),
        PixelMode::Gray => (1, 8),
        other => return Err(Error::Font(format!("unsupported bitmap pixel mode {other:?}"))),
    };
    let rows = bitmap.rows();
    let width = bitmap.width();
    let pitch = bitmap.pitch().unsigned_abs() as usize;
    let buf = bitmap.buffer();
    let (mut x0, mut x1) = (0, width);
    if xx < 0 {
        x0 = -xx;
    }
    if xx + x1 > mask.width as i32 {
        x1 = mask.width as i32 - xx;
    }
    for row in 0..rows.max(0) as usize {
        if *yy >= 0 && (*yy as usize) < mask.height {
            let line = &buf[row * pitch..];
            for k in x0..x1 {
                let k = k as usize;
                let v = if bits == 8 {
                    line[k] as u32
                } else {
                    let bit = k * bits;
                    ((line[bit / 8] >> (8 - bits - bit % 8)) & ((1u8 << bits) - 1)) as u32
                };
                let src_alpha = v * scale;
                if src_alpha > 0 {
                    let t = &mut mask.data[*yy as usize * mask.width + (xx + k as i32) as usize];
                    *t = if *t > 0 {
                        clip8_macro((src_alpha + muldiv255(*t as u32, 255 - src_alpha)) as i32)
                    } else {
                        src_alpha as u8
                    };
                }
            }
        }
        *yy += 1;
    }
    Ok(())
}

impl Draw<'_> {
    /// `ImageDraw.textlength(text, font)`.
    pub fn textlength(&self, text: &str, font: &Font) -> Result<f64> {
        font.getlength(text)
    }

    /// `ImageDraw.textbbox(xy, text, font, anchor, stroke_width=...)` for single-line text.
    pub fn textbbox(
        &self,
        xy: (f64, f64),
        text: &str,
        font: &Font,
        anchor: Option<&str>,
        stroke_width: f64,
    ) -> Result<[f64; 4]> {
        if text.contains('\n') {
            return Err(Error::Value("multiline text is not ported".into()));
        }
        let b = font.getbbox(text, anchor, stroke_width)?;
        Ok([b[0] + xy.0, b[1] + xy.1, b[2] + xy.0, b[3] + xy.1])
    }

    /// `ImageDraw.text(xy, text, fill, font, anchor, stroke_width=..., stroke_fill=...)` for single-line
    /// text in a non-palette image (`fontmode` "L").
    pub fn text(
        &mut self,
        xy: (f64, f64),
        text: &str,
        fill: Option<Color>,
        font: &Font,
        anchor: Option<&str>,
        stroke_width: f64,
        stroke_fill: Option<Color>,
    ) -> Result<()> {
        if text.contains('\n') {
            return Err(Error::Value("multiline text is not ported".into()));
        }
        let mode = self.im.mode;
        let ink = match fill {
            Some(c) => getink(mode, c)?,
            None => {
                if mode == Mode::L {
                    [0, 0, 0, 0]
                } else {
                    [255, 255, 255, 255]
                }
            }
        };
        let stroke_ink = if stroke_width != 0.0 {
            Some(match stroke_fill {
                Some(c) => getink(mode, c)?,
                None => ink,
            })
        } else {
            None
        };
        let draw_text = |im: &mut Image, ink: [u8; 4], sw: f64| -> Result<()> {
            let coord = (xy.0 as i32, xy.1 as i32);
            let start = (xy.0.fract(), xy.1.fract());
            let (mask, off) = font.getmask2(text, sw, true, anchor, start)?;
            let (x, y) = (coord.0 + off.0, coord.1 + off.1);
            im.fill2(ink, [x, y, x + mask.width as i32, y + mask.height as i32], Some(&mask))
        };
        match stroke_ink {
            Some(si) => {
                draw_text(self.im, si, stroke_width)?;
                if ink != si {
                    draw_text(self.im, ink, 0.0)?;
                }
            }
            None => draw_text(self.im, ink, 0.0)?,
        }
        Ok(())
    }
}
