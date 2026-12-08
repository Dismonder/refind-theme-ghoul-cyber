//! Logging to the first serial port (COM1, 0x3F8) only: the text console would
//! corrupt the graphics picture.
//! shortcut: the UART is not initialised (baud/FIFO), firmware and QEMU leave it usable; upgrade
//! if a real machine ever shows garbage.

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;
use uefi::boot::{EventType, TimerTrigger, Tpl};

const COM1: u16 = 0x3F8;

fn out(port: u16, v: u8) {
    // SAFETY: a byte write to a legacy UART port; x86 UEFI runs at ring 0 with full I/O access,
    // and a missing UART ignores the write.
    unsafe {
        core::arch::asm!("out dx, al", in("dx") port, in("al") v, options(nomem, nostack, preserves_flags))
    };
}

fn inb(port: u16) -> u8 {
    let v: u8;
    // SAFETY: a byte read of a legacy UART status port, no memory access.
    unsafe {
        core::arch::asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack, preserves_flags))
    };
    v
}

struct Com1;

impl Write for Com1 {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // Bounded wait for "transmitter holding register empty" so a dead port cannot hang us.
            for _ in 0..10_000 {
                if inb(COM1 + 5) & 0x20 != 0 {
                    break;
                }
            }
            out(COM1, b);
        }
        Ok(())
    }
}

static TSC_PER_MS: AtomicU64 = AtomicU64::new(0);
static TSC_ZERO: AtomicU64 = AtomicU64::new(0);
static TSC_LAP: AtomicU64 = AtomicU64::new(0);

fn tsc() -> u64 {
    // SAFETY: `rdtsc` reads the time stamp counter; no memory access, available on every x86-64 CPU.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Milliseconds since `init` (0 when the TSC could not be calibrated).
pub fn ms() -> u64 {
    match TSC_PER_MS.load(Ordering::Relaxed) {
        0 => 0,
        per => tsc().wrapping_sub(TSC_ZERO.load(Ordering::Relaxed)) / per,
    }
}

/// Logs the time since the previous `lap` call under `what` (the per-phase timing report).
pub fn lap(what: &str) {
    let per = TSC_PER_MS.load(Ordering::Relaxed).max(1);
    let now = tsc();
    let prev = TSC_LAP.swap(now, Ordering::Relaxed);
    log::info!("TIMING {what}: {} ms", now.wrapping_sub(prev) / per);
}

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, r: &log::Record) {
        let t = ms();
        let _ = write!(
            Com1,
            "\r\nbootmgr: {}: [{:>3}.{:03}] {}\r\n",
            r.level(),
            t / 1000,
            t % 1000,
            r.args()
        );
    }

    fn flush(&self) {}
}

pub fn init() {
    // A second call only fails when a logger is already set, which is fine.
    let _ = log::set_logger(&Logger);
    log::set_max_level(log::LevelFilter::Info);
    // The TSC is calibrated against a firmware timer event (virtual-time driven). `stall` is no
    // good for this: under QEMU TCG it runs several times slower than the wall clock.
    // SAFETY: no notify function is registered, so no callback can outlive the event; the event
    // is closed before returning.
    let Ok(ev) = (unsafe { uefi::boot::create_event(EventType::TIMER, Tpl::CALLBACK, None, None) })
    else {
        return;
    };
    let t0 = tsc();
    if uefi::boot::set_timer(&ev, TimerTrigger::Relative(Duration::from_millis(100))).is_ok() {
        let _ = uefi::boot::wait_for_event(core::slice::from_ref(&ev));
    }
    let t1 = tsc();
    let _ = uefi::boot::close_event(ev);
    TSC_PER_MS.store(((t1 - t0) / 100).max(1), Ordering::Relaxed);
    TSC_ZERO.store(t1, Ordering::Relaxed);
    TSC_LAP.store(t1, Ordering::Relaxed);
}
