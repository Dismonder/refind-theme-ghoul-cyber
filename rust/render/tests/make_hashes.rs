//! Regenerates `tests/data/reference-hashes.json` from the git-ignored `reference/` folder (same pilkit
//! decoder as the comparison tests). Not run by default:
//! `cargo test --release -p render --test make_hashes -- --ignored`

mod common;
use common::*;
use serde_json::{Map, Value, json};

#[test]
#[ignore = "writes tests/data/reference-hashes.json from reference/"]
fn make_hashes() {
    let reference = manifest_dir().join("reference");
    let mut cases = Map::new();
    let mut functions = Map::new();
    let mut dirs: Vec<_> = std::fs::read_dir(&reference)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();
    dirs.sort_by_key(|e| e.file_name());
    for dir in dirs {
        let id = dir.file_name().to_string_lossy().to_string();
        let files = files_of(&dir.path());
        if id == "functions" {
            for (rel, path) in &files {
                if let Some(stem) = rel.strip_suffix(".png") {
                    functions.insert(stem.to_string(), file_entry(rel, path));
                }
            }
        } else if files.contains_key("theme.conf") {
            let entries: Map<String, Value> = files
                .iter()
                .map(|(rel, path)| (rel.clone(), file_entry(rel, path)))
                .collect();
            cases.insert(id, Value::Object(entries));
        }
    }
    let manifest = json!({
        "about": "Hashes of reference/ (Python original, Pillow 12.1.1). PNG: SHA-256 of decoded RGBA8; text: SHA-256 of bytes (install-state.json without PNG-hash lines). Valid only with the recorded fonts. Regenerate: see rust/render/README.md.",
        "fonts": fonts_entry(),
        "cases": cases,
        "functions": functions,
    });
    let path = manifest_dir().join("tests/data/reference-hashes.json");
    std::fs::write(&path, serde_json::to_string_pretty(&manifest).unwrap() + "\n").unwrap();
    println!("wrote {}", path.display());
}
