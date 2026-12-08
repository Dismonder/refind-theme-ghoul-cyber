//! Ports of RunLinuxDeployTests, RootOnlyEspTests and the dry-run test: `run_linux_deploy` end to
//! end with fake commands and a fake ESP. Where the Python tests patched `find_refind_dir` or
//! `install_refind`, the real functions run against a root-only ESP (`Fake::deny`) and a fake `sudo`.

use crate::linux::*;
use crate::refind::find_refind_dir;
use crate::sys::{Ctx, Result, ThemeError};
use crate::testkit::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const NO_FILE_ENTRIES: &str = "BootCurrent: 0001\nTimeout: 1 seconds\nBootOrder: 0001\n";
const SELF_EXE: &str = "/opt/deploy/deploy-bin";

fn make_refind(esp: &Path, with_refind: bool) {
    let folder = esp.join("EFI").join("refind");
    std::fs::create_dir_all(&folder).unwrap();
    if with_refind {
        std::fs::write(folder.join("refind.conf"), "timeout 5\n").unwrap();
        std::fs::write(folder.join("refind_x64.efi"), b"MZ").unwrap();
    }
}

type Columns = Rc<RefCell<Vec<String>>>;

/// efibootmgr and lsblk as a PC prints them; anything else is a bug of the test.
fn pc_runner(
    esp: &Path,
    efibootmgr: &'static str,
    columns: Columns,
    old_lsblk: bool,
    on_install: Rc<dyn Fn()>,
) -> Recorder {
    let esp = esp.to_string_lossy().into_owned();
    Recorder::new(move |command| {
        if command[0] == "efibootmgr" {
            return done(0, efibootmgr, "");
        }
        if command[0] == "lsblk" {
            let last = command.last().unwrap().clone();
            columns.borrow_mut().push(last.clone());
            let device = |key: &str| {
                let mut item = json!({"path": "/dev/sda1", "type": "part", "partuuid": "11111111-2222-3333-4444-555555555555",
                                      "label": "ESP", "partlabel": null, "size": 536_870_912});
                item[key] = if key == "mountpoints" {
                    json!([esp])
                } else {
                    json!(esp)
                };
                json!({"blockdevices": [item]}).to_string()
            };
            if last.ends_with("MOUNTPOINTS") {
                return if old_lsblk {
                    done(1, "", "lsblk: unknown column: MOUNTPOINTS")
                } else {
                    done(0, &device("mountpoints"), "")
                };
            }
            return done(0, &device("mountpoint"), "");
        }
        if command.last().map(String::as_str) == Some("refind-install") {
            on_install();
            return done(0, "installed\n", "");
        }
        panic!("unexpected command {command:?}");
    })
}

struct Setup {
    sys: Fake,
    dir: tempfile::TempDir,
    paths: LinuxPaths,
    args: LinuxDeployArgs,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let sys = Fake::linux();
    sys.euid.set(Some(0));
    sys.set_env("SUDO_ASKPASS", "");
    let paths = LinuxPaths {
        boot_dir: dir.path().join("boot"),
        efivars: dir.path().join("efivars"),
        mount_base: dir.path().join("run"),
        drm: dir.path().join("drm"),
    };
    let args = LinuxDeployArgs {
        dry_run: true,
        non_interactive: true,
        ..LinuxDeployArgs::default()
    };
    Setup {
        sys,
        dir,
        paths,
        args,
    }
}

fn deploy(setup: &Setup, runner: &dyn crate::sys::Runner) -> Result<()> {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &setup.sys,
        runner,
        http: &http,
    };
    run_linux_deploy(
        &ctx,
        &setup.dir.path().join("dist"),
        &setup.args,
        &setup.paths,
        Path::new(SELF_EXE),
        None,
    )
}

fn no_install() -> Rc<dyn Fn()> {
    Rc::new(|| panic!("must not reinstall rEFInd"))
}

fn new_columns() -> Columns {
    Rc::new(RefCell::new(Vec::new()))
}

// ---- RunLinuxDeployTests -----------------------------------------------------------------------

#[test]
fn pc_without_file_boot_entries_still_finds_refind() {
    let setup = setup();
    let esp = tempfile::tempdir().unwrap();
    make_refind(esp.path(), true);
    let runner = pc_runner(
        esp.path(),
        NO_FILE_ENTRIES,
        new_columns(),
        false,
        no_install(),
    );
    deploy(&setup, &runner).unwrap();
    let text = setup.sys.printed();
    assert!(text.contains("rEFInd:"), "{text}");
    assert!(text.to_lowercase().contains("refind"));
}

#[test]
fn old_lsblk_without_mountpoints_column_is_retried() {
    let setup = setup();
    let esp = tempfile::tempdir().unwrap();
    make_refind(esp.path(), true);
    let columns = new_columns();
    let runner = pc_runner(
        esp.path(),
        NO_FILE_ENTRIES,
        columns.clone(),
        true,
        no_install(),
    );
    deploy(&setup, &runner).unwrap();
    assert!(columns.borrow()[0].ends_with("MOUNTPOINTS"));
    assert!(columns.borrow()[1].ends_with("MOUNTPOINT"));
    assert!(setup.sys.printed().contains("rEFInd:"));
}

#[test]
fn dry_run_with_refind_missing_installs_nothing() {
    let setup = setup();
    let esp = tempfile::tempdir().unwrap();
    make_refind(esp.path(), false);
    let runner = pc_runner(
        esp.path(),
        NO_FILE_ENTRIES,
        new_columns(),
        false,
        no_install(),
    );
    let error = deploy(&setup, &runner).unwrap_err();
    assert!(error.message.contains("was not found"), "{error}");
}

#[test]
fn linux_dry_run_installs_nothing() {
    let setup = setup();
    setup.sys.on_path.borrow_mut().remove("efibootmgr");
    let runner = no_runner();
    let error = deploy(&setup, &runner).unwrap_err();
    assert!(error.message.contains("nothing was changed"), "{error}");
    assert!(
        error
            .message
            .starts_with("dry run: efibootmgr would be installed first")
    );
}

#[test]
fn deployment_needs_linux_and_uefi() {
    let setup = setup();
    *setup.sys.platform.borrow_mut() = "Windows".into();
    assert_eq!(
        deploy(&setup, &no_runner()).unwrap_err().message,
        "deployment is supported only on Linux"
    );
    *setup.sys.platform.borrow_mut() = "Linux".into();
    setup.sys.uefi.set(false);
    let error = deploy(&setup, &no_runner()).unwrap_err();
    assert!(
        error
            .message
            .starts_with("this PC was started in legacy BIOS (CSM) mode;"),
        "{error}"
    );
}

#[test]
fn dry_run_lists_the_mapping_and_skips_a_duplicate_target() {
    let setup = setup();
    let esp = tempfile::tempdir().unwrap();
    make_refind(esp.path(), true);
    let listing = "Boot0001* Windows Boot Manager\tHD(1,GPT,11111111-2222-3333-4444-555555555555,0x800,0x32000)/\\File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)\n";
    let runner = pc_runner(esp.path(), listing, new_columns(), false, no_install());
    deploy(&setup, &runner).unwrap();
    let text = setup.sys.printed();
    assert!(text.contains("Dry-run deployment mapping:\n  win_dev: 11111111-2222-3333-4444-555555555555 \\EFI\\Microsoft\\Boot\\bootmgfw.efi (/dev/sda1)\n  rEFInd: "), "{text}");
    // the one Windows entry is both roles; the second is skipped as the same (PARTUUID, loader)
    assert!(!text.contains("win_game"));
}

// ---- root-only ESP (RunLinuxDeployTests + RootOnlyEspTests) -------------------------------------

/// `sudo` on a PC whose ESP only root may read (the answers of a real sudo).
struct FakeSudo {
    esp: String,
    cached: Cell<bool>,
    password_ok: bool,
    installed: Cell<bool>,
    plans: RefCell<Vec<serde_json::Value>>,
    child_calls: RefCell<Vec<Vec<String>>>,
}

impl FakeSudo {
    fn new(esp: &Path, cached: bool, password_ok: bool, installed: bool) -> Rc<Self> {
        Rc::new(Self {
            esp: esp.to_string_lossy().replace('\\', "/"),
            cached: Cell::new(cached),
            password_ok,
            installed: Cell::new(installed),
            plans: RefCell::new(Vec::new()),
            child_calls: RefCell::new(Vec::new()),
        })
    }

    fn attach(self: &Rc<Self>, sys: &Fake) {
        let me = self.clone();
        sys.on_subprocess(move |command, _| {
            if command[..2] == ["sudo", "-v"] {
                me.cached.set(me.cached.get() || me.password_ok);
                return done(if me.password_ok { 0 } else { 1 }, "", "");
            }
            if command.contains(&"--".to_string()) && command.contains(&"--_apply-plan".to_string())
            {
                // the privileged child: keep the plan it was given
                let plan = std::fs::read_to_string(command.last().unwrap()).unwrap();
                me.plans
                    .borrow_mut()
                    .push(serde_json::from_str(&plan).unwrap());
                me.child_calls.borrow_mut().push(command.to_vec());
                return done(0, "", "");
            }
            assert_eq!(
                command[..2],
                ["sudo", "-n"],
                "unexpected command {command:?}"
            );
            if !me.cached.get() {
                return done(1, "", "sudo: a password is required");
            }
            let path = command.last().unwrap().replace('\\', "/");
            match command[2].as_str() {
                "true" => done(0, "", ""),
                "test" => {
                    let refind = me.installed.get()
                        && path.starts_with(&me.esp)
                        && path.ends_with("EFI/refind/refind.conf");
                    done(i32::from(!refind), "", "")
                }
                "ls" => done(0, "refind.conf\nrefind_x64.efi\n", ""),
                _ => panic!("unexpected command {command:?}"),
            }
        });
    }

    fn asked_password(&self, sys: &Fake) -> bool {
        sys.sub_calls
            .borrow()
            .iter()
            .any(|c| c[..2] == ["sudo", "-v"])
    }
}

/// `_deploy` of RootOnlyEspTests: the whole flow up to the privileged child.
fn root_only(
    esp: &Path,
    sudo: &Rc<FakeSudo>,
    installs: Rc<RefCell<Vec<bool>>>,
    args: LinuxDeployArgs,
) -> (Setup, Result<()>) {
    let mut setup = setup();
    setup.sys.euid.set(Some(1000));
    setup.sys.deny(esp);
    sudo.attach(&setup.sys);
    setup
        .sys
        .on_path
        .borrow_mut()
        .insert("refind-install".into());
    setup.args = args;
    let hook = {
        let (sudo, installs) = (sudo.clone(), installs);
        Rc::new(move || {
            installs.borrow_mut().push(sudo.cached.get());
            sudo.installed.set(true); // refind-install put it on the ESP
        })
    };
    let runner = pc_runner(esp, NO_FILE_ENTRIES, new_columns(), false, hook);
    let result = deploy(&setup, &runner);
    (setup, result)
}

fn args(dry_run: bool, non_interactive: bool, install: bool) -> LinuxDeployArgs {
    LinuxDeployArgs {
        dry_run,
        non_interactive,
        install_refind: install,
        ..LinuxDeployArgs::default()
    }
}

fn plan_dir(sudo: &FakeSudo) -> PathBuf {
    let plans = sudo.plans.borrow();
    PathBuf::from(
        plans.last().expect("the privileged child was started")["refind_dir"]
            .as_str()
            .unwrap(),
    )
}

fn expected_refind(esp: &Path) -> PathBuf {
    crate::util::resolve(&esp.join("EFI").join("refind"))
}

#[test]
fn fresh_install_after_sudo_v_reaches_install_refind() {
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), false, true, false);
    let installs = Rc::new(RefCell::new(Vec::new()));
    let (setup, result) = root_only(
        esp.path(),
        &sudo,
        installs.clone(),
        args(false, false, true),
    );
    result.unwrap();
    assert!(sudo.asked_password(&setup.sys));
    assert_eq!(*installs.borrow(), [true]); // installed once, with sudo cached
    assert_eq!(plan_dir(&sudo), expected_refind(esp.path()));
}

#[test]
fn existing_refind_is_found_after_sudo_v() {
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), false, true, true);
    let installs = Rc::new(RefCell::new(Vec::new()));
    let (setup, result) = root_only(
        esp.path(),
        &sudo,
        installs.clone(),
        args(false, false, true),
    );
    result.unwrap();
    assert!(sudo.asked_password(&setup.sys));
    assert!(installs.borrow().is_empty(), "rEFInd is already installed");
    assert_eq!(plan_dir(&sudo), expected_refind(esp.path()));
    // the privileged child gets this program's own path and the hidden argument
    let call = sudo.child_calls.borrow()[0].clone();
    assert_eq!(&call[..3], ["sudo", "--", SELF_EXE]);
    assert_eq!(call[3], "--_apply-plan");
}

#[test]
fn interactive_run_asks_for_sudo_once_and_prints_the_found_directory_in_a_dry_run() {
    // RunLinuxDeployTests.test_root_only_esp_interactive_asks_for_sudo_and_retries
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), false, true, true);
    let (setup, result) = root_only(esp.path(), &sudo, Rc::default(), args(true, false, false));
    result.unwrap();
    let asked: Vec<_> = setup
        .sys
        .sub_calls
        .borrow()
        .iter()
        .filter(|c| c[..2] == ["sudo", "-v"])
        .cloned()
        .collect();
    assert_eq!(asked, [argv(&["sudo", "-v"])]);
    assert!(
        setup
            .sys
            .printed()
            .contains(&expected_refind(esp.path()).display().to_string())
    );
}

#[test]
fn root_only_esp_with_explicit_refind_dir_also_asks_for_sudo() {
    let esp = tempfile::tempdir().unwrap();
    let explicit = esp.path().join("EFI").join("refind");
    let sudo = FakeSudo::new(esp.path(), false, true, true);
    let mut a = args(true, false, false);
    a.refind_dir = Some(explicit.clone());
    let (setup, result) = root_only(esp.path(), &sudo, Rc::default(), a);
    result.unwrap();
    assert_eq!(
        setup
            .sys
            .sub_calls
            .borrow()
            .iter()
            .filter(|c| c[..2] == ["sudo", "-v"])
            .count(),
        1
    );
    assert!(
        setup
            .sys
            .printed()
            .contains(&crate::util::resolve(&explicit).display().to_string())
    );
}

#[test]
fn root_only_esp_non_interactive_fails_instead_of_reinstalling() {
    for dry_run in [false, true] {
        let esp = tempfile::tempdir().unwrap();
        let sudo = FakeSudo::new(esp.path(), false, true, false);
        let installs = Rc::new(RefCell::new(Vec::new()));
        let (setup, result) = root_only(
            esp.path(),
            &sudo,
            installs.clone(),
            args(dry_run, true, true),
        );
        let error = result.unwrap_err();
        assert!(error.message.contains("root-only"), "{error}");
        assert!(installs.borrow().is_empty(), "must not reinstall rEFInd");
        assert!(!sudo.asked_password(&setup.sys), "no password prompt");
    }
}

#[test]
fn failed_password_prompt_does_not_reinstall() {
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), false, false, false);
    let installs = Rc::new(RefCell::new(Vec::new()));
    let (setup, result) = root_only(
        esp.path(),
        &sudo,
        installs.clone(),
        args(false, false, true),
    );
    assert!(result.unwrap_err().message.contains("root-only"));
    assert!(installs.borrow().is_empty());
    assert!(sudo.asked_password(&setup.sys));
}

#[test]
fn wrong_password_with_an_unreadable_esp_does_not_reinstall() {
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), false, false, true);
    let installs = Rc::new(RefCell::new(Vec::new()));
    let (setup, result) = root_only(
        esp.path(),
        &sudo,
        installs.clone(),
        args(false, false, true),
    );
    assert!(result.unwrap_err().unreadable);
    assert!(
        installs.borrow().is_empty(),
        "an existing rEFInd must not be installed over"
    );
    assert!(sudo.asked_password(&setup.sys));
}

#[test]
fn cached_sudo_needs_no_password_prompt_for_a_fresh_install() {
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), true, true, false);
    let installs = Rc::new(RefCell::new(Vec::new()));
    let (setup, result) = root_only(esp.path(), &sudo, installs.clone(), args(false, true, true));
    result.unwrap();
    assert!(!sudo.asked_password(&setup.sys));
    assert_eq!(installs.borrow().len(), 1);
    // non-interactive: the privileged child is told not to ask for a password
    assert_eq!(&sudo.child_calls.borrow()[0][..3], ["sudo", "-n", "--"]);
}

#[test]
fn non_interactive_without_cached_sudo_stops_with_the_clear_error() {
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), false, true, false);
    let (setup, result) = root_only(esp.path(), &sudo, Rc::default(), args(false, true, true));
    let error = result.unwrap_err();
    assert!(error.unreadable);
    assert!(!sudo.asked_password(&setup.sys));
    assert!(error.message.contains("1 partition(s)"), "{error}");
    assert!(error.message.contains("sudo -v"));
}

#[test]
fn dry_run_never_installs_even_with_cached_sudo() {
    for cached in [false, true] {
        let esp = tempfile::tempdir().unwrap();
        let sudo = FakeSudo::new(esp.path(), cached, true, false);
        let installs = Rc::new(RefCell::new(Vec::new()));
        let (_, result) = root_only(esp.path(), &sudo, installs.clone(), args(true, false, true));
        assert!(
            result.unwrap_err().message.contains("rEFInd"),
            "cached={cached}"
        );
        assert!(
            installs.borrow().is_empty(),
            "dry run must not install rEFInd"
        );
    }
}

#[test]
fn explicit_directory_on_a_root_only_esp_is_conclusively_absent() {
    let esp = tempfile::tempdir().unwrap();
    let target = esp.path().join("EFI").join("refind");
    let cached = FakeSudo::new(esp.path(), true, true, false);
    let sys = Fake::linux();
    sys.deny(esp.path());
    cached.attach(&sys);
    let error = find_refind_dir(&sys, Some(&target), &[]).unwrap_err();
    assert!(!error.unreadable);
    let uncached = FakeSudo::new(esp.path(), false, true, false);
    let sys = Fake::linux();
    sys.deny(esp.path());
    uncached.attach(&sys);
    let error: ThemeError = find_refind_dir(&sys, Some(&target), &[]).unwrap_err();
    assert!(error.unreadable);
}

#[test]
fn the_plan_json_handed_to_root_names_the_targets() {
    // added: the plan file the privileged child receives is the ported deployment_plan_to_json
    let esp = tempfile::tempdir().unwrap();
    let sudo = FakeSudo::new(esp.path(), true, true, true);
    let (_, result) = root_only(esp.path(), &sudo, Rc::default(), args(false, true, false));
    result.unwrap();
    let plan = sudo.plans.borrow()[0].clone();
    assert_eq!(plan["targets"], json!([]));
    assert_eq!(plan["tools"], json!([]));
    assert!(plan["theme_source"].as_str().unwrap().ends_with("dist"));
}
