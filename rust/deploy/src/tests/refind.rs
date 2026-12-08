//! Ports of the boot-entry, role and rEFInd-discovery tests (tests/test_build_and_deploy_theme.py
//! UefiAssignmentTests, DeploymentPrimitiveTests, RefindInstallTests; tests/test_linux_deploy.py
//! FindRefindDirTests, RootFileExistsTests, RootOnlyEspTests mount-root tests).

use crate::adapt::{self, BootEntry};
use crate::linux::root_file_exists;
use crate::refind::*;
use crate::sys::Ctx;
use crate::testkit::*;
use serde_json::json;
use std::io;
use std::path::{Path, PathBuf};

pub const EFIBOOTMGR_FIXTURE: &str = r"BootCurrent: 0007
BootOrder: 0007,0001,0002
Boot0001* Windows DEV HD(1,GPT,11111111-1111-1111-1111-111111111111,0x800,0x32000)/\File(\EFI\Microsoft\Boot\bootmgfw.efi)
Boot0002* Windows Boot Manager HD(1,GPT,22222222-2222-2222-2222-222222222222,0x800,0x32000)/\File(\EFI\Microsoft\Boot\bootmgfw.efi)
Boot0007* CachyOS HD(1,GPT,77777777-7777-7777-7777-777777777777,0x800,0x32000)/\File(\EFI\CachyOS\grubx64.efi)
";

pub const EFIBOOTMGR_MODERN_FIXTURE: &str = "BootCurrent: 0001\nBootOrder: 0001,0000\n\
Boot0000* Windows Boot Manager\tHD(1,GPT,af082e06-e080-47ed-b3e8-450398c9ec9e,0x800,0x32000)/\\EFI\\MICROSOFT\\BOOT\\BOOTMGFW.EFI57494e\n\
Boot0001* rEFInd Boot Manager\tHD(1,GPT,4191cc89-cbaa-4fbf-9fe0-29e52561287d,0x1000,0x400000)/\\EFI\\refind\\refind_x64.efi\n";

pub const LSBLK_FIXTURE: &str = r#"{
  "blockdevices": [
    {"path":"/dev/nvme0n1","type":"disk","children":[
      {"path":"/dev/nvme0n1p1","partuuid":"11111111-1111-1111-1111-111111111111","label":"WIN_DEV","partlabel":"DEV_ESP","size":"260M","mountpoints":[]},
      {"path":"/dev/nvme0n1p2","partuuid":"77777777-7777-7777-7777-777777777777","label":"CACHY","partlabel":"CachyOS","size":"1G","mountpoints":["/boot"]}
    ]},
    {"path":"/dev/nvme1n1","type":"disk","children":[
      {"path":"/dev/nvme1n1p1","partuuid":"22222222-2222-2222-2222-222222222222","label":"WIN_GAME","partlabel":"GAMING_ESP","size":"260M","mountpoints":[]}
    ]}
  ]
}"#;

const BOOT: &str = "/boot";
const BOOTMGFW: &str = r"\EFI\Microsoft\Boot\bootmgfw.efi";

fn roles(
    sys: &Fake,
    entries: &[BootEntry],
    choose: Option<ChooseDev>,
    non_interactive: bool,
    previous: Option<&serde_json::Value>,
) -> crate::sys::Result<Roles> {
    assign_boot_roles(
        sys,
        entries,
        choose,
        non_interactive,
        previous,
        None,
        Path::new(BOOT),
    )
}

fn enriched() -> Vec<BootEntry> {
    let parsed = adapt::parse_efibootmgr(EFIBOOTMGR_FIXTURE).unwrap();
    adapt::enrich_boot_entries(&parsed, &adapt::parse_lsblk(LSBLK_FIXTURE).unwrap()).unwrap()
}

// ---- UefiAssignmentTests -----------------------------------------------------------------------

#[test]
fn parses_enriches_and_assigns_three_boot_entries() {
    let result = roles(&Fake::linux(), &enriched(), None, true, None).unwrap();
    assert_eq!(
        result.get("win_dev").unwrap().partuuid,
        "11111111-1111-1111-1111-111111111111"
    );
    assert_eq!(
        result.get("win_game").unwrap().partuuid,
        "22222222-2222-2222-2222-222222222222"
    );
    assert_eq!(result.get("cachyos").unwrap().bootnum, "0007");
    assert_eq!(result.get("win_game").unwrap().device, "/dev/nvme1n1p1");
}

#[test]
fn modern_efibootmgr_parsing_and_kernel_fallback() {
    let parsed = adapt::parse_efibootmgr(EFIBOOTMGR_MODERN_FIXTURE).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].loader_path, r"\EFI\MICROSOFT\BOOT\BOOTMGFW.EFI");
    assert_eq!(parsed[1].loader_path, r"\EFI\refind\refind_x64.efi");
}

#[test]
fn ambiguous_windows_requires_choice_or_fails_noninteractive() {
    let entries = vec![
        BootEntry::new("0001", "Windows Boot Manager", "a", BOOTMGFW),
        BootEntry::new("0002", "Windows Boot Manager", "b", BOOTMGFW),
        BootEntry::new("0003", "CachyOS", "c", r"\EFI\CachyOS\grubx64.efi"),
    ];
    let sys = Fake::linux();
    let error = roles(&sys, &entries, None, true, None).unwrap_err();
    assert!(error.message.contains("ambiguous"), "{error}");
    let result = roles(&sys, &entries, Some(&|_| Ok(1)), false, None).unwrap();
    assert_eq!(result.get("win_dev").unwrap().bootnum, "0002");
    assert_eq!(result.get("win_game").unwrap().bootnum, "0001");
}

#[test]
fn previous_mapping_must_match_guid_and_loader() {
    let previous = json!({
        "win_dev": {"partuuid": "11111111-1111-1111-1111-111111111111", "loader_path": BOOTMGFW},
        "win_game": {"partuuid": "wrong-guid", "loader_path": BOOTMGFW},
    });
    let result = roles(&Fake::linux(), &enriched(), None, true, Some(&previous)).unwrap();
    assert_eq!(result.get("win_dev").unwrap().bootnum, "0001");
    assert_eq!(result.get("win_game").unwrap().bootnum, "0002");
}

#[test]
fn loader_icon_uses_same_directory_and_png_stem() {
    assert_eq!(
        adapt::icon_path_for_loader(BOOTMGFW).unwrap(),
        r"\EFI\Microsoft\Boot\bootmgfw.png"
    );
}

#[test]
fn linux_only_and_other_distros_need_no_windows() {
    let ubuntu = BootEntry::new("0001", "ubuntu", "c", r"\EFI\ubuntu\shimx64.efi");
    let sys = Fake::linux();
    *sys.os_id.borrow_mut() = "ubuntu".into();
    assert!(
        roles(&sys, std::slice::from_ref(&ubuntu), None, true, None)
            .unwrap()
            .is_empty()
    );
    let cachy = BootEntry::new("0002", "CachyOS", "d", r"\vmlinuz-linux-cachyos");
    *sys.os_id.borrow_mut() = "cachyos".into();
    assert_eq!(
        roles(&sys, &[cachy], None, true, None).unwrap().keys(),
        vec!["cachyos"]
    );
    let win = BootEntry::new("0003", "Windows Boot Manager", "e", BOOTMGFW);
    *sys.os_id.borrow_mut() = "fedora".into();
    assert_eq!(
        roles(&sys, &[win, ubuntu], None, true, None)
            .unwrap()
            .keys(),
        vec!["win_dev", "win_game"]
    );
}

#[test]
fn three_windows_choice_never_pairs_a_system_with_itself() {
    let wins: Vec<BootEntry> = (0..3)
        .map(|i| {
            BootEntry::new(
                &format!("000{i}"),
                "Windows Boot Manager",
                &i.to_string(),
                BOOTMGFW,
            )
        })
        .collect();
    let result = roles(&Fake::linux(), &wins, Some(&|_| Ok(2)), false, None).unwrap();
    assert_eq!(result.get("win_dev"), Some(&wins[2]));
    assert_ne!(result.get("win_game"), Some(&wins[2]));
}

#[test]
fn an_invalid_dev_choice_is_refused() {
    let wins = vec![
        BootEntry::new("1", "Windows", "a", BOOTMGFW),
        BootEntry::new("2", "Windows", "b", BOOTMGFW),
    ];
    let error = roles(&Fake::linux(), &wins, Some(&|_| Ok(5)), false, None).unwrap_err();
    assert_eq!(error.message, "invalid DEV selection");
}

#[test]
fn the_cachyos_kernel_is_found_when_no_entry_names_it() {
    // added: the /boot probe of assign_boot_roles (no efibootmgr entry for CachyOS)
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("vmlinuz-linux-cachyos"), b"k").unwrap();
    std::fs::write(dir.path().join("vmlinuz-linux-cachyos-lts"), b"k").unwrap();
    let sys = Fake::linux();
    sys.euid.set(Some(0));
    *sys.os_id.borrow_mut() = "cachyos".into();
    let found = find_cachyos_kernel(&sys, dir.path()).unwrap();
    assert_eq!(found.file_name().unwrap(), "vmlinuz-linux-cachyos");
    let devices = adapt::parse_lsblk(LSBLK_FIXTURE).unwrap();
    let entries = vec![BootEntry::new(
        "0001",
        "ubuntu",
        "x",
        r"\EFI\ubuntu\shimx64.efi",
    )];
    let result =
        assign_boot_roles(&sys, &entries, None, true, None, Some(&devices), dir.path()).unwrap();
    let cachy = result.get("cachyos").unwrap();
    assert_eq!(
        (
            cachy.bootnum.as_str(),
            cachy.loader_path.as_str(),
            cachy.device.as_str()
        ),
        ("AUTO", r"\vmlinuz-linux-cachyos", "/dev/nvme0n1p2")
    );
}

#[test]
fn a_kernel_link_leaving_the_boot_tree_is_ignored_and_sudo_lists_it() {
    let dir = tempfile::tempdir().unwrap();
    let sys = Fake::linux();
    sys.on_subprocess(|argv, _| {
        assert_eq!(&argv[..3], ["sudo", "-n", "ls"]);
        done(0, "vmlinuz-linux-cachyos\nvmlinuz-linux\ninitramfs\n", "")
    });
    assert_eq!(
        find_cachyos_kernel(&sys, dir.path()),
        Some(dir.path().join("vmlinuz-linux-cachyos"))
    );
}

// ---- DeploymentPrimitiveTests / FindRefindDirTests ---------------------------------------------

fn write_refind(folder: &Path, binary: bool) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("refind.conf"), "timeout 5\n").unwrap();
    if binary {
        std::fs::write(folder.join("refind_x64.efi"), b"MZ").unwrap();
    }
}

fn resolved(path: &Path) -> PathBuf {
    crate::util::resolve(path)
}

fn root_user() -> Fake {
    let sys = Fake::linux();
    sys.euid.set(Some(0));
    sys
}

#[test]
fn refind_candidate_requires_config_and_binary() {
    let dir = tempfile::tempdir().unwrap();
    let invalid = dir.path().join("invalid");
    let valid = dir.path().join("EFI").join("refind");
    std::fs::create_dir(&invalid).unwrap();
    std::fs::create_dir_all(&valid).unwrap();
    std::fs::write(valid.join("refind.conf"), "timeout 5\r\n").unwrap();
    std::fs::write(valid.join("refind_x64.efi"), b"MZ").unwrap();
    assert_eq!(
        find_refind_dir(&root_user(), None, &[invalid, valid.clone()]).unwrap(),
        resolved(&valid)
    );
}

#[test]
fn explicit_invalid_refind_path_does_not_fall_through() {
    let dir = tempfile::tempdir().unwrap();
    let error = find_refind_dir(&root_user(), Some(&dir.path().join("missing")), &[]).unwrap_err();
    assert!(error.message.contains("invalid rEFInd"), "{error}");
}

#[test]
fn finds_refind_installed_as_fallback_loader() {
    // refind-install upgrades a rEFInd found in EFI/BOOT instead of creating EFI/refind
    let dir = tempfile::tempdir().unwrap();
    let esp = dir.path();
    let boot = esp.join("EFI").join("BOOT");
    std::fs::create_dir_all(&boot).unwrap();
    std::fs::write(boot.join("BOOTX64.EFI"), b"MZ").unwrap();
    let other = esp.join("EFI").join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("BOOTX64.EFI"), b"MZ").unwrap();
    std::fs::write(other.join("refind.conf"), "").unwrap();
    let sys = root_user();
    // a plain fallback loader is not rEFInd
    assert!(
        find_refind_dir(
            &sys,
            None,
            &[esp.join("EFI").join("refind"), boot.clone(), other]
        )
        .is_err()
    );
    std::fs::write(boot.join("refind.conf"), "timeout 5\n").unwrap();
    assert_eq!(
        find_refind_dir(&sys, None, &[esp.join("EFI").join("refind"), boot.clone()]).unwrap(),
        resolved(&boot)
    );
    let proper = esp.join("EFI").join("refind");
    std::fs::create_dir(&proper).unwrap();
    std::fs::write(proper.join("refind.conf"), "").unwrap();
    std::fs::write(proper.join("refind_x64.efi"), b"MZ").unwrap();
    assert_eq!(
        find_refind_dir(&sys, None, &[proper.clone(), boot]).unwrap(),
        resolved(&proper)
    );
    let mut entry = BootEntry::new("0001", "x", "p", "/vmlinuz");
    entry.mount_points = vec!["/boot".into()];
    let candidates = refind_candidates(&[entry]);
    let at = |p: &str| candidates.iter().position(|c| c == Path::new(p)).unwrap();
    assert!(at("/boot/EFI/refind") < at("/boot/EFI/BOOT"));
}

#[test]
fn candidates_of_a_loader_inside_refind_follow_its_directory() {
    let mut entry = BootEntry::new("0001", "rEFInd", "p", r"\EFI\refind\refind_x64.efi");
    entry.mount_points = vec!["/esp".into()];
    let candidates = refind_candidates(&[entry]);
    assert!(candidates.contains(&PathBuf::from("/esp").join("EFI").join("refind")));
    assert_eq!(
        candidates
            .iter()
            .filter(|c| **c == PathBuf::from("/esp").join("EFI").join("refind"))
            .count(),
        1
    );
    assert!(candidates.contains(&PathBuf::from("/esp").join("EFI").join("BOOT")));
}

#[test]
fn privileged_probe_requires_a_refind_binary() {
    let dir = tempfile::tempdir().unwrap();
    let hidden = dir.path().join("EFI").join("refind"); // not visible to this user
    let sys = Fake::linux();
    sys.on_subprocess(|command, _| {
        if command[2] == "test" {
            done(0, "", "")
        } else {
            done(0, "refind.conf\nicons\n", "") // no refind_*.efi
        }
    });
    assert!(find_refind_dir(&sys, None, std::slice::from_ref(&hidden)).is_err());
    assert!(!sys.sub_calls.borrow().is_empty());
    sys.on_subprocess(|command, _| {
        if command[2] == "ls" {
            done(0, "refind.conf\nrefind_x64.efi\n", "")
        } else {
            done(0, "", "")
        }
    });
    assert_eq!(
        find_refind_dir(&sys, None, std::slice::from_ref(&hidden)).unwrap(),
        resolved(&hidden)
    );
}

#[test]
fn missing_sudo_is_not_a_traceback() {
    let dir = tempfile::tempdir().unwrap();
    let sys = Fake::linux();
    sys.on_subprocess(|_, _| Err(io::Error::from(io::ErrorKind::NotFound)));
    let error = find_refind_dir(&sys, None, &[dir.path().join("EFI").join("refind")]).unwrap_err();
    assert!(!error.unreadable);
}

#[test]
fn unreadable_explicit_directory_is_not_called_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let sys = root_user();
    sys.deny(dir.path());
    let error =
        find_refind_dir(&sys, Some(&dir.path().join("EFI").join("refind")), &[]).unwrap_err();
    assert!(error.unreadable);
    assert!(error.message.contains("root-only"));
    assert!(!error.message.contains("invalid rEFInd directory"));
}

#[test]
fn unreadable_partitions_are_named_in_the_not_found_error() {
    let dir = tempfile::tempdir().unwrap();
    let sys = root_user();
    sys.deny(dir.path());
    let error = find_refind_dir(&sys, None, &[dir.path().join("EFI").join("refind")]).unwrap_err();
    assert!(error.unreadable);
    assert!(error.message.contains("could not be read"), "{error}");
}

#[test]
fn plain_missing_directory_stays_a_plain_error() {
    let dir = tempfile::tempdir().unwrap();
    let sys = root_user();
    let explicit = find_refind_dir(&sys, Some(&dir.path().join("nope")), &[]).unwrap_err();
    assert!(!explicit.unreadable);
    let searched = find_refind_dir(&sys, None, &[dir.path().join("nope")]).unwrap_err();
    assert!(!searched.unreadable);
    assert_eq!(
        searched.message,
        "rEFInd installation was not found; mount the ESP or pass --refind-dir"
    );
}

#[test]
fn readable_esp_is_found_without_sudo() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("EFI").join("refind");
    write_refind(&folder, true);
    let sys = Fake::linux(); // unprivileged, and any process start panics
    assert_eq!(
        find_refind_dir(&sys, None, std::slice::from_ref(&folder)).unwrap(),
        resolved(&folder)
    );
}

// ---- RootFileExistsTests -----------------------------------------------------------------------

fn root_file_check(sys: &Fake, path: &Path, runner: &Recorder) -> bool {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys,
        runner,
        http: &http,
    };
    root_file_exists(&ctx, path)
}

#[test]
fn permission_error_falls_back_to_sudo_test() {
    let dir = tempfile::tempdir().unwrap();
    let sys = Fake::linux();
    sys.deny(dir.path());
    let runner = Recorder::new(|_| done(0, "", ""));
    assert!(root_file_check(
        &sys,
        &dir.path().join("efi").join("x.efi"),
        &runner
    ));
    let calls = runner.calls();
    assert_eq!(
        &calls[0][calls[0].len() - 3..calls[0].len() - 1],
        ["test", "-f"]
    );
}

#[test]
fn root_and_non_posix_do_not_ask_sudo() {
    let dir = tempfile::tempdir().unwrap();
    for euid in [Some(0), None] {
        let sys = Fake::linux();
        sys.euid.set(euid);
        sys.deny(dir.path());
        let runner = Recorder::new(|_| panic!("must not run sudo"));
        assert!(!root_file_check(&sys, &dir.path().join("x"), &runner));
    }
}

#[test]
fn unprivileged_posix_follows_the_effective_uid() {
    use crate::sys::SystemExt;
    let sys = Fake::linux();
    sys.euid.set(Some(0));
    assert!(!sys.is_unprivileged_posix());
    sys.euid.set(Some(1000));
    assert!(sys.is_unprivileged_posix());
    sys.euid.set(None);
    assert!(!sys.is_unprivileged_posix()); // no geteuid, as on Windows
}

// ---- mount roots -------------------------------------------------------------------------------

#[test]
fn message_counts_partitions_not_candidate_paths() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let sys = root_user();
    sys.deny(&first);
    sys.deny(&second);
    *sys.mount_root_hook.borrow_mut() = Some(Box::new(|p: &Path| {
        p.parent().unwrap().parent().unwrap().to_path_buf()
    }));
    let candidates = vec![
        first.join("EFI").join("refind"),
        first.join("EFI").join("BOOT"),
        second.join("EFI").join("refind"),
        second.join("EFI").join("BOOT"),
    ];
    let error = find_refind_dir(&sys, None, &candidates).unwrap_err();
    assert!(error.unreadable);
    assert!(error.message.contains("2 partition(s)"), "{error}");
}

#[test]
fn mount_root_is_the_nearest_mount_point() {
    use crate::sys::System;
    let sys = Fake::linux();
    sys.mounts.borrow_mut().insert(PathBuf::from("/boot/efi"));
    assert_eq!(
        sys.mount_root(Path::new("/boot/efi/EFI/refind")),
        PathBuf::from("/boot/efi")
    );
}

#[test]
fn choosing_dev_interactively_prints_the_menu_and_accepts_a_valid_number() {
    // added: _choose_dev_interactively (English prompts, repeats until a valid number)
    let sys = Fake::linux();
    sys.inputs
        .borrow_mut()
        .extend([Ok("x".into()), Ok("9".into()), Ok(" 2 ".into())]);
    let mut first = BootEntry::new("0001", "Windows Boot Manager", "a", BOOTMGFW);
    first.device = "/dev/a".into();
    let second = BootEntry::new("0002", "Windows Boot Manager", "b", BOOTMGFW);
    assert_eq!(choose_dev_interactively(&sys, &[first, second]).unwrap(), 1);
    let text = sys.printed();
    assert!(text.contains("Choose the Windows DEV entry:"));
    assert!(text.contains("  1. Boot0001 | Windows Boot Manager | /dev/a | a"));
    assert_eq!(text.matches("Type one of the numbers above.").count(), 2);
    let eof = Fake::linux();
    let error =
        choose_dev_interactively(&eof, &[BootEntry::new("1", "a", "b", "\\x")]).unwrap_err();
    assert_eq!(error.message, "interactive DEV selection needs a terminal");
}
