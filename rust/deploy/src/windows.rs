//! Installing from Windows: ESP listing and mounting, firmware and architecture checks, `bcdedit`,
//! BitLocker, the pinned rEFInd download, installing and removing rEFInd, the theme install and the
//! UAC re-run. Every probe goes through `System`, every command through `Runner`.

use crate::adapt::{self, FileTransaction};
use crate::detect::{powershell, windows_secure_boot_enabled};
use crate::files::{self, ImageVerifier, THEME_NAME};
use crate::linux::{REFIND_DOWNLOAD, detail_of};
use crate::native::{self, BootChoice, BootManager};
use crate::plan::subscript;
use crate::refind::find_refind_dir;
use crate::sys::{
    CommandOutput, Ctx, Result, Runner, System, SystemExt, ThemeError, from_port, io_text,
};
use crate::util::{json_dumps, list2cmdline, ps_quote, py_repr, resolve, sha256_bytes, win_drive};
use regex::Regex;
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};

pub const ESP_GPT_TYPE: &str = "{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}";
pub const REFIND_VERSION: &str = "0.14.2";
pub const REFIND_ZIP_SHA256: &str =
    "410c7828c4fec2f2179bd956073522415831d27c00416381b8f71153c190a311";
pub const REFIND_ZIP_URLS: [&str; 2] = [
    "https://downloads.sourceforge.net/project/refind/0.14.2/refind-bin-0.14.2.zip",
    "https://sourceforge.net/projects/refind/files/0.14.2/refind-bin-0.14.2.zip/download",
];
pub const REFIND_ZIP_MAX_BYTES: usize = 32_000_000;
pub const REFIND_MARKER: &str = "ghoul-cyber-refind.json";
pub const BITLOCKER_PAUSE_REBOOTS: u32 = 2;

pub fn windows_esp_script() -> String {
    format!(
        r"
$ErrorActionPreference = 'Stop'
Get-Partition | Where-Object {{ $_.GptType -eq '{ESP_GPT_TYPE}' }} |
  Sort-Object {{ -not $_.IsSystem }} |
  ForEach-Object {{ '{{0}}:{{1}}:{{2}}' -f $_.DiskNumber, $_.PartitionNumber, ($_.DriveLetter -replace '\x00','') }}
"
    )
}

/// Prints none / off / paused. The CIM class is used instead of manage-bde, whose output is translated.
const WINDOWS_BITLOCKER_PAUSE: &str = r#"
$ErrorActionPreference = 'Stop'
try {
  $v = Get-CimInstance -Namespace root/cimv2/security/microsoftvolumeencryption `
    -ClassName Win32_EncryptableVolume -Filter "DriveLetter='$env:SystemDrive'"
} catch {
  # Windows editions without BitLocker have no such namespace/class; any other
  # failure means the state is unknown, and then the boot chain is not touched.
  if ("$($_.Exception.NativeErrorCode)" -in 'InvalidNamespace','InvalidClass','NotFound') { 'none'; exit 0 }
  throw
}
if (-not $v) { 'none'; exit 0 }
$s = Invoke-CimMethod -InputObject $v -MethodName GetProtectionStatus
if ($s.ReturnValue -ne 0) { throw ('GetProtectionStatus returned 0x{0:X}' -f $s.ReturnValue) }
if ($s.ProtectionStatus -eq 0) { 'off'; exit 0 }
$r = Invoke-CimMethod -InputObject $v -MethodName DisableKeyProtectors -Arguments @{DisableCount = [uint32]%d}
if ($r.ReturnValue -ne 0) { throw ('DisableKeyProtectors returned 0x{0:X}' -f $r.ReturnValue) }
'paused'
"#;

pub fn windows_bitlocker_pause_script() -> String {
    WINDOWS_BITLOCKER_PAUSE.replace("%d", &BITLOCKER_PAUSE_REBOOTS.to_string())
}

fn bcd_guid() -> Regex {
    Regex::new(r"\{[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}\}").expect("valid pattern")
}

fn bcd_blocks(listing: &str) -> Vec<&str> {
    let split = Regex::new(r"\r?\n[ \t]*\r?\n").expect("valid pattern");
    split
        .split(listing)
        .filter(|b| !b.trim().is_empty())
        .collect()
}

/// `line.split(None, 1)[-1].strip().casefold()`.
fn line_value(line: &str) -> String {
    let trimmed = line.trim_start();
    let value = match trimmed.find(char::is_whitespace) {
        Some(i) => trimmed[i..].trim_start(),
        None => trimmed,
    };
    value.trim().to_lowercase()
}

fn os_err(e: &io::Error) -> ThemeError {
    ThemeError::new(io_text(e))
}

/// `list_windows_esps`: (disk, partition, current drive letter or ""); the ESP this Windows started
/// from comes first.
pub fn list_windows_esps(runner: &dyn Runner) -> Result<Vec<(i64, i64, String)>> {
    let result = powershell(&windows_esp_script(), runner).map_err(|e| os_err(&e))?;
    if result.code != 0 {
        return Err(ThemeError::new(format!(
            "cannot list EFI partitions: {}",
            detail_of(&result)
        )));
    }
    let mut esps = Vec::new();
    for line in result.stdout.lines() {
        let parts: Vec<&str> = line.trim().split(':').collect();
        let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        if parts.len() == 3
            && digits(parts[0])
            && digits(parts[1])
            && let (Ok(disk), Ok(part)) = (parts[0].parse(), parts[1].parse())
        {
            esps.push((disk, part, parts[2].trim().to_string()));
        }
    }
    Ok(esps)
}

/// `mounted_windows_esps`: the root of every EFI System Partition, each with a drive letter while
/// `body` runs; letters this call added are removed again afterwards, even on failure.
pub fn with_mounted_esps<T>(ctx: &Ctx, body: impl FnOnce(&[PathBuf]) -> Result<T>) -> Result<T> {
    if !ctx.sys.windows_is_admin() {
        return Err(ThemeError::new(
            "changing the EFI partition needs administrator rights",
        ));
    }
    let mut mounted: Vec<(i64, i64, String)> = Vec::new();
    let gathered = (|| -> Result<Vec<PathBuf>> {
        let mut roots = Vec::new();
        let mut free: Vec<char> = "ZYXWVUTSRQPONMLKJIHG"
            .chars()
            .filter(|l| !ctx.sys.drive_letter_in_use(*l))
            .collect();
        for (disk, part, letter) in list_windows_esps(ctx.runner)? {
            let mut letter = letter;
            if letter.is_empty() {
                if free.is_empty() {
                    return Err(ThemeError::new(
                        "no free drive letter to open the EFI partition",
                    ));
                }
                letter = free.remove(0).to_string();
                let script = format!(
                    "Add-PartitionAccessPath -DiskNumber {disk} -PartitionNumber {part} -AccessPath '{letter}:\\'"
                );
                let result = powershell(&script, ctx.runner).map_err(|e| os_err(&e))?;
                if result.code != 0 {
                    ctx.sys.println(&format!(
                        "skipping EFI partition {disk}/{part}: {}",
                        result.stderr.trim()
                    ));
                    continue;
                }
                mounted.push((disk, part, letter.clone()));
            }
            roots.push(ctx.sys.esp_root(&letter));
        }
        Ok(roots)
    })();
    let outcome = gathered.and_then(|roots| body(&roots));
    for (disk, part, letter) in &mounted {
        let script = format!(
            "Remove-PartitionAccessPath -DiskNumber {disk} -PartitionNumber {part} -AccessPath '{letter}:\\'"
        );
        let _ = powershell(&script, ctx.runner);
    }
    outcome
}

/// `windows_efi_arch`: the rEFInd binary suffix for this PC (x64, or aa64 on ARM laptops).
pub fn windows_efi_arch(sys: &dyn System) -> Result<&'static str> {
    // IMAGE_FILE_MACHINE_* values reported by IsWow64Process2: an emulated x64 process on a
    // Windows-on-ARM PC sees AMD64 in its environment, so the environment alone cannot tell.
    let real = match sys.native_machine().unwrap_or(0) {
        0x8664 => Some("x64"),
        0xAA64 => Some("aa64"),
        0x14C => Some("ia32"),
        _ => None,
    };
    if let Some(real) = real {
        return Ok(real);
    }
    let machine = sys
        .env("PROCESSOR_ARCHITEW6432")
        .filter(|v| !v.is_empty())
        .or_else(|| sys.env("PROCESSOR_ARCHITECTURE").filter(|v| !v.is_empty()))
        .unwrap_or_else(|| sys.machine())
        .to_uppercase();
    match machine.as_str() {
        "AMD64" | "X86_64" => Ok("x64"),
        "ARM64" => Ok("aa64"),
        "X86" => Ok("ia32"),
        _ => Err(ThemeError::new(format!(
            "rEFInd has no version for this processor ({machine})"
        ))),
    }
}

/// `_bcdedit`: the output of `bcdedit <args>`.
pub fn bcdedit(ctx: &Ctx, args: &[&str]) -> Result<String> {
    let root = PathBuf::from(
        ctx.sys
            .env("SystemRoot")
            .unwrap_or_else(|| r"C:\Windows".into()),
    );
    // 32-bit programs on 64-bit Windows would otherwise get SysWOW64, which has no bcdedit
    let sysnative = root.join("Sysnative").join("bcdedit.exe");
    let exe = if ctx.sys.is_file(&sysnative).unwrap_or(false) {
        sysnative
    } else {
        root.join("System32").join("bcdedit.exe")
    };
    let mut command = vec![exe.to_string_lossy().into_owned()];
    command.extend(args.iter().map(|a| (*a).to_string()));
    let result = ctx
        .runner
        .run(&command)
        .map_err(|e| ThemeError::new(format!("cannot run bcdedit: {}", io_text(&e))))?;
    if result.code != 0 {
        let detail = detail_of(&result);
        return Err(ThemeError::new(format!(
            "bcdedit {} failed: {}",
            args.join(" "),
            if detail.is_empty() {
                "no output".to_string()
            } else {
                detail
            }
        )));
    }
    Ok(result.stdout)
}

/// `entry_on_other_partition`: `entry` provably starts its loader from another partition than
/// `drive` (a copied or stale entry pointing at a different disk). When neither the drive letter nor
/// the volume device can be compared, the entry is left alone.
pub fn entry_on_other_partition(sys: &dyn System, listing: &str, entry: &str, drive: &str) -> bool {
    let Some(device) = sys.volume_device(drive).filter(|d| !d.is_empty()) else {
        return false;
    };
    let ours = [
        format!("partition={drive}").to_lowercase(),
        format!("partition={device}").to_lowercase(),
    ];
    let guid = bcd_guid();
    for block in bcd_blocks(listing) {
        let first = guid.find(block).map(|m| m.as_str().to_lowercase());
        if first.as_deref() != Some(entry) {
            continue;
        }
        let partitions: Vec<String> = block
            .lines()
            .map(line_value)
            .filter(|v| v.starts_with("partition="))
            .collect();
        return !partitions.is_empty() && !partitions.iter().any(|v| ours.contains(v));
    }
    false
}

/// `pause_bitlocker`: pause BitLocker for the next restarts before the boot chain changes (the TPM
/// measures every program on the boot path).
pub fn pause_bitlocker(ctx: &Ctx) -> Result<()> {
    let result = powershell(&windows_bitlocker_pause_script(), ctx.runner)
        .map_err(|e| ThemeError::new(format!("cannot run powershell: {}", io_text(&e))))?;
    let state = result
        .stdout
        .split_whitespace()
        .last()
        .unwrap_or("")
        .to_string();
    if result.code != 0 || !matches!(state.as_str(), "none" | "off" | "paused") {
        let detail = detail_of(&result);
        let chars: Vec<char> = detail.chars().collect();
        let tail: String = chars[chars.len().saturating_sub(300)..].iter().collect();
        return Err(ThemeError::new(format!(
            "could not pause BitLocker, so the boot chain was left unchanged (Windows would otherwise \
             ask for the recovery key): {}",
            if tail.is_empty() {
                "no output".to_string()
            } else {
                tail
            }
        )));
    }
    if state == "paused" {
        ctx.sys.println(&format!(
            "BitLocker paused for the next {BITLOCKER_PAUSE_REBOOTS} restarts - Windows turns it back on by itself"
        ));
    }
    Ok(())
}

/// One way to fetch a URL into a file (`_download_methods`).
#[derive(Clone, Debug)]
pub enum DownloadKind {
    /// The injected `Downloader`.
    Builtin,
    /// An external tool: its command line.
    Tool(Vec<String>),
}

/// `_download_methods`: (name, how) for every way to fetch `url` into `target` on this system. The
/// built-in downloader comes first. On Windows two fallbacks follow, both using Windows' own TLS
/// (Schannel): a fresh Windows fetches missing root certificates only when Schannel first needs one.
/// curl.exe ships with Windows 10 1803+; PowerShell uses the proxy configured in Windows together with
/// the current user's credentials (company networks).
pub fn download_methods(ctx: &Ctx, url: &str, target: &Path) -> Vec<(String, DownloadKind)> {
    let mut methods = vec![("built-in".to_string(), DownloadKind::Builtin)];
    if ctx.sys.platform() == "Windows" {
        let root = PathBuf::from(
            ctx.sys
                .env("SystemRoot")
                .unwrap_or_else(|| r"C:\Windows".into()),
        );
        let curl = root.join("System32").join("curl.exe");
        if ctx.sys.is_file(&curl).unwrap_or(false) {
            let command = [
                &curl.to_string_lossy(),
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--retry",
                "2",
                "--max-time",
                "300",
                "--max-filesize",
                &REFIND_ZIP_MAX_BYTES.to_string(),
                "--output",
                &target.to_string_lossy(),
                url,
            ]
            .map(String::from)
            .to_vec();
            methods.push(("curl.exe".into(), DownloadKind::Tool(command)));
        }
        let script = format!(
            "$ProgressPreference = 'SilentlyContinue'; \
             [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
             [System.Net.WebRequest]::DefaultWebProxy.Credentials = \
             [System.Net.CredentialCache]::DefaultNetworkCredentials; \
             Invoke-WebRequest -UseBasicParsing -TimeoutSec 120 -UserAgent 'Wget/1.21' \
             -Uri {} -OutFile {}",
            ps_quote(url),
            ps_quote(&target.to_string_lossy())
        );
        let command = [
            "powershell",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ]
        .map(String::from)
        .to_vec();
        methods.push(("PowerShell".into(), DownloadKind::Tool(command)));
    }
    methods
}

/// Runs one download method; the error is the text of the `OSError` the original raised.
pub fn run_download(
    ctx: &Ctx,
    name: &str,
    kind: &DownloadKind,
    url: &str,
    target: &Path,
) -> std::result::Result<(), String> {
    match kind {
        DownloadKind::Builtin => {
            let data = ctx
                .http
                .get(url, 60, REFIND_ZIP_MAX_BYTES + 1)
                .map_err(|e| io_text(&e))?;
            std::fs::write(target, data).map_err(|e| io_text(&e))
        }
        DownloadKind::Tool(command) => {
            let result = ctx
                .runner
                .run(command)
                .map_err(|e| format!("cannot run {name}: {}", io_text(&e)))?;
            if result.code != 0 {
                let text = detail_of(&result);
                let last = text.lines().last().map(String::from);
                return Err(last.unwrap_or_else(|| format!("{name} exited with {}", result.code)));
            }
            Ok(())
        }
    }
}

/// `fetch_refind_zip` with the pinned values as parameters (tests pin their own).
pub fn fetch_refind_zip_with(
    ctx: &Ctx,
    local: Option<&Path>,
    expected_sha256: &str,
    urls: &[&str],
) -> Result<Vec<u8>> {
    if let Some(local) = local {
        let data = std::fs::read(local).map_err(|e| {
            ThemeError::new(format!("cannot read {}: {}", local.display(), io_text(&e)))
        })?;
        let digest = sha256_bytes(&data);
        if digest != expected_sha256 {
            return Err(ThemeError::new(format!(
                "{} is not the official refind-bin-{REFIND_VERSION}.zip (SHA-256 {digest}); nothing was changed",
                local.display()
            )));
        }
        return Ok(data);
    }
    ctx.sys
        .println(&format!("downloading rEFInd {REFIND_VERSION}..."));
    let mut failures: Vec<String> = Vec::new();
    let work = crate::util::TempDir::new("ghoul-cyber-dl-").map_err(|e| os_err(&e))?;
    let target = work.path().join("refind-bin.zip");
    for url in urls {
        for (name, kind) in download_methods(ctx, url, &target) {
            let _ = std::fs::remove_file(&target);
            let fetched = run_download(ctx, &name, &kind, url, &target)
                .and_then(|()| std::fs::read(&target).map_err(|e| io_text(&e)));
            let data = match fetched {
                Ok(data) => data,
                Err(exc) => {
                    failures.push(format!("{name} {url}: {exc}"));
                    continue;
                }
            };
            if data.len() <= REFIND_ZIP_MAX_BYTES && sha256_bytes(&data) == expected_sha256 {
                if !failures.is_empty() {
                    ctx.sys.println(&format!("downloaded with {name}"));
                }
                return Ok(data);
            }
            failures.push(format!(
                "{name} {url}: not the official file ({} bytes)",
                data.len()
            ));
        }
    }
    Err(ThemeError::new(format!(
        "cannot download rEFInd - check the internet connection, or download refind-bin-{REFIND_VERSION}.zip \
         yourself ({REFIND_DOWNLOAD}) and pass it with --refind-zip. Nothing was changed. Details: {}",
        failures.join(" | ")
    )))
}

/// `fetch_refind_zip`: the official refind-bin zip, from `local` or downloaded, checksum-verified.
/// Every source and every method is tried until one returns the file with the pinned SHA-256.
pub fn fetch_refind_zip(ctx: &Ctx, local: Option<&Path>) -> Result<Vec<u8>> {
    fetch_refind_zip_with(ctx, local, REFIND_ZIP_SHA256, &REFIND_ZIP_URLS)
}

/// `refind_files_from_zip`: what rEFInd needs on a Windows-only PC, keyed by path inside EFI/refind.
pub fn refind_files_from_zip(data: &[u8], arch: &str) -> Result<Vec<(String, Vec<u8>)>> {
    use std::io::Read;
    let binary = format!("refind_{arch}.efi");
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut put = |name: String, content: Vec<u8>| match files.iter_mut().find(|(n, _)| *n == name)
    {
        Some(slot) => slot.1 = content,
        None => files.push((name, content)),
    };
    let damaged =
        |e: &dyn std::fmt::Display| ThemeError::new(format!("the rEFInd archive is damaged: {e}"));
    let mut archive = zip::ZipArchive::new(io::Cursor::new(data)).map_err(|e| damaged(&e))?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| damaged(&e))?;
        let name = entry.name().to_string();
        let parts: Vec<&str> = name
            .split('/')
            .filter(|p| !p.is_empty() && *p != ".")
            .collect();
        if entry.is_dir() || parts.len() < 3 || parts[1] != "refind" || parts.contains(&"..") {
            continue;
        }
        let inner = parts[2..].join("/");
        let wanted = if inner == binary || parts[2] == "icons" {
            Some(inner)
        } else if inner == "refind.conf-sample" {
            Some("refind.conf".to_string())
        } else {
            None
        };
        if let Some(key) = wanted {
            let mut content = Vec::new();
            entry.read_to_end(&mut content).map_err(|e| damaged(&e))?;
            put(key, content);
        }
    }
    if !files.iter().any(|(n, _)| *n == binary) || !files.iter().any(|(n, _)| n == "refind.conf") {
        return Err(ThemeError::new(format!(
            "the rEFInd archive has no {binary} or refind.conf-sample"
        )));
    }
    Ok(files)
}

fn tree_size(root: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.metadata() {
                Ok(m) if m.is_dir() => total += tree_size(&path),
                Ok(m) if m.is_file() => total += m.len(),
                _ => {}
            }
        }
    }
    total
}

/// `_refind_marker_loader`.
pub fn refind_marker_loader(refind_dir: &Path) -> Result<String> {
    let marker = refind_dir.join(REFIND_MARKER);
    let damaged = |why: String| ThemeError::new(format!("damaged {}: {why}", marker.display()));
    let raw = std::fs::read(&marker).map_err(|e| damaged(io_text(&e)))?;
    let data: Value = serde_json::from_slice(&raw).map_err(|e| damaged(e.to_string()))?;
    let loader = subscript(&data, "loader").map_err(damaged)?;
    let shape = Regex::new(r"^\\EFI\\refind\\refind_\w+\.efi\z").expect("valid pattern");
    match loader {
        Value::String(text) if shape.is_match(text) => Ok(text.clone()),
        Value::String(text) => Err(ThemeError::new(format!(
            "unexpected loader in {}: {}",
            marker.display(),
            py_repr(text)
        ))),
        other => Err(ThemeError::new(format!(
            "unexpected loader in {}: {other}",
            marker.display()
        ))),
    }
}

/// `_secure_boot_off_hint`: pause BitLocker and tell the user how to turn Secure Boot off (turning it
/// off changes what the TPM measures as well).
fn secure_boot_off_hint(ctx: &Ctx, dry_run: bool, then: &str) -> String {
    let mut paused =
        "Turn BitLocker off for a moment yourself first if this PC uses it. ".to_string();
    if !dry_run {
        match pause_bitlocker(ctx) {
            Ok(()) => paused.clear(),
            Err(exc) => ctx.sys.println(&exc.message),
        }
    }
    let then = if then.is_empty() {
        String::new()
    } else {
        format!(" and {then}")
    };
    format!(
        "{paused}Turn Secure Boot off in the BIOS/UEFI settings{then}. To open those settings, restart with: \
         shutdown /r /fw /t 0"
    )
}

/// `ensure_refind_boot_entry`: make the firmware start the rEFInd this program installed before
/// Windows. Windows Boot Manager stays untouched as the next entry. `boot_chain_changed`:
/// `install_refind_windows` just wrote the files, so it has already checked Secure Boot and paused
/// BitLocker.
pub fn ensure_refind_boot_entry(
    ctx: &Ctx,
    refind_dir: &Path,
    dry_run: bool,
    boot_chain_changed: bool,
) -> Result<()> {
    let loader = refind_marker_loader(refind_dir)?;
    let listing = bcdedit(ctx, &["/enum", "firmware", "/v"])?;
    let entry = adapt::find_firmware_entry(&listing, &loader)?;
    let drive = win_drive(&refind_dir.to_string_lossy());
    let stale = entry
        .as_deref()
        .is_some_and(|e| entry_on_other_partition(ctx.sys, &listing, e, &drive));
    // a re-run: Secure Boot may have been turned back on since the install
    let secure_boot = if boot_chain_changed {
        None
    } else {
        windows_secure_boot_enabled(ctx.sys, ctx.runner)
    };
    let first = adapt::firmware_display_order(&listing)?.into_iter().next();
    if entry.is_some() && !stale && first == entry {
        ctx.sys.println("rEFInd is the first boot entry");
        if secure_boot == Some(true) {
            ctx.sys.println(&format!(
                "Secure Boot is ON, so rEFInd (not signed by Microsoft) will not start. {}",
                secure_boot_off_hint(ctx, dry_run, "")
            ));
        }
        return Ok(());
    }
    if !boot_chain_changed {
        if secure_boot == Some(true) {
            return Err(ThemeError::new(format!(
                "Secure Boot is ON, so rEFInd (not signed by Microsoft) would not start. The boot order was \
                 not changed. {}",
                secure_boot_off_hint(ctx, dry_run, "run the installer again")
            )));
        }
        if secure_boot.is_none() {
            ctx.sys.println(
                "could not read the Secure Boot state; if the PC starts Windows directly after the restart, \
                 turn Secure Boot off in the BIOS/UEFI settings",
            );
        }
    }
    if dry_run {
        ctx.sys.println("dry run: would pause BitLocker and put a 'rEFInd' boot entry before Windows Boot Manager");
        return Ok(());
    }
    if !boot_chain_changed {
        pause_bitlocker(ctx)?;
    }
    put_boot_entry_first(ctx, "rEFInd", &loader, &drive, entry, stale)?;
    ctx.sys
        .println("rEFInd added to the boot menu before Windows Boot Manager");
    Ok(())
}

/// The `bcdedit` steps both boot managers share: create the firmware entry `description` for
/// `loader` unless `entry` exists (a stale one is pointed at `drive`), then put it first in the
/// display order. A failure deletes the entry this call created.
fn put_boot_entry_first(
    ctx: &Ctx,
    description: &str,
    loader: &str,
    drive: &str,
    entry: Option<String>,
    stale: bool,
) -> Result<()> {
    let mut created: Option<String> = None;
    let attempt = (|| -> Result<()> {
        let mut entry = entry.clone();
        let partition = format!("partition={drive}");
        if entry.is_none() {
            let reply = bcdedit(ctx, &["/copy", "{bootmgr}", "/d", description])?;
            let id = bcd_guid().find(&reply).map(|m| m.as_str().to_lowercase());
            let Some(id) = id else {
                return Err(ThemeError::new(format!(
                    "bcdedit did not report the new boot entry: {}",
                    reply.trim()
                )));
            };
            created = Some(id.clone());
            entry = Some(id.clone());
            bcdedit(ctx, &["/set", &id, "device", &partition])?;
            bcdedit(ctx, &["/set", &id, "path", loader])?;
        } else if stale {
            // the entry was left by another disk/clone: point it at this installation
            bcdedit(
                ctx,
                &[
                    "/set",
                    entry.as_deref().unwrap_or_default(),
                    "device",
                    &partition,
                ],
            )?;
        }
        bcdedit(
            ctx,
            &[
                "/set",
                "{fwbootmgr}",
                "displayorder",
                entry.as_deref().unwrap_or_default(),
                "/addfirst",
            ],
        )?;
        Ok(())
    })();
    if let Err(exc) = attempt {
        if let Some(id) = created
            && let Err(delete) = bcdedit(ctx, &["/delete", &id])
        {
            ctx.sys.println(&format!(
                "could not remove the half-created boot entry {id} ({delete}); remove it yourself in an \
                 administrator console: bcdedit /delete {id}"
            ));
        }
        return Err(exc);
    }
    Ok(())
}

/// `ensure_refind_boot_entry` for the native boot manager: the firmware starts `EFI/ghoul` before
/// Windows Boot Manager. The files were just written (BitLocker is paused, Secure Boot is off).
fn ensure_native_boot_entry(ctx: &Ctx, dir: &Path) -> Result<()> {
    let listing = bcdedit(ctx, &["/enum", "firmware", "/v"])?;
    let entry = adapt::find_firmware_entry(&listing, native::LOADER_PATH)?;
    let drive = win_drive(&dir.to_string_lossy());
    let stale = entry
        .as_deref()
        .is_some_and(|e| entry_on_other_partition(ctx.sys, &listing, e, &drive));
    let first = adapt::firmware_display_order(&listing)?.into_iter().next();
    if entry.is_some() && !stale && first == entry {
        ctx.sys
            .println("native boot manager is the first boot entry");
        return Ok(());
    }
    put_boot_entry_first(
        ctx,
        native::FIRMWARE_LABEL,
        native::LOADER_PATH,
        &drive,
        entry,
        stale,
    )?;
    ctx.sys
        .println("native boot manager added to the boot menu before Windows Boot Manager");
    Ok(())
}

/// `install_theme_windows` for the native boot manager: `EFI/ghoul` on the ESP that holds Windows
/// Boot Manager, then a firmware entry in front of it. Same guarantees as the rEFInd install: nothing
/// is written when Secure Boot is on or BitLocker cannot be paused, and a failure rolls everything
/// back. `verifier` `None` checks the recorded hashes only (the elevated child).
pub fn install_native_windows(
    ctx: &Ctx,
    theme_source: &Path,
    efi: Option<&[u8]>,
    dry_run: bool,
    verifier: Option<&dyn ImageVerifier>,
) -> Result<PathBuf> {
    let sys = ctx.sys;
    let efi = efi.ok_or_else(|| ThemeError::new(native::NO_IMAGE))?;
    files::load_theme_state(theme_source, verifier)?;
    if sys.windows_firmware_is_uefi() == Some(false) {
        return Err(ThemeError::new(
            "this PC starts in legacy BIOS mode; the native boot manager works only with UEFI. \
             Nothing was changed",
        ));
    }
    if !windows_efi_arch(sys).is_ok_and(|arch| arch == "x64") {
        return Err(ThemeError::new(native::NOT_X64));
    }
    let secure_boot = windows_secure_boot_enabled(sys, ctx.runner);
    if secure_boot.is_none() {
        sys.println(
            "could not read the Secure Boot state; if the PC starts Windows directly after the restart, turn \
             Secure Boot off in the BIOS/UEFI settings",
        );
    }
    if secure_boot == Some(true) {
        return Err(ThemeError::new(format!(
            "Secure Boot is ON, so the native boot manager (not signed by Microsoft) would not start. \
             Nothing on the EFI partition was changed. {}",
            secure_boot_off_hint(ctx, dry_run, "click Install again")
        )));
    }
    let found = native::native_files(theme_source, efi, &[])?;
    with_mounted_esps(ctx, |roots| {
        if roots.is_empty() {
            return Err(ThemeError::new(
                "no EFI system partition was found on this PC",
            ));
        }
        let holds_windows = |r: &&PathBuf| {
            sys.is_file(
                &r.join("EFI")
                    .join("Microsoft")
                    .join("Boot")
                    .join("bootmgfw.efi"),
            )
            .unwrap_or(false)
        };
        let root = roots.iter().find(holds_windows).unwrap_or(&roots[0]);
        let dir = root.join("EFI").join(native::DIR_NAME);
        if dry_run {
            sys.println(&format!(
                "dry run: would copy the native boot manager and the theme to {}, pause BitLocker and \
                 put a '{}' boot entry before Windows Boot Manager",
                dir.display(),
                native::FIRMWARE_LABEL
            ));
            return Ok(dir);
        }
        let needed: u64 = found
            .iter()
            .map(|f| match &f.source {
                native::Source::Bytes(b) => b.len() as u64,
                native::Source::Copy(p) => std::fs::metadata(p).map_or(0, |m| m.len()),
            })
            .sum::<u64>()
            + 1_000_000;
        let free = sys.disk_free(root).map_err(|e| os_err(&e))?;
        if free < needed {
            return Err(ThemeError::new(format!(
                "the EFI partition has {} MB free, the native boot manager and the theme need {} MB - \
                 pick a lower resolution and try again. Nothing was changed",
                free / 1_000_000,
                needed / 1_000_000
            )));
        }
        pause_bitlocker(ctx)?;
        sys.println(&format!(
            "installing the native boot manager to {}",
            dir.display()
        ));
        native::install_files(ctx, &dir, &found, || ensure_native_boot_entry(ctx, &dir))?;
        Ok(dir)
    })
}

/// Replaces `fetch_refind_zip` (tests; the real call downloads).
pub type FetchZipFn<'a> = dyn Fn(Option<&Path>) -> Result<Vec<u8>> + 'a;

/// How the zip is obtained and what to do with it (`install_refind_windows`' keyword arguments).
#[derive(Default)]
pub struct WindowsInstallOptions<'a> {
    pub refind_zip: Option<&'a Path>,
    pub extra_bytes: u64,
    pub dry_run: bool,
    /// Replaces `fetch_refind_zip` (tests; the real call downloads).
    pub fetch: Option<&'a FetchZipFn<'a>>,
}

/// `install_refind_windows`: put rEFInd on the ESP that holds Windows Boot Manager and boot it first.
pub fn install_refind_windows(
    ctx: &Ctx,
    esp_roots: &[PathBuf],
    options: &WindowsInstallOptions,
) -> Result<PathBuf> {
    let sys = ctx.sys;
    if sys.windows_firmware_is_uefi() == Some(false) {
        return Err(ThemeError::new(
            "this PC starts in legacy BIOS mode; rEFInd works only with UEFI. Nothing was changed",
        ));
    }
    let secure_boot = windows_secure_boot_enabled(sys, ctx.runner);
    if secure_boot.is_none() {
        sys.println(
            "could not read the Secure Boot state; if the PC starts Windows directly after the restart, turn \
             Secure Boot off in the BIOS/UEFI settings",
        );
    }
    if secure_boot == Some(true) {
        return Err(ThemeError::new(format!(
            "Secure Boot is ON, so rEFInd (not signed by Microsoft) would not start. Nothing on the EFI \
             partition was changed. {}",
            secure_boot_off_hint(ctx, options.dry_run, "click Install again")
        )));
    }
    if esp_roots.is_empty() {
        return Err(ThemeError::new(
            "no EFI system partition was found on this PC",
        ));
    }
    let arch = windows_efi_arch(sys)?;
    let holds_windows = |r: &&PathBuf| {
        sys.is_file(
            &r.join("EFI")
                .join("Microsoft")
                .join("Boot")
                .join("bootmgfw.efi"),
        )
        .unwrap_or(false)
    };
    let root = esp_roots
        .iter()
        .find(holds_windows)
        .unwrap_or(&esp_roots[0]);
    let target = root.join("EFI").join("refind");
    let ours = sys.is_file(&target.join(REFIND_MARKER)).unwrap_or(false);
    if sys.path_exists(&target)
        && !ours
        && !sys.list_dir(&target).map_err(|e| os_err(&e))?.is_empty()
    {
        return Err(ThemeError::new(format!(
            "{} exists but holds no working rEFInd; move it away and try again",
            target.display()
        )));
    }
    if options.dry_run {
        sys.println(&format!(
            "dry run: would download rEFInd {REFIND_VERSION} (SHA-256 checked), copy it to {}, pause BitLocker \
             and put a 'rEFInd' boot entry before Windows Boot Manager",
            target.display()
        ));
        return Ok(target);
    }
    let data = match options.fetch {
        Some(fetch) => fetch(options.refind_zip)?,
        None => fetch_refind_zip(ctx, options.refind_zip)?,
    };
    let files = refind_files_from_zip(&data, arch)?;
    let needed: u64 =
        files.iter().map(|(_, c)| c.len() as u64).sum::<u64>() + options.extra_bytes + 1_000_000;
    let free = sys.disk_free(root).map_err(|e| os_err(&e))?;
    if free < needed {
        return Err(ThemeError::new(format!(
            "the EFI partition has {} MB free, rEFInd and the theme need {} MB - pick a lower resolution and \
             try again. Nothing was changed",
            free / 1_000_000,
            needed / 1_000_000
        )));
    }
    // The binary is part of the measured boot chain, whether or not the firmware entry needs changing
    // afterwards; an unreadable BitLocker state stops here.
    pause_bitlocker(ctx)?;
    sys.println(&format!(
        "installing rEFInd {REFIND_VERSION} to {}",
        target.display()
    ));
    let created = !sys.path_exists(&target);
    let written = (|| -> Result<()> {
        for (name, content) in &files {
            let mut destination = target.clone();
            destination.extend(name.split('/'));
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent).map_err(|e| os_err(&e))?;
            }
            std::fs::write(&destination, content).map_err(|e| os_err(&e))?;
        }
        let (y, mo, d, h, mi, s) = sys.now();
        let marker = json!({"version": REFIND_VERSION, "loader": format!("\\EFI\\refind\\refind_{arch}.efi"),
                            "installed": format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}")});
        std::fs::write(
            target.join(REFIND_MARKER),
            format!("{}\n", json_dumps(&marker, 2, false)),
        )
        .map_err(|e| os_err(&e))?;
        ensure_refind_boot_entry(ctx, &target, false, true)
    })();
    if let Err(exc) = written {
        if created {
            let _ = sys.remove_dir_all(&target);
            if sys.path_exists(&target) {
                sys.println(&format!(
                    "could not remove {}; delete that folder yourself (administrator console), otherwise the \
                     next install stops at it",
                    target.display()
                ));
            }
        }
        return Err(exc);
    }
    Ok(target)
}

/// `remove_refind_windows`: undo `install_refind_windows`: boot entry and EFI/refind (theme included).
pub fn remove_refind_windows(ctx: &Ctx, dry_run: bool) -> Result<()> {
    with_mounted_esps(ctx, |roots| {
        let targets: Vec<PathBuf> = roots
            .iter()
            .map(|r| r.join("EFI").join("refind"))
            .filter(|t| ctx.sys.is_file(&t.join(REFIND_MARKER)).unwrap_or(false))
            .collect();
        if targets.is_empty() {
            return Err(ThemeError::new(
                "no rEFInd installed by this program was found; nothing was changed",
            ));
        }
        for target in targets {
            let loader = refind_marker_loader(&target)?;
            let listing = bcdedit(ctx, &["/enum", "firmware", "/v"])?;
            let entry = adapt::find_firmware_entry(&listing, &loader)?;
            if dry_run {
                ctx.sys.println(&format!(
                    "dry run: would remove the 'rEFInd' boot entry and {}",
                    target.display()
                ));
                continue;
            }
            if let Some(entry) = entry {
                if adapt::firmware_display_order(&listing)?.first() == Some(&entry) {
                    pause_bitlocker(ctx)?;
                }
                bcdedit(ctx, &["/delete", &entry])?;
            }
            ctx.sys.remove_dir_all(&target).map_err(|e| os_err(&e))?;
            ctx.sys.println(&format!(
                "rEFInd removed from {}; the PC starts Windows directly again",
                target.display()
            ));
        }
        Ok(())
    })
}

/// What `EFI/ghoul` on an ESP is, for the removal.
enum NativeDir {
    Absent,
    /// Holds what the native install writes: the loader, the `theme.conf` and the theme's
    /// `install-state.json` (format 1), all regular files, none of them (nor the folder) a link.
    Owned,
    Foreign,
}

fn is_link(info: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    let attributes = std::os::windows::fs::MetadataExt::file_attributes(info);
    #[cfg(not(windows))]
    let attributes = 0;
    is_link_like(info.file_type().is_symlink(), attributes)
}

fn native_dir_state(dir: &Path) -> NativeDir {
    let info = match std::fs::symlink_metadata(dir) {
        Ok(info) => info,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return NativeDir::Absent,
        Err(_) => return NativeDir::Foreign,
    };
    if is_link(&info) || !info.is_dir() {
        return NativeDir::Foreign;
    }
    let regular = |relative: &str| {
        let mut path = dir.to_path_buf();
        path.extend(relative.split('/'));
        std::fs::symlink_metadata(&path).is_ok_and(|info| info.is_file() && !is_link(&info))
    };
    let state = format!("themes/{THEME_NAME}/install-state.json");
    let formatted = regular(&state)
        && std::fs::read(
            dir.join("themes")
                .join(THEME_NAME)
                .join("install-state.json"),
        )
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .is_some_and(|state| state.get("format_version").and_then(Value::as_i64) == Some(1));
    if regular(native::LOADER_NAME) && regular("theme.conf") && formatted {
        NativeDir::Owned
    } else {
        NativeDir::Foreign
    }
}

/// `--remove-native`: undo `install_native_windows`: the firmware entry and `EFI/ghoul`. A folder that
/// does not hold what the install writes is not touched (nothing is changed then), and a folder that
/// is already gone does not stop the entry from being removed.
pub fn remove_native_windows(ctx: &Ctx, dry_run: bool) -> Result<()> {
    with_mounted_esps(ctx, |roots| {
        let mut owned: Vec<PathBuf> = Vec::new();
        for root in roots {
            let efi = root.join("EFI");
            if std::fs::symlink_metadata(&efi).is_ok_and(|info| is_link(&info)) {
                return Err(ThemeError::new(format!(
                    "{} is a link, refusing to write through it",
                    efi.display()
                )));
            }
            let dir = efi.join(native::DIR_NAME);
            match native_dir_state(&dir) {
                NativeDir::Absent => {}
                NativeDir::Owned => owned.push(dir),
                NativeDir::Foreign => {
                    return Err(ThemeError::new(format!(
                        "{} was not installed by this program; nothing was changed",
                        dir.display()
                    )));
                }
            }
        }
        let listing = bcdedit(ctx, &["/enum", "firmware", "/v"])?;
        let entry = adapt::find_firmware_entry(&listing, native::LOADER_PATH)?;
        if owned.is_empty() && entry.is_none() {
            return Err(ThemeError::new(
                "no native boot manager installed by this program was found; nothing was changed",
            ));
        }
        if dry_run {
            let mut what: Vec<String> = Vec::new();
            if entry.is_some() {
                what.push(format!("the '{}' boot entry", native::FIRMWARE_LABEL));
            }
            what.extend(owned.iter().map(|dir| dir.display().to_string()));
            ctx.sys
                .println(&format!("dry run: would remove {}", what.join(" and ")));
            return Ok(());
        }
        if let Some(entry) = &entry {
            if adapt::firmware_display_order(&listing)?.first() == Some(entry) {
                pause_bitlocker(ctx)?;
            }
            bcdedit(ctx, &["/delete", entry])?;
        }
        for dir in &owned {
            ctx.sys.remove_dir_all(dir).map_err(|e| os_err(&e))?;
            ctx.sys.println(&format!(
                "native boot manager removed from {}; the PC starts Windows directly again",
                dir.display()
            ));
        }
        if owned.is_empty() {
            ctx.sys.println(&format!(
                "the '{}' boot entry was removed (its folder was already gone); the PC starts \
                 Windows directly again",
                native::FIRMWARE_LABEL
            ));
        }
        Ok(())
    })
}

/// `run_windows_remove` for `--remove-native` (and `--remove-refind` as well when both are given):
/// the same elevated child, told which removals to do.
pub fn run_windows_remove_native(
    ctx: &Ctx,
    dry_run: bool,
    self_exe: &Path,
    also_refind: bool,
) -> Result<()> {
    if ctx.sys.platform() != "Windows" {
        return Err(ThemeError::new(
            "--remove-native is for Windows; on Linux delete EFI/ghoul on the EFI partition and the \
             Ghoul Cyber boot entry (efibootmgr -B -b <number>) yourself",
        ));
    }
    if ctx.sys.windows_is_admin() {
        remove_native_windows(ctx, dry_run)?;
        if also_refind {
            remove_refind_windows(ctx, dry_run)?;
        }
        Ok(())
    } else {
        let mut arguments = vec![
            "--_windows-remove".to_string(),
            "--remove-native".to_string(),
        ];
        if also_refind {
            arguments.push("--remove-refind".into());
        }
        run_elevated(ctx, self_exe, &arguments, dry_run)
    }
}

fn finish_theme_install(
    ctx: &Ctx,
    theme_source: &Path,
    refind_dir: &Path,
    dry_run: bool,
) -> Result<PathBuf> {
    if dry_run {
        ctx.sys.println(&format!(
            "dry run: would copy the theme to {} and activate it in refind.conf",
            refind_dir.join("themes").join(THEME_NAME).display()
        ));
        return Ok(refind_dir.to_path_buf());
    }
    // before the first file is written: a stray marker line would make the later rewrite delete lines
    if let Ok(raw) = std::fs::read(refind_dir.join("refind.conf")) {
        adapt::check_managed_markers(&raw)?;
    }
    let mut transaction = FileTransaction::new().map_err(from_port)?;
    let attempt = (|| -> Result<()> {
        files::copy_owned_theme(theme_source, refind_dir, &mut transaction)?;
        let config_path = refind_dir.join("refind.conf");
        let original = std::fs::read(&config_path).map_err(|e| os_err(&e))?;
        let updated = adapt::update_managed_config(&original)?;
        if updated != original {
            let (y, mo, d, h, mi, s) = ctx.sys.now();
            let backup = refind_dir.join(format!(
                "refind.conf.ghoul-cyber-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.bak"
            ));
            transaction
                .write_bytes(config_path, updated, Some(backup))
                .map_err(from_port)?;
        }
        transaction.commit().map_err(from_port)
    })();
    if let Err(exc) = attempt {
        transaction.rollback().map_err(from_port)?;
        return Err(exc);
    }
    ctx.sys
        .println("ghoul-cyber installed and activated in rEFInd");
    Ok(refind_dir.to_path_buf())
}

/// `install_theme_windows`: copy a built theme into rEFInd on an ESP and activate it. Same guarantees
/// as on Linux: only owned files are written, refind.conf gets a timestamped backup, and any failure
/// rolls every file back. Without a rEFInd on any ESP, rEFInd itself is installed first.
/// `verifier` `None` checks the recorded hashes only (the elevated child, after the invoking user has
/// validated the pixels).
pub fn install_theme_windows(
    ctx: &Ctx,
    theme_source: &Path,
    refind_dir: Option<&Path>,
    options: &WindowsInstallOptions,
    verifier: Option<&dyn ImageVerifier>,
) -> Result<PathBuf> {
    files::load_theme_state(theme_source, verifier)?;
    let Some(explicit) = refind_dir else {
        return with_mounted_esps(ctx, |roots| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            for root in roots {
                candidates.push(root.join("EFI").join("refind"));
                candidates.push(root.join("EFI").join("BOOT"));
                let mut others: Vec<PathBuf> = ctx
                    .sys
                    .list_dir(&root.join("EFI"))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|n| root.join("EFI").join(n))
                    .filter(|p| ctx.sys.is_dir(p).unwrap_or(false))
                    .collect();
                others.sort();
                candidates.extend(others);
            }
            let found = match find_refind_dir(ctx.sys, None, &candidates) {
                Ok(dir) => {
                    ctx.sys
                        .println(&format!("rEFInd found in: {}", dir.display()));
                    if ctx.sys.is_file(&dir.join(REFIND_MARKER)).unwrap_or(false) {
                        ensure_refind_boot_entry(ctx, &dir, options.dry_run, false)?;
                    }
                    dir
                }
                Err(_) => {
                    ctx.sys
                        .println("rEFInd is not installed yet - installing it first");
                    let inner = WindowsInstallOptions {
                        refind_zip: options.refind_zip,
                        extra_bytes: tree_size(theme_source),
                        dry_run: options.dry_run,
                        fetch: options.fetch,
                    };
                    install_refind_windows(ctx, roots, &inner)?
                }
            };
            finish_theme_install(ctx, theme_source, &found, options.dry_run)
        });
    };
    let dir = find_refind_dir(ctx.sys, Some(explicit), &[])?;
    ctx.sys
        .println(&format!("rEFInd found in: {}", dir.display()));
    finish_theme_install(ctx, theme_source, &dir, options.dry_run)
}

/// `elevation_script`: PowerShell that starts `executable arguments` as administrator and waits. The
/// whole command line is built (and quoted) here and passed as one string, since `Start-Process`
/// joins `-ArgumentList` items with bare spaces. A cancelled UAC prompt or a failed start exits 1223.
pub fn elevation_script(executable: &str, arguments: &[String]) -> String {
    let command_line = list2cmdline(arguments);
    format!(
        "$ErrorActionPreference = 'Stop'; try {{ $p = Start-Process -FilePath {} -ArgumentList {} \
         -Verb RunAs -WindowStyle Hidden -Wait -PassThru }} catch {{ $_.Exception.Message; exit 1223 }}; \
         if ($null -eq $p) {{ exit 1223 }}; exit $p.ExitCode",
        ps_quote(executable),
        ps_quote(&command_line)
    )
}

/// `_run_elevated`: run this program again elevated (UAC) and stream its log back. `self_exe` is the
/// executable that is started; `arguments` are its hidden arguments (`--_windows-install <dir> ...`).
pub fn run_elevated(ctx: &Ctx, self_exe: &Path, arguments: &[String], dry_run: bool) -> Result<()> {
    // the parent creates the log under an unpredictable name, so another process of this user cannot
    // plant a link there for the admin child to follow
    let log = ctx
        .sys
        .make_temp_file("ghoul-cyber-install-", ".log")
        .map_err(|e| os_err(&e))?;
    let mut child_arguments: Vec<String> = arguments.to_vec();
    child_arguments.extend(["--_log".to_string(), log.to_string_lossy().into_owned()]);
    if dry_run {
        child_arguments.push("--dry-run".into());
    }
    let script = elevation_script(&self_exe.to_string_lossy(), &child_arguments);
    ctx.sys
        .println("asking Windows for administrator rights (UAC)...");
    let ran = powershell(&script, ctx.runner);
    let text = match ctx.sys.is_file(&log) {
        Ok(true) => ctx
            .sys
            .read_file(&log)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default(),
        _ => String::new(),
    };
    let _ = std::fs::remove_file(&log);
    let result: CommandOutput =
        ran.map_err(|e| ThemeError::new(format!("cannot run powershell: {}", io_text(&e))))?;
    let child_ran = !text.is_empty(); // the child always prints something
    if child_ran {
        ctx.sys.out(&text);
    }
    if result.code == 0 {
        return Ok(());
    }
    if !child_ran {
        let detail = if result.stdout.trim().is_empty() {
            result.stderr.trim()
        } else {
            result.stdout.trim()
        };
        return Err(ThemeError::new(format!(
            "administrator rights were not granted (the UAC prompt was cancelled) or Windows could not start \
             the installer{}. Nothing was changed",
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        )));
    }
    Err(ThemeError::new(format!(
        "the installer stopped with an error (code {}), see above",
        result.code
    )))
}

/// What `run_windows_install` reads from the command line.
#[derive(Clone, Debug, Default)]
pub struct WindowsArgs {
    pub refind_dir: Option<PathBuf>,
    pub refind_zip: Option<PathBuf>,
    pub dry_run: bool,
}

/// `run_windows_install`: install the theme (and rEFInd, if missing) with administrator rights.
pub fn run_windows_install(
    ctx: &Ctx,
    theme_dir: &Path,
    args: &WindowsArgs,
    self_exe: &Path,
    verifier: Option<&dyn ImageVerifier>,
    fetch: Option<&FetchZipFn>,
) -> Result<()> {
    run_windows_install_for(
        ctx,
        theme_dir,
        args,
        self_exe,
        verifier,
        fetch,
        BootChoice::default(),
    )
}

/// `run_windows_install` for the chosen boot manager (`--boot-manager`).
pub fn run_windows_install_for(
    ctx: &Ctx,
    theme_dir: &Path,
    args: &WindowsArgs,
    self_exe: &Path,
    verifier: Option<&dyn ImageVerifier>,
    fetch: Option<&FetchZipFn>,
    boot: BootChoice,
) -> Result<()> {
    if ctx.sys.windows_is_admin() {
        if boot.manager == BootManager::Native {
            install_native_windows(ctx, theme_dir, boot.efi, args.dry_run, verifier)?;
        } else {
            let options = WindowsInstallOptions {
                refind_zip: args.refind_zip.as_deref(),
                extra_bytes: 0,
                dry_run: args.dry_run,
                fetch,
            };
            install_theme_windows(
                ctx,
                theme_dir,
                args.refind_dir.as_deref(),
                &options,
                verifier,
            )?;
        }
    } else {
        let mut arguments = vec![
            "--_windows-install".to_string(),
            resolve(theme_dir).to_string_lossy().into_owned(),
        ];
        if let Some(zip) = &args.refind_zip {
            arguments.extend([
                "--refind-zip".into(),
                resolve(zip).to_string_lossy().into_owned(),
            ]);
        }
        if let Some(dir) = &args.refind_dir {
            arguments.extend([
                "--refind-dir".into(),
                resolve(dir).to_string_lossy().into_owned(),
            ]);
        }
        if boot.manager == BootManager::Native {
            arguments.extend(["--boot-manager".to_string(), "native".to_string()]);
        }
        run_elevated(ctx, self_exe, &arguments, args.dry_run)?;
    }
    if !args.dry_run {
        ctx.sys
            .println("Restart the PC to see the new boot screen.");
    }
    Ok(())
}

/// `run_windows_remove`.
pub fn run_windows_remove(ctx: &Ctx, dry_run: bool, self_exe: &Path) -> Result<()> {
    if ctx.sys.platform() != "Windows" {
        return Err(ThemeError::new(
            "--remove-refind is for Windows; on Linux remove the refind package instead",
        ));
    }
    if ctx.sys.windows_is_admin() {
        remove_refind_windows(ctx, dry_run)
    } else {
        run_elevated(ctx, self_exe, &["--_windows-remove".to_string()], dry_run)
    }
}

/// The decision of `_open_child_log`: a symlink or a reparse point (FILE_ATTRIBUTE_REPARSE_POINT).
pub fn is_link_like(is_symlink: bool, file_attributes: u32) -> bool {
    is_symlink || file_attributes & 0x400 != 0
}

/// `_open_child_log`: open the parent's log for writing, refusing a symlink, a reparse point or a hard
/// link. Unlike the original (lstat, then reopen by path) the check is made on the opened handle, which
/// is opened without following links and truncated only afterwards, so a link swapped in between cannot
/// make the elevated process truncate another file.
pub fn open_child_log(path: &Path) -> io::Result<std::fs::File> {
    let refused = || {
        io::Error::other(format!(
            "{} is a link, refusing to write through it",
            path.display()
        ))
    };
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    #[cfg(not(windows))]
    if std::fs::symlink_metadata(path).is_ok_and(|info| info.file_type().is_symlink()) {
        return Err(refused()); // shortcut: Unix has no O_NOFOLLOW here (the child only runs on Windows)
    }
    let file = match options.open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path);
        }
        other => other?,
    };
    #[cfg(windows)]
    let (attributes, links) = crate::win::handle_attributes_and_links(&file)?;
    #[cfg(not(windows))]
    let (attributes, links) = (0, std::os::unix::fs::MetadataExt::nlink(&file.metadata()?));
    if is_link_like(false, attributes) || links > 1 || !file.metadata()?.is_file() {
        return Err(refused());
    }
    file.set_len(0)?;
    Ok(file)
}
