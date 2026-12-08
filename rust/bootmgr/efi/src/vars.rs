//! UEFI variables: the last booted entry (own vendor GUID), Secure Boot state and the
//! "boot to firmware setup" indication.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use bootmgr_core::boot::last_boot_write;
use uefi::runtime::{self, ResetType, VariableAttributes, VariableVendor};
use uefi::{Status, cstr16, guid};

/// Own vendor GUID for [`LAST_BOOT`]; nothing else uses it.
const VENDOR: VariableVendor = VariableVendor(guid!("5d3a6e1e-8c7b-4f6a-9a52-3b1f0c4e7d29"));
const LAST_BOOT: &uefi::CStr16 = cstr16!("LastBoot");

/// Label of the entry booted last time (stored as UTF-16LE), if any.
pub fn last_boot() -> Option<String> {
    let (data, _) = runtime::get_variable_boxed(LAST_BOOT, &VENDOR).ok()?;
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// Remembers `label` as the last booted entry.
pub fn remember_boot(label: &str) {
    write_last_boot(Some(label), "saved");
}

/// Puts the value from before a launch back (`None` = nothing was stored) after the launch failed,
/// so an entry that does not start never becomes the `+` default.
pub fn restore_boot(previous: Option<&str>) {
    write_last_boot(previous, "restored");
}

/// NVRAM wears out, so nothing is written when the stored value already matches.
fn write_last_boot(wanted: Option<&str>, what: &str) {
    let shown = wanted.unwrap_or("");
    if !last_boot_write(last_boot().as_deref(), wanted) {
        log::info!("last boot {shown:?} unchanged, not written");
        return;
    }
    let result = match wanted {
        Some(label) => {
            let bytes: Vec<u8> = label.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let attrs = VariableAttributes::NON_VOLATILE | VariableAttributes::BOOTSERVICE_ACCESS;
            runtime::set_variable(LAST_BOOT, &VENDOR, attrs, &bytes)
        }
        None => runtime::delete_variable(LAST_BOOT, &VENDOR),
    };
    match result {
        Ok(()) => log::info!("last boot {what} {shown:?}"),
        Err(e) => log::warn!("last boot not {what}: {:?}", e.status()),
    }
}

fn global_u8(name: &uefi::CStr16) -> Option<u8> {
    let mut b = [0u8; 8];
    runtime::get_variable(name, &VariableVendor::GLOBAL_VARIABLE, &mut b)
        .ok()
        .and_then(|(d, _)| d.first().copied())
}

/// Logs `SecureBoot` / `SetupMode` (1 = enforcing / no platform key). The loader failure screen
/// is the only place that reacts to Secure Boot: the firmware itself refuses untrusted images.
pub fn log_secure_boot() {
    log::info!(
        "secure boot: SecureBoot={:?} SetupMode={:?}",
        global_u8(cstr16!("SecureBoot")),
        global_u8(cstr16!("SetupMode"))
    );
}

fn os_indications(name: &uefi::CStr16) -> Option<u64> {
    let mut b = [0u8; 8];
    let (d, _) = runtime::get_variable(name, &VariableVendor::GLOBAL_VARIABLE, &mut b).ok()?;
    let mut v = [0u8; 8];
    v[..d.len().min(8)].copy_from_slice(&d[..d.len().min(8)]);
    Some(u64::from_le_bytes(v))
}

/// The firmware offers "reboot into setup" (`OsIndicationsSupported` bit 0).
pub fn firmware_setup_supported() -> bool {
    os_indications(cstr16!("OsIndicationsSupported")).is_some_and(|v| v & 1 == 1)
}

/// Sets the "boot to firmware UI" indication and resets; only returns (with a message) on failure.
pub fn reboot_to_firmware() -> String {
    let cur = os_indications(cstr16!("OsIndications")).unwrap_or(0);
    let new = cur | 1;
    let attrs = VariableAttributes::NON_VOLATILE
        | VariableAttributes::BOOTSERVICE_ACCESS
        | VariableAttributes::RUNTIME_ACCESS;
    if let Err(e) = runtime::set_variable(
        cstr16!("OsIndications"),
        &VariableVendor::GLOBAL_VARIABLE,
        attrs,
        &new.to_le_bytes(),
    ) {
        log::error!("OsIndications write failed: {:?}", e.status());
        return format!("Firmware setup failed ({:?})", e.status());
    }
    log::info!(
        "OsIndications written: {new:#x}, read back {:?}",
        os_indications(cstr16!("OsIndications"))
    );
    runtime::reset(ResetType::COLD, Status::SUCCESS, None);
    String::from("Reset returned: firmware ignored the request")
}
