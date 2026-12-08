//! Hardware, screen and input-device detection: what the probes run and read, and how their answers
//! go to the parsers of `builder-core`.

use crate::adapt::{self, HardwareInfo, HardwareOverrides, InputDevices, Resolution};
use crate::sys::{CommandOutput, Result, Runner, System};
use serde_json::{Map, Value};
use std::io;
use std::path::Path;

pub const WINDOWS_CIM_SCRIPT: &str = r"
$ErrorActionPreference = 'SilentlyContinue'
# needs admin: $null (unknown) when it cannot be read, never a guessed $false
$secure = $null
try { $secure = Confirm-SecureBootUEFI -ErrorAction Stop } catch { $secure = $null }
[ordered]@{
  Cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
  Memory = @(Get-CimInstance Win32_PhysicalMemory |
    Select-Object Capacity, SMBIOSMemoryType, Speed)
  Gpu = @(Get-CimInstance Win32_VideoController | Select-Object Name)
  Disk = @(Get-CimInstance Win32_DiskDrive |
    Select-Object Model, Size, InterfaceType, PNPDeviceID)
  SecureBoot = $secure
} | ConvertTo-Json -Compress -Depth 5
";

pub const WINDOWS_INPUT_SCRIPT: &str = r"
Get-PnpDevice -PresentOnly -Class Keyboard,Mouse -ErrorAction SilentlyContinue |
  ForEach-Object {
    $box = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName 'DEVPKEY_Device_ContainerId' -ErrorAction SilentlyContinue).Data
    '{0}|{1}|{2}|{3}' -f $_.Class, $_.InstanceId, $_.FriendlyName, $box
  }
";

fn argv(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

/// `_powershell`: Windows PowerShell writes a pipe in the OEM code page, so UTF-8 is asked for.
pub fn powershell(script: &str, runner: &dyn Runner) -> io::Result<CommandOutput> {
    let script = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8; {script}");
    runner.run(&argv(&[
        "powershell",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &script,
    ]))
}

/// `collect_linux_outputs`.
pub fn collect_linux_outputs(runner: &dyn Runner) -> Map<String, Value> {
    let commands: [(&str, &[&str]); 5] = [
        ("lscpu", &["lscpu"]),
        ("lspci", &["lspci"]),
        ("lsblk", &["lsblk", "-J", "-b", "-o", "NAME,TYPE,SIZE,TRAN"]),
        ("dmidecode", &["dmidecode", "--type", "memory"]),
        ("mokutil", &["mokutil", "--sb-state"]),
    ];
    let mut outputs = Map::new();
    for (key, command) in commands {
        let Ok(result) = runner.run(&argv(command)) else {
            continue;
        };
        if result.code == 0 && !result.stdout.is_empty() {
            outputs.insert(key.into(), Value::String(result.stdout));
        } else if key == "dmidecode"
            && let Ok(sudo) = runner.run(&argv(&["sudo", "-n", "dmidecode", "--type", "memory"]))
            && sudo.code == 0
            && !sudo.stdout.is_empty()
        {
            outputs.insert(key.into(), Value::String(sudo.stdout));
        }
    }
    outputs
}

/// `collect_linux_files`: /proc samples and the first SecureBoot EFI variable (as latin-1).
pub fn collect_linux_files(sys: &dyn System) -> Map<String, Value> {
    let mut files = Map::new();
    for path in ["/proc/meminfo", "/proc/cpuinfo"] {
        if let Ok(bytes) = sys.read_file(Path::new(path)) {
            files.insert(
                path.into(),
                Value::String(String::from_utf8_lossy(&bytes).into_owned()),
            );
        }
    }
    let efivars = Path::new("/sys/firmware/efi/efivars");
    let first = sys
        .list_dir(efivars)
        .unwrap_or_default()
        .into_iter()
        .find(|name| name.starts_with("SecureBoot-"));
    if let Some(name) = first {
        let path = efivars.join(&name);
        if let Ok(bytes) = sys.read_file(&path) {
            let text: String = bytes.iter().map(|&b| char::from(b)).collect();
            files.insert(
                path.to_string_lossy().replace('\\', "/"),
                Value::String(text),
            );
        }
    }
    files
}

/// `windows_secure_boot_enabled`: the registry, then the firmware through PowerShell (needs admin).
pub fn windows_secure_boot_enabled(sys: &dyn System, runner: &dyn Runner) -> Option<bool> {
    if let Some(known) = sys.registry_secure_boot() {
        return Some(known);
    }
    let result = powershell("Confirm-SecureBootUEFI", runner).ok()?;
    if result.code != 0 {
        return None;
    }
    match result.stdout.trim().to_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// `detect_hardware`.
pub fn detect_hardware(
    system: &str,
    overrides: &HardwareOverrides,
    sys: &dyn System,
    runner: &dyn Runner,
) -> Result<HardwareInfo> {
    let unknown = |sys: &dyn System, secure: &str| {
        let processor = sys.processor();
        HardwareInfo {
            cpu: if processor.is_empty() {
                "UNKNOWN".into()
            } else {
                processor
            },
            secure_boot: secure.into(),
            ..adapt::default_hardware()
        }
    };
    let detected = match system.to_lowercase().as_str() {
        "windows" => {
            let result = runner
                .run(&argv(&[
                    "powershell",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    WINDOWS_CIM_SCRIPT,
                ]))
                .ok();
            let mut detected = match result {
                Some(r) if r.code == 0 && !r.stdout.is_empty() => {
                    adapt::parse_windows_cim(&r.stdout)?
                }
                _ => unknown(sys, "UNKNOWN"),
            };
            if detected.secure_boot == "UNKNOWN" {
                // the probe above needs admin rights; the registry does not
                if let Some(known) = windows_secure_boot_enabled(sys, runner) {
                    detected.secure_boot = if known { "ON" } else { "OFF" }.into();
                }
            }
            detected
        }
        "linux" => {
            adapt::parse_linux_telemetry(&collect_linux_outputs(runner), &collect_linux_files(sys))?
        }
        _ => unknown(sys, "OFF"),
    };
    adapt::apply_hardware_overrides(&detected, overrides)
}

/// `_linux_screen_size`: the internal panel first, then the smallest connected screen.
pub fn linux_screen_size(sys: &dyn System, drm: &Path) -> Option<(i64, i64)> {
    let mut names: Vec<String> = sys
        .list_dir(drm)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.starts_with("card") && n[4..].contains('-'))
        .collect();
    names.sort();
    let mut connected: Vec<(bool, i64, i64)> = Vec::new();
    for name in names {
        let connector = drm.join(&name);
        let Ok(status) = sys.read_file(&connector.join("status")) else {
            continue;
        };
        if String::from_utf8_lossy(&status).trim() != "connected" {
            continue;
        }
        let Ok(modes) = sys.read_file(&connector.join("modes")) else {
            continue;
        };
        let modes = String::from_utf8_lossy(&modes).into_owned();
        let Some(first) = modes.split_whitespace().next() else {
            continue;
        };
        if let Some((w, h)) = parse_mode(first) {
            let internal = name.contains("-eDP") || name.contains("-LVDS");
            connected.push((!internal, w, h));
        }
    }
    connected.into_iter().min().map(|(_, w, h)| (w, h))
}

/// `(\d+)x(\d+)\w*` as a full match.
fn parse_mode(text: &str) -> Option<(i64, i64)> {
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).count();
    let n = digits(text);
    let rest = text[n..].strip_prefix('x')?;
    let m = digits(rest);
    if n == 0 || m == 0 || !rest[m..].chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some((text[..n].parse().ok()?, rest[..m].parse().ok()?))
}

/// `_windows_screen_size`.
pub fn windows_screen_size(sys: &dyn System) -> Option<(i64, i64)> {
    sys.windows_screen_metrics()
        .filter(|&(w, h)| w > 0 && h > 0)
}

/// `detect_screen_resolution`: the theme resolution for the main screen, or `None` if unknown.
pub fn detect_screen_resolution(
    sys: &dyn System,
    system: Option<&str>,
    drm: &Path,
) -> Option<Resolution> {
    let system = system
        .map_or_else(|| sys.platform(), String::from)
        .to_lowercase();
    let size = match system.as_str() {
        "windows" => windows_screen_size(sys),
        "linux" => linux_screen_size(sys, drm),
        _ => None,
    };
    size.and_then(|(w, h)| adapt::snap_resolution(w, h))
}

/// `detect_input_devices`: keyboards and mice connected now, or `None` when they cannot be listed.
pub fn detect_input_devices(
    sys: &dyn System,
    system: Option<&str>,
    runner: &dyn Runner,
) -> Option<InputDevices> {
    let system = system
        .map_or_else(|| sys.platform(), String::from)
        .to_lowercase();
    match system.as_str() {
        "linux" => {
            let bytes = sys.read_file(Path::new("/proc/bus/input/devices")).ok()?;
            adapt::parse_linux_input_devices(&String::from_utf8_lossy(&bytes)).ok()
        }
        "windows" => {
            let result = powershell(WINDOWS_INPUT_SCRIPT, runner).ok()?;
            if result.code == 0 {
                adapt::parse_windows_input_devices(&result.stdout).ok()
            } else {
                None
            }
        }
        _ => None,
    }
}
