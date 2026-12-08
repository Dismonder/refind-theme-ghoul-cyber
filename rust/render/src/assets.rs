//! Asset discovery and the image helpers around it: `discover_assets`, `open_rgba`, `crop_square`,
//! `resize_asset`, `load_ai_icon`, `tool_card`, `recolor_accent`.

use crate::error::{Result, ThemeError};
use crate::types::{ASSET_STEMS, IMAGE_SUFFIXES, OPTIONAL_ASSET_STEMS, resolve};
use crate::util::round;
use pilkit::draw::Draw;
use pilkit::{Image, Mode, Resample, chops, codec, ops};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `discover_assets(source_dir)`: each required exact asset stem, without arbitrary tie-breaking.
pub fn discover_assets(source_dir: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let source_dir = resolve(source_dir);
    if !source_dir.is_dir() {
        return Err(ThemeError::SourceDirMissing(source_dir));
    }
    let all_stems: Vec<&str> = ASSET_STEMS.iter().chain(OPTIONAL_ASSET_STEMS.iter()).copied().collect();
    let mut by_stem: BTreeMap<&str, Vec<PathBuf>> = all_stems.iter().map(|s| (*s, Vec::new())).collect();
    for entry in std::fs::read_dir(&source_dir)? {
        let path = entry?.path();
        let key = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let suffix = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        if path.is_file()
            && IMAGE_SUFFIXES.contains(&suffix.as_str())
            && let Some(list) = by_stem.get_mut(key.as_str())
        {
            list.push(path);
        }
    }
    for stem in &all_stems {
        let matches = &by_stem[stem];
        if matches.is_empty() && ASSET_STEMS.contains(stem) {
            return Err(ThemeError::MissingAsset {
                stem: (*stem).into(),
                dir: source_dir,
            });
        }
        if matches.len() > 1 {
            let mut names: Vec<String> = matches
                .iter()
                .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
                .collect();
            names.sort();
            return Err(ThemeError::MultipleAssets {
                stem: (*stem).into(),
                names: names.join(", "),
            });
        }
    }
    Ok(by_stem
        .into_iter()
        .filter_map(|(stem, mut paths)| (!paths.is_empty()).then(|| (stem.to_string(), paths.remove(0))))
        .collect())
}

/// `_clear_edge_white(image)`: flood-clear bright pixels connected to an image edge.
fn clear_edge_white(image: &Image) -> Image {
    let mut rgba = image.clone();
    let (width, height) = (rgba.width, rgba.height);
    let mut stack: Vec<(usize, usize)> = Vec::new();
    stack.extend((0..width).map(|x| (x, 0)));
    stack.extend((0..width).map(|x| (x, height - 1)));
    stack.extend((0..height).map(|y| (0, y)));
    stack.extend((0..height).map(|y| (width - 1, y)));
    let mut seen = vec![false; width * height];
    while let Some((x, y)) = stack.pop() {
        if seen[y * width + x] {
            continue;
        }
        seen[y * width + x] = true;
        let i = (y * width + x) * 4;
        let (red, green, blue, alpha) = (rgba.data[i], rgba.data[i + 1], rgba.data[i + 2], rgba.data[i + 3]);
        if alpha == 0 || red.min(green).min(blue) < 232 {
            continue;
        }
        rgba.data[i + 3] = 0;
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x + 1 < width {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y + 1 < height {
            stack.push((x, y + 1));
        }
    }
    rgba
}

/// `Image.open(path)` + `exif_transpose` + `convert("RGBA")`.
pub fn read_rgba(path: &Path) -> std::result::Result<Image, pilkit::Error> {
    let loaded = codec::open_rgba(path)?;
    ops::exif_transpose(&loaded.image, loaded.exif_orientation)
}

fn alpha_is_opaque(image: &Image) -> Result<bool> {
    Ok(image.getchannel(3)?.getextrema()? == (255, 255))
}

/// `open_rgba(path, selection_frame=...)`: an asset in corrected RGBA form without edge backgrounds.
pub fn open_rgba(path: &Path, selection_frame: bool) -> Result<Image> {
    let mut rgba = read_rgba(path).map_err(|e| ThemeError::CannotOpenImage {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    if alpha_is_opaque(&rgba)? {
        rgba = clear_edge_white(&rgba);
    }
    if selection_frame && alpha_is_opaque(&rgba)? {
        let luminance = ops::grayscale(&rgba)?;
        let table: Vec<u8> = (0..=255i32)
            .map(|v| if v <= 8 { 0 } else { ((v - 8) * 9).min(255) as u8 })
            .collect();
        let alpha = luminance.point(&table)?;
        rgba.putalpha(&alpha)?;
    }
    Ok(rgba)
}

/// `meaningful_bbox(image)`: visible content, ignoring isolated edge-noise pixels.
pub fn meaningful_bbox(image: &Image) -> Result<[i32; 4]> {
    let alpha = image.getchannel(3)?;
    let (width, height) = (image.width, image.height);
    let mut rows = vec![0usize; height];
    let mut cols = vec![0usize; width];
    for y in 0..height {
        for x in 0..width {
            if alpha.data[y * width + x] > 8 {
                rows[y] += 1;
                cols[x] += 1;
            }
        }
    }
    let min_row_pixels = 2.max(width / 200);
    let min_col_pixels = 2.max(height / 200);
    let active_rows: Vec<usize> = (0..height).filter(|&i| rows[i] >= min_row_pixels).collect();
    let active_cols: Vec<usize> = (0..width).filter(|&i| cols[i] >= min_col_pixels).collect();
    let (Some(r0), Some(r1), Some(c0), Some(c1)) = (
        active_rows.first(),
        active_rows.last(),
        active_cols.first(),
        active_cols.last(),
    ) else {
        return Err(ThemeError::NoVisibleContent);
    };
    Ok([*c0 as i32, *r0 as i32, *c1 as i32 + 1, *r1 as i32 + 1])
}

/// `crop_square(image)`: crop around meaningful content and expand the shorter axis to a square.
pub fn crop_square(image: &Image) -> Result<Image> {
    let [left, top, right, bottom] = meaningful_bbox(image)?;
    let (content_width, content_height) = (right - left, bottom - top);
    let side = content_width.max(content_height);
    let center_x = f64::from(left + right) / 2.0;
    let center_y = f64::from(top + bottom) / 2.0;
    let square_left = round(center_x - f64::from(side) / 2.0) as i32;
    let square_top = round(center_y - f64::from(side) / 2.0) as i32;
    Ok(image.crop([square_left, square_top, square_left + side, square_top + side])?)
}

/// `resize_asset(path, size, selection_frame=...)`.
pub fn resize_asset(path: &Path, size: i64, selection_frame: bool) -> Result<Image> {
    let image = crop_square(&open_rgba(path, selection_frame)?)?;
    Ok(image.resize(size as usize, size as usize, Resample::Lanczos, None)?)
}

/// `_frame_bbox(img)`: bounding box of a card's frame: rows/columns that stay bright for a long
/// stretch. Scattered noise never qualifies.
pub fn frame_bbox(img: &Image) -> Result<Option<[i32; 4]>> {
    let rgba = img.convert(Mode::Rgba)?;
    let table_l: Vec<u8> = (0..=255u32).map(|v| if v > 90 { 255 } else { 0 }).collect();
    let table_a: Vec<u8> = (0..=255u32).map(|v| if v > 128 { 255 } else { 0 }).collect();
    let luminance = rgba.convert(Mode::L)?.point(&table_l)?;
    let opaque = rgba.getchannel(3)?.point(&table_a)?;
    let bright = chops::multiply(&luminance, &opaque)?;
    let rows = bright.resize(1, bright.height, Resample::Box, None)?.data;
    let cols = bright.resize(bright.width, 1, Resample::Box, None)?.data;
    let threshold = 255.0 * 0.25;
    let line_rows: Vec<usize> = (0..rows.len()).filter(|&y| f64::from(rows[y]) >= threshold).collect();
    let line_cols: Vec<usize> = (0..cols.len()).filter(|&x| f64::from(cols[x]) >= threshold).collect();
    if line_rows.len() >= 2 && line_cols.len() >= 2 {
        return Ok(Some([
            line_cols[0] as i32,
            line_rows[0] as i32,
            *line_cols.last().unwrap() as i32 + 1,
            *line_rows.last().unwrap() as i32 + 1,
        ]));
    }
    Ok(bright.getbbox())
}

pub const TOOL_CARD_FILL: [i32; 4] = [5, 5, 7, 255];
pub const TOOL_FRAME_COLOR: [i32; 4] = [236, 236, 236, 255];
/// `TOOL_FRAME`: fractions of the tile size.
const TOOL_FRAME: [(&str, f64); 8] = [
    ("inset", 0.03),
    ("line", 0.005),
    ("bracket", 0.018),
    ("bracket_len", 0.11),
    ("inner_gap", 0.026),
    ("inner_len", 0.075),
    ("band", 0.07),
    ("radius", 0.025),
];

/// `tool_card(image, size)`: crop a tool icon to its card, drop the artwork's own frame and draw the
/// shared `TOOL_FRAME`.
pub fn tool_card(image: &Image, size: i64) -> Result<Image> {
    let mut art = image.convert(Mode::Rgba)?;
    if let Some(bx) = frame_bbox(&art)?
        && f64::from(bx[2] - bx[0]) > art.width as f64 * 0.5
        && f64::from(bx[3] - bx[1]) > art.height as f64 * 0.5
    {
        art = art.crop(bx)?;
    }
    let work = size * 4;
    let f = |key: &str| -> i64 {
        let value = TOOL_FRAME
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        1.max(round(work as f64 * value))
    };
    let mut body = Image::new(Mode::Rgba, work as usize, work as usize, &TOOL_CARD_FILL)?;
    body.alpha_composite(&art.resize(work as usize, work as usize, Resample::Lanczos, None)?)?;
    let band = f("band");
    {
        let mut draw = Draw::new(&mut body);
        for r in [
            (0, 0, work, band),
            (0, work - band, work, work),
            (0, 0, band, work),
            (work - band, 0, work, work),
        ] {
            // the artwork's own frame goes away
            draw.rectangle(
                &[r.0 as f64, r.1 as f64, r.2 as f64, r.3 as f64],
                Some(&TOOL_CARD_FILL),
                None,
                1,
            )?;
        }
        let (i, last) = (f("inset"), work - 1 - f("inset"));
        draw.rectangle(
            &[i as f64, i as f64, last as f64, last as f64],
            None,
            Some(&TOOL_FRAME_COLOR),
            f("line") as i32,
        )?;
        let (t, length, gap, inner) = (f("bracket"), f("bracket_len"), f("inner_gap"), f("inner_len"));
        for (x, y, sx, sy) in [(i, i, 1, 1), (last, i, -1, 1), (i, last, 1, -1), (last, last, -1, -1)] {
            let mut rect = |x0: i64, y0: i64, x1: i64, y1: i64| -> Result<()> {
                Ok(draw.rectangle(
                    &[
                        x0.min(x1) as f64,
                        y0.min(y1) as f64,
                        x0.max(x1) as f64,
                        y0.max(y1) as f64,
                    ],
                    Some(&TOOL_FRAME_COLOR),
                    None,
                    1,
                )?)
            };
            rect(x, y, x + sx * length, y + sy * t)?; // thick corner bracket
            rect(x, y, x + sx * t, y + sy * length)?;
            let (gx, gy) = (x + sx * gap, y + sy * gap); // thin inner corner
            rect(gx, gy, gx + sx * inner, gy + sy * f("line"))?;
            rect(gx, gy, gx + sx * f("line"), gy + sy * inner)?;
        }
    }
    let mut mask = Image::new(Mode::L, work as usize, work as usize, &[0])?;
    Draw::new(&mut mask).rounded_rectangle(
        &[0.0, 0.0, (work - 1) as f64, (work - 1) as f64],
        f("radius") as f64,
        Some(&[255]),
        None,
        1,
    )?;
    let mut card = Image::new(Mode::Rgba, work as usize, work as usize, &[0, 0, 0, 0])?;
    card.paste_image(&body, (0, 0), Some(&mask))?;
    Ok(card.resize(size as usize, size as usize, Resample::Lanczos, None)?)
}

/// `load_ai_icon(name, size)`: `ai_icons/<name>.png|jpg|jpeg` as an RGBA `size` x `size` card with the
/// background flood-filled to transparency, or `None` when there is no (readable) file.
pub fn load_ai_icon(ai_icon_dir: &Path, name: &str, size: i64) -> Result<Option<Image>> {
    let Some(candidate) = [".png", ".jpg", ".jpeg"]
        .iter()
        .map(|s| ai_icon_dir.join(format!("{name}{s}")))
        .find(|p| p.exists())
    else {
        return Ok(None);
    };
    let Ok(img) = read_rgba(&candidate) else {
        return Ok(None);
    };
    // crop to square center
    let (w, h) = (img.width as i32, img.height as i32);
    let side = w.min(h);
    let left = (w - side).div_euclid(2);
    let top = (h - side).div_euclid(2);
    let img = img.crop([left, top, left + side, top + side])?;
    // work at 4x resolution for clean antialiased edges
    let work_size = (size * 4) as usize;
    let mut img = img.resize(work_size, work_size, Resample::Lanczos, None)?;

    // flood-fill background removal from all 4 corners
    let (ww, hh) = (img.width, img.height);
    let px = |img: &Image, x: usize, y: usize| -> [u8; 4] {
        let i = (y * ww + x) * 4;
        [img.data[i], img.data[i + 1], img.data[i + 2], img.data[i + 3]]
    };
    let corner_samples = [
        px(&img, 1, 1),
        px(&img, ww - 2, 1),
        px(&img, 1, hh - 2),
        px(&img, ww - 2, hh - 2),
    ];
    let mut total = 0.0f64;
    for c in &corner_samples {
        total += 0.299 * f64::from(c[0]) + 0.587 * f64::from(c[1]) + 0.114 * f64::from(c[2]);
    }
    let avg_lum = total / corner_samples.len() as f64;
    // if corners are bright -> white bg; if dark -> black bg
    let is_light_bg = avg_lum > 128.0;
    let tolerance = 55i32;
    let matches_bg = |r: u8, g: u8, b: u8, a: u8| -> bool {
        if a < 30 {
            return true; // already transparent
        }
        if is_light_bg {
            i32::from(r.min(g).min(b)) > 255 - tolerance
        } else {
            i32::from(r.max(g).max(b)) < tolerance
        }
    };
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for x in 0..ww {
        stack.push((x, 0));
        stack.push((x, hh - 1));
    }
    for y in 1..hh.saturating_sub(1) {
        stack.push((0, y));
        stack.push((ww - 1, y));
    }
    let mut visited = vec![false; ww * hh];
    while let Some((x, y)) = stack.pop() {
        if visited[y * ww + x] {
            continue;
        }
        visited[y * ww + x] = true;
        let [r, g, b, a] = px(&img, x, y);
        if !matches_bg(r, g, b, a) {
            continue;
        }
        let i = (y * ww + x) * 4;
        img.data[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
        // 4-connected neighbors
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x < ww - 1 {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y < hh - 1 {
            stack.push((x, y + 1));
        }
    }

    // crop to the card itself: its bright frame, glyph and label
    let bbox = match frame_bbox(&img)? {
        Some(b) => Some(b),
        None => img.getbbox(),
    };
    if let Some([bx0, by0, bx1, by1]) = bbox {
        let max_d = (bx1 - bx0).max(by1 - by0);
        let cx = (bx0 + bx1).div_euclid(2);
        let cy = (by0 + by1).div_euclid(2);
        let half = max_d.div_euclid(2);
        img = img.crop([cx - half, cy - half, cx + half, cy + half])?;
    }
    // a solid card body, like the painted cards (the flood fill may have eaten it)
    let mut card = Image::new(Mode::Rgba, img.width, img.height, &TOOL_CARD_FILL)?;
    card.alpha_composite(&img)?;
    Ok(Some(card.resize(
        size as usize,
        size as usize,
        Resample::Lanczos,
        None,
    )?))
}

/// `colorsys.rgb_to_hsv` (floats in 0..1).
fn rgb_to_hsv(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let maxc = r.max(g).max(b);
    let minc = r.min(g).min(b);
    let rangec = maxc - minc;
    let v = maxc;
    if minc == maxc {
        return (0.0, 0.0, v);
    }
    let s = rangec / maxc;
    let rc = (maxc - r) / rangec;
    let gc = (maxc - g) / rangec;
    let bc = (maxc - b) / rangec;
    let h = if r == maxc {
        bc - gc
    } else if g == maxc {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    ((h / 6.0).rem_euclid(1.0), s, v)
}

/// `recolor_accent(image, accent)`: shift the theme's signature red (#FF003C family) to another
/// accent hue. Only strongly saturated red pixels move.
pub fn recolor_accent(image: &Image, accent: [u8; 3]) -> Result<Image> {
    let rgba = image.convert(Mode::Rgba)?;
    let alpha = rgba.getchannel(3)?;
    let rgb = rgba.convert(Mode::Rgb)?;
    let hsv = rgb.convert(Mode::Hsv)?.split();
    let (sat, val) = (&hsv[1], &hsv[2]);
    let (target_h, target_s, _) = rgb_to_hsv(
        f64::from(accent[0]) / 255.0,
        f64::from(accent[1]) / 255.0,
        f64::from(accent[2]) / 255.0,
    );
    let red_table: Vec<u8> = (0..=255u32)
        .map(|h| if h <= 14 || h >= 236 { 255 } else { 0 })
        .collect();
    let sat_table: Vec<u8> = (0..=255u32).map(|s| if s >= 70 { 255 } else { 0 }).collect();
    let red = hsv[0].point(&red_table)?;
    let saturated = sat.point(&sat_table)?;
    let mask = chops::multiply(&red, &saturated)?;
    let shift_table: Vec<u8> = (0..=255u32).map(|s| round(f64::from(s) * target_s) as u8).collect();
    let hue = Image::new(
        Mode::L,
        rgb.width,
        rgb.height,
        &[(round(target_h * 255.0) % 256) as i32],
    )?;
    let shifted = Image::merge(Mode::Hsv, &[&hue, &sat.point(&shift_table)?, val])?.convert(Mode::Rgb)?;
    let mut result = pilkit::composite(&shifted, &rgb, &mask)?.convert(Mode::Rgba)?;
    result.putalpha(&alpha)?;
    Ok(result)
}
