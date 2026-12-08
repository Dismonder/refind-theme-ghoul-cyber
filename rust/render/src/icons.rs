//! Procedural renderers: reboot icon, selection frame, cyber cards and cyber icons.

use crate::assets::{crop_square, open_rgba};
use crate::error::{Result, ThemeError};
use crate::fonts::{find_cjk_font, find_font};
use crate::pyrandom::Random;
use crate::util::{Pt, arc, ellipse, floordiv, line, line_curve, polygon, rect, round};
use pilkit::draw::Draw;
use pilkit::font::Font;
use pilkit::{Image, Mode, Resample, alpha_composite, chops, enhance, filter};
use std::path::Path;

pub const CARD_WHITE: [i32; 4] = [238, 238, 242, 255];
pub const CARD_DIM: [i32; 4] = [150, 150, 158, 255];
pub const CARD_RED: [i32; 4] = [255, 0, 60, 255];

/// `_supersample(size, cap=8, budget=2048)`: a supersample factor that keeps the work canvas bounded.
pub fn supersample(size: i64, cap: i64) -> i64 {
    2.max(cap.min(2048 / 1.max(size)))
}

fn blank(w: i64, h: i64) -> Result<Image> {
    Ok(Image::new(Mode::Rgba, w as usize, h as usize, &[0, 0, 0, 0])?)
}

fn lanczos(im: &Image, size: i64) -> Result<Image> {
    Ok(im.resize(size as usize, size as usize, Resample::Lanczos, None)?)
}

/// `render_reboot_icon(size)`: a white circular restart arrow with a subtle blood-red glow.
pub fn render_reboot_icon(size: i64) -> Result<Image> {
    let scale = supersample(size, 8);
    let canvas_size = size * scale;
    let mut glow = blank(canvas_size, canvas_size)?;
    let mut white = blank(canvas_size, canvas_size)?;
    let unit = canvas_size as f64 / 384.0; // the shape was tuned on a 384 px canvas
    let cs = canvas_size as f64;
    let (a, b) = ((88.0 * unit, 88.0 * unit), (cs - 88.0 * unit, cs - 88.0 * unit));
    let head: [Pt; 3] = [
        (302.0 * unit, 55.0 * unit),
        (365.0 * unit, 100.0 * unit),
        (287.0 * unit, 135.0 * unit),
    ];
    let red = [255, 0, 60, 220];
    arc(
        &mut Draw::new(&mut glow),
        a,
        b,
        35.0,
        325.0,
        &red,
        1.max(round(44.0 * unit)),
    )?;
    polygon(&mut Draw::new(&mut glow), &head, Some(&red), None, 1)?;
    glow = filter::gaussian_blur(&glow, 1.max(round(26.0 * unit)) as f64)?;
    let w = [245, 245, 245, 255];
    arc(
        &mut Draw::new(&mut white),
        a,
        b,
        35.0,
        325.0,
        &w,
        1.max(round(24.0 * unit)),
    )?;
    polygon(&mut Draw::new(&mut white), &head, Some(&w), None, 1)?;
    lanczos(&alpha_composite(&glow, &white)?, size)
}

/// `render_cyber_selection_frame(base_path, size)`: high-contrast selection frame with neon brackets.
pub fn render_cyber_selection_frame(base_path: &Path, size: i64) -> Result<Image> {
    let im = crop_square(&open_rgba(base_path, true)?)?;
    let enh_col = enhance::color(&im, 2.0)?;
    let enh_bri = enhance::brightness(&enh_col, 1.8)?;
    let base_resized = lanczos(&enh_bri, size)?;

    let scale = supersample(size, 4);
    let dim = size * scale;
    let mut sharp = blank(dim, dim)?;
    let mut glow = blank(dim, dim)?;

    let margin = round(dim as f64 * 0.03);
    let (x0, y0) = (margin as f64, margin as f64);
    let (x1, y1) = ((dim - margin) as f64, (dim - margin) as f64);
    let blen = round((x1 - x0) * 0.28) as f64;
    let lw = 2.max(round(dim as f64 * 0.03));
    let gw = 4.max(round(dim as f64 * 0.08));

    let glow_col = [255, 0, 60, 240];
    let core_col = [255, 240, 245, 255];
    let accent_col = [255, 0, 60, 255];

    let brackets = |im: &mut Image, w: i64, col: &[i32; 4]| -> Result<()> {
        let mut d = Draw::new(im);
        for pts in [
            [(x0, y0), (x0 + blen, y0)],
            [(x0, y0), (x0, y0 + blen)],
            [(x1, y0), (x1 - blen, y0)],
            [(x1, y0), (x1, y0 + blen)],
            [(x0, y1), (x0 + blen, y1)],
            [(x0, y1), (x0, y1 - blen)],
            [(x1, y1), (x1 - blen, y1)],
            [(x1, y1), (x1, y1 - blen)],
        ] {
            line(&mut d, &pts, col, w)?;
        }
        rect(&mut d, (x0, y0), (x1, y1), None, Some(col), 1.max(floordiv(w, 3)))
    };

    brackets(&mut glow, gw, &glow_col)?;
    glow = filter::gaussian_blur(&glow, round(dim as f64 * 0.04) as f64)?;
    brackets(&mut sharp, lw, &accent_col)?;
    brackets(&mut sharp, 1.max(floordiv(lw, 2)), &core_col)?;

    let bracket_img = lanczos(&alpha_composite(&glow, &sharp)?, size)?;
    Ok(alpha_composite(&base_resized, &bracket_img)?)
}

/// `_grain_layer(dim, seed)`: deterministic film grain used as the card's near-black base.
fn grain_layer(dim: i64, seed: u128) -> Result<Image> {
    let (cells, strength) = (256usize, 15u32);
    let mut rng = Random::new(seed);
    let small = 8.max(cells);
    let noise: Vec<u8> = (0..small * small).map(|_| rng.randrange(strength) as u8).collect();
    let layer = Image::from_raw(Mode::L, small, small, noise)?;
    Ok(layer.resize(dim as usize, dim as usize, Resample::Bilinear, None)?)
}

/// `_scanline_layer(dim, period)`: horizontal CRT scan lines drawn as a black overlay.
fn scanline_layer(dim: i64, period: i64) -> Result<Image> {
    let alpha = 46;
    let mut layer = blank(dim, dim)?;
    let mut d = Draw::new(&mut layer);
    let width = 1.max(floordiv(period, 3));
    let mut y = 0;
    while y < dim {
        rect(
            &mut d,
            (0.0, y as f64),
            (dim as f64, (y + width - 1) as f64),
            Some(&[0, 0, 0, alpha]),
            None,
            1,
        )?;
        y += period;
    }
    Ok(layer)
}

/// `_distress_mask(dim, seed)`: gritty erosion mask that keeps most of a glyph but chews its edges.
fn distress_mask(dim: i64, seed: u128) -> Result<Image> {
    let mut rng = Random::new(seed);
    let small = 96usize;
    let data: Vec<u8> = (0..small * small)
        .map(|_| {
            if rng.random() > 0.07 {
                255
            } else {
                rng.randrange_from(165, 240) as u8
            }
        })
        .collect();
    let mask = Image::from_raw(Mode::L, small, small, data)?;
    let mut mask = mask.resize(dim as usize, dim as usize, Resample::Bilinear, None)?;
    let mut d = Draw::new(&mut mask);
    for _ in 0..5 {
        let y = rng.randrange(dim as u32) as i64;
        let height = rng.randrange_from(2.max(floordiv(dim, 260)), 4.max(floordiv(dim, 130)));
        let fill = rng.randrange_from(175, 230) as i32;
        rect(
            &mut d,
            (0.0, y as f64),
            (dim as f64, (y + height) as f64),
            Some(&[fill]),
            None,
            1,
        )?;
    }
    Ok(mask)
}

/// `_tracked_text(draw, xy, text, font, fill, tracking, anchor)`: monospace text with extra letter
/// spacing, centred on `xy`. Returns the total width.
pub fn tracked_text(
    draw: &mut Draw,
    xy: Pt,
    text: &str,
    font: &Font,
    fill: &[i32],
    tracking: i64,
    anchor: &str,
) -> Result<f64> {
    let chars: Vec<char> = text.chars().collect();
    let mut widths = Vec::with_capacity(chars.len());
    for ch in &chars {
        widths.push(draw.textlength(&ch.to_string(), font)?);
    }
    let total = widths.iter().fold(0.0, |a, w| a + w) + (tracking * 0.max(chars.len() as i64 - 1)) as f64;
    let (mut x, y) = xy;
    if anchor.starts_with('m') {
        x -= total / 2.0;
    } else if anchor.starts_with('r') {
        x -= total;
    }
    let char_anchor = format!("l{}", &anchor[1..2]);
    for (ch, width) in chars.iter().zip(&widths) {
        draw.text((x, y), &ch.to_string(), Some(fill), font, Some(&char_anchor), 0.0, None)?;
        x += width + tracking as f64;
    }
    Ok(total)
}

/// `_bracket_frame(draw, dim, margin, line, arm)`: thin rectangle plus heavier corner brackets.
fn bracket_frame(draw: &mut Draw, dim: i64, margin: i64, width: i64, arm: i64) -> Result<()> {
    let (x0, y0) = (margin, margin);
    let (x1, y1) = (dim - margin, dim - margin);
    rect(
        draw,
        (x0 as f64, y0 as f64),
        (x1 as f64, y1 as f64),
        None,
        Some(&CARD_DIM),
        1.max(floordiv(width, 2)),
    )?;
    for (cx, sx) in [(x0, 1), (x1, -1)] {
        for (cy, sy) in [(y0, 1), (y1, -1)] {
            let (cx, cy) = (cx as f64, cy as f64);
            line(draw, &[(cx, cy), (cx + (sx * arm) as f64, cy)], &CARD_WHITE, width)?;
            line(draw, &[(cx, cy), (cx, cy + (sy * arm) as f64)], &CARD_WHITE, width)?;
        }
    }
    Ok(())
}

/// `_quad_point(quad, u, v)`: bilinear point inside a quad given as (tl, tr, br, bl).
fn quad_point(quad: &[Pt; 4], u: f64, v: f64) -> Pt {
    let [(ax, ay), (bx, by), (cx, cy), (dx, dy)] = *quad;
    let top = (ax + (bx - ax) * u, ay + (by - ay) * u);
    let bottom = (dx + (cx - dx) * u, dy + (cy - dy) * u);
    (top.0 + (bottom.0 - top.0) * v, top.1 + (bottom.1 - top.1) * v)
}

/// `_draw_card_glyph(layer, glyph, box)`: the card's central symbol inside `box` (x0, y0, x1, y1).
fn draw_card_glyph(layer: &mut Image, glyph: &str, bx: [f64; 4]) -> Result<()> {
    let [x0, y0, x1, _] = bx;
    let span = x1 - x0;
    let p = |u: f64, v: f64| -> Pt { (x0 + span * u, y0 + span * v) };
    let stroke = 2.max(round(span * 0.045));
    match glyph {
        "win" => {
            let quad = [p(0.04, 0.10), p(0.96, 0.00), p(0.96, 0.90), p(0.04, 1.00)];
            let mut d = Draw::new(layer);
            for (u0, u1) in [(0.0, 0.465), (0.535, 1.0)] {
                for (v0, v1) in [(0.0, 0.465), (0.535, 1.0)] {
                    polygon(
                        &mut d,
                        &[
                            quad_point(&quad, u0, v0),
                            quad_point(&quad, u1, v0),
                            quad_point(&quad, u1, v1),
                            quad_point(&quad, u0, v1),
                        ],
                        Some(&CARD_WHITE),
                        None,
                        1,
                    )?;
                }
            }
        }
        "arch" => {
            polygon(
                &mut Draw::new(layer),
                &[
                    p(0.50, 0.00),
                    p(0.60, 0.24),
                    p(0.53, 0.22),
                    p(0.50, 0.30),
                    p(1.00, 1.00),
                    p(0.66, 1.00),
                    p(0.50, 0.66),
                    p(0.34, 1.00),
                    p(0.00, 1.00),
                    p(0.50, 0.30),
                    p(0.47, 0.22),
                    p(0.40, 0.24),
                ],
                Some(&CARD_WHITE),
                None,
                1,
            )?;
        }
        "penguin" => {
            // union silhouette, then keep only its outline: no seams where the head, flippers and
            // feet overlap the body
            let (width, height) = (layer.width, layer.height);
            let mut silhouette = Image::new(Mode::L, width, height, &[0])?;
            {
                let mut sil = Draw::new(&mut silhouette);
                let f = Some(&[255][..]);
                ellipse(&mut sil, p(0.16, 0.28), p(0.84, 0.97), f, None, 1)?;
                ellipse(&mut sil, p(0.27, 0.00), p(0.73, 0.42), f, None, 1)?;
                polygon(
                    &mut sil,
                    &[p(0.21, 0.42), p(0.02, 0.66), p(0.11, 0.80), p(0.28, 0.60)],
                    f,
                    None,
                    1,
                )?;
                polygon(
                    &mut sil,
                    &[p(0.79, 0.42), p(0.98, 0.66), p(0.89, 0.80), p(0.72, 0.60)],
                    f,
                    None,
                    1,
                )?;
                ellipse(&mut sil, p(0.20, 0.88), p(0.47, 1.00), f, None, 1)?;
                ellipse(&mut sil, p(0.53, 0.88), p(0.80, 1.00), f, None, 1)?;
            }
            let thickness = 3.max(round(span * 0.052)) | 1;
            let outline = chops::subtract(
                &silhouette,
                &filter::min_filter(&silhouette, thickness as usize)?,
                1.0,
                0,
            )?;
            layer.paste_color(&CARD_WHITE, [0, 0, width as i32, height as i32], Some(&outline))?;
            let mut d = Draw::new(layer);
            ellipse(
                &mut d,
                p(0.33, 0.46),
                p(0.67, 0.90),
                None,
                Some(&CARD_WHITE),
                2.max(round(span * 0.030)),
            )?;
            ellipse(&mut d, p(0.375, 0.10), p(0.497, 0.27), Some(&CARD_WHITE), None, 1)?;
            ellipse(&mut d, p(0.503, 0.10), p(0.625, 0.27), Some(&CARD_WHITE), None, 1)?;
            for cx in [0.436, 0.564] {
                ellipse(
                    &mut d,
                    p(cx - 0.026, 0.155),
                    p(cx + 0.026, 0.225),
                    Some(&[0, 0, 0, 255]),
                    None,
                    1,
                )?;
            }
            polygon(
                &mut d,
                &[p(0.50, 0.27), p(0.61, 0.325), p(0.50, 0.38), p(0.39, 0.325)],
                Some(&CARD_RED),
                None,
                1,
            )?;
        }
        "prompt" => {
            let mut d = Draw::new(layer);
            line_curve(
                &mut d,
                &[p(0.10, 0.22), p(0.44, 0.50), p(0.10, 0.78)],
                &CARD_WHITE,
                stroke,
            )?;
            rect(&mut d, p(0.56, 0.62), p(0.92, 0.78), Some(&CARD_WHITE), None, 1)?;
        }
        other => return Err(ThemeError::Message(format!("unknown card glyph: {other}"))),
    }
    Ok(())
}

/// The arguments of `render_cyber_card` that are not the size.
pub struct CardSpec<'a> {
    pub glyph: &'a str,
    pub title: &'a str,
    pub label: &'a str,
    pub index: &'a str,
    pub katakana: &'a str,
    pub footer: &'a str,
}

/// `render_cyber_card(size, glyph=, title=, label=, index=, katakana=, footer=)`: a 1:1 stylistic
/// match of the hand-made ghoul-cyber OS cards.
pub fn render_cyber_card(size: i64, spec: &CardSpec) -> Result<Image> {
    let scale = supersample(size, 8);
    let dim = size * scale;
    let df = dim as f64;
    let seed: u128 = format!("{}{}{}{}", spec.glyph, spec.title, spec.label, spec.index)
        .chars()
        .map(|c| u128::from(u32::from(c)))
        .sum();

    let grain = grain_layer(dim, seed)?;
    let mut card = Image::merge(Mode::Rgb, &[&grain, &grain, &grain])?.convert(Mode::Rgba)?;

    let mut glyph_layer = blank(dim, dim)?;
    let bx = [df * 0.29, df * 0.235, df * 0.71, df * 0.655];
    draw_card_glyph(&mut glyph_layer, spec.glyph, bx)?;
    let alpha = chops::multiply(&glyph_layer.getchannel(3)?, &distress_mask(dim, seed + 17)?)?;
    glyph_layer.putalpha(&alpha)?;
    card = alpha_composite(&card, &glyph_layer)?;

    let mut chrome = blank(dim, dim)?;
    {
        let mut draw = Draw::new(&mut chrome);
        bracket_frame(
            &mut draw,
            dim,
            round(df * 0.055),
            2.max(round(df * 0.008)),
            round(df * 0.115),
        )?;

        let title_font = find_font(None, 6.max(round(df * 0.048)))?;
        let label_font = find_font(None, 7.max(round(df * 0.070)))?;
        let index_font = find_font(None, 5.max(round(df * 0.040)))?;
        let tiny_font = find_font(None, 4.max(round(df * 0.026)))?;

        tracked_text(
            &mut draw,
            (df * 0.5, df * 0.145),
            spec.title,
            &title_font,
            &CARD_WHITE,
            round(df * 0.013),
            "mm",
        )?;
        tracked_text(
            &mut draw,
            (df * 0.5, df * 0.785),
            spec.label,
            &label_font,
            &CARD_WHITE,
            round(df * 0.020),
            "mm",
        )?;

        let rule = 1.max(round(df * 0.005));
        let y_rule = df * 0.695;
        line(
            &mut draw,
            &[(df * 0.20, y_rule), (df * 0.44, y_rule)],
            &CARD_WHITE,
            rule,
        )?;
        line(
            &mut draw,
            &[(df * 0.56, y_rule), (df * 0.80, y_rule)],
            &CARD_WHITE,
            rule,
        )?;
        let tick = df * 0.012;
        rect(
            &mut draw,
            (df * 0.47 - tick, y_rule - tick),
            (df * 0.47 + tick, y_rule + tick),
            None,
            Some(&CARD_WHITE),
            1.max(floordiv(rule, 2)),
        )?;
        ellipse(
            &mut draw,
            (df * 0.53 - tick, y_rule - tick),
            (df * 0.53 + tick, y_rule + tick),
            Some(&CARD_RED),
            None,
            1,
        )?;

        tracked_text(
            &mut draw,
            (df * 0.085, df * 0.895),
            spec.index,
            &index_font,
            &CARD_WHITE,
            round(df * 0.006),
            "lm",
        )?;
        line(
            &mut draw,
            &[(df * 0.20, df * 0.895), (df * 0.33, df * 0.895)],
            &CARD_DIM,
            1.max(floordiv(rule, 2)),
        )?;
        let barcode_x = df * 0.915;
        for step in 0..11i64 {
            let bar = 1.max(round(df * if step % 3 != 0 { 0.004 } else { 0.008 }));
            let x = barcode_x - (step * dim) as f64 * 0.014;
            rect(
                &mut draw,
                (x, df * 0.868),
                (x + bar as f64, df * 0.905),
                Some(&CARD_DIM),
                None,
                1,
            )?;
        }
        tracked_text(
            &mut draw,
            (df * 0.925, df * 0.935),
            spec.footer,
            &tiny_font,
            &CARD_DIM,
            round(df * 0.003),
            "rm",
        )?;

        if !spec.katakana.is_empty()
            && let Some(cjk_font) = find_cjk_font(5.max(round(df * 0.042)))
        {
            for (offset, ch) in spec.katakana.chars().enumerate() {
                draw.text(
                    (df * 0.865, df * (0.30 + offset as f64 * 0.062)),
                    &ch.to_string(),
                    Some(&CARD_DIM),
                    &cjk_font,
                    Some("mm"),
                    0.0,
                    None,
                )?;
            }
        }
    }

    card = alpha_composite(&card, &chrome)?;
    card = alpha_composite(&card, &scanline_layer(dim, 2.max(scale))?)?;
    lanczos(&card, size)
}

/// What one `_draw(draw, w, col)` closure of `render_cyber_icon` needs.
struct IconCtx<'a> {
    icon_type: &'a str,
    c: f64,
    r: f64,
    os_font: Option<&'a Font>,
}

impl IconCtx<'_> {
    /// `(c + dx * r, c + dy * r)`: exactly `(c - r * 0.7, ...)` of the original for a negative `dx`.
    fn q(&self, dx: f64, dy: f64) -> Pt {
        (self.c + dx * self.r, self.c + dy * self.r)
    }
}

/// The `_draw(draw, w, col)` closures of `render_cyber_icon`: one drawing pass of the icon in `col`.
fn draw_icon_shape(ctx: &IconCtx, draw: &mut Draw, w: i64, col: &[i32; 4]) -> Result<()> {
    let (c, r) = (ctx.c, ctx.r);
    let q = |dx: f64, dy: f64| ctx.q(dx, dy);
    let half = floordiv(w, 2);
    let col = &col[..];
    let icon_type = ctx.icon_type;
    match icon_type {
        "shell" => {
            line(draw, &[q(-0.7, -0.6), q(-0.1, -0.1)], col, w)?;
            line(draw, &[q(-0.1, -0.1), q(-0.7, 0.4)], col, w)?;
            line(draw, &[q(0.1, 0.4), q(0.8, 0.4)], col, w)?;
        }
        "about" => {
            ellipse(draw, q(-1.0, -1.0), q(1.0, 1.0), None, Some(col), w)?;
            ellipse(draw, q(-0.15, -0.6), q(0.15, -0.3), Some(col), None, 1)?;
            line(draw, &[(c, c - r * 0.1), (c, c + r * 0.55)], col, w)?;
            line(draw, &[q(-0.25, -0.1), (c, c - r * 0.1)], col, w)?;
            line(draw, &[q(-0.3, 0.55), q(0.3, 0.55)], col, w)?;
        }
        "exit" => {
            line(draw, &[q(-0.4, -0.8), q(0.6, -0.8)], col, w)?;
            line(draw, &[q(0.6, -0.8), q(0.6, 0.8)], col, w)?;
            line(draw, &[q(0.6, 0.8), q(-0.4, 0.8)], col, w)?;
            line(draw, &[(c - r * 0.7, c), (c + r * 0.2, c)], col, w)?;
            line(draw, &[q(-0.1, -0.3), (c + r * 0.2, c)], col, w)?;
            line(draw, &[q(-0.1, 0.3), (c + r * 0.2, c)], col, w)?;
        }
        "memtest" => {
            rect(draw, q(-0.85, -0.45), q(0.85, 0.45), None, Some(col), w)?;
            for i in -3..4 {
                let px = c + f64::from(i) * (r * 0.22);
                line(draw, &[(px, c + r * 0.45), (px, c + r * 0.65)], col, 2.max(half))?;
            }
            for i in -2..3 {
                let cx = c + f64::from(i) * (r * 0.32);
                rect(
                    draw,
                    (cx - r * 0.1, c - r * 0.25),
                    (cx + r * 0.1, c + r * 0.15),
                    None,
                    Some(col),
                    1.max(half),
                )?;
            }
        }
        "mok" => {
            let pts = [
                (c, c - r * 0.8),
                q(0.7, -0.5),
                q(0.7, 0.2),
                (c, c + r * 0.85),
                q(-0.7, 0.2),
                q(-0.7, -0.5),
            ];
            polygon(draw, &pts, None, Some(col), w)?;
            ellipse(draw, q(-0.2, -0.3), q(0.2, 0.1), None, Some(col), 2.max(half))?;
            line(draw, &[(c, c + r * 0.1), (c, c + r * 0.45)], col, w)?;
        }
        "netboot" => {
            ellipse(draw, q(-0.75, -0.75), q(0.75, 0.75), None, Some(col), w)?;
            ellipse(draw, q(-0.35, -0.75), q(0.35, 0.75), None, Some(col), 2.max(half))?;
            line(draw, &[(c - r * 0.75, c), (c + r * 0.75, c)], col, 2.max(half))?;
        }
        "part" => {
            rect(draw, q(-0.75, -0.75), q(0.75, 0.75), None, Some(col), w)?;
            line(draw, &[q(-0.1, -0.75), q(-0.1, 0.75)], col, w)?;
            line(draw, &[(c - r * 0.75, c), (c + r * 0.75, c)], col, 2.max(half))?;
        }
        "rescue" => {
            rect(draw, q(-0.8, -0.65), q(0.8, 0.65), None, Some(col), w)?;
            line(draw, &[q(-0.3, -0.65), q(-0.3, -0.85)], col, w)?;
            line(draw, &[q(0.3, -0.65), q(0.3, -0.85)], col, w)?;
            line(draw, &[q(-0.3, -0.85), q(0.3, -0.85)], col, w)?;
            line(draw, &[(c, c - r * 0.35), (c, c + r * 0.35)], col, w * 2)?;
            line(draw, &[(c - r * 0.35, c), (c + r * 0.35, c)], col, w * 2)?;
        }
        "fwupdate" => {
            rect(draw, q(-0.6, -0.6), q(0.6, 0.6), None, Some(col), w)?;
            line(draw, &[(c, c + r * 0.35), (c, c - r * 0.35)], col, w)?;
            line(draw, &[q(-0.3, -0.05), (c, c - r * 0.35)], col, w)?;
            line(draw, &[q(0.3, -0.05), (c, c - r * 0.35)], col, w)?;
            for off in [-0.35, 0.0, 0.35] {
                line(
                    draw,
                    &[(c + off * r, c - r * 0.6), (c + off * r, c - r * 0.8)],
                    col,
                    2.max(half),
                )?;
                line(
                    draw,
                    &[(c + off * r, c + r * 0.6), (c + off * r, c + r * 0.8)],
                    col,
                    2.max(half),
                )?;
            }
        }
        "hidden" => {
            arc(draw, q(-0.85, -0.5), q(0.85, 0.5), 200.0, 340.0, col, w)?;
            arc(draw, q(-0.85, -0.5), q(0.85, 0.5), 20.0, 160.0, col, w)?;
            ellipse(draw, q(-0.3, -0.3), q(0.3, 0.3), Some(col), None, 1)?;
            line(draw, &[q(-0.7, -0.6), q(0.7, 0.6)], col, w)?;
        }
        "bootorder" => {
            line(draw, &[q(-0.35, 0.6), q(-0.35, -0.6)], col, w)?;
            line(draw, &[q(-0.65, -0.2), q(-0.35, -0.6)], col, w)?;
            line(draw, &[q(-0.05, -0.2), q(-0.35, -0.6)], col, w)?;
            line(draw, &[q(0.35, -0.6), q(0.35, 0.6)], col, w)?;
            line(draw, &[q(0.05, 0.2), q(0.35, 0.6)], col, w)?;
            line(draw, &[q(0.65, 0.2), q(0.35, 0.6)], col, w)?;
        }
        "csr_rotate" => {
            arc(draw, q(-0.7, -0.7), q(0.7, 0.7), 45.0, 315.0, col, w)?;
            polygon(draw, &[q(0.4, -0.9), q(0.8, -0.6), q(0.3, -0.4)], Some(col), None, 1)?;
        }
        "arrow_left" | "arrow_right" => {
            let sign = if icon_type == "arrow_left" { -1.0 } else { 1.0 };
            line_curve(
                draw,
                &[
                    (c - sign * r * 0.30, c - r * 0.62),
                    (c + sign * r * 0.34, c),
                    (c - sign * r * 0.30, c + r * 0.62),
                ],
                col,
                w,
            )?;
            let tick = 2.max(floordiv(w, 3));
            for edge in [-1.0, 1.0] {
                let y = c + edge * r * 0.92;
                line(draw, &[(c - r * 0.55, y), (c - r * 0.25, y)], col, tick)?;
                line(draw, &[(c + r * 0.55, y), (c + r * 0.25, y)], col, tick)?;
            }
        }
        "os_unknown" => {
            rect(draw, q(-0.75, -0.75), q(0.75, 0.75), None, Some(col), w)?;
            ellipse(draw, q(-0.3, -0.55), q(0.3, -0.15), None, Some(col), w)?;
            line(draw, &[(c, c - r * 0.15), (c, c + r * 0.15)], col, w)?;
            ellipse(draw, q(-0.1, 0.35), q(0.1, 0.55), Some(col), None, 1)?;
        }
        t if t.starts_with("os_") => {
            let os_name: String = t[3..].to_uppercase().chars().take(3).collect();
            rect(draw, q(-0.85, -0.85), q(0.85, 0.85), None, Some(col), w)?;
            let font = ctx.os_font.expect("os font loaded for os_ icons");
            draw.text((c, c), &os_name, Some(col), font, Some("mm"), 0.0, None)?;
        }
        t if t.starts_with("vol_") => match &t[4..] {
            "external" => {
                // USB stick
                rect(draw, q(-0.42, -0.30), q(0.42, 0.90), None, Some(col), w)?;
                rect(draw, q(-0.30, -0.86), q(0.30, -0.30), None, Some(col), w)?;
                for offset in [-0.14, 0.14] {
                    line(
                        draw,
                        &[(c + offset * r, c - r * 0.74), (c + offset * r, c - r * 0.42)],
                        col,
                        w,
                    )?;
                }
            }
            "optical" => {
                // disc
                ellipse(draw, q(-0.86, -0.86), q(0.86, 0.86), None, Some(col), w)?;
                ellipse(draw, q(-0.22, -0.22), q(0.22, 0.22), None, Some(col), w)?;
                arc(draw, q(-0.58, -0.58), q(0.58, 0.58), 210.0, 285.0, col, 2.max(half))?;
            }
            "net" => {
                // globe with meridians
                ellipse(draw, q(-0.85, -0.85), q(0.85, 0.85), None, Some(col), w)?;
                ellipse(draw, q(-0.34, -0.85), q(0.34, 0.85), None, Some(col), w)?;
                line(draw, &[(c - r * 0.85, c), (c + r * 0.85, c)], col, w)?;
            }
            "efi" => {
                // chip with pins
                rect(draw, q(-0.55, -0.55), q(0.55, 0.55), None, Some(col), w)?;
                for offset in [-0.30, 0.0, 0.30] {
                    line(
                        draw,
                        &[(c + offset * r, c - r * 0.90), (c + offset * r, c - r * 0.55)],
                        col,
                        w,
                    )?;
                    line(
                        draw,
                        &[(c + offset * r, c + r * 0.55), (c + offset * r, c + r * 0.90)],
                        col,
                        w,
                    )?;
                    line(
                        draw,
                        &[(c - r * 0.90, c + offset * r), (c - r * 0.55, c + offset * r)],
                        col,
                        w,
                    )?;
                    line(
                        draw,
                        &[(c + r * 0.55, c + offset * r), (c + r * 0.90, c + offset * r)],
                        col,
                        w,
                    )?;
                }
            }
            _ => {
                // internal drive stack
                rect(draw, q(-0.85, -0.62), q(0.85, 0.02), None, Some(col), w)?;
                rect(draw, q(-0.85, 0.18), q(0.85, 0.82), None, Some(col), w)?;
                ellipse(draw, q(0.42, 0.42), q(0.62, 0.62), Some(col), None, 1)?;
            }
        },
        _ => {}
    }
    Ok(())
}

/// `render_cyber_icon(size, icon_type)`: procedural cyber neon icons for all standard rEFInd functions.
pub fn render_cyber_icon(size: i64, icon_type: &str) -> Result<Image> {
    let scale = supersample(size, 8);
    let dim = size * scale;
    let df = dim as f64;
    let mut glow = blank(dim, dim)?;
    let mut sharp = blank(dim, dim)?;

    let glow_color = [255, 0, 60, 150];
    let core_color = [245, 245, 245, 255];
    let accent_red = [255, 0, 60, 255];

    let c = df / 2.0;
    let r = df * 0.38;

    if icon_type == "mouse" {
        let pts: [Pt; 7] = [
            (c - r * 0.55, c - r * 0.85),
            (c + r * 0.45, c + r * 0.15),
            (c - r * 0.02, c + r * 0.18),
            (c + r * 0.22, c + r * 0.85),
            (c - r * 0.02, c + r * 0.95),
            (c - r * 0.26, c + r * 0.3),
            (c - r * 0.55, c + r * 0.55),
        ];
        let grown: Vec<Pt> = pts
            .iter()
            .map(|&(x, y)| (x + (x - c) * 0.05, y + (y - c) * 0.05))
            .collect();
        polygon(&mut Draw::new(&mut glow), &grown, Some(&glow_color), None, 1)?;
        let mut d = Draw::new(&mut sharp);
        polygon(&mut d, &pts, Some(&core_color), None, 1)?;
        line(
            &mut d,
            &[(c - r * 0.02, c + r * 0.18), (c + r * 0.22, c + r * 0.85)],
            &accent_red,
            2.max(round(df * 0.02)),
        )?;
    } else {
        let known_os = icon_type.starts_with("os_") && icon_type != "os_unknown";
        let os_font = if known_os {
            Some(find_font(None, round(df * 0.28))?)
        } else {
            None
        };
        let ctx = IconCtx {
            icon_type,
            c,
            r,
            os_font: os_font.as_ref(),
        };
        let width = match icon_type {
            "shell" => round(df * 0.04),
            "about" | "exit" | "mok" | "netboot" | "part" | "rescue" | "fwupdate" | "hidden" | "bootorder"
            | "csr_rotate" | "os_unknown" => round(df * 0.035),
            "memtest" => round(df * 0.03),
            "arrow_left" | "arrow_right" => round(df * 0.055),
            t if t.starts_with("os_") => round(df * 0.035),
            t if t.starts_with("vol_") => round(df * 0.055),
            _ => 0,
        };
        let known = width != 0;
        if known {
            // draw_all(fn, width)
            draw_icon_shape(&ctx, &mut Draw::new(&mut glow), width + round(df * 0.016), &glow_color)?;
            draw_icon_shape(&ctx, &mut Draw::new(&mut sharp), width, &core_color)?;
        }
    }

    glow = filter::gaussian_blur(&glow, 1.max(round(df * 0.014)) as f64)?;
    lanczos(&alpha_composite(&glow, &sharp)?, size)
}
