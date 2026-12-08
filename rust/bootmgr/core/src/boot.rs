//! Pure boot decisions: startup plan from `timeout`, volume matching, load-failure texts.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What to do right after the configuration is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// `timeout -1` and nothing pressed: boot the default entry without showing the menu.
    BootDefault,
    /// Show the menu; `timeout` is what [`crate::menu::Menu::new`] gets (`0` = wait forever).
    Menu { timeout: i32 },
}

/// rEFInd's rule: `timeout -1` boots the default immediately, but any key pressed during start-up
/// shows the menu without a timeout. Without entries there is nothing to boot.
pub fn startup(timeout: i32, key_pressed: bool, has_entries: bool) -> Startup {
    if timeout < 0 {
        if has_entries && !key_pressed {
            Startup::BootDefault
        } else {
            Startup::Menu { timeout: 0 }
        }
    } else {
        Startup::Menu { timeout }
    }
}

/// `volume "<id>"` of a menu entry: the GPT partition GUID or the file system label
/// (case-insensitive; a volume without a label can only be named by its GUID).
pub fn volume_matches(id: &str, guid: Option<&str>, label: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && (guid.is_some_and(|g| g.eq_ignore_ascii_case(id))
            || (!label.is_empty() && label.eq_ignore_ascii_case(id)))
}

/// Most entries read from one directory; a directory that keeps failing or never ends is cut off.
pub const MAX_DIR_ENTRIES: usize = 256;
/// Most sub-directories of `\EFI` probed per volume.
pub const MAX_EFI_DIRS: usize = 64;
/// Most volumes scanned.
pub const MAX_VOLUMES: usize = 32;
/// Largest file read into memory (the biggest theme file is a few MiB).
pub const MAX_FILE_BYTES: u64 = 32 << 20;
/// Largest image decoded: twice the pixels of the biggest screen mode (3840x2160).
pub const MAX_IMAGE_PIXELS: usize = 2 * 3840 * 2160;

/// The `Ok` items of `it`, at most `max`; stops at the first error. The flag is `false` when the
/// scan was cut short (an error or the limit), so a read that fails again and again cannot loop.
pub fn bounded_scan<T, E>(it: impl Iterator<Item = Result<T, E>>, max: usize) -> (Vec<T>, bool) {
    let mut out = Vec::new();
    for item in it {
        match item {
            Ok(v) if out.len() < max => out.push(v),
            _ => return (out, false),
        }
    }
    (out, true)
}

/// A file of `bytes` is small enough to read into memory.
pub fn file_size_ok(bytes: u64) -> bool {
    bytes <= MAX_FILE_BYTES
}

/// A PNG of `w` x `h` pixels is small enough to decode (and not empty).
pub fn image_dims_ok(w: usize, h: usize) -> bool {
    w > 0 && h > 0 && w.checked_mul(h).is_some_and(|p| p <= MAX_IMAGE_PIXELS)
}

/// The "last boot" variable has to be written to make it `wanted` (NVRAM wears out, so equal
/// values are never rewritten). A launch that fails writes the previous value back with this rule.
pub fn last_boot_write(current: Option<&str>, wanted: Option<&str>) -> bool {
    current != wanted
}

/// Which step of the chainload failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Load,
    Start,
}

const ERR: u64 = 1 << 63;

/// One-line message for a failed chainload; `code` is the raw EFI status.
pub fn failure_text(label: &str, stage: Stage, code: u64) -> String {
    let why = match (stage, code & !ERR) {
        // The firmware refuses an image that Secure Boot does not trust (SECURITY_VIOLATION,
        // ACCESS_DENIED).
        (_, 26 | 15) => String::from("Secure Boot refused this loader"),
        (Stage::Load, 14) => String::from("loader file not found"),
        (Stage::Load, 1..=3) => String::from("not a valid EFI image"),
        (Stage::Load, 9) => String::from("out of memory"),
        (Stage::Load, 7 | 8 | 12) => String::from("cannot read the disk"),
        (Stage::Load, c) => format!("load failed (status {c})"),
        (Stage::Start, c) => format!("loader returned status {c}"),
    };
    format!("{label}: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn startup_rules() {
        assert_eq!(startup(-1, false, true), Startup::BootDefault);
        assert_eq!(startup(-1, true, true), Startup::Menu { timeout: 0 });
        assert_eq!(startup(-1, false, false), Startup::Menu { timeout: 0 });
        assert_eq!(startup(0, false, true), Startup::Menu { timeout: 0 });
        assert_eq!(startup(10, true, true), Startup::Menu { timeout: 10 });
    }

    #[test]
    fn volume_matching() {
        let g = Some("AF082E06-E080-47ED-B3E8-450398C9EC9E");
        assert!(volume_matches(
            "af082e06-e080-47ed-b3e8-450398c9ec9e",
            g,
            ""
        ));
        assert!(volume_matches("data2", None, "DATA2"));
        assert!(
            !volume_matches("", None, ""),
            "empty id never matches an unlabeled volume"
        );
        assert!(!volume_matches("other", g, "DATA2"));
        assert!(!volume_matches("af082e06", g, "x"), "no prefix matching");
    }

    #[test]
    fn scan_stops_at_first_error_and_at_the_cap() {
        let ok = |i: i32| Ok::<i32, ()>(i);
        assert_eq!(
            bounded_scan([ok(1), ok(2)].into_iter(), 5),
            (vec![1, 2], true)
        );
        assert_eq!(
            bounded_scan([ok(1), Err(()), ok(3)].into_iter(), 5),
            (vec![1], false)
        );
        // A read that fails forever (what the old filter_map looped on) ends at once.
        let (v, done) = bounded_scan(core::iter::repeat_with(|| Err::<i32, _>(())), 5);
        assert!(v.is_empty() && !done);
        // An endless directory is cut at the cap.
        let (v, done) = bounded_scan((0..).map(ok), MAX_DIR_ENTRIES);
        assert_eq!(v.len(), MAX_DIR_ENTRIES);
        assert!(!done);
        // Exactly `max` items and then the end is a complete scan.
        assert_eq!(
            bounded_scan([ok(1), ok(2)].into_iter(), 2),
            (vec![1, 2], true)
        );
    }

    #[test]
    fn size_limits() {
        assert!(image_dims_ok(3840, 2160) && image_dims_ok(7680, 2160));
        assert!(image_dims_ok(16384, 1));
        assert!(!image_dims_ok(7680, 2161), "just over twice 4K");
        assert!(!image_dims_ok(16384, 16384), "the 1 GiB header");
        assert!(!image_dims_ok(0, 10) && !image_dims_ok(10, 0));
        assert!(
            !image_dims_ok(usize::MAX, 2),
            "overflow is a refusal, not a panic"
        );
        assert!(file_size_ok(MAX_FILE_BYTES) && !file_size_ok(MAX_FILE_BYTES + 1));
    }

    #[test]
    fn last_boot_is_only_written_when_it_changes() {
        assert!(last_boot_write(None, Some("Beta")));
        assert!(!last_boot_write(Some("Beta"), Some("Beta")));
        // A failed launch puts the old value back; with nothing stored it is deleted.
        assert!(last_boot_write(Some("Failing"), Some("Alpha")));
        assert!(last_boot_write(Some("Failing"), None));
        assert!(
            !last_boot_write(Some("Alpha"), Some("Alpha")),
            "load failed before the write"
        );
        assert!(!last_boot_write(None, None));
    }

    #[test]
    fn failure_messages() {
        let sv = ERR | 26;
        assert_eq!(
            failure_text("Win", Stage::Load, sv),
            "Win: Secure Boot refused this loader"
        );
        assert_eq!(
            failure_text("Win", Stage::Start, ERR | 15),
            "Win: Secure Boot refused this loader"
        );
        assert_eq!(
            failure_text("A", Stage::Load, ERR | 14),
            "A: loader file not found"
        );
        assert_eq!(
            failure_text("A", Stage::Load, ERR | 3),
            "A: not a valid EFI image"
        );
        assert_eq!(
            failure_text("A", Stage::Start, ERR | 21),
            "A: loader returned status 21"
        );
        assert_eq!(
            failure_text("A", Stage::Load, ERR | 77),
            "A: load failed (status 77)"
        );
    }
}
