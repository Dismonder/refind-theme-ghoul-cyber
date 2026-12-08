//! The native boot manager (`rust/bootmgr`) on fakes: the plan from boot targets, the files through
//! `FileTransaction` with rollback, the firmware entry commands, the Secure Boot refusal and the
//! unchanged default. Nothing here touches a real ESP, `efibootmgr`, `bcdedit` or the firmware.

use crate::adapt::{BootTarget, FileTransaction};
use crate::files::owned_relative_paths;
use crate::linux::{EFI_GLOBAL, LinuxDeployArgs, LinuxPaths, run_linux_deploy};
use crate::native::*;
use crate::refind::Roles;
use crate::sys::{Ctx, Runner, ThemeError};
use crate::testkit::*;
use crate::tests::linux::make_theme;
use crate::util::win_drive;
use crate::windows::{WindowsArgs, install_native_windows, run_windows_install_for};
use serde_json::json;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const IMAGE: &[u8] = b"MZ-native-boot-manager";
const WIN_GUID: &str = "11111111-2222-3333-4444-555555555555";
const ESP_GUID: &str = "77777777-7777-7777-7777-777777777777";
const NEW_ENTRY: &str = "{abcdef01-2345-6789-abcd-ef0123456789}";
const SELF_EXE: &str = "/opt/ghoul/ghoul";

fn native() -> BootChoice {
    BootChoice {
        manager: BootManager::Native,
        efi: Some(IMAGE),
    }
}

// ---- pure pieces -------------------------------------------------------------------------------

fn entry(label: &str, role: &str) -> NativeEntry {
    NativeEntry {
        label: label.into(),
        role: role.into(),
        partuuid: WIN_GUID.into(),
        loader_path: r"\EFI\Microsoft\Boot\bootmgfw.efi".into(),
    }
}

#[test]
fn the_default_is_refind_and_the_names_parse() {
    assert_eq!(BootManager::default(), BootManager::Refind);
    assert_eq!(BootChoice::default().manager, BootManager::Refind);
    assert_eq!(LinuxDeployArgs::default().boot.manager, BootManager::Refind);
    assert_eq!(BootManager::parse("native"), Some(BootManager::Native));
    assert_eq!(BootManager::parse("refind"), Some(BootManager::Refind));
    assert_eq!(BootManager::parse("Native"), None);
    assert_eq!(BootManager::CHOICES, ["refind", "native"]);
}

#[test]
fn entries_are_menuentry_blocks_the_boot_manager_reads() {
    let block = entries_block(&[entry("Windows Boot Manager", "win_dev")]);
    assert_eq!(
        block,
        "\nmenuentry \"Windows Boot Manager\" {\n    icon /EFI/ghoul/themes/ghoul-cyber/icons/os_win_dev.png\n    \
         volume \"11111111-2222-3333-4444-555555555555\"\n    loader \"\\EFI\\Microsoft\\Boot\\bootmgfw.efi\"\n}\n"
    );
}

#[test]
fn the_built_conf_keeps_its_text_and_only_the_icon_paths_move() {
    let built = "banner themes/ghoul-cyber/background.png\ntimeout 5\n\nmenuentry \"Win\" {\n    \
                 icon /EFI/refind/themes/ghoul-cyber/icons/os_win.png\n    loader \\EFI\\x.efi\n}\n";
    let native = native_theme_conf(built, &[entry("CachyOS", "cachyos")]);
    assert!(native.starts_with("banner themes/ghoul-cyber/background.png\ntimeout 5\n"));
    assert!(native.contains("    icon /EFI/ghoul/themes/ghoul-cyber/icons/os_win.png\n"));
    assert!(!native.contains("/EFI/refind"));
    assert!(native.ends_with("loader \"\\EFI\\Microsoft\\Boot\\bootmgfw.efi\"\n}\n"));
    // no entries: the text is the built one with the icon path moved, nothing appended
    assert_eq!(native_theme_conf("timeout 3", &[]), "timeout 3");
}

#[test]
fn labels_cannot_break_the_quoting() {
    let targets = vec![BootTarget {
        role: "cachyos".into(),
        source_icon: PathBuf::new(),
        device: "/dev/sda1".into(),
        partuuid: ESP_GUID.to_uppercase(),
        loader_path: r"\EFI\CachyOS\grubx64.efi".into(),
        mount_point: None,
    }];
    let mut roles = Roles::default();
    let mut boot = crate::adapt::BootEntry::new("0001", "Cachy \"OS\"\n", ESP_GUID, "");
    roles.0.push(("cachyos", boot.clone()));
    assert_eq!(
        entries_from_targets(&targets, &roles)[0].label,
        "Cachy 'OS'"
    );
    boot.label = "  ".into();
    roles.0[0].1 = boot;
    let made = entries_from_targets(&targets, &roles);
    assert_eq!(
        (made[0].label.as_str(), made[0].partuuid.as_str()),
        ("cachyos", ESP_GUID)
    );
}

#[test]
fn partition_devices_split_into_disk_and_number() {
    let split = |d: &str| split_partition_device(d);
    assert_eq!(split("/dev/sda1"), Some(("/dev/sda".into(), 1)));
    assert_eq!(split("/dev/sdb12"), Some(("/dev/sdb".into(), 12)));
    assert_eq!(split("/dev/nvme0n1p2"), Some(("/dev/nvme0n1".into(), 2)));
    assert_eq!(split("/dev/mmcblk0p1"), Some(("/dev/mmcblk0".into(), 1)));
    assert_eq!(split("/dev/vda"), None);
    assert_eq!(split("/dev/sda0"), None);
}

#[test]
fn the_file_set_is_the_loader_the_conf_and_the_owned_theme() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let files = native_files(&theme, IMAGE, &[entry("W", "win_dev")]).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.relative.as_str()).collect();
    assert_eq!(&names[..2], ["ghoulx64.efi", "theme.conf"]);
    assert_eq!(files[0].source, Source::Bytes(IMAGE.to_vec()));
    for owned in owned_relative_paths().iter().filter(|p| *p != "theme.conf") {
        assert!(
            names.contains(&format!("themes/ghoul-cyber/{owned}").as_str()),
            "{owned}"
        );
    }
    assert_eq!(files.len(), owned_relative_paths().len() + 1);
    let Source::Bytes(conf) = &files[1].source else {
        panic!("theme.conf is generated")
    };
    let conf = String::from_utf8(conf.clone()).unwrap();
    assert!(conf.starts_with("banner themes/ghoul-cyber/background.png\n"));
    assert!(conf.contains("menuentry \"W\" {"));
}

#[test]
fn build_only_writes_the_tree_below_efi_ghoul() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let files = native_files(&theme, IMAGE, &[]).unwrap();
    let out = dir.path().join("esp");
    let written = write_tree(&out, &files).unwrap();
    assert_eq!(written, out.join("EFI").join("ghoul"));
    assert_eq!(std::fs::read(written.join("ghoulx64.efi")).unwrap(), IMAGE);
    assert!(
        written
            .join("themes/ghoul-cyber/icons/os_win_dev.png")
            .is_file()
    );
    assert!(
        written
            .join("themes/ghoul-cyber/install-state.json")
            .is_file()
    );
    assert!(written.join("theme.conf").is_file());
    assert!(!out.join("EFI/BOOT").exists() && !out.join("EFI/refind").exists());
}

#[test]
fn the_transaction_puts_every_file_back_when_the_last_step_fails() {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let files = native_files(&theme, IMAGE, &[]).unwrap();
    let target = dir.path().join("EFI").join("ghoul");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("theme.conf"), b"mine").unwrap();
    let sys = Fake::linux();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &no_runner(),
        http: &http,
    };
    let error = install_files(&ctx, &target, &files, || {
        Err(ThemeError::new("entry failed"))
    })
    .unwrap_err();
    assert_eq!(error.message, "entry failed");
    assert_eq!(std::fs::read(target.join("theme.conf")).unwrap(), b"mine");
    assert!(!target.join("ghoulx64.efi").exists());
    // a folder this call created is removed again
    let fresh = dir.path().join("fresh").join("ghoul");
    install_files(&ctx, &fresh, &files, || Err(ThemeError::new("no"))).unwrap_err();
    assert!(!fresh.exists());
    // and a good run commits
    install_files(&ctx, &fresh, &files, || Ok(())).unwrap();
    assert_eq!(std::fs::read(fresh.join("ghoulx64.efi")).unwrap(), IMAGE);
    let _ = FileTransaction::new();
}

#[test]
fn the_plan_crosses_to_root_as_json_and_bad_ones_are_refused() {
    let plan = NativePlan {
        theme_source: std::env::temp_dir().join("dist").join("ghoul-cyber"),
        esp_root: std::env::temp_dir().join("boot-efi"),
        esp_device: "/dev/sda1".into(),
        esp_partuuid: ESP_GUID.into(),
        entries: vec![entry("Windows Boot Manager", "win_dev")],
    };
    let text = plan_to_json(&plan);
    assert_eq!(plan_from_json(&text).unwrap(), plan);
    let broken = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        edit(&mut value);
        plan_from_json(&value.to_string()).unwrap_err().message
    };
    for (what, edit) in [
        (
            "role",
            Box::new(|v: &mut serde_json::Value| v["entries"][0]["role"] = json!("evil"))
                as Box<dyn Fn(&mut serde_json::Value)>,
        ),
        (
            "guid",
            Box::new(|v| v["entries"][0]["partuuid"] = json!("zz\"; rm")),
        ),
        (
            "loader",
            Box::new(|v| v["entries"][0]["loader_path"] = json!("EFI/x.efi")),
        ),
        (
            "label",
            Box::new(|v| v["entries"][0]["label"] = json!("a\"b")),
        ),
        ("device", Box::new(|v| v["esp_device"] = json!("sda1"))),
        ("root", Box::new(|v| v["esp_root"] = json!("relative"))),
    ] {
        let message = broken(&*edit);
        assert!(
            message.starts_with("invalid privileged deployment plan: "),
            "{what}: {message}"
        );
    }
    assert!(plan_from_json("not json").is_err());
}

#[test]
fn the_plan_says_what_it_is_and_stays_on_its_own_paths() {
    let plan = NativePlan {
        theme_source: std::env::temp_dir().join("dist").join("ghoul-cyber"),
        esp_root: std::env::temp_dir().join("boot-efi"),
        esp_device: "/dev/sda1".into(),
        esp_partuuid: ESP_GUID.into(),
        entries: vec![entry("Windows Boot Manager", "win_dev")],
    };
    let text = plan_to_json(&plan);
    assert_eq!(plan_kind(&text).unwrap(), BootManager::Native);
    // the rEFInd plan (the original's format) has no such key; what is not an object is its parser's
    // business, which words the error as the original does
    for refind in [
        r#"{"targets": [], "theme_source": "/t", "refind_dir": "/r"}"#,
        "[]",
        "not json",
    ] {
        assert_eq!(plan_kind(refind).unwrap(), BootManager::Refind, "{refind}");
    }
    let edited = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        edit(&mut value);
        value.to_string()
    };
    for bad in [
        json!("refind"),
        json!("Native"),
        json!(5),
        json!(null),
        json!(["native"]),
    ] {
        let payload = edited(&|v| v["boot_manager"] = bad.clone());
        let message = plan_kind(&payload).unwrap_err().message;
        assert!(
            message.starts_with("invalid privileged deployment plan: "),
            "{message}"
        );
        assert!(plan_from_json(&payload).is_err(), "{payload}");
    }
    // the native parser does not take a plan without the key either
    let no_key = edited(&|v| {
        v.as_object_mut().unwrap().remove("boot_manager");
    });
    assert!(
        plan_from_json(&no_key)
            .unwrap_err()
            .message
            .contains("boot_manager is missing")
    );
    // paths: no `..` in the ESP root or the device
    let up = std::env::temp_dir().join("a").join("..").join("b");
    let escaping = edited(&|v| v["esp_root"] = json!(up.to_string_lossy()));
    assert!(
        plan_from_json(&escaping)
            .unwrap_err()
            .message
            .contains("the EFI partition is not valid")
    );
    let device = edited(&|v| v["esp_device"] = json!("/dev/../etc/passwd1"));
    assert!(
        plan_from_json(&device)
            .unwrap_err()
            .message
            .contains("the EFI partition is not valid")
    );
}

// ---- Linux -------------------------------------------------------------------------------------

const LISTING: &str = "BootCurrent: 0002\nBootOrder: 0002,0001\n\
Boot0001* Windows Boot Manager\tHD(1,GPT,11111111-2222-3333-4444-555555555555,0x800,0x32000)/\\File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)\n\
Boot0002* CachyOS\tHD(1,GPT,77777777-7777-7777-7777-777777777777,0x800,0x32000)/\\File(\\EFI\\CachyOS\\grubx64.efi)\n";

struct Box_ {
    _dir: tempfile::TempDir,
    sys: Fake,
    esp: PathBuf,
    theme: PathBuf,
    paths: LinuxPaths,
    commands: Rc<RefCell<Vec<Vec<String>>>>,
}

fn box_(secure_boot: Option<bool>) -> Box_ {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let esp = dir.path().join("boot-efi");
    std::fs::create_dir_all(esp.join("EFI/BOOT")).unwrap();
    std::fs::create_dir_all(esp.join("EFI/refind")).unwrap();
    std::fs::write(esp.join("EFI/BOOT/BOOTX64.EFI"), b"FALLBACK").unwrap();
    std::fs::write(esp.join("EFI/refind/refind.conf"), b"timeout 5\n").unwrap();
    let paths = LinuxPaths {
        boot_dir: dir.path().join("boot"),
        efivars: dir.path().join("efivars"),
        mount_base: dir.path().join("run"),
        drm: dir.path().join("drm"),
    };
    if let Some(on) = secure_boot {
        std::fs::create_dir_all(&paths.efivars).unwrap();
        std::fs::write(
            paths.efivars.join(format!("SecureBoot-{EFI_GLOBAL}")),
            [6, 0, 0, 0, u8::from(on)],
        )
        .unwrap();
    }
    let sys = Fake::linux();
    sys.euid.set(Some(0));
    sys.set_env("SUDO_ASKPASS", "");
    Box_ {
        _dir: dir,
        sys,
        esp,
        theme,
        paths,
        commands: Rc::default(),
    }
}

/// efibootmgr and lsblk of a PC with Windows on one disk and CachyOS (and the mounted ESP) on another.
fn runner(b: &Box_, with_entry: bool, create_fails: bool) -> Recorder {
    let esp = b.esp.to_string_lossy().into_owned();
    let seen = Rc::clone(&b.commands);
    Recorder::new(move |command| {
        seen.borrow_mut().push(command.to_vec());
        match command[0].as_str() {
            "efibootmgr" if command.get(1).map(String::as_str) == Some("-v") => {
                let ghoul = format!(
                    "Boot0003* Ghoul Cyber\tHD(1,GPT,{ESP_GUID},0x800,0x32000)/File(\\EFI\\ghoul\\ghoulx64.efi)\n"
                );
                done(0, &format!("{LISTING}{}", if with_entry { ghoul } else { String::new() }), "")
            }
            "efibootmgr" if create_fails => done(1, "", "efibootmgr: could not write"),
            "efibootmgr" => done(0, "created\n", ""),
            "lsblk" => done(
                0,
                &json!({"blockdevices": [
                    {"path": "/dev/nvme0n1p1", "type": "part", "partuuid": WIN_GUID, "label": "WIN", "partlabel": null, "size": 1, "mountpoints": [null]},
                    {"path": "/dev/sda1", "type": "part", "partuuid": ESP_GUID, "label": "ESP", "partlabel": null, "size": 1, "mountpoints": [esp]}
                ]})
                .to_string(),
                "",
            ),
            other => panic!("unexpected command {other}: {command:?}"),
        }
    })
}

fn deploy(
    b: &Box_,
    runner: &dyn Runner,
    boot: BootChoice,
    dry_run: bool,
) -> crate::sys::Result<()> {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &b.sys,
        runner,
        http: &http,
    };
    let args = LinuxDeployArgs {
        dry_run,
        non_interactive: true,
        boot,
        ..LinuxDeployArgs::default()
    };
    run_linux_deploy(&ctx, &b.theme, &args, &b.paths, Path::new(SELF_EXE), None)
}

fn create_calls(b: &Box_) -> Vec<Vec<String>> {
    b.commands
        .borrow()
        .iter()
        .filter(|c| c.get(1).map(String::as_str) == Some("--create"))
        .cloned()
        .collect()
}

#[test]
fn linux_as_root_writes_the_folder_and_adds_the_firmware_entry() {
    let b = box_(Some(false));
    deploy(&b, &runner(&b, false, false), native(), false).unwrap();
    let ghoul = b.esp.join("EFI/ghoul");
    assert_eq!(std::fs::read(ghoul.join("ghoulx64.efi")).unwrap(), IMAGE);
    let conf = std::fs::read_to_string(ghoul.join("theme.conf")).unwrap();
    // the same targets rEFInd gets an icon for: Windows (DEV and GAMING are one entry) and CachyOS
    assert!(conf.contains(&format!(
        "menuentry \"Windows Boot Manager\" {{\n    icon /EFI/ghoul/themes/ghoul-cyber/icons/os_win_dev.png\n    volume \"{WIN_GUID}\"\n    loader \"\\EFI\\Microsoft\\Boot\\bootmgfw.efi\"\n}}\n"
    )), "{conf}");
    assert!(conf.contains(&format!(
        "menuentry \"CachyOS\" {{\n    icon /EFI/ghoul/themes/ghoul-cyber/icons/os_cachyos.png\n    volume \"{ESP_GUID}\"\n    loader \"\\EFI\\CachyOS\\grubx64.efi\"\n}}\n"
    )), "{conf}");
    assert!(ghoul.join("themes/ghoul-cyber/background.png").is_file());
    // nobody else's files moved
    assert_eq!(
        std::fs::read(b.esp.join("EFI/BOOT/BOOTX64.EFI")).unwrap(),
        b"FALLBACK"
    );
    assert_eq!(
        std::fs::read(b.esp.join("EFI/refind/refind.conf")).unwrap(),
        b"timeout 5\n"
    );
    assert!(!b.esp.join("EFI/refind/themes").exists());
    assert_eq!(
        create_calls(&b),
        vec![argv(&[
            "efibootmgr",
            "--create",
            "--disk",
            "/dev/sda",
            "--part",
            "1",
            "--label",
            "Ghoul Cyber",
            "--loader",
            r"\EFI\ghoul\ghoulx64.efi",
        ])]
    );
}

#[test]
fn linux_does_not_create_a_second_firmware_entry() {
    let b = box_(Some(false));
    deploy(&b, &runner(&b, true, false), native(), false).unwrap();
    assert!(b.esp.join("EFI/ghoul/ghoulx64.efi").is_file());
    assert!(create_calls(&b).is_empty());
}

#[test]
fn linux_rolls_the_files_back_when_the_firmware_entry_fails() {
    let b = box_(Some(false));
    let first = b.esp.join("EFI/ghoul");
    let error = deploy(&b, &runner(&b, false, true), native(), false).unwrap_err();
    assert!(
        error.message.contains("efibootmgr failed with exit 1"),
        "{}",
        error.message
    );
    assert!(!first.exists(), "the folder this run created is gone");
    // an older install keeps its files
    std::fs::create_dir_all(&first).unwrap();
    std::fs::write(first.join("theme.conf"), b"old").unwrap();
    std::fs::write(first.join("ghoulx64.efi"), b"OLD").unwrap();
    deploy(&b, &runner(&b, false, true), native(), false).unwrap_err();
    assert_eq!(std::fs::read(first.join("theme.conf")).unwrap(), b"old");
    assert_eq!(std::fs::read(first.join("ghoulx64.efi")).unwrap(), b"OLD");
}

#[test]
fn linux_secure_boot_on_refuses_before_changing_anything() {
    let b = box_(Some(true));
    let error = deploy(&b, &runner(&b, false, false), native(), false).unwrap_err();
    assert!(
        error
            .message
            .starts_with("Secure Boot is ON, so the native boot manager"),
        "{}",
        error.message
    );
    assert!(!b.esp.join("EFI/ghoul").exists());
    assert!(create_calls(&b).is_empty());
}

#[test]
fn linux_unknown_secure_boot_warns_and_goes_on() {
    let b = box_(None);
    deploy(&b, &runner(&b, false, false), native(), false).unwrap();
    assert!(
        b.sys
            .printed()
            .contains("could not read the Secure Boot state")
    );
    assert!(b.esp.join("EFI/ghoul/ghoulx64.efi").is_file());
}

#[test]
fn linux_without_an_image_or_on_another_cpu_stops_first() {
    let b = box_(Some(false));
    let no_image = BootChoice {
        manager: BootManager::Native,
        efi: None,
    };
    assert_eq!(
        deploy(&b, &runner(&b, false, false), no_image, false)
            .unwrap_err()
            .message,
        NO_IMAGE
    );
    *b.sys.machine.borrow_mut() = "aarch64".into();
    assert_eq!(
        deploy(&b, &runner(&b, false, false), native(), false)
            .unwrap_err()
            .message,
        NOT_X64
    );
    assert!(!b.esp.join("EFI/ghoul").exists());
}

#[test]
fn linux_dry_run_prints_the_mapping_and_writes_nothing() {
    let b = box_(Some(false));
    deploy(&b, &runner(&b, false, false), native(), true).unwrap();
    let out = b.sys.printed();
    assert!(out.contains("Dry-run deployment mapping:\n"), "{out}");
    assert!(
        out.contains(&format!(
            "  win_dev: {WIN_GUID} \\EFI\\Microsoft\\Boot\\bootmgfw.efi (/dev/nvme0n1p1)\n"
        )),
        "{out}"
    );
    assert!(out.contains("  native boot manager: "), "{out}");
    assert!(!b.esp.join("EFI/ghoul").exists());
    assert!(create_calls(&b).is_empty());
}

#[test]
fn linux_as_a_user_hands_a_native_plan_to_sudo_and_the_child_applies_it() {
    let b = box_(Some(false));
    b.sys.euid.set(Some(1000));
    let plan_text = Rc::new(RefCell::new(String::new()));
    let (seen, command) = (
        Rc::clone(&plan_text),
        Rc::new(RefCell::new(Vec::<String>::new())),
    );
    let remember = Rc::clone(&command);
    b.sys.on_subprocess(move |argv, _| {
        *remember.borrow_mut() = argv.to_vec();
        let plan = argv[argv.iter().position(|a| a == "--_apply-plan").unwrap() + 1].clone();
        *seen.borrow_mut() = std::fs::read_to_string(plan).unwrap();
        done(0, "", "")
    });
    deploy(&b, &runner(&b, false, false), native(), false).unwrap();
    let command = command.borrow().clone();
    assert_eq!(&command[..3], ["sudo", "-n", "--"]);
    assert_eq!(command[3], SELF_EXE);
    assert_eq!(&command[command.len() - 2..], ["--boot-manager", "native"]);
    assert!(!b.esp.join("EFI/ghoul").exists(), "the user wrote nothing");
    // the privileged child: parse what was handed over and apply it as root
    let plan = plan_from_json(&plan_text.borrow()).unwrap();
    assert_eq!(plan.esp_device, "/dev/sda1");
    assert_eq!(plan.entries.len(), 2);
    b.sys.euid.set(Some(0));
    let http = FakeHttp::offline();
    let run = runner(&b, false, false);
    let ctx = Ctx {
        sys: &b.sys,
        runner: &run,
        http: &http,
    };
    crate::native::apply_linux(&ctx, &plan, IMAGE, None).unwrap();
    assert!(b.esp.join("EFI/ghoul/ghoulx64.efi").is_file());
    assert_eq!(create_calls(&b).len(), 1);
}

// ---- Windows -----------------------------------------------------------------------------------

fn listing(with_entry: bool, first: bool) -> String {
    let order = if with_entry && first {
        "{11111111-2222-3333-4444-555555555555}
                        {9dea862c-5cdd-4e70-acc1-f32b344d4795}"
            .to_string()
    } else {
        "{9dea862c-5cdd-4e70-acc1-f32b344d4795}".to_string()
    };
    let mut text = format!(
        "Firmware Boot Manager\r\n---------------------\r\nidentifier              {{a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}}\r\n\
         displayorder            {order}\r\n\r\nWindows Boot Manager\r\n--------------------\r\n\
         identifier              {{9dea862c-5cdd-4e70-acc1-f32b344d4795}}\r\ndevice                  partition=\\Device\\HarddiskVolume1\r\n\
         path                    \\EFI\\Microsoft\\Boot\\bootmgfw.efi\r\ndescription             Windows Boot Manager\r\n"
    );
    if with_entry {
        text.push_str(
            "\r\nFirmware Application (101fffff)\r\n-------------------------------\r\n\
             identifier              {11111111-2222-3333-4444-555555555555}\r\ndevice                  partition=\\Device\\HarddiskVolume1\r\n\
             path                    \\EFI\\ghoul\\ghoulx64.efi\r\ndescription             Ghoul Cyber\r\n",
        );
    }
    text
}

fn bcd_runner(listing: String, fail_on: Option<&'static str>) -> Recorder {
    Recorder::new(move |c| {
        if c[0] == "powershell" {
            if c.last().unwrap().contains("Get-Partition") {
                return done(0, "0:1:S\n", "");
            }
            return done(0, "paused\r\n", "");
        }
        let args = &c[1..];
        if fail_on.is_some_and(|f| args.iter().any(|a| a == f)) {
            return done(1, "", "Access denied.");
        }
        if args.starts_with(&["/enum".to_string(), "firmware".to_string()]) {
            return done(0, &listing, "");
        }
        if args.first().map(String::as_str) == Some("/copy") {
            return done(
                0,
                &format!("The entry was successfully copied to {NEW_ENTRY}.\r\n"),
                "",
            );
        }
        done(0, "The operation completed successfully.\r\n", "")
    })
}

fn bcd(calls: &[Vec<String>]) -> Vec<Vec<String>> {
    calls
        .iter()
        .filter(|c| c[0].to_lowercase().ends_with("bcdedit.exe"))
        .map(|c| c[1..].to_vec())
        .collect()
}

struct Pc {
    dir: tempfile::TempDir,
    sys: Fake,
    esp: PathBuf,
    theme: PathBuf,
}

fn pc(secure_boot: Option<bool>) -> Pc {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let esp = dir.path().join("esp");
    std::fs::create_dir_all(esp.join("EFI/Microsoft/Boot")).unwrap();
    std::fs::write(esp.join("EFI/Microsoft/Boot/bootmgfw.efi"), b"MS").unwrap();
    std::fs::create_dir_all(esp.join("EFI/refind")).unwrap();
    std::fs::write(esp.join("EFI/refind/refind.conf"), b"timeout 5\n").unwrap();
    let sys = Fake::windows();
    sys.fw_uefi.set(Some(true));
    sys.reg_sb.set(secure_boot);
    sys.native.set(Some(0x8664));
    sys.admin.set(true);
    sys.esp_roots.borrow_mut().insert("S".into(), esp.clone());
    Pc {
        dir,
        sys,
        esp,
        theme,
    }
}

fn windows_install(pc: &Pc, runner: &dyn Runner, dry_run: bool) -> crate::sys::Result<PathBuf> {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &pc.sys,
        runner,
        http: &http,
    };
    install_native_windows(&ctx, &pc.theme, Some(IMAGE), dry_run, None)
}

#[test]
fn windows_writes_the_folder_and_puts_the_entry_before_windows_boot_manager() {
    let pc = pc(Some(false));
    let runner = bcd_runner(listing(false, false), None);
    let dir = windows_install(&pc, &runner, false).unwrap();
    assert_eq!(
        crate::util::resolve(&dir),
        crate::util::resolve(&pc.esp.join("EFI/ghoul"))
    );
    assert_eq!(std::fs::read(dir.join("ghoulx64.efi")).unwrap(), IMAGE);
    assert!(
        dir.join("theme.conf").is_file()
            && dir.join("themes/ghoul-cyber/icons/os_win.png").is_file()
    );
    assert_eq!(
        std::fs::read(pc.esp.join("EFI/refind/refind.conf")).unwrap(),
        b"timeout 5\n"
    );
    let drive = win_drive(&pc.esp.to_string_lossy());
    let loader = r"\EFI\ghoul\ghoulx64.efi";
    assert_eq!(
        bcd(&runner.calls()),
        vec![
            argv(&["/enum", "firmware", "/v"]),
            argv(&["/copy", "{bootmgr}", "/d", "Ghoul Cyber"]),
            argv(&["/set", NEW_ENTRY, "device", &format!("partition={drive}")]),
            argv(&["/set", NEW_ENTRY, "path", loader]),
            argv(&[
                "/set",
                "{fwbootmgr}",
                "displayorder",
                NEW_ENTRY,
                "/addfirst"
            ]),
        ]
    );
    assert!(pc.sys.printed().contains("BitLocker paused"));
    assert!(
        pc.sys
            .printed()
            .contains("native boot manager added to the boot menu before Windows Boot Manager")
    );
}

#[test]
fn windows_leaves_an_entry_that_is_already_first_alone() {
    let pc = pc(Some(false));
    let runner = bcd_runner(listing(true, true), None);
    windows_install(&pc, &runner, false).unwrap();
    assert!(
        pc.sys
            .printed()
            .contains("native boot manager is the first boot entry")
    );
    assert_eq!(
        bcd(&runner.calls()),
        vec![argv(&["/enum", "firmware", "/v"])]
    );
    assert!(pc.esp.join("EFI/ghoul/ghoulx64.efi").is_file());
}

#[test]
fn windows_deletes_the_new_entry_and_the_folder_when_the_boot_order_fails() {
    let pc = pc(Some(false));
    let runner = bcd_runner(listing(false, false), Some("/addfirst"));
    windows_install(&pc, &runner, false).unwrap_err();
    assert!(!pc.esp.join("EFI/ghoul").exists());
    assert!(bcd(&runner.calls()).contains(&argv(&["/delete", NEW_ENTRY])));
}

#[test]
fn windows_secure_boot_on_refuses_and_writes_nothing() {
    let pc = pc(Some(true));
    let runner = bcd_runner(listing(false, false), None);
    let error = windows_install(&pc, &runner, false).unwrap_err().message;
    assert!(error.starts_with("Secure Boot is ON, so the native boot manager (not signed by Microsoft) would not start."), "{error}");
    assert!(error.contains("Nothing on the EFI partition was changed."));
    assert!(!pc.esp.join("EFI/ghoul").exists());
    assert!(bcd(&runner.calls()).is_empty());
}

#[test]
fn windows_stops_on_legacy_bios_other_cpus_and_a_missing_image() {
    let runner = bcd_runner(listing(false, false), None);
    let pc1 = pc(Some(false));
    pc1.sys.fw_uefi.set(Some(false));
    assert!(
        windows_install(&pc1, &runner, false)
            .unwrap_err()
            .message
            .contains("legacy BIOS mode")
    );
    let pc2 = pc(Some(false));
    pc2.sys.native.set(Some(0xAA64));
    assert_eq!(
        windows_install(&pc2, &runner, false).unwrap_err().message,
        NOT_X64
    );
    let pc3 = pc(Some(false));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &pc3.sys,
        runner: &runner,
        http: &http,
    };
    let error = install_native_windows(&ctx, &pc3.theme, None, false, None).unwrap_err();
    assert_eq!(error.message, NO_IMAGE);
    for p in [&pc1, &pc2, &pc3] {
        assert!(!p.esp.join("EFI/ghoul").exists());
    }
    assert!(bcd(&runner.calls()).is_empty());
}

#[test]
fn windows_dry_run_changes_nothing() {
    let pc = pc(Some(false));
    let runner = bcd_runner(listing(false, false), None);
    windows_install(&pc, &runner, true).unwrap();
    assert!(
        pc.sys
            .printed()
            .contains("dry run: would copy the native boot manager and the theme to ")
    );
    assert!(!pc.esp.join("EFI/ghoul").exists());
    assert!(bcd(&runner.calls()).is_empty());
}

#[test]
fn windows_unprivileged_asks_for_uac_with_the_boot_manager_flag() {
    let pc = pc(Some(false));
    pc.sys.admin.set(false);
    let calls = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen = Rc::clone(&calls);
    let runner = Recorder::new(move |c| {
        seen.borrow_mut().push(c.join(" "));
        done(0, "", "")
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &pc.sys,
        runner: &runner,
        http: &http,
    };
    // the elevated child leaves its log; here the log stays empty, so the run reports it
    let _ = run_windows_install_for(
        &ctx,
        &pc.theme,
        &WindowsArgs::default(),
        Path::new("C:/ghoul.exe"),
        None,
        None,
        native(),
    );
    let all = calls.borrow().join("\n");
    assert!(all.contains("--boot-manager"), "{all}");
    assert!(all.contains("--_windows-install"), "{all}");
    assert!(!pc.esp.join("EFI/ghoul").exists());
    let _ = &pc.dir;
}

// ---- --remove-native ---------------------------------------------------------------------------

const ENTRY: &str = "{11111111-2222-3333-4444-555555555555}";

/// A PC where the native boot manager was installed by this program (the real install ran).
fn installed_pc() -> Pc {
    let pc = pc(Some(false));
    windows_install(&pc, &bcd_runner(listing(false, false), None), false).unwrap();
    pc
}

fn remove_native(pc: &Pc, runner: &dyn Runner, dry_run: bool) -> crate::sys::Result<()> {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &pc.sys,
        runner,
        http: &http,
    };
    crate::windows::remove_native_windows(&ctx, dry_run)
}

#[test]
fn remove_native_deletes_the_entry_and_the_folder_and_nothing_else() {
    let pc = installed_pc();
    assert!(pc.esp.join("EFI/ghoul/ghoulx64.efi").is_file());
    let runner = bcd_runner(listing(true, true), None);
    remove_native(&pc, &runner, false).unwrap();
    assert!(!pc.esp.join("EFI/ghoul").exists());
    assert!(pc.esp.join("EFI/Microsoft/Boot/bootmgfw.efi").is_file());
    assert_eq!(
        std::fs::read(pc.esp.join("EFI/refind/refind.conf")).unwrap(),
        b"timeout 5\n"
    );
    assert!(bcd(&runner.calls()).contains(&argv(&["/delete", ENTRY])));
    let printed = pc.sys.printed();
    assert!(
        printed.contains("native boot manager removed from "),
        "{printed}"
    );
    assert!(printed.contains("the PC starts Windows directly again"));
    // the entry was first in the display order: BitLocker is paused before it goes
    assert!(printed.contains("BitLocker paused"), "{printed}");
}

#[test]
fn remove_native_refuses_a_folder_this_program_did_not_write() {
    let pc = pc(Some(false));
    let dir = pc.esp.join("EFI/ghoul");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ghoulx64.efi"), b"someone else's").unwrap();
    std::fs::write(dir.join("notes.txt"), b"keep").unwrap();
    for what in ["no theme state", "bad theme state"] {
        if what == "bad theme state" {
            std::fs::create_dir_all(dir.join("themes/ghoul-cyber")).unwrap();
            std::fs::write(dir.join("theme.conf"), b"x").unwrap();
            std::fs::write(dir.join("themes/ghoul-cyber/install-state.json"), b"[]").unwrap();
        }
        let runner = bcd_runner(listing(true, true), None);
        let error = remove_native(&pc, &runner, false).unwrap_err();
        assert!(
            error
                .message
                .ends_with("was not installed by this program; nothing was changed"),
            "{what}: {}",
            error.message
        );
        assert!(dir.join("notes.txt").is_file(), "{what}");
        assert!(
            !bcd(&runner.calls()).iter().any(|c| c[0] == "/delete"),
            "{what}"
        );
    }
}

#[test]
fn remove_native_refuses_a_link_in_place_of_the_folder() {
    let pc = pc(Some(false));
    let elsewhere = pc.dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("ghoulx64.efi"), b"x").unwrap();
    std::fs::write(elsewhere.join("theme.conf"), b"x").unwrap();
    std::fs::create_dir_all(elsewhere.join("themes/ghoul-cyber")).unwrap();
    std::fs::write(
        elsewhere.join("themes/ghoul-cyber/install-state.json"),
        br#"{"format_version": 1}"#,
    )
    .unwrap();
    let link = pc.esp.join("EFI/ghoul");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&elsewhere)
        .output();
    if !made.is_ok_and(|out| out.status.success()) {
        return; // no junction on this system
    }
    let runner = bcd_runner(listing(true, true), None);
    remove_native(&pc, &runner, false).unwrap_err();
    assert!(elsewhere.join("ghoulx64.efi").is_file());
    assert!(!bcd(&runner.calls()).iter().any(|c| c[0] == "/delete"));
}

#[test]
fn remove_native_still_removes_the_entry_when_the_folder_is_already_gone() {
    let pc = pc(Some(false));
    let runner = bcd_runner(listing(true, false), None);
    remove_native(&pc, &runner, false).unwrap();
    assert!(bcd(&runner.calls()).contains(&argv(&["/delete", ENTRY])));
    assert!(pc.sys.printed().contains("its folder was already gone"));
}

#[test]
fn remove_native_without_the_entry_removes_the_folder() {
    let pc = installed_pc();
    let runner = bcd_runner(listing(false, false), None);
    remove_native(&pc, &runner, false).unwrap();
    assert!(!pc.esp.join("EFI/ghoul").exists());
    assert!(!bcd(&runner.calls()).iter().any(|c| c[0] == "/delete"));
}

#[test]
fn remove_native_with_nothing_installed_says_so_and_changes_nothing() {
    let pc = pc(Some(false));
    let runner = bcd_runner(listing(false, false), None);
    let error = remove_native(&pc, &runner, false).unwrap_err();
    assert_eq!(
        error.message,
        "no native boot manager installed by this program was found; nothing was changed"
    );
}

#[test]
fn remove_native_dry_run_changes_nothing() {
    let pc = installed_pc();
    let runner = bcd_runner(listing(true, true), None);
    remove_native(&pc, &runner, true).unwrap();
    assert!(pc.esp.join("EFI/ghoul/ghoulx64.efi").is_file());
    assert!(!bcd(&runner.calls()).iter().any(|c| c[0] == "/delete"));
    assert!(
        pc.sys
            .printed()
            .contains("dry run: would remove the 'Ghoul Cyber' boot entry and ")
    );
}

#[test]
fn remove_native_is_for_windows_and_asks_uac_with_the_same_child() {
    let http = FakeHttp::offline();
    // Linux: said in the wording of the original's Windows-only flags
    let sys = Fake::linux();
    let runner = no_runner();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let error = crate::windows::run_windows_remove_native(&ctx, false, Path::new("exe"), false)
        .unwrap_err();
    assert!(
        error
            .message
            .starts_with("--remove-native is for Windows; on Linux ")
    );
    // Windows without administrator rights: the hidden child carries both removals when both are asked
    for (both, expected) in [(false, "--remove-native"), (true, "--remove-refind")] {
        let pc = pc(Some(false));
        pc.sys.admin.set(false);
        let runner = bcd_runner(listing(true, true), None);
        let ctx = Ctx {
            sys: &pc.sys,
            runner: &runner,
            http: &http,
        };
        let _ = crate::windows::run_windows_remove_native(&ctx, true, Path::new("exe"), both);
        let script = runner
            .calls()
            .iter()
            .filter(|c| c[0] == "powershell")
            .map(|c| c.last().unwrap().clone())
            .find(|text| text.contains("--_windows-remove"))
            .expect("the elevation script ran");
        assert!(
            script.contains("--remove-native") && script.contains("--dry-run"),
            "{script}"
        );
        assert_eq!(
            script.contains("--remove-refind"),
            both,
            "{expected}: {script}"
        );
    }
}

#[test]
fn remove_native_and_remove_refind_together_remove_both_in_one_run() {
    let pc = installed_pc();
    let refind = pc.esp.join("EFI/refind");
    std::fs::write(
        refind.join("ghoul-cyber-refind.json"),
        br#"{"loader": "\\EFI\\refind\\refind_x64.efi"}"#,
    )
    .unwrap();
    let runner = bcd_runner(listing(true, true), None);
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &pc.sys,
        runner: &runner,
        http: &http,
    };
    crate::windows::run_windows_remove_native(&ctx, false, Path::new("exe"), true).unwrap();
    assert!(!pc.esp.join("EFI/ghoul").exists());
    assert!(!refind.exists());
    assert!(pc.esp.join("EFI/Microsoft/Boot/bootmgfw.efi").is_file());
}
