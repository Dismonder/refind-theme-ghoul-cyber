//! The Win32 queries the Python original makes through `ctypes`, with the same calls and arguments.
//! They only read: `IsWow64Process2`, `QueryDosDeviceW`, `GetOEMCP` and `GetFileInformationByHandle`
//! (the check of the elevated child's log, which the original does not have) change nothing on the PC.
//! This is the only module of the crate that contains `unsafe` code.

use windows_sys::Win32::Globalization::GetOEMCP;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, QueryDosDeviceW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};

/// `windows_native_machine`: the `IMAGE_FILE_MACHINE_*` value of the PC itself (0x8664 on x64, 0xAA64 on
/// ARM64, 0x14C on x86), `None` when the call fails or answers 0 (`native.value or None`).
pub fn native_machine() -> Option<u16> {
    let mut process: u16 = 0;
    let mut native: u16 = 0;
    // SAFETY: `GetCurrentProcess` returns a pseudo handle that needs no closing; both out-pointers
    // refer to live local `u16`s for the whole call, which is all `IsWow64Process2` writes through.
    let ok = unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, &mut native) };
    (ok != 0 && native != 0).then_some(native)
}

/// `_volume_device`: `\Device\HarddiskVolumeN` behind a drive such as `S:`; `None` for an empty name or
/// when the system does not know the drive.
pub fn volume_device(drive: &str) -> Option<String> {
    if drive.is_empty() || drive.contains('\0') {
        return None;
    }
    let name: Vec<u16> = drive.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buffer = [0u16; 1024];
    // SAFETY: `name` is NUL-terminated and outlives the call; `buffer` is writable for the 1024
    // `u16`s announced as its size.
    let stored =
        unsafe { QueryDosDeviceW(name.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
    if stored == 0 {
        return None;
    }
    // `buffer.value` in ctypes: the first of the NUL-separated strings.
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]))
}

/// `GetFileInformationByHandle` on an open file: its attributes and the number of hard links.
pub fn handle_attributes_and_links(file: &std::fs::File) -> std::io::Result<(u32, u32)> {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: an all-zero `BY_HANDLE_FILE_INFORMATION` is a valid value (plain integers).
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle belongs to `file`, which outlives the call; `info` is a live local the call
    // only writes through.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((info.dwFileAttributes, info.nNumberOfLinks))
}

/// `GetOEMCP()`: the code page of the OEM character set (852 on Polish Windows).
pub fn oem_code_page() -> u32 {
    // SAFETY: takes no arguments and reads a system setting.
    unsafe { GetOEMCP() }
}
