//! Whole builds against the Python original (`tools/make_reference.py matrix`, `reference/<case>/`):
//! same set of files, `theme.conf` byte for byte, every PNG pixel by pixel (JPEG-derived images included:
//! pilkit's JPEG decoder is bit-exact with Pillow's libjpeg-turbo).

mod common;
use common::*;
use render::types::{Resolution, Skin};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Case {
    id: &'static str,
    width: i64,
    height: i64,
    skin: Option<&'static str>,
    config: Option<&'static str>,
}

/// The options of the CLI run: `load_options` (default, or the validated config) and the Bluetooth
/// policy of `--bluetooth off`.
fn options_of(config: Option<&str>) -> Value {
    let base = match config {
        None => render::options::default_options().unwrap(),
        Some(name) => {
            let raw: Value =
                serde_json::from_str(&std::fs::read_to_string(manifest_dir().join("tests/data").join(name)).unwrap())
                    .unwrap();
            let checked = builder_core::port::validate_options(Some(raw)).unwrap();
            let items = checked["$tuple"].as_array().unwrap();
            assert_eq!(items[1], json!([]), "config errors: {}", items[1]);
            items[0].clone()
        }
    };
    let adjusted = builder_core::port::apply_bluetooth_policy(base, "off".into(), None).unwrap();
    adjusted["$tuple"][0].clone()
}

fn run(case: &Case) {
    let manifest = load_manifest();
    if skip_for_fonts(&manifest, case.id) {
        return;
    }
    let reference = manifest_dir().join("reference").join(case.id);
    // no reference folder (clean checkout): the committed manifest of hashes stands in for it
    let have_reference = reference_present(&reference);
    let case_manifest = manifest["cases"]
        .get(case.id)
        .unwrap_or_else(|| panic!("{}: not in {}", case.id, manifest_path().display()));
    // RENDER_OUT=<dir> keeps the Rust output in <dir>/<case> (for looking at it)
    let temp = tempfile::tempdir().unwrap();
    let out_path = match std::env::var("RENDER_OUT") {
        Ok(dir) => PathBuf::from(dir).join(case.id),
        Err(_) => temp.path().to_path_buf(),
    };
    let skin: Option<Skin> = case
        .skin
        .map(|name| render::load_skin(name, &repo().join("themes")).unwrap());
    let options = options_of(case.config);
    let started = std::time::Instant::now();
    let build = render::build_theme(
        &repo(),
        &out_path,
        Resolution {
            width: case.width,
            height: case.height,
        },
        &hardware(),
        None,
        skin.as_ref(),
        Some(&options),
    )
    .unwrap_or_else(|e| panic!("{}: build failed: {e}", case.id));
    let seconds = started.elapsed().as_secs_f64();
    println!(
        "BUILD {} in {seconds:.2}s ({} files published)",
        case.id,
        build.files.len()
    );

    let have = files_of(&out_path);
    if !have_reference {
        let entries = have.iter().map(|(rel, p)| (rel.clone(), file_entry(rel, p))).collect();
        let failures = compare_entries(case.id, case_manifest, &entries);
        println!("SUMMARY {}: {} files compared with the manifest", case.id, have.len());
        assert!(failures.is_empty(), "{}:\n{}", case.id, failures.join("\n"));
        return;
    }
    let want = files_of(&reference);
    // the manifest must still describe the reference (a stale manifest is a failure)
    let ref_entries = want.iter().map(|(rel, p)| (rel.clone(), file_entry(rel, p))).collect();
    let stale = compare_entries(case.id, case_manifest, &ref_entries);
    assert!(stale.is_empty(), "stale manifest:\n{}", stale.join("\n"));
    assert_eq!(
        want.keys().collect::<Vec<_>>(),
        have.keys().collect::<Vec<_>>(),
        "{}: different set of files",
        case.id
    );

    let mut failures = Vec::new();
    let (mut pngs, mut exact) = (0, 0);
    for (rel, want_path) in &want {
        let have_path = &have[rel];
        if rel == "theme.conf" {
            let (a, b) = (std::fs::read(want_path).unwrap(), std::fs::read(have_path).unwrap());
            if a != b {
                failures.push(format!(
                    "theme.conf differs:\n{}\n---\n{}",
                    String::from_utf8_lossy(&a),
                    String::from_utf8_lossy(&b)
                ));
            }
        } else if rel == "install-state.json" {
            // the PNG bytes (and so their SHA-256) are not Pillow's zlib stream: compare everything else
            let strip = |path: &Path| strip_png_hashes(&std::fs::read_to_string(path).unwrap());
            let (a, b) = (strip(want_path), strip(have_path));
            if a != b {
                failures.push(format!("install-state.json differs:\n{a}\n---\n{b}"));
            }
        } else if rel.ends_with(".png") {
            pngs += 1;
            let (w, h) = (load(want_path), load(have_path));
            match diff(&w, &h) {
                Err(e) => failures.push(format!("{rel}: {e}")),
                Ok(d) if d.exact() => {
                    exact += 1;
                    println!("EXACT {}/{rel}", case.id);
                }
                Ok(d) => failures.push(format!(
                    "{rel}: not exact: max {} mean {:.5} share {:.4}% first {:?}",
                    d.max,
                    d.mean,
                    d.share * 100.0,
                    first_difference(&w, &h)
                )),
            }
        } else {
            failures.push(format!("{rel}: unexpected file type"));
        }
    }
    println!("SUMMARY {}: {} files, {pngs} PNG, {exact} exact", case.id, want.len());
    assert!(failures.is_empty(), "{}:\n{}", case.id, failures.join("\n"));
}

#[test]
fn ghoul_1080() {
    run(&Case {
        id: "ghoul-1080",
        width: 1920,
        height: 1080,
        skin: None,
        config: None,
    });
}

#[test]
fn ghoul_1440() {
    run(&Case {
        id: "ghoul-1440",
        width: 2560,
        height: 1440,
        skin: None,
        config: None,
    });
}

#[test]
fn ghoul_2160() {
    run(&Case {
        id: "ghoul-2160",
        width: 3840,
        height: 2160,
        skin: None,
        config: None,
    });
}

#[test]
fn night_city_1080() {
    run(&Case {
        id: "night-city-1080",
        width: 1920,
        height: 1080,
        skin: Some("night-city"),
        config: None,
    });
}

#[test]
fn sakura_storm_1080() {
    run(&Case {
        id: "sakura-storm-1080",
        width: 1920,
        height: 1080,
        skin: Some("sakura-storm"),
        config: None,
    });
}

#[test]
fn config_1080() {
    run(&Case {
        id: "config-1080",
        width: 1920,
        height: 1080,
        skin: None,
        config: Some("config-1080.json"),
    });
}
