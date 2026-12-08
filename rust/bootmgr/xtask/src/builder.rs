//! Runs the Rust theme builder (`--build-only --boot-manager native`) to get the ESP folder the
//! scenarios boot. The builder embeds the image `cargo xtask build` made, so the program under test is
//! the one that was just built from the same sources. Nothing here installs anything: the builder is
//! only ever started with `--build-only` and an output folder below `target/`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use crate::{Res, out_dir, root};

const EXE: &str = if cfg!(windows) {
    "build_and_deploy_theme.exe"
} else {
    "build_and_deploy_theme"
};

fn repo() -> PathBuf {
    root().join("../..")
}

/// `GHOUL_BUILDER_EXE` (a builder that has the image embedded), else the workspace built here into
/// `GHOUL_BUILDER_TARGET` (default `target/builder-ws`) with `GHOUL_BOOTMGR_EFI` pointing at the image.
fn builder_exe() -> Res<PathBuf> {
    static EXE_PATH: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    EXE_PATH
        .get_or_init(|| {
            if let Some(exe) = std::env::var_os("GHOUL_BUILDER_EXE") {
                return Ok(PathBuf::from(exe));
            }
            let target = std::env::var_os("GHOUL_BUILDER_TARGET")
                .map_or_else(|| out_dir().join("builder-ws"), PathBuf::from);
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            let status = Command::new(cargo)
                .current_dir(root().join(".."))
                .env("CARGO_TARGET_DIR", &target)
                .env("GHOUL_BOOTMGR_EFI", out_dir().join("ghoulx64.efi"))
                .args(["build", "--release", "-p", "build_and_deploy_theme"])
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                Ok(target.join("release").join(EXE))
            } else {
                Err("cargo build of the Rust builder failed".to_string())
            }
        })
        .clone()
        .map_err(Into::into)
}

/// `<name>/esp` of a builder run: the ESP content (`EFI/ghoul/...`). `config` is the text of a
/// `boot-config.json`, or `None` for `--no-config`. Runs are cached by name.
pub fn esp_tree(name: &str, config: Option<&str>) -> Res<PathBuf> {
    static DONE: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());
    // one builder run at a time: scenarios share the cache and the output folders
    let mut done = DONE.lock().map_err(|_| "builder cache poisoned")?;
    if let Some((_, tree)) = done.iter().find(|(n, _)| n == name) {
        return Ok(tree.clone());
    }
    let exe = builder_exe()?;
    let out = out_dir().join(format!("builder-{name}"));
    let mut cmd = Command::new(exe);
    cmd.env("GHOUL_CYBER_HOME", repo().canonicalize()?)
        .args(["--build-only", "--boot-manager", "native"])
        .args(["--resolution", "1920x1080", "--bluetooth", "off"])
        .args(["--cpu", "CPU TEST", "--ram", "16 GB", "--gpu", "GPU TEST"])
        .args([
            "--nvme",
            "NVME TEST",
            "--uefi-version",
            "2.9",
            "--secure-boot",
            "off",
        ])
        .arg("--output-dir")
        .arg(&out);
    match config {
        None => {
            cmd.arg("--no-config");
        }
        Some(text) => {
            let file = out_dir().join(format!("builder-{name}.json"));
            std::fs::write(&file, text)?;
            cmd.arg("--config").arg(&file);
        }
    }
    let result = cmd.output()?;
    let stdout = String::from_utf8_lossy(&result.stdout);
    if !result.status.success() {
        return Err(format!(
            "the builder failed ({}): {stdout}{}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    println!("[builder-{name}] {}", stdout.trim().replace('\n', " | "));
    let tree = out.join("esp");
    done.push((name.to_string(), tree.clone()));
    Ok(tree)
}

/// Every file below `dir` as (`prefix/relative`, bytes).
pub fn read_files(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) -> Res<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = if prefix.is_empty() {
            e.file_name().to_string_lossy().into_owned()
        } else {
            format!("{prefix}/{}", e.file_name().to_string_lossy())
        };
        if e.file_type()?.is_dir() {
            read_files(&e.path(), &name, out)?;
        } else {
            out.push((name, std::fs::read(e.path())?));
        }
    }
    Ok(())
}
