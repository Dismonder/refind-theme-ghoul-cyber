//! PNG/JPEG decode and PNG encode. PNG and JPEG decode must equal Pillow's `convert("RGBA")` exactly
//! (the JPEG decoder is a port of libjpeg-turbo 3.1.3, see `src/jpeg.rs`).

mod common;
use common::*;
use pilkit::codec::{decode_rgba, encode_png, open_rgba};
use pilkit::{Image, Mode, Resample, enhance, filter, ops};
use serde_json::Value;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn fnv1a(data: &[u8]) -> String {
    let mut h: u64 = 0xCBF29CE484222325;
    for b in data {
        h = (h ^ *b as u64).wrapping_mul(0x100000001B3);
    }
    format!("{h:016x}")
}

#[test]
fn png_decode_exact() {
    check(&["decode_png"], |_, p, _| {
        open_rgba(&golden_dir().join(p["file"].as_str().unwrap())).map(|l| Out::Image(l.image))
    });
}

#[test]
fn real_pngs_exact() {
    let (mut total, mut bad) = (0, Vec::new());
    for case in golden().cases.iter().filter(|c| c["op"] == "real_png") {
        total += 1;
        let file = case["params"]["file"].as_str().unwrap();
        let loaded = open_rgba(&repo_root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let img = ops::exif_transpose(&loaded.image, loaded.exif_orientation).unwrap();
        let want = &case["expected"]["value"];
        let ok = want["w"] == img.width && want["h"] == img.height && want["fnv"] == fnv1a(&img.data);
        if !ok {
            bad.push(file.to_string());
        }
    }
    println!(
        "GOLDEN real_png: {}/{total} exact (FNV-1a of the RGBA bytes)",
        total - bad.len()
    );
    assert!(total > 0);
    assert!(bad.is_empty(), "differing PNGs: {bad:?}");
}

/// Every synthetic JPEG (written by Pillow or by `tools/make_golden_jpeg.py`) must decode to exactly the
/// bytes Pillow's libjpeg-turbo gives.
#[test]
fn jpeg_synthetic_exact() {
    let (mut total, mut bad) = (0, Vec::new());
    for case in golden().cases.iter().filter(|c| c["op"] == "decode_jpeg") {
        total += 1;
        let want = image_of(&case["expected"]["image"]);
        let file = case["params"]["file"].as_str().unwrap();
        let got = open_rgba(&golden_dir().join(file))
            .unwrap_or_else(|e| panic!("{file}: {e}"))
            .image;
        if want != got {
            let first = want.data.iter().zip(&got.data).position(|(a, b)| a != b);
            bad.push(format!("{} (first differing byte {first:?})", case["id"]));
        }
    }
    println!("GOLDEN decode_jpeg: {}/{total} exact", total - bad.len());
    assert!(
        total >= 100,
        "golden data lacks the JPEG cases (run tools/make_golden.py)"
    );
    assert!(bad.is_empty(), "differing JPEGs: {bad:#?}");
}

/// A few real repo JPEGs (1024x1024, 1920x1080 with a partial last MCU row), compared by FNV-1a of the pixels.
#[test]
fn real_jpegs_exact() {
    let (mut total, mut bad) = (0, Vec::new());
    for case in golden().cases.iter().filter(|c| c["op"] == "real_jpeg") {
        total += 1;
        let file = case["params"]["file"].as_str().unwrap();
        let loaded = open_rgba(&repo_root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let img = ops::exif_transpose(&loaded.image, loaded.exif_orientation).unwrap();
        let want = &case["expected"]["value"];
        if !(want["w"] == img.width && want["h"] == img.height && want["fnv"] == fnv1a(&img.data)) {
            bad.push(file.to_string());
        }
    }
    println!(
        "GOLDEN real_jpeg: {}/{total} exact (FNV-1a of the RGBA bytes)",
        total - bad.len()
    );
    assert!(total > 0);
    assert!(bad.is_empty(), "differing JPEGs: {bad:?}");
}

/// All 56 repo JPEGs against `reference/jpeg_ref` (Pillow's decode written by `tools/dump_jpeg_ref.py`);
/// run with `cargo test --release -- --ignored real_jpeg_vs_pillow --nocapture`.
#[test]
#[ignore = "needs reference/jpeg_ref from tools/dump_jpeg_ref.py (real Pillow decode of the 56 repo JPEGs)"]
fn real_jpeg_vs_pillow() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("reference")
        .join("jpeg_ref");
    let index: Value =
        serde_json::from_slice(&std::fs::read(dir.join("index.json")).expect("run tools/dump_jpeg_ref.py first"))
            .unwrap();
    let files = index.as_array().unwrap();
    let mut bad = Vec::new();
    let mut slowest = (0.0f64, String::new());
    for e in files {
        let file = e["file"].as_str().unwrap();
        let want = Image::from_raw(
            Mode::Rgba,
            e["w"].as_u64().unwrap() as usize,
            e["h"].as_u64().unwrap() as usize,
            std::fs::read(dir.join(e["raw"].as_str().unwrap())).unwrap(),
        )
        .unwrap();
        let t = std::time::Instant::now();
        let l = open_rgba(&repo_root().join(file)).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if ms > slowest.0 {
            slowest = (ms, file.to_string());
        }
        let got = ops::exif_transpose(&l.image, l.exif_orientation).unwrap();
        if got != want {
            let n = want.data.iter().zip(&got.data).filter(|(a, b)| a != b).count();
            bad.push(format!("{file}: {n} differing bytes"));
        }
    }
    println!(
        "JPEG real files={}: exact={} slowest_decode={:.0} ms ({})",
        files.len(),
        files.len() - bad.len(),
        slowest.0,
        slowest.1
    );
    assert!(bad.is_empty(), "differing JPEGs: {bad:#?}");
}

/// The same operation chains on the real asset files, compared by hash of the final pixels.
#[test]
fn real_file_pipelines_exact() {
    let (mut total, mut bad) = (0, Vec::new());
    for case in golden().cases.iter().filter(|c| c["op"] == "pipeline") {
        total += 1;
        let p = &case["params"];
        let loaded = open_rgba(&repo_root().join(p["file"].as_str().unwrap())).unwrap();
        let mut im = ops::exif_transpose(&loaded.image, loaded.exif_orientation).unwrap();
        let filt = |n: &str| match n {
            "LANCZOS" => Resample::Lanczos,
            "BILINEAR" => Resample::Bilinear,
            "BICUBIC" => Resample::Bicubic,
            _ => Resample::Box,
        };
        for st in p["steps"].as_array().unwrap() {
            let a: Vec<&str> = st.as_str().unwrap().split_whitespace().collect();
            let n = |i: usize| a[i].parse::<usize>().unwrap();
            let f = |i: usize| a[i].parse::<f64>().unwrap();
            im = match a[0] {
                "resize" => im.resize(n(1), n(2), filt(a[3]), None),
                "fit" => ops::fit(&im, n(1), n(2), filt(a[3])),
                "brightness" => enhance::brightness(&im, f(1)),
                "color" => enhance::color(&im, f(1)),
                "blur" => filter::gaussian_blur(&im, f(1)),
                "convert" => im.convert(Mode::from_name(a[1]).unwrap()),
                "crop" => im.crop([n(1) as i32, n(2) as i32, n(3) as i32, n(4) as i32]),
                s => panic!("step {s}"),
            }
            .unwrap();
        }
        let want = &case["expected"]["value"];
        if !(want["mode"] == im.mode.name()
            && want["w"] == im.width
            && want["h"] == im.height
            && want["fnv"] == fnv1a(&im.data))
        {
            bad.push(case["id"].as_str().unwrap().to_string());
        }
    }
    println!(
        "GOLDEN pipeline: {}/{total} exact on real files (FNV-1a)",
        total - bad.len()
    );
    assert!(total > 0);
    assert!(bad.is_empty(), "differing pipelines: {bad:?}");
}

#[test]
fn png_encode_roundtrip() {
    let mut data = Vec::new();
    for i in 0..(23 * 11) {
        data.extend_from_slice(&[(i * 7) as u8, (i * 13) as u8, (i * 31) as u8, (i * 5 % 256) as u8]);
    }
    let img = Image::from_raw(Mode::Rgba, 23, 11, data).unwrap();
    let bytes = encode_png(&img).unwrap();
    assert!(
        !bytes.windows(4).any(|w| w == b"gAMA" || w == b"sRGB" || w == b"iCCP"),
        "no colour-management chunks"
    );
    let back = decode_rgba(&bytes).unwrap().image;
    assert_eq!(back, img);
    // RGB / L inputs are saved as RGBA like `image.convert("RGBA").save(...)`
    let l = Image::new(Mode::L, 4, 3, &[99]).unwrap();
    assert_eq!(
        decode_rgba(&encode_png(&l).unwrap()).unwrap().image,
        l.convert(Mode::Rgba).unwrap()
    );
}
