//! Card index numbers ("01", "02", ...): the builder finds the number baked into an AI card, paints it
//! out and draws the right one for this PC (or none), in the same place, size, weight and colour.

use crate::assets::{crop_square, open_rgba};
use crate::error::Result;
use crate::fonts::find_font;
use crate::options::{Opts, auto_card_order};
use crate::util::{floordiv, rect, round};
use pilkit::draw::Draw;
use pilkit::{Image, Mode, Resample, chops, filter};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const NUMBER_PROBE: usize = 512; // detection runs on a copy of this size
const NUMBER_INK: i32 = 150; // max channel above this counts as ink

/// `CardNumber`: where the baked number sits and how it looks.
#[derive(Debug, Clone, PartialEq)]
pub struct CardNumber {
    pub box_: [f64; 4], // x0, y0, x1, y1 as fractions of the card
    pub colour: [u8; 3],
    pub background: [u8; 3],
    pub stroke: f64, // stroke width / digit height
    pub glow: bool,
    pub ink: i32, // brightness threshold that isolated the digits
}

type Blob = (i64, i64, i64, i64, i64);
type Glyph = (i64, i64, i64, i64);

/// `_ink_components`: 8-connected blobs of bright pixels: (x0, y0, x1, y1, count) each.
fn ink_components(pixels: &[[u8; 3]], width: usize, height: usize, threshold: i32) -> (Vec<Blob>, Vec<bool>) {
    let ink: Vec<bool> = pixels
        .iter()
        .map(|p| i32::from(p[0].max(p[1]).max(p[2])) > threshold)
        .collect();
    let mut seen = vec![false; width * height];
    let mut blobs = Vec::new();
    for start in 0..width * height {
        if !ink[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let (mut x0, mut x1) = (start % width, start % width);
        let (mut y0, mut y1) = (start / width, start / width);
        let mut count = 0;
        while let Some(pos) = stack.pop() {
            count += 1;
            let (px, py) = (pos % width, pos / width);
            x0 = x0.min(px);
            x1 = x1.max(px);
            y0 = y0.min(py);
            y1 = y1.max(py);
            for ny in py.saturating_sub(1)..=(py + 1).min(height - 1) {
                for nx in px.saturating_sub(1)..=(px + 1).min(width - 1) {
                    let q = ny * width + nx;
                    if ink[q] && !seen[q] {
                        seen[q] = true;
                        stack.push(q);
                    }
                }
            }
        }
        blobs.push((x0 as i64, y0 as i64, x1 as i64 + 1, y1 as i64 + 1, count));
    }
    (blobs, ink)
}

/// `_card_interior(rgb)`: bounding box of the dark card body (skips white page margins).
fn card_interior(rgb: &Image) -> Result<(i64, i64, i64, i64)> {
    let (width, height) = (rgb.width, rgb.height);
    let table: Vec<u8> = (0..=255u32).map(|v| if v < 70 { 255 } else { 0 }).collect();
    let dark = rgb.convert(Mode::L)?.point(&table)?;
    let rows = dark.resize(1, height, Resample::Box, None)?.data;
    let cols = dark.resize(width, 1, Resample::Box, None)?.data;
    let limit = 255.0 * 0.4;
    let ys: Vec<i64> = (0..rows.len())
        .filter(|&y| f64::from(rows[y]) > limit)
        .map(|y| y as i64)
        .collect();
    let xs: Vec<i64> = (0..cols.len())
        .filter(|&x| f64::from(cols[x]) > limit)
        .map(|x| x as i64)
        .collect();
    let (y0, y1) = match (ys.first(), ys.last()) {
        (Some(a), Some(b)) => (*a, *b + 1),
        _ => (0, height as i64),
    };
    let (x0, x1) = match (xs.first(), xs.last()) {
        (Some(a), Some(b)) => (*a, *b + 1),
        _ => (0, width as i64),
    };
    Ok((x0, y0, x1, y1))
}

/// `detect_card_number(image)`: the baked-in index number in the bottom-left corner of a card.
pub fn detect_card_number(image: &Image) -> Result<Option<CardNumber>> {
    let rgb = image
        .convert(Mode::Rgb)?
        .resize(NUMBER_PROBE, NUMBER_PROBE, Resample::Bilinear, None)?;
    let (left, top, right, bottom) = card_interior(&rgb)?;
    let (card_w, card_h) = (right - left, bottom - top);
    let (rx0, ry0) = (left, top + round(card_h as f64 * 0.72));
    let (rx1, ry1) = (left + round(card_w as f64 * 0.38), bottom);
    let roi = rgb.crop([rx0 as i32, ry0 as i32, rx1 as i32, ry1 as i32])?;
    let pixels: Vec<[u8; 3]> = roi.data.as_chunks::<3>().0.to_vec();
    // dim digits need a lower threshold, glowing ones a higher one
    for threshold in [NUMBER_INK, 110, 190, 225] {
        if let Some(found) = find_number(&pixels, (roi.width, roi.height), (rx0, ry0), card_h, threshold) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn max3(p: &[u8; 3]) -> i64 {
    i64::from(p[0].max(p[1]).max(p[2]))
}

fn sum3(p: &[u8; 3]) -> i64 {
    i64::from(p[0]) + i64::from(p[1]) + i64::from(p[2])
}

/// `_find_number(pixels, roi_size, origin, card_h, threshold)`.
fn find_number(
    pixels: &[[u8; 3]],
    roi_size: (usize, usize),
    origin: (i64, i64),
    card_h: i64,
    threshold: i32,
) -> Option<CardNumber> {
    let (rw, rh) = roi_size;
    let (rx0, ry0) = origin;
    let (blobs, ink) = ink_components(pixels, rw, rh, threshold);
    let ch = card_h as f64;
    let mut glyphs: Vec<Glyph> = Vec::new();
    for (x0, y0, x1, y1, _) in blobs {
        let (gw, gh) = ((x1 - x0) as f64, (y1 - y0) as f64);
        if ch * 0.02 <= gh && gh <= ch * 0.085 && gh * 0.12 <= gw && gw <= gh * 1.0 {
            glyphs.push((x0, y0, x1, y1));
        }
    }
    // the slash inside a slashed zero is its own blob: drop nested ones
    let all = glyphs.clone();
    glyphs.retain(|g| {
        !all.iter()
            .any(|o| o != g && o.0 <= g.0 && o.1 <= g.1 && o.2 >= g.2 && o.3 >= g.3)
    });
    glyphs.sort();
    let mut best: Option<(i64, Vec<Glyph>)> = None;
    for (i, first) in glyphs.iter().enumerate() {
        let mut chain = vec![*first];
        for g in &glyphs[i + 1..] {
            let last = *chain.last().unwrap();
            let gh = (last.3 - last.1) as f64;
            let gap = (g.0 - last.2) as f64;
            if ((g.1 - last.1).abs() as f64) <= gh * 0.2
                && (((g.3 - g.1) as f64 - gh).abs()) <= gh * 0.2
                && -gh * 0.1 <= gap
                && gap <= gh * 0.8
            {
                chain.push(*g);
            } else if g.0 > last.2 + (last.3 - last.1) {
                break;
            }
        }
        if (2..=3).contains(&chain.len()) {
            let height = chain.iter().map(|g| g.3).max().unwrap() - chain.iter().map(|g| g.1).min().unwrap();
            if best.as_ref().is_none_or(|b| height > b.0 + 1) {
                best = Some((height, chain));
            }
        }
    }
    let chain = best?.1;
    let bx0 = chain.iter().map(|g| g.0).min().unwrap();
    let by0 = chain.iter().map(|g| g.1).min().unwrap();
    let bx1 = chain.iter().map(|g| g.2).max().unwrap();
    let by1 = chain.iter().map(|g| g.3).max().unwrap();
    let digit_h = by1 - by0;
    let at = |x: i64, y: i64| y as usize * rw + x as usize;
    let mut inked: Vec<[u8; 3]> = Vec::new();
    for y in by0..by1 {
        for x in bx0..bx1 {
            if ink[at(x, y)] {
                inked.push(pixels[at(x, y)]);
            }
        }
    }
    let peak = inked.iter().map(max3).max()?;
    let mut strong: Vec<[u8; 3]> = inked
        .iter()
        .copied()
        .filter(|p| max3(p) as f64 >= peak as f64 * 0.8)
        .collect();
    strong.sort_by_key(sum3);
    let colour = strong[strong.len() / 2];
    // background: dark end of a wide ring around the number
    let pad = 2.max(round(digit_h as f64 * 1.2));
    let mut ring: Vec<[u8; 3]> = Vec::new();
    for y in 0.max(by0 - pad)..(rh as i64).min(by1 + pad) {
        for x in 0.max(bx0 - pad)..(rw as i64).min(bx1 + pad) {
            if !(bx0 <= x && x < bx1 && by0 <= y && y < by1) && !ink[at(x, y)] {
                ring.push(pixels[at(x, y)]);
            }
        }
    }
    ring.sort_by_key(sum3);
    let background = if ring.is_empty() {
        [0, 0, 0]
    } else {
        ring[ring.len() / 10]
    };
    let mut near_sum = 0i64;
    let mut near_count = 0i64;
    for y in 0.max(by0 - 2)..(rh as i64).min(by1 + 2) {
        for x in 0.max(bx0 - 2)..(rw as i64).min(bx1 + 2) {
            if !ink[at(x, y)] {
                near_sum += max3(&pixels[at(x, y)]);
                near_count += 1;
            }
        }
    }
    let glow = threshold > NUMBER_INK
        || (near_count > 0
            && near_sum as f64 / near_count as f64 > f64::from(background.iter().copied().max().unwrap()) + 40.0);
    // stroke: first ink run on the middle row of the first digit
    let first = chain[0];
    let mid = floordiv(first.1 + first.3, 2);
    let mut run = 0i64;
    for x in first.0..first.2 {
        if ink[at(x, mid)] {
            run += 1;
        } else if run != 0 {
            break;
        }
    }
    let scale = NUMBER_PROBE as f64;
    Some(CardNumber {
        box_: [
            (rx0 + bx0) as f64 / scale,
            (ry0 + by0) as f64 / scale,
            (rx0 + bx1) as f64 / scale,
            (ry0 + by1) as f64 / scale,
        ],
        colour,
        background,
        stroke: if digit_h != 0 {
            (run as f64 / digit_h as f64).min(if glow { 0.14 } else { 0.25 })
        } else {
            0.1
        },
        glow,
        ink: threshold,
    })
}

/// `card_number_for(path)` without the mtime cache.
pub fn card_number_for(path: &Path) -> Result<Option<CardNumber>> {
    detect_card_number(&crop_square(&open_rgba(path, false)?)?)
}

/// `_first_run(mask, width, height)`: width of the first ink run on the middle row of an L mask.
fn first_run(mask: &Image, width: usize, height: usize) -> Result<i64> {
    let y = (height / 2) as i32;
    let row = mask.crop([0, y, width as i32, y + 1])?.data;
    let mut run = 0;
    for value in row {
        if value > 127 {
            run += 1;
        } else if run != 0 {
            break;
        }
    }
    Ok(run)
}

/// `apply_card_number(image, info, number, font_path)`: paint out the baked-in number and draw
/// `number` (or nothing) instead. `image` is the RGBA card.
pub fn apply_card_number(
    image: &Image,
    info: Option<&CardNumber>,
    number: Option<i64>,
    font_path: Option<&Path>,
) -> Result<Image> {
    let Some(info) = info else {
        return Ok(image.clone());
    };
    let (size_w, size_h) = (image.width as f64, image.height as f64);
    let clamp = |v: f64| 1.0f64.min(0.0f64.max(v));
    let (fx0, fx1) = {
        let (a, b) = (clamp(info.box_[0]), clamp(info.box_[2]));
        (a.min(b), a.max(b))
    };
    let (fy0, fy1) = {
        let (a, b) = (clamp(info.box_[1]), clamp(info.box_[3]));
        (a.min(b), a.max(b))
    };
    let (x0, y0, x1, y1) = (fx0 * size_w, fy0 * size_h, fx1 * size_w, fy1 * size_h);
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        return Ok(image.clone());
    }
    let mut image = image.convert(Mode::Rgba)?;
    let digit_h = y1 - y0;
    let pad = digit_h * if info.glow { 0.9 } else { 0.35 };
    let rect_box = [
        0.max(round(x0 - pad)),
        0.max(round(y0 - pad)),
        (image.width as i64).min(round(x1 + pad)),
        (image.height as i64).min(round(y1 + pad)),
    ];
    if rect_box[2] <= rect_box[0] || rect_box[3] <= rect_box[1] {
        return Ok(image);
    }
    let region = image
        .crop([
            rect_box[0] as i32,
            rect_box[1] as i32,
            rect_box[2] as i32,
            rect_box[3] as i32,
        ])?
        .convert(Mode::Rgb)?;
    let bands = region.split();
    let brightest = chops::lighter(&chops::lighter(&bands[0], &bands[1])?, &bands[2])?;
    // flatten glow and background, keep other ink (frame lines, dashes)
    let keep = info.ink.max(NUMBER_INK);
    let table: Vec<u8> = (0..=255i32).map(|v| if v < keep { 255 } else { 0 }).collect();
    let mut mask = brightest.point(&table)?;
    let grow = 1.max(round(digit_h * 0.08));
    rect(
        &mut Draw::new(&mut mask),
        (
            (round(x0) - rect_box[0] - grow) as f64,
            (round(y0) - rect_box[1] - grow) as f64,
        ),
        (
            (round(x1) - rect_box[0] + grow) as f64,
            (round(y1) - rect_box[1] + grow) as f64,
        ),
        Some(&[255]),
        None,
        1,
    )?;
    let bg = [
        i32::from(info.background[0]),
        i32::from(info.background[1]),
        i32::from(info.background[2]),
        255,
    ];
    image.paste_color(
        &bg,
        [
            rect_box[0] as i32,
            rect_box[1] as i32,
            rect_box[2] as i32,
            rect_box[3] as i32,
        ],
        Some(&mask),
    )?;
    let Some(number) = number else {
        return Ok(image);
    };
    let number = 0.max(99.min(number));

    let text = format!("{number:02}");
    let probe = find_font(font_path, 100)?;
    let zero = probe.getbbox("0", None, 0.0)?;
    let font = find_font(font_path, 6.max(round(100.0 * digit_h / 1.0f64.max(zero[3] - zero[1]))))?;
    let b = font.getbbox(&text, None, 0.0)?;
    let box_ = [b[0] as i64, b[1] as i64, b[2] as i64, b[3] as i64];
    // match the original weight: thicken the font by the missing stroke
    let mut sample = Image::new(Mode::L, (box_[2] + 4) as usize, (box_[3] + 4) as usize, &[0])?;
    Draw::new(&mut sample).text(((2 - box_[0]) as f64, 2.0), "0", Some(&[255]), &font, None, 0.0, None)?;
    let natural = first_run(&sample, sample.width, sample.height)?;
    let extra = 0.max(round(digit_h * 0.2).min(round((info.stroke * digit_h - natural as f64) / 2.0)));
    let pos = ((round(x0) - box_[0]) as f64, (round(y1) - box_[3]) as f64);
    let colour = [
        i32::from(info.colour[0]),
        i32::from(info.colour[1]),
        i32::from(info.colour[2]),
    ];
    if info.glow {
        let mut layer = Image::new(Mode::Rgb, image.width, image.height, &[0, 0, 0])?;
        Draw::new(&mut layer).text(
            pos,
            &text,
            Some(&colour),
            &font,
            None,
            (extra + 1.max(round(digit_h * 0.08))) as f64,
            Some(&colour),
        )?;
        let layer = filter::gaussian_blur(&layer, 1.0f64.max(digit_h * 0.35))?;
        let mut glowed = chops::screen(&image.convert(Mode::Rgb)?, &layer)?;
        glowed.putalpha(&image.getchannel(3)?)?;
        image = glowed;
    }
    let fill = [colour[0], colour[1], colour[2], 255];
    Draw::new(&mut image).text(pos, &text, Some(&fill), &font, None, extra as f64, Some(&colour))?;
    Ok(image)
}

/// `detect_systems()`: best-effort guess of the systems on this PC, as `NUMBERED_CARDS` keys.
pub fn detect_systems() -> Vec<String> {
    if cfg!(windows) {
        return vec!["win_dev".into()];
    }
    let mut found: Vec<String> = Vec::new();
    if let Ok(out) = std::process::Command::new("efibootmgr").output() {
        let text = String::from_utf8_lossy(&out.stdout);
        let windows = text.lines().filter(|l| is_windows_boot_line(l)).count();
        found.extend(["win_dev", "win_game"].iter().take(windows).map(|s| s.to_string()));
    }
    if let Ok(release) = std::fs::read_to_string("/etc/os-release") {
        let ident = release
            .lines()
            .find_map(|l| l.strip_prefix("ID="))
            .map(|v| {
                v.trim_start_matches('"')
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                    .collect::<String>()
                    .to_lowercase()
            })
            .unwrap_or_default();
        found.push(
            match ident.as_str() {
                "cachyos" => "cachyos",
                "arch" => "arch",
                _ => "linux",
            }
            .to_string(),
        );
    }
    found
}

/// `^Boot[0-9A-Fa-f]{4}\*?\s+Windows Boot Manager`
fn is_windows_boot_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("Boot") else {
        return false;
    };
    if rest.len() < 4 || !rest.as_bytes()[..4].iter().all(u8::is_ascii_hexdigit) {
        return false;
    }
    let rest = rest[4..].strip_prefix('*').unwrap_or(&rest[4..]);
    let trimmed = rest.trim_start();
    trimmed.len() < rest.len() && trimmed.starts_with("Windows Boot Manager")
}

/// `card_numbers(options, detected)`: card key -> number shown on it. Cards left out get no number.
pub fn card_numbers(options: &Value, detected: Option<&[String]>) -> Result<BTreeMap<String, i64>> {
    let opts = Opts(options);
    if !opts.truthy("cards.numbers") {
        return Ok(BTreeMap::new());
    }
    let explicit: Vec<String> = opts
        .list("cards.order")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let order = if explicit.is_empty() {
        let detected = detected.map_or_else(detect_systems, <[String]>::to_vec);
        auto_card_order(options, &detected)?
    } else {
        explicit
    };
    Ok(order
        .into_iter()
        .enumerate()
        .map(|(i, card)| (card, i as i64 + 1))
        .collect())
}
