//! Shared golden-data loader: `tests/golden/manifest.json` + `blob.bin` written by
//! `tools/make_golden.py` with the real Pillow.
#![allow(dead_code)]

use pilkit::{Image, Mode};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;

pub struct Golden {
    pub blob: Vec<u8>,
    pub cases: Vec<Value>,
}

pub fn golden_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PILKIT_GOLDEN_DIR") {
        return PathBuf::from(d);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

pub fn golden() -> &'static Golden {
    static G: OnceLock<Golden> = OnceLock::new();
    G.get_or_init(|| {
        let dir = golden_dir();
        let blob = std::fs::read(dir.join("blob.bin")).expect("blob.bin (run tools/make_golden.py)");
        let m: Value =
            serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).expect("manifest.json")).unwrap();
        assert_eq!(m["pillow"], "12.1.1");
        Golden {
            blob,
            cases: m["cases"].as_array().unwrap().clone(),
        }
    })
}

pub fn image_of(desc: &Value) -> Image {
    let g = golden();
    let off = desc["off"].as_u64().unwrap() as usize;
    let len = desc["len"].as_u64().unwrap() as usize;
    let mode = Mode::from_name(desc["mode"].as_str().unwrap()).expect("mode");
    Image::from_raw(
        mode,
        desc["w"].as_u64().unwrap() as usize,
        desc["h"].as_u64().unwrap() as usize,
        g.blob[off..off + len].to_vec(),
    )
    .expect("golden image")
}

pub fn inputs(case: &Value) -> Vec<Image> {
    case["inputs"].as_array().unwrap().iter().map(image_of).collect()
}

pub enum Out {
    Image(Image),
    Value(Value),
}

/// Compares the Rust result with the Pillow result; `Err(report)` describes the first difference.
pub fn compare(case: &Value, got: Result<Out, pilkit::Error>) -> Result<(), String> {
    let exp = &case["expected"];
    if let Some(e) = exp.get("error") {
        return match got {
            Err(_) => Ok(()),
            Ok(_) => Err(format!("expected Pillow error {e}, got a result")),
        };
    }
    let got = match got {
        Ok(g) => g,
        Err(e) => return Err(format!("Rust error: {e}")),
    };
    if let Some(desc) = exp.get("image") {
        let want = image_of(desc);
        let Out::Image(have) = got else {
            return Err("expected image".into());
        };
        return diff_images(&want, &have);
    }
    let Out::Value(v) = got else {
        return Err("expected value".into());
    };
    if values_eq(&v, &exp["value"]) {
        Ok(())
    } else {
        Err(format!("value mismatch: Pillow {} vs Rust {}", exp["value"], v))
    }
}

/// JSON equality where all numbers compare as f64 (Pillow prints 12 or 12.0 depending on the type).
pub fn values_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| values_eq(p, q)),
        _ => a == b,
    }
}

pub fn diff_images(want: &Image, have: &Image) -> Result<(), String> {
    if want.mode != have.mode || want.width != have.width || want.height != have.height {
        return Err(format!(
            "shape mismatch: Pillow {} {}x{} vs Rust {} {}x{}",
            want.mode.name(),
            want.width,
            want.height,
            have.mode.name(),
            have.width,
            have.height
        ));
    }
    let b = want.mode.bands();
    let mut first = None;
    let mut count = 0usize;
    let mut max = 0i32;
    for (i, (a, c)) in want.data.iter().zip(&have.data).enumerate() {
        if a != c {
            count += 1;
            max = max.max((*a as i32 - *c as i32).abs());
            first.get_or_insert(i);
        }
    }
    match first {
        None => Ok(()),
        Some(i) => {
            let px = i / b;
            Err(format!(
                "first diff at x={} y={} band={} (Pillow {} vs Rust {}); {} of {} bytes differ, max delta {}",
                px % want.width,
                px / want.width,
                i % b,
                want.data[i],
                have.data[i],
                count,
                want.data.len(),
                max
            ))
        }
    }
}

/// Runs `run` on every case whose `op` is in `ops`, prints a one-line summary per op and panics with
/// the first mismatches when anything differs.
pub fn check(ops: &[&str], run: impl Fn(&str, &Value, Vec<Image>) -> Result<Out, pilkit::Error>) {
    let mut failures: Vec<String> = Vec::new();
    for op in ops {
        let (mut total, mut ok) = (0, 0);
        for case in golden().cases.iter().filter(|c| c["op"] == *op) {
            total += 1;
            let ins = inputs(case);
            let res = run(op, &case["params"], ins);
            match compare(case, res) {
                Ok(()) => ok += 1,
                Err(e) => failures.push(format!(
                    "{} params={} :: {e}",
                    case["id"].as_str().unwrap(),
                    case["params"]
                )),
            }
        }
        println!("GOLDEN {op}: {ok}/{total} exact");
        assert!(total > 0, "no golden cases for {op}");
    }
    for f in failures.iter().take(12) {
        println!("MISMATCH {}", &f[..f.len().min(600)]);
    }
    assert!(failures.is_empty(), "{} golden mismatches", failures.len());
}

pub fn color_of(v: &Value) -> Option<Vec<i32>> {
    v.as_array()
        .map(|a| a.iter().map(|x| x.as_i64().unwrap() as i32).collect())
}

pub fn f64s(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}
