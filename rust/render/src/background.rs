//! The full-screen artwork: `render_background` and the skin helpers around it.

use crate::assets::read_rgba;
use crate::error::{Result, ThemeError};
use crate::fonts::{find_cjk_font, find_font};
use crate::options::{Opts, accent_of, default_options, hud_text_lines};
use crate::pyrandom::Random;
use crate::types::{HardwareInfo, NAV_ENTER, NAV_LEFT, NAV_RIGHT, Resolution, Skin};
use crate::util::{Pt, ipt, line, rect, round};
use pilkit::draw::{Draw, hex_color};
use pilkit::font::Font;
use pilkit::{Image, Mode, Resample, chops, enhance, filter, ops};
use serde_json::Value;
use std::path::Path;

pub const SKIN_ART_SCALE: f64 = 0.84;

/// `_pin_art_to_corners(base, scale)`: shrink a skin's two corner pieces toward their own corners.
pub fn pin_art_to_corners(base: &Image, scale: f64) -> Result<Image> {
    let (width, height) = (base.width as i64, base.height as i64);
    let half = width / 2;
    let size = (round(half as f64 * scale), round(height as f64 * scale));
    let resize =
        |im: &Image| -> Result<Image> { Ok(im.resize(size.0 as usize, size.1 as usize, Resample::Lanczos, None)?) };
    let left = resize(&base.crop([0, 0, half as i32, height as i32])?)?;
    let right = resize(&base.crop([half as i32, 0, width as i32, height as i32])?)?;
    let mut pinned = Image::new(Mode::Rgba, base.width, base.height, &[0, 0, 0, 255])?;
    pinned.alpha_composite_at(&left, (0, (height - size.1) as i32))?;
    pinned.alpha_composite_at(&right, ((width - size.0) as i32, 0))?;
    Ok(pinned)
}

/// `_darken_ui_zones(base, strength)`: dim a skin's artwork where rEFInd draws cards, tools, text.
pub fn darken_ui_zones(base: &Image, strength: f64) -> Result<Image> {
    if strength <= 0.0 {
        return Ok(base.clone());
    }
    let level = |dimmed: i32| -> i32 { round(255.0 - f64::from(255 - dimmed) * strength) as i32 };
    let mut mask = Image::new(Mode::L, 192, 108, &[255])?;
    {
        let mut draw = Draw::new(&mut mask);
        // hardware readout, OS cards, tool row + nav bar
        draw.rectangle(&[0.0, 0.0, 96.0, 29.0], Some(&[level(60)]), None, 1)?;
        draw.rectangle(&[25.0, 29.0, 167.0, 76.0], Some(&[level(55)]), None, 1)?;
        draw.rectangle(&[48.0, 76.0, 144.0, 108.0], Some(&[level(80)]), None, 1)?;
    }
    let mask = filter::gaussian_blur(&mask, 6.0)?.resize(base.width, base.height, Resample::Bicubic, None)?;
    let alpha = base.getchannel(3)?;
    let mut dimmed = chops::multiply(
        &base.convert(Mode::Rgb)?,
        &Image::merge(Mode::Rgb, &[&mask, &mask, &mask])?,
    )?
    .convert(Mode::Rgba)?;
    dimmed.putalpha(&alpha)?;
    Ok(dimmed)
}

fn text_or<'a>(custom: &'a str, fallback: &'a str) -> &'a str {
    if custom.is_empty() { fallback } else { custom }
}

/// `_draw_skin_hud(canvas, skin, font_path, options, accent)`: procedural HUD (title bar, tagline,
/// kanji column, decorations) on a 3840x2160 grid scaled to the canvas.
pub fn draw_skin_hud(
    canvas: &mut Image,
    skin: &Skin,
    font_path: Option<&Path>,
    options: &Value,
    accent: [u8; 3],
) -> Result<()> {
    let opts = Opts(options);
    let (width, height) = (canvas.width as f64, canvas.height as f64);
    let (sx, sy) = (width / 3840.0, height / 2160.0);
    let pt = |x: f64, y: f64| -> Pt { ipt((round(x * sx), round(y * sy))) };

    let accent = [i32::from(accent[0]), i32::from(accent[1]), i32::from(accent[2]), 255];
    let white = [228, 228, 232, 255];
    let grey = [140, 140, 146, 255];
    let line_w = 1.max(round(2.0 * sy));
    let title_font = find_font(font_path, 14.max(round(40.0 * sy)))?;
    let title = text_or(opts.str("hud.title_text"), &skin.title);
    let tagline = if opts.truthy("hud.tagline") {
        text_or(opts.str("hud.tagline_text"), &skin.tagline)
    } else {
        ""
    };
    let kanji = if opts.truthy("hud.kanji") {
        text_or(opts.str("hud.kanji_text"), &skin.kanji)
    } else {
        ""
    };

    // soft dark plates keep the right-hand HUD text legible over the artwork
    let mut plate = Image::new(Mode::Rgba, canvas.width, canvas.height, &[0, 0, 0, 0])?;
    {
        let mut plate_draw = Draw::new(&mut plate);
        let tagline_w = if tagline.is_empty() {
            0.0
        } else {
            title_font.getlength(tagline)? / sx
        };
        if tagline_w != 0.0 {
            rect(
                &mut plate_draw,
                pt(3726.0 - tagline_w, 24.0),
                pt(3790.0, 104.0),
                Some(&[0, 0, 0, 200]),
                None,
                1,
            )?;
        }
        if !kanji.is_empty() {
            let kanji_end = 200 + 92 * kanji.chars().count() as i64 + 90;
            rect(
                &mut plate_draw,
                pt(3680.0, 150.0),
                pt(3800.0, kanji_end as f64),
                Some(&[0, 0, 0, 180]),
                None,
                1,
            )?;
        }
    }
    canvas.alpha_composite(&filter::gaussian_blur(&plate, 2.max(round(14.0 * sx)) as f64)?)?;

    let mut draw = Draw::new(canvas);
    let small_font = find_font(font_path, 12.max(round(26.0 * sy)))?;
    if opts.truthy("hud.title") {
        let xy = pt(84.0, 52.0);
        draw.text(
            xy,
            &format!("0x0000_BOOT // {title}"),
            Some(&white),
            &title_font,
            None,
            0.0,
            None,
        )?;
    }
    if !tagline.is_empty() {
        draw.text(
            pt(3756.0, 52.0),
            tagline,
            Some(&white),
            &title_font,
            Some("ra"),
            0.0,
            None,
        )?;
    }

    if opts.truthy("hud.decorations") {
        // title rule with center cross, dotted marker and accent tab
        line(&mut draw, &[pt(84.0, 124.0), pt(3756.0, 124.0)], &grey, line_w)?;
        line(&mut draw, &[pt(1920.0, 106.0), pt(1920.0, 142.0)], &white, line_w)?;
        for dx in [0.0, 16.0, 32.0] {
            rect(
                &mut draw,
                pt(2860.0 + dx, 118.0),
                pt(2868.0 + dx, 130.0),
                Some(&white),
                None,
                1,
            )?;
        }
        rect(&mut draw, pt(84.0, 142.0), pt(104.0, 150.0), Some(&grey), None, 1)?;
        rect(&mut draw, pt(120.0, 142.0), pt(184.0, 150.0), Some(&accent), None, 1)?;
        rect(&mut draw, pt(3726.0, 114.0), pt(3756.0, 126.0), Some(&white), None, 1)?;
        // left and right rulers
        line(&mut draw, &[pt(150.0, 700.0), pt(150.0, 1010.0)], &grey, line_w)?;
        for ty in (716..1010).step_by(42) {
            line(&mut draw, &[pt(140.0, ty as f64), pt(160.0, ty as f64)], &grey, line_w)?;
        }
        draw.text(pt(84.0, 640.0), "SYS_01", Some(&grey), &small_font, None, 0.0, None)?;
        line(&mut draw, &[pt(3712.0, 860.0), pt(3712.0, 1480.0)], &grey, line_w)?;
        for ty in (880..1480).step_by(56) {
            rect(
                &mut draw,
                pt(3700.0, ty as f64),
                pt(3724.0, (ty + 20) as f64),
                None,
                Some(&grey),
                line_w,
            )?;
        }
        // corner brackets framing the whole screen
        let arm = 90.0;
        for (cx, cy, hx, vy) in [
            (40.0, 40.0, 1.0, 1.0),
            (3800.0, 40.0, -1.0, 1.0),
            (40.0, 2120.0, 1.0, -1.0),
            (3800.0, 2120.0, -1.0, -1.0),
        ] {
            line(&mut draw, &[pt(cx, cy), pt(cx + hx * arm, cy)], &grey, line_w)?;
            line(&mut draw, &[pt(cx, cy), pt(cx, cy + vy * arm)], &grey, line_w)?;
        }
    }

    // vertical kanji column on the right edge, closed by an accent tab
    if !kanji.is_empty() {
        let cjk_font = find_cjk_font(16.max(round(54.0 * sy)));
        let mut y = 200i64;
        if let Some(cjk_font) = &cjk_font {
            for glyph in kanji.chars() {
                draw.text(
                    pt(3740.0, y as f64),
                    &glyph.to_string(),
                    Some(&white),
                    cjk_font,
                    Some("ma"),
                    0.0,
                    None,
                )?;
                y += 92;
            }
        }
        rect(
            &mut draw,
            pt(3722.0, (y + 12) as f64),
            pt(3758.0, (y + 18) as f64),
            Some(&accent),
            None,
            1,
        )?;
        draw.text(
            pt(3740.0, (y + 34) as f64),
            "v1.0",
            Some(&accent),
            &small_font,
            Some("ma"),
            0.0,
            None,
        )?;
    }
    Ok(())
}

/// `ellipsize(draw, text, font, max_width)`.
pub fn ellipsize(draw: &Draw, text: &str, font: &Font, max_width: i64) -> Result<String> {
    let limit = max_width as f64;
    if draw.textlength(text, font)? <= limit {
        return Ok(text.to_string());
    }
    let suffix = "…";
    let mut shortened = text.to_string();
    while !shortened.is_empty() && draw.textlength(&format!("{shortened}{suffix}"), font)? > limit {
        shortened.pop();
    }
    Ok(shortened + suffix)
}

/// The keyword arguments of `render_background`.
#[derive(Default)]
pub struct BackgroundArgs<'a> {
    pub font_path: Option<&'a Path>,
    pub overlay_path: Option<&'a Path>,
    pub effect_path: Option<&'a Path>,
    pub skin: Option<&'a Skin>,
    pub options: Option<&'a Value>,
}

/// Opens `path` fitted to the target size (`ImageOps.fit(exif_transpose(img).convert("RGBA"), size)`).
fn fit_image(path: &Path, width: usize, height: usize) -> std::result::Result<Image, pilkit::Error> {
    ops::fit(&read_rgba(path)?, width, height, Resample::Lanczos)
}

/// `render_background(source, resolution, hardware, font_path, ...)`: the full-screen artwork with HUD
/// overlay, glitch effects and the typewriter-style hardware readout.
pub fn render_background(
    source: &Path,
    resolution: Resolution,
    hardware: &HardwareInfo,
    args: &BackgroundArgs,
) -> Result<Image> {
    let font_path = args.font_path;
    let default;
    let options: &Value = match args.options {
        Some(o) => o,
        None => {
            default = default_options()?;
            &default
        }
    };
    let opts = Opts(options);
    let (target_w, target_h) = (resolution.width, resolution.height);
    let accent = accent_of(options, args.skin)?;
    let accent_hex = format!("#{:02X}{:02X}{:02X}", accent[0], accent[1], accent[2]);

    // --- Layer 1: base background ---
    let mut base =
        fit_image(source, target_w as usize, target_h as usize).map_err(|e| ThemeError::CannotOpenBackground {
            path: source.to_path_buf(),
            reason: e.to_string(),
        })?;
    if let Some(skin) = args.skin {
        base = darken_ui_zones(
            &pin_art_to_corners(&base, opts.f64("layout.art_scale"))?,
            opts.f64("layout.ui_dim"),
        )?;
        let brightness = if opts.truthy("layout.art_brightness") {
            opts.f64("layout.art_brightness")
        } else {
            skin.art_brightness
        };
        if brightness != 1.0 {
            base = enhance::brightness(&base, brightness)?;
        }
    } else if opts.truthy("layout.art_brightness") {
        base = enhance::brightness(&base, opts.f64("layout.art_brightness"))?;
    }

    let mut canvas = Image::new(Mode::Rgba, base.width, base.height, &[0, 0, 0, 255])?;
    canvas.alpha_composite(&base)?;
    canvas.putpixel(0, 0, &[0, 0, 0, 255])?;
    let procedural_hud = args.skin.is_some() || args.overlay_path.is_none();
    if procedural_hud {
        let ghoul = Skin::ghoul_hud();
        draw_skin_hud(&mut canvas, args.skin.unwrap_or(&ghoul), font_path, options, accent)?;
    }

    // --- Layer 2: HUD overlay (white text, skull, eye art) ---
    if let Some(overlay_path) = args.overlay_path
        && let Ok(overlay_rgba) = fit_image(overlay_path, target_w as usize, target_h as usize)
    {
        // the overlay is optional: skip it if unreadable
        let _ = canvas.alpha_composite(&overlay_rgba);
    }

    // --- Layer 3: hardware spec, typewriter style ---
    let scale_h = target_h as f64 / 2160.0;
    let scale_w = target_w as f64 / 3840.0;
    let font_size = 14.max(round(24.0 * scale_h));
    let hud_font = find_font(font_path, font_size)?;
    let x_start = round(175.0 * scale_w);
    let step = 72;
    let lines = hud_text_lines(hardware, options)?;
    for (index, text) in lines.iter().enumerate() {
        let y = round((168 + index as i64 * step) as f64 * scale_h);
        let mut draw = Draw::new(&mut canvas);
        let shown = ellipsize(&draw, text, &hud_font, target_w / 2)?;
        draw.text(
            (x_start as f64, y as f64),
            &shown,
            Some(&hex_color("#E4E4E4", Mode::Rgba)?),
            &hud_font,
            None,
            0.0,
            None,
        )?;
        if procedural_hud {
            draw.text(
                (round(104.0 * scale_w) as f64, y as f64),
                ">",
                Some(&[140, 140, 146, 255]),
                &hud_font,
                None,
                0.0,
                None,
            )?;
        }
    }

    // active typing line with a glowing accent cursor
    if opts.truthy("hud.status_line") {
        let c_y = round((168 + lines.len() as i64 * step) as f64 * scale_h);
        let init_text = opts.str("hud.status_text");
        let mut draw = Draw::new(&mut canvas);
        draw.text(
            (x_start as f64, c_y as f64),
            init_text,
            Some(&hex_color("#EFEFEF", Mode::Rgba)?),
            &hud_font,
            None,
            0.0,
            None,
        )?;
        let c_len = draw.textlength(init_text, &hud_font)?;
        let cur_h = 16.max(round(24.0 * scale_h));
        let cur_w = 10.max(round(16.0 * scale_w));
        let left = x_start as f64 + c_len + 8.0;
        draw.rectangle(
            &[
                left,
                (c_y + 4) as f64,
                x_start as f64 + c_len + 8.0 + cur_w as f64,
                (c_y + 4 + cur_h) as f64,
            ],
            Some(&hex_color(&accent_hex, Mode::Rgba)?),
            None,
            1,
        )?;
    }

    // --- Layer 4: glitch/noise effect overlay (screen blend) ---
    if let Some(effect_path) = args.effect_path
        && opts.truthy("hud.glitch")
    {
        // the effect is optional: skip it if unreadable
        let _ = (|| -> Result<()> {
            let effect_rgba = fit_image(effect_path, target_w as usize, target_h as usize)?;
            // boost brightness so the subtle noise is visible
            let boosted = enhance::brightness(&effect_rgba, 3.5)?;
            let bands = boosted.split();
            // ~45% alpha: visible but not overwhelming noise
            let table: Vec<u8> = (0..=255u32)
                .map(|x| ((f64::from(x) * 0.45) as u32).min(255) as u8)
                .collect();
            let a = bands[3].point(&table)?;
            canvas.alpha_composite(&Image::merge(Mode::Rgba, &[&bands[0], &bands[1], &bands[2], &a])?)?;
            Ok(())
        })();
    }

    // --- Layer 5: procedural scanlines and glitch bars ---
    let mut scanline_overlay = Image::new(Mode::Rgba, target_w as usize, target_h as usize, &[0, 0, 0, 0])?;
    {
        let mut scan_draw = Draw::new(&mut scanline_overlay);
        if opts.truthy("hud.scanlines") {
            for y_pos in (0..target_h).step_by(4) {
                line(
                    &mut scan_draw,
                    &[(0.0, y_pos as f64), (target_w as f64, y_pos as f64)],
                    &[0, 0, 0, 18],
                    1,
                )?;
            }
        }
        if opts.truthy("hud.glitch") {
            let mut rng = Random::new(42); // deterministic so it's reproducible
            for _ in 0..35 {
                let gy = rng.randint(0, target_h - 1);
                let gx = rng.randint(0, 1.max(target_w - 200));
                let gw = rng.randint(40, 250);
                let brightness = rng.choice(&[20, 25, 30, 35, 40]);
                let alpha = rng.randint(30, 80) as i32;
                rect(
                    &mut scan_draw,
                    (gx as f64, gy as f64),
                    ((gx + gw) as f64, (gy + 1) as f64),
                    Some(&[brightness, brightness, brightness, alpha]),
                    None,
                    1,
                )?;
            }
            // accent glitch bars
            for _ in 0..8 {
                let gy = rng.randint(0, target_h - 1);
                let gx = rng.randint(0, 1.max(target_w - 100));
                let gw = rng.randint(20, 120);
                let alpha = rng.randint(15, 50) as i32;
                rect(
                    &mut scan_draw,
                    (gx as f64, gy as f64),
                    ((gx + gw) as f64, (gy + 1) as f64),
                    Some(&[i32::from(accent[0]), i32::from(accent[1]), i32::from(accent[2]), alpha]),
                    None,
                    1,
                )?;
            }
        }
    }
    canvas.alpha_composite(&scanline_overlay)?;

    // --- Layer 6: navigation bar ---
    if opts.truthy("hud.nav_bar") {
        let mut draw = Draw::new(&mut canvas);
        let mut nav_size = 14.max(round(20.0 * scale_h.max(0.75)));
        let mut nav_font = find_font(font_path, nav_size)?;
        let segments = [NAV_LEFT, NAV_ENTER, NAV_RIGHT];
        let measure = |draw: &Draw, font: &Font| -> Result<f64> {
            let mut total = 0.0;
            for s in segments {
                total += draw.textlength(s, font)?;
            }
            Ok(total)
        };
        let mut total = measure(&draw, &nav_font)?;
        while nav_size > 10 && total > (resolution.width - 140) as f64 {
            nav_size -= 1;
            nav_font = find_font(font_path, nav_size)?;
            total = measure(&draw, &nav_font)?;
        }
        if total <= (resolution.width - 40) as f64 {
            // never fail a build over the hint bar
            let mut x = (resolution.width as f64 - total) / 2.0;
            let y = resolution.height - round(70.0 * scale_h.max(0.6));
            let colors = ["#DCDCDC", accent_hex.as_str(), "#DCDCDC"];
            for (segment, color) in segments.iter().zip(colors) {
                draw.text(
                    (x, y as f64),
                    segment,
                    Some(&hex_color(color, Mode::Rgba)?),
                    &nav_font,
                    None,
                    0.0,
                    None,
                )?;
                x += draw.textlength(segment, &nav_font)?;
            }
        }
    }
    Ok(canvas)
}
