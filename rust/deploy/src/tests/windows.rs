//! Ports of the Windows tests: tests/test_windows_disk.py, the Windows parts of
//! tests/test_build_and_deploy_theme.py (WindowsInstallTests, WindowsRefindInstallTests) and
//! tests/test_install_robustness.py (SafetyChecksTests, StaleBootEntryTests). Every system call is
//! faked; nothing touches a real disk, BCD, UAC or network.

use crate::adapt;
use crate::linux::REFIND_DOWNLOAD;
use crate::sys::{Ctx, Runner, ThemeError};
use crate::testkit::*;
use crate::tests::linux::make_theme;
use crate::util::{sha256_bytes, win_drive};
use crate::windows::*;
use std::cell::RefCell;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const REFIND: &str = "{11111111-2222-3333-4444-555555555555}";
const BOOTMGR: &str = "{9dea862c-5cdd-4e70-acc1-f32b344d4795}";
const LOADER: &str = r"\EFI\refind\refind_x64.efi";
const NEW_ENTRY: &str = "{abcdef01-2345-6789-abcd-ef0123456789}";
const VOLUME1: &str = r"\Device\HarddiskVolume1";
const VOLUME7: &str = r"\Device\HarddiskVolume7";
const PAD: &str = "                        ";

/// `bcdedit /enum firmware /v` on a Polish Windows: field names are translated.
fn bcd_firmware() -> String {
    concat!(
        "Menedżer rozruchu oprogramowania układowego\r\n",
        "--------------------------------------------\r\n",
        "identyfikator           {a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}\r\n",
        "displayorder            {9dea862c-5cdd-4e70-acc1-f32b344d4795}\r\n",
        "                        {11111111-2222-3333-4444-555555555555}\r\n",
        "limit czasu             0\r\n",
        "\r\n",
        "Menedżer rozruchu systemu Windows\r\n",
        "---------------------------------\r\n",
        "identyfikator           {9dea862c-5cdd-4e70-acc1-f32b344d4795}\r\n",
        "urządzenie              partition=\\Device\\HarddiskVolume1\r\n",
        "ścieżka                 \\EFI\\Microsoft\\Boot\\bootmgfw.efi\r\n",
        "opis                    Windows Boot Manager\r\n",
        "\r\n",
        "Aplikacja oprogramowania układowego (101fffff)\r\n",
        "----------------------------------------------\r\n",
        "identyfikator           {11111111-2222-3333-4444-555555555555}\r\n",
        "urządzenie              partition=\\Device\\HarddiskVolume1\r\n",
        "ścieżka                 \\EFI\\refind\\refind_x64.efi\r\n",
        "opis                    rEFInd\r\n",
    )
    .to_string()
}

/// The same listing with the rEFInd entry already first in the display order.
fn refind_first_listing() -> String {
    let first = bcd_firmware().replace(
        &format!("{BOOTMGR}\r\n{PAD}{REFIND}"),
        &format!("{REFIND}\r\n{PAD}{BOOTMGR}"),
    );
    assert_ne!(first, bcd_firmware()); // the fixture whitespace changed otherwise
    first
}

/// A firmware listing whose rEFInd entry starts from `device` (as bcdedit prints it).
fn refind_listing(device: &str) -> String {
    format!(
        "Firmware Boot Manager\r\n---------------------\r\nidentifier              {{a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}}\r\n\
         displayorder            {BOOTMGR}\r\n{PAD}{REFIND}\r\n\r\nFirmware Application (101fffff)\r\n\
         -------------------------------\r\nidentifier              {REFIND}\r\ndevice                  {device}\r\n\
         path                    {LOADER}\r\ndescription             rEFInd\r\n"
    )
}

fn without_refind() -> String {
    bcd_firmware().replace("refind_x64", "x")
}

fn zip_bytes(arch: &str) -> Vec<u8> {
    let mut buffer = io::Cursor::new(Vec::new());
    {
        let mut archive = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let base = "refind-bin-0.14.2/refind/";
        for (name, content) in [
            (format!("{base}refind_{arch}.efi"), b"EFI-BINARY".as_slice()),
            (format!("{base}refind_ia32.efi"), b"OTHER-ARCH"),
            (format!("{base}refind.conf-sample"), b"timeout 20\n"),
            (format!("{base}icons/os_win.png"), b"PNG"),
            (format!("{base}icons/../../escape.png"), b"BAD"),
            ("refind-bin-0.14.2/refind-install".to_string(), b"#!/bin/sh"),
        ] {
            archive.start_file(name, options).unwrap();
            archive.write_all(content).unwrap();
        }
        archive.finish().unwrap();
    }
    buffer.into_inner()
}

/// The fake `powershell` and `bcdedit` of WindowsRefindInstallTests._runner.
fn bcd_runner(listing: &str, bitlocker: &'static str, fail_on: Option<&'static str>) -> Recorder {
    let listing = listing.to_string();
    Recorder::new(move |c| {
        if c[0] == "powershell" {
            return done(0, &format!("{bitlocker}\r\n"), "");
        }
        let args = &c[1..];
        if fail_on.is_some_and(|f| args.iter().any(|a| a == f)) {
            return done(1, "", "Odmowa dostępu.");
        }
        if args.starts_with(&["/enum".to_string(), "firmware".to_string()]) {
            return done(0, &listing, "");
        }
        if args.first().map(String::as_str) == Some("/copy") {
            return done(
                0,
                &format!("Wpis został pomyślnie skopiowany do {NEW_ENTRY}.\r\n"),
                "",
            );
        }
        done(0, "Operacja ukończona pomyślnie.\r\n", "")
    })
}

fn bcd(calls: &[Vec<String>]) -> Vec<Vec<String>> {
    calls
        .iter()
        .filter(|c| c[0].to_lowercase().ends_with("bcdedit.exe"))
        .map(|c| c[1..].to_vec())
        .collect()
}

fn powershell_calls(calls: &[Vec<String>]) -> usize {
    calls.iter().filter(|c| c[0] == "powershell").count()
}

fn esp(root: &Path, windows: bool) -> PathBuf {
    let esp = root.join("esp");
    std::fs::create_dir_all(esp.join("EFI").join("Microsoft").join("Boot")).unwrap();
    if windows {
        std::fs::write(
            esp.join("EFI")
                .join("Microsoft")
                .join("Boot")
                .join("bootmgfw.efi"),
            b"MS",
        )
        .unwrap();
    }
    esp
}

/// `_ready`: UEFI, Secure Boot off, an x64 PC.
fn ready_windows() -> Fake {
    let sys = Fake::windows();
    sys.fw_uefi.set(Some(true));
    sys.reg_sb.set(Some(false));
    sys.native.set(Some(0x8664));
    sys
}

fn fetch_x64() -> impl Fn(Option<&Path>) -> crate::sys::Result<Vec<u8>> {
    |_| Ok(zip_bytes("x64"))
}

fn install(
    sys: &Fake,
    runner: &dyn crate::sys::Runner,
    roots: &[PathBuf],
    dry_run: bool,
    fetch: &dyn Fn(Option<&Path>) -> crate::sys::Result<Vec<u8>>,
) -> crate::sys::Result<PathBuf> {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys,
        runner,
        http: &http,
    };
    let options = WindowsInstallOptions {
        dry_run,
        fetch: Some(fetch),
        ..WindowsInstallOptions::default()
    };
    install_refind_windows(&ctx, roots, &options)
}

fn write_marker(directory: &Path) {
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(
        directory.join(REFIND_MARKER),
        serde_json::json!({"loader": LOADER}).to_string(),
    )
    .unwrap();
}

fn err_text(result: crate::sys::Result<PathBuf>) -> String {
    result.unwrap_err().message
}

// ---- BitLockerStateTests -----------------------------------------------------------------------

fn pause(
    code: i32,
    stdout: &'static str,
    stderr: &'static str,
) -> (crate::sys::Result<()>, Vec<Vec<String>>) {
    let sys = Fake::windows();
    let runner = Recorder::new(move |_| done(code, stdout, stderr));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    (pause_bitlocker(&ctx), runner.calls())
}

#[test]
fn known_states_let_the_install_continue() {
    for stdout in ["none\r\n", "off\r\n", "paused\r\n"] {
        let (result, calls) = pause(0, stdout, "");
        result.unwrap();
        assert_eq!(calls.len(), 1, "{stdout:?}");
    }
}

#[test]
fn unknown_state_stops_the_install() {
    for (code, stdout, stderr) in [
        (1, "none\r\n", ""), // right word, but the script failed
        (1, "paused\r\n", ""),
        (1, "", "Access denied"), // Get-CimInstance threw
        (0, "garbage\r\n", ""),
        (0, "", ""),
    ] {
        let (result, _) = pause(code, stdout, stderr);
        assert!(
            result.unwrap_err().message.contains("BitLocker"),
            "{code} {stdout:?} {stderr:?}"
        );
    }
}

#[test]
fn a_paused_bitlocker_is_announced_and_the_script_carries_the_restart_count() {
    let sys = Fake::windows();
    let runner = Recorder::new(|_| done(0, "paused\r\n", ""));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    pause_bitlocker(&ctx).unwrap();
    assert!(
        sys.printed().contains(
            "BitLocker paused for the next 2 restarts - Windows turns it back on by itself"
        )
    );
    let script = runner.calls()[0].last().unwrap().clone();
    assert!(script.starts_with("[Console]::OutputEncoding = [Text.Encoding]::UTF8;"));
    assert!(script.contains("[uint32]2}"));
    // the original also ran this script on real PowerShell with Get-CimInstance replaced by a
    // throwing stub; that needs PowerShell, so the property is checked on the text instead:
    // any query error other than a missing namespace/class stops the install
    assert!(script.contains("'InvalidNamespace','InvalidClass','NotFound'"));
    assert!(script.contains("throw\n}"));
}

// ---- BitLockerBeforeBootChainTests -------------------------------------------------------------

fn volume1(sys: &Fake) {
    *sys.volume.borrow_mut() = Some(VOLUME1.into());
}

fn damaged_install(root: &Path) -> (PathBuf, PathBuf) {
    let esp = esp(root, true);
    let target = esp.join("EFI").join("refind");
    write_marker(&target); // marker and entry are left, the binary is gone
    (esp, target)
}

#[test]
fn restoring_the_binary_pauses_bitlocker_even_when_refind_is_first() {
    let dir = tempfile::tempdir().unwrap();
    let (esp, target) = damaged_install(dir.path());
    let sys = ready_windows();
    volume1(&sys);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (log, binary) = (seen.clone(), target.join("refind_x64.efi"));
    let base = bcd_runner(&refind_first_listing(), "paused", None);
    let runner = Recorder::new(move |c| {
        if c[0] == "powershell" {
            log.borrow_mut().push(binary.exists());
        }
        base.run(c)
    });
    install(&sys, &runner, &[esp], false, &fetch_x64()).unwrap();
    assert_eq!(*seen.borrow(), [false]); // paused once, before the binary was written
    assert_eq!(
        std::fs::read(target.join("refind_x64.efi")).unwrap(),
        b"EFI-BINARY"
    );
    let entries: Vec<String> = bcd(&runner.calls()).iter().map(|c| c[0].clone()).collect();
    assert_eq!(entries, ["/enum"]); // the entry was first already
}

#[test]
fn fresh_install_pauses_bitlocker_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let sys = ready_windows();
    let runner = bcd_runner(&without_refind(), "paused", None);
    install(&sys, &runner, &[esp], false, &fetch_x64()).unwrap();
    assert_eq!(powershell_calls(&runner.calls()), 1);
}

#[test]
fn unreadable_bitlocker_state_writes_nothing() {
    for damaged in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (esp, target) = if damaged {
            damaged_install(dir.path())
        } else {
            let esp = esp(dir.path(), true);
            let target = esp.join("EFI").join("refind");
            (esp, target)
        };
        let sys = ready_windows();
        volume1(&sys);
        let base = bcd_runner(&refind_first_listing(), "paused", None);
        let runner = Recorder::new(move |c| {
            if c[0] == "powershell" {
                done(1, "", "denied")
            } else {
                base.run(c)
            }
        });
        let error = err_text(install(&sys, &runner, &[esp], false, &fetch_x64()));
        assert!(error.contains("BitLocker"), "{error}");
        assert!(!target.join("refind_x64.efi").exists());
        assert!(bcd(&runner.calls()).is_empty());
        assert_eq!(target.exists(), damaged);
    }
}

#[test]
fn dry_run_writes_and_runs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (esp, target) = damaged_install(dir.path());
    let sys = ready_windows();
    let runner = bcd_runner(&refind_first_listing(), "paused", None);
    install(&sys, &runner, &[esp], true, &fetch_x64()).unwrap();
    assert!(runner.calls().is_empty());
    assert!(!target.join("refind_x64.efi").exists());
}

// ---- SecureBootOnRerunTests --------------------------------------------------------------------

struct Ensured {
    calls: Vec<Vec<String>>,
    out: String,
    error: Option<ThemeError>,
}

fn ensure(listing: &str, secure: Option<bool>, dry_run: bool, boot_chain_changed: bool) -> Ensured {
    let dir = tempfile::tempdir().unwrap();
    let refind = dir.path().join("EFI").join("refind");
    write_marker(&refind);
    let sys = Fake::windows();
    volume1(&sys);
    sys.reg_sb.set(secure);
    let runner = bcd_runner(listing, "paused", None);
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let result = ensure_refind_boot_entry(&ctx, &refind, dry_run, boot_chain_changed);
    Ensured {
        calls: runner.calls(),
        out: sys.printed(),
        error: result.err(),
    }
}

#[test]
fn secure_boot_on_blocks_the_boot_order_change() {
    for dry_run in [false, true] {
        let e = ensure(&bcd_firmware(), Some(true), dry_run, false);
        let error = e.error.unwrap().message;
        assert!(error.contains("Secure Boot is ON"), "{error}");
        assert!(error.contains("boot order was not changed"));
        assert!(error.contains("shutdown /r /fw /t 0"));
        assert!(e.calls[0][0].to_lowercase().ends_with("bcdedit.exe"));
        assert!(!e.calls.iter().any(|c| c.contains(&"/set".to_string())));
        let programs: Vec<&str> = e.calls[1..].iter().map(|c| c[0].as_str()).collect();
        if dry_run {
            // nothing is paused, the user is told to do it
            assert!(programs.is_empty());
            assert!(error.contains("Turn BitLocker off"));
        } else {
            // turning Secure Boot off changes the TPM measurements: BitLocker is paused before the
            // user goes into the firmware
            assert_eq!(programs, ["powershell"]);
            assert!(!error.contains("Turn BitLocker off"));
        }
    }
}

#[test]
fn refind_that_is_first_already_warns_with_secure_boot_on() {
    let e = ensure(&refind_first_listing(), Some(true), false, false);
    assert!(e.error.is_none());
    assert!(e.out.contains("first boot entry"));
    assert!(e.out.contains("Secure Boot is ON"));
    assert!(e.out.contains("shutdown /r /fw /t 0"));
    assert_eq!(
        e.calls[1..]
            .iter()
            .map(|c| c[0].as_str())
            .collect::<Vec<_>>(),
        ["powershell"]
    );
    assert!(!e.calls.iter().any(|c| c.contains(&"/set".to_string())));
}

#[test]
fn refind_that_is_first_already_is_a_no_op_with_secure_boot_off() {
    let e = ensure(&refind_first_listing(), Some(false), false, false);
    assert!(e.error.is_none());
    assert_eq!(e.calls.len(), 1);
    assert!(e.out.contains("first boot entry"));
    assert!(!e.out.contains("Secure Boot"));
}

#[test]
fn fresh_install_does_not_read_secure_boot_again() {
    let dir = tempfile::tempdir().unwrap();
    let refind = dir.path().join("EFI").join("refind");
    write_marker(&refind);
    let sys = Fake::windows();
    volume1(&sys);
    let runner = bcd_runner(&refind_first_listing(), "paused", None);
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    ensure_refind_boot_entry(&ctx, &refind, false, true).unwrap();
    assert_eq!(sys.reg_calls.get(), 0);
    assert_eq!(powershell_calls(&runner.calls()), 0);
}

#[test]
fn unknown_secure_boot_warns_and_continues() {
    let e = ensure(&bcd_firmware(), None, false, false);
    assert!(e.error.is_none());
    assert!(e.out.contains("Secure Boot"));
    assert!(e.calls.iter().any(|c| c.contains(&"/addfirst".to_string())));
}

#[test]
fn secure_boot_off_continues() {
    let e = ensure(&bcd_firmware(), Some(false), false, false);
    assert!(e.error.is_none());
    assert!(e.calls.iter().any(|c| c[0] == "powershell"));
    assert!(e.calls.iter().any(|c| c.contains(&"/addfirst".to_string())));
}

#[test]
fn files_just_written_were_checked_by_the_installer() {
    let e = ensure(&bcd_firmware(), None, false, true);
    // BitLocker was paused by the installer before the files were written
    assert!(!e.calls.iter().any(|c| c[0] == "powershell"));
    assert!(e.calls.iter().any(|c| c.contains(&"/addfirst".to_string())));
}

// ---- RollbackReportTests / DirectoryRollbackReportTests ----------------------------------------

fn rollback_run(
    fail_on: &'static str,
    interrupt: bool,
) -> (Option<ThemeError>, String, Vec<Vec<String>>) {
    let dir = tempfile::tempdir().unwrap();
    let refind = dir.path().join("EFI").join("refind");
    write_marker(&refind);
    let sys = Fake::windows();
    sys.reg_sb.set(Some(false));
    let base = bcd_runner(&without_refind(), "paused", Some(fail_on));
    let runner = Recorder::new(move |c| {
        let args = &c[1..];
        if args.first().map(String::as_str) == Some("/delete") {
            return done(1, "", "Access denied");
        }
        if interrupt && args.iter().any(|a| a == fail_on) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        base.run(c)
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let result = ensure_refind_boot_entry(&ctx, &refind, false, false);
    (result.err(), sys.printed(), runner.calls())
}

#[test]
fn failed_rollback_names_the_orphan_entry() {
    let (raised, out, _) = rollback_run("/addfirst", false);
    assert!(raised.unwrap().message.contains("/addfirst")); // the original error is kept
    assert!(out.contains(NEW_ENTRY));
    assert!(out.contains(&format!("bcdedit /delete {NEW_ENTRY}")));
}

#[test]
fn interrupt_still_rolls_the_new_entry_back() {
    // adapted: KeyboardInterrupt has no counterpart; an interrupted command is the same early exit
    let (raised, out, calls) = rollback_run("path", true);
    assert!(raised.is_some());
    let deletes: Vec<_> = calls
        .iter()
        .filter(|c| c.contains(&"/delete".to_string()))
        .collect();
    assert_eq!(deletes.len(), 1);
    assert!(deletes[0].contains(&NEW_ENTRY.to_string()));
    assert!(out.contains(&format!("bcdedit /delete {NEW_ENTRY}"))); // the delete failed too
}

fn directory_rollback(rmtree_works: bool) -> (String, bool, PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let target = esp.join("EFI").join("refind");
    let sys = ready_windows();
    sys.keep_dirs.set(!rmtree_works);
    let base = bcd_runner(&without_refind(), "paused", Some("/addfirst"));
    let runner = Recorder::new(move |c| {
        if c.get(1).map(String::as_str) == Some("/delete") {
            done(1, "", "Access denied")
        } else {
            base.run(c)
        }
    });
    assert!(install(&sys, &runner, &[esp], false, &fetch_x64()).is_err());
    let left = target.exists();
    (sys.printed(), left, target, dir)
}

#[test]
fn a_directory_that_could_not_be_removed_is_reported() {
    let (out, left, target, _dir) = directory_rollback(false);
    assert!(left);
    assert!(out.contains(&format!("bcdedit /delete {NEW_ENTRY}")));
    assert!(out.contains(&format!("could not remove {}", target.display())));
}

#[test]
fn a_removed_directory_is_not_reported() {
    let (out, left, target, _dir) = directory_rollback(true);
    assert!(!left);
    assert!(!out.contains(&format!("could not remove {}", target.display())));
}

// ---- RealMachineArchTests ----------------------------------------------------------------------

#[test]
fn native_machine_beats_the_emulated_environment() {
    for (native, expected) in [(0xAA64u16, "aa64"), (0x8664, "x64"), (0x14C, "ia32")] {
        let sys = Fake::windows();
        sys.set_env("PROCESSOR_ARCHITECTURE", "AMD64");
        sys.native.set(Some(native));
        assert_eq!(windows_efi_arch(&sys).unwrap(), expected, "{native:#x}");
    }
}

#[test]
fn unknown_or_failed_lookup_falls_back_to_the_environment() {
    for native in [None, Some(0), Some(0x1C0)] {
        let sys = Fake::windows();
        sys.set_env("PROCESSOR_ARCHITECTURE", "ARM64");
        sys.native.set(native);
        assert_eq!(windows_efi_arch(&sys).unwrap(), "aa64");
    }
}

#[test]
fn arch_follows_the_os_not_the_python_build() {
    let sys = Fake::windows();
    sys.set_env("PROCESSOR_ARCHITECTURE", "AMD64");
    assert_eq!(windows_efi_arch(&sys).unwrap(), "x64");
    sys.set_env("PROCESSOR_ARCHITECTURE", "x86");
    sys.set_env("PROCESSOR_ARCHITEW6432", "ARM64");
    assert_eq!(windows_efi_arch(&sys).unwrap(), "aa64");
    sys.set_env("PROCESSOR_ARCHITEW6432", "");
    sys.set_env("PROCESSOR_ARCHITECTURE", "RISCV");
    assert_eq!(
        windows_efi_arch(&sys).unwrap_err().message,
        "rEFInd has no version for this processor (RISCV)"
    );
}

// ---- SystemEspChoiceTests ----------------------------------------------------------------------

fn install_into(esps: &[PathBuf]) -> PathBuf {
    let sys = ready_windows();
    let runner = bcd_runner(&without_refind(), "paused", None);
    install(&sys, &runner, esps, false, &fetch_x64()).unwrap()
}

#[test]
fn refind_goes_to_the_first_esp_that_holds_windows() {
    let dir = tempfile::tempdir().unwrap();
    let esp_a = esp(&dir.path().join("a"), true);
    let esp_b = esp(&dir.path().join("b"), true);
    assert_eq!(
        install_into(&[esp_a.clone(), esp_b.clone()]),
        esp_a.join("EFI").join("refind")
    );
    assert!(
        esp_a
            .join("EFI")
            .join("refind")
            .join("refind_x64.efi")
            .is_file()
    );
    assert!(!esp_b.join("EFI").join("refind").exists());
    std::fs::remove_dir_all(esp_a.join("EFI").join("refind")).unwrap();
    assert_eq!(
        install_into(&[esp_b.clone(), esp_a.clone()]),
        esp_b.join("EFI").join("refind")
    );
    assert!(!esp_a.join("EFI").join("refind").exists());
}

#[test]
fn an_esp_without_windows_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let other = esp(&dir.path().join("a"), false);
    let windows = esp(&dir.path().join("b"), true);
    assert_eq!(
        install_into(&[other, windows.clone()]),
        windows.join("EFI").join("refind")
    );
}

#[test]
fn esp_list_keeps_the_order_of_the_system_esp_first_script() {
    // what WINDOWS_ESP_SCRIPT prints: the system ESP (disk 1) first
    let runner = Recorder::new(|_| done(0, "1:1:C\n0:1:S\n", ""));
    assert_eq!(
        list_windows_esps(&runner).unwrap(),
        [(1, 1, "C".to_string()), (0, 1, "S".to_string())]
    );
    let sys = Fake::windows();
    sys.admin.set(true);
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let letters = with_mounted_esps(&ctx, |roots| {
        Ok(roots
            .iter()
            .map(|r| r.to_string_lossy().chars().next().unwrap())
            .collect::<Vec<_>>())
    })
    .unwrap();
    assert_eq!(letters, ['C', 'S']);
}

#[test]
fn lists_esp_partitions() {
    let runner = Recorder::new(|_| done(0, "0:1:\n2:1:S\njunk\n", ""));
    assert_eq!(
        list_windows_esps(&runner).unwrap(),
        [(0, 1, String::new()), (2, 1, "S".to_string())]
    );
}

#[test]
fn the_esp_script_lists_the_system_esp_first() {
    assert!(windows_esp_script().contains("Sort-Object { -not $_.IsSystem }"));
    assert!(windows_esp_script().contains(ESP_GPT_TYPE));
}

#[test]
fn a_failed_esp_listing_and_a_missing_admin_right_are_reported() {
    let failing = Recorder::new(|_| done(1, "", "denied\n"));
    assert_eq!(
        list_windows_esps(&failing).unwrap_err().message,
        "cannot list EFI partitions: denied"
    );
    let sys = Fake::windows();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &failing,
        http: &http,
    };
    let error = with_mounted_esps(&ctx, |_| Ok(())).unwrap_err();
    assert_eq!(
        error.message,
        "changing the EFI partition needs administrator rights"
    );
}

#[test]
fn an_esp_without_a_letter_gets_one_and_loses_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let sys = Fake::windows();
    sys.admin.set(true);
    sys.esp_roots
        .borrow_mut()
        .insert("Z".into(), dir.path().to_path_buf());
    let runner = Recorder::new(|c| {
        let script = c.last().unwrap();
        if script.contains("Get-Partition") {
            done(0, "0:1:\n", "")
        } else {
            done(0, "", "")
        }
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let roots = with_mounted_esps(&ctx, |roots| Ok(roots.to_vec())).unwrap();
    assert_eq!(roots, [dir.path().to_path_buf()]);
    let scripts: Vec<String> = runner
        .calls()
        .iter()
        .map(|c| c.last().unwrap().clone())
        .collect();
    assert!(
        scripts[1].contains(
            "Add-PartitionAccessPath -DiskNumber 0 -PartitionNumber 1 -AccessPath 'Z:\\'"
        )
    );
    assert!(scripts[2].contains(
        "Remove-PartitionAccessPath -DiskNumber 0 -PartitionNumber 1 -AccessPath 'Z:\\'"
    ));
}

// ---- StaleEntryDriveLetterTests ----------------------------------------------------------------

fn stale(device: &str, volume: Option<&str>, drive: &str) -> bool {
    let sys = Fake::windows();
    *sys.volume.borrow_mut() = volume.map(String::from);
    entry_on_other_partition(&sys, &refind_listing(device), REFIND, drive)
}

#[test]
fn drive_letter_form() {
    assert!(!stale("partition=S:", Some(VOLUME1), "S:"));
    assert!(stale("partition=D:", Some(VOLUME1), "S:"));
}

#[test]
fn drive_letter_is_compared_case_insensitively() {
    assert!(!stale("partition=s:", Some(VOLUME1), "S:"));
    assert!(!stale("partition=S:", Some(VOLUME1), "s:"));
}

#[test]
fn volume_device_form() {
    assert!(!stale(&format!("partition={VOLUME1}"), Some(VOLUME1), "S:"));
    assert!(!stale(
        &format!("partition={}", VOLUME1.to_lowercase()),
        Some(VOLUME1),
        "S:"
    ));
    assert!(stale(&format!("partition={VOLUME7}"), Some(VOLUME1), "S:"));
}

#[test]
fn unknown_volume_leaves_the_entry_alone() {
    assert!(!stale(&format!("partition={VOLUME7}"), None, "S:"));
}

// ---- StaleBootEntryTests -----------------------------------------------------------------------

fn stale_boot_entry(volume: Option<&str>) -> (Vec<Vec<String>>, String) {
    let dir = tempfile::tempdir().unwrap();
    let refind = dir.path().join("EFI").join("refind");
    write_marker(&refind);
    let sys = Fake::windows();
    *sys.volume.borrow_mut() = volume.map(String::from);
    sys.reg_sb.set(Some(false));
    let runner = bcd_runner(&refind_first_listing(), "paused", None);
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    ensure_refind_boot_entry(&ctx, &refind, false, false).unwrap();
    (bcd(&runner.calls()), win_drive(&refind.to_string_lossy()))
}

#[test]
fn entry_on_another_disk_is_repointed() {
    let (calls, drive) = stale_boot_entry(Some(VOLUME7));
    assert!(
        calls.contains(&argv(&[
            "/set",
            REFIND,
            "device",
            &format!("partition={drive}")
        ])),
        "{calls:?}"
    );
}

#[test]
fn entry_on_this_disk_is_left_alone() {
    assert_eq!(stale_boot_entry(Some(VOLUME1)).0.len(), 1); // only the listing
}

#[test]
fn unknown_volume_is_left_alone_in_a_rerun() {
    assert_eq!(stale_boot_entry(None).0.len(), 1);
}

// ---- WindowsRefindInstallTests -----------------------------------------------------------------

#[test]
fn parses_translated_bcdedit_by_guid_and_path() {
    let listing = bcd_firmware();
    assert_eq!(
        adapt::find_firmware_entry(&listing, r"\EFI\refind\refind_x64.efi")
            .unwrap()
            .as_deref(),
        Some(REFIND)
    );
    assert_eq!(
        adapt::find_firmware_entry(&listing, r"\EFI\Microsoft\Boot\bootmgfw.efi")
            .unwrap()
            .as_deref(),
        Some(BOOTMGR)
    );
    assert_eq!(
        adapt::find_firmware_entry(&listing, r"\EFI\refind\refind_aa64.efi").unwrap(),
        None
    );
    assert_eq!(
        adapt::firmware_display_order(&listing).unwrap(),
        [BOOTMGR, REFIND]
    );
}

#[test]
fn takes_only_the_needed_files_from_the_zip() {
    let files = refind_files_from_zip(&zip_bytes("x64"), "x64").unwrap();
    let mut names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["icons/os_win.png", "refind.conf", "refind_x64.efi"]);
    assert!(refind_files_from_zip(&zip_bytes("x64"), "aa64").is_err());
}

#[test]
fn rejects_a_zip_that_is_not_the_official_release() {
    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("refind-bin-0.14.2.zip");
    std::fs::write(&fake, zip_bytes("x64")).unwrap();
    let sys = Fake::windows();
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let error = fetch_refind_zip(&ctx, Some(&fake)).unwrap_err();
    assert!(error.message.contains("not the official"), "{error}");
    assert!(error.message.ends_with("; nothing was changed"));
}

#[test]
fn a_damaged_archive_is_a_theme_error() {
    assert!(
        refind_files_from_zip(b"not a zip", "x64")
            .unwrap_err()
            .message
            .starts_with("the rEFInd archive is damaged")
    );
}

type Outcome = Result<&'static [u8], &'static str>;

/// Fake built-in/curl.exe/PowerShell downloads: each is bytes to write or an error.
fn download(
    platform: &str,
    builtin: Outcome,
    curl: Outcome,
    powershell: Outcome,
) -> (crate::sys::Result<Vec<u8>>, Vec<&'static str>, FakeHttp) {
    let calls: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
    let sys = Fake::windows();
    *sys.platform.borrow_mut() = platform.into();
    *sys.file_hook.borrow_mut() = Some(Box::new(|p| p.to_string_lossy().ends_with("curl.exe")));
    let log = calls.clone();
    let http = FakeHttp::new(move |_| {
        log.borrow_mut().push("built-in");
        builtin.map(<[u8]>::to_vec).map_err(io::Error::other)
    });
    let log = calls.clone();
    let runner = Recorder::new(move |c| {
        let name = if c[0].to_lowercase().ends_with("curl.exe") {
            "curl.exe"
        } else {
            "PowerShell"
        };
        log.borrow_mut().push(name);
        let outcome = if name == "curl.exe" { curl } else { powershell };
        match outcome {
            Err(text) => done(1, "", text),
            Ok(bytes) => {
                let target = if name == "curl.exe" {
                    c[c.iter().position(|a| a == "--output").unwrap() + 1].clone()
                } else {
                    let script = c.last().unwrap();
                    let start = script.find("-OutFile '").unwrap() + "-OutFile '".len();
                    script[start..start + script[start..].find('\'').unwrap()].to_string()
                };
                std::fs::write(target, bytes).unwrap();
                done(0, "", "")
            }
        }
    });
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let result = fetch_refind_zip_with(&ctx, None, &sha256_bytes(b"OFFICIAL"), &REFIND_ZIP_URLS);
    let seen = calls.borrow().clone();
    (result, seen, http)
}

#[test]
fn download_survives_missing_root_certificates_on_a_fresh_windows() {
    let (result, calls, _) = download(
        "Windows",
        Err("[SSL: CERTIFICATE_VERIFY_FAILED]"),
        Ok(b"OFFICIAL"),
        Err("unused"),
    );
    assert_eq!(result.unwrap(), b"OFFICIAL");
    assert_eq!(calls, ["built-in", "curl.exe"]);
}

#[test]
fn download_tries_every_method_and_mirror_until_the_checksum_matches() {
    // the built-in method gets a mirror's web page, curl.exe fails behind a proxy, PowerShell works
    let (result, calls, _) = download(
        "Windows",
        Ok(b"<html>mirror page</html>"),
        Err("proxy"),
        Ok(b"OFFICIAL"),
    );
    assert_eq!(result.unwrap(), b"OFFICIAL");
    assert_eq!(calls, ["built-in", "curl.exe", "PowerShell"]);
}

#[test]
fn download_announces_the_method_that_finally_worked() {
    let sys = Fake::windows();
    *sys.file_hook.borrow_mut() = Some(Box::new(|p| p.to_string_lossy().ends_with("curl.exe")));
    let http = FakeHttp::offline();
    let runner = Recorder::new(|c| {
        if c[0].to_lowercase().ends_with("curl.exe") {
            std::fs::write(
                &c[c.iter().position(|a| a == "--output").unwrap() + 1],
                b"OFFICIAL",
            )
            .unwrap();
        }
        done(0, "", "")
    });
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    fetch_refind_zip_with(&ctx, None, &sha256_bytes(b"OFFICIAL"), &REFIND_ZIP_URLS).unwrap();
    assert!(
        sys.printed()
            .contains("downloading rEFInd 0.14.2...\ndownloaded with curl.exe\n"),
        "{}",
        sys.printed()
    );
}

#[test]
fn download_without_internet_explains_and_changes_nothing() {
    let offline: Outcome = Err("getaddrinfo failed");
    let (result, calls, _) = download("Windows", offline, offline, offline);
    let error = result.unwrap_err().message;
    assert!(error.contains("--refind-zip"), "{error}");
    assert!(error.contains("Nothing was changed"));
    assert!(error.contains(REFIND_DOWNLOAD));
    assert_eq!(calls.len(), 3 * REFIND_ZIP_URLS.len());
}

#[test]
fn download_on_linux_uses_the_built_in_method_only() {
    let (result, calls, _) = download("Linux", Err("offline"), Ok(b"OFFICIAL"), Ok(b"OFFICIAL"));
    assert!(result.is_err());
    assert!(calls.iter().all(|c| *c == "built-in"));
    assert_eq!(calls.len(), 2);
}

#[test]
fn errors_of_any_kind_do_not_stop_the_other_methods() {
    // BadStatusLine / IncompleteRead / TimeoutExpired in the original: here any io::Error kind
    for kind in [
        io::ErrorKind::InvalidData,
        io::ErrorKind::UnexpectedEof,
        io::ErrorKind::TimedOut,
    ] {
        let sys = Fake::windows();
        *sys.file_hook.borrow_mut() = Some(Box::new(|p| p.to_string_lossy().ends_with("curl.exe")));
        let http = FakeHttp::new(move |_| Err(io::Error::from(kind)));
        let runner = Recorder::new(|c| {
            if c[0].to_lowercase().ends_with("curl.exe") {
                std::fs::write(
                    &c[c.iter().position(|a| a == "--output").unwrap() + 1],
                    b"the official zip",
                )
                .unwrap();
            }
            done(0, "", "")
        });
        let ctx = Ctx {
            sys: &sys,
            runner: &runner,
            http: &http,
        };
        let got = fetch_refind_zip_with(
            &ctx,
            None,
            &sha256_bytes(b"the official zip"),
            &REFIND_ZIP_URLS,
        )
        .unwrap();
        assert_eq!(got, b"the official zip", "{kind:?}");
    }
}

#[test]
fn http_protocol_errors_end_as_theme_error() {
    let sys = Fake::linux(); // only the built-in method exists
    let http = FakeHttp::new(|_| Err(io::Error::from(io::ErrorKind::InvalidData)));
    let runner = no_runner();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let error = fetch_refind_zip(&ctx, None).unwrap_err();
    assert!(
        error.message.starts_with("cannot download rEFInd"),
        "{error}"
    );
}

#[test]
fn installs_refind_as_a_new_first_boot_entry() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let sys = ready_windows();
    let runner = bcd_runner(
        &bcd_firmware().replace("refind_x64", "other"),
        "paused",
        None,
    );
    let target = install(
        &sys,
        &runner,
        std::slice::from_ref(&esp),
        false,
        &fetch_x64(),
    )
    .unwrap();
    assert_eq!(target, esp.join("EFI").join("refind"));
    assert_eq!(
        std::fs::read(target.join("refind_x64.efi")).unwrap(),
        b"EFI-BINARY"
    );
    assert_eq!(
        std::fs::read(target.join("refind.conf")).unwrap(),
        b"timeout 20\n"
    );
    assert!(target.join("icons").join("os_win.png").is_file());
    assert!(!target.join("refind_ia32.efi").exists());
    assert!(!walk(dir.path()).iter().any(|p| p.ends_with("escape.png")));
    let marker: serde_json::Value =
        serde_json::from_slice(&std::fs::read(target.join(REFIND_MARKER)).unwrap()).unwrap();
    assert_eq!(marker["loader"], r"\EFI\refind\refind_x64.efi");
    assert_eq!(marker["version"], "0.14.2");
    assert_eq!(marker["installed"], "2026-12-07T10:20:30");
    let calls = runner.calls();
    let bitlocker = calls.iter().position(|c| c[0] == "powershell").unwrap();
    let first_change = calls
        .iter()
        .position(|c| c.contains(&"/copy".to_string()))
        .unwrap();
    assert!(bitlocker < first_change);
    let drive = win_drive(&target.to_string_lossy());
    assert_eq!(
        bcd(&calls)[1..],
        [
            argv(&["/copy", "{bootmgr}", "/d", "rEFInd"]),
            argv(&["/set", NEW_ENTRY, "device", &format!("partition={drive}")]),
            argv(&["/set", NEW_ENTRY, "path", r"\EFI\refind\refind_x64.efi"]),
            argv(&[
                "/set",
                "{fwbootmgr}",
                "displayorder",
                NEW_ENTRY,
                "/addfirst"
            ]),
        ]
    );
    assert!(
        !bcd(&calls)
            .iter()
            .any(|c| c.contains(&"{bootmgr}".to_string()) && c.contains(&"/set".to_string()))
    );
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root).unwrap().flatten() {
        found.push(entry.path());
        if entry.path().is_dir() {
            found.extend(walk(&entry.path()));
        }
    }
    found
}

#[test]
fn failed_boot_entry_removes_everything_it_added() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let sys = ready_windows();
    let runner = bcd_runner("", "paused", Some("/addfirst"));
    assert!(
        install(
            &sys,
            &runner,
            std::slice::from_ref(&esp),
            false,
            &fetch_x64()
        )
        .is_err()
    );
    assert!(!esp.join("EFI").join("refind").exists());
    assert!(bcd(&runner.calls()).contains(&argv(&["/delete", NEW_ENTRY])));
}

#[test]
fn bitlocker_that_cannot_be_paused_stops_before_the_boot_order() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let sys = ready_windows();
    let runner = bcd_runner("", "", None);
    let error = err_text(install(
        &sys,
        &runner,
        std::slice::from_ref(&esp),
        false,
        &fetch_x64(),
    ));
    assert!(error.contains("BitLocker"), "{error}");
    assert!(bcd(&runner.calls()).is_empty()); // BitLocker is checked first
    assert!(!esp.join("EFI").join("refind").exists());
}

#[test]
fn secure_boot_or_legacy_bios_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let runner = bcd_runner("", "paused", None);
    for (uefi, secure, text) in [(true, true, "shutdown /r /fw"), (false, false, "legacy")] {
        let sys = Fake::windows();
        sys.fw_uefi.set(Some(uefi));
        sys.reg_sb.set(Some(secure));
        let error = err_text(install(
            &sys,
            &runner,
            std::slice::from_ref(&esp),
            false,
            &fetch_x64(),
        ));
        assert!(error.contains(text), "{error}");
    }
    // Secure Boot on: only BitLocker is paused, ahead of the firmware change
    let calls = runner.calls();
    assert_eq!(
        calls.iter().map(|c| c[0].as_str()).collect::<Vec<_>>(),
        ["powershell"]
    );
    assert!(calls[0].last().unwrap().contains("DisableKeyProtectors"));
    assert!(!esp.join("EFI").join("refind").exists());
}

#[test]
fn never_overwrites_a_folder_it_does_not_own() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    std::fs::create_dir(esp.join("EFI").join("refind")).unwrap();
    std::fs::write(esp.join("EFI").join("refind").join("notes.txt"), "mine").unwrap();
    let sys = ready_windows();
    let runner = bcd_runner("", "paused", None);
    let error = err_text(install(
        &sys,
        &runner,
        std::slice::from_ref(&esp),
        false,
        &fetch_x64(),
    ));
    assert!(
        error.ends_with("exists but holds no working rEFInd; move it away and try again"),
        "{error}"
    );
    assert_eq!(
        std::fs::read_to_string(esp.join("EFI").join("refind").join("notes.txt")).unwrap(),
        "mine"
    );
    assert!(runner.calls().is_empty());
}

#[test]
fn full_esp_is_refused_before_any_change() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let sys = ready_windows();
    sys.free.set(1);
    let runner = bcd_runner("", "paused", None);
    let error = err_text(install(&sys, &runner, &[esp], false, &fetch_x64()));
    assert!(error.contains("MB free"), "{error}");
    assert!(runner.calls().is_empty());
}

#[test]
fn no_esp_is_an_error_and_a_dry_run_only_describes() {
    let sys = ready_windows();
    let runner = no_runner();
    assert_eq!(
        err_text(install(&sys, &runner, &[], false, &fetch_x64())),
        "no EFI system partition was found on this PC"
    );
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let target = install(
        &sys,
        &runner,
        std::slice::from_ref(&esp),
        true,
        &fetch_x64(),
    )
    .unwrap();
    assert_eq!(target, esp.join("EFI").join("refind"));
    assert!(
        sys.printed()
            .starts_with("dry run: would download rEFInd 0.14.2 (SHA-256 checked), copy it to ")
    );
}

#[test]
fn rerun_only_puts_refind_first_again() {
    let dir = tempfile::tempdir().unwrap();
    let refind = dir.path().join("EFI").join("refind");
    write_marker(&refind);
    let sys = Fake::windows();
    volume1(&sys);
    sys.reg_sb.set(Some(false));
    let runner = bcd_runner(&bcd_firmware(), "paused", None);
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    ensure_refind_boot_entry(&ctx, &refind, false, false).unwrap();
    assert_eq!(
        bcd(&runner.calls())[1..],
        [argv(&[
            "/set",
            "{fwbootmgr}",
            "displayorder",
            REFIND,
            "/addfirst"
        ])]
    );
    assert!(runner.calls().iter().any(|c| c[0] == "powershell"));

    let runner = bcd_runner(&refind_first_listing(), "paused", None);
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    ensure_refind_boot_entry(&ctx, &refind, false, false).unwrap();
    assert_eq!(bcd(&runner.calls()).len(), 1);
    assert!(!runner.calls().iter().any(|c| c[0] == "powershell"));
}

#[test]
fn damaged_marker_is_reported_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let sys = Fake::windows();
    let runner = bcd_runner(&bcd_firmware(), "paused", None);
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    for content in [
        "{}",
        "not json",
        r#"{"loader": "\\EFI\\Microsoft\\Boot\\bootmgfw.efi"}"#,
        "[]",
        r#"{"loader": 5}"#,
    ] {
        std::fs::write(dir.path().join(REFIND_MARKER), content).unwrap();
        let error = ensure_refind_boot_entry(&ctx, dir.path(), false, false).unwrap_err();
        assert!(error.message.contains(REFIND_MARKER), "{content}: {error}");
    }
    assert!(runner.calls().is_empty());
    std::fs::write(dir.path().join(REFIND_MARKER), "{}").unwrap();
    assert_eq!(
        refind_marker_loader(dir.path()).unwrap_err().message,
        format!(
            "damaged {}: 'loader'",
            dir.path().join(REFIND_MARKER).display()
        )
    );
}

// ---- install_theme_windows / remove ------------------------------------------------------------

fn fake_refind(root: &Path) -> PathBuf {
    let refind = root.join("esp").join("EFI").join("refind");
    std::fs::create_dir_all(&refind).unwrap();
    std::fs::write(refind.join("refind.conf"), b"timeout 20\r\n").unwrap();
    std::fs::write(refind.join("refind_x64.efi"), b"efi").unwrap();
    refind
}

fn theme_install(
    sys: &Fake,
    theme: &Path,
    refind: Option<&Path>,
    runner: &dyn Runner,
    dry_run: bool,
) -> crate::sys::Result<PathBuf> {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys,
        runner,
        http: &http,
    };
    let fetch = fetch_x64();
    let options = WindowsInstallOptions {
        dry_run,
        fetch: Some(&fetch),
        ..WindowsInstallOptions::default()
    };
    install_theme_windows(&ctx, theme, refind, &options, None)
}

#[test]
fn installs_theme_and_activates_it_with_backup() {
    let dir = tempfile::tempdir().unwrap();
    let (theme, refind) = (make_theme(dir.path()), fake_refind(dir.path()));
    let sys = Fake::windows();
    theme_install(&sys, &theme, Some(&refind), &no_runner(), false).unwrap();
    let config = std::fs::read(refind.join("refind.conf")).unwrap();
    assert!(
        String::from_utf8(config)
            .unwrap()
            .contains("\r\ninclude themes/ghoul-cyber/theme.conf\r\n")
    );
    assert!(
        refind
            .join("themes")
            .join("ghoul-cyber")
            .join("background.png")
            .is_file()
    );
    let backups = std::fs::read_dir(&refind)
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("refind.conf.ghoul-cyber-")
        })
        .count();
    assert_eq!(backups, 1);
    assert!(
        sys.printed()
            .ends_with("ghoul-cyber installed and activated in rEFInd\n")
    );
}

#[test]
fn failure_rolls_everything_back() {
    let dir = tempfile::tempdir().unwrap();
    let (theme, refind) = (make_theme(dir.path()), fake_refind(dir.path()));
    std::fs::write(refind.join("refind.conf"), b"timeout 20\r\n\xff").unwrap(); // not UTF-8: activation fails
    let sys = Fake::windows();
    let error = theme_install(&sys, &theme, Some(&refind), &no_runner(), false).unwrap_err();
    assert_eq!(error.message, "refind.conf must be UTF-8");
    assert_eq!(
        std::fs::read(refind.join("refind.conf")).unwrap(),
        b"timeout 20\r\n\xff"
    );
    assert!(
        !refind
            .join("themes")
            .join("ghoul-cyber")
            .join("background.png")
            .exists()
    );
}

#[test]
fn dry_run_describes_the_theme_install_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (theme, refind) = (make_theme(dir.path()), fake_refind(dir.path()));
    let sys = Fake::windows();
    theme_install(&sys, &theme, Some(&refind), &no_runner(), true).unwrap();
    assert!(sys.printed().contains("dry run: would copy the theme to "));
    assert!(!refind.join("themes").exists());
}

/// A runner for a PC whose ESP (disk 0, partition 1) already has the drive letter S.
fn esp_runner(listing: &str) -> Recorder {
    let base = bcd_runner(listing, "paused", None);
    Recorder::new(move |c| {
        if c[0] == "powershell" && c.last().unwrap().contains("Get-Partition") {
            return done(0, "0:1:S\n", "");
        }
        base.run(c)
    })
}

#[test]
fn install_theme_installs_refind_first_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let esp = esp(dir.path(), true);
    let sys = ready_windows();
    sys.admin.set(true);
    sys.esp_roots.borrow_mut().insert("S".into(), esp.clone());
    let runner = esp_runner("");
    let refind = theme_install(&sys, &theme, None, &runner, false).unwrap();
    assert_eq!(
        crate::util::resolve(&refind),
        crate::util::resolve(&esp.join("EFI").join("refind"))
    );
    let conf = std::fs::read(refind.join("refind.conf")).unwrap();
    assert!(
        String::from_utf8(conf)
            .unwrap()
            .contains("include themes/ghoul-cyber/theme.conf")
    );
    assert!(
        refind
            .join("themes")
            .join("ghoul-cyber")
            .join("background.png")
            .is_file()
    );
    assert!(
        sys.printed()
            .contains("rEFInd is not installed yet - installing it first")
    );
}

#[test]
fn install_theme_uses_the_rerun_path_of_a_refind_it_installed_before() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let esp = esp(dir.path(), true);
    let refind = esp.join("EFI").join("refind");
    std::fs::create_dir_all(&refind).unwrap();
    std::fs::write(refind.join("refind.conf"), "timeout 5\n").unwrap();
    std::fs::write(refind.join("refind_x64.efi"), b"MZ").unwrap();
    write_marker(&refind);
    let sys = ready_windows();
    sys.admin.set(true);
    volume1(&sys);
    sys.esp_roots.borrow_mut().insert("S".into(), esp);
    let runner = esp_runner(&refind_first_listing());
    theme_install(&sys, &theme, None, &runner, false).unwrap();
    assert!(sys.printed().contains("rEFInd found in: "));
    assert!(sys.printed().contains("rEFInd is the first boot entry"));
}

#[test]
fn remove_deletes_only_what_it_installed() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let refind = esp.join("EFI").join("refind");
    write_marker(&refind);
    let sys = Fake::windows();
    sys.admin.set(true);
    sys.esp_roots.borrow_mut().insert("S".into(), esp.clone());
    let runner = esp_runner(&bcd_firmware());
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    remove_refind_windows(&ctx, false).unwrap();
    assert!(!refind.exists());
    assert!(
        esp.join("EFI")
            .join("Microsoft")
            .join("Boot")
            .join("bootmgfw.efi")
            .is_file()
    );
    assert!(bcd(&runner.calls()).contains(&argv(&["/delete", REFIND])));
    let error = remove_refind_windows(&ctx, false).unwrap_err();
    assert_eq!(
        error.message,
        "no rEFInd installed by this program was found; nothing was changed"
    );
}

#[test]
fn remove_dry_run_changes_nothing_and_a_first_entry_pauses_bitlocker() {
    let dir = tempfile::tempdir().unwrap();
    let esp = esp(dir.path(), true);
    let refind = esp.join("EFI").join("refind");
    write_marker(&refind);
    let sys = Fake::windows();
    sys.admin.set(true);
    sys.esp_roots.borrow_mut().insert("S".into(), esp);
    let runner = esp_runner(&bcd_firmware());
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    remove_refind_windows(&ctx, true).unwrap();
    assert!(refind.exists());
    assert!(!bcd(&runner.calls()).iter().any(|c| c[0] == "/delete"));
    assert!(
        sys.printed()
            .contains("dry run: would remove the 'rEFInd' boot entry and ")
    );
    // rEFInd first in the display order: BitLocker is paused before the entry goes
    let runner = esp_runner(&refind_first_listing());
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    remove_refind_windows(&ctx, false).unwrap();
    let kinds: Vec<&str> = runner
        .calls()
        .iter()
        .filter(|c| c[0] == "powershell")
        .map(|c| {
            if c.last().unwrap().contains("DisableKeyProtectors") {
                "bitlocker"
            } else {
                "esp"
            }
        })
        .collect();
    assert_eq!(kinds, ["esp", "bitlocker"]);
}

// ---- the Windows safety checks of test_install_robustness --------------------------------------

#[test]
fn system_esp_is_listed_first() {
    assert!(windows_esp_script().contains("Sort-Object { -not $_.IsSystem }"));
}

#[test]
fn unknown_bitlocker_state_is_not_treated_as_off() {
    let script = windows_bitlocker_pause_script();
    assert!(script.contains("'InvalidNamespace','InvalidClass','NotFound'"));
    assert!(script.contains("throw\n}")); // any other query error stops the install
}

#[test]
fn run_windows_remove_needs_windows() {
    let sys = Fake::linux();
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let error = run_windows_remove(&ctx, false, Path::new("exe")).unwrap_err();
    assert_eq!(
        error.message,
        "--remove-refind is for Windows; on Linux remove the refind package instead"
    );
}

#[test]
fn an_unpaired_marker_in_refind_conf_stops_the_windows_install_before_anything_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (theme, refind) = (make_theme(dir.path()), fake_refind(dir.path()));
    let text = b"timeout 20\r\n# END ghoul-cyber managed theme\r\nmy own line\r\n";
    std::fs::write(refind.join("refind.conf"), text).unwrap();
    let sys = Fake::windows();
    let error = theme_install(&sys, &theme, Some(&refind), &no_runner(), false).unwrap_err();
    assert!(
        error
            .message
            .starts_with("refind.conf has an unpaired ghoul-cyber marker line")
    );
    assert!(error.message.ends_with("Nothing was changed"));
    assert_eq!(std::fs::read(refind.join("refind.conf")).unwrap(), text);
    assert!(!refind.join("themes").join("ghoul-cyber").exists());
}
