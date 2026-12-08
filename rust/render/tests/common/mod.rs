//! Shared helpers of the reference tests: loading PNGs and measuring pixel differences.
#![allow(dead_code)]

use pilkit::{Image, codec};
use render::types::{HardwareInfo, windows_dir};
use std::path::{Path, PathBuf};

pub fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The repository root: `rust/render/../..`.
pub fn repo() -> PathBuf {
    manifest_dir().join("..").join("..").canonicalize().unwrap()
}

pub fn load(path: &Path) -> Image {
    codec::open_rgba(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .image
}

// ---- the committed manifest (tests/data/reference-hashes.json): what the references contain ----
//
// Entries: PNG `{"width","height","pixels_sha256"}` (SHA-256 of the decoded RGBA8 bytes, same decoder as
// the comparison), text `{"sha256"}` (`install-state.json` without its PNG-hash lines, see `strip_png_hashes`).

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn manifest_path() -> PathBuf {
    match std::env::var("GHOUL_RENDER_MANIFEST") {
        Ok(p) => PathBuf::from(p),
        Err(_) => manifest_dir().join("tests/data/reference-hashes.json"),
    }
}

pub fn load_manifest() -> Value {
    let path = manifest_path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `GHOUL_RENDER_NO_REFERENCE=1` makes the tests behave as if `reference/` did not exist.
pub fn reference_present(dir: &Path) -> bool {
    dir.is_dir() && std::env::var_os("GHOUL_RENDER_NO_REFERENCE").is_none()
}

pub fn png_entry(image: &Image) -> Value {
    json!({"width": image.width, "height": image.height, "pixels_sha256": sha256_hex(&image.data)})
}

/// `install-state.json` without the lines that hold PNG file hashes (not Pillow's zlib stream).
pub fn strip_png_hashes(text: &str) -> String {
    text.lines()
        .filter(|l| !(l.contains(".png\": \"") && l.trim_start().starts_with('"')))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The manifest entry of one output/reference file.
pub fn file_entry(rel: &str, path: &Path) -> Value {
    if rel.ends_with(".png") {
        png_entry(&load(path))
    } else if rel == "install-state.json" {
        json!({"sha256": sha256_hex(strip_png_hashes(&std::fs::read_to_string(path).unwrap()).as_bytes())})
    } else {
        json!({"sha256": sha256_hex(&std::fs::read(path).unwrap())})
    }
}

pub fn files_of(root: &Path) -> BTreeMap<String, PathBuf> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(rel, path);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// Exact comparison of a manifest object (`want`) with entries computed now (`have`); one line per problem.
pub fn compare_entries(label: &str, want: &Value, have: &BTreeMap<String, Value>) -> Vec<String> {
    let want = want
        .as_object()
        .unwrap_or_else(|| panic!("{label}: manifest entry is not an object"));
    let mut out = Vec::new();
    for rel in want.keys().filter(|k| !have.contains_key(*k)) {
        out.push(format!("{label}: {rel}: in the manifest, not in the files"));
    }
    for rel in have.keys().filter(|k| !want.contains_key(*k)) {
        out.push(format!("{label}: {rel}: in the files, not in the manifest"));
    }
    for (rel, entry) in have {
        if let Some(expected) = want.get(rel)
            && expected != entry
        {
            out.push(format!("{label}: {rel}: manifest {expected} != files {entry}"));
        }
    }
    out
}

// ---- fonts: the manifest is valid only where the renderer picks the same font files ----

/// `(role, path)` of the fonts the renderer would use on this machine; `None` path = not found.
pub fn current_fonts() -> Vec<(&'static str, Option<PathBuf>)> {
    let fonts = windows_dir().join("Fonts");
    vec![
        (
            "primary",
            render::fonts::font_candidates().into_iter().find(|c| c.is_file()),
        ),
        (
            "cjk",
            render::fonts::cjk_font_candidates().into_iter().find(|c| c.is_file()),
        ),
        // named explicitly by tests/functions.rs
        ("consola", Some(fonts.join("consola.ttf")).filter(|p| p.is_file())),
        ("lucon", Some(fonts.join("lucon.ttf")).filter(|p| p.is_file())),
    ]
}

pub fn fonts_entry() -> Value {
    Value::Array(
        current_fonts()
            .into_iter()
            .map(|(role, path)| {
                let path = path.unwrap_or_else(|| panic!("font role {role} not found on this machine"));
                json!({
                    "role": role,
                    "file": path.file_name().unwrap().to_string_lossy(),
                    "sha256": sha256_hex(&std::fs::read(&path).unwrap()),
                })
            })
            .collect(),
    )
}

/// `Some(reason)` when this machine's fonts are not the ones the reference build used.
pub fn fonts_differ(manifest: &Value) -> Option<String> {
    let have = current_fonts();
    let mut problems = Vec::new();
    for want in manifest["fonts"].as_array().expect("manifest has no fonts") {
        let role = want["role"].as_str().unwrap();
        let (file, sha) = (want["file"].as_str().unwrap(), want["sha256"].as_str().unwrap());
        match have.iter().find(|(r, _)| *r == role).and_then(|(_, p)| p.as_ref()) {
            None => problems.push(format!("{role}: {file} not found")),
            Some(path) => {
                let name = path.file_name().unwrap().to_string_lossy().to_string();
                if name != file {
                    problems.push(format!("{role}: found {name}, reference used {file}"));
                } else if sha256_hex(&std::fs::read(path).unwrap()) != sha {
                    problems.push(format!("{role}: {name} has a different SHA-256"));
                }
            }
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// Prints the skip line and returns true when the tests must not run on this machine.
pub fn skip_for_fonts(manifest: &Value, what: &str) -> bool {
    match fonts_differ(manifest) {
        Some(reason) => {
            println!("SKIPPED: fonts differ ({what}): {reason}");
            true
        }
        None => false,
    }
}

/// The hardware of the reference matrix (`--cpu "CPU X" --ram "32 GB" --gpu "GPU Y" --nvme "1 TB"
/// --secure-boot off`, UEFI 2.9).
pub fn hardware() -> HardwareInfo {
    HardwareInfo {
        cpu: "CPU X".into(),
        ram: "32 GB".into(),
        gpu: "GPU Y".into(),
        nvme: "1 TB".into(),
        uefi_version: "2.9".into(),
        secure_boot: "OFF".into(),
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Diff {
    /// largest per-channel difference
    pub max: u8,
    /// mean absolute per-channel difference over all samples
    pub mean: f64,
    /// share of pixels with any channel different
    pub share: f64,
    pub differing: usize,
    pub pixels: usize,
}

impl Diff {
    pub fn exact(&self) -> bool {
        self.max == 0
    }
}

pub fn diff(a: &Image, b: &Image) -> Result<Diff, String> {
    if a.width != b.width || a.height != b.height || a.mode != b.mode {
        return Err(format!(
            "size/mode {}x{} {:?} vs {}x{} {:?}",
            a.width, a.height, a.mode, b.width, b.height, b.mode
        ));
    }
    let bands = a.mode.bands();
    let (mut max, mut sum, mut differing) = (0u8, 0u64, 0usize);
    for (pa, pb) in a.data.chunks_exact(bands).zip(b.data.chunks_exact(bands)) {
        let mut any = false;
        for (x, y) in pa.iter().zip(pb) {
            let d = x.abs_diff(*y);
            if d != 0 {
                any = true;
                max = max.max(d);
                sum += u64::from(d);
            }
        }
        differing += usize::from(any);
    }
    let pixels = a.width * a.height;
    Ok(Diff {
        max,
        mean: sum as f64 / (pixels * bands) as f64,
        share: differing as f64 / pixels as f64,
        differing,
        pixels,
    })
}

/// The first differing pixel: `(x, y, a, b)`.
pub fn first_difference(a: &Image, b: &Image) -> Option<(usize, usize, Vec<u8>, Vec<u8>)> {
    let bands = a.mode.bands();
    a.data
        .chunks_exact(bands)
        .zip(b.data.chunks_exact(bands))
        .enumerate()
        .find(|(_, (pa, pb))| pa != pb)
        .map(|(i, (pa, pb))| (i % a.width, i / a.width, pa.to_vec(), pb.to_vec()))
}
