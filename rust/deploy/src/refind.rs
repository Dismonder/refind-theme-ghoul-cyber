//! Boot entries and roles, the CachyOS kernel, and finding an installed rEFInd (with `sudo -n` for
//! root-only ESPs).

use crate::adapt::BootEntry;
use crate::sys::{Result, System, SystemExt, ThemeError};
use crate::util::{expanduser, resolve, win_parts};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

/// `assign_boot_roles` result: role (`win_dev`, `win_game`, `cachyos`) to entry, in the original's
/// dict order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roles(pub Vec<(&'static str, BootEntry)>);

impl Roles {
    pub fn get(&self, role: &str) -> Option<&BootEntry> {
        self.0.iter().find(|(r, _)| *r == role).map(|(_, e)| e)
    }
    pub fn keys(&self) -> Vec<&'static str> {
        self.0.iter().map(|(r, _)| *r).collect()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// `entry.mount_points` of an lsblk item (`_mount_points`).
pub fn mount_points(item: &Value) -> Vec<String> {
    let truthy = |v: &Value| match v {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    };
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let values: Vec<Value> = match item.get("mountpoints") {
        Some(Value::Array(items)) => items.clone(),
        Some(raw) if truthy(raw) => vec![raw.clone()],
        _ => match item.get("mountpoint") {
            Some(single) if truthy(single) => vec![single.clone()],
            _ => Vec::new(),
        },
    };
    values.iter().filter(|v| truthy(v)).map(text).collect()
}

fn first_text(item: &Value, keys: &[&str]) -> String {
    for key in keys {
        match item.get(*key) {
            Some(Value::String(s)) if !s.is_empty() => return s.clone(),
            Some(Value::Number(n)) => return n.to_string(),
            _ => {}
        }
    }
    String::new()
}

/// Lower-case alphanumeric tokens of label, filesystem label, partition label and loader path.
fn entry_tokens(entry: &BootEntry) -> BTreeSet<String> {
    let text = [
        entry.label.as_str(),
        &entry.fs_label,
        &entry.part_label,
        &entry.loader_path,
    ]
    .join(" ")
    .to_lowercase();
    text.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect()
}

fn entry_matches_previous(entry: &BootEntry, data: Option<&Value>) -> bool {
    let Some(data) = data.filter(|d| d.is_object() && d.as_object().is_some_and(|m| !m.is_empty()))
    else {
        return false;
    };
    let text = |k: &str| match data.get(k) {
        Some(Value::String(s)) => s.to_lowercase(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string().to_lowercase(),
    };
    text("partuuid") == entry.partuuid.to_lowercase()
        && text("loader_path") == entry.loader_path.to_lowercase()
}

/// `find_cachyos_kernel`: a CachyOS kernel in `boot_dir`, never followed outside it.
pub fn find_cachyos_kernel(sys: &dyn System, boot_dir: &Path) -> Option<PathBuf> {
    let root = resolve(boot_dir);
    let mut candidates: Vec<PathBuf> = Vec::new();
    for name in sys.list_dir(boot_dir).unwrap_or_default() {
        if !(name.starts_with("vmlinuz") && name["vmlinuz".len()..].contains("cachy")) {
            continue;
        }
        let path = boot_dir.join(&name);
        let Ok(real) = std::fs::canonicalize(&path) else {
            continue;
        };
        let real = resolve(&real);
        if real.starts_with(&root) && sys.is_file(&real).unwrap_or(false) {
            candidates.push(path);
        }
    }
    if candidates.is_empty() && sys.euid().is_some_and(|uid| uid != 0) {
        let command = [
            "sudo".to_string(),
            "-n".into(),
            "ls".into(),
            boot_dir.to_string_lossy().into_owned(),
        ];
        if let Ok(res) = sys.subprocess(&command, true)
            && res.code == 0
        {
            for name in res.stdout.lines() {
                if name.contains("vmlinuz") && name.contains("cachy") {
                    candidates.push(boot_dir.join(name));
                }
            }
        }
    }
    if candidates.is_empty() {
        return None;
    }
    let file_name = |p: &PathBuf| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    if let Some(main) = candidates
        .iter()
        .find(|c| file_name(c) == "vmlinuz-linux-cachyos")
    {
        return Some(main.clone());
    }
    candidates.sort_by_key(file_name);
    candidates.pop()
}

/// The callback of `choose_dev`: the index of the DEV entry among the Windows candidates.
pub type ChooseDev<'a> = &'a dyn Fn(&[BootEntry]) -> Result<i64>;

/// `assign_boot_roles`: Windows loader(s) and the CachyOS loader, each only if present.
pub fn assign_boot_roles(
    sys: &dyn System,
    entries: &[BootEntry],
    choose_dev: Option<ChooseDev>,
    non_interactive: bool,
    previous: Option<&Value>,
    devices: Option<&Map<String, Value>>,
    boot_dir: &Path,
) -> Result<Roles> {
    let lower = |s: &str| s.to_lowercase();
    let windows: Vec<&BootEntry> = entries
        .iter()
        .filter(|e| {
            entry_tokens(e).contains("windows")
                || lower(&e.loader_path).contains("microsoft")
                || lower(&e.loader_path).contains("bootmgfw.efi")
        })
        .collect();
    let on_cachyos = sys.os_release_id() == "cachyos";
    let mut cachy: Vec<BootEntry> = entries
        .iter()
        .filter(|e| {
            (entry_tokens(e).iter().any(|t| t.starts_with("cachy"))
                || lower(&e.loader_path).contains("cachy")
                || (on_cachyos && lower(&e.loader_path).contains("vmlinuz")))
                && !lower(&e.loader_path).contains("refind")
        })
        .cloned()
        .collect();
    if cachy.is_empty() && on_cachyos {
        let boot_kernel = find_cachyos_kernel(sys, boot_dir);
        // the kernel lives on the partition mounted at /boot; never guess a device
        if let (Some(kernel), Some(devices)) = (boot_kernel, devices) {
            for (partuuid, item) in devices {
                let mounts = mount_points(item);
                if mounts.iter().any(|m| m.trim_end_matches('/') == "/boot") {
                    let fs_label = first_text(item, &["label"]);
                    cachy = vec![BootEntry {
                        bootnum: "AUTO".into(),
                        label: "CachyOS".into(),
                        partuuid: partuuid.clone(),
                        loader_path: format!(
                            "\\{}",
                            kernel
                                .file_name()
                                .map(|n| n.to_string_lossy())
                                .unwrap_or_default()
                        ),
                        device: first_text(item, &["path", "name"]),
                        fs_label: if fs_label.is_empty() {
                            "CachyOS".into()
                        } else {
                            fs_label
                        },
                        mount_points: mounts,
                        ..BootEntry::default()
                    }];
                    break;
                }
            }
        }
    }
    let linux_role: Vec<(&'static str, BootEntry)> = cachy
        .first()
        .map(|c| ("cachyos", c.clone()))
        .into_iter()
        .collect();
    let with_linux = |mut roles: Vec<(&'static str, BootEntry)>| {
        roles.extend(linux_role.clone());
        Ok(Roles(roles))
    };
    if windows.is_empty() {
        return Ok(Roles(linux_role));
    }
    let other_than = |entry: &BootEntry| {
        windows
            .iter()
            .find(|e| ***e != *entry)
            .map(|e| (*e).clone())
    };
    let (dev, game): (BootEntry, BootEntry);
    if windows.len() == 1 {
        dev = windows[0].clone();
        game = windows[0].clone();
    } else {
        let empty = Value::Null;
        let previous = previous.unwrap_or(&empty);
        let pick = |key: &str| {
            let data = previous.get(key).filter(|v| v.is_object());
            windows
                .iter()
                .find(|e| entry_matches_previous(e, data))
                .map(|e| (*e).clone())
        };
        let (previous_dev, previous_game) = (pick("win_dev"), pick("win_game"));
        if let (Some(d), Some(g)) = (&previous_dev, &previous_game)
            && d != g
        {
            return with_linux(vec![("win_dev", d.clone()), ("win_game", g.clone())]);
        }
        if let Some(d) = &previous_dev {
            let g = other_than(d).ok_or_else(|| ThemeError::new("no second Windows loader"))?;
            return with_linux(vec![("win_dev", d.clone()), ("win_game", g)]);
        }
        if let Some(g) = &previous_game {
            let d = other_than(g).ok_or_else(|| ThemeError::new("no second Windows loader"))?;
            return with_linux(vec![("win_dev", d), ("win_game", g.clone())]);
        }
        let matching = |words: &[&str]| -> Vec<&BootEntry> {
            windows
                .iter()
                .copied()
                .filter(|e| entry_tokens(e).iter().any(|t| words.contains(&t.as_str())))
                .collect()
        };
        let dev_matches = matching(&["dev", "developer", "development"]);
        let game_matches = matching(&["game", "gaming", "games"]);
        let mut dev_pick: Option<BootEntry> = None;
        let mut game_pick: Option<BootEntry> = None;
        if dev_matches.len() == 1 {
            dev_pick = Some(dev_matches[0].clone());
            game_pick = other_than(dev_matches[0]);
        }
        if game_matches.len() == 1 {
            let candidate_game = game_matches[0].clone();
            let candidate_dev = other_than(&candidate_game);
            if dev_pick.is_none()
                || (dev_pick == candidate_dev && game_pick.as_ref() == Some(&candidate_game))
            {
                dev_pick = candidate_dev;
                game_pick = Some(candidate_game);
            } else {
                dev_pick = None;
                game_pick = None;
            }
        }
        if let (Some(d), Some(g)) = (&dev_pick, &game_pick) {
            dev = d.clone();
            game = g.clone();
        } else {
            let Some(choose) = choose_dev.filter(|_| !non_interactive) else {
                return Err(ThemeError::new(
                    "ambiguous Windows loaders: label an ESP DEV/GAMING or run interactively",
                ));
            };
            let owned: Vec<BootEntry> = windows.iter().map(|e| (*e).clone()).collect();
            let selected = choose(&owned)?;
            if selected < 0 || selected as usize >= owned.len() {
                return Err(ThemeError::new("invalid DEV selection"));
            }
            dev = owned[selected as usize].clone();
            game = other_than(&dev).ok_or_else(|| ThemeError::new("no second Windows loader"))?;
        }
    }
    with_linux(vec![("win_dev", dev), ("win_game", game)])
}

/// `_choose_dev_interactively`: the index (0-based) the user picked.
pub fn choose_dev_interactively(sys: &dyn System, options: &[BootEntry]) -> Result<i64> {
    if sys.polish() {
        sys.println("Nie można automatycznie odróżnić instalacji Windows.");
        sys.println("Wybierz pozycję Windows DEV:");
    } else {
        sys.println("Cannot tell the Windows installations apart automatically.");
        sys.println("Choose the Windows DEV entry:");
    }
    for (index, entry) in options.iter().enumerate() {
        let bootnum = format!("Boot{}", entry.bootnum);
        let details: Vec<&str> = [
            bootnum.as_str(),
            &entry.label,
            &entry.device,
            &entry.partuuid,
            &entry.fs_label,
            &entry.part_label,
            &entry.size,
        ]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect();
        sys.println(&format!("  {}. {}", index + 1, details.join(" | ")));
    }
    loop {
        let raw = match sys.input(&format!("DEV [1-{}]: ", options.len())) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                return Err(ThemeError::new(
                    "interactive DEV selection needs a terminal",
                ));
            }
            Err(e) => return Err(ThemeError::new(crate::sys::io_text(&e))),
        };
        let raw = raw.trim();
        if !raw.is_empty()
            && raw.chars().all(|c| c.is_ascii_digit())
            && let Ok(n) = raw.parse::<usize>()
            && (1..=options.len()).contains(&n)
        {
            return Ok(n as i64 - 1);
        }
        sys.println(if sys.polish() {
            "Podaj numer widoczny na liście."
        } else {
            "Type one of the numbers above."
        });
    }
}

/// `_refind_candidates`.
pub fn refind_candidates(entries: &[BootEntry]) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = [
        "/boot/EFI/refind",
        "/boot/efi/EFI/refind",
        "/efi/EFI/refind",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    for entry in entries {
        for mount_text in &entry.mount_points {
            let mount = PathBuf::from(mount_text);
            candidates.push(mount.join("EFI").join("refind"));
            if entry.loader_path.to_lowercase().contains("refind") {
                let parts = win_parts(&entry.loader_path);
                // parent of the loader, without the root
                let parent: Vec<&String> = parts
                    .iter()
                    .skip(1)
                    .take(parts.len().saturating_sub(2))
                    .collect();
                let mut path = mount.clone();
                for part in parent {
                    path.push(part);
                }
                candidates.push(path);
            }
        }
    }
    // rEFInd installed as the firmware fallback loader: checked last
    let fallbacks: Vec<PathBuf> = candidates
        .iter()
        .filter(|p| p.file_name().is_some_and(|n| n == "refind"))
        .map(|p| p.parent().unwrap_or(Path::new("")).join("BOOT"))
        .collect();
    candidates.extend(fallbacks);
    let mut seen = Vec::new();
    for path in candidates {
        if !seen.contains(&path) {
            seen.push(path);
        }
    }
    seen
}

/// `_is_refind_binary`: `refind_x64.efi`, or the firmware fallback name in EFI/BOOT.
pub fn is_refind_binary(child_name: &str, folder: &Path) -> bool {
    let name = child_name.to_lowercase();
    if name.starts_with("refind_") && name.ends_with(".efi") {
        return true;
    }
    let in_boot = folder
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase() == "boot");
    in_boot
        && matches!(
            name.as_str(),
            "bootx64.efi" | "bootaa64.efi" | "bootia32.efi"
        )
}

fn sudo_refind_valid(sys: &dyn System, path: &Path) -> bool {
    let conf = path.join("refind.conf");
    let test = ["sudo", "-n", "test", "-f", &conf.to_string_lossy()].map(String::from);
    match sys.subprocess(&test, true) {
        Ok(r) if r.code == 0 => {}
        _ => return false,
    }
    let ls = ["sudo", "-n", "ls", "-1", &path.to_string_lossy()].map(String::from);
    match sys.subprocess(&ls, true) {
        Ok(listing) => {
            listing.code == 0
                && listing
                    .stdout
                    .lines()
                    .any(|name| is_refind_binary(name, path))
        }
        Err(_) => false,
    }
}

fn sudo_is_cached(sys: &dyn System) -> bool {
    let argv = ["sudo", "-n", "true"].map(String::from);
    sys.subprocess(&argv, true).is_ok_and(|r| r.code == 0)
}

/// `_permission_denied`: the path exists but this user may not look inside.
pub fn permission_denied(sys: &dyn System, path: &Path) -> bool {
    let denied = |e: &io::Error| e.kind() == io::ErrorKind::PermissionDenied;
    match sys.is_dir(path) {
        Err(e) => denied(&e),
        Ok(false) => false,
        Ok(true) => sys.list_dir(path).is_err_and(|e| denied(&e)),
    }
}

/// `_mount_root`: the nearest ancestor of `path` (or `path`) that is a mount point.
pub fn default_mount_root<S: System + ?Sized>(sys: &S, path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    while let Some(parent) = current.parent().map(Path::to_path_buf) {
        if sys.is_mount(&current) {
            return current;
        }
        current = parent;
    }
    current
}

fn readable_refind(sys: &dyn System, path: &Path) -> io::Result<bool> {
    if sys.is_dir(path)? && sys.is_file(&path.join("refind.conf"))? {
        for name in sys.list_dir(path)? {
            if sys.is_file(&path.join(&name))? && is_refind_binary(&name, path) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// `find_refind_dir`: a directory holding both refind.conf and a rEFInd EFI binary. A path counts as
/// unreadable only when root could not settle the question: with cached sudo credentials the
/// privileged probe decides, so a root-only ESP without rEFInd is plainly "not installed".
pub fn find_refind_dir(
    sys: &dyn System,
    explicit: Option<&Path>,
    candidates: &[PathBuf],
) -> Result<PathBuf> {
    let mut unreadable: Vec<PathBuf> = Vec::new();
    let mut sudo_cached: Option<bool> = None;
    let mut valid = |path: &Path| -> bool {
        if readable_refind(sys, path).unwrap_or(false) {
            return true;
        }
        if sys.is_unprivileged_posix() {
            if sudo_refind_valid(sys, path) {
                return true;
            }
            if *sudo_cached.get_or_insert_with(|| sudo_is_cached(sys)) {
                return false; // root looked and found no rEFInd here
            }
        }
        if permission_denied(sys, path) {
            unreadable.push(path.to_path_buf());
        }
        false
    };
    let hint = "run 'sudo -v' first so the password is cached (or run with sudo): \
                rEFInd is then looked for, or installed, as root";
    let home = sys.env("HOME").or_else(|| sys.env("USERPROFILE"));
    if let Some(explicit) = explicit {
        let resolved = resolve(&expanduser(explicit, home));
        if !valid(&resolved) {
            if !unreadable.is_empty() {
                return Err(ThemeError::unreadable(format!(
                    "cannot read {} (root-only ESP, mounted with umask=0077?); {hint}",
                    resolved.display()
                )));
            }
            return Err(ThemeError::new(format!(
                "invalid rEFInd directory: {}; expected refind.conf and refind_*.efi",
                resolved.display()
            )));
        }
        return Ok(resolved);
    }
    for candidate in candidates {
        let resolved = resolve(&expanduser(candidate, home.clone()));
        if valid(&resolved) {
            return Ok(resolved);
        }
    }
    if !unreadable.is_empty() {
        let roots: BTreeSet<PathBuf> = unreadable.iter().map(|p| sys.mount_root(p)).collect();
        return Err(ThemeError::unreadable(format!(
            "rEFInd installation was not found, but {} partition(s) could not be read (root-only ESP, \
             mounted with umask=0077?); {hint}",
            roots.len()
        )));
    }
    Err(ThemeError::new(
        "rEFInd installation was not found; mount the ESP or pass --refind-dir",
    ))
}
