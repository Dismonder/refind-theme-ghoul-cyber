//! Parser for the rEFInd-style `theme.conf` subset the theme builder emits:
//! theme keys plus manual `menuentry` blocks. Unknown keys are ignored.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A manual boot entry (`menuentry "Label" { ... }`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManualEntry {
    pub label: String,
    pub icon: Option<String>,
    pub loader: String,
    pub volume: Option<String>,
    pub options: String,
    pub disabled: bool,
}

/// Parsed theme configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeConf {
    pub banner: Option<String>,
    pub selection_big: Option<String>,
    pub selection_small: Option<String>,
    pub big_icon_size: u32,
    pub small_icon_size: u32,
    pub icons_dir: String,
    /// Seconds: `0` waits forever, a negative value boots the default at once.
    pub timeout: i32,
    pub resolution: Option<(u32, u32)>,
    pub default_selection: Option<String>,
    pub entries: Vec<ManualEntry>,
}

impl Default for ThemeConf {
    fn default() -> Self {
        Self {
            banner: None,
            selection_big: None,
            selection_small: None,
            big_icon_size: 128,
            small_icon_size: 48,
            icons_dir: String::from("icons"),
            timeout: 0,
            resolution: None,
            default_selection: None,
            entries: Vec::new(),
        }
    }
}

/// Splits one line into tokens: whitespace separated, `"` or `'` quoting,
/// `#` starts a comment outside quotes, `{` and `}` are tokens of their own.
/// Backslashes are literal (Windows paths).
fn tokenize(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_tok = false;
    let mut quote: Option<char> = None;
    for c in line.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else {
                cur.push(c);
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                in_tok = true;
            }
            '#' => break,
            '{' | '}' => {
                if in_tok {
                    out.push(core::mem::take(&mut cur));
                    in_tok = false;
                }
                out.push(c.to_string());
            }
            c if c.is_whitespace() => {
                if in_tok {
                    out.push(core::mem::take(&mut cur));
                    in_tok = false;
                }
            }
            c => {
                cur.push(c);
                in_tok = true;
            }
        }
    }
    if in_tok {
        out.push(cur);
    }
    out
}

impl ThemeConf {
    /// Parses a `theme.conf`. Never fails: bad values keep their defaults.
    pub fn parse(text: &str) -> Self {
        let mut conf = Self::default();
        let mut cur: Option<ManualEntry> = None;
        let mut depth = 0usize;
        let mut pending_open = false;
        for line in text.lines() {
            // Split the line into word groups and braces so `menuentry "A" {` and
            // one-line blocks work the same as the multi-line form.
            let toks = tokenize(line);
            let mut words: Vec<String> = Vec::new();
            for tok in toks.iter().map(Some).chain(core::iter::once(None)) {
                match tok.map(String::as_str) {
                    Some("{") => {
                        flush(&mut conf, &mut cur, &mut words, depth, &mut pending_open);
                        if pending_open {
                            pending_open = false;
                            depth = 1;
                        } else if depth > 0 {
                            depth += 1;
                        }
                    }
                    Some("}") => {
                        flush(&mut conf, &mut cur, &mut words, depth, &mut pending_open);
                        depth = depth.saturating_sub(1);
                        if depth == 0
                            && let Some(e) = cur.take()
                            && !e.loader.is_empty()
                        {
                            conf.entries.push(e);
                        }
                    }
                    Some(w) => words.push(w.to_string()),
                    None => flush(&mut conf, &mut cur, &mut words, depth, &mut pending_open),
                }
            }
        }
        conf.sanitize();
        conf
    }

    /// Keeps absurd values from a hand-edited file from reaching the layout code.
    fn sanitize(&mut self) {
        self.big_icon_size = self.big_icon_size.clamp(16, 2048);
        self.small_icon_size = self.small_icon_size.clamp(8, 1024);
        if let Some((w, h)) = self.resolution
            && !((320..=16384).contains(&w) && (200..=16384).contains(&h))
        {
            self.resolution = None;
        }
    }

    fn apply_key(&mut self, key: &str, t: &[String]) {
        let arg = t.get(1).map(String::as_str);
        let num = |s: Option<&str>| s.and_then(|s| s.parse::<u32>().ok());
        match key {
            "banner" => self.banner = arg.map(String::from),
            "selection_big" => self.selection_big = arg.map(String::from),
            "selection_small" => self.selection_small = arg.map(String::from),
            "icons_dir" => {
                if let Some(a) = arg {
                    self.icons_dir = a.to_string();
                }
            }
            "big_icon_size" => self.big_icon_size = num(arg).unwrap_or(self.big_icon_size),
            "small_icon_size" => self.small_icon_size = num(arg).unwrap_or(self.small_icon_size),
            "timeout" => self.timeout = arg.and_then(|s| s.parse().ok()).unwrap_or(self.timeout),
            "resolution" => {
                if let (Some(w), Some(h)) = (num(arg), num(t.get(2).map(String::as_str))) {
                    self.resolution = Some((w, h));
                }
            }
            "default_selection" => self.default_selection = arg.map(String::from),
            _ => {}
        }
    }
}

/// Handles one finished group of words (a statement) at the current block depth.
fn flush(
    conf: &mut ThemeConf,
    cur: &mut Option<ManualEntry>,
    words: &mut Vec<String>,
    depth: usize,
    pending_open: &mut bool,
) {
    if words.is_empty() {
        return;
    }
    let t = core::mem::take(words);
    if *pending_open {
        // `menuentry "X"` without a block: drop it and read this as a normal statement.
        *pending_open = false;
        *cur = None;
    }
    match (depth, t[0].as_str()) {
        (0, "menuentry") => {
            *cur = Some(ManualEntry {
                label: t.get(1).cloned().unwrap_or_default(),
                ..ManualEntry::default()
            });
            *pending_open = true;
        }
        (0, key) => conf.apply_key(key, &t),
        (1, key) => {
            if let Some(e) = cur.as_mut() {
                apply_entry_key(e, key, &t);
            }
        }
        _ => {}
    }
}

fn apply_entry_key(e: &mut ManualEntry, key: &str, t: &[String]) {
    let arg = t.get(1).cloned();
    match key {
        "icon" => e.icon = arg,
        "loader" => e.loader = arg.unwrap_or_default(),
        "volume" => e.volume = arg,
        "options" => e.options = arg.unwrap_or_default(),
        "disabled" => e.disabled = true,
        _ => {}
    }
}

/// Resolves a path from the config to an absolute ESP path with backslashes:
/// a leading `/` or `\` is the volume root, anything else is relative to `base_dir`.
pub fn resolve_path(base_dir: &str, p: &str) -> String {
    let p = p.replace('/', "\\");
    if p.starts_with('\\') {
        return p;
    }
    let base = base_dir.trim_end_matches('\\');
    let mut out = String::from(base);
    out.push('\\');
    out.push_str(&p);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "banner themes/ghoul-cyber/background.png\n\
banner_scale fillscreen\n\
selection_big themes/ghoul-cyber/selection_big.png\n\
selection_small themes/ghoul-cyber/selection_small.png\n\
big_icon_size 768\n\
small_icon_size 240\n\
icons_dir themes/ghoul-cyber/icons\n\
hideui hints,arrows,badges,label\n\
showtools firmware, reboot, shutdown\n\
resolution 3840 2160\n\
timeout 10\n\
default_selection \"Windows 11\"\n\
\n\
menuentry \"Windows 11 Gaming\" {\n\
    icon /EFI/refind/themes/ghoul-cyber/icons/os_win_game.png\n\
    volume \"af082e06-e080-47ed-b3e8-450398c9ec9e\"\n\
    loader \\EFI\\Microsoft\\Boot\\bootmgfw.efi\n\
}\n";

    #[test]
    fn parses_theme_keys() {
        let c = ThemeConf::parse(REAL);
        assert_eq!(
            c.banner.as_deref(),
            Some("themes/ghoul-cyber/background.png")
        );
        assert_eq!(c.big_icon_size, 768);
        assert_eq!(c.small_icon_size, 240);
        assert_eq!(c.icons_dir, "themes/ghoul-cyber/icons");
        assert_eq!(c.timeout, 10);
        assert_eq!(c.resolution, Some((3840, 2160)));
        assert_eq!(c.default_selection.as_deref(), Some("Windows 11"));
        assert_eq!(
            c.selection_small.as_deref(),
            Some("themes/ghoul-cyber/selection_small.png")
        );
    }

    #[test]
    fn parses_menuentry_with_backslashes_and_quotes() {
        let c = ThemeConf::parse(REAL);
        assert_eq!(c.entries.len(), 1);
        let e = &c.entries[0];
        assert_eq!(e.label, "Windows 11 Gaming");
        assert_eq!(e.loader, "\\EFI\\Microsoft\\Boot\\bootmgfw.efi");
        assert_eq!(
            e.volume.as_deref(),
            Some("af082e06-e080-47ed-b3e8-450398c9ec9e")
        );
        assert_eq!(
            e.icon.as_deref(),
            Some("/EFI/refind/themes/ghoul-cyber/icons/os_win_game.png")
        );
        assert!(!e.disabled && e.options.is_empty());
    }

    #[test]
    fn options_disabled_nested_blocks_and_brace_on_next_line() {
        let c = ThemeConf::parse(
            "menuentry \"Arch\"\n{\n  loader /EFI/arch/grubx64.efi # comment\n  options \"root=/dev/sda2 quiet\"\n  submenuentry \"Fallback\" {\n    loader /nope.efi\n    disabled\n  }\n}\n\
menuentry Off {\n loader /x.efi\n disabled\n}\n",
        );
        assert_eq!(c.entries.len(), 2);
        assert_eq!(c.entries[0].options, "root=/dev/sda2 quiet");
        assert_eq!(c.entries[0].loader, "/EFI/arch/grubx64.efi");
        assert!(
            !c.entries[0].disabled,
            "disabled inside submenuentry must not leak"
        );
        assert!(c.entries[1].disabled);
    }

    #[test]
    fn entry_without_loader_is_dropped_and_bad_values_keep_defaults() {
        let c = ThemeConf::parse(
            "timeout soon\nbig_icon_size x\nunknown_key 1 2 3\nmenuentry \"Empty\" {\n icon a.png\n}\n",
        );
        assert!(c.entries.is_empty());
        assert_eq!(c.timeout, 0);
        assert_eq!(c.big_icon_size, 128);
        assert_eq!(ThemeConf::parse(""), ThemeConf::default());
    }

    #[test]
    fn negative_timeout_and_inline_menuentry_close() {
        let c = ThemeConf::parse(
            "timeout -1\nmenuentry \"A\" { loader /a.efi }\nmenuentry \"B\" {\n loader /b.efi\n}\n",
        );
        assert_eq!(c.timeout, -1);
        assert_eq!(c.entries.len(), 2);
        assert_eq!(
            (c.entries[0].label.as_str(), c.entries[0].loader.as_str()),
            ("A", "/a.efi")
        );
        assert_eq!(c.entries[1].label, "B");
    }

    #[test]
    fn absurd_values_are_clamped_and_garbage_never_panics() {
        let c = ThemeConf::parse("big_icon_size 0\nsmall_icon_size 4000000000\nresolution 0 0\n");
        assert_eq!(
            (c.big_icon_size, c.small_icon_size, c.resolution),
            (16, 1024, None)
        );
        assert_eq!(
            ThemeConf::parse("resolution 99999 99999\n").resolution,
            None
        );
        // Unbalanced braces, stray closers, lone quotes, NUL and control characters.
        for junk in [
            "}\n}\n{\nmenuentry\nmenuentry \"x\n{ loader\n\u{0}\u{1}\u{7f} \" ' {{{{",
            "menuentry \"A\" {\n loader",
            "timeout\nbanner\nresolution\nresolution 1\nicons_dir\n",
            "\u{feff}banner a.png\r\ntimeout 5\r\n",
        ] {
            let _ = ThemeConf::parse(junk);
        }
        // A BOM glues to the first key, which is then unknown: ignored, no panic.
        assert_eq!(
            ThemeConf::parse("\u{feff}timeout 5\r\ntimeout 7\r\n").timeout,
            7
        );
    }

    #[test]
    fn resolve_path_rules() {
        assert_eq!(
            resolve_path("\\EFI\\BOOT", "themes/x/a.png"),
            "\\EFI\\BOOT\\themes\\x\\a.png"
        );
        assert_eq!(
            resolve_path("\\EFI\\BOOT\\", "/EFI/refind/i.png"),
            "\\EFI\\refind\\i.png"
        );
        assert_eq!(resolve_path("\\", "a.png"), "\\a.png");
    }
}
