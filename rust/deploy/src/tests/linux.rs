//! Ports of the Linux dependency, package, extra-tool, install_refind, Secure Boot and
//! apply_deployment tests (tests/test_linux_deploy.py, tests/test_build_and_deploy_theme.py).

use crate::adapt::{BootTarget, DeploymentPlan, FileTransaction};
use crate::files::{self, MANAGED_END};
use crate::linux::*;
use crate::sys::Ctx;
use crate::testkit::*;
use crate::util::{json_dumps, sha256_bytes};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn root() -> Fake {
    let sys = Fake::linux();
    sys.euid.set(Some(0));
    sys
}

fn name_line(command: &[String]) -> String {
    format!("Name            : {}\n", command[2])
}

// ---- ArchMemtestTests --------------------------------------------------------------------------

const ARCH_FILES: [&str; 2] = [
    "/boot/memtest86+/memtest86x64.efi",
    "/boot/memtest86+/memtest86ia32.efi",
];

fn posix(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[test]
fn sources_and_arch_fallback_know_the_real_package_layout() {
    let memtest = EXTRA_TOOLS.iter().find(|t| t.tool == "memtest").unwrap();
    assert!(
        memtest
            .sources
            .contains(&"/boot/memtest86+/memtest86x64.efi")
    );
    assert!(memtest.sources.contains(&"/boot/memtest86+/memtest.efi")); // older packages
    let (_, member, destination) = ARCH_EFI_FALLBACK
        .iter()
        .find(|(t, _)| *t == "memtest")
        .unwrap()
        .1;
    assert_eq!(member, "boot/memtest86+/memtest86x64.efi");
    assert!(destination.ends_with(".efi"));
}

#[test]
fn memtest_found_after_installing_the_arch_package() {
    let installed = Rc::new(RefCell::new(Vec::<Vec<String>>::new()));
    let sys = root();
    let seen = installed.clone();
    *sys.file_hook.borrow_mut() = Some(Box::new(move |p| {
        !seen.borrow().is_empty() && ARCH_FILES.contains(&posix(p).as_str())
    }));
    let log = installed.clone();
    let runner = Recorder::new(move |c| {
        if c[..2] == ["pacman", "-Si"] {
            return done(0, &name_line(c), "");
        }
        if c[..2] == ["pacman", "-S"] {
            log.borrow_mut().push(c.to_vec());
        }
        done(0, "", "")
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let planned = plan_extra_tools(
        &ctx,
        &["memtest".to_string()],
        Path::new("/boot"),
        Some("pacman"),
    );
    assert_eq!(
        planned,
        vec![(
            "/boot/memtest86+/memtest86x64.efi".to_string(),
            "memtest86.efi".to_string()
        )]
    );
}

// ---- Pacman / package manager tests ------------------------------------------------------------

#[test]
fn never_runs_sy_with_packages() {
    let sys = root();
    let runner = Recorder::new(|_| done(1, "", "error: target not found: python-pillow"));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let error = bootstrap_linux_dependencies(&ctx, &["Pillow"], Some("pacman")).unwrap_err();
    assert!(error.message.contains("pacman -Syu"), "{error}");
    let calls = runner.calls();
    assert_eq!(
        calls.iter().map(|c| c[1].as_str()).collect::<Vec<_>>(),
        ["-S"]
    );
    assert!(!calls.iter().any(|c| c.contains(&"-Sy".to_string())));
}

#[test]
fn pacman_never_refreshes_databases_for_a_single_package() {
    let sys = root();
    let runner = Recorder::new(|c| {
        if c.contains(&"-S".to_string()) {
            done(
                1,
                "",
                "warning: database file for 'core' does not exist\nerror: target not found: python-pillow",
            )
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
    let error = bootstrap_linux_dependencies(&ctx, &["Pillow"], Some("pacman")).unwrap_err();
    assert!(error.message.contains("pacman -Syu"));
    assert_eq!(
        runner
            .calls()
            .iter()
            .map(|c| c[1].clone())
            .collect::<Vec<_>>(),
        ["-S"]
    ); // no partial upgrade
}

#[test]
fn other_managers_still_refresh_and_retry() {
    assert!(package_manager("pacman").unwrap().refresh.is_none());
    for manager in LINUX_PACKAGE_MANAGERS.iter().filter(|m| m.name != "pacman") {
        assert!(manager.refresh.is_some(), "{}", manager.name);
    }
}

#[test]
fn apt_refreshes_lists_and_keeps_debconf_quiet() {
    let sys = root();
    let installs = Cell::new(0);
    let runner = Recorder::new(move |c| {
        let failed = c.contains(&"install".to_string()) && {
            installs.set(installs.get() + 1);
            installs.get() == 1
        };
        done(i32::from(failed), "", "E: Unable to locate")
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    bootstrap_linux_dependencies(&ctx, &["Pillow", "refind", "font"], Some("apt-get")).unwrap();
    let calls = runner.calls();
    assert_eq!(
        calls[0],
        argv(&[
            "env",
            "DEBIAN_FRONTEND=noninteractive",
            "apt-get",
            "install",
            "-y",
            "python3-pil",
            "refind",
            "fonts-dejavu-core"
        ])
    );
    assert_eq!(calls[1][calls[1].len() - 2..], ["apt-get", "update"]);
    assert_eq!(calls[2], calls[0]);
}

#[test]
fn unpackaged_or_unknown_manager_fails_clearly() {
    let sys = root();
    let runner = Recorder::new(|_| Ok(Default::default()));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let error = bootstrap_linux_dependencies(&ctx, &["refind"], Some("zypper")).unwrap_err();
    assert!(error.message.contains("rodsbooks"), "{error}");
    let error = bootstrap_linux_dependencies(&ctx, &["efibootmgr"], None).unwrap_err();
    assert!(
        error.message.contains("no supported package manager"),
        "{error}"
    );
}

#[test]
fn every_manager_knows_every_dependency() {
    for manager in &LINUX_PACKAGE_MANAGERS {
        let mut names: Vec<&str> = manager.names.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["Pillow", "efibootmgr", "font", "lsblk", "refind"],
            "{}",
            manager.name
        );
    }
}

#[test]
fn findmnt_is_not_required() {
    let present = |n: &str| match n {
        "efibootmgr" => Some("/usr/bin/efibootmgr".to_string()),
        "lsblk" => Some("/usr/bin/lsblk".to_string()),
        _ => None,
    };
    assert!(missing_linux_dependencies(&present).is_empty());
    for manager in &LINUX_PACKAGE_MANAGERS {
        assert!(
            !manager.names.iter().any(|(n, _)| *n == "findmnt"),
            "{}",
            manager.name
        );
    }
}

#[test]
fn missing_dependencies_map_to_cachyos_packages() {
    let missing =
        missing_linux_dependencies(&|n| (n == "lsblk").then(|| "/usr/bin/lsblk".to_string()));
    assert_eq!(missing, ["efibootmgr"]);
    assert_eq!(
        package_manager("pacman").unwrap().package("efibootmgr"),
        Some("efibootmgr")
    );
}

// ---- RefindInstallTests ------------------------------------------------------------------------

fn efivars(state: Option<u8>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    if let Some(last) = state {
        std::fs::write(
            dir.path().join(format!("SecureBoot-{EFI_GLOBAL}")),
            [6, 0, 0, 0, last],
        )
        .unwrap();
    }
    dir
}

#[test]
fn refuses_with_secure_boot_on() {
    let vars = efivars(Some(1));
    let sys = root();
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let options = InstallRefindOptions {
        assume_yes: true,
        ..InstallRefindOptions::default()
    };
    let error = install_refind(&ctx, &options, vars.path()).unwrap_err();
    assert!(error.message.contains("Secure Boot"), "{error}");
}

#[test]
fn declined_or_non_interactive_does_nothing() {
    let vars = efivars(Some(0));
    let eof =
        |_: &str| -> std::io::Result<String> { Err(std::io::ErrorKind::UnexpectedEof.into()) };
    let no = |_: &str| -> std::io::Result<String> { Ok("n".into()) };
    for options in [
        InstallRefindOptions {
            ask: Some(&no),
            ..InstallRefindOptions::default()
        },
        InstallRefindOptions {
            interactive: false,
            ..InstallRefindOptions::default()
        },
        InstallRefindOptions {
            ask: Some(&eof),
            ..InstallRefindOptions::default()
        },
    ] {
        let sys = root();
        let runner = Recorder::new(|_| Ok(Default::default()));
        let http = FakeHttp::offline();
        let ctx = Ctx {
            sys: &sys,
            runner: &runner,
            http: &http,
        };
        let error = install_refind(&ctx, &options, vars.path()).unwrap_err();
        assert!(error.message.contains("--install-refind"), "{error}");
        assert!(runner.calls().is_empty());
    }
}

#[test]
fn installs_package_then_runs_refind_install() {
    let vars = efivars(None); // Secure Boot state unreadable
    let sys = root();
    sys.on_path.borrow_mut().insert("dnf".into());
    let runner = Recorder::new(|_| done(0, "", ""));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let yes = |_: &str| -> std::io::Result<String> { Ok("tak".into()) };
    install_refind(
        &ctx,
        &InstallRefindOptions {
            ask: Some(&yes),
            ..InstallRefindOptions::default()
        },
        vars.path(),
    )
    .unwrap();
    assert_eq!(
        runner.calls(),
        vec![
            argv(&["dnf", "install", "-y", "rEFInd"]),
            argv(&["refind-install"])
        ]
    );
}

#[test]
fn linux_install_says_the_secure_boot_state_could_not_be_read() {
    let vars = efivars(None);
    let sys = root();
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let options = InstallRefindOptions {
        interactive: false,
        ..InstallRefindOptions::default()
    };
    assert!(install_refind(&ctx, &options, vars.path()).is_err());
    assert!(
        sys.printed()
            .contains("could not read the Secure Boot state")
    );
}

#[test]
fn unreadable_efivars_fall_back_to_mokutil() {
    for (stdout, expected) in [
        ("SecureBoot enabled\n", Some(true)),
        ("SecureBoot disabled\n", Some(false)),
        ("EFI variables are not supported\n", None),
    ] {
        let vars = efivars(None);
        let sys = root();
        sys.on_path.borrow_mut().insert("mokutil".into());
        let runner = Recorder::new(move |_| done(0, stdout, ""));
        let http = FakeHttp::offline();
        let ctx = Ctx {
            sys: &sys,
            runner: &runner,
            http: &http,
        };
        assert_eq!(secure_boot_enabled(&ctx, vars.path()), expected, "{stdout}");
    }
}

#[test]
fn efivar_wins_over_mokutil() {
    let vars = efivars(Some(1));
    let sys = root();
    sys.on_path.borrow_mut().insert("mokutil".into());
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    assert_eq!(secure_boot_enabled(&ctx, vars.path()), Some(true));
}

#[test]
fn esp_root_is_two_levels_above_the_refind_dir_as_in_the_original() {
    // refind.parent.parent (build_and_deploy_theme.py:5484, 6085): right for <ESP>/EFI/refind ...
    assert_eq!(
        esp_root_of(Path::new("/boot/efi/EFI/refind")),
        Path::new("/boot/efi")
    );
    assert_eq!(esp_root_of(Path::new("/efi/EFI/refind")), Path::new("/efi"));
    // ... and one level too high when rEFInd sits directly in the ESP root (inherited behavior, pinned)
    assert_eq!(
        esp_root_of(Path::new("/boot/efi/refind")),
        Path::new("/boot")
    );
    assert_eq!(esp_root_of(Path::new("/efi/refind")), Path::new("/"));
}

#[test]
fn extra_tools_are_installed_from_packages_and_optional() {
    let installed = Rc::new(RefCell::new(HashSet::<String>::new()));
    let sys = root();
    let seen = installed.clone();
    *sys.file_hook.borrow_mut() = Some(Box::new(move |p| {
        let text = posix(p);
        (seen.borrow().contains("edk2-shell") && text.ends_with("x64/Shell_Full.efi"))
            || (seen.borrow().contains("memtest86+-efi") && text == "/boot/memtest86+/memtest.efi")
    }));
    let log = installed.clone();
    let runner = Recorder::new(move |c| {
        if c[..2] == ["pacman", "-S"] {
            log.borrow_mut().extend(c[4..].iter().cloned());
        }
        if c[..2] == ["pacman", "-Si"] {
            return done(0, &name_line(c), "");
        }
        done(0, "", "")
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let both = ["shell".to_string(), "memtest".to_string()];
    let planned = plan_extra_tools(&ctx, &both, Path::new("/boot"), Some("pacman"));
    assert_eq!(
        planned,
        vec![
            (
                "/usr/share/edk2-shell/x64/Shell_Full.efi".to_string(),
                "shellx64.efi".to_string()
            ),
            (
                "/boot/memtest86+/memtest.efi".to_string(),
                "memtest86.efi".to_string()
            ),
        ]
    );
    // no package on this distribution, or the install fails: skipped, never fatal
    installed.borrow_mut().clear();
    assert!(
        plan_extra_tools(&ctx, &["shell".to_string()], Path::new("/x"), Some("dnf")).is_empty()
    );
    let failing = Recorder::new(|_| done(1, "", "error"));
    let ctx = Ctx {
        sys: &sys,
        runner: &failing,
        http: &http,
    };
    assert!(
        plan_extra_tools(
            &ctx,
            &["memtest".to_string()],
            Path::new("/x"),
            Some("pacman")
        )
        .is_empty()
    );
}

#[test]
fn extra_tools_skip_a_package_that_is_only_provided() {
    // CachyOS: memtest86+-efi resolves to memtest86+ (BIOS only)
    let sys = root();
    let runner = Recorder::new(|_| done(0, "Name            : memtest86+\n", ""));
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let planned = plan_extra_tools(
        &ctx,
        &["memtest".to_string()],
        Path::new("/boot"),
        Some("pacman"),
    );
    assert!(planned.is_empty());
    assert!(!runner.calls().iter().any(|c| c[..2] == ["pacman", "-S"])); // the substitute is never installed
    // the EFI file is looked up in the Arch repository instead
    assert!(
        http.calls.borrow()[0].contains("memtest86%2B-efi"),
        "{:?}",
        http.calls.borrow()
    );
}

fn arch_http() -> FakeHttp {
    FakeHttp::new(|url| {
        if url.ends_with("/json/") {
            Ok(json!({"filename": "memtest86+-efi-7.20-2-any.pkg.tar.zst"})
                .to_string()
                .into_bytes())
        } else {
            Ok(b"data".to_vec())
        }
    })
}

#[test]
fn arch_efi_fallback_verifies_before_extracting() {
    let sys = root();
    let (member, destination) = (
        "boot/memtest86+/memtest86x64.efi",
        "/usr/share/ghoul-cyber/memtest86.efi",
    );
    let bad_signature = Rc::new(Cell::new(false));
    let flag = bad_signature.clone();
    let runner = Recorder::new(move |c| {
        let ok = !(c[0] == "pacman-key" && flag.get());
        done(i32::from(!ok), "", if ok { "" } else { "BAD signature" })
    });
    let http = arch_http();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    extract_from_arch(&ctx, "memtest86+-efi", member, destination).unwrap();
    assert_eq!(
        runner
            .calls()
            .iter()
            .map(|c| c[0].as_str())
            .collect::<Vec<_>>(),
        ["pacman-key", "bsdtar", "install"]
    );
    runner.calls.borrow_mut().clear();
    bad_signature.set(true);
    let error = extract_from_arch(&ctx, "memtest86+-efi", member, destination).unwrap_err();
    assert!(error.message.contains("signature"), "{error}");
    assert!(
        !runner
            .calls()
            .iter()
            .any(|c| c[0] == "bsdtar" || c[0] == "install")
    );
}

#[test]
fn arch_fallback_refuses_a_strange_file_name_and_reports_a_failed_lookup() {
    let sys = root();
    let runner = no_runner();
    let strange = FakeHttp::new(|_| {
        Ok(json!({"filename": "../evil.pkg.tar.zst"})
            .to_string()
            .into_bytes())
    });
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &strange,
    };
    let error = extract_from_arch(&ctx, "p", "m", "/d").unwrap_err();
    assert_eq!(
        error.message,
        "unexpected Arch package file name: '../evil.pkg.tar.zst'"
    );
    let offline = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &offline,
    };
    let error = extract_from_arch(&ctx, "p", "m", "/d").unwrap_err();
    assert!(
        error
            .message
            .starts_with("cannot look up p in the Arch repository: "),
        "{error}"
    );
}

// ---- FileTransaction / managed config / apply_deployment ---------------------------------------

#[test]
fn managed_block_is_last_idempotent_and_preserves_crlf_bom() {
    let original = b"\xef\xbb\xbftimeout 5\r\n";
    let once = crate::adapt::update_managed_config(original).unwrap();
    let twice = crate::adapt::update_managed_config(&once).unwrap();
    assert_eq!(once, twice);
    assert!(once.starts_with(b"\xef\xbb\xbf"));
    assert!(once.ends_with(
        b"# BEGIN ghoul-cyber managed theme\r\ninclude themes/ghoul-cyber/theme.conf\r\n# END ghoul-cyber managed theme\r\n"
    ));
}

#[test]
fn transaction_restores_replaced_file_and_removes_created_file() {
    let dir = tempfile::tempdir().unwrap();
    let (source, replaced, created) = (
        dir.path().join("source"),
        dir.path().join("replaced"),
        dir.path().join("created"),
    );
    std::fs::write(&source, b"new").unwrap();
    std::fs::write(&replaced, b"old").unwrap();
    let mut transaction = FileTransaction::new().unwrap();
    transaction
        .copy_file(source.clone(), replaced.clone(), None)
        .unwrap();
    transaction
        .copy_file(source, created.clone(), None)
        .unwrap();
    transaction.rollback().unwrap();
    assert_eq!(std::fs::read(&replaced).unwrap(), b"old");
    assert!(!created.exists());
}

/// A built theme as `build_theme` leaves it: every owned image, theme.conf and install-state.json
/// with the recorded hashes (the fixture of ElevatedChildTests._theme).
pub fn make_theme(root: &Path) -> PathBuf {
    let theme = root.join("theme");
    std::fs::create_dir_all(&theme).unwrap();
    let mut hashes = serde_json::Map::new();
    for (relative, _) in files::image_sizes(files::Geometry::default()) {
        let target = theme.join(&relative);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        let content = format!("png:{relative}").into_bytes();
        std::fs::write(&target, &content).unwrap();
        hashes.insert(relative, json!(sha256_bytes(&content)));
    }
    let conf = b"banner themes/ghoul-cyber/background.png\n";
    std::fs::write(theme.join("theme.conf"), conf).unwrap();
    hashes.insert("theme.conf".into(), json!(sha256_bytes(conf)));
    let state = json!({"format_version": 1, "resolution": "1920x1080",
                       "geometry": {"big": 768, "small": 240, "selection_scale": 1.125}, "sha256": hashes});
    std::fs::write(theme.join("install-state.json"), state.to_string()).unwrap();
    theme
}

struct Scene {
    _dir: tempfile::TempDir,
    theme: PathBuf,
    refind: PathBuf,
    targets: Vec<BootTarget>,
    mounts: Vec<PathBuf>,
}

fn scene() -> Scene {
    let dir = tempfile::tempdir().unwrap();
    let theme = make_theme(dir.path());
    let refind = dir.path().join("refind-esp").join("EFI").join("refind");
    std::fs::create_dir_all(&refind).unwrap();
    std::fs::write(refind.join("refind.conf"), "timeout 5\n").unwrap();
    std::fs::write(refind.join("refind_x64.efi"), b"MZ").unwrap();
    let rows = [
        (
            "win_dev",
            "os_win_dev",
            "/dev/a",
            "a",
            r"\EFI\Microsoft\Boot\bootmgfw.efi",
            "dev-esp",
        ),
        (
            "win_game",
            "os_win_game",
            "/dev/b",
            "b",
            r"\EFI\Microsoft\Boot\bootmgfw.efi",
            "game-esp",
        ),
        (
            "cachyos",
            "os_cachyos",
            "/dev/c",
            "c",
            r"\EFI\CachyOS\grubx64.efi",
            "cachy-esp",
        ),
    ];
    let mut targets = Vec::new();
    let mut mounts = Vec::new();
    for (role, icon, device, partuuid, loader, folder) in rows {
        let mount = dir.path().join(folder);
        let loader_file = loader
            .split('\\')
            .filter(|p| !p.is_empty())
            .fold(mount.clone(), |p, part| p.join(part));
        std::fs::create_dir_all(loader_file.parent().unwrap()).unwrap();
        std::fs::write(&loader_file, b"MZ").unwrap();
        targets.push(BootTarget {
            role: role.into(),
            source_icon: theme.join("icons").join(format!("{icon}.png")),
            device: device.into(),
            partuuid: partuuid.into(),
            loader_path: loader.into(),
            mount_point: Some(mount.clone()),
        });
        mounts.push(mount);
    }
    Scene {
        _dir: dir,
        theme,
        refind,
        targets,
        mounts,
    }
}

fn plan_of(scene: &Scene) -> DeploymentPlan {
    DeploymentPlan {
        theme_source: scene.theme.clone(),
        refind_dir: scene.refind.clone(),
        targets: scene.targets.clone(),
        invoking_uid: None,
        invoking_gid: None,
        tools: Vec::new(),
    }
}

fn apply(
    sys: &Fake,
    plan: &DeploymentPlan,
    runner: &dyn crate::sys::Runner,
) -> crate::sys::Result<()> {
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys,
        runner,
        http: &http,
    };
    apply_deployment(&ctx, plan, None, Path::new("/nonexistent-run"))
}

#[test]
fn apply_deployment_copies_theme_icons_and_activates_last() {
    let scene = scene();
    let sys = root();
    let runner = no_runner();
    let plan = plan_of(&scene);
    apply(&sys, &plan, &runner).unwrap();
    apply(&sys, &plan, &runner).unwrap();
    let icon = |name: &str| std::fs::read(scene.theme.join("icons").join(name)).unwrap();
    assert_eq!(
        std::fs::read(scene.mounts[0].join("EFI/Microsoft/Boot/bootmgfw.png")).unwrap(),
        icon("os_win_dev.png")
    );
    assert_eq!(
        std::fs::read(scene.mounts[1].join("EFI/Microsoft/Boot/bootmgfw.png")).unwrap(),
        icon("os_win_game.png")
    );
    let config = std::fs::read_to_string(scene.refind.join("refind.conf")).unwrap();
    assert_eq!(config.matches(files::MANAGED_BEGIN).count(), 1);
    assert!(config.trim_end().ends_with(MANAGED_END));
    assert!(
        scene
            .refind
            .join("themes/ghoul-cyber/background.png")
            .is_file()
    );
    let backups = std::fs::read_dir(&scene.refind)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("refind.conf.ghoul-cyber-")
        })
        .count();
    assert_eq!(backups, 1);
    // the deployed state records the assignments, sorted like json.dumps(sort_keys=True)
    let state = std::fs::read_to_string(scene.refind.join("themes/ghoul-cyber/install-state.json"))
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(parsed["assignments"]["win_dev"]["partuuid"], "a");
    assert_eq!(state, format!("{}\n", json_dumps(&parsed, 2, true)));
}

#[test]
fn a_missing_loader_stops_before_anything_is_written() {
    let scene = scene();
    std::fs::remove_file(scene.mounts[2].join("EFI/CachyOS/grubx64.efi")).unwrap();
    let error = apply(&root(), &plan_of(&scene), &no_runner()).unwrap_err();
    assert!(
        error.message.starts_with(
            "deployment failed during mounting cachyos: loader for cachyos does not exist: "
        ),
        "{error}"
    );
    assert!(!scene.refind.join("themes").exists());
    assert_eq!(
        std::fs::read_to_string(scene.refind.join("refind.conf")).unwrap(),
        "timeout 5\n"
    );
}

#[test]
fn a_failing_step_rolls_every_file_back() {
    let scene = scene();
    // the icon target is a directory: the copy fails after the theme was already written
    std::fs::create_dir(scene.mounts[0].join("EFI/Microsoft/Boot/bootmgfw.png")).unwrap();
    let error = apply(&root(), &plan_of(&scene), &no_runner()).unwrap_err();
    assert!(
        error.message.starts_with(
            "deployment failed during copying win_dev icon: deployment target is not a file: "
        ),
        "{error}"
    );
    assert!(
        !scene
            .refind
            .join("themes/ghoul-cyber/background.png")
            .exists()
    );
    assert_eq!(
        std::fs::read_to_string(scene.refind.join("refind.conf")).unwrap(),
        "timeout 5\n"
    );
}

#[test]
fn an_unknown_role_is_refused() {
    let scene = scene();
    let mut plan = plan_of(&scene);
    plan.targets[0].role = "root".into();
    let error = apply(&root(), &plan, &no_runner()).unwrap_err();
    assert_eq!(error.message, "deployment contains an unknown boot role");
}

#[test]
fn a_volume_that_is_not_mounted_is_mounted_and_unmounted_again() {
    let scene = scene();
    let base = tempfile::tempdir().unwrap();
    let mut plan = plan_of(&scene);
    plan.targets.truncate(1);
    let mount_point = plan.targets[0].mount_point.take().unwrap();
    let sys = root();
    let target_dir = base.path().join("a"); // the mount point derived from the PARTUUID
    let loader = mount_point.clone();
    let runner = Recorder::new(move |c| {
        if c[0] == "mount" {
            // the "mount" brings the volume's files to the mount point
            let expected = c.last().unwrap().clone();
            let from = loader.join("EFI");
            fn copy(from: &Path, to: &Path) {
                std::fs::create_dir_all(to).unwrap();
                for entry in std::fs::read_dir(from).unwrap().flatten() {
                    let dest = to.join(entry.file_name());
                    if entry.path().is_dir() {
                        copy(&entry.path(), &dest);
                    } else {
                        std::fs::copy(entry.path(), dest).unwrap();
                    }
                }
            }
            copy(&from, &Path::new(&expected).join("EFI"));
        }
        if c[0] == "umount" {
            // a real umount leaves the mount point empty again
            let point = PathBuf::from(c.last().unwrap());
            for entry in std::fs::read_dir(&point).unwrap().flatten() {
                std::fs::remove_dir_all(entry.path()).unwrap();
            }
        }
        done(0, "", "")
    });
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    apply_deployment(&ctx, &plan, None, base.path()).unwrap();
    let calls = runner.calls();
    assert_eq!(
        calls[0],
        vec![
            "mount".to_string(),
            "--".into(),
            "/dev/a".into(),
            target_dir.to_string_lossy().into_owned()
        ]
    );
    assert_eq!(
        calls[1],
        vec![
            "umount".to_string(),
            "--".into(),
            target_dir.to_string_lossy().into_owned()
        ]
    );
    assert!(sys.err.borrow().is_empty());
    assert!(!target_dir.exists()); // removed again after the unmount
}

#[test]
fn ensure_volume_mounted_refuses_unsafe_devices_and_other_systems() {
    let sys = root();
    let runner = no_runner();
    let http = FakeHttp::offline();
    let ctx = Ctx {
        sys: &sys,
        runner: &runner,
        http: &http,
    };
    let target = |device: &str| BootTarget {
        role: "win_dev".into(),
        source_icon: PathBuf::new(),
        device: device.into(),
        partuuid: "p".into(),
        loader_path: "\\x".into(),
        mount_point: None,
    };
    let error = ensure_volume_mounted(&ctx, &target("sda1"), Path::new("/run/x")).unwrap_err();
    assert_eq!(error.message, "unsafe block device: 'sda1'");
    *sys.platform.borrow_mut() = "Windows".into();
    let error = ensure_volume_mounted(&ctx, &target("/dev/sda1"), Path::new("/run/x")).unwrap_err();
    assert_eq!(
        error.message,
        "volume for win_dev is not mounted: /dev/sda1"
    );
}

#[test]
fn efi_paths_never_leave_the_volume() {
    let dir = tempfile::tempdir().unwrap();
    for bad in ["EFI\\x", "\\EFI\\..\\..\\x", "\\EFI\\\0x"] {
        assert!(efi_host_path(dir.path(), bad).is_err(), "{bad:?}");
    }
    assert_eq!(
        efi_host_path(dir.path(), "\\EFI\\Boot\\x.png").unwrap(),
        crate::util::resolve(dir.path())
            .join("EFI")
            .join("Boot")
            .join("x.png")
    );
    assert_eq!(
        efi_host_path(dir.path(), "\\x\\\0").unwrap_err().message,
        "unsafe EFI volume path: '\\\\x\\\\\\x00'"
    );
}

#[test]
fn an_unpaired_marker_in_refind_conf_stops_the_deployment_before_anything_is_written() {
    let scene = scene();
    let conf = scene.refind.join("refind.conf");
    let text = "timeout 5\n# BEGIN ghoul-cyber managed theme\nmy own line\nscanfor manual\n";
    std::fs::write(&conf, text).unwrap();
    let sys = root();
    let runner = no_runner();
    let error = apply(&sys, &plan_of(&scene), &runner).unwrap_err();
    assert_eq!(
        error.message,
        "refind.conf has an unpaired ghoul-cyber marker line (BEGIN without END, or the reverse); fix or remove the marker lines and run this again. Nothing was changed"
    );
    assert_eq!(std::fs::read_to_string(&conf).unwrap(), text);
    assert!(!scene.refind.join("themes/ghoul-cyber").exists());
}
