//! Module-level constants, dataclasses and the icon geometry (`configure_geometry`) of the builder.

use serde_json::{Value, json};
use std::fmt;
use std::path::{Component, Path, PathBuf};

pub const THEME_NAME: &str = "ghoul-cyber";
pub const DEFAULT_ACCENT: [u8; 3] = [255, 0, 60];
pub const ASSET_STEMS: [&str; 7] = [
    "background",
    "selection_box",
    "selection_item_windev",
    "selection_item_wingame",
    "selection_item_linux",
    "bios",
    "power",
];
pub const OPTIONAL_ASSET_STEMS: [&str; 3] = ["background_overlay", "background_effect", "card_linux"];
pub const IMAGE_SUFFIXES: [&str; 3] = [".png", ".jpg", ".jpeg"];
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
pub const BADGE_ICON_NAMES: [&str; 5] = ["vol_internal", "vol_external", "vol_optical", "vol_net", "vol_efi"];
pub const NUMBERED_CARDS: [&str; 6] = ["win_dev", "win_game", "cachyos", "linux", "windows", "arch"];
/// Card asset stem -> card key (the painted cards whose number gets replaced).
pub const CARD_STEMS: [(&str, &str); 4] = [
    ("selection_item_windev", "win_dev"),
    ("selection_item_wingame", "win_game"),
    ("selection_item_linux", "cachyos"),
    ("card_linux", "linux"),
];
pub const NAV_LEFT: &str = "_SELECT OS    [ ↑ ][ ↓ ] NAVIGATE    [ ";
pub const NAV_ENTER: &str = "ENTER";
pub const NAV_RIGHT: &str = " ] SELECT    [ E ] EDIT BOOT    [ TAB ] INFO";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolution {
    pub width: i64,
    pub height: i64,
}

impl fmt::Display for Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

impl Resolution {
    /// The `Resolution` object of the builder-core JSON adapters.
    pub fn to_value(self) -> Value {
        json!({"$object": "Resolution", "attrs": {"width": self.width, "height": self.height}})
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareInfo {
    pub cpu: String,
    pub ram: String,
    pub gpu: String,
    pub nvme: String,
    pub uefi_version: String,
    pub secure_boot: String,
}

impl Default for HardwareInfo {
    fn default() -> Self {
        HardwareInfo {
            cpu: "UNKNOWN".into(),
            ram: "UNKNOWN".into(),
            gpu: "UNKNOWN".into(),
            nvme: "UNKNOWN".into(),
            uefi_version: "2.9".into(),
            secure_boot: "OFF".into(),
        }
    }
}

impl HardwareInfo {
    pub fn to_value(&self) -> Value {
        json!({"$object": "HardwareInfo", "attrs": {
            "cpu": self.cpu, "ram": self.ram, "gpu": self.gpu, "nvme": self.nvme,
            "uefi_version": self.uefi_version, "secure_boot": self.secure_boot,
        }})
    }
}

#[derive(Debug, Clone)]
pub struct Skin {
    pub name: String,
    pub art: PathBuf,
    pub accent: [u8; 3],
    pub title: String,
    pub kanji: String,
    pub tagline: String,
    pub art_brightness: f64,
}

impl Skin {
    /// `GHOUL_HUD`: the original theme's HUD texts, used when its baked overlay is switched off.
    pub fn ghoul_hud() -> Skin {
        Skin {
            name: THEME_NAME.into(),
            art: PathBuf::from("background.png"),
            accent: DEFAULT_ACCENT,
            title: "GHOUL_CORE_v2.6".into(),
            kanji: "死神核".into(),
            tagline: "[ 1000 - 7 = ??? ]".into(),
            art_brightness: 1.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThemeBuild {
    pub output_dir: PathBuf,
    pub resolution: Resolution,
    pub files: Vec<PathBuf>,
}

/// The module globals `configure_geometry` sets (BIG_ICON_SIZE, SMALL_ICON_SIZE, ...).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub big: i64,
    pub small: i64,
    pub selection_scale: f64,
    pub badge: i64,
    pub selection_big: i64,
    pub selection_small: i64,
}

impl Geometry {
    pub fn configure(big: i64, small: i64, selection_scale: f64) -> Geometry {
        Geometry {
            big,
            small,
            selection_scale,
            badge: 16.max(big.div_euclid(4)),
            selection_big: crate::util::round(big as f64 * selection_scale),
            selection_small: crate::util::round(small as f64 * selection_scale),
        }
    }

    /// `IMAGE_SIZES`: relative path -> expected size (`background.png` is (0, 0): the resolution).
    pub fn image_sizes(&self) -> Vec<(String, (i64, i64))> {
        let mut sizes = vec![
            ("background.png".to_string(), (0, 0)),
            (
                "selection_big.png".to_string(),
                (self.selection_big, self.selection_big),
            ),
            (
                "selection_small.png".to_string(),
                (self.selection_small, self.selection_small),
            ),
        ];
        let groups: [(&[&str], i64); 3] = [
            (&OS_ICON_NAMES, self.big),
            (&TOOL_ICON_NAMES, self.small),
            (&BADGE_ICON_NAMES, self.badge),
        ];
        for (names, size) in groups {
            for name in names {
                sizes.push((format!("icons/{name}.png"), (size, size)));
            }
        }
        sizes
    }

    /// `OWNED_RELATIVE_PATHS`: the images, `theme.conf` and `install-state.json`.
    pub fn owned_relative_paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = self.image_sizes().into_iter().map(|(p, _)| p).collect();
        paths.push("theme.conf".into());
        paths.push("install-state.json".into());
        paths
    }
}

/// Windows font directory as the builder derives it: `WINDIR`, else `SystemRoot`, else `C:\Windows`.
pub fn windows_dir() -> PathBuf {
    for var in ["WINDIR", "SystemRoot"] {
        if let Ok(v) = std::env::var(var)
            && !v.is_empty()
        {
            return PathBuf::from(v);
        }
    }
    PathBuf::from(r"C:\Windows")
}

/// `Path.expanduser().resolve()` (non-strict): absolute, `.` and `..` folded even where the path does
/// not exist yet, the existing part taken from the file system (links followed, its own letter case),
/// and without the Windows `\\?\` prefix `canonicalize` adds. On Windows Python folds `..` first
/// (`ntpath.normpath`), then resolves the longest existing prefix and appends the rest; on POSIX
/// (`posixpath.realpath`) a link is followed before a following `..` is applied: see [`follow_links`].
pub fn resolve(path: &Path) -> PathBuf {
    let expanded = expanduser(path);
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir().unwrap_or_default().join(expanded)
    };
    if cfg!(unix) {
        let mut out = PathBuf::new();
        follow_links(&mut out, &absolute, &mut 0);
        return out;
    }
    let mut folded = PathBuf::new();
    for part in absolute.components() {
        match part {
            std::path::Component::ParentDir => {
                folded.pop();
            }
            std::path::Component::CurDir => {}
            other => folded.push(other.as_os_str()),
        }
    }
    let mut existing = folded.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(&existing) {
            let mut out = strip_verbatim(real);
            out.extend(tail.iter().rev());
            return out;
        }
        match (existing.file_name().map(ToOwned::to_owned), existing.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name);
                existing = parent.to_path_buf();
            }
            _ => return folded,
        }
    }
}

/// CPython `posixpath._joinrealpath` (non-strict): appends `rest` to `out` component by component,
/// following a link where it is met (so `link/..` is the parent of the link target) and tolerating a
/// tail that does not exist. After 40 links the rest is appended unresolved (a link loop); `false`
/// means the walk stopped that way.
fn follow_links(out: &mut PathBuf, rest: &Path, hops: &mut u32) -> bool {
    let mut parts = rest.components();
    while let Some(part) = parts.next() {
        match part {
            Component::Prefix(_) => *out = PathBuf::from(part.as_os_str()),
            Component::RootDir => out.push(part.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => {
                let next = out.join(name);
                let target = std::fs::symlink_metadata(&next)
                    .ok()
                    .filter(|m| m.file_type().is_symlink())
                    .and_then(|_| std::fs::read_link(&next).ok());
                let Some(target) = target else {
                    *out = next;
                    continue;
                };
                *hops += 1;
                let ok = *hops <= 40 && follow_links(out, &target, hops);
                if !ok {
                    if *hops > 40 {
                        *out = next;
                    }
                    if !parts.as_path().as_os_str().is_empty() {
                        out.push(parts.as_path());
                    }
                    return false;
                }
            }
        }
    }
    true
}

/// `\\?\C:\x` -> `C:\x`; a UNC path keeps its prefix.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

/// `Path.expanduser()` for a leading `~`.
pub fn expanduser(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" || text.starts_with("~/") || text.starts_with("~\\") {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"));
        if let Ok(home) = home {
            return PathBuf::from(home).join(text[1..].trim_start_matches(['/', '\\']));
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory link `link` -> `target` (a junction on Windows: symlinks need a privilege there).
    fn dir_link(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target, link).is_ok();
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success());
        if !made {
            println!("SKIP: cannot create a directory link here");
        }
        made
    }

    fn resolve_links(path: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        follow_links(&mut out, path, &mut 0);
        out
    }

    /// `<root>/a/b/target`, a link `<root>/link` to it, and `<root>` as the file system spells it.
    fn linked() -> Option<(tempfile::TempDir, PathBuf)> {
        let dir = tempfile::tempdir().unwrap();
        let root = resolve(dir.path());
        std::fs::create_dir_all(root.join("a").join("b").join("target")).unwrap();
        dir_link(&root.join("a").join("b").join("target"), &root.join("link")).then_some((dir, root))
    }

    // Python 3.12 posixpath.realpath: `link/../x` is `parent(target)/x`, not `parent(link)/x`.
    #[test]
    fn dot_dot_after_a_link_goes_to_the_parent_of_its_target() {
        let Some((_dir, root)) = linked() else { return };
        let got = resolve_links(&root.join("link").join("..").join("x"));
        assert_eq!(got, root.join("a").join("b").join("x"));
        // a missing tail after the link is kept as is, and its own `..` is folded textually
        let got = resolve_links(&root.join("link").join("new").join("..").join("y"));
        assert_eq!(got, root.join("a").join("b").join("target").join("y"));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_follows_links_before_dot_dot_on_posix() {
        let Some((_dir, root)) = linked() else { return };
        assert_eq!(
            resolve(&root.join("link").join("..").join("x")),
            root.join("a").join("b").join("x")
        );
        // relative link target, resolved against the folder holding the link
        std::os::unix::fs::symlink("a/b", root.join("rel")).unwrap();
        assert_eq!(
            resolve(&root.join("rel").join("..").join("z")),
            root.join("a").join("z")
        );
        // a link loop stops with the rest appended unresolved instead of hanging
        std::os::unix::fs::symlink("loop", root.join("loop")).unwrap();
        assert_eq!(resolve(&root.join("loop").join("q")), root.join("loop").join("q"));
    }
}
