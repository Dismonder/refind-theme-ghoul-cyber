//! The image of the native boot manager, embedded by `build.rs` when it was found at build time.

include!(concat!(env!("OUT_DIR"), "/bootmgr_efi.rs"));
