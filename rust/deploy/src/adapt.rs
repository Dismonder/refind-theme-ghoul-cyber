//! Typed access to the already ported pure functions of `builder-core` (`port.rs`), whose public
//! entry points speak the tagged JSON of the recorder (`{"$object": ..., "attrs": ...}`).

use crate::files::{MANAGED_BEGIN, MANAGED_END};
use crate::sys::{Result, ThemeError, from_port};
use builder_core::port;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::LazyLock;

pub use builder_core::port::{HardwareInfo, InputDevices};

/// `Resolution(width, height)`; displays as `WxH`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub width: i64,
    pub height: i64,
}

impl std::fmt::Display for Resolution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

/// `HardwareOverrides`.
#[derive(Clone, Debug)]
pub struct HardwareOverrides {
    pub cpu: Option<String>,
    pub ram: Option<String>,
    pub gpu: Option<String>,
    pub nvme: Option<String>,
    pub uefi_version: String,
    pub secure_boot: String,
}

impl Default for HardwareOverrides {
    fn default() -> Self {
        Self {
            cpu: None,
            ram: None,
            gpu: None,
            nvme: None,
            uefi_version: "2.9".into(),
            secure_boot: "auto".into(),
        }
    }
}

pub fn default_hardware() -> HardwareInfo {
    HardwareInfo {
        cpu: "UNKNOWN".into(),
        ram: "UNKNOWN".into(),
        gpu: "UNKNOWN".into(),
        nvme: "UNKNOWN".into(),
        uefi_version: "2.9".into(),
        secure_boot: "OFF".into(),
    }
}

fn object(name: &str, attrs: Value) -> Value {
    json!({"$object": name, "attrs": attrs})
}

fn attr<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.get("attrs")?.get(name)
}

fn text_attr(value: &Value, name: &str) -> String {
    attr(value, name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn tuple_strings(value: Option<&Value>) -> Vec<String> {
    let items = value
        .and_then(|v| v.get("$tuple").or(Some(v)))
        .and_then(Value::as_array);
    items
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub fn hardware_to_value(info: &HardwareInfo) -> Value {
    object(
        "HardwareInfo",
        json!({"cpu": info.cpu, "ram": info.ram, "gpu": info.gpu, "nvme": info.nvme,
               "uefi_version": info.uefi_version, "secure_boot": info.secure_boot}),
    )
}

fn hardware_from_value(value: &Value) -> HardwareInfo {
    HardwareInfo {
        cpu: text_attr(value, "cpu"),
        ram: text_attr(value, "ram"),
        gpu: text_attr(value, "gpu"),
        nvme: text_attr(value, "nvme"),
        uefi_version: text_attr(value, "uefi_version"),
        secure_boot: text_attr(value, "secure_boot"),
    }
}

pub fn parse_windows_cim(payload: &str) -> Result<HardwareInfo> {
    port::parse_windows_cim(payload.to_string())
        .map(|v| hardware_from_value(&v))
        .map_err(from_port)
}

pub fn parse_linux_telemetry(
    outputs: &Map<String, Value>,
    files: &Map<String, Value>,
) -> Result<HardwareInfo> {
    port::parse_linux_telemetry(Value::Object(outputs.clone()), Value::Object(files.clone()))
        .map(|v| hardware_from_value(&v))
        .map_err(from_port)
}

pub fn apply_hardware_overrides(
    info: &HardwareInfo,
    o: &HardwareOverrides,
) -> Result<HardwareInfo> {
    let overrides = object(
        "HardwareOverrides",
        json!({"cpu": o.cpu, "ram": o.ram, "gpu": o.gpu, "nvme": o.nvme,
               "uefi_version": o.uefi_version, "secure_boot": o.secure_boot}),
    );
    port::apply_hardware_overrides(hardware_to_value(info), overrides)
        .map(|v| hardware_from_value(&v))
        .map_err(from_port)
}

fn input_devices_from(value: &Value) -> InputDevices {
    InputDevices {
        bluetooth: tuple_strings(attr(value, "bluetooth")),
        wired_keyboard: attr(value, "wired_keyboard")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

pub fn parse_linux_input_devices(text: &str) -> Result<InputDevices> {
    port::parse_linux_input_devices(text.to_string())
        .map(|v| input_devices_from(&v))
        .map_err(from_port)
}

pub fn parse_windows_input_devices(text: &str) -> Result<InputDevices> {
    port::parse_windows_input_devices(text.to_string())
        .map(|v| input_devices_from(&v))
        .map_err(from_port)
}

pub fn snap_resolution(width: i64, height: i64) -> Option<Resolution> {
    let value = port::snap_resolution(width, height).ok()??;
    Some(Resolution {
        width: attr(&value, "width")?.as_i64()?,
        height: attr(&value, "height")?.as_i64()?,
    })
}

/// `parse_resolution(str)`.
pub fn parse_resolution(text: &str) -> Result<Resolution> {
    let value = port::parse_resolution(text.to_string()).map_err(from_port)?;
    match (
        attr(&value, "width").and_then(Value::as_i64),
        attr(&value, "height").and_then(Value::as_i64),
    ) {
        (Some(width), Some(height)) => Ok(Resolution { width, height }),
        _ => Err(ThemeError::new("resolution must use WIDTHxHEIGHT")),
    }
}

/// `BootEntry`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BootEntry {
    pub bootnum: String,
    pub label: String,
    pub partuuid: String,
    pub loader_path: String,
    pub device: String,
    pub fs_label: String,
    pub part_label: String,
    pub size: String,
    pub mount_points: Vec<String>,
}

impl BootEntry {
    pub fn new(bootnum: &str, label: &str, partuuid: &str, loader_path: &str) -> Self {
        Self {
            bootnum: bootnum.into(),
            label: label.into(),
            partuuid: partuuid.into(),
            loader_path: loader_path.into(),
            ..Self::default()
        }
    }

    fn to_value(&self) -> Value {
        object(
            "BootEntry",
            json!({"bootnum": self.bootnum, "label": self.label, "partuuid": self.partuuid,
                   "loader_path": self.loader_path, "device": self.device, "fs_label": self.fs_label,
                   "part_label": self.part_label, "size": self.size,
                   "mount_points": {"$tuple": self.mount_points}}),
        )
    }

    fn from_value(value: &Value) -> Self {
        Self {
            bootnum: text_attr(value, "bootnum"),
            label: text_attr(value, "label"),
            partuuid: text_attr(value, "partuuid"),
            loader_path: text_attr(value, "loader_path"),
            device: text_attr(value, "device"),
            fs_label: text_attr(value, "fs_label"),
            part_label: text_attr(value, "part_label"),
            size: text_attr(value, "size"),
            mount_points: tuple_strings(attr(value, "mount_points")),
        }
    }
}

pub fn parse_efibootmgr(text: &str) -> Result<Vec<BootEntry>> {
    port::parse_efibootmgr(text.to_string())
        .map(|list| list.iter().map(BootEntry::from_value).collect())
        .map_err(from_port)
}

/// `parse_lsblk`: partitions by lower-case PARTUUID, as a JSON object.
pub fn parse_lsblk(text: &str) -> Result<Map<String, Value>> {
    match port::parse_lsblk(text.to_string()).map_err(from_port)? {
        Value::Object(map) => Ok(map),
        _ => Ok(Map::new()),
    }
}

pub fn enrich_boot_entries(
    entries: &[BootEntry],
    devices: &Map<String, Value>,
) -> Result<Vec<BootEntry>> {
    let list = Value::Array(entries.iter().map(BootEntry::to_value).collect());
    port::enrich_boot_entries(list, Value::Object(devices.clone()))
        .map(|out| out.iter().map(BootEntry::from_value).collect())
        .map_err(from_port)
}

pub fn icon_path_for_loader(loader_path: &str) -> Result<String> {
    port::icon_path_for_loader(loader_path.to_string()).map_err(from_port)
}

/// Stops a deployment whose `refind.conf` has marker lines that are not exactly one BEGIN followed by
/// one END (or none): `update_managed_config` (as the original) would delete every line between a
/// stray BEGIN and the END of the block it appended. The lines are recognised by the rule of its
/// regex. A file that is not UTF-8 passes: the update reports that itself.
pub fn check_managed_markers(raw: &[u8]) -> Result<()> {
    static BEGIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?m)^[ \t]*{}\r?\n",
            regex::escape(MANAGED_BEGIN)
        ))
        .expect("regex")
    });
    static END: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?m)^[ \t]*{}[ \t]*(?:\r?\n)?",
            regex::escape(MANAGED_END)
        ))
        .expect("regex")
    });
    let body = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    let Ok(text) = std::str::from_utf8(body) else {
        return Ok(());
    };
    let begins: Vec<_> = BEGIN.find_iter(text).collect();
    let ends: Vec<_> = END.find_iter(text).collect();
    let paired = match (begins.as_slice(), ends.as_slice()) {
        ([], []) => true,
        ([begin], [end]) => begin.end() <= end.start(),
        _ => false,
    };
    if paired {
        Ok(())
    } else {
        Err(ThemeError::new(
            "refind.conf has an unpaired ghoul-cyber marker line (BEGIN without END, or the \
             reverse); fix or remove the marker lines and run this again. Nothing was changed",
        ))
    }
}

pub fn update_managed_config(raw: &[u8]) -> Result<Vec<u8>> {
    port::update_managed_config(raw.to_vec()).map_err(from_port)
}

pub fn find_firmware_entry(listing: &str, loader: &str) -> Result<Option<String>> {
    port::find_firmware_entry(listing.to_string(), loader.to_string()).map_err(from_port)
}

pub fn firmware_display_order(listing: &str) -> Result<Vec<String>> {
    port::firmware_display_order(listing.to_string()).map_err(from_port)
}

pub use builder_core::port::FileTransaction;

/// A partition whose boot loader gets an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootTarget {
    pub role: String,
    pub source_icon: std::path::PathBuf,
    pub device: String,
    pub partuuid: String,
    pub loader_path: String,
    pub mount_point: Option<std::path::PathBuf>,
}

/// `DeploymentPlan`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeploymentPlan {
    pub theme_source: std::path::PathBuf,
    pub refind_dir: std::path::PathBuf,
    pub targets: Vec<BootTarget>,
    pub invoking_uid: Option<u32>,
    pub invoking_gid: Option<u32>,
    /// (source .efi, name in ESP/EFI/tools)
    pub tools: Vec<(String, String)>,
}

fn path_value(path: &Path) -> Value {
    json!({"$path": path.to_string_lossy()})
}

/// `deployment_plan_to_json` (the ported one renders the JSON text).
pub fn plan_to_json(plan: &DeploymentPlan) -> Result<String> {
    let targets: Vec<Value> = plan
        .targets
        .iter()
        .map(|t| {
            object(
                "BootTarget",
                json!({"role": t.role, "source_icon": path_value(&t.source_icon), "device": t.device,
                       "partuuid": t.partuuid, "loader_path": t.loader_path,
                       "mount_point": t.mount_point.as_deref().map_or(Value::Null, path_value)}),
            )
        })
        .collect();
    let tools: Vec<Value> = plan
        .tools
        .iter()
        .map(|(a, b)| json!({"$tuple": [a, b]}))
        .collect();
    let value = object(
        "DeploymentPlan",
        json!({"theme_source": path_value(&plan.theme_source), "refind_dir": path_value(&plan.refind_dir),
               "targets": targets, "invoking_uid": plan.invoking_uid, "invoking_gid": plan.invoking_gid,
               "tools": {"$tuple": tools}}),
    );
    port::deployment_plan_to_json(value).map_err(from_port)
}
