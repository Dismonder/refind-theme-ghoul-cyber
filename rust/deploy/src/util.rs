//! Small helpers that mirror Python behaviour the original relies on: `Path.resolve()`,
//! `PureWindowsPath`, `json.dumps(indent=2, sort_keys=True)`, `sha256_file`, `subprocess.list2cmdline`.

use crate::sys::{Result, ThemeError};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// `sha256_file`.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut digest = Sha256::new();
    let mut file = std::fs::File::open(path)?;
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    Ok(hex(&digest.finalize()))
}

pub fn sha256_bytes(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `_write_text_lf`: UTF-8 text with LF line endings.
pub fn write_text_lf(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text.as_bytes())
}

/// `Path.resolve()` (non-strict): absolute, `.`/`..` removed, symlinks of the existing part
/// followed. The verbatim `\\?\` prefix Windows adds to canonical paths is dropped again.
pub fn resolve(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut clean = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            other => clean.push(other.as_os_str()),
        }
    }
    let mut existing = clean.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(&existing) {
            let mut out = strip_verbatim(real);
            for part in tail.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (
            existing.file_name().map(|n| n.to_owned()),
            existing.parent(),
        ) {
            (Some(name), Some(parent)) => {
                tail.push(name);
                existing = parent.to_path_buf();
            }
            _ => return clean,
        }
    }
}

fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let drive = rest.as_bytes();
        if drive.len() >= 2 && drive[1] == b':' && drive[0].is_ascii_alphabetic() {
            return PathBuf::from(rest);
        }
    }
    path
}

/// `path.expanduser()` for a leading `~`.
pub fn expanduser(path: &Path, home: Option<String>) -> PathBuf {
    let text = path.to_string_lossy();
    match (text.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            PathBuf::from(home).join(rest.trim_start_matches(['/', '\\']))
        }
        _ => path.to_path_buf(),
    }
}

/// `path.relative_to(root)` succeeds (component-wise prefix test).
pub fn is_inside(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

/// `PureWindowsPath(text).parts` for the shapes the EFI code accepts: the root is `"\\"`.
pub fn win_parts(text: &str) -> Vec<String> {
    let norm = text.replace('/', "\\");
    let mut parts = Vec::new();
    let mut rest = norm.as_str();
    if let Some(stripped) = rest.strip_prefix("\\\\") {
        // UNC: \\server\share\ is one part
        let pieces: Vec<&str> = stripped.splitn(3, '\\').collect();
        if pieces.len() >= 2 {
            parts.push(format!("\\\\{}\\{}\\", pieces[0], pieces[1]));
            rest = pieces.get(2).copied().unwrap_or("");
        }
    } else if rest.len() >= 2 && rest.as_bytes()[1] == b':' {
        let drive = &rest[..2];
        rest = &rest[2..];
        if let Some(r) = rest.strip_prefix('\\') {
            parts.push(format!("{drive}\\"));
            rest = r;
        } else {
            parts.push(drive.to_string());
        }
    } else if let Some(r) = rest.strip_prefix('\\') {
        parts.push("\\".into());
        rest = r;
    }
    parts.extend(
        rest.split('\\')
            .filter(|p| !p.is_empty() && *p != ".")
            .map(String::from),
    );
    parts
}

/// `PureWindowsPath(text).drive` (`"S:"` or `""`).
pub fn win_drive(text: &str) -> String {
    let b = text.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        text[..2].to_string()
    } else {
        String::new()
    }
}

/// `json.dumps(value, indent=indent, sort_keys=sort)` with Python's default `ensure_ascii`.
pub fn json_dumps(value: &Value, indent: usize, sort: bool) -> String {
    let mut out = String::new();
    dump(value, indent, sort, 0, &mut out);
    out
}

fn dump_str(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (' '..='~').contains(&c) => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

fn dump(value: &Value, indent: usize, sort: bool, depth: usize, out: &mut String) {
    let pad = |n: usize, out: &mut String| {
        out.push('\n');
        out.push_str(&" ".repeat(indent * n));
    };
    match value {
        Value::String(text) => dump_str(text, out),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(depth + 1, out);
                dump(item, indent, sort, depth + 1, out);
            }
            pad(depth, out);
            out.push(']');
        }
        Value::Object(map) if map.is_empty() => out.push_str("{}"),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            if sort {
                keys.sort(); // code point order, as Python sorts str
            }
            out.push('{');
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(depth + 1, out);
                dump_str(key, out);
                out.push_str(": ");
                dump(&map[*key], indent, sort, depth + 1, out);
            }
            pad(depth, out);
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// `_ps_quote`: a single-quoted PowerShell string; ' and the typographic quotes all end a string
/// there, so each is doubled.
pub fn ps_quote(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// `subprocess.list2cmdline`.
pub fn list2cmdline(args: &[String]) -> String {
    let mut result: Vec<String> = Vec::new();
    for arg in args {
        let needs_quote = arg.contains([' ', '\t']) || arg.is_empty();
        let mut piece = String::new();
        let mut backslashes = 0usize;
        if needs_quote {
            piece.push('"');
        }
        for c in arg.chars() {
            if c == '\\' {
                backslashes += 1;
            } else if c == '"' {
                piece.push_str(&"\\".repeat(backslashes * 2));
                backslashes = 0;
                piece.push_str("\\\"");
            } else {
                piece.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                piece.push(c);
            }
        }
        piece.push_str(&"\\".repeat(backslashes));
        if needs_quote {
            piece.push_str(&"\\".repeat(backslashes));
            piece.push('"');
        }
        result.push(piece);
    }
    result.join(" ")
}

/// `_safe_child`: `root/relative`, resolved, must stay inside the resolved root.
pub fn safe_child(root: &Path, relative: &str) -> Result<PathBuf> {
    let root_resolved = resolve(root);
    let mut joined = root_resolved.clone();
    for part in relative.split('/').filter(|p| !p.is_empty()) {
        joined.push(part);
    }
    let target = resolve(&joined);
    if !is_inside(&target, &root_resolved) {
        return Err(ThemeError::new(format!(
            "path escapes managed root: {relative}"
        )));
    }
    Ok(target)
}

/// Python's `round()` (half to even) for non-negative values.
pub fn py_round(x: f64) -> i64 {
    let floor = x.floor();
    let diff = x - floor;
    let base = floor as i64;
    if diff > 0.5 || (diff == 0.5 && base % 2 != 0) {
        base + 1
    } else {
        base
    }
}

/// `tempfile.TemporaryDirectory(prefix=...)`: removed when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(prefix: &str) -> std::io::Result<Self> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for _ in 0..100 {
            let nonce = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let clock = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "{prefix}{:x}{nonce:x}",
                clock ^ (u128::from(std::process::id()) << 40)
            ));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "no usable temporary directory name",
        ))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `repr(str)` as Python prints it in messages.
pub fn py_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}
