//! Ports of tests/test_windows_elevation.py, the elevation/plan/state parts of
//! tests/test_install_robustness.py, tests/test_dependencies.py (ElevatedChildTests and the LF
//! writer), tests/test_build_and_deploy_theme.py (plan JSON) and tests/test_robustness.py (the
//! system-output parsers), plus the hash validation of the theme state.

use crate::adapt::{self, BootTarget, DeploymentPlan};
use crate::detect::powershell;
use crate::files::{self, ImageVerifier};
use crate::plan::deployment_plan_from_json;
use crate::sys::{
    Ctx, Result, ThemeError, check_command, command_encoding, decode_output, finish_command,
};
use crate::testkit::*;
use crate::tests::linux::make_theme;
use crate::util::{ps_quote, write_text_lf};
use crate::windows::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

const CURLY: &str = "\u{2018}\u{2019}\u{201a}\u{201b}";

// ---- PowerShellQuoteTests ----------------------------------------------------------------------

#[test]
fn every_powershell_single_quote_is_doubled() {
    assert_eq!(ps_quote("a'b"), "'a''b'");
    for quote in std::iter::once('\'').chain(CURLY.chars()) {
        assert_eq!(
            ps_quote(&format!("Jan{quote}s")),
            format!("'Jan{quote}{quote}s'"),
            "{quote:?}"
        );
    }
}

#[test]
fn elevation_script_survives_typographic_apostrophes() {
    let script = elevation_script(
        "C:\\Users\\Jan\u{2019}s\\python.exe",
        &argv(&["C:\\Users\\Jan\u{2018}s dir\\build.py", "--_log", "x.log"]),
    );
    assert!(script.contains("-FilePath 'C:\\Users\\Jan\u{2019}\u{2019}s\\python.exe'"));
    assert!(script.contains("Jan\u{2018}\u{2018}s dir"));
}

#[test]
fn command_line_survives_spaces_and_apostrophes() {
    let script = elevation_script(
        r"C:\Users\O'Brien\Python\python.exe",
        &argv(&[
            r"C:\Users\Jan Kowalski\pliki do boot\build_and_deploy_theme.py",
            "--_log",
            "x y.log",
        ]),
    );
    assert!(script.contains(r"-FilePath 'C:\Users\O''Brien\Python\python.exe'"));
    assert!(script.contains(
        "-ArgumentList '\"C:\\Users\\Jan Kowalski\\pliki do boot\\build_and_deploy_theme.py\" --_log \"x y.log\"'"
    ));
    assert!(script.contains("exit 1223")); // a cancelled UAC prompt is not success
}

// ---- download fallbacks ------------------------------------------------------------------------

fn method_command(sys: &Fake, name: &str, url: &str, target: &Path) -> Vec<String> {
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys,
        runner: &runner,
        http: &http,
    };
    match download_methods(&ctx, url, target)
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap()
        .1
    {
        DownloadKind::Tool(command) => command,
        DownloadKind::Builtin => panic!("not a tool"),
    }
}

#[test]
fn download_fallback_quotes_typographic_apostrophes() {
    let sys = Fake::windows();
    let command = method_command(
        &sys,
        "PowerShell",
        "https://x.test/a\u{2019}b.zip",
        Path::new("C:/Users/Jan\u{2019}s/refind.zip"),
    );
    let script = command.last().unwrap();
    assert!(script.contains("a\u{2019}\u{2019}b.zip"));
    assert!(script.contains("Jan\u{2019}\u{2019}s"));
}

#[test]
fn powershell_download_is_bounded_and_uses_the_proxy_credentials() {
    let sys = Fake::windows();
    let script = method_command(
        &sys,
        "PowerShell",
        "https://x.test/r.zip",
        Path::new("r.zip"),
    )
    .pop()
    .unwrap();
    assert!(script.contains("-TimeoutSec"));
    assert!(script.contains("DefaultWebProxy.Credentials"));
    assert!(script.contains("DefaultNetworkCredentials"));
}

#[test]
fn curl_download_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("System32")).unwrap();
    std::fs::write(dir.path().join("System32").join("curl.exe"), b"").unwrap();
    let sys = Fake::windows();
    sys.set_env("SystemRoot", &dir.path().to_string_lossy());
    let command = method_command(&sys, "curl.exe", "https://x.test/r.zip", Path::new("r.zip"));
    assert!(command.contains(&"--max-time".to_string()));
    assert!(command.contains(&"--max-filesize".to_string()));
    // without curl.exe there are only the built-in method and PowerShell
    let none = Fake::windows();
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &none,
        runner: &runner,
        http: &http,
    };
    let names: Vec<String> = download_methods(&ctx, "u", Path::new("t"))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["built-in", "PowerShell"]);
}

// ---- ElevatedLogTests --------------------------------------------------------------------------

struct Elevated {
    error: Option<String>,
    printed: String,
    left: bool,
    scripts: Vec<String>,
}

fn run_elevated_with(
    code: i32,
    stdout: &'static str,
    stderr: &'static str,
    content: &'static str,
    dry_run: bool,
) -> Elevated {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unpredictable-name.log");
    let sys = Fake::windows();
    *sys.temp_file.borrow_mut() = Some(path.clone());
    let log = path.clone();
    let runner = Recorder::new(move |_| {
        if !content.is_empty() {
            std::fs::write(&log, content).unwrap();
        }
        done(code, stdout, stderr)
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let result = run_elevated(
        &ctx,
        Path::new(r"C:\apps\deploy.exe"),
        &argv(&["--_windows-remove"]),
        dry_run,
    );
    Elevated {
        error: result.err().map(|e| e.message),
        printed: sys.printed(),
        left: path.exists(),
        scripts: runner
            .calls()
            .iter()
            .map(|c| c.last().unwrap().clone())
            .collect(),
    }
}

#[test]
fn log_name_is_created_by_the_parent_and_not_predictable() {
    let sys = Fake::windows(); // the default temp file: a fresh unpredictable name
    let runner = Recorder::new(|_| done(0, "", ""));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    run_elevated(
        &ctx,
        Path::new("deploy.exe"),
        &argv(&["--_windows-remove"]),
        false,
    )
    .unwrap();
    let script = runner.calls()[0].last().unwrap().clone();
    assert!(!script.contains(&format!("ghoul-cyber-install-{}.log", std::process::id())));
    assert!(script.contains("ghoul-cyber-install-"));
}

#[test]
fn the_elevated_command_line_is_this_executable_with_the_hidden_arguments() {
    let e = run_elevated_with(0, "", "", "", true);
    let script = &e.scripts[0];
    assert!(
        script.contains(r"-FilePath 'C:\apps\deploy.exe'"),
        "{script}"
    );
    assert!(script.contains("--_windows-remove --_log "), "{script}");
    assert!(script.ends_with("exit $p.ExitCode"));
    assert!(script.contains(".log --dry-run'"), "{script}");
    assert!(
        e.printed
            .contains("asking Windows for administrator rights (UAC)...\n")
    );
}

#[test]
fn real_error_of_the_child_is_not_reported_as_cancelled() {
    let e = run_elevated_with(2, "", "", "ghoul-cyber: boom\n", false);
    let error = e.error.unwrap();
    assert!(error.contains("stopped with an error (code 2)"), "{error}");
    assert!(!error.contains("cancelled"));
    assert!(e.printed.contains("ghoul-cyber: boom"));
    assert!(!e.left);
}

#[test]
fn successful_child_prints_its_log_and_removes_it() {
    let e = run_elevated_with(0, "", "", "installed\n", false);
    assert!(e.error.is_none());
    assert!(e.printed.contains("installed"));
    assert!(!e.left);
}

#[test]
fn cancelled_uac_includes_the_powershell_detail() {
    let e = run_elevated_with(1223, "The operation was canceled", "", "", false);
    let error = e.error.unwrap();
    assert!(error.contains("Nothing was changed"), "{error}");
    assert!(error.contains("The operation was canceled"));
    assert!(!e.left);
}

#[test]
fn cancelled_uac_reports_nothing_changed() {
    let e = run_elevated_with(1223, "", "", "", true);
    assert!(e.error.unwrap().ends_with(". Nothing was changed"));
}

#[test]
fn powershell_failure_without_child_output_is_not_a_real_error() {
    let e = run_elevated_with(1, "", "ParserError", "", false);
    let error = e.error.unwrap();
    assert!(error.contains("Nothing was changed"));
    assert!(error.contains("ParserError"));
}

#[test]
fn parent_reports_a_crashed_child_as_an_error_not_a_cancel() {
    // the child half (main) is not part of this crate: what it leaves in the log is simulated
    let e = run_elevated_with(
        1,
        "",
        "",
        "ghoul-cyber: unexpected error\nTraceback\nKeyError: 'boom'\n",
        false,
    );
    let error = e.error.unwrap();
    assert!(error.contains("stopped with an error"));
    assert!(!error.contains("Nothing was changed"));
    assert!(e.printed.contains("KeyError"));
}

#[test]
fn child_refuses_a_log_that_is_a_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let victim = dir.path().join("victim.txt");
    std::fs::write(&victim, "keep me").unwrap();
    let link = dir.path().join("log.log");
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&victim, &link);
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&victim, &link);
    if linked.is_err() {
        return; // symlinks are not available on this system (as the skipTest of the original)
    }
    assert!(open_child_log(&link).is_err());
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me");
}

#[test]
fn child_refuses_a_log_that_is_a_reparse_point() {
    // a junction or other reparse point on Windows: the type reports a regular file, only the
    // attributes (FILE_ATTRIBUTE_REPARSE_POINT, 0x400) tell
    assert!(is_link_like(false, 0x400));
    assert!(is_link_like(false, 0x420));
    assert!(is_link_like(true, 0));
    assert!(!is_link_like(false, 0x20));
}

#[test]
fn curl_downloader_allows_only_https_and_bounds_the_body() {
    let args = crate::sys::curl_args("https://x.test/r.zip", 60, 1000);
    let joined = args.join(" ");
    assert!(joined.contains("--proto =https --proto-redir =https"));
    assert!(joined.contains("--max-filesize 1000"));
    assert_eq!(args.last().unwrap(), "https://x.test/r.zip");
    // a chunked body is not covered by --max-filesize: the reader stops at limit + 1 bytes
    let endless = std::io::repeat(7u8);
    assert_eq!(crate::sys::read_capped(endless, 1000).unwrap().len(), 1001);
    let short = std::io::Cursor::new(vec![1u8; 10]);
    assert_eq!(crate::sys::read_capped(short, 1000).unwrap().len(), 10);
}

#[test]
fn child_refuses_a_log_that_is_a_hard_link() {
    // a hard link needs no privilege and is not a symlink or reparse point: only the link count tells
    let dir = tempfile::tempdir().unwrap();
    let victim = dir.path().join("victim.txt");
    std::fs::write(&victim, "keep me").unwrap();
    let log = dir.path().join("log.log");
    std::fs::hard_link(&victim, &log).unwrap();
    let error = open_child_log(&log).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("is a link, refusing to write through it")
    );
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me");
}

#[cfg(windows)]
#[test]
fn child_refuses_a_log_that_is_a_junction() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("keep.txt"), "keep me").unwrap();
    let junction = dir.path().join("log.log");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&target)
        .output();
    if !made.is_ok_and(|out| out.status.success()) {
        return; // no junction on this system
    }
    assert!(open_child_log(&junction).is_err());
    assert_eq!(
        std::fs::read_to_string(target.join("keep.txt")).unwrap(),
        "keep me"
    );
}

#[test]
fn child_writes_a_regular_log() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.log");
    std::fs::write(&path, "old text that is longer").unwrap();
    open_child_log(&path).unwrap().write_all(b"hello").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello"); // truncated, as "w"
    // a log that does not exist yet is created, exclusively
    let fresh = dir.path().join("fresh.log");
    open_child_log(&fresh).unwrap().write_all(b"x").unwrap();
    assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "x");
}

// ---- run_windows_install -----------------------------------------------------------------------

fn windows_args(refind_dir: Option<&str>, dry_run: bool) -> WindowsArgs {
    WindowsArgs {
        refind_dir: refind_dir.map(PathBuf::from),
        refind_zip: None,
        dry_run,
    }
}

#[test]
fn refind_dir_is_passed_to_the_elevated_child() {
    let sys = Fake::windows(); // not an administrator
    let runner = Recorder::new(|_| done(0, "", ""));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    run_windows_install(
        &ctx,
        Path::new("dist"),
        &windows_args(Some("S:/EFI/refind"), false),
        Path::new("deploy.exe"),
        None,
        None,
    )
    .unwrap();
    let calls = runner.calls();
    assert_eq!(
        calls.len(),
        1,
        "only the elevation ran, nothing was written without admin rights"
    );
    let script = calls[0].last().unwrap();
    assert!(script.contains("--_windows-install"));
    assert!(script.contains("--refind-dir"));
    // a Linux test host keeps the forward slashes of the argument
    assert!(script.contains("EFI\\refind") || script.contains("EFI/refind"));
    assert!(
        sys.printed()
            .ends_with("Restart the PC to see the new boot screen.\n")
    );
}

#[test]
fn admin_path_forwards_refind_dir() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let refind = dir.path().join("EFI").join("refind");
    std::fs::create_dir_all(&refind).unwrap();
    std::fs::write(refind.join("refind.conf"), "").unwrap();
    std::fs::write(refind.join("refind_x64.efi"), b"MZ").unwrap();
    let sys = Fake::windows();
    sys.admin.set(true);
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let args = WindowsArgs {
        refind_dir: Some(refind.clone()),
        refind_zip: None,
        dry_run: true,
    };
    run_windows_install(&ctx, &theme, &args, Path::new("deploy.exe"), None, None).unwrap();
    assert!(sys.printed().contains(&format!(
        "rEFInd found in: {}",
        crate::util::resolve(&refind).display()
    )));
    assert!(!sys.printed().contains("Restart the PC")); // a dry run installs nothing
}

struct Counting(Cell<usize>);

impl ImageVerifier for Counting {
    fn verify(&self, _path: &Path, _expected: (i64, i64)) -> Result<()> {
        self.0.set(self.0.get() + 1);
        Ok(())
    }
}

#[test]
fn administrator_running_directly_validates_pixels_but_the_elevated_child_checks_hashes() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let refind = dir.path().join("EFI").join("refind");
    std::fs::create_dir_all(&refind).unwrap();
    std::fs::write(refind.join("refind.conf"), "").unwrap();
    std::fs::write(refind.join("refind_x64.efi"), b"MZ").unwrap();
    let sys = Fake::windows();
    sys.admin.set(true);
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let args = WindowsArgs {
        refind_dir: Some(refind),
        refind_zip: None,
        dry_run: true,
    };
    let verifier = Counting(Cell::new(0));
    run_windows_install(
        &ctx,
        &theme,
        &args,
        Path::new("deploy.exe"),
        Some(&verifier),
        None,
    )
    .unwrap();
    assert_eq!(
        verifier.0.get(),
        files::image_sizes(files::Geometry::default()).len()
    );
    // the child: no verifier, the recorded hashes decide
    run_windows_install(&ctx, &theme, &args, Path::new("deploy.exe"), None, None).unwrap();
    assert_eq!(
        verifier.0.get(),
        files::image_sizes(files::Geometry::default()).len()
    );
}

// ---- ConsoleEncodingTests ----------------------------------------------------------------------

#[test]
fn powershell_forces_utf8_output() {
    let runner = Recorder::new(|_| done(0, "", ""));
    powershell("Get-Date", &runner).unwrap();
    let call = &runner.calls()[0];
    assert_eq!(call[0], "powershell");
    assert!(
        call.last()
            .unwrap()
            .starts_with("[Console]::OutputEncoding = [Text.Encoding]::UTF8;")
    );
}

#[test]
fn native_windows_tools_are_read_in_the_oem_code_page() {
    assert_eq!(
        command_encoding("C:/Windows/System32/bcdedit.exe", true),
        "oem"
    );
    assert_eq!(command_encoding("mountvol", true), "oem");
    assert_eq!(command_encoding("powershell", true), "utf-8");
    assert_eq!(command_encoding("C:/x/pwsh.exe", true), "utf-8");
    assert_eq!(command_encoding("efibootmgr", false), "utf-8");
}

#[test]
fn oem_bytes_are_decoded_without_garbling() {
    // cp852 (Polish Windows OEM code page): 0xA9 is the letter e with ogonek
    assert_eq!(
        decode_output(b"Odmowa dost\xa9pu.\r\n", "cp852"),
        "Odmowa dost\u{119}pu.\n"
    );
    // an unknown or broken byte never raises
    assert_eq!(decode_output(b"a\xffb", "utf-8"), "a\u{fffd}b");
    assert_eq!(decode_output(b"x", "no-such-codec"), "x");
}

#[test]
fn run_command_uses_the_chosen_encoding_and_normalises_newlines() {
    // the spawning is RealRunner's; what it does with the bytes is finish_command
    let out = finish_command(
        "python",
        0,
        b"dost\xa9pu\r\nline\r\n",
        b"e\r\n",
        "cp852",
        true,
    );
    assert_eq!(
        (out.stdout.as_str(), out.stderr.as_str(), out.code),
        ("dost\u{119}pu\nline\n", "e\n", 0)
    );
    let utf8 = finish_command("powershell", 0, "zażółć\r\n".as_bytes(), b"", "cp852", true);
    assert_eq!(utf8.stdout, "zażółć\n");
}

#[test]
fn run_command_check_raises() {
    let failed = finish_command("tool", 3, b"bad\r\n", b"", "utf-8", false);
    let error = check_command(failed).unwrap_err();
    assert_eq!(error.code, 3);
    assert!(error.output.stdout.contains("bad"));
    assert!(check_command(finish_command("tool", 0, b"ok", b"", "utf-8", false)).is_ok());
}

// ---- ElevatedChildTests (hash check) / LF writer -----------------------------------------------

fn first_image() -> String {
    files::image_sizes(files::Geometry::default())[0].0.clone()
}

#[test]
fn hash_check_needs_no_pillow() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    // with a verifier (the parent that validates pixels) the verifier decides
    struct Refusing;
    impl ImageVerifier for Refusing {
        fn verify(&self, path: &Path, _: (i64, i64)) -> Result<()> {
            Err(ThemeError::new(format!(
                "Pillow is required to check {}",
                path.display()
            )))
        }
    }
    assert!(
        files::load_theme_state(&theme, Some(&Refusing))
            .unwrap_err()
            .message
            .contains("Pillow is required")
    );
    let (state, resolution) = files::load_theme_state(&theme, None).unwrap();
    assert_eq!(resolution.to_string(), "1920x1080");
    assert!(state.get("sha256").is_some());
}

#[test]
fn the_verifier_gets_the_expected_sizes() {
    struct Sizes(RefCell<Vec<(String, (i64, i64))>>);
    impl ImageVerifier for Sizes {
        fn verify(&self, path: &Path, expected: (i64, i64)) -> Result<()> {
            self.0.borrow_mut().push((
                path.file_name().unwrap().to_string_lossy().into_owned(),
                expected,
            ));
            Ok(())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let sizes = Sizes(RefCell::new(Vec::new()));
    files::load_theme_state(&theme, Some(&sizes)).unwrap();
    let seen = sizes.0.borrow();
    assert_eq!(seen[0], ("background.png".to_string(), (1920, 1080)));
    assert!(seen.contains(&("selection_big.png".to_string(), (864, 864))));
    assert!(seen.contains(&("os_win.png".to_string(), (768, 768))));
    assert!(seen.contains(&("tool_shell.png".to_string(), (240, 240))));
    assert!(seen.contains(&("vol_efi.png".to_string(), (192, 192))));
}

#[test]
fn hash_check_detects_a_changed_image() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    std::fs::write(theme.join(first_image()), b"swapped after the build").unwrap();
    let error = files::load_theme_state(&theme, None).unwrap_err().message;
    assert!(
        error.contains("changed") || error.contains("modified"),
        "{error}"
    );
}

#[test]
fn hash_check_detects_a_missing_image_and_a_missing_hash() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    std::fs::remove_file(theme.join(first_image())).unwrap();
    assert!(
        files::load_theme_state(&theme, None)
            .unwrap_err()
            .message
            .contains("missing")
    );
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let state_path = theme.join("install-state.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&state_path).unwrap()).unwrap();
    state["sha256"]
        .as_object_mut()
        .unwrap()
        .remove("theme.conf");
    std::fs::write(&state_path, state.to_string()).unwrap();
    assert!(
        files::load_theme_state(&theme, None)
            .unwrap_err()
            .message
            .contains("theme.conf")
    );
}

#[test]
fn a_state_for_another_resolution_or_format_is_incompatible() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let resolution = adapt::parse_resolution("1280x720").unwrap();
    let error = files::validate_theme(&theme, resolution, None).unwrap_err();
    assert_eq!(
        error.message,
        "generated install-state.json has incompatible metadata"
    );
    std::fs::write(theme.join("install-state.json"), "{").unwrap();
    assert!(
        files::load_theme_state(&theme, None)
            .unwrap_err()
            .message
            .starts_with("invalid theme state: ")
    );
    std::fs::remove_file(theme.join("install-state.json")).unwrap();
    assert!(
        files::load_theme_state(&theme, None)
            .unwrap_err()
            .message
            .starts_with("invalid theme state: ")
    );
}

#[test]
fn text_files_are_written_with_lf() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("theme.conf");
    write_text_lf(&target, "a\nb\nżółw\n").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), "a\nb\nżółw\n".as_bytes());
}

#[test]
fn owned_paths_are_the_images_the_config_and_the_state() {
    let owned = files::owned_relative_paths();
    assert_eq!(owned.len(), 3 + 11 + 24 + 5 + 2);
    assert_eq!(owned[0], "background.png");
    assert_eq!(
        &owned[owned.len() - 2..],
        ["theme.conf", "install-state.json"]
    );
}

#[test]
fn publishing_copies_only_owned_files_and_refuses_a_missing_one() {
    let dir = tempfile::tempdir().unwrap();
    let staging = make_theme(dir.path());
    std::fs::write(staging.join("stray.txt"), "x").unwrap();
    let output = dir.path().join("out");
    let published = files::publish_owned_theme(&staging, &output).unwrap();
    assert_eq!(published.len(), files::owned_relative_paths().len());
    assert!(!output.join("stray.txt").exists());
    assert_eq!(
        std::fs::read(output.join("icons").join("os_win.png")).unwrap(),
        std::fs::read(staging.join("icons").join("os_win.png")).unwrap()
    );
    std::fs::remove_file(staging.join("theme.conf")).unwrap();
    assert!(
        files::publish_owned_theme(&staging, &dir.path().join("again"))
            .unwrap_err()
            .message
            .starts_with("staging file is missing: ")
    );
    assert_eq!(
        crate::util::safe_child(&staging, "../x")
            .unwrap_err()
            .message,
        "path escapes managed root: ../x"
    );
}

// ---- plan JSON ---------------------------------------------------------------------------------

fn sample_plan(root: &Path) -> DeploymentPlan {
    DeploymentPlan {
        theme_source: root.join("theme"),
        refind_dir: root.join("refind"),
        targets: vec![BootTarget {
            role: "win_dev".into(),
            source_icon: root.join("theme").join("icons").join("os_win_dev.png"),
            device: "/dev/a".into(),
            partuuid: "guid-a".into(),
            loader_path: r"\EFI\Microsoft\Boot\bootmgfw.efi".into(),
            mount_point: Some(root.join("esp")),
        }],
        invoking_uid: Some(1000),
        invoking_gid: Some(1000),
        tools: Vec::new(),
    }
}

#[test]
fn deployment_plan_json_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let plan = sample_plan(dir.path());
    let text = adapt::plan_to_json(&plan).unwrap();
    assert!(text.starts_with(
        "{\n  \"invoking_gid\": 1000,\n  \"invoking_uid\": 1000,\n  \"refind_dir\": "
    ));
    assert!(text.ends_with("}\n"));
    let decoded = deployment_plan_from_json(&Fake::linux(), &text, false, None).unwrap();
    assert_eq!(decoded, plan);
    let no_mount = DeploymentPlan {
        targets: vec![BootTarget {
            mount_point: None,
            ..plan.targets[0].clone()
        }],
        invoking_uid: None,
        invoking_gid: None,
        ..plan
    };
    let decoded = deployment_plan_from_json(
        &Fake::linux(),
        &adapt::plan_to_json(&no_mount).unwrap(),
        false,
        None,
    )
    .unwrap();
    assert_eq!(decoded, no_mount);
}

#[test]
fn extra_tools_in_the_privileged_plan_are_checked() {
    let plan = DeploymentPlan {
        theme_source: "/t".into(),
        refind_dir: "/boot/EFI/refind".into(),
        targets: Vec::new(),
        invoking_uid: None,
        invoking_gid: None,
        tools: vec![(
            "/usr/share/efi-shell-x64/shellx64.efi".into(),
            "shellx64.efi".into(),
        )],
    };
    let text = adapt::plan_to_json(&plan).unwrap();
    let again = deployment_plan_from_json(&Fake::linux(), &text, false, None).unwrap();
    assert_eq!(again.tools, plan.tools);
    for (source, dest) in [
        ("/etc/shadow.efi", "shellx64.efi"),
        ("/usr/share/x/../../etc/a.efi", "shellx64.efi"),
        ("/usr/share/a.efi", "../../refind_x64.efi"),
        ("/usr/share/a.txt", "memtest86.efi"),
    ] {
        let bad = text
            .replace(
                "\"/usr/share/efi-shell-x64/shellx64.efi\"",
                &json!(source).to_string(),
            )
            .replace("\"shellx64.efi\"", &json!(dest).to_string());
        let error = deployment_plan_from_json(&Fake::linux(), &bad, false, None).unwrap_err();
        assert!(
            error.message.contains("extra tool"),
            "{source} -> {dest}: {error}"
        );
    }
}

#[test]
fn a_damaged_plan_is_a_theme_error() {
    let sys = Fake::linux();
    for (text, why) in [
        ("{}", "invalid privileged deployment plan: 'targets'"),
        (
            "[]",
            "invalid privileged deployment plan: list indices must be integers or slices, not str",
        ),
        (
            "null",
            "invalid privileged deployment plan: 'NoneType' object is not subscriptable",
        ),
        (
            r#"{"targets": 5}"#,
            "invalid privileged deployment plan: 'int' object is not iterable",
        ),
        (
            r#"{"targets": [], "theme_source": 5, "refind_dir": "x"}"#,
            "invalid privileged deployment plan: expected str, bytes or os.PathLike object, not int",
        ),
        (
            r#"{"targets": [{"role": "a"}], "theme_source": "t", "refind_dir": "r"}"#,
            "invalid privileged deployment plan: 'source_icon'",
        ),
        (
            r#"{"targets": [], "theme_source": "t", "refind_dir": "r", "tools": [["a"]]}"#,
            "invalid privileged deployment plan: not enough values to unpack (expected 2, got 1)",
        ),
    ] {
        assert_eq!(
            deployment_plan_from_json(&sys, text, false, None)
                .unwrap_err()
                .message,
            why,
            "{text}"
        );
    }
    assert!(
        deployment_plan_from_json(&sys, "{{{", false, None)
            .unwrap_err()
            .message
            .starts_with("invalid privileged deployment plan: ")
    );
}

#[test]
fn a_validated_plan_checks_roles_devices_icons_and_the_theme() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let refind = dir.path().join("EFI").join("refind");
    std::fs::create_dir_all(&refind).unwrap();
    std::fs::write(refind.join("refind.conf"), "").unwrap();
    std::fs::write(refind.join("refind_x64.efi"), b"MZ").unwrap();
    let sys = Fake::linux();
    sys.euid.set(Some(0));
    let target = BootTarget {
        role: "win_dev".into(),
        source_icon: theme.join("icons").join("os_win_dev.png"),
        device: "/dev/a".into(),
        partuuid: "guid-a".into(),
        loader_path: r"\EFI\Microsoft\Boot\bootmgfw.efi".into(),
        mount_point: None,
    };
    let plan = DeploymentPlan {
        theme_source: theme.clone(),
        refind_dir: refind.clone(),
        targets: vec![target.clone()],
        invoking_uid: Some(1),
        invoking_gid: Some(1),
        tools: Vec::new(),
    };
    let check = |plan: &DeploymentPlan| {
        deployment_plan_from_json(&sys, &adapt::plan_to_json(plan).unwrap(), true, None)
    };
    let ok = check(&plan).unwrap();
    assert_eq!(ok.refind_dir, crate::util::resolve(&refind));
    assert_eq!(
        ok.targets[0].source_icon,
        crate::util::resolve(&theme)
            .join("icons")
            .join("os_win_dev.png")
    );
    let with = |change: &dyn Fn(&mut BootTarget)| {
        let mut changed = target.clone();
        change(&mut changed);
        check(&DeploymentPlan {
            targets: vec![changed],
            ..plan.clone()
        })
        .unwrap_err()
        .message
    };
    assert_eq!(
        with(&|t| t.role = "root".into()),
        "deployment plan must contain valid boot roles"
    );
    assert_eq!(
        with(&|t| t.device = "sda1".into()),
        "unsafe block device in plan: 'sda1'"
    );
    assert_eq!(
        with(&|t| t.partuuid = String::new()),
        "deployment plan contains an invalid PARTUUID"
    );
    assert!(
        with(&|t| t.source_icon = dir.path().join("elsewhere.png"))
            .starts_with("source icon escapes theme icons: ")
    );
    assert!(
        with(&|t| t.source_icon = theme.join("icons").join("nothing.png"))
            .starts_with("source icon does not exist: ")
    );
    assert!(with(&|t| t.loader_path = "EFI\\x".into()).starts_with("loader path is unsafe: "));
    std::fs::write(theme.join("install-state.json"), "{}").unwrap();
    assert!(
        check(&plan)
            .unwrap_err()
            .message
            .starts_with("cannot validate deployment theme: ")
    );
}

// ---- test_system_output_parsers_fail_cleanly (deterministic) -----------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn scalar(rng: &mut Rng, depth: usize) -> Value {
    match rng.below(if depth > 2 { 6 } else { 8 }) {
        0 => Value::Null,
        1 => json!(rng.below(3) == 0),
        2 => json!(rng.next() as i64 % 1000),
        3 => json!(rng.next() as f64 / 7.0),
        4 => json!(rng.pick(&NASTY)),
        5 => json!(""),
        6 => Value::Array((0..rng.below(4)).map(|_| scalar(rng, depth + 1)).collect()),
        _ => Value::Object(
            (0..rng.below(4))
                .map(|i| {
                    (
                        rng.pick(&["targets", "tools", "role", "x", "theme_source"])
                            .to_string()
                            + &i.to_string(),
                        scalar(rng, depth + 1),
                    )
                })
                .collect(),
        ),
    }
}

const NASTY: [&str; 18] = [
    "",
    " ",
    "\"",
    "\\",
    "{",
    "}",
    "\n",
    "\r\n",
    "\t",
    "\0",
    "\x1b[31m",
    "../../etc/passwd",
    "C:\\Windows\\System32",
    "%s%n",
    "${HOME}",
    "$(reboot)",
    "死神核",
    "\u{202e}evil",
];

#[test]
fn system_output_parsers_fail_cleanly() {
    // efibootmgr / lsblk / PowerShell / plan JSON differ on every PC
    let efi_lines = [
        "BootCurrent: 0002",
        "Timeout: 0 seconds",
        "BootOrder: 0000,0001",
        "Boot0000* Windows Boot Manager\tHD(1,GPT,04957f85-f857-464f-864c-a149a8caec1e,0x800,0x32000)/File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)",
        "Boot0001* CachyOS\tHD(1,GPT,8cbb789f-09e4-464f-864c-a149a8caec1e,0x800,0x32000)/File(\\vmlinuz-linux-cachyos)",
        "Boot0002* UEFI Misc Device\tPciRoot(0x0)/Pci(0x3,0x0)",
        "Boot0003 HD(,GPT,,)/File()",
        "Boot*",
    ];
    let lsblk_good = r#"{"blockdevices": [{"path": "/dev/vda", "type": "disk", "children": [{"path": "/dev/vda1", "type": "part", "partuuid": "04957f85-f857-464f-864c-a149a8caec1e", "label": "EFI", "partlabel": "EFI", "size": 1, "mountpoints": ["/boot"]}]}]}"#;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let pool: Vec<&str> = efi_lines.iter().chain(NASTY.iter()).copied().collect();
    let sys = Fake::linux();
    for _ in 0..600 {
        let mut lines: Vec<String> = (0..rng.below(12))
            .map(|_| (*rng.pick(&pool)).to_string())
            .collect();
        if rng.below(10) < 3 {
            lines = lines
                .into_iter()
                .map(|l| l.chars().take(rng.below(l.chars().count() + 1)).collect())
                .collect();
        }
        let blocks = json!({"blockdevices": scalar(&mut rng, 0)}).to_string();
        let blocks_one = json!({"blockdevices": [scalar(&mut rng, 0)]}).to_string();
        let lsblk = [lsblk_good, "", "{", "null", "[]", &blocks, &blocks_one][rng.below(7)];
        let _ = adapt::parse_efibootmgr(&lines.join("\n")); // Ok or a ThemeError, never a panic
        let _ = adapt::parse_lsblk(lsblk);
        let config = scalar(&mut rng, 0).to_string();
        let brace = "{".repeat(3000);
        let plan = [String::new(), "{}".into(), "[]".into(), config, brace][rng.below(5)].clone();
        let _ = deployment_plan_from_json(&sys, &plan, false, None);
        let outputs = [
            "",
            "[]",
            "{}",
            "null",
            "garbage",
            "0:1:C",
            "0:1:\n1:x:S\n",
            "x:1:C\n",
            "1:2:3:4",
        ];
        let out = (*rng.pick(&outputs)).to_string();
        let code = *rng.pick(&[0, 0, 1]);
        let runner = Recorder::new(move |_| done(code, &out, ""));
        let _ = list_windows_esps(&runner);
    }
}

// ---- the markers of the managed block ----------------------------------------------------------

const UNPAIRED: &str = "refind.conf has an unpaired ghoul-cyber marker line (BEGIN without END, or the reverse); fix or remove the marker lines and run this again. Nothing was changed";
const BEGIN_LINE: &str = "# BEGIN ghoul-cyber managed theme";
const END_LINE: &str = "# END ghoul-cyber managed theme";

#[test]
fn unpaired_marker_lines_are_refused_and_paired_or_absent_ones_pass() {
    use crate::adapt::check_managed_markers;
    for newline in ["\n", "\r\n"] {
        let lines = |parts: &[&str]| parts.join(newline) + newline;
        let user = "timeout 5";
        let include = "include themes/ghoul-cyber/theme.conf";
        let indented = format!("  \t{BEGIN_LINE}");
        let bad = [
            (
                "missing END",
                lines(&[user, BEGIN_LINE, include, "scanfor manual"]),
            ),
            (
                "missing BEGIN",
                lines(&[user, include, END_LINE, "scanfor manual"]),
            ),
            (
                "duplicated BEGIN",
                lines(&[BEGIN_LINE, user, BEGIN_LINE, include, END_LINE]),
            ),
            (
                "duplicated END",
                lines(&[BEGIN_LINE, include, END_LINE, END_LINE]),
            ),
            (
                "END before BEGIN",
                lines(&[END_LINE, user, BEGIN_LINE, include]),
            ),
            ("indented BEGIN only", lines(&[user, &indented])),
        ];
        for (what, text) in bad {
            let error = check_managed_markers(text.as_bytes()).unwrap_err();
            assert_eq!(error.message, UNPAIRED, "{what}");
        }
        let padded_begin = format!("  {BEGIN_LINE}");
        let padded_end = format!("{END_LINE} ");
        let good = [
            lines(&[]),
            lines(&[user]),
            lines(&[user, "", BEGIN_LINE, include, END_LINE]),
            lines(&[BEGIN_LINE, include, END_LINE]),
            lines(&[BEGIN_LINE, user, END_LINE, "after"]),
            lines(&[&padded_begin, include, &padded_end]),
        ];
        for text in good {
            assert!(check_managed_markers(text.as_bytes()).is_ok(), "{text:?}");
        }
    }
    // a BOM, a file that is not UTF-8 (the update reports that) and an END on the last line
    let bom = format!("\u{feff}{BEGIN_LINE}\ni\n{END_LINE}");
    assert!(check_managed_markers(bom.as_bytes()).is_ok());
    assert!(check_managed_markers(b"\xff\xfe# BEGIN").is_ok());
    // text that merely contains a marker is not a marker line
    assert!(check_managed_markers(format!("x {BEGIN_LINE}\n").as_bytes()).is_ok());
}

#[test]
fn a_paired_or_absent_block_is_rewritten_as_before() {
    let update = crate::adapt::update_managed_config;
    let block = format!("{BEGIN_LINE}\ninclude themes/ghoul-cyber/theme.conf\n{END_LINE}\n");
    let expected = format!("timeout 5\n\n{block}").into_bytes();
    assert_eq!(update(b"timeout 5\n").unwrap(), expected);
    assert_eq!(update(&expected).unwrap(), expected);
}
