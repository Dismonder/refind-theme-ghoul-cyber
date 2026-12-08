//! Test-only EFI app: proves a chainload by writing to COM1 `CHAINLOAD OK <load options>` and
//! `CHAINLOAD AT <partition GUID> <file path>` (where it was loaded from), then returns
//! (with an error status when the load options start with `RETURN-ERROR`).
#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::{String, ToString};
use core::fmt::Write;
use uefi::prelude::*;
use uefi::proto::device_path::text::{AllowShortcuts, DisplayOnly};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::partition::PartitionInfo;

struct Com1;

impl Write for Com1 {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for b in s.bytes() {
            // SAFETY: byte write to the legacy COM1 data port; a missing UART ignores it.
            unsafe {
                core::arch::asm!("out dx, al", in("dx") 0x3F8u16, in("al") b, options(nomem, nostack, preserves_flags))
            };
        }
        Ok(())
    }
}

/// No panics expected; this test app has no use for the library's handler (the boot manager
/// brings its own, which would clash).
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[entry]
fn main() -> Status {
    let (opts, path, guid) = match boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle())
    {
        Ok(li) => {
            let opts = li
                .load_options_as_cstr16()
                .ok()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let path = li
                .file_path()
                .and_then(|p| {
                    p.to_string16(DisplayOnly(false), AllowShortcuts(false))
                        .ok()
                })
                .map(|s| s.to_string())
                .unwrap_or_default();
            let guid = li
                .device()
                .and_then(|h| boot::open_protocol_exclusive::<PartitionInfo>(h).ok())
                .and_then(|pi| {
                    let guid = pi.gpt_partition_entry()?.unique_partition_guid;
                    Some(guid.to_string())
                })
                .unwrap_or_else(|| String::from("-"));
            (opts, path, guid)
        }
        Err(_) => Default::default(),
    };
    let _ = write!(
        Com1,
        "\r\nCHAINLOAD OK {opts}\r\nCHAINLOAD AT {guid} {path}\r\n"
    );
    // Test hook: a loader that starts fine but returns an error (a failing launch).
    if opts.starts_with("RETURN-ERROR") {
        return Status::ABORTED;
    }
    Status::SUCCESS
}
