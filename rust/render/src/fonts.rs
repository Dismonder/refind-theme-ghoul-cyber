//! `find_font`, `find_cjk_font`, `is_monospace_font_available`: the same candidate lists as the original.

use crate::error::{Result, ThemeError};
use crate::types::{expanduser, resolve, windows_dir};
use pilkit::font::Font;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    /// `PREFERRED_FONT`: `--font`, used wherever a renderer has no font of its own.
    static PREFERRED_FONT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Sets `PREFERRED_FONT`; returns the previous value.
pub fn set_preferred_font(font: Option<PathBuf>) -> Option<PathBuf> {
    PREFERRED_FONT.with(|p| p.replace(font))
}

pub fn font_candidates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = [
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    for name in [
        "CascadiaMono.ttf",
        "CascadiaCode.ttf",
        "consola.ttf",
        "lucon.ttf",
        "cour.ttf",
    ] {
        list.push(windows_dir().join("Fonts").join(name));
    }
    list
}

pub fn cjk_font_candidates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = [
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    for name in ["msgothic.ttc", "YuGothR.ttc"] {
        list.push(windows_dir().join("Fonts").join(name));
    }
    list
}

/// `ImageFont.truetype("DejaVuSansMono.ttf", size)`: Pillow looks the bare name up in the system
/// font directories (case-insensitive file name, recursive).
fn truetype_by_name(name: &str, size: f64) -> std::result::Result<Font, pilkit::Error> {
    if let Ok(font) = Font::truetype(Path::new(name), size) {
        return Ok(font);
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        dirs.push(windows_dir().join("Fonts"));
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
        }
    } else {
        for dir in ["/usr/share/fonts", "/usr/local/share/fonts"] {
            dirs.push(PathBuf::from(dir));
        }
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(&home).join(".fonts"));
            dirs.push(PathBuf::from(&home).join(".local/share/fonts"));
        }
        if let Ok(xdg) = std::env::var("XDG_DATA_DIRS") {
            dirs.extend(
                xdg.split(':')
                    .filter(|d| !d.is_empty())
                    .map(|d| PathBuf::from(d).join("fonts")),
            );
        }
    }
    walk_find(dirs, name, |path| Font::truetype(path, size).ok())
        .ok_or_else(|| pilkit::Error::Font(format!("cannot open resource: {name}")))
}

/// Walks `dirs` for a file called `name` (case-insensitive) that `open` accepts. Like `os.walk`
/// (`followlinks=False`) it lists symlinked directories but never descends into them; the std file
/// type also reports Windows junctions as links, where Python 3.12 would descend (a loop-safe superset).
fn walk_find<T>(dirs: Vec<PathBuf>, name: &str, mut open: impl FnMut(&Path) -> Option<T>) -> Option<T> {
    let wanted = name.to_lowercase();
    let mut stack = dirs;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let kind = entry.file_type().ok();
            if kind.is_some_and(|k| k.is_dir()) {
                stack.push(path);
            } else if kind.is_some_and(|k| k.is_symlink()) && path.is_dir() {
                // a link to a directory is a dirname for os.walk: never a file match, never entered
            } else if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase() == wanted)
                && let Some(found) = open(&path)
            {
                return Some(found);
            }
        }
    }
    None
}

/// `find_font(explicit, size)`: a Unicode monospace TrueType/OpenType font.
pub fn find_font(explicit: Option<&Path>, size: i64) -> Result<Font> {
    let preferred = PREFERRED_FONT.with(|p| p.borrow().clone());
    let explicit = explicit.map(Path::to_path_buf).or(preferred);
    let size = size as f64;
    if let Some(explicit) = explicit {
        // a mistyped --font must not silently turn into the system font
        let path = resolve(&expanduser(&explicit));
        if !path.is_file() {
            return Err(ThemeError::FontMissing(explicit));
        }
        return Font::truetype(&path, size).map_err(|e| ThemeError::FontUnreadable {
            font: explicit,
            reason: e.to_string(),
        });
    }
    for candidate in font_candidates() {
        if candidate.is_file()
            && let Ok(font) = Font::truetype(&candidate, size)
        {
            return Ok(font);
        }
    }
    truetype_by_name("DejaVuSansMono.ttf", size).map_err(|_| ThemeError::NoFont)
}

/// `is_monospace_font_available(explicit)`.
pub fn is_monospace_font_available(explicit: Option<&Path>) -> bool {
    find_font(explicit, 12).is_ok()
}

/// `find_cjk_font(size)`: a CJK-capable font, or `None` when the host has no CJK coverage.
pub fn find_cjk_font(size: i64) -> Option<Font> {
    cjk_font_candidates()
        .into_iter()
        .filter(|c| c.is_file())
        .find_map(|c| Font::truetype(&c, size as f64).ok())
}

#[cfg(test)]
mod tests {
    use super::walk_find;
    use std::path::Path;

    /// Makes `link` a directory link to `target`; `None` (with a printed reason) where the OS refuses.
    fn dir_link(target: &Path, link: &Path) -> Option<()> {
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target, link).is_ok();
        // symlinks need a privilege on Windows; a junction does not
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
        made.then_some(())
    }

    #[test]
    fn walk_does_not_follow_directory_links() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let fonts = root.join("fonts");
        std::fs::create_dir_all(fonts.join("sub")).unwrap();
        std::fs::write(fonts.join("sub").join("Mono.ttf"), b"x").unwrap();
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("Mono.ttf"), b"x").unwrap();
        // a loop back to the parent and a link to a tree outside the font directory
        let (Some(()), Some(())) = (
            dir_link(&fonts, &fonts.join("sub").join("loop")),
            dir_link(&outside, &fonts.join("out")),
        ) else {
            return;
        };
        let mut visited = Vec::new();
        let none = walk_find(vec![fonts.clone()], "mono.ttf", |p| {
            visited.push(p.to_path_buf());
            None::<()>
        });
        assert!(none.is_none());
        assert_eq!(
            visited,
            vec![fonts.join("sub").join("Mono.ttf")],
            "only the real file is visited"
        );
    }
}
