//! The built theme as deployment sees it: owned paths, `install-state.json`, validation by recorded
//! hashes, copying into rEFInd and publishing. Image decoding (Pillow in the original) is left to an
//! `ImageVerifier` supplied by whoever built the theme.

use crate::adapt::{FileTransaction, Resolution, parse_resolution};
use crate::sys::{Result, ThemeError, io_text};
use crate::util::{is_inside, py_round, resolve, safe_child, sha256_file};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const THEME_NAME: &str = "ghoul-cyber";
pub const MANAGED_BEGIN: &str = "# BEGIN ghoul-cyber managed theme";
pub const MANAGED_INCLUDE: &str = "include themes/ghoul-cyber/theme.conf";
pub const MANAGED_END: &str = "# END ghoul-cyber managed theme";

pub const OS_ICON_NAMES: [&str; 11] = [
    "os_win",
    "os_win_dev",
    "os_win_game",
    "os_cachyos",
    "os_linux",
    "os_arch",
    "os_ubuntu",
    "os_debian",
    "os_fedora",
    "os_mac",
    "os_unknown",
];
pub const TOOL_ICON_NAMES: [&str; 24] = [
    "tool_firmware",
    "tool_shutdown",
    "tool_reboot",
    "tool_shell",
    "tool_memtest",
    "tool_mok_tool",
    "tool_netboot",
    "tool_part",
    "tool_rescue",
    "tool_fwupdate",
    "func_firmware",
    "func_shutdown",
    "func_reset",
    "func_about",
    "func_exit",
    "func_hidden",
    "func_bootorder",
    "func_csr_rotate",
    "arrow_left",
    "arrow_right",
    "mouse",
    "func_install",
    "tool_windows_rescue",
    "tool_apple_rescue",
];
pub const BADGE_ICON_NAMES: [&str; 5] = [
    "vol_internal",
    "vol_external",
    "vol_optical",
    "vol_net",
    "vol_efi",
];

/// Icon geometry recorded in `install-state.json` (`configure_geometry`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub big: i64,
    pub small: i64,
    pub selection_scale: f64,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            big: 768,
            small: 240,
            selection_scale: 1.125,
        }
    }
}

/// `IMAGE_SIZES`: relative path to expected size; `background.png` is `(0, 0)` (the resolution).
pub fn image_sizes(g: Geometry) -> Vec<(String, (i64, i64))> {
    let badge = (g.big / 4).max(16);
    let sel_big = py_round(g.big as f64 * g.selection_scale);
    let sel_small = py_round(g.small as f64 * g.selection_scale);
    let mut sizes = vec![
        ("background.png".to_string(), (0, 0)),
        ("selection_big.png".to_string(), (sel_big, sel_big)),
        ("selection_small.png".to_string(), (sel_small, sel_small)),
    ];
    sizes.extend(
        OS_ICON_NAMES
            .iter()
            .map(|n| (format!("icons/{n}.png"), (g.big, g.big))),
    );
    sizes.extend(
        TOOL_ICON_NAMES
            .iter()
            .map(|n| (format!("icons/{n}.png"), (g.small, g.small))),
    );
    sizes.extend(
        BADGE_ICON_NAMES
            .iter()
            .map(|n| (format!("icons/{n}.png"), (badge, badge))),
    );
    sizes
}

/// `OWNED_RELATIVE_PATHS`.
pub fn owned_relative_paths() -> Vec<String> {
    let mut paths: Vec<String> = image_sizes(Geometry::default())
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    paths.push("theme.conf".into());
    paths.push("install-state.json".into());
    paths
}

/// What the original does with Pillow: open the image, check size and RGBA.
pub trait ImageVerifier {
    fn verify(&self, path: &Path, expected: (i64, i64)) -> Result<()>;
}

fn geometry_of(state: &Value) -> Geometry {
    let default = Geometry::default();
    match state.get("geometry").and_then(Value::as_object) {
        Some(g) => Geometry {
            big: g.get("big").and_then(Value::as_i64).unwrap_or(default.big),
            small: g
                .get("small")
                .and_then(Value::as_i64)
                .unwrap_or(default.small),
            selection_scale: g
                .get("selection_scale")
                .and_then(Value::as_f64)
                .unwrap_or(default.selection_scale),
        },
        None => default,
    }
}

/// `validate_theme`: every owned image, `theme.conf` and `install-state.json`. Without a verifier
/// the recorded SHA-256 of every file is checked instead (`verify_images=False`).
pub fn validate_theme(
    root: &Path,
    resolution: Resolution,
    verifier: Option<&dyn ImageVerifier>,
) -> Result<Vec<PathBuf>> {
    let root = resolve(root);
    let state_path = root.join("install-state.json");
    let invalid =
        |why: String| ThemeError::new(format!("generated install-state.json is invalid: {why}"));
    let text = std::fs::read(&state_path).map_err(|e| invalid(io_text(&e)))?;
    let state: Value = serde_json::from_slice(&text).map_err(|e| invalid(e.to_string()))?;
    if state.get("format_version").and_then(Value::as_i64) != Some(1)
        || state.get("resolution").and_then(Value::as_str) != Some(&resolution.to_string())
    {
        return Err(ThemeError::new(
            "generated install-state.json has incompatible metadata",
        ));
    }
    let hashes = state
        .get("sha256")
        .filter(|v| !v.is_null() && **v != Value::Bool(false));
    let recorded = |name: &str| {
        hashes
            .and_then(|h| h.get(name))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let mut files = Vec::new();
    for (relative, expected_size) in image_sizes(geometry_of(&state)) {
        let path = safe_child(&root, &relative)?;
        if !path.is_file() {
            return Err(ThemeError::new(format!(
                "generated image is missing: {}",
                path.display()
            )));
        }
        let expected = if relative == "background.png" {
            (resolution.width, resolution.height)
        } else {
            expected_size
        };
        match verifier {
            None => {
                let wanted = recorded(&relative);
                if wanted.is_empty() || wanted != sha256_file(&path).unwrap_or_default() {
                    return Err(ThemeError::new(format!(
                        "generated image has changed since the build: {}",
                        path.display()
                    )));
                }
            }
            Some(v) => v.verify(&path, expected)?,
        }
        files.push(path);
    }
    let config_path = root.join("theme.conf");
    let config_text = std::fs::read(&config_path).map_err(|_| {
        ThemeError::new(format!(
            "generated theme.conf is missing: {}",
            config_path.display()
        ))
    })?;
    let starts = config_text.starts_with(b"banner themes/ghoul-cyber/background.png\n");
    if !starts || recorded("theme.conf") != sha256_file(&config_path).unwrap_or_default() {
        return Err(ThemeError::new(format!(
            "generated theme.conf is inconsistent: {}",
            config_path.display()
        )));
    }
    files.push(config_path);
    files.push(state_path);
    Ok(files)
}

/// `_load_theme_state`.
pub fn load_theme_state(
    theme_source: &Path,
    verifier: Option<&dyn ImageVerifier>,
) -> Result<(Value, Resolution)> {
    let invalid = |why: String| ThemeError::new(format!("invalid theme state: {why}"));
    let raw =
        std::fs::read(theme_source.join("install-state.json")).map_err(|e| invalid(io_text(&e)))?;
    let state: Value = serde_json::from_slice(&raw).map_err(|e| invalid(e.to_string()))?;
    let wanted = match state.get("resolution") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => return Err(invalid("'resolution'".into())),
    };
    let resolution = parse_resolution(&wanted).map_err(|e| invalid(e.message))?;
    validate_theme(theme_source, resolution, verifier)?;
    Ok((state, resolution))
}

/// `copy_owned_theme`: every owned file into `<refind_dir>/themes/ghoul-cyber`, through `transaction`.
pub fn copy_owned_theme(
    source: &Path,
    refind_dir: &Path,
    transaction: &mut FileTransaction,
) -> Result<PathBuf> {
    let source = resolve(source);
    let destination = resolve(&refind_dir.join("themes").join(THEME_NAME));
    if !is_inside(&destination, &resolve(refind_dir)) {
        return Err(ThemeError::new(
            "theme destination escapes the rEFInd directory",
        ));
    }
    for relative in owned_relative_paths() {
        let source_file = safe_child(&source, &relative)?;
        let destination_file = safe_child(&destination, &relative)?;
        transaction
            .copy_file(source_file, destination_file, None)
            .map_err(crate::sys::from_port)?;
    }
    Ok(destination)
}

/// `publish_owned_theme`: copy only the owned files, each through a temporary file and a rename.
pub fn publish_owned_theme(staging: &Path, output: &Path) -> Result<Vec<PathBuf>> {
    let staging = resolve(staging);
    let output = resolve(&crate::util::expanduser(
        output,
        std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok(),
    ));
    std::fs::create_dir_all(&output).map_err(|e| ThemeError::new(io_text(&e)))?;
    let mut published = Vec::new();
    for relative in owned_relative_paths() {
        let source = safe_child(&staging, &relative)?;
        let target = safe_child(&output, &relative)?;
        if !source.is_file() {
            return Err(ThemeError::new(format!(
                "staging file is missing: {}",
                source.display()
            )));
        }
        let parent = target.parent().unwrap_or(&output);
        std::fs::create_dir_all(parent).map_err(|e| ThemeError::new(io_text(&e)))?;
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let temporary = parent.join(format!(".{name}.{}.tmp", std::process::id()));
        let outcome =
            std::fs::copy(&source, &temporary).and_then(|_| std::fs::rename(&temporary, &target));
        if temporary.exists() {
            let _ = std::fs::remove_file(&temporary);
        }
        outcome.map_err(|e| ThemeError::new(io_text(&e)))?;
        published.push(target);
    }
    Ok(published)
}

/// `_progress`: `[step/5] message`.
pub fn progress(step: u32, message: &str) -> String {
    format!("[{step}/5] {message}")
}
