//! Finds the image of the native boot manager (`rust/bootmgr`, ADR-034) and tells the program where
//! it is. The image is built by a separate step (`cargo xtask build` in `rust/bootmgr`, which writes
//! `rust/bootmgr/target/ghoulx64.efi`); `GHOUL_BOOTMGR_EFI` names another file. When there is none
//! the program still builds and says so only if `--boot-manager native` is used.

use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let image = std::env::var_os("GHOUL_BOOTMGR_EFI")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../bootmgr/target/ghoulx64.efi"));
    println!("cargo:rerun-if-env-changed=GHOUL_BOOTMGR_EFI");
    // also watched while missing: cargo reruns this script when the file appears
    println!("cargo:rerun-if-changed={}", image.display());
    let source = match image.canonicalize() {
        Ok(path) if is_image(&path) => format!(
            "pub const BOOTMGR_EFI: Option<&[u8]> = Some(include_bytes!(r#\"{}\"#));\n",
            path.display()
        ),
        _ => "pub const BOOTMGR_EFI: Option<&[u8]> = None;\n".to_string(),
    };
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    std::fs::write(out.join("bootmgr_efi.rs"), source).expect("write bootmgr_efi.rs");
}

/// A PE file ("MZ"): an empty or foreign file must not be embedded as a boot manager.
fn is_image(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|bytes| bytes.starts_with(b"MZ"))
}
