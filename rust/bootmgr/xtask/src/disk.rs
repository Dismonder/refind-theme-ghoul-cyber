//! Builds a GPT disk image in memory with pure-Rust crates: no external tools, no mounting, no
//! admin rights, no access to any real disk.

use std::io::{Cursor, Write};
use std::path::Path;

use fatfs::{FileSystem, FormatVolumeOptions, FsOptions, format_volume};
use gpt::{GptConfig, mbr::ProtectiveMBR, partition_types};

use crate::Res;

/// One FAT partition to create.
pub struct PartSpec {
    /// GPT partition name.
    pub name: &'static str,
    /// File system label (up to 11 characters).
    pub label: &'static str,
    /// Fixed partition GUID, so the test configs can name it.
    pub guid: &'static str,
    pub mib: u64,
    pub efi: bool,
    /// (path with `/` separators, content).
    pub files: Vec<(String, Vec<u8>)>,
}

const MIB: u64 = 1024 * 1024;
const SECTOR: u64 = 512;

fn put(fs: &FileSystem<Cursor<&mut [u8]>>, path: &str, data: &[u8]) -> Res<()> {
    let root = fs.root_dir();
    let mut parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let file = parts.pop().ok_or("empty path")?;
    let mut dir = root;
    for p in parts {
        dir = dir.create_dir(p)?;
    }
    let mut f = dir.create_file(file)?;
    f.truncate()?;
    f.write_all(data)?;
    f.flush()?;
    Ok(())
}

/// Writes `path` as a disk with a protective MBR, a GPT and one FAT file system per spec.
pub fn build(path: &Path, parts: &[PartSpec]) -> Res<()> {
    let total = MIB + parts.iter().map(|p| p.mib * MIB).sum::<u64>() + MIB;
    let mut disk = GptConfig::new()
        .writable(true)
        .create_from_device(Cursor::new(vec![0u8; total as usize]), None)?;
    for p in parts {
        let kind = if p.efi {
            partition_types::EFI
        } else {
            partition_types::BASIC
        };
        disk.add_partition(p.name, p.mib * MIB, kind, 0, None)?;
    }
    // Fixed GUIDs: the test configs refer to them.
    let mut table = disk.take_partitions();
    for (entry, spec) in table.values_mut().zip(parts) {
        entry.part_guid = spec.guid.parse()?;
    }
    disk.update_partitions(table)?;
    let ranges: Vec<(u64, u64)> = disk
        .partitions()
        .values()
        .map(|p| (p.first_lba * SECTOR, (p.last_lba + 1) * SECTOR))
        .collect();
    let mut cursor = disk.write()?;
    ProtectiveMBR::with_lb_size((total / SECTOR - 1) as u32).overwrite_lba0(&mut cursor)?;

    let img = cursor.get_mut();
    for ((start, end), spec) in ranges.iter().zip(parts) {
        let slice = &mut img[*start as usize..*end as usize];
        let mut label = [b' '; 11];
        for (d, s) in label.iter_mut().zip(spec.label.bytes()) {
            *d = s;
        }
        format_volume(
            Cursor::new(&mut *slice),
            FormatVolumeOptions::new().volume_label(label),
        )?;
        let fs = FileSystem::new(Cursor::new(&mut *slice), FsOptions::new())?;
        for (p, data) in &spec.files {
            put(&fs, p, data)?;
        }
        fs.unmount()?;
    }
    std::fs::write(path, img)?;
    Ok(())
}
