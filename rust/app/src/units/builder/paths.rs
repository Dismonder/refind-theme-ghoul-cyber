//! Files and paths the way Python's `pathlib` and `read_json_file` show them.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{pyjson, pyrepr};

pub const MAX_CONFIG_BYTES: u64 = 1_000_000;

/// `Path.resolve()` of a path that may not exist: `.` and `..` folded, links of the existing part followed.
pub fn resolve(path: &Path) -> PathBuf {
    deploy::util::resolve(path)
}

/// `Path(text).expanduser().resolve()`.
pub fn expand_and_resolve(path: &Path) -> PathBuf {
    let home = if cfg!(windows) {
        std::env::var("USERPROFILE")
    } else {
        std::env::var("HOME")
    };
    resolve(&deploy::util::expanduser(path, home.ok()))
}

/// A `pathlib.Path`: how Python prints it and the path the file system gets.
#[derive(Clone, Debug)]
pub struct PyPath {
    pub shown: String,
    pub fs: PathBuf,
}

impl PyPath {
    /// `Path(text)`: separators, `.` parts and doubled separators as `pathlib` normalises them.
    pub fn new(text: &str) -> PyPath {
        let shown = if cfg!(windows) {
            windows_text(text)
        } else {
            posix_text(text)
        };
        // Python opens `str(path)`, so `Path("")` is the working directory.
        let fs = PathBuf::from(&shown);
        PyPath { shown, fs }
    }

    /// `Path.name`.
    pub fn name(&self) -> &str {
        if self.shown == "." {
            return "";
        }
        let tail = self.shown.rsplit(['\\', '/']).next().unwrap_or("");
        // a bare drive or share has no name
        if cfg!(windows)
            && (tail.ends_with(':') || self.shown.starts_with(r"\\") && tail.is_empty())
        {
            return "";
        }
        tail
    }
}

fn parts_of(rest: &str, separators: &[char]) -> Vec<String> {
    rest.split(separators)
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_string)
        .collect()
}

fn posix_text(text: &str) -> String {
    let parts = parts_of(text, &['/']).join("/");
    // POSIX keeps exactly two leading slashes, any other number is one
    let root = match text.bytes().take_while(|b| *b == b'/').count() {
        0 => "",
        2 => "//",
        _ => "/",
    };
    match (root, parts.is_empty()) {
        ("", true) => ".".to_string(),
        (root, _) => format!("{root}{parts}"),
    }
}

fn windows_text(text: &str) -> String {
    let text = text.replace('/', "\\");
    // device paths (`\\?\C:\x`, `\\.\NUL`) are kept as written
    if text.starts_with(r"\\?\") || text.starts_with(r"\\.\") {
        return text;
    }
    let (drive, rest) = if let Some(unc) = text.strip_prefix(r"\\") {
        let mut halves = unc.splitn(3, '\\');
        match (halves.next(), halves.next()) {
            (Some(host), Some(share)) if !host.is_empty() && !share.is_empty() => {
                let used = 2 + host.len() + 1 + share.len();
                (format!(r"\\{host}\{share}"), text[used..].to_string())
            }
            _ => (String::new(), text.clone()),
        }
    } else if text.as_bytes().get(1) == Some(&b':') && text.as_bytes()[0].is_ascii_alphabetic() {
        (text[..2].to_string(), text[2..].to_string())
    } else {
        (String::new(), text.clone())
    };
    let rooted = rest.starts_with('\\') || drive.starts_with(r"\\");
    let parts = parts_of(&rest, &['\\']).join("\\");
    let root = if rooted { "\\" } else { "" };
    match (drive.is_empty(), root.is_empty(), parts.is_empty()) {
        (true, true, true) => ".".to_string(),
        _ => format!("{drive}{root}{parts}"),
    }
}

pub fn not_found(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(2)) || (cfg!(windows) && error.raw_os_error() == Some(3))
}

/// `Path.is_file()`: any failure to look counts as "no", as in Python.
pub fn is_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

/// `Path.is_dir()`.
pub fn is_dir(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// `read_json_file` (`build_and_deploy_theme.py:1105`), the failure as the message of the `ThemeError`.
pub fn read_json_file(path: &PyPath) -> Result<Value, String> {
    let shown = &path.shown;
    let meta = match std::fs::metadata(&path.fs) {
        Ok(meta) => meta,
        Err(error) if not_found(&error) => {
            return Err(format!("configuration not found: {shown}"));
        }
        Err(error) => {
            return Err(format!(
                "cannot read configuration {shown}: {}",
                os_text(&error, shown)
            ));
        }
    };
    if meta.len() > MAX_CONFIG_BYTES {
        return Err(format!(
            "configuration {shown} is larger than {} kB",
            MAX_CONFIG_BYTES / 1000
        ));
    }
    if meta.is_dir() {
        // `read_bytes()` on a folder: the text is the platform's
        let reason = if cfg!(windows) {
            "[Errno 13] Permission denied"
        } else {
            "[Errno 21] Is a directory"
        };
        return Err(format!(
            "cannot read configuration {shown}: {reason}: {}",
            pyrepr::repr(shown)
        ));
    }
    let bytes = std::fs::read(&path.fs).map_err(|error| {
        format!(
            "cannot read configuration {shown}: {}",
            os_text(&error, shown)
        )
    })?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(format!("configuration {shown} is not UTF-8 text"));
    };
    match pyjson::loads(text) {
        Ok(value) => Ok(value),
        Err(pyjson::Fail::Syntax(message)) => {
            Err(format!("cannot read configuration {shown}: {message}"))
        }
        Err(pyjson::Fail::Recursion) => Err(format!("configuration {shown} is nested too deeply")),
        // `json` accepts something this parser does not model: a configuration that does not parse
        Err(pyjson::Fail::Unsure) => {
            Err(format!("cannot read configuration {shown}: invalid JSON"))
        }
    }
}

/// `str(OSError)` for the common errors: `[Errno N] text: 'path'`.
pub fn os_text(error: &std::io::Error, shown: &str) -> String {
    let (code, text) = match error.raw_os_error() {
        Some(2 | 3) => (2, "No such file or directory"),
        Some(5 | 13) => (13, "Permission denied"),
        Some(code) => return format!("[Errno {code}] {error}: {}", pyrepr::repr(shown)),
        None => return error.to_string(),
    };
    format!("[Errno {code}] {text}: {}", pyrepr::repr(shown))
}

#[cfg(test)]
mod tests {
    use super::PyPath;

    #[test]
    fn pathlib_spellings() {
        if cfg!(windows) {
            assert_eq!(PyPath::new("a//b/./c").shown, r"a\b\c");
            assert_eq!(PyPath::new("C:/x/../y/").shown, r"C:\x\..\y");
            assert_eq!(PyPath::new(r"\\host\share\d").shown, r"\\host\share\d");
            assert_eq!(PyPath::new("c:rel").shown, "c:rel");
            assert_eq!(PyPath::new("/abs").shown, r"\abs");
            assert_eq!(PyPath::new("C:/").shown, r"C:\");
        } else {
            assert_eq!(PyPath::new("a//b/./c").shown, "a/b/c");
            assert_eq!(PyPath::new("//x").shown, "//x");
            assert_eq!(PyPath::new("///x").shown, "/x");
        }
        assert_eq!(PyPath::new("").shown, ".");
        assert_eq!(PyPath::new("./").shown, ".");
        assert_eq!(PyPath::new("dir/cfg.json").name(), "cfg.json");
        assert_eq!(PyPath::new(".").name(), "");
    }
}
