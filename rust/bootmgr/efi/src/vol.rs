//! Volumes, loader auto-detection and chainloading.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use bootmgr_core::boot::{
    MAX_DIR_ENTRIES, MAX_EFI_DIRS, MAX_VOLUMES, Stage, bounded_scan, failure_text, file_size_ok,
    volume_matches,
};
use bootmgr_core::menu::icon_name;
use uefi::boot::{self, LoadImageSource};
use uefi::fs::{FileSystem, Path};
use uefi::proto::BootPolicy;
use uefi::proto::device_path::DevicePath;
use uefi::proto::device_path::build::{DevicePathBuilder, media::FilePath};
use uefi::proto::device_path::text::{AllowShortcuts, DisplayOnly};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::file::{File, FileSystemVolumeLabel};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::proto::media::partition::PartitionInfo;
use uefi::{CString16, Handle};

pub struct Volume {
    pub handle: Handle,
    pub guid: Option<String>,
    pub label: String,
}

/// An auto-detected loader.
pub struct Candidate {
    pub volume: usize,
    pub path: String,
    pub label: String,
    /// Icon file stem, `os_<name>`.
    pub icon: String,
}

/// Opens the file system of `h` for the duration of `f` (closed again before returning).
pub fn with_fs<R>(h: Handle, f: impl FnOnce(&mut FileSystem) -> R) -> Option<R> {
    let sfs = boot::open_protocol_exclusive::<SimpleFileSystem>(h).ok()?;
    let mut fs = FileSystem::new(sfs);
    Some(f(&mut fs))
}

/// The whole file, or `None` when it is missing, unreadable or too big to hold in memory.
pub fn read(fs: &mut FileSystem, path: &str) -> Option<Vec<u8>> {
    let p = CString16::try_from(path).ok()?;
    let size = fs.metadata(Path::new(&p)).ok()?.file_size();
    if !file_size_ok(size) {
        log::warn!("{path}: {size} bytes is over the size limit, not read");
        return None;
    }
    fs.read(Path::new(&p)).ok()
}

pub fn exists(fs: &mut FileSystem, path: &str) -> bool {
    CString16::try_from(path).is_ok_and(|p| fs.try_exists(Path::new(&p)).unwrap_or(false))
}

/// (name, is_directory) of every entry of `dir`.
fn list(fs: &mut FileSystem, dir: &str) -> Vec<(String, bool)> {
    let Ok(p) = CString16::try_from(dir) else {
        return Vec::new();
    };
    let Ok(it) = fs.read_dir(Path::new(&p)) else {
        return Vec::new();
    };
    // The first read error ends the directory (the iterator would return it forever) and the
    // entry count is capped: the watchdog is off, so a scan must always end by itself.
    let (infos, complete) = bounded_scan(it, MAX_DIR_ENTRIES);
    if !complete {
        log::warn!(
            "directory {dir}: read stopped after {} entries",
            infos.len()
        );
    }
    infos
        .iter()
        .map(|i| (i.file_name().to_string(), i.is_directory()))
        .filter(|(n, _)| n != "." && n != "..")
        .collect()
}

/// This image's volume handle and its file path on that volume (`\EFI\BOOT\BOOTX64.EFI`).
pub fn own_location() -> Option<(Handle, Option<String>)> {
    let li = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).ok()?;
    let handle = li.device()?;
    let path = li
        .file_path()
        .and_then(|p| {
            p.to_string16(DisplayOnly(false), AllowShortcuts(false))
                .ok()
        })
        .map(|s| s.to_string());
    Some((handle, path))
}

fn guid_of(h: Handle) -> Option<String> {
    let pi = boot::open_protocol_exclusive::<PartitionInfo>(h).ok()?;
    let entry = pi.gpt_partition_entry()?;
    let guid = entry.unique_partition_guid;
    Some(guid.to_string())
}

fn label_of(h: Handle) -> Option<String> {
    let mut sfs = boot::open_protocol_exclusive::<SimpleFileSystem>(h).ok()?;
    let mut root = sfs.open_volume().ok()?;
    let info = root.get_boxed_info::<FileSystemVolumeLabel>().ok()?;
    Some(info.volume_label().to_string())
}

pub fn volumes() -> Vec<Volume> {
    boot::find_handles::<SimpleFileSystem>()
        .unwrap_or_default()
        .into_iter()
        .take(MAX_VOLUMES)
        .map(|handle| Volume {
            handle,
            guid: guid_of(handle),
            label: label_of(handle).unwrap_or_default(),
        })
        .collect()
}

/// Volume index for a `volume "..."` value: partition GUID or file system label.
pub fn find_volume(vols: &[Volume], id: &str) -> Option<usize> {
    vols.iter()
        .position(|v| volume_matches(id, v.guid.as_deref(), &v.label))
}

/// Auto-detects loaders on every volume. `own` = (volume index, own file path) so the manager
/// never lists itself.
pub fn scan(vols: &[Volume], own: Option<(usize, &str)>) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (vi, v) in vols.iter().enumerate() {
        let own_path = own.filter(|o| o.0 == vi).map(|o| o.1);
        with_fs(v.handle, |fs| scan_volume(fs, vi, own_path, &mut out));
    }
    out
}

fn scan_volume(fs: &mut FileSystem, vi: usize, own_path: Option<&str>, out: &mut Vec<Candidate>) {
    let mut add = |fs: &mut FileSystem, path: String, label: &str, icon: String| {
        if !out
            .iter()
            .any(|c| c.volume == vi && c.path.eq_ignore_ascii_case(&path))
            && exists(fs, &path)
        {
            out.push(Candidate {
                volume: vi,
                path,
                label: label.to_string(),
                icon,
            });
        }
    };
    add(
        fs,
        "\\EFI\\Microsoft\\Boot\\bootmgfw.efi".to_string(),
        "Windows",
        icon_name("Microsoft"),
    );
    add(
        fs,
        "\\EFI\\systemd\\systemd-bootx64.efi".to_string(),
        "systemd-boot",
        icon_name("systemd"),
    );
    let dirs = list(fs, "\\EFI").into_iter().filter(|(_, is_dir)| *is_dir);
    for (dir, _) in dirs.take(MAX_EFI_DIRS) {
        add(
            fs,
            format!("\\EFI\\{dir}\\grubx64.efi"),
            &dir,
            icon_name(&dir),
        );
    }
    for (name, is_dir) in list(fs, "\\EFI\\Linux") {
        if !is_dir && name.to_ascii_lowercase().ends_with(".efi") {
            add(
                fs,
                format!("\\EFI\\Linux\\{name}"),
                name.trim_end_matches(".efi"),
                icon_name("linux"),
            );
        }
    }
    // The fallback loader may be this very image: never list ourselves.
    let fallback = "\\EFI\\BOOT\\BOOTX64.EFI";
    let is_self = own_path.is_some_and(|p| p.eq_ignore_ascii_case(fallback));
    if !is_self {
        add(
            fs,
            fallback.to_string(),
            "EFI fallback",
            icon_name("unknown"),
        );
    }
}

/// Loads `path` from volume `vol` and starts it with `options` as UCS-2 load options.
/// On failure returns the one-line message for the status line (see [`failure_text`]).
/// The caller must have dropped its GOP handle.
///
/// `before_start` runs once the image is loaded and just before it is started (an OS loader never
/// returns, so this is the last moment to save state).
pub fn chainload(
    vol: &Volume,
    label: &str,
    path: &str,
    options: &str,
    before_start: impl FnOnce(),
) -> Result<(), String> {
    let local = |m: &str| format!("{label}: {m}");
    let file = CString16::try_from(path).map_err(|_| local("bad loader path"))?;
    let mut buf = Vec::new();
    {
        let vol_dp = boot::open_protocol_exclusive::<DevicePath>(vol.handle)
            .map_err(|e| local(&format!("no device path ({:?})", e.status())))?;
        let mut b = DevicePathBuilder::with_vec(&mut buf);
        for node in vol_dp.node_iter() {
            b = b
                .push(&node)
                .map_err(|_| local("device path build failed"))?;
        }
        b.push(&FilePath { path_name: &file })
            .and_then(DevicePathBuilder::finalize)
            .map_err(|_| local("device path build failed"))?;
    }
    let dp: &DevicePath =
        <&DevicePath>::try_from(buf.as_slice()).map_err(|_| local("device path invalid"))?;
    let child = boot::load_image(
        boot::image_handle(),
        LoadImageSource::FromDevicePath {
            device_path: dp,
            boot_policy: BootPolicy::ExactMatch,
        },
    )
    .map_err(|e| {
        log::error!("load_image {path}: {:?}", e.status());
        failure_text(label, Stage::Load, e.status().0 as u64)
    })?;

    // Must outlive start_image.
    let ucs2: Vec<u16> = options.encode_utf16().chain(core::iter::once(0)).collect();
    if !options.is_empty() {
        let set = boot::open_protocol_exclusive::<LoadedImage>(child).map(|mut li| {
            // SAFETY: `ucs2` is a NUL-terminated UCS-2 buffer that stays alive until after
            // `start_image` returns below; the size is in bytes as the protocol requires.
            unsafe { li.set_load_options(ucs2.as_ptr().cast(), (ucs2.len() * 2) as u32) };
        });
        if let Err(e) = set {
            let _ = boot::unload_image(child);
            return Err(local(&format!("load options failed ({:?})", e.status())));
        }
    }
    before_start();
    boot::start_image(child).map_err(|e| {
        log::error!("start_image {path}: {:?}", e.status());
        // A start the firmware refused (SECURITY_VIOLATION) leaves the image loaded. One that ran
        // and returned an error is already gone (INVALID_PARAMETER here, ignored).
        let _ = boot::unload_image(child);
        failure_text(label, Stage::Start, e.status().0 as u64)
    })
}
