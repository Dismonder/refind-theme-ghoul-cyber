//! `RealRunner` (the process spawner behind `run_command`) and the Win32 probes, on this PC. Only
//! harmless commands run (`cmd /c echo`, a missing program, an exit code); the probes only read.
//! `run_command` in Python has no timeout and no shell: the same holds here, so there is none to test.

use crate::sys::Runner;
use std::io::ErrorKind;

fn run(argv: &[&str]) -> std::io::Result<crate::sys::CommandOutput> {
    let argv: Vec<String> = argv.iter().map(ToString::to_string).collect();
    crate::sys::RealRunner.run(&argv)
}

#[cfg(windows)]
fn shell(script: &str) -> Vec<&str> {
    vec!["cmd", "/c", script]
}

#[cfg(unix)]
fn shell(script: &str) -> Vec<&str> {
    vec!["sh", "-c", script]
}

#[test]
fn stdout_is_captured_with_normalised_newlines() {
    let out = run(&shell("echo hello")).unwrap();
    assert_eq!(
        (out.code, out.stdout.as_str(), out.stderr.as_str()),
        (0, "hello\n", "")
    );
}

#[test]
fn a_failing_command_keeps_its_exit_code() {
    let out = run(&shell("exit 3")).unwrap();
    assert_eq!((out.code, out.stdout.as_str()), (3, ""));
    // run_command(check=True) raises on it
    assert_eq!(crate::sys::check_command(out).unwrap_err().code, 3);
}

#[test]
fn stderr_is_captured_apart_from_stdout() {
    let out = run(&shell("echo oops 1>&2")).unwrap();
    assert_eq!(out.code, 0);
    assert_eq!(out.stdout, "");
    assert_eq!(out.stderr.trim(), "oops");
}

#[test]
fn the_child_runs_with_the_c_locale() {
    // run_command sets LC_ALL=C and LANG=C
    let script = if cfg!(windows) {
        "echo %LC_ALL%-%LANG%"
    } else {
        "echo $LC_ALL-$LANG"
    };
    assert_eq!(run(&shell(script)).unwrap().stdout, "C-C\n");
}

#[test]
fn a_missing_program_is_an_os_error_not_an_exit_code() {
    // subprocess.run raises FileNotFoundError
    let error = run(&["ghoul-no-such-program-4f9c"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

#[test]
fn an_empty_command_is_refused() {
    let error = crate::sys::RealRunner.run(&[]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
}

#[cfg(windows)]
#[test]
fn a_native_tool_is_read_in_the_oem_code_page() {
    // `cmd` writes the text in the OEM page; the runner reads it back through GetOEMCP. Only the
    // Polish page (852) holds all of these letters, so the check is for that PC.
    if crate::win::oem_code_page() == 852 {
        assert_eq!(run(&shell("echo zażółć")).unwrap().stdout, "zażółć\n");
    }
}

#[cfg(windows)]
mod win32 {
    use crate::sys::{RealSystem, System};
    use crate::win;

    #[test]
    fn the_pc_reports_one_of_the_known_machine_types() {
        let machine =
            win::native_machine().expect("IsWow64Process2 answers on Windows 10 or later");
        assert!([0x8664, 0xAA64, 0x14C].contains(&machine), "{machine:#x}");
        assert_eq!(RealSystem.native_machine(), Some(machine));
    }

    #[test]
    fn the_system_drive_is_a_harddisk_volume() {
        let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let device = win::volume_device(&system_drive).expect("the system drive has a device");
        assert!(device.starts_with(r"\Device\HarddiskVolume"), "{device}");
        assert_eq!(RealSystem.volume_device(&system_drive), Some(device));
    }

    #[test]
    fn unknown_or_empty_drive_names_have_no_device() {
        assert_eq!(win::volume_device(""), None);
        assert_eq!(win::volume_device("NO-SUCH-DEVICE:"), None);
        assert_eq!(win::volume_device("C:\0"), None);
    }

    #[test]
    fn oem_page_is_a_real_code_page() {
        let page = win::oem_code_page();
        assert!(page > 0, "{page}");
        assert!(
            crate::codepage::decode(page, b"abc").is_some() || page == 720,
            "page {page} has no table"
        );
    }

    /// `cargo test -- --ignored --nocapture probe_values`: the values to compare with Python
    /// (`windows_native_machine()`, `_volume_device(...)`, `GetOEMCP()`).
    #[test]
    #[ignore = "prints values for a manual comparison with the Python original"]
    fn probe_values() {
        println!("native_machine {:#x}", win::native_machine().unwrap_or(0));
        for drive in ["C:", "R:", "F:", "Z:", ""] {
            println!("volume_device {drive:?} {:?}", win::volume_device(drive));
        }
        println!("oemcp {}", win::oem_code_page());
    }
}
