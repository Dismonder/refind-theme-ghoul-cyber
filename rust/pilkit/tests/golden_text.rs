//! Text: `textlength` / `font.getbbox` / `textbbox` must match Pillow exactly; glyph pixels are
//! rendered by a different FreeType build (2.13.3 vs Pillow's 2.14.1), so their difference is
//! measured and bounded instead of required to be zero.

mod common;
use common::*;
use pilkit::draw::{Draw, hex_color};
use pilkit::font::Font;
use pilkit::{Error, Image, Mode};
use serde_json::{Value, json};
use std::path::Path;

fn font(p: &Value) -> Result<Font, Error> {
    let path = p["font"].as_str().unwrap();
    assert!(
        Path::new(path).exists(),
        "font file {path} is missing: the text goldens were made with it"
    );
    Font::truetype_index(
        Path::new(path),
        p["size"].as_f64().unwrap(),
        p["index"].as_i64().unwrap() as isize,
    )
}

#[test]
fn text_metrics_exact() {
    check(&["textlength", "fontbbox", "textbbox"], |op, p, _| {
        let f = font(p)?;
        let text = p["text"].as_str().unwrap();
        match op {
            "textlength" => f.getlength(text).map(|v| Out::Value(json!(v))),
            "fontbbox" => f.getbbox(text, None, 0.0).map(|b| Out::Value(json!(b))),
            _ => {
                let mut dummy = Image::new(Mode::Rgba, 8, 8, &[0, 0, 0, 0]).unwrap();
                let d = Draw::new(&mut dummy);
                let xy = f64s(&p["xy"]);
                d.textbbox(
                    (xy[0], xy[1]),
                    text,
                    &f,
                    p["anchor"].as_str(),
                    p["stroke_width"].as_f64().unwrap(),
                )
                .map(|b| Out::Value(json!(b)))
            }
        }
    });
}

#[test]
fn hex_colors() {
    check(&["hex_color"], |_, p, _| {
        let mode = Mode::from_name(p["mode"].as_str().unwrap()).unwrap();
        hex_color(p["hex"].as_str().unwrap(), mode).map(|v| Out::Value(json!(v)))
    });
}

/// Measured against Pillow 12.1.1 (FreeType 2.14.1) with the bundled FreeType 2.13.3 on every text
/// golden: max channel difference 0, mean 0, 0 differing pixels. The measured bound is 0, so the
/// test asserts exactness (stricter than "measurement + 1") and prints the numbers.
#[test]
fn glyph_pixels_measured() {
    let (mut cases, mut exact, mut bytes, mut sum, mut max, mut px_total, mut px_diff) =
        (0usize, 0usize, 0usize, 0u64, 0u32, 0usize, 0usize);
    let mut worst: Vec<(u32, String)> = Vec::new();
    let mut by_mode: std::collections::BTreeMap<String, (usize, usize, u32)> = Default::default();
    for case in golden().cases.iter().filter(|c| c["op"] == "text") {
        let p = &case["params"];
        let ins = inputs(case);
        let want = image_of(&case["expected"]["image"]);
        let f = font(p).expect("font");
        let mut o = ins[0].clone();
        let fill = match p.get("fill_hex") {
            Some(h) => hex_color(h.as_str().unwrap(), o.mode).unwrap(),
            None => color_of(&p["fill"]).unwrap(),
        };
        let sfill = color_of(&p["stroke_fill"]);
        let xy = f64s(&p["xy"]);
        Draw::new(&mut o)
            .text(
                (xy[0], xy[1]),
                p["text"].as_str().unwrap(),
                Some(&fill),
                &f,
                p["anchor"].as_str(),
                p["stroke_width"].as_f64().unwrap(),
                sfill.as_deref(),
            )
            .expect("text");
        assert_eq!((o.width, o.height, o.mode), (want.width, want.height, want.mode));
        let b = o.mode.bands();
        let (mut cmax, mut cdiff_px) = (0u32, 0usize);
        for (a, c) in o.data.chunks(b).zip(want.data.chunks(b)) {
            let mut differs = false;
            for (x, y) in a.iter().zip(c) {
                let d = (*x as i32 - *y as i32).unsigned_abs();
                sum += d as u64;
                cmax = cmax.max(d);
                differs |= d != 0;
            }
            cdiff_px += differs as usize;
        }
        cases += 1;
        exact += (cdiff_px == 0) as usize;
        bytes += o.data.len();
        px_total += o.data.len() / b;
        px_diff += cdiff_px;
        max = max.max(cmax);
        let e = by_mode.entry(o.mode.name().to_string()).or_default();
        e.0 += 1;
        e.1 += (cdiff_px == 0) as usize;
        e.2 = e.2.max(cmax);
        worst.push((cmax, format!("{} (diff px {cdiff_px})", case["id"].as_str().unwrap())));
    }
    worst.sort_by_key(|w| std::cmp::Reverse(w.0));
    let mean = sum as f64 / bytes as f64;
    let share = px_diff as f64 / px_total as f64;
    println!(
        "TEXTDIFF cases={cases} identical_cases={exact} max_channel_diff={max} mean_abs_diff_per_byte={mean:.6} differing_pixel_share={share:.6}"
    );
    println!("TEXTDIFF by mode (cases, identical, max): {by_mode:?}");
    for w in worst.iter().take(5) {
        println!("TEXTDIFF worst {} {}", w.0, w.1);
    }
    assert!(
        max == 0 && px_diff == 0 && exact == cases,
        "glyph pixels differ from Pillow: max {max}, mean {mean}, differing pixel share {share}"
    );
}
