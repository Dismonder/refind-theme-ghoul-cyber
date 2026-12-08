//! `make_release` against `tools/make_release.py`, run with the same arguments into two folders.
//!
//! The tests marked `#[ignore]` need Python 3.12 with Pillow and `git`, and take minutes (the
//! Python builder needs 1.5 to 5 minutes per package): `cargo test -- --ignored`.
//!
//! What is compared: the file names, the member names of every archive (in order), the text
//! members byte for byte (`install-state.json` without its `sha256` table: those are the hashes
//! of PNG files, whose bytes differ by design, ADR-006), the PNG members pixel by pixel, the
//! `SHA256SUMS.txt` layout, standard output and error without the parts that are timing, paths or
//! random names, and the exit code.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use regex_lite::Regex;
use zip::ZipArchive;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

struct Outcome {
    stdout: String,
    stderr: String,
    code: i32,
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn python(args: &[&str]) -> Outcome {
    let output = Command::new("python")
        .arg(repo().join("tools/make_release.py"))
        .args(args)
        .env("PYTHONUTF8", "1")
        .env("COLUMNS", "80")
        .output()
        .expect("python");
    Outcome {
        stdout: text(&output.stdout),
        stderr: text(&output.stderr),
        code: output.status.code().unwrap_or(-1),
    }
}

fn rust(args: &[&str]) -> Outcome {
    let output = Command::new(env!("CARGO_BIN_EXE_make_release"))
        .args(args)
        .env("GHOUL_CYBER_HOME", repo())
        .env("COLUMNS", "80")
        .output()
        .expect("make_release");
    Outcome {
        stdout: text(&output.stdout),
        stderr: text(&output.stderr),
        code: output.status.code().unwrap_or(-1),
    }
}

fn open(path: &Path) -> ZipArchive<File> {
    ZipArchive::new(File::open(path).unwrap()).unwrap()
}

fn names(archive: &mut ZipArchive<File>) -> Vec<String> {
    (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().to_string())
        .collect()
}

fn member(archive: &mut ZipArchive<File>, name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

/// A PNG as RGBA8 pixels, whatever its colour type.
fn pixels(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    let data = &buffer[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => panic!("indexed PNG not expanded"),
    };
    (info.width, info.height, rgba)
}

fn without_hashes(bytes: &[u8]) -> serde_json::Value {
    let mut value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    value.as_object_mut().unwrap().remove("sha256");
    value
}

/// Standard output with the parts that are timing, paths or random names made equal, split into
/// the lines a worker prints (`[n/5] ...`) and the lines of the parent: Python's parent buffers
/// its output while the workers write at once, so only each group has an order.
fn normalized(text: &str, out: &Path) -> (Vec<String>, Vec<String>) {
    let tmp = Regex::new(r"[^ ]*ghoul-release-[A-Za-z0-9_]+").unwrap();
    let out_shown = out.to_string_lossy().replace('/', "\\");
    let (mut worker, mut parent) = (Vec::new(), Vec::new());
    for line in text.lines() {
        let line = line
            .replace(&out_shown, "<OUT>")
            .replace(&*out.to_string_lossy(), "<OUT>");
        let line = tmp.replace_all(&line, "<TMP>").into_owned();
        // sizes of archives differ with the PNG streams
        let line = Regex::new(r"[0-9.]+ MB|\([0-9]+ MB\)")
            .unwrap()
            .replace_all(&line, "<SIZE>")
            .into_owned();
        if line.starts_with("[") {
            worker.push(line);
        } else {
            parent.push(line);
        }
    }
    (worker, parent)
}

fn compare_folders(py: &Path, rs: &Path, version: &str) {
    let (py, rs) = (py.join(version), rs.join(version));
    let list = |dir: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let files = list(&py);
    assert_eq!(files, list(&rs), "file names");
    let mut checked_png = 0;
    for file in files.iter().filter(|f| f.ends_with(".zip")) {
        let (mut a, mut b) = (open(&py.join(file)), open(&rs.join(file)));
        let members = names(&mut a);
        assert_eq!(members, names(&mut b), "{file}: member names");
        if file.starts_with("refind-theme-") {
            continue; // `git archive` of HEAD: the same git, the same names
        }
        for name in &members {
            let (left, right) = (member(&mut a, name), member(&mut b, name));
            if name.ends_with(".png") {
                assert_eq!(pixels(&left), pixels(&right), "{file}: {name} pixels");
                checked_png += 1;
            } else if name.ends_with("install-state.json") {
                assert_eq!(
                    without_hashes(&left),
                    without_hashes(&right),
                    "{file}: {name}"
                );
            } else {
                assert_eq!(left, right, "{file}: {name} bytes");
            }
        }
    }
    assert!(checked_png > 0 || !files.iter().any(|f| f.starts_with("ghoul-cyber-")));
    // SHA256SUMS.txt: the same archives, each line the digest of its own file
    let sums = |dir: &Path| -> BTreeMap<String, String> {
        let text = std::fs::read_to_string(dir.join("SHA256SUMS.txt")).unwrap();
        assert!(text.ends_with('\n') && !text.contains('\r'));
        text.lines()
            .map(|l| {
                let (hash, name) = l.split_once("  ").unwrap();
                assert_eq!(hash.len(), 64);
                (name.to_string(), hash.to_string())
            })
            .collect()
    };
    let (a, b) = (sums(&py), sums(&rs));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    let order: Vec<String> = std::fs::read_to_string(rs.join("SHA256SUMS.txt"))
        .unwrap()
        .lines()
        .map(|l| l.split_once("  ").unwrap().1.to_string())
        .collect();
    assert_eq!(
        order,
        std::fs::read_to_string(py.join("SHA256SUMS.txt"))
            .unwrap()
            .lines()
            .map(|l| l.split_once("  ").unwrap().1.to_string())
            .collect::<Vec<_>>(),
        "SHA256SUMS.txt order"
    );
}

#[test]
#[ignore = "needs Python 3.12 with Pillow and git; builds two packages with both programs (minutes)"]
fn the_same_release_as_the_python_original() {
    let tmp = tempfile::tempdir().unwrap();
    let (py_out, rs_out) = (tmp.path().join("py"), tmp.path().join("rs"));
    let run = |program: fn(&[&str]) -> Outcome, out: &Path| {
        program(&[
            "--version",
            "vcmp",
            "--out",
            out.to_str().unwrap(),
            "--themes",
            "ghoul-cyber",
            "night-city",
            "--resolutions",
            "1080p",
            "--jobs",
            "1",
        ])
    };
    let (py, rs) = (run(python, &py_out), run(rust, &rs_out));
    assert_eq!((py.code, rs.code), (0, 0), "{} / {}", py.stderr, rs.stderr);
    assert_eq!(py.stderr, rs.stderr);
    assert_eq!(
        normalized(&py.stdout, &py_out),
        normalized(&rs.stdout, &rs_out),
        "stdout"
    );
    compare_folders(&py_out, &rs_out, "vcmp");
}

#[test]
#[ignore = "needs Python 3.12 with Pillow; a few seconds per call"]
fn the_same_help_and_usage_errors_as_the_python_original() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().to_str().unwrap().to_string();
    let cases: Vec<Vec<&str>> = vec![
        vec!["--help"],
        vec!["-h"],
        vec!["--bogus"],
        vec!["stray", "--no-prebuilt"],
        vec!["--resolutions", "4k", "8k"],
        vec!["--resolutions=2k"],
        vec!["--jobs", "abc"],
        vec!["--jobs"],
        vec!["--out"],
        vec!["--no-prebuilt=1"],
        vec!["--v"],
        vec![
            "--themes",
            "nope",
            "alpha",
            "--version",
            "vx",
            "--out",
            &out,
        ],
    ];
    for args in cases {
        let (py, rs) = (python(&args), rust(&args));
        assert_eq!(py.code, rs.code, "{args:?}");
        assert_eq!(py.stdout, rs.stdout, "{args:?}");
        assert_eq!(py.stderr, rs.stderr, "{args:?}");
    }
}

#[test]
#[ignore = "needs Python 3.12 with Pillow and git (source archive of HEAD, about 100 MB each)"]
fn the_same_empty_and_invalid_pool_runs_as_the_python_original() {
    let tmp = tempfile::tempdir().unwrap();
    let (py_out, rs_out) = (tmp.path().join("py"), tmp.path().join("rs"));
    let args = |out: &Path, rest: &[&str]| -> Vec<String> {
        ["--version", "vx", "--out", out.to_str().unwrap()]
            .iter()
            .chain(rest)
            .map(ToString::to_string)
            .collect()
    };
    for rest in [vec!["--no-prebuilt"], vec!["--themes", "--jobs", "2"]] {
        let (a, b) = (args(&py_out, &rest), args(&rs_out, &rest));
        let (a, b): (Vec<&str>, Vec<&str>) = (
            a.iter().map(String::as_str).collect(),
            b.iter().map(String::as_str).collect(),
        );
        let (py, rs) = (python(&a), rust(&b));
        assert_eq!((py.code, &py.stderr), (rs.code, &rs.stderr), "{rest:?}");
        assert_eq!(
            normalized(&py.stdout, &py_out),
            normalized(&rs.stdout, &rs_out),
            "{rest:?}"
        );
        compare_folders(&py_out, &rs_out, "vx");
    }
    // a pool of no workers: the traceback of Python ends with the same line
    let rest = ["--themes", "--jobs", "0"];
    let (a, b) = (args(&py_out, &rest), args(&rs_out, &rest));
    let (py, rs) = (
        python(&a.iter().map(String::as_str).collect::<Vec<_>>()),
        rust(&b.iter().map(String::as_str).collect::<Vec<_>>()),
    );
    assert_eq!((py.code, rs.code), (1, 1));
    assert_eq!(
        py.stderr.trim_end().lines().last(),
        rs.stderr.trim_end().lines().last()
    );
    assert_eq!(
        normalized(&py.stdout, &py_out),
        normalized(&rs.stdout, &rs_out)
    );
}

/// Fast: the binary's own usage errors, no Python and no git.
#[test]
fn the_binary_reports_unknown_themes_without_touching_anything() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("rel");
    let result = rust(&[
        "--version",
        "v",
        "--out",
        out.to_str().unwrap(),
        "--themes",
        "no-such-theme",
        "alpha",
        "--no-prebuilt",
    ]);
    assert_eq!(result.code, 2);
    assert_eq!(result.stdout, "");
    assert!(
        result
            .stderr
            .ends_with("make_release.py: error: unknown themes: alpha, no-such-theme\n")
    );
    assert!(!out.exists());
}
