//! Linux side: dependencies and package managers, volume mounting, `apply_deployment`, Secure Boot,
//! extra rEFInd tools, `install_refind` and `run_linux_deploy`.

use crate::adapt::{self, BootEntry, BootTarget, DeploymentPlan, FileTransaction};
use crate::files;
use crate::native::{self, BootChoice, BootManager};
use crate::refind::{self, Roles, find_refind_dir};
use crate::sys::{
    CommandOutput, Ctx, Result, Runner, System, SystemExt, ThemeError, from_port, io_text,
};
use crate::util::{TempDir, json_dumps, py_repr, resolve, sha256_file, win_parts, write_text_lf};
use serde_json::{Map, Value, json};
use std::io;
use std::path::{Path, PathBuf};

pub const REFIND_DOWNLOAD: &str = "https://www.rodsbooks.com/refind/getting.html";
pub const EFI_GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
pub const BLUETOOTH_SAFE_TIMEOUT: i64 = 10;

/// `PackageManager`.
pub struct PackageManager {
    pub name: &'static str,
    pub install: &'static [&'static str],
    /// run once, then retry, if install fails
    pub refresh: Option<&'static [&'static str]>,
    /// what we need -> package name (None = not packaged)
    pub names: &'static [(&'static str, Option<&'static str>)],
}

impl PackageManager {
    pub fn package(&self, need: &str) -> Option<&'static str> {
        self.names
            .iter()
            .find(|(n, _)| *n == need)
            .and_then(|(_, p)| *p)
    }
}

/// `LINUX_PACKAGE_MANAGERS`, in the original's order (checked against the repositories 2026-09).
pub const LINUX_PACKAGE_MANAGERS: [PackageManager; 6] = [
    PackageManager {
        name: "pacman",
        install: &["pacman", "-S", "--needed", "--noconfirm"],
        refresh: None, // never "pacman -Sy <pkg>": a partial upgrade breaks Arch systems
        names: &[
            ("Pillow", Some("python-pillow")),
            ("efibootmgr", Some("efibootmgr")),
            ("lsblk", Some("util-linux")),
            ("font", Some("ttf-dejavu")),
            ("refind", Some("refind")),
        ],
    },
    PackageManager {
        name: "apt-get",
        install: &["apt-get", "install", "-y"],
        refresh: Some(&["apt-get", "update"]),
        names: &[
            ("Pillow", Some("python3-pil")),
            ("efibootmgr", Some("efibootmgr")),
            ("lsblk", Some("util-linux")),
            ("font", Some("fonts-dejavu-core")),
            ("refind", Some("refind")),
        ],
    },
    PackageManager {
        name: "dnf",
        install: &["dnf", "install", "-y"],
        refresh: Some(&["dnf", "makecache"]),
        names: &[
            ("Pillow", Some("python3-pillow")),
            ("efibootmgr", Some("efibootmgr")),
            ("lsblk", Some("util-linux")),
            ("font", Some("dejavu-sans-mono-fonts")),
            ("refind", Some("rEFInd")),
        ],
    },
    PackageManager {
        name: "zypper",
        install: &["zypper", "--non-interactive", "install"],
        refresh: Some(&["zypper", "--non-interactive", "refresh"]),
        names: &[
            ("Pillow", Some("python3-Pillow")),
            ("efibootmgr", Some("efibootmgr")),
            ("lsblk", Some("util-linux")),
            ("font", Some("dejavu-fonts")),
            ("refind", None), // no rEFInd in the official repositories
        ],
    },
    PackageManager {
        name: "xbps-install",
        install: &["xbps-install", "-y"],
        refresh: Some(&["xbps-install", "-S"]),
        names: &[
            ("Pillow", Some("python3-Pillow")),
            ("efibootmgr", Some("efibootmgr")),
            ("lsblk", Some("util-linux")),
            ("font", Some("dejavu-fonts-ttf")),
            ("refind", Some("refind")),
        ],
    },
    PackageManager {
        name: "apk",
        install: &["apk", "add"],
        refresh: Some(&["apk", "update"]),
        names: &[
            ("Pillow", Some("py3-pillow")),
            ("efibootmgr", Some("efibootmgr")),
            ("lsblk", Some("lsblk")),
            ("font", Some("font-dejavu")),
            ("refind", Some("refind")),
        ],
    },
];

pub fn package_manager(name: &str) -> Option<&'static PackageManager> {
    LINUX_PACKAGE_MANAGERS.iter().find(|m| m.name == name)
}

/// Where the Linux flow looks for things (fixed in the original; a parameter so tests stay in
/// temporary directories).
#[derive(Clone, Debug)]
pub struct LinuxPaths {
    pub boot_dir: PathBuf,
    pub efivars: PathBuf,
    pub mount_base: PathBuf,
    pub drm: PathBuf,
}

impl LinuxPaths {
    pub fn system() -> Self {
        Self {
            boot_dir: "/boot".into(),
            efivars: "/sys/firmware/efi/efivars".into(),
            mount_base: "/run/ghoul-cyber".into(),
            drm: "/sys/class/drm".into(),
        }
    }
}

fn tail_chars(text: &str, n: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars[chars.len().saturating_sub(n)..].iter().collect()
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_string()).collect()
}

pub(crate) fn detail_of(result: &CommandOutput) -> String {
    let text = if result.stderr.is_empty() {
        &result.stdout
    } else {
        &result.stderr
    };
    text.trim().to_string()
}

/// `missing_linux_dependencies`.
pub fn missing_linux_dependencies(which: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    ["efibootmgr", "lsblk"]
        .iter()
        .filter(|n| which(n).is_none())
        .map(|n| (*n).to_string())
        .collect()
}

/// `linux_package_manager`: the first supported package manager present on this system.
pub fn linux_package_manager(which: &dyn Fn(&str) -> Option<String>) -> Option<&'static str> {
    LINUX_PACKAGE_MANAGERS
        .iter()
        .map(|m| m.name)
        .find(|name| which(name).is_some())
}

fn sys_manager(sys: &dyn System, manager: Option<&str>) -> Option<&'static PackageManager> {
    match manager {
        Some(name) => package_manager(name),
        None => linux_package_manager(&|n| sys.which(n)).and_then(package_manager),
    }
}

/// `bootstrap_linux_dependencies`.
pub fn bootstrap_linux_dependencies(
    ctx: &Ctx,
    missing: &[&str],
    manager: Option<&str>,
) -> Result<()> {
    if missing.is_empty() {
        return Ok(());
    }
    let Some(spec) = sys_manager(ctx.sys, manager) else {
        let names: Vec<&str> = LINUX_PACKAGE_MANAGERS.iter().map(|m| m.name).collect();
        return Err(ThemeError::new(format!(
            "missing: {}; no supported package manager found ({}) - please install them yourself",
            missing.join(", "),
            names.join(", ")
        )));
    };
    let unpackaged: Vec<&str> = missing
        .iter()
        .copied()
        .filter(|m| spec.package(m).is_none())
        .collect();
    if !unpackaged.is_empty() {
        let hint = if unpackaged.contains(&"refind") {
            format!("; download it from {REFIND_DOWNLOAD}")
        } else {
            String::new()
        };
        return Err(ThemeError::new(format!(
            "{} is not packaged for {}{hint}",
            unpackaged.join(", "),
            spec.name
        )));
    }
    let mut packages: Vec<&str> = Vec::new();
    for item in missing {
        if let Some(p) = spec.package(item)
            && !packages.contains(&p)
        {
            packages.push(p);
        }
    }
    install_packages(ctx, &packages, Some(spec.name))
}

/// `install_packages`: by name with the system package manager (via sudo).
pub fn install_packages(ctx: &Ctx, packages: &[&str], manager: Option<&str>) -> Result<()> {
    let Some(spec) = sys_manager(ctx.sys, manager) else {
        return Err(ThemeError::new("no supported package manager found"));
    };
    let mut prefix = if ctx.sys.euid().unwrap_or(1) != 0 {
        ctx.sys.sudo_prefix()
    } else {
        Vec::new()
    };
    if spec.name == "apt-get" {
        prefix.extend(argv(&["env", "DEBIAN_FRONTEND=noninteractive"])); // sudo drops the environment
    }
    let run = |command: &[&str]| -> Result<CommandOutput> {
        let full: Vec<String> = prefix
            .iter()
            .cloned()
            .chain(command.iter().map(|s| (*s).to_string()))
            .collect();
        ctx.runner
            .run(&full)
            .map_err(|e| ThemeError::new(format!("cannot run {}: {}", command[0], io_text(&e))))
    };
    ctx.sys.println(&format!(
        "installing {} with {}...",
        packages.join(", "),
        spec.name
    ));
    let install: Vec<&str> = spec
        .install
        .iter()
        .chain(packages.iter())
        .copied()
        .collect();
    let mut result = run(&install)?;
    if result.code != 0 && spec.name == "pacman" {
        // "pacman -Sy <package>" is an unsupported partial upgrade: let the user bring the whole
        // system up to date first.
        let detail = detail_of(&result);
        let shown = tail_chars(&detail, 400);
        return Err(ThemeError::new(format!(
            "pacman could not install {} (exit {}): {}. If the package databases are stale, run \
             'sudo pacman -Syu' and then run this again",
            packages.join(", "),
            result.code,
            if shown.is_empty() {
                "no diagnostic output".to_string()
            } else {
                shown
            }
        )));
    }
    if result.code != 0
        && let Some(refresh) = spec.refresh
    {
        // Fresh or never-synced system: refresh the package lists once and retry.
        run(refresh)?;
        result = run(&install)?;
    }
    if result.code != 0 {
        let detail = tail_chars(&detail_of(&result), 600);
        return Err(ThemeError::new(format!(
            "dependency installation failed (exit {}): {}",
            result.code,
            if detail.is_empty() {
                "no diagnostic output".to_string()
            } else {
                detail
            }
        )));
    }
    Ok(())
}

/// `ensure_volume_mounted`: a mount root and whether this process mounted it.
pub fn ensure_volume_mounted(
    ctx: &Ctx,
    target: &BootTarget,
    mount_base: &Path,
) -> Result<(PathBuf, bool)> {
    if let Some(mount_point) = &target.mount_point {
        let mount_point = resolve(mount_point);
        if ctx.sys.is_dir(&mount_point).unwrap_or(false) {
            return Ok((mount_point, false));
        }
    }
    if ctx.sys.platform().to_lowercase() != "linux" {
        return Err(ThemeError::new(format!(
            "volume for {} is not mounted: {}",
            target.role, target.device
        )));
    }
    if !target.device.starts_with("/dev/") || target.device.contains('\0') {
        return Err(ThemeError::new(format!(
            "unsafe block device: {}",
            py_repr(&target.device)
        )));
    }
    let safe_name: String = target
        .partuuid
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mount_point = mount_base.join(safe_name);
    std::fs::create_dir_all(&mount_point).map_err(|e| ThemeError::new(io_text(&e)))?;
    let command = vec![
        "mount".to_string(),
        "--".into(),
        target.device.clone(),
        mount_point.to_string_lossy().into_owned(),
    ];
    let result = ctx
        .runner
        .run(&command)
        .map_err(|e| ThemeError::new(io_text(&e)))?;
    if result.code != 0 {
        let _ = std::fs::remove_dir(&mount_point);
        return Err(ThemeError::new(format!(
            "cannot mount {}: {}",
            target.device,
            detail_of(&result)
        )));
    }
    Ok((resolve(&mount_point), true))
}

/// `_efi_host_path`: an EFI path (`\EFI\...`) below a mounted volume, never outside it.
pub fn efi_host_path(mount_root: &Path, efi_path: &str) -> Result<PathBuf> {
    let parts = win_parts(efi_path);
    if efi_path.contains('\0')
        || !efi_path.starts_with(['\\', '/'])
        || parts.iter().any(|p| p == "..")
    {
        return Err(ThemeError::new(format!(
            "unsafe EFI volume path: {}",
            py_repr(efi_path)
        )));
    }
    let rest = if parts.first().is_some_and(|p| p == "\\" || p == "/") {
        &parts[1..]
    } else {
        &parts[..]
    };
    let mut joined = mount_root.to_path_buf();
    for part in rest {
        joined.push(part);
    }
    let target = resolve(&joined);
    if !target.starts_with(resolve(mount_root)) {
        return Err(ThemeError::new(format!(
            "EFI path escapes mounted volume: {efi_path}"
        )));
    }
    Ok(target)
}

/// `_validate_source_icon`.
pub fn validate_source_icon(theme_source: &Path, source_icon: &Path) -> Result<PathBuf> {
    let icons_root = resolve(&theme_source.join("icons"));
    let resolved = resolve(source_icon);
    if !resolved.starts_with(&icons_root) {
        return Err(ThemeError::new(format!(
            "source icon escapes theme icons: {}",
            source_icon.display()
        )));
    }
    if !resolved.is_file() {
        return Err(ThemeError::new(format!(
            "source icon does not exist: {}",
            resolved.display()
        )));
    }
    Ok(resolved)
}

/// `EXTRA_TOOLS`: (tool, file name on the ESP, package per manager, where the package puts it).
pub struct ExtraTool {
    pub tool: &'static str,
    pub dest: &'static str,
    pub packages: &'static [(&'static str, &'static str)],
    pub sources: &'static [&'static str],
}

pub const EXTRA_TOOLS: [ExtraTool; 2] = [
    ExtraTool {
        tool: "shell",
        dest: "shellx64.efi",
        packages: &[("pacman", "edk2-shell"), ("apt-get", "efi-shell-x64")],
        sources: &[
            "/usr/share/edk2-shell/x64/Shell_Full.efi",
            "/usr/share/edk2-shell/x64/Shell.efi",
            "/usr/share/efi-shell-x64/shellx64.efi",
        ],
    },
    ExtraTool {
        tool: "memtest",
        dest: "memtest86.efi",
        packages: &[("pacman", "memtest86+-efi"), ("apt-get", "memtest86+")],
        sources: &[
            "/boot/memtest86+/memtest86x64.efi", // Arch memtest86+-efi 8.x
            "/boot/memtest86+/memtest.efi",
            "/boot/memtest86+x64.efi",
            "/usr/share/ghoul-cyber/memtest86.efi",
        ],
    },
];

/// `ARCH_EFI_FALLBACK`: tool -> (Arch package, file inside it, where to keep it).
pub const ARCH_EFI_FALLBACK: [(&str, (&str, &str, &str)); 1] = [(
    "memtest",
    (
        "memtest86+-efi",
        "boot/memtest86+/memtest86x64.efi",
        "/usr/share/ghoul-cyber/memtest86.efi",
    ),
)];
pub const EXTRA_TOOL_ROOTS: [&str; 3] = ["/usr/share/", "/usr/lib/", "/boot/"];
pub const ARCH_PACKAGE_API: &str = "https://archlinux.org/packages/extra/any/{name}/json/";
pub const ARCH_PACKAGE_URL: &str = "https://geo.mirror.pkgbuild.com/extra/os/x86_64/{filename}";

/// `_check_extra_tool`: a plan must only name an .efi file from a system package.
pub fn check_extra_tool(source: &str, dest: &str) -> Result<PathBuf> {
    let unsafe_tool = || {
        ThemeError::new(format!(
            "unsafe extra tool in plan: {} -> {}",
            py_repr(source),
            py_repr(dest)
        ))
    };
    let allowed = EXTRA_TOOLS.iter().any(|t| t.dest == dest);
    if !allowed || !source.starts_with('/') || source.split('/').any(|p| p == "..") {
        return Err(unsafe_tool());
    }
    if !EXTRA_TOOL_ROOTS.iter().any(|r| source.starts_with(r))
        || !source.to_lowercase().ends_with(".efi")
    {
        return Err(ThemeError::new(format!(
            "extra tool must be an .efi file from a system package: {}",
            py_repr(source)
        )));
    }
    Ok(PathBuf::from(source))
}

/// `_root_file_exists`: `is_file()` that also sees root-only places such as a 0700 ESP.
pub fn root_file_exists(ctx: &Ctx, path: &Path) -> bool {
    if ctx.sys.is_file(path).unwrap_or(false) {
        return true;
    }
    if !ctx.sys.is_unprivileged_posix() {
        return false;
    }
    let mut command = ctx.sys.sudo_prefix();
    command.extend(argv(&["test", "-f", &path.to_string_lossy()]));
    ctx.runner.run(&command).is_ok_and(|r| r.code == 0)
}

/// `_package_is_exact`: pacman quietly swaps a name for a package that merely "provides" it
/// (CachyOS: memtest86+-efi -> memtest86+, BIOS build only). Install only the real thing.
fn package_is_exact(ctx: &Ctx, package: &str, manager: Option<&str>) -> bool {
    let name = manager
        .map(String::from)
        .or_else(|| linux_package_manager(&|n| ctx.sys.which(n)).map(String::from));
    if name.as_deref() != Some("pacman") {
        return true;
    }
    let Ok(result) = ctx.runner.run(&argv(&["pacman", "-Si", package])) else {
        return false;
    };
    let found = result.stdout.lines().find_map(|line| {
        let rest = line.strip_prefix("Name")?.trim_start();
        let rest = rest.strip_prefix(':')?.trim_start();
        rest.split_whitespace().next().map(String::from)
    });
    result.code == 0 && found.as_deref() == Some(package)
}

fn quote_all(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// `_extract_from_arch`: one file from the official Arch package, signature checked; nothing is
/// installed or replaced.
pub fn extract_from_arch(ctx: &Ctx, package: &str, member: &str, destination: &str) -> Result<()> {
    let url = ARCH_PACKAGE_API.replace("{name}", &quote_all(package));
    let lookup = || -> std::result::Result<String, String> {
        let body = ctx.http.get(&url, 20, 200_000).map_err(|e| io_text(&e))?;
        let meta: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        match meta.get("filename") {
            Some(Value::String(name)) => Ok(name.clone()),
            _ => Err("'filename'".to_string()),
        }
    };
    let filename = lookup().map_err(|e| {
        ThemeError::new(format!(
            "cannot look up {package} in the Arch repository: {e}"
        ))
    })?;
    let stem = filename.strip_suffix(".pkg.tar.zst").unwrap_or("");
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '_' | '+' | '-');
    if stem.is_empty() || !stem.chars().all(allowed) {
        return Err(ThemeError::new(format!(
            "unexpected Arch package file name: {}",
            py_repr(&filename)
        )));
    }
    let prefix = if ctx.sys.euid().unwrap_or(1) != 0 {
        ctx.sys.sudo_prefix()
    } else {
        Vec::new()
    };
    ctx.sys.println(&format!(
        "taking {member} from the Arch package {filename} (signature checked)..."
    ));
    let run = |command: Vec<String>, what: &str| -> Result<()> {
        let result = ctx
            .runner
            .run(&command)
            .map_err(|e| ThemeError::new(format!("cannot run {}: {}", command[0], io_text(&e))))?;
        if result.code != 0 {
            let detail = tail_chars(&detail_of(&result), 300);
            return Err(ThemeError::new(format!(
                "{what} failed: {}",
                if detail.is_empty() {
                    "no output".to_string()
                } else {
                    detail
                }
            )));
        }
        Ok(())
    };
    let work = TempDir::new("ghoul-cyber-arch-").map_err(|e| ThemeError::new(io_text(&e)))?;
    let (package_file, signature) = (
        work.path().join(&filename),
        work.path().join(format!("{filename}.sig")),
    );
    let package_url = ARCH_PACKAGE_URL.replace("{filename}", &filename);
    for (url, target) in [
        (package_url.clone(), &package_file),
        (format!("{package_url}.sig"), &signature),
    ] {
        let fetched = ctx
            .http
            .get(&url, 60, 64_000_000)
            .and_then(|data| std::fs::write(target, data));
        fetched
            .map_err(|e| ThemeError::new(format!("cannot download {filename}: {}", io_text(&e))))?;
    }
    let with_prefix =
        |rest: &[&str]| -> Vec<String> { prefix.iter().cloned().chain(argv(rest)).collect() };
    run(
        with_prefix(&[
            "pacman-key",
            "--verify",
            &signature.to_string_lossy(),
            &package_file.to_string_lossy(),
        ]),
        "signature check",
    )?;
    run(
        argv(&[
            "bsdtar",
            "-xf",
            &package_file.to_string_lossy(),
            "-C",
            &work.path().to_string_lossy(),
            member,
        ]),
        "extracting",
    )?;
    let extracted = work.path().join(member);
    run(
        with_prefix(&[
            "install",
            "-D",
            "-m",
            "644",
            &extracted.to_string_lossy(),
            destination,
        ]),
        "copying",
    )?;
    Ok(())
}

/// The ESP root as the original derives it: `refind_dir.parent.parent`. This is right for
/// `<ESP>/EFI/refind`; for rEFInd directly in the ESP root (`<ESP>/refind`) it lands one level too high
/// (inherited from `build_and_deploy_theme.py`, pinned by a test).
pub fn esp_root_of(refind_dir: &Path) -> PathBuf {
    refind_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(refind_dir)
        .to_path_buf()
}

/// `plan_extra_tools`: (source, file name) for each wanted tool missing on the ESP. Optional by
/// design: a tool that cannot be provided is reported and skipped; it never stops the install.
pub fn plan_extra_tools(
    ctx: &Ctx,
    wanted: &[String],
    esp_root: &Path,
    manager: Option<&str>,
) -> Vec<(String, String)> {
    let mut planned = Vec::new();
    for tool in wanted {
        let Some(spec) = EXTRA_TOOLS.iter().find(|t| t.tool == tool) else {
            continue;
        };
        if root_file_exists(ctx, &esp_root.join("EFI").join("tools").join(spec.dest)) {
            continue;
        }
        let find_source = || {
            spec.sources
                .iter()
                .find(|s| root_file_exists(ctx, Path::new(s)))
                .map(|s| (*s).to_string())
        };
        let mut source = find_source();
        if source.is_none() {
            let manager_name = manager
                .map(String::from)
                .or_else(|| linux_package_manager(&|n| ctx.sys.which(n)).map(String::from));
            let package = manager_name
                .as_deref()
                .and_then(|m| spec.packages.iter().find(|(n, _)| *n == m))
                .map(|(_, p)| *p);
            let Some(package) = package else {
                ctx.sys.println(&format!(
                    "note: {tool}: no package for this distribution, skipped"
                ));
                continue;
            };
            if package_is_exact(ctx, package, manager)
                && let Err(exc) = install_packages(ctx, &[package], manager)
            {
                ctx.sys
                    .println(&format!("note: {tool}: {package} did not install ({exc})"));
            }
            source = find_source();
            let fallback = ARCH_EFI_FALLBACK
                .iter()
                .find(|(t, _)| t == tool)
                .map(|(_, f)| *f);
            if let (None, Some((pkg, member, dest)), Some("pacman")) =
                (&source, fallback, manager_name.as_deref())
            {
                if let Err(exc) = extract_from_arch(ctx, pkg, member, dest) {
                    ctx.sys
                        .println(&format!("note: {tool} was not added ({exc}), skipped"));
                    continue;
                }
                source = find_source();
            }
        }
        let Some(source) = source else {
            ctx.sys.println(&format!(
                "note: {tool}: package installed but no EFI file found, skipped"
            ));
            continue;
        };
        planned.push((source, spec.dest.to_string()));
    }
    planned
}

/// `secure_boot_enabled`: the SecureBoot EFI variable, then `mokutil`; `None` if neither answers.
pub fn secure_boot_enabled(ctx: &Ctx, efivars: &Path) -> Option<bool> {
    let data = ctx
        .sys
        .read_file(&efivars.join(format!("SecureBoot-{EFI_GLOBAL}")))
        .unwrap_or_default();
    if let Some(last) = data.last() {
        return Some(*last != 0);
    }
    // efivarfs not mounted or not readable: ask mokutil, when it is installed
    if ctx.sys.which("mokutil").is_some() {
        let answer = ctx
            .runner
            .run(&argv(&["mokutil", "--sb-state"]))
            .ok()?
            .stdout
            .to_lowercase();
        if answer.contains("secureboot enabled") {
            return Some(true);
        }
        if answer.contains("secureboot disabled") {
            return Some(false);
        }
    }
    None
}

/// The prompt function of `install_refind` (`ask`).
pub type AskFn<'a> = dyn Fn(&str) -> io::Result<String> + 'a;

/// Options of `install_refind`.
pub struct InstallRefindOptions<'a> {
    pub assume_yes: bool,
    pub interactive: bool,
    /// `ask`: the prompt function; `None` reads the terminal.
    pub ask: Option<&'a AskFn<'a>>,
}

impl Default for InstallRefindOptions<'_> {
    fn default() -> Self {
        Self {
            assume_yes: false,
            interactive: true,
            ask: None,
        }
    }
}

/// `install_refind`: rEFInd from the distribution package and `refind-install`. Refuses when Secure
/// Boot is on: an unsigned boot manager would not start.
pub fn install_refind(ctx: &Ctx, options: &InstallRefindOptions, efivars: &Path) -> Result<()> {
    let secure_boot = secure_boot_enabled(ctx, efivars);
    if secure_boot.is_none() {
        ctx.sys.println(
            "could not read the Secure Boot state; if the PC still starts the old boot loader after \
             the restart, turn Secure Boot off in the firmware settings",
        );
    }
    if secure_boot == Some(true) {
        return Err(ThemeError::new(format!(
            "rEFInd is not installed and Secure Boot is ON. An unsigned rEFInd would not start. \
             Either turn Secure Boot off in the firmware settings and run this again, or install \
             rEFInd with shim/MOK signing yourself ({REFIND_DOWNLOAD}), then run this again"
        )));
    }
    if !options.assume_yes {
        let question = if ctx.sys.polish() {
            "rEFInd nie jest zainstalowany. Zainstalować go teraz (pakiet z dystrybucji + \
             refind-install; obecny bootloader zostaje dostępny)? [t/N]: "
        } else {
            "rEFInd is not installed. Install it now (distribution package + refind-install; \
             your current boot loader stays available)? [y/N]: "
        };
        let answer = if options.interactive {
            let asked = match options.ask {
                Some(ask) => ask(question),
                None => ctx.sys.input(question),
            };
            asked.unwrap_or_default() // EOFError counts as an empty answer
        } else {
            String::new()
        };
        if !matches!(
            answer.trim().to_lowercase().as_str(),
            "y" | "yes" | "t" | "tak"
        ) {
            return Err(ThemeError::new(format!(
                "rEFInd is required. Run again and answer 'y', or pass --install-refind, or install \
                 it yourself: {REFIND_DOWNLOAD}"
            )));
        }
    }
    if ctx.sys.which("refind-install").is_none() {
        bootstrap_linux_dependencies(ctx, &["refind"], None)?;
    }
    let mut command = if ctx.sys.euid().unwrap_or(1) != 0 {
        ctx.sys.sudo_prefix()
    } else {
        Vec::new()
    };
    command.push("refind-install".into());
    ctx.sys.println("running refind-install...");
    let result = ctx
        .runner
        .run(&command)
        .map_err(|e| ThemeError::new(format!("cannot run refind-install: {}", io_text(&e))))?;
    let report = format!("{}{}", result.stdout, result.stderr)
        .trim()
        .to_string();
    if !report.is_empty() {
        let lines: Vec<&str> = report.lines().collect();
        ctx.sys
            .println(&lines[lines.len().saturating_sub(12)..].join("\n"));
    }
    if result.code != 0 {
        return Err(ThemeError::new(format!(
            "refind-install failed (exit {}): {}",
            result.code,
            tail_chars(&report, 600)
        )));
    }
    Ok(())
}

/// `_run_required`.
pub fn run_required(runner: &dyn Runner, command: &[&str]) -> Result<String> {
    let full = argv(command);
    let result = runner
        .run(&full)
        .map_err(|e| ThemeError::new(format!("cannot run {}: {}", command[0], io_text(&e))))?;
    if result.code != 0 {
        return Err(ThemeError::new(format!(
            "{} failed with exit {}: {}",
            command[0],
            result.code,
            detail_of(&result)
        )));
    }
    Ok(result.stdout)
}

/// `_read_previous_assignments`: the roles of the last install, or `{}`.
pub fn read_previous_assignments(theme_dir: &Path) -> Value {
    let state: Option<Value> = std::fs::read(theme_dir.join("install-state.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    match state.as_ref().and_then(|s| s.get("assignments")) {
        Some(a) if a.is_object() => a.clone(),
        _ => json!({}),
    }
}

/// `apply_deployment`: a validated deployment with file-level rollback.
pub fn apply_deployment(
    ctx: &Ctx,
    plan: &DeploymentPlan,
    verifier: Option<&dyn files::ImageVerifier>,
    mount_base: &Path,
) -> Result<()> {
    let theme_source = resolve(&plan.theme_source);
    let (state, _) = files::load_theme_state(&theme_source, verifier)?;
    let refind_dir = find_refind_dir(ctx.sys, Some(&plan.refind_dir), &[])?;
    // no targets is fine (Linux-only PC, another distribution): theme only
    if plan
        .targets
        .iter()
        .any(|t| !matches!(t.role.as_str(), "win_dev" | "win_game" | "cachyos"))
    {
        return Err(ThemeError::new("deployment contains an unknown boot role"));
    }
    // before the first file is written: a stray marker line would make the later rewrite delete lines
    if let Ok(raw) = std::fs::read(refind_dir.join("refind.conf")) {
        adapt::check_managed_markers(&raw)?;
    }
    let mut transaction = FileTransaction::new().map_err(from_port)?;
    let mut mounted_by_us: Vec<PathBuf> = Vec::new();
    let mut stage = "validation".to_string();
    let outcome = deploy_steps(
        ctx,
        plan,
        &theme_source,
        &refind_dir,
        &state,
        &mut transaction,
        &mut mounted_by_us,
        &mut stage,
        mount_base,
    );
    let result = match outcome {
        Ok(()) => Ok(()),
        Err(exc) => match transaction.rollback() {
            Err(rollback_error) => Err(ThemeError::new(format!(
                "deployment failed during {stage}: {exc}; {}",
                from_port(rollback_error)
            ))),
            Ok(()) => Err(ThemeError::new(format!(
                "deployment failed during {stage}: {exc}"
            ))),
        },
    };
    for mount_point in mounted_by_us.iter().rev() {
        let command = vec![
            "umount".to_string(),
            "--".into(),
            mount_point.to_string_lossy().into_owned(),
        ];
        match ctx.runner.run(&command) {
            Ok(r) if r.code == 0 => {
                if std::fs::remove_dir(mount_point).is_ok()
                    && let Some(parent) = mount_point.parent()
                {
                    let _ = std::fs::remove_dir(parent);
                }
            }
            Ok(r) => ctx.sys.eprintln(&format!(
                "warning: could not unmount {}: {}",
                mount_point.display(),
                detail_of(&r)
            )),
            Err(e) => ctx.sys.eprintln(&format!(
                "warning: could not unmount {}: {}",
                mount_point.display(),
                io_text(&e)
            )),
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn deploy_steps(
    ctx: &Ctx,
    plan: &DeploymentPlan,
    theme_source: &Path,
    refind_dir: &Path,
    state: &Value,
    transaction: &mut FileTransaction,
    mounted_by_us: &mut Vec<PathBuf>,
    stage: &mut String,
    mount_base: &Path,
) -> Result<()> {
    let fail = |e: String| from_port(e);
    let mut resolved_targets: Vec<(&BootTarget, PathBuf, PathBuf)> = Vec::new();
    for target in &plan.targets {
        *stage = format!("mounting {}", target.role);
        let source_icon = validate_source_icon(theme_source, &target.source_icon)?;
        let (mount_root, mounted) = ensure_volume_mounted(ctx, target, mount_base)?;
        if mounted {
            mounted_by_us.push(mount_root.clone());
        }
        let loader_file = efi_host_path(&mount_root, &target.loader_path)?;
        if !loader_file.is_file() {
            return Err(ThemeError::new(format!(
                "loader for {} does not exist: {}",
                target.role,
                loader_file.display()
            )));
        }
        resolved_targets.push((target, source_icon, mount_root));
    }

    *stage = "copying theme".into();
    let deployed_theme = files::copy_owned_theme(theme_source, refind_dir, transaction)?;

    // ESP/EFI/tools
    let tools_dir = esp_root_of(refind_dir).join("EFI").join("tools");
    for (source, dest) in &plan.tools {
        *stage = format!("adding {dest}");
        let source_path = check_extra_tool(source, dest)?;
        if source_path.is_file() && !tools_dir.join(dest).exists() {
            transaction
                .copy_file(source_path, tools_dir.join(dest), None)
                .map_err(fail)?;
            ctx.sys
                .println(&format!("added rEFInd tool: EFI/tools/{dest}"));
        }
    }

    let mut assignments = Map::new();
    for (target, source_icon, mount_root) in &resolved_targets {
        *stage = format!("copying {} icon", target.role);
        let icon_file = efi_host_path(
            mount_root,
            &adapt::icon_path_for_loader(&target.loader_path)?,
        )?;
        let backup = PathBuf::from(format!("{}.ghoul-cyber.bak", icon_file.display()));
        transaction
            .copy_file(source_icon.clone(), icon_file, Some(backup))
            .map_err(fail)?;
        if target.role == "cachyos" {
            let lts_kernel = efi_host_path(mount_root, "\\vmlinuz-linux-cachyos-lts")?;
            if lts_kernel.is_file() {
                let lts_icon = efi_host_path(mount_root, "\\vmlinuz-linux-cachyos-lts.png")?;
                let lts_bak = PathBuf::from(format!("{}.ghoul-cyber.bak", lts_icon.display()));
                transaction
                    .copy_file(source_icon.clone(), lts_icon, Some(lts_bak))
                    .map_err(fail)?;
            }
        }
        assignments.insert(
            target.role.clone(),
            json!({"partuuid": target.partuuid.to_lowercase(), "loader_path": target.loader_path,
                   "device": target.device,
                   "icon_sha256": sha256_file(source_icon).map_err(|e| ThemeError::new(io_text(&e)))?}),
        );
    }

    *stage = "writing deployment state".into();
    let mut deployed_state = state.clone();
    if let Some(map) = deployed_state.as_object_mut() {
        map.insert("assignments".into(), Value::Object(assignments));
    }
    let text = format!("{}\n", json_dumps(&deployed_state, 2, true));
    transaction
        .write_bytes(
            deployed_theme.join("install-state.json"),
            text.into_bytes(),
            None,
        )
        .map_err(fail)?;

    *stage = "activating theme".into();
    let config_path = refind_dir.join("refind.conf");
    let original = std::fs::read(&config_path).map_err(|e| ThemeError::new(io_text(&e)))?;
    let updated = adapt::update_managed_config(&original)?;
    if updated != original {
        let (y, mo, d, h, mi, s) = ctx.sys.now();
        let stamp = format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}");
        let backup = refind_dir.join(format!("refind.conf.ghoul-cyber-{stamp}.bak"));
        transaction
            .write_bytes(config_path, updated, Some(backup))
            .map_err(fail)?;
    }
    transaction.commit().map_err(fail)?;
    Ok(())
}

/// The command-line choices `run_linux_deploy` reads.
#[derive(Clone, Debug, Default)]
pub struct LinuxDeployArgs {
    pub dry_run: bool,
    pub refind_dir: Option<PathBuf>,
    pub non_interactive: bool,
    pub install_refind: bool,
    pub extra_tools: Vec<String>,
    /// `--boot-manager`: `Native` installs the image of `rust/bootmgr` instead of using rEFInd.
    pub boot: BootChoice,
}

pub(crate) struct Scan {
    pub(crate) devices: Map<String, Value>,
    pub(crate) entries: Vec<BootEntry>,
    candidates: Vec<PathBuf>,
}

fn scan(ctx: &Ctx) -> Result<Scan> {
    let efi_text = run_required(ctx.runner, &["efibootmgr", "-v"])?;
    let lsblk = ["lsblk", "-J", "-b", "-o"];
    let with_columns = |columns: &'static str| -> Vec<&'static str> {
        lsblk.iter().copied().chain([columns]).collect()
    };
    let lsblk_text = match run_required(
        ctx.runner,
        &with_columns("PATH,TYPE,PARTUUID,LABEL,PARTLABEL,SIZE,MOUNTPOINTS"),
    ) {
        Ok(text) => text,
        // util-linux older than 2.37 (Debian 11, Ubuntu 20.04) has no MOUNTPOINTS column
        Err(_) => run_required(
            ctx.runner,
            &with_columns("PATH,TYPE,PARTUUID,LABEL,PARTLABEL,SIZE,MOUNTPOINT"),
        )?,
    };
    let devices = adapt::parse_lsblk(&lsblk_text)?;
    // UEFI is confirmed by the caller; the firmware may simply have no file entries (NVRAM reset,
    // booted via EFI/BOOT) - rEFInd is still looked for on the mounted partitions.
    let loaders = adapt::parse_efibootmgr(&efi_text).unwrap_or_default();
    let entries = adapt::enrich_boot_entries(&loaders, &devices)?;
    let mounts: Vec<PathBuf> = devices
        .values()
        .flat_map(refind::mount_points)
        .map(PathBuf::from)
        .collect();
    let mut ordered = refind::refind_candidates(&entries);
    ordered.extend(mounts.iter().map(|m| m.join("EFI").join("refind")));
    ordered.extend(mounts.iter().map(|m| m.join("EFI").join("BOOT")));
    let mut unique: Vec<PathBuf> = Vec::new();
    for path in ordered {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    let is_refind = |p: &PathBuf| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase() == "refind")
    };
    unique.sort_by_key(|p| !is_refind(p)); // stable: rEFInd folders first
    Ok(Scan {
        devices,
        entries,
        candidates: unique,
    })
}

/// The roles of the scanned boot entries (asking which Windows is DEV unless `non_interactive`) and
/// the targets they give, one per distinct partition and loader. Shared by both boot managers.
pub(crate) fn boot_targets(
    sys: &dyn System,
    found: &Scan,
    build_output: &Path,
    non_interactive: bool,
    paths: &LinuxPaths,
) -> Result<(Vec<BootTarget>, Roles)> {
    let previous = read_previous_assignments(build_output);
    let choose = |options: &[BootEntry]| refind::choose_dev_interactively(sys, options);
    let roles = refind::assign_boot_roles(
        sys,
        &found.entries,
        if non_interactive { None } else { Some(&choose) },
        non_interactive,
        Some(&previous),
        Some(&found.devices),
        &paths.boot_dir,
    )?;
    let icons = [
        ("win_dev", build_output.join("icons/os_win_dev.png")),
        ("win_game", build_output.join("icons/os_win_game.png")),
        ("cachyos", build_output.join("icons/os_cachyos.png")),
    ];
    let mut targets: Vec<BootTarget> = Vec::new();
    let mut seen: Vec<(String, String)> = Vec::new();
    for (role, icon) in icons {
        let Some(entry) = roles.get(role) else {
            continue;
        };
        if entry.device.is_empty() {
            return Err(ThemeError::new(format!(
                "lsblk did not map {role} PARTUUID {} to a block device",
                entry.partuuid
            )));
        }
        let key = (
            entry.partuuid.to_lowercase(),
            entry.loader_path.to_lowercase(),
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let mounted = entry
            .mount_points
            .iter()
            .map(PathBuf::from)
            .find(|p| sys.is_dir(p).unwrap_or(false));
        targets.push(BootTarget {
            role: role.into(),
            source_icon: icon,
            device: entry.device.clone(),
            partuuid: entry.partuuid.clone(),
            loader_path: entry.loader_path.clone(),
            mount_point: mounted,
        });
    }
    Ok((targets, roles))
}

/// `run_linux_deploy`: discover the boot targets and hand a validated plan to root.
///
/// `self_exe` is this program's own executable: the privileged child is started as
/// `sudo [-n] -- <self_exe> --_apply-plan <plan.json>` (the original re-ran `python script`).
pub fn run_linux_deploy(
    ctx: &Ctx,
    build_output: &Path,
    args: &LinuxDeployArgs,
    paths: &LinuxPaths,
    self_exe: &Path,
    verifier: Option<&dyn files::ImageVerifier>,
) -> Result<()> {
    let sys = ctx.sys;
    if sys.platform().to_lowercase() != "linux" {
        return Err(ThemeError::new("deployment is supported only on Linux"));
    }
    if !sys.is_uefi() {
        return Err(ThemeError::new(
            "this PC was started in legacy BIOS (CSM) mode; rEFInd works only with UEFI. \
             Switch the firmware to UEFI boot - the system itself must be installed in UEFI mode",
        ));
    }
    let missing = missing_linux_dependencies(&|n| sys.which(n));
    if !missing.is_empty() && args.dry_run {
        return Err(ThemeError::new(format!(
            "dry run: {} would be installed first; nothing was changed. Run again without --dry-run \
             to install and deploy",
            missing.join(", ")
        )));
    }
    if !missing.is_empty() {
        let names: Vec<&str> = missing.iter().map(String::as_str).collect();
        bootstrap_linux_dependencies(ctx, &names, None)?;
    }

    let mut found = scan(ctx)?;
    if args.boot.manager == BootManager::Native {
        return native::deploy_linux(ctx, &found, build_output, args, paths, self_exe, verifier);
    }
    let search: Vec<PathBuf> = if args.refind_dir.is_none() {
        found.candidates.clone()
    } else {
        Vec::new()
    };
    let mut refind_dir: Option<PathBuf> = None;
    let mut failure: Option<ThemeError> = None;
    match find_refind_dir(sys, args.refind_dir.as_deref(), &search) {
        Ok(dir) => refind_dir = Some(dir),
        Err(exc) => {
            failure = Some(exc.clone());
            if exc.unreadable && sys.euid().unwrap_or(0) != 0 && !args.non_interactive {
                // An ESP mounted root-only (umask=0077) hides an existing rEFInd from this user and
                // from "sudo -n"; ask for the password once.
                sys.println("looking for rEFInd on root-only partitions (sudo)...");
                let mut command = sys.sudo_prefix();
                command.push("-v".into());
                if sys.subprocess(&command, false).is_ok_and(|r| r.code == 0) {
                    match find_refind_dir(sys, args.refind_dir.as_deref(), &search) {
                        Ok(dir) => refind_dir = Some(dir),
                        Err(retry) => failure = Some(retry),
                    }
                }
            }
        }
    }
    let refind_dir = match refind_dir {
        Some(dir) => dir,
        None => {
            let failure =
                failure.unwrap_or_else(|| ThemeError::new("rEFInd installation was not found"));
            // An unreadable partition may well hold rEFInd: never install it again over that.
            if args.refind_dir.is_some() || args.dry_run || failure.unreadable {
                return Err(failure);
            }
            let options = InstallRefindOptions {
                assume_yes: args.install_refind,
                interactive: !args.non_interactive,
                ask: None,
            };
            install_refind(ctx, &options, &paths.efivars)?;
            found = scan(ctx)?;
            find_refind_dir(sys, None, &found.candidates)?
        }
    };
    let (targets, _) = boot_targets(sys, &found, build_output, args.non_interactive, paths)?;
    let esp_root = esp_root_of(&refind_dir);
    let tools = if args.dry_run {
        Vec::new()
    } else {
        plan_extra_tools(ctx, &args.extra_tools, &esp_root, None)
    };
    let (uid, gid) = sys.uid_gid();
    let plan = DeploymentPlan {
        theme_source: build_output.to_path_buf(),
        refind_dir,
        targets,
        invoking_uid: uid,
        invoking_gid: gid,
        tools,
    };
    if args.dry_run {
        sys.println("Dry-run deployment mapping:");
        for target in &plan.targets {
            sys.println(&format!(
                "  {}: {} {} ({})",
                target.role, target.partuuid, target.loader_path, target.device
            ));
        }
        sys.println(&format!("  rEFInd: {}", plan.refind_dir.display()));
        return Ok(());
    }
    if sys.euid().unwrap_or(1) == 0 {
        return apply_deployment(ctx, &plan, verifier, &paths.mount_base);
    }

    let plan_path = sys
        .make_temp_file("ghoul-cyber-plan-", ".json")
        .map_err(|e| ThemeError::new(io_text(&e)))?;
    let outcome = (|| -> Result<()> {
        write_text_lf(&plan_path, &adapt::plan_to_json(&plan)?)
            .map_err(|e| ThemeError::new(io_text(&e)))?;
        let mut command = sys.sudo_prefix();
        if args.non_interactive {
            command.push("-n".into());
        }
        command.extend([
            "--".into(),
            self_exe.to_string_lossy().into_owned(),
            "--_apply-plan".into(),
            plan_path.to_string_lossy().into_owned(),
        ]);
        let result = sys
            .subprocess(&command, false)
            .map_err(|e| ThemeError::new(io_text(&e)))?;
        if result.code != 0 {
            return Err(ThemeError::new(format!(
                "privileged deployment failed with exit {}",
                result.code
            )));
        }
        Ok(())
    })();
    if plan_path.exists() {
        let _ = std::fs::remove_file(&plan_path);
    }
    outcome
}
