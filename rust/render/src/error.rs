//! `ThemeError` (and the `ValueError`s the builder lets through): the messages equal the Python ones.

use std::fmt;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum ThemeError {
    /// `source directory does not exist: ...`
    SourceDirMissing(PathBuf),
    /// `<stem>: missing PNG/JPG/JPEG asset in <dir>`
    MissingAsset { stem: String, dir: PathBuf },
    /// `<stem>: multiple matching assets: a, b`
    MultipleAssets { stem: String, names: String },
    /// `cannot open image <path>: <reason>` (the reason is the pilkit decoder's text, not Pillow's)
    CannotOpenImage { path: PathBuf, reason: String },
    /// `cannot open background <path>: <reason>`
    CannotOpenBackground { path: PathBuf, reason: String },
    /// `asset has no visible content after alpha cleanup`
    NoVisibleContent,
    /// `--font <path>: no such file`
    FontMissing(PathBuf),
    /// `--font <path>: not a readable TrueType/OpenType font (<reason>)`
    FontUnreadable { font: PathBuf, reason: String },
    /// `no Unicode monospace TTF/OTF font found; install ttf-dejavu or pass --font`
    NoFont,
    /// `invalid color (expected #RRGGBB): <value>`
    InvalidColor(String),
    /// `unknown theme '<name>'; available: ...`
    UnknownTheme { name: String, available: String },
    /// `<path>: must be a JSON object`
    NotAnObject(PathBuf),
    /// `<name>: missing art.png/art.jpg in <folder>`
    MissingArt { name: String, folder: PathBuf },
    /// Any other `ThemeError` text (validation of the generated files, configuration files, ...)
    Message(String),
    /// A Pillow-level failure (`ValueError` of the drawing code), text from pilkit.
    Image(String),
    /// A file-system failure (`OSError`).
    Io(String),
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ThemeError::*;
        match self {
            SourceDirMissing(p) => write!(f, "source directory does not exist: {}", p.display()),
            MissingAsset { stem, dir } => write!(f, "{stem}: missing PNG/JPG/JPEG asset in {}", dir.display()),
            MultipleAssets { stem, names } => write!(f, "{stem}: multiple matching assets: {names}"),
            CannotOpenImage { path, reason } => write!(f, "cannot open image {}: {reason}", path.display()),
            CannotOpenBackground { path, reason } => {
                write!(f, "cannot open background {}: {reason}", path.display())
            }
            NoVisibleContent => write!(f, "asset has no visible content after alpha cleanup"),
            FontMissing(p) => write!(f, "--font {}: no such file", p.display()),
            FontUnreadable { font, reason } => write!(
                f,
                "--font {}: not a readable TrueType/OpenType font ({reason})",
                font.display()
            ),
            NoFont => write!(
                f,
                "no Unicode monospace TTF/OTF font found; install ttf-dejavu or pass --font"
            ),
            InvalidColor(v) => write!(f, "invalid color (expected #RRGGBB): {v}"),
            UnknownTheme { name, available } => write!(f, "unknown theme '{name}'; available: {available}"),
            NotAnObject(p) => write!(f, "{}: must be a JSON object", p.display()),
            MissingArt { name, folder } => {
                write!(f, "{name}: missing art.png/art.jpg in {}", folder.display())
            }
            Message(m) | Image(m) | Io(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for ThemeError {}

impl From<pilkit::Error> for ThemeError {
    fn from(e: pilkit::Error) -> Self {
        // Pillow's own `ValueError`s carry just the message
        match e {
            pilkit::Error::Value(m) => ThemeError::Image(m),
            other => ThemeError::Image(other.to_string()),
        }
    }
}

impl From<std::io::Error> for ThemeError {
    fn from(e: std::io::Error) -> Self {
        ThemeError::Io(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, ThemeError>;
