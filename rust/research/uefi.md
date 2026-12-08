# uefi crate facts for the boot manager (web research, 2026-12-07)

Sources: docs.rs/uefi (0.42.0), rust-osdev/uefi-rs CHANGELOG, book and xtask, rustc platform-support. The UEFI spec site was unreachable: spec claims are NOT verified. "nv" below = not verified from a primary source.

## Crate and entry
- `uefi = { version = "0.42", features = ["alloc","global_allocator","logger","panic_handler"] }`, MSRV 1.95. `uefi-services` is dead (moved to `uefi::helpers`).
- `#[entry] fn main() -> Status`, no parameters; call `uefi::helpers::init().unwrap()` first.
- Boot/runtime services are free functions: `uefi::boot::*`, `uefi::runtime::*`, `uefi::system::with_stdin/with_stdout`. `SystemTable`/`BootServices` types were removed in 0.33.
- Target `x86_64-unknown-uefi`: Tier 2, PE32+, panic=abort, SSE/FP off by default (avoid heavy float use).

## GOP
- `boot::get_handle_for_protocol::<GraphicsOutput>()` then `boot::open_protocol_exclusive::<GraphicsOutput>(h)`.
- `gop.modes()`, `mode.info().resolution() -> (usize, usize)`, `gop.set_mode(&mode)` (clears screen), `gop.current_mode_info()`.
- `BltPixel::new(r,g,b)` (32-bit BGRX). `gop.blt(BltOp::BufferToVideo { buffer: &px, src: BltRegion::Full, dest: (0,0), dims: (w,h) })`. `BltRegion::SubRectangle { coords, px_stride }` needs the full-buffer stride.
- No official embedded-graphics helper. Render into an own `Vec<BltPixel>` and do one full blit.

## Files and volumes
- `boot::get_image_file_system(boot::image_handle())` -> `uefi::fs::FileSystem::new(sfs)`; `fs.read(cstr16!("\\path"))`, `try_exists`, `read_dir`, `read_to_string` (all `&mut self`).
- Other volumes: `boot::find_handles::<SimpleFileSystem>()`, open each, probe, drop the protocol after each probe.
- `PartitionInfo` protocol: `is_system()`, `gpt_partition_entry()` (field accessors nv).
- `DevicePath`: `to_string16(..)`, `node_iter()`, `append_node()`, `append_path()`. Device path of a volume handle: open the `DevicePath` protocol on it (nv), append a file-path node.

## Input
- `system::with_stdin(|i| i.read_key())` -> `Result<Option<Key>>`; `Key::Printable(Char16)` / `Key::Special(ScanCode)`; `i.wait_for_key_event()` -> `Result<Event>`.
- Timeout: `unsafe { boot::create_event(EventType::TIMER, Tpl::CALLBACK, None, None)? }`, `boot::set_timer(&ev, TimerTrigger::Relative(Duration))`, `boot::wait_for_event(&mut [key_ev, timer])` -> index. Must run at `Tpl::APPLICATION`. `boot::close_event`.
- Pointer: `Pointer::read_state()`, `wait_for_input_event()`; present only if firmware exposes it (OVMF: nv).

## Chainload
- `boot::load_image(boot::image_handle(), LoadImageSource::FromDevicePath { device_path: &dp, boot_policy: BootPolicy::ExactMatch })` with the FULL device path, or `FromBuffer { buffer, file_path }`.
- Options: `boot::open_protocol_exclusive::<LoadedImage>(h)`, `unsafe { li.set_load_options(ptr, size_bytes) }` with a UCS-2 NUL-terminated buffer that outlives `start_image`.
- `boot::start_image(h)`. Under Secure Boot an unsigned image gives `ACCESS_DENIED`/`SECURITY_VIOLATION` from load or start. Route: sign with a key enrolled in MOK and start through shim, or Secure Boot off.
- Unload images that are loaded but not started (`boot::unload_image`).

## Variables
- `runtime::set_variable(name: &CStr16, &VariableVendor, VariableAttributes, &[u8])`, `get_variable_boxed`, `variable_exists`, `delete_variable`. `VariableVendor::GLOBAL_VARIABLE` for BootNext/BootOrder (u16 LE payloads: nv). Own variables need an own vendor GUID. Avoid frequent NV writes.

## PNG in no_std
- `minipng` 1.0.0: no_std, no alloc, no deps; caller supplies the buffer (`decode_png_header(..).required_bytes_rgba8bpc()`, `convert_to_rgba8bpc()`). Best fit.
- `zune-png` 0.5.2 with `default-features = false` (no_std + alloc; UEFI build nv). `png` (image-rs) is not no_std.

## QEMU
- uefi-rs xtask: `-machine q35 -m 256M -vga std -drive if=pflash,format=raw,readonly=on,file=<CODE> -drive if=pflash,format=raw,file=<VARS copy> -drive format=raw,file=fat:rw:<esp dir> -serial ... -debugcon file:log`.
- This PC (checked 2026-12-07): `C:\Program Files\qemu\qemu-system-x86_64.exe`, firmware `C:\Program Files\qemu\share\edk2-x86_64-code.fd`, vars template `edk2-i386-vars.fd` (always use a copy).

## Traps
- Disable the watchdog first: `boot::set_watchdog_timer(0, 0x10000, None)` (firmware resets after 5 min otherwise).
- `open_protocol_exclusive` can disconnect drivers; drop every `ScopedProtocol` before `start_image`; re-open after the child returns.
- Handles are valid only while the device stays; do not cache across connect/disconnect.
- Logger output goes to the text console and corrupts the picture: log to serial/debugcon.
- `set_mode` invalidates the framebuffer; `PixelFormat::BltOnly` has no framebuffer; stride may exceed width.
- 4K Blt firmware quirks: nv; do one full-frame blit.
