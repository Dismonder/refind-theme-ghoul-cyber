//! Software compositor: straight-alpha RGBA sources over an opaque frame of
//! `0x00RRGGBB` pixels (little-endian bytes B, G, R, X = UEFI BGRX). Integer math, clipped.
//! A [`Scene`] describes one picture; [`dirty_rects`] says which parts differ between two scenes
//! so the caller recomposes and blits only those.

use crate::layout::{Layout, Rect};
use crate::menu::Row;
use alloc::string::String;
use alloc::vec::Vec;
use font8x8::legacy::BASIC_LEGACY;

/// Straight-alpha RGBA image borrowed from a decoded PNG (`data.len() == w * h * 4`).
#[derive(Debug, Clone, Copy)]
pub struct Rgba<'a> {
    pub w: usize,
    pub h: usize,
    pub data: &'a [u8],
}

/// Exact `round(x / 255)` for `0 <= x <= 65025`.
#[inline]
fn div255(x: u32) -> u32 {
    let x = x + 128;
    (x + (x >> 8)) >> 8
}

/// `src` (straight alpha) over opaque `dst`.
#[inline]
pub fn blend(dst: u32, r: u8, g: u8, b: u8, a: u8) -> u32 {
    match a {
        255 => u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
        0 => dst,
        _ => {
            let a = u32::from(a);
            let ia = 255 - a;
            let mix = |s: u8, shift: u32| div255(u32::from(s) * a + ((dst >> shift) & 0xFF) * ia);
            mix(r, 16) << 16 | mix(g, 8) << 8 | mix(b, 0)
        }
    }
}

/// Frame to draw into. Everything is clipped to the canvas and to the optional clip rectangle.
pub struct Canvas<'a> {
    pub w: usize,
    pub h: usize,
    pub px: &'a mut [u32],
    /// Drawing limits `(x0, y0, x1, y1)`, exclusive end, already inside the canvas.
    clip: (i64, i64, i64, i64),
}

impl<'a> Canvas<'a> {
    pub fn new(w: usize, h: usize, px: &'a mut [u32]) -> Self {
        debug_assert!(px.len() >= w * h);
        Self {
            w,
            h,
            px,
            clip: (0, 0, w as i64, h as i64),
        }
    }

    /// Limits all drawing to `r` (intersected with the canvas); `None` lifts the limit.
    pub fn set_clip(&mut self, r: Option<Rect>) {
        let full = (0, 0, self.w as i64, self.h as i64);
        self.clip = match r {
            None => full,
            Some(r) => {
                let x0 = i64::from(r.x).clamp(0, full.2);
                let y0 = i64::from(r.y).clamp(0, full.3);
                let x1 = (i64::from(r.x) + i64::from(r.w)).clamp(x0, full.2);
                let y1 = (i64::from(r.y) + i64::from(r.h)).clamp(y0, full.3);
                (x0, y0, x1, y1)
            }
        };
    }

    /// Clipped intersection of a `sw` x `sh` rectangle at (`x`, `y`) with the clip area:
    /// returns (source x0, source y0, dest x0, dest y0, width, height).
    fn clip(
        &self,
        sw: usize,
        sh: usize,
        x: i32,
        y: i32,
    ) -> Option<(usize, usize, usize, usize, usize, usize)> {
        let (x, y) = (i64::from(x), i64::from(y));
        let x0 = x.max(self.clip.0);
        let y0 = y.max(self.clip.1);
        let x1 = (x + sw as i64).min(self.clip.2);
        let y1 = (y + sh as i64).min(self.clip.3);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some((
            (x0 - x) as usize,
            (y0 - y) as usize,
            x0 as usize,
            y0 as usize,
            (x1 - x0) as usize,
            (y1 - y0) as usize,
        ))
    }

    /// Copies the clip area of `base` (same size as the canvas) into the canvas.
    pub fn restore(&mut self, base: &[u32]) {
        let (x0, y0, x1, y1) = self.clip;
        if x1 <= x0 {
            return;
        }
        let (x0, x1) = (x0 as usize, x1 as usize);
        for y in y0 as usize..y1 as usize {
            let r = y * self.w + x0..y * self.w + x1;
            self.px[r.clone()].copy_from_slice(&base[r]);
        }
    }

    /// Composites `src` with its top-left corner at (`x`, `y`); anything outside is clipped.
    pub fn blit(&mut self, src: &Rgba, x: i32, y: i32) {
        debug_assert_eq!(src.data.len(), src.w * src.h * 4);
        let Some((sx, sy, dx, dy, w, h)) = self.clip(src.w, src.h, x, y) else {
            return;
        };
        for row in 0..h {
            let s = &src.data[((sy + row) * src.w + sx) * 4..][..w * 4];
            let d = &mut self.px[(dy + row) * self.w + dx..][..w];
            for (dp, sp) in d.iter_mut().zip(s.as_chunks::<4>().0.iter()) {
                *dp = blend(*dp, sp[0], sp[1], sp[2], sp[3]);
            }
        }
    }

    /// Fills a rectangle with `color` at `alpha` (0..=255).
    pub fn fill(&mut self, r: Rect, color: u32, alpha: u8) {
        let Some((_, _, dx, dy, w, h)) = self.clip(r.w as usize, r.h as usize, r.x, r.y) else {
            return;
        };
        let (cr, cg, cb) = ((color >> 16) as u8, (color >> 8) as u8, color as u8);
        for row in 0..h {
            let d = &mut self.px[(dy + row) * self.w + dx..][..w];
            if alpha == 255 {
                d.fill(color & 0xFF_FF_FF);
            } else {
                for p in d {
                    *p = blend(*p, cr, cg, cb, alpha);
                }
            }
        }
    }

    /// Draws ASCII text with the built-in 8x8 font, each font pixel `scale` x `scale`.
    /// Bit 0 of a font row is the leftmost pixel.
    pub fn text(&mut self, s: &str, x: i32, y: i32, scale: u32, color: u32) {
        let scale = scale.max(1);
        for (i, ch) in s.bytes().enumerate() {
            let glyph = BASIC_LEGACY[usize::from(ch & 0x7F)];
            let gx = x + (i as u32 * 8 * scale) as i32;
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..8u32 {
                    if bits >> col & 1 == 1 {
                        let r = Rect {
                            x: gx + (col * scale) as i32,
                            y: y + (row as u32 * scale) as i32,
                            w: scale,
                            h: scale,
                        };
                        self.fill(r, color, 255);
                    }
                }
            }
        }
    }
}

/// Width in pixels of `s` drawn by [`Canvas::text`].
pub fn text_width(s: &str, scale: u32) -> u32 {
    s.len() as u32 * 8 * scale.max(1)
}

/// `s` with every character the 8x8 font cannot show replaced by `?`.
fn printable(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() {
                c
            } else {
                '?'
            }
        })
        .collect()
}

/// Everything [`draw_scene`] draws besides the background. A missing icon gets a plain tile
/// with the label drawn in it.
pub struct Assets<'a> {
    pub entry_icons: &'a [Option<Rgba<'a>>],
    pub tool_icons: &'a [Option<Rgba<'a>>],
    pub entry_labels: &'a [&'a str],
    pub tool_labels: &'a [&'a str],
    pub sel_big: Option<Rgba<'a>>,
    pub sel_small: Option<Rgba<'a>>,
}

/// A line of text on a translucent plate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBox {
    pub rect: Rect,
    pub scale: u32,
    pub text: String,
}

/// Centered text at `y_permille` of the screen height; the scale starts at `h / scale_div` and
/// shrinks (then the text is cut) until it fits the width.
fn text_box(w: usize, h: usize, msg: &str, y_permille: usize, scale_div: usize) -> TextBox {
    let mut text = printable(msg);
    let avail = (w - w / 8).max(8);
    let mut scale = (h / scale_div).max(1) as u32;
    while scale > 1 && text_width(&text, scale) as usize > avail {
        scale -= 1;
    }
    let max_chars = avail / (8 * scale as usize);
    if text.len() > max_chars {
        text.truncate(max_chars.max(1));
    }
    let (tw, th) = (text_width(&text, scale), 8 * scale);
    let pad = 2 * scale;
    let rect = Rect {
        x: (w as i32 - tw as i32) / 2 - pad as i32,
        y: (h * y_permille / 1000) as i32 - pad as i32,
        w: tw + 2 * pad,
        h: th + 2 * pad,
    };
    TextBox { rect, scale, text }
}

/// Text of the countdown line.
pub fn countdown_text(secs: u32) -> String {
    alloc::format!("Booting in {secs} s - any key cancels")
}

/// One complete picture: layout, selection and the two text lines at the bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub w: usize,
    pub h: usize,
    pub layout: Layout,
    pub selected: Option<(Row, usize)>,
    /// Status line (e.g. a failed load), larger, above the countdown.
    pub status: Option<String>,
    /// Seconds left of the boot countdown.
    pub countdown: Option<u32>,
}

impl Scene {
    pub fn status_box(&self) -> Option<TextBox> {
        self.status
            .as_deref()
            .map(|m| text_box(self.w, self.h, m, 880, 360))
    }

    pub fn countdown_box(&self) -> Option<TextBox> {
        self.countdown
            .map(|s| text_box(self.w, self.h, &countdown_text(s), 935, 540))
    }

    /// The whole screen.
    pub fn full(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.w as u32,
            h: self.h as u32,
        }
    }
}

/// Screen areas whose pixels differ between `old` and `new` (empty when the pictures match).
/// Moving the selection only dirties the two frames; a row that scrolls dirties the tile area.
pub fn dirty_rects(old: &Scene, new: &Scene) -> Vec<Rect> {
    if (old.w, old.h) != (new.w, new.h) {
        return alloc::vec![new.full()];
    }
    let mut out = Vec::new();
    let tiles_moved =
        old.layout.entries != new.layout.entries || old.layout.tools != new.layout.tools;
    if tiles_moved {
        let all = old
            .layout
            .entries
            .iter()
            .chain(&old.layout.tools)
            .chain(&new.layout.entries)
            .chain(&new.layout.tools)
            .chain(old.layout.frame.iter())
            .chain(new.layout.frame.iter())
            .copied();
        if let Some(r) = all.reduce(Rect::union) {
            out.push(r);
        }
    } else {
        let row = |s: &Scene| s.selected.map(|x| x.0);
        if old.layout.frame != new.layout.frame || row(old) != row(new) {
            out.extend(old.layout.frame);
            out.extend(new.layout.frame);
        }
    }
    if old.status_box() != new.status_box() {
        out.extend(old.status_box().map(|b| b.rect));
        out.extend(new.status_box().map(|b| b.rect));
    }
    if old.countdown_box() != new.countdown_box() {
        out.extend(old.countdown_box().map(|b| b.rect));
        out.extend(new.countdown_box().map(|b| b.rect));
    }
    out
}

fn draw_placeholder(canvas: &mut Canvas, tile: Rect, label: &str) {
    canvas.fill(tile, 0x18_18_18, 230);
    let t = (tile.w / 96).max(1);
    for edge in [
        Rect {
            x: tile.x,
            y: tile.y,
            w: tile.w,
            h: t,
        },
        Rect {
            x: tile.x,
            y: tile.y + (tile.h - t) as i32,
            w: tile.w,
            h: t,
        },
        Rect {
            x: tile.x,
            y: tile.y,
            w: t,
            h: tile.h,
        },
        Rect {
            x: tile.x + (tile.w - t) as i32,
            y: tile.y,
            w: t,
            h: tile.h,
        },
    ] {
        canvas.fill(edge, 0x90_90_90, 255);
    }
    let text = printable(label);
    if text.is_empty() {
        return;
    }
    let text = &text[..text.len().min((tile.w as usize / 8).max(1))];
    let scale = ((tile.w * 3 / 4) as usize / (8 * text.len())).clamp(1, 8) as u32;
    let (tw, th) = (text_width(text, scale) as i32, 8 * scale as i32);
    canvas.text(
        text,
        tile.x + (tile.w as i32 - tw) / 2,
        tile.y + (tile.h as i32 - th) / 2,
        scale,
        0xE0_E0_E0,
    );
}

fn draw_plate(canvas: &mut Canvas, b: &TextBox) {
    canvas.fill(b.rect, 0, 200);
    let pad = (2 * b.scale) as i32;
    canvas.text(&b.text, b.rect.x + pad, b.rect.y + pad, b.scale, 0xFF_FF_FF);
}

/// Draws `region` of the scene: background copy, selection frame, icons (centered in their
/// tiles, never scaled), then the text lines. Pixels outside `region` stay untouched.
/// `base` must have the same length as `canvas.px`.
pub fn draw_scene(canvas: &mut Canvas, base: &[u32], scene: &Scene, assets: &Assets, region: Rect) {
    canvas.set_clip(Some(region));
    canvas.restore(base);
    if let (Some(f), Some((row, _))) = (scene.layout.frame, scene.selected) {
        let img = if row == Row::Entries {
            &assets.sel_big
        } else {
            &assets.sel_small
        };
        if let Some(img) = img
            && f.intersect(region).is_some()
        {
            canvas.blit(img, f.x, f.y);
        }
    }
    for (tiles, icons, labels) in [
        (
            &scene.layout.entries,
            assets.entry_icons,
            assets.entry_labels,
        ),
        (&scene.layout.tools, assets.tool_icons, assets.tool_labels),
    ] {
        for (i, tile) in tiles.iter().enumerate() {
            if tile.intersect(region).is_none() {
                continue;
            }
            match icons.get(i).copied().flatten() {
                Some(img) => {
                    let x = tile.x + (tile.w as i32 - img.w as i32).div_euclid(2);
                    let y = tile.y + (tile.h as i32 - img.h as i32).div_euclid(2);
                    canvas.blit(&img, x, y);
                }
                None => draw_placeholder(canvas, *tile, labels.get(i).copied().unwrap_or("")),
            }
        }
    }
    for b in [scene.status_box(), scene.countdown_box()]
        .into_iter()
        .flatten()
    {
        if b.rect.intersect(region).is_some() {
            draw_plate(canvas, &b);
        }
    }
    canvas.set_clip(None);
}

/// Shrinks an RGBA image by the integer factor `k` (box filter, alpha-weighted colour).
/// Returns (width, height, pixels); edge pixels that do not fill a whole box are averaged
/// over what exists.
pub fn downscale(src: &Rgba, k: usize) -> (usize, usize, Vec<u8>) {
    let k = k.max(1);
    let (w, h) = ((src.w / k).max(1), (src.h / k).max(1));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (mut sa, mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for yy in y * k..((y + 1) * k).min(src.h) {
                for xx in x * k..((x + 1) * k).min(src.w) {
                    let p = &src.data[(yy * src.w + xx) * 4..][..4];
                    let a = u64::from(p[3]);
                    sa += a;
                    sr += u64::from(p[0]) * a;
                    sg += u64::from(p[1]) * a;
                    sb += u64::from(p[2]) * a;
                    n += 1;
                }
            }
            if sa == 0 || n == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let c = |s: u64| ((s + sa / 2) / sa) as u8;
                out.extend_from_slice(&[c(sr), c(sg), c(sb), ((sa + n / 2) / n) as u8]);
            }
        }
    }
    (w, h, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Params, compute};
    use alloc::vec;

    #[test]
    fn div255_is_exact_rounding() {
        for x in 0..=65025u32 {
            assert_eq!(div255(x), (x * 2 + 255) / 510, "x = {x}");
        }
    }

    #[test]
    fn blend_edges_and_halves() {
        assert_eq!(blend(0x112233, 9, 8, 7, 255), 0x090807);
        assert_eq!(blend(0x112233, 9, 8, 7, 0), 0x112233);
        // 50% white over black: 128 per channel (rounded), over white stays white.
        assert_eq!(blend(0, 255, 255, 255, 128), 0x808080);
        assert_eq!(blend(0xFFFFFF, 255, 255, 255, 77), 0xFFFFFF);
        // Straight alpha: 50% blue over red keeps the red share (no darkening).
        assert_eq!(blend(0xFF0000, 0, 0, 255, 128), 0x7F0080);
    }

    fn solid(w: usize, h: usize, rgba: [u8; 4]) -> Vec<u8> {
        rgba.iter().copied().cycle().take(w * h * 4).collect()
    }

    #[test]
    fn blit_clips_on_all_sides() {
        let mut px = vec![0u32; 4 * 4];
        let mut c = Canvas::new(4, 4, &mut px);
        let d = solid(3, 3, [255, 255, 255, 255]);
        let img = Rgba {
            w: 3,
            h: 3,
            data: &d,
        };
        c.blit(&img, -1, -1); // covers (0..2, 0..2)
        c.blit(&img, 3, 3); // covers (3,3)
        c.blit(&img, 10, 10); // fully outside
        c.blit(&img, -3, 0); // touches nothing (x1 == 0)
        let lit: Vec<usize> = (0..16).filter(|&i| px[i] != 0).collect();
        assert_eq!(lit, [0, 1, 4, 5, 15]);
    }

    #[test]
    fn blit_respects_the_clip_rectangle() {
        let mut px = vec![0u32; 6 * 6];
        let mut c = Canvas::new(6, 6, &mut px);
        c.set_clip(Some(Rect {
            x: 2,
            y: 2,
            w: 2,
            h: 2,
        }));
        let d = solid(6, 6, [255, 255, 255, 255]);
        c.blit(
            &Rgba {
                w: 6,
                h: 6,
                data: &d,
            },
            0,
            0,
        );
        c.fill(
            Rect {
                x: 0,
                y: 0,
                w: 6,
                h: 1,
            },
            0xFF,
            255,
        );
        let lit: Vec<usize> = (0..36).filter(|&i| px[i] != 0).collect();
        assert_eq!(lit, [14, 15, 20, 21]);
        // A clip rectangle partly off screen is cut to the canvas.
        let mut c = Canvas::new(6, 6, &mut px);
        c.set_clip(Some(Rect {
            x: -5,
            y: 4,
            w: 7,
            h: 9,
        }));
        c.fill(
            Rect {
                x: -9,
                y: -9,
                w: 99,
                h: 99,
            },
            0x123456,
            255,
        );
        assert_eq!(px[4 * 6 + 1], 0x123456);
        assert_eq!(px[4 * 6 + 2], 0, "clip ends at x = 2");
        assert_eq!(px[3 * 6], 0x0, "row 3 is above the clip");
    }

    #[test]
    fn blit_blends_semi_transparent_over_background() {
        let mut px = vec![0x0000FFu32; 2];
        let mut c = Canvas::new(2, 1, &mut px);
        let d = [255, 0, 0, 255, 255, 0, 0, 0]; // opaque red, transparent
        c.blit(
            &Rgba {
                w: 2,
                h: 1,
                data: &d,
            },
            0,
            0,
        );
        assert_eq!(px, [0xFF0000, 0x0000FF]);
    }

    #[test]
    fn text_draws_and_clips_without_panic() {
        let mut px = vec![0u32; 40 * 16];
        let mut c = Canvas::new(40, 16, &mut px);
        c.text("Hi", 2, 2, 1, 0xFFFFFF);
        c.text("ClipClipClip", 30, 10, 2, 0xFFFFFF); // runs off the right and bottom edge
        c.text("\u{e9}", 0, 0, 1, 0xFFFFFF); // non-ASCII must not panic
        assert!(px.contains(&0xFFFFFF));
        assert_eq!(text_width("abc", 2), 48);
    }

    #[test]
    fn font_bit_order_is_not_mirrored() {
        // 'L' in font8x8: the vertical bar is on the LEFT (bit 0 = leftmost pixel).
        let mut px = vec![0u32; 8 * 8];
        let mut c = Canvas::new(8, 8, &mut px);
        c.text("L", 0, 0, 1, 0xFFFFFF);
        assert_eq!(px[0], 0xFFFFFF, "top-left pixel of the L stem");
        assert_eq!(px[7], 0, "right edge of the top row stays empty");
        assert_ne!(px[6 * 8 + 5], 0, "foot of the L extends to the right");
    }

    #[test]
    fn text_box_fits_and_replaces_unprintables() {
        let b = text_box(1000, 500, "caf\u{e9}", 880, 360);
        assert_eq!(b.text, "caf?");
        let long = "x".repeat(300);
        let b = text_box(800, 600, &long, 880, 360);
        assert!(
            b.rect.x >= 0 && (b.rect.x + b.rect.w as i32) <= 800,
            "{b:?}"
        );
        assert!(b.text.len() < 300, "cut at scale 1");
        let b = text_box(3840, 2160, "Missing: loader file not found", 880, 360);
        assert_eq!(b.scale, 6);
    }

    fn scene(sel: Option<(Row, usize)>, n_e: usize, n_t: usize) -> Scene {
        let (w, h) = (64usize, 32usize);
        let layout = compute(&Params {
            screen: (64, 32),
            big: 8,
            small: 4,
            sel_big: (14, 14),
            sel_small: (6, 6),
            n_entries: n_e,
            n_tools: n_t,
            selected: sel,
        });
        Scene {
            w,
            h,
            layout,
            selected: sel,
            status: None,
            countdown: None,
        }
    }

    #[test]
    fn draw_scene_puts_frame_behind_icon_and_icon_centered() {
        let (w, h) = (64usize, 32usize);
        let base = vec![0x101010u32; w * h];
        let mut px = vec![0u32; w * h];
        let frame = solid(14, 14, [255, 0, 0, 255]);
        let icon_px = solid(6, 6, [0, 255, 0, 255]);
        let tool = solid(4, 4, [0, 0, 255, 255]);
        let icons = [Some(Rgba {
            w: 6,
            h: 6,
            data: &icon_px,
        })];
        let tools = [Some(Rgba {
            w: 4,
            h: 4,
            data: &tool,
        })];
        let assets = Assets {
            entry_icons: &icons,
            tool_icons: &tools,
            entry_labels: &["A"],
            tool_labels: &["T"],
            sel_big: Some(Rgba {
                w: 14,
                h: 14,
                data: &frame,
            }),
            sel_small: None,
        };
        let sc = scene(Some((Row::Entries, 0)), 1, 1);
        let mut c = Canvas::new(w, h, &mut px);
        draw_scene(&mut c, &base, &sc, &assets, sc.full());
        let t = sc.layout.entries[0];
        let f = sc.layout.frame.unwrap();
        // Frame corner is red, tile center (icon) is green: the icon is drawn over the frame.
        assert_eq!(px[f.y as usize * w + f.x as usize], 0xFF0000);
        assert_eq!(px[(t.y as usize + 4) * w + t.x as usize + 4], 0x00FF00);
        // Icon (6) centered inside the 8 tile: one transparent-free margin pixel shows the frame.
        assert_eq!(px[(t.y as usize + 4) * w + t.x as usize], 0xFF0000);
        assert_eq!(px[0], 0x101010);
    }

    #[test]
    fn partial_redraw_equals_full_redraw() {
        let (w, h) = (64usize, 32usize);
        let base: Vec<u32> = (0..w * h)
            .map(|i| (i as u32).wrapping_mul(2654435761) & 0xFFFFFF)
            .collect();
        let frame = solid(14, 14, [255, 0, 0, 200]);
        let ic = solid(6, 6, [0, 255, 0, 255]);
        let icons = [
            Some(Rgba {
                w: 6,
                h: 6,
                data: &ic,
            }),
            None,
        ];
        let assets = Assets {
            entry_icons: &icons,
            tool_icons: &[None],
            entry_labels: &["A", "Missing"],
            tool_labels: &["Tool"],
            sel_big: Some(Rgba {
                w: 14,
                h: 14,
                data: &frame,
            }),
            sel_small: None,
        };
        let a = scene(Some((Row::Entries, 0)), 2, 1);
        let mut b = scene(Some((Row::Entries, 1)), 2, 1);
        b.countdown = Some(3);
        let mut full_a = vec![0u32; w * h];
        draw_scene(
            &mut Canvas::new(w, h, &mut full_a),
            &base,
            &a,
            &assets,
            a.full(),
        );
        let mut full_b = vec![0u32; w * h];
        draw_scene(
            &mut Canvas::new(w, h, &mut full_b),
            &base,
            &b,
            &assets,
            b.full(),
        );
        let mut inc = full_a.clone();
        let dirty = dirty_rects(&a, &b);
        assert!(dirty.len() >= 2);
        for r in &dirty {
            draw_scene(&mut Canvas::new(w, h, &mut inc), &base, &b, &assets, *r);
        }
        assert_eq!(inc, full_b, "dirty-rect redraw must equal a full redraw");
    }

    #[test]
    fn dirty_rects_cases() {
        let a = scene(Some((Row::Entries, 0)), 3, 2);
        assert!(dirty_rects(&a, &a.clone()).is_empty());
        let b = scene(Some((Row::Entries, 1)), 3, 2);
        let d = dirty_rects(&a, &b);
        assert_eq!(d, [a.layout.frame.unwrap(), b.layout.frame.unwrap()]);
        // Countdown appearing: only its plate.
        let mut c = a.clone();
        c.countdown = Some(9);
        assert_eq!(dirty_rects(&a, &c), [c.countdown_box().unwrap().rect]);
        // Same width, new digit: the plate must still be redrawn (needs a screen wide enough
        // that the text is not cut to the same stub).
        let mut big = a.clone();
        (big.w, big.h) = (800, 600);
        big.countdown = Some(9);
        let mut big2 = big.clone();
        big2.countdown = Some(8);
        assert_eq!(dirty_rects(&big, &big2).len(), 2);
        // Selection moves between rows with the same frame rectangle class.
        let t = scene(Some((Row::Tools, 0)), 3, 2);
        assert_eq!(dirty_rects(&a, &t).len(), 2);
        // A scrolling (wide) row dirties one rectangle covering all tiles.
        let wide_a = Scene {
            w: 40,
            h: 20,
            layout: compute(&Params {
                screen: (40, 20),
                big: 8,
                small: 4,
                sel_big: (10, 10),
                sel_small: (6, 6),
                n_entries: 9,
                n_tools: 0,
                selected: Some((Row::Entries, 0)),
            }),
            selected: Some((Row::Entries, 0)),
            status: None,
            countdown: None,
        };
        let mut wide_b = wide_a.clone();
        wide_b.layout = compute(&Params {
            screen: (40, 20),
            big: 8,
            small: 4,
            sel_big: (10, 10),
            sel_small: (6, 6),
            n_entries: 9,
            n_tools: 0,
            selected: Some((Row::Entries, 5)),
        });
        wide_b.selected = Some((Row::Entries, 5));
        assert_eq!(dirty_rects(&wide_a, &wide_b).len(), 1);
        // Another screen size: everything.
        let mut other = a.clone();
        other.w = 80;
        assert_eq!(dirty_rects(&a, &other), [other.full()]);
    }

    #[test]
    fn placeholder_draws_a_label_tile() {
        let mut px = vec![0u32; 100 * 100];
        let mut c = Canvas::new(100, 100, &mut px);
        draw_placeholder(
            &mut c,
            Rect {
                x: 10,
                y: 10,
                w: 80,
                h: 80,
            },
            "Disk 1",
        );
        assert_ne!(px[10 * 100 + 10], 0, "border");
        assert!(px.contains(&0xE0E0E0), "label text");
        let mut c = Canvas::new(100, 100, &mut px);
        draw_placeholder(
            &mut c,
            Rect {
                x: 0,
                y: 0,
                w: 8,
                h: 8,
            },
            "A very long label",
        ); // must not panic
        draw_placeholder(
            &mut c,
            Rect {
                x: 0,
                y: 0,
                w: 8,
                h: 8,
            },
            "",
        );
    }

    #[test]
    fn downscale_boxes() {
        let d = solid(4, 4, [10, 20, 30, 255]);
        let (w, h, o) = downscale(
            &Rgba {
                w: 4,
                h: 4,
                data: &d,
            },
            2,
        );
        assert_eq!((w, h), (2, 2));
        assert_eq!(&o[..4], &[10, 20, 30, 255]);
        // Opaque white + fully transparent black: colour stays white (alpha weighted), alpha halves.
        let mix = [255, 255, 255, 255, 0, 0, 0, 0];
        let (w, h, o) = downscale(
            &Rgba {
                w: 2,
                h: 1,
                data: &mix,
            },
            2,
        );
        assert_eq!((w, h, o.as_slice()), (1, 1, &[255, 255, 255, 128][..]));
        // Odd size keeps the remainder out and never reads past the image.
        let odd = solid(5, 3, [1, 2, 3, 255]);
        let (w, h, o) = downscale(
            &Rgba {
                w: 5,
                h: 3,
                data: &odd,
            },
            2,
        );
        assert_eq!((w, h, o.len()), (2, 1, 8));
        let (w, h, _) = downscale(
            &Rgba {
                w: 1,
                h: 1,
                data: &[0, 0, 0, 0],
            },
            4,
        );
        assert_eq!((w, h), (1, 1));
    }
}
