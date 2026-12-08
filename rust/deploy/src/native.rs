//! The project's own UEFI boot manager (`rust/bootmgr`) as an alternative to rEFInd (ADR-032, ADR-034).
//!
//! Layout on the EFI System Partition: everything lives in `EFI/ghoul/`; `EFI/BOOT/BOOTX64.EFI` and
//! `EFI/refind` are never touched.
//!
//! ```text
//! EFI/ghoul/ghoulx64.efi                      the boot manager (embedded in this program)
//! EFI/ghoul/theme.conf                        the built theme.conf plus one `menuentry` per boot target
//! EFI/ghoul/themes/ghoul-cyber/...            the owned theme files (images, install-state.json)
//! ```
//!
//! The boot manager reads `theme.conf` and resolves every path relative to the folder it was started
//! from, so the theme sits where rEFInd's `refind.conf` would have looked for it, one level down.
//! Files are copied through a [`FileTransaction`], the firmware entry is created last, and a failure
//! rolls everything back. Every probe and command goes through `System` and `Runner`.

use crate::adapt::{BootEntry, BootTarget, FileTransaction};
use crate::files::{self, ImageVerifier, THEME_NAME, owned_relative_paths};
use crate::linux::{
    LinuxDeployArgs, LinuxPaths, Scan, boot_targets, run_required, secure_boot_enabled,
};
use crate::refind::{Roles, mount_points};
use crate::sys::{Ctx, Result, System, SystemExt, ThemeError, from_port, io_text};
use crate::util::{resolve, safe_child, write_text_lf};
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};

/// The folder of the boot manager on the ESP, below `EFI/`.
pub const DIR_NAME: &str = "ghoul";
pub const LOADER_NAME: &str = "ghoulx64.efi";
/// What the firmware entry points at.
pub const LOADER_PATH: &str = r"\EFI\ghoul\ghoulx64.efi";
/// The name of the firmware boot entry.
pub const FIRMWARE_LABEL: &str = "Ghoul Cyber";
/// Where `--build-only` puts the ESP content, below the output folder: `esp/EFI/ghoul/...`.
pub const BUILD_ONLY_DIR: &str = "esp";

pub const NO_IMAGE: &str = "the native boot manager image is not part of this build of the program \
                            (build rust/bootmgr with `cargo xtask build`, then rebuild this program)";
pub const NOT_X64: &str = "the native boot manager is built for x64 PCs only. Nothing was changed";

/// Which boot manager a run installs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BootManager {
    #[default]
    Refind,
    Native,
}

impl BootManager {
    pub const CHOICES: &'static [&'static str] = &["refind", "native"];

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "refind" => Some(Self::Refind),
            "native" => Some(Self::Native),
            _ => None,
        }
    }
}

/// `--boot-manager` and the image `Native` installs (the build of `rust/bootmgr` embedded in the
/// program; `None` when this build has none).
#[derive(Clone, Copy, Debug, Default)]
pub struct BootChoice {
    pub manager: BootManager,
    pub efi: Option<&'static [u8]>,
}

/// One menu entry the boot manager shows for a boot target (the same targets rEFInd gets an icon for).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeEntry {
    pub label: String,
    /// `win_dev`, `win_game` or `cachyos`: the card whose icon the entry uses.
    pub role: String,
    pub partuuid: String,
    pub loader_path: String,
}

fn valid_role(role: &str) -> bool {
    matches!(role, "win_dev" | "win_game" | "cachyos")
}

fn valid_partuuid(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn valid_loader(text: &str) -> bool {
    text.starts_with('\\') && text.len() <= 240 && !text.chars().any(|c| c.is_control() || c == '"')
}

/// A label that cannot break the quoting of `theme.conf`.
fn clean_label(label: &str, role: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| {
            if c == '"' {
                '\''
            } else if c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        role.to_string()
    } else {
        cleaned.to_string()
    }
}

/// The entries of the targets, labelled like the firmware boot entries they came from.
pub fn entries_from_targets(targets: &[BootTarget], roles: &Roles) -> Vec<NativeEntry> {
    targets
        .iter()
        .map(|t| NativeEntry {
            label: clean_label(
                roles
                    .get(&t.role)
                    .map_or("", |e: &BootEntry| e.label.as_str()),
                &t.role,
            ),
            role: t.role.clone(),
            partuuid: t.partuuid.to_lowercase(),
            loader_path: t.loader_path.clone(),
        })
        .collect()
}

/// `menuentry` blocks in the syntax of rEFInd's `refind.conf`, which `bootmgr_core::conf` reads.
pub fn entries_block(entries: &[NativeEntry]) -> String {
    let mut out = String::new();
    for e in entries {
        out.push_str(&format!(
            "\nmenuentry \"{}\" {{\n    icon /EFI/{DIR_NAME}/themes/{THEME_NAME}/icons/os_{}.png\n    volume \"{}\"\n    loader \"{}\"\n}}\n",
            e.label, e.role, e.partuuid, e.loader_path
        ));
    }
    out
}

/// The theme.conf of the ESP folder: the built one with the icons of its `menuentry` blocks pointing
/// into this folder (the builder writes `/EFI/refind/...`), then the entries of the boot targets.
pub fn native_theme_conf(built: &str, entries: &[NativeEntry]) -> String {
    let mut out = String::new();
    for line in built.split_inclusive('\n') {
        let body = line.trim_start();
        match body.strip_prefix("icon /EFI/refind/") {
            Some(rest) => {
                let indent = &line[..line.len() - body.len()];
                out.push_str(&format!("{indent}icon /EFI/{DIR_NAME}/{rest}"));
            }
            None => out.push_str(line),
        }
    }
    if !entries.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&entries_block(entries));
    }
    out
}

/// What a file of the ESP folder is made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Copy(PathBuf),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeFile {
    /// Below `EFI/ghoul`, `/` separated.
    pub relative: String,
    pub source: Source,
}

/// Every file of `EFI/ghoul` for a built theme.
pub fn native_files(theme: &Path, efi: &[u8], entries: &[NativeEntry]) -> Result<Vec<NativeFile>> {
    let theme = resolve(theme);
    let built = std::fs::read(theme.join("theme.conf")).map_err(|e| {
        ThemeError::new(format!("generated theme.conf is missing: {}", io_text(&e)))
    })?;
    let built = String::from_utf8_lossy(&built);
    let mut found = vec![
        NativeFile {
            relative: LOADER_NAME.into(),
            source: Source::Bytes(efi.to_vec()),
        },
        NativeFile {
            relative: "theme.conf".into(),
            source: Source::Bytes(native_theme_conf(&built, entries).into_bytes()),
        },
    ];
    for relative in owned_relative_paths() {
        if relative == "theme.conf" {
            continue;
        }
        found.push(NativeFile {
            relative: format!("themes/{THEME_NAME}/{relative}"),
            source: Source::Copy(safe_child(&theme, &relative)?),
        });
    }
    Ok(found)
}

fn destination(dir: &Path, relative: &str) -> PathBuf {
    let mut path = dir.to_path_buf();
    path.extend(relative.split('/'));
    path
}

/// `--build-only`: the ESP content as plain files, `<root>/EFI/ghoul/...`.
pub fn write_tree(root: &Path, files: &[NativeFile]) -> Result<PathBuf> {
    let dir = root.join("EFI").join(DIR_NAME);
    for file in files {
        let target = destination(&dir, &file.relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ThemeError::new(io_text(&e)))?;
        }
        match &file.source {
            Source::Copy(from) => std::fs::copy(from, &target).map(|_| ()),
            Source::Bytes(bytes) => std::fs::write(&target, bytes),
        }
        .map_err(|e| ThemeError::new(io_text(&e)))?;
    }
    Ok(dir)
}

/// Copies `files` into `dir` through `transaction`.
fn copy_files(transaction: &mut FileTransaction, dir: &Path, files: &[NativeFile]) -> Result<()> {
    for file in files {
        let target = destination(dir, &file.relative);
        match &file.source {
            Source::Copy(from) => transaction.copy_file(from.clone(), target, None),
            Source::Bytes(bytes) => transaction.write_bytes(target, bytes.clone(), None),
        }
        .map_err(from_port)?;
    }
    Ok(())
}

/// The all-or-nothing install: the files, then `finish` (the firmware entry), then the commit. Any
/// failure puts every file back and removes the folder if this call created it.
pub fn install_files(
    ctx: &Ctx,
    dir: &Path,
    files: &[NativeFile],
    finish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let created = !ctx.sys.path_exists(dir);
    let mut transaction = FileTransaction::new().map_err(from_port)?;
    let attempt = (|| -> Result<()> {
        copy_files(&mut transaction, dir, files)?;
        finish()?;
        transaction.commit().map_err(from_port)
    })();
    if let Err(error) = attempt {
        transaction.rollback().map_err(from_port)?;
        if created {
            let _ = ctx.sys.remove_dir_all(dir);
        }
        return Err(error);
    }
    Ok(())
}

/// `/dev/nvme0n1p2` is partition 2 of `/dev/nvme0n1`; `/dev/sda1` is partition 1 of `/dev/sda`.
pub fn split_partition_device(device: &str) -> Option<(String, u32)> {
    let digits = device
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .count();
    let (head, number) = device.split_at(device.len() - digits);
    let number: u32 = number.parse().ok()?;
    let disk = match head.strip_suffix('p') {
        Some(base) if base.ends_with(|c: char| c.is_ascii_digit()) => base,
        _ => head,
    };
    (!disk.is_empty() && number > 0).then(|| (disk.to_string(), number))
}

// ---------------------------------------------------------------------------------------------
// Linux
// ---------------------------------------------------------------------------------------------

/// What the privileged child needs: the ESP, its partition, the theme and the entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePlan {
    pub theme_source: PathBuf,
    pub esp_root: PathBuf,
    pub esp_device: String,
    pub esp_partuuid: String,
    pub entries: Vec<NativeEntry>,
}

pub fn plan_to_json(plan: &NativePlan) -> String {
    let entries: Vec<Value> = plan
        .entries
        .iter()
        .map(|e| {
            json!({"label": e.label, "role": e.role, "partuuid": e.partuuid,
                   "loader_path": e.loader_path})
        })
        .collect();
    let value = json!({"boot_manager": "native",
                       "theme_source": plan.theme_source.to_string_lossy(),
                       "esp_root": plan.esp_root.to_string_lossy(),
                       "esp_device": plan.esp_device, "esp_partuuid": plan.esp_partuuid,
                       "entries": entries});
    format!(
        "{}\n",
        serde_json::to_string_pretty(&value).unwrap_or_default()
    )
}

/// Which parser a plan file belongs to, decided by the plan itself: the native plan carries
/// `"boot_manager": "native"`, the rEFInd plan (the original's format) has no such key. A plan that is
/// not a JSON object is left to the rEFInd parser, which words the error as the original does.
pub fn plan_kind(payload: &str) -> Result<BootManager> {
    match serde_json::from_str::<Value>(payload) {
        Ok(Value::Object(map)) => match map.get("boot_manager") {
            None => Ok(BootManager::Refind),
            Some(Value::String(name)) if name == "native" => Ok(BootManager::Native),
            Some(_) => Err(ThemeError::new(
                "invalid privileged deployment plan: boot_manager is not valid",
            )),
        },
        _ => Ok(BootManager::Refind),
    }
}

/// Parses and checks a plan written by the unprivileged parent.
pub fn plan_from_json(payload: &str) -> Result<NativePlan> {
    let invalid = |why: &str| ThemeError::new(format!("invalid privileged deployment plan: {why}"));
    let data: Value = serde_json::from_str(payload).map_err(|e| invalid(&e.to_string()))?;
    match data.get("boot_manager") {
        Some(Value::String(name)) if name == "native" => {}
        Some(_) => return Err(invalid("boot_manager is not valid")),
        None => return Err(invalid("boot_manager is missing")),
    }
    let text = |value: &Value, key: &str| -> Result<String> {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| invalid(&format!("{key} is missing")))
    };
    let mut entries = Vec::new();
    for item in data
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("entries is missing"))?
    {
        let entry = NativeEntry {
            label: text(item, "label")?,
            role: text(item, "role")?,
            partuuid: text(item, "partuuid")?,
            loader_path: text(item, "loader_path")?,
        };
        if !valid_role(&entry.role)
            || !valid_partuuid(&entry.partuuid)
            || !valid_loader(&entry.loader_path)
            || entry.label != clean_label(&entry.label, &entry.role)
        {
            return Err(invalid("an entry is not valid"));
        }
        entries.push(entry);
    }
    let plan = NativePlan {
        theme_source: PathBuf::from(text(&data, "theme_source")?),
        esp_root: PathBuf::from(text(&data, "esp_root")?),
        esp_device: text(&data, "esp_device")?,
        esp_partuuid: text(&data, "esp_partuuid")?,
        entries,
    };
    let climbs = |path: &Path| path.components().any(|c| matches!(c, Component::ParentDir));
    if !plan.esp_device.starts_with("/dev/")
        || climbs(Path::new(&plan.esp_device))
        || split_partition_device(&plan.esp_device).is_none()
        || !valid_partuuid(&plan.esp_partuuid)
        || !plan.esp_root.is_absolute()
        || climbs(&plan.esp_root)
    {
        return Err(invalid("the EFI partition is not valid"));
    }
    Ok(plan)
}

/// The mounted ESP: `--refind-dir`'s grandparent when given, else the first mount point of a firmware
/// boot entry or of the usual places that holds an `EFI` folder; with its block device and PARTUUID.
fn find_esp(
    sys: &dyn System,
    scan: &Scan,
    explicit: Option<&Path>,
) -> Result<(PathBuf, String, String)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = explicit {
        candidates.extend(dir.parent().and_then(Path::parent).map(Path::to_path_buf));
    } else {
        for entry in &scan.entries {
            candidates.extend(entry.mount_points.iter().map(PathBuf::from));
        }
        candidates.extend(["/boot/efi", "/efi", "/boot"].map(PathBuf::from));
    }
    let root = candidates
        .into_iter()
        .find(|c| sys.is_dir(&c.join("EFI")).unwrap_or(false))
        .ok_or_else(|| {
            ThemeError::new(
                "no mounted EFI System Partition was found; mount it or pass --refind-dir",
            )
        })?;
    let wanted = root.to_string_lossy().trim_end_matches('/').to_string();
    for (partuuid, item) in &scan.devices {
        let on_it = mount_points(item)
            .iter()
            .any(|m| m.trim_end_matches('/') == wanted);
        let device = item.get("path").and_then(Value::as_str);
        if let (true, Some(device)) = (on_it, device) {
            return Ok((root, device.to_string(), partuuid.clone()));
        }
    }
    Err(ThemeError::new(format!(
        "cannot tell which partition is mounted at {}",
        root.display()
    )))
}

/// `run_linux_deploy` for the native boot manager, after the dependency check and the scan.
pub(crate) fn deploy_linux(
    ctx: &Ctx,
    scan: &Scan,
    build_output: &Path,
    args: &LinuxDeployArgs,
    paths: &LinuxPaths,
    self_exe: &Path,
    verifier: Option<&dyn ImageVerifier>,
) -> Result<()> {
    let sys = ctx.sys;
    let efi = args.boot.efi.ok_or_else(|| ThemeError::new(NO_IMAGE))?;
    if !matches!(sys.machine().to_lowercase().as_str(), "x86_64" | "amd64") {
        return Err(ThemeError::new(NOT_X64));
    }
    match secure_boot_enabled(ctx, &paths.efivars) {
        Some(true) => {
            return Err(ThemeError::new(
                "Secure Boot is ON, so the native boot manager (not signed) would not start. \
                 Nothing was changed. Turn Secure Boot off in the firmware settings and run this \
                 again",
            ));
        }
        None => sys.println(
            "could not read the Secure Boot state; if the PC still starts the old boot loader after \
             the restart, turn Secure Boot off in the firmware settings",
        ),
        Some(false) => {}
    }
    let (esp_root, esp_device, esp_partuuid) = find_esp(sys, scan, args.refind_dir.as_deref())?;
    let (targets, roles) = boot_targets(sys, scan, build_output, args.non_interactive, paths)?;
    let plan = NativePlan {
        theme_source: build_output.to_path_buf(),
        esp_root,
        esp_device,
        esp_partuuid,
        entries: entries_from_targets(&targets, &roles),
    };
    if args.dry_run {
        sys.println("Dry-run deployment mapping:");
        for target in &targets {
            sys.println(&format!(
                "  {}: {} {} ({})",
                target.role, target.partuuid, target.loader_path, target.device
            ));
        }
        sys.println(&format!(
            "  native boot manager: {}",
            plan.esp_root.join("EFI").join(DIR_NAME).display()
        ));
        return Ok(());
    }
    if sys.euid().unwrap_or(1) == 0 {
        return apply_linux(ctx, &plan, efi, verifier);
    }
    let plan_path = sys
        .make_temp_file("ghoul-cyber-plan-", ".json")
        .map_err(|e| ThemeError::new(io_text(&e)))?;
    let outcome = (|| -> Result<()> {
        write_text_lf(&plan_path, &plan_to_json(&plan))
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
            "--boot-manager".into(),
            "native".into(),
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

/// The privileged half (`--_apply-plan` with the native plan): the files, then the firmware entry.
pub fn apply_linux(
    ctx: &Ctx,
    plan: &NativePlan,
    efi: &[u8],
    verifier: Option<&dyn ImageVerifier>,
) -> Result<()> {
    let theme = resolve(&plan.theme_source);
    files::load_theme_state(&theme, verifier)?;
    if !ctx.sys.is_dir(&plan.esp_root.join("EFI")).unwrap_or(false) {
        return Err(ThemeError::new(format!(
            "no EFI folder in {}",
            plan.esp_root.display()
        )));
    }
    let dir = plan.esp_root.join("EFI").join(DIR_NAME);
    let found = native_files(&theme, efi, &plan.entries)?;
    refuse_links(&plan.esp_root, &dir, &found)?;
    install_files(ctx, &dir, &found, || ensure_linux_boot_entry(ctx, plan))
}

/// Root writes below `EFI/ghoul`: no part of that path that already exists may be a link, or the files
/// would land wherever the link points (the plan file and the folders are the invoking user's to swap).
fn refuse_links(esp_root: &Path, dir: &Path, found: &[NativeFile]) -> Result<()> {
    let mut checked = vec![esp_root.join("EFI"), dir.to_path_buf()];
    for file in found {
        let mut path = destination(dir, &file.relative);
        while path != dir && path.starts_with(dir) {
            checked.push(path.clone());
            path.pop();
        }
    }
    for path in checked {
        if std::fs::symlink_metadata(&path).is_ok_and(|info| info.file_type().is_symlink()) {
            return Err(ThemeError::new(format!(
                "{} is a link, refusing to write through it",
                path.display()
            )));
        }
    }
    Ok(())
}

/// A firmware entry for the loader, unless one on this partition exists: `efibootmgr --create`
/// puts the new entry first in the boot order.
fn ensure_linux_boot_entry(ctx: &Ctx, plan: &NativePlan) -> Result<()> {
    let listing = run_required(ctx.runner, &["efibootmgr", "-v"])?;
    let existing = crate::adapt::parse_efibootmgr(&listing).unwrap_or_default();
    if existing.iter().any(|e| {
        e.loader_path.eq_ignore_ascii_case(LOADER_PATH)
            && e.partuuid.eq_ignore_ascii_case(&plan.esp_partuuid)
    }) {
        return Ok(());
    }
    let (disk, part) = split_partition_device(&plan.esp_device)
        .ok_or_else(|| ThemeError::new("the EFI partition is not valid"))?;
    run_required(
        ctx.runner,
        &[
            "efibootmgr",
            "--create",
            "--disk",
            &disk,
            "--part",
            &part.to_string(),
            "--label",
            FIRMWARE_LABEL,
            "--loader",
            LOADER_PATH,
        ],
    )
    .map(|_| ())
}
