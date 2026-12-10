//! The control flow of `main` on fakes: no process is started, no partition is touched, nothing is
//! downloaded. The image build is replaced by a function that records what it was asked for.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

use deploy::linux::LinuxPaths;
use deploy::sys::{CommandOutput, Ctx, Downloader, Stamp, System};

use super::flow::BuildRequest;
use super::machine::Machine;

struct NoHttp;

impl Downloader for NoHttp {
    fn get(&self, url: &str, _timeout: u32, _limit: usize) -> io::Result<Vec<u8>> {
        panic!("a test must not download {url}");
    }
}

/// A machine that only answers questions; everything printed is kept.
struct Fake {
    platform: &'static str,
    uefi: bool,
    admin: bool,
    euid: Option<u32>,
    tools: Vec<&'static str>,
    out: RefCell<String>,
    err: RefCell<String>,
    subprocesses: RefCell<Vec<Vec<String>>>,
    vars: Vec<(&'static str, &'static str)>,
}

impl Fake {
    fn new(platform: &'static str) -> Fake {
        Fake {
            platform,
            uefi: false,
            admin: false,
            euid: if platform == "Windows" {
                None
            } else {
                Some(1000)
            },
            tools: Vec::new(),
            out: RefCell::default(),
            err: RefCell::default(),
            subprocesses: RefCell::default(),
            vars: Vec::new(),
        }
    }
}

impl System for Fake {
    fn platform(&self) -> String {
        self.platform.to_string()
    }
    fn euid(&self) -> Option<u32> {
        self.euid
    }
    fn uid_gid(&self) -> (Option<u32>, Option<u32>) {
        (self.euid, self.euid)
    }
    fn env(&self, name: &str) -> Option<String> {
        self.vars
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_string())
    }
    fn which(&self, name: &str) -> Option<String> {
        self.tools
            .contains(&name)
            .then(|| format!("/usr/bin/{name}"))
    }
    fn is_uefi(&self) -> bool {
        self.uefi
    }
    fn os_release_id(&self) -> String {
        String::new()
    }
    fn disk_free(&self, _path: &Path) -> io::Result<u64> {
        Ok(u64::MAX)
    }
    fn is_mount(&self, _path: &Path) -> bool {
        false
    }
    fn now(&self) -> Stamp {
        (2026, 12, 7, 12, 0, 0)
    }
    fn subprocess(&self, argv: &[String], _capture: bool) -> io::Result<CommandOutput> {
        self.subprocesses.borrow_mut().push(argv.to_vec());
        Ok(CommandOutput::ok(""))
    }
    fn input(&self, _prompt: &str) -> io::Result<String> {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
    fn out(&self, text: &str) {
        self.out.borrow_mut().push_str(text);
    }
    fn err(&self, text: &str) {
        self.err.borrow_mut().push_str(text);
    }
    fn windows_is_admin(&self) -> bool {
        self.admin
    }
}

/// What the fake build was asked for.
struct Seen {
    skin: Option<String>,
    resolution: String,
    output_dir: PathBuf,
    cpu: String,
}

/// Gives a closure the signature of `BuildFn`, whatever it captures.
fn higher_ranked<F>(f: F) -> F
where
    F: Fn(&BuildRequest, &mut dyn FnMut(u32, &str)) -> Result<PathBuf, String>,
{
    f
}

type Reply = Box<dyn Fn(&[String]) -> io::Result<CommandOutput>>;

/// What a build leaves for the native boot manager to pack: every owned file, a `theme.conf` with
/// one manual entry the way the builder writes it (its icon under `/EFI/refind`).
fn write_theme(dir: &Path) {
    for relative in deploy::files::owned_relative_paths() {
        let path = dir.join(&relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = if relative == "theme.conf" {
            "banner themes/ghoul-cyber/background.png\ntimeout 7\n\nmenuentry \"Mine\" {\n    \
             icon /EFI/refind/themes/ghoul-cyber/icons/os_win.png\n    loader \\EFI\\mine.efi\n}\n"
                .to_string()
        } else {
            format!("file:{relative}")
        };
        std::fs::write(path, text).unwrap();
    }
}

struct Rig {
    sys: Fake,
    dir: tempfile::TempDir,
    commands: RefCell<Vec<Vec<String>>>,
    builds: RefCell<Vec<Seen>>,
    reply: Reply,
    efi: Option<&'static [u8]>,
    /// The fake build leaves a theme folder (the owned files) in its output folder.
    theme: bool,
}

impl Rig {
    fn new(platform: &'static str) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        Rig {
            sys: Fake::new(platform),
            dir,
            commands: RefCell::default(),
            builds: RefCell::default(),
            reply: Box::new(|_| Err(io::Error::other("no such program"))),
            efi: None,
            theme: false,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        // the long form of the temp folder: a CI runner hands out an 8.3 name (RUNNER~1), and the
        // program prints resolved paths
        std::fs::canonicalize(self.dir.path())
            .map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string()))
            .unwrap_or_else(|_| self.dir.path().to_path_buf())
            .join(name)
    }

    /// A path of the rig as `&'static str` (a test leaks a few bytes, so it can sit in an argument list).
    fn leak(&self, name: &str) -> &'static str {
        Box::leak(
            self.path(name)
                .to_str()
                .unwrap()
                .to_string()
                .into_boxed_str(),
        )
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn run(&self, args: &[&str]) -> i32 {
        let words: Vec<String> = args.iter().map(ToString::to_string).collect();
        let runner = |argv: &[String]| -> io::Result<CommandOutput> {
            self.commands.borrow_mut().push(argv.to_vec());
            (self.reply)(argv)
        };
        let build = higher_ranked(|request, progress| {
            progress(1, "fake build");
            self.builds.borrow_mut().push(Seen {
                skin: request.skin.as_ref().map(|skin| skin.name.clone()),
                resolution: request.resolution.to_string(),
                output_dir: request.output_dir.clone(),
                cpu: request.hardware.cpu.clone(),
            });
            if self.theme {
                write_theme(&request.output_dir);
            }
            Ok(request.output_dir.clone())
        });
        let machine = Machine {
            ctx: Ctx {
                sys: &self.sys,
                runner: &runner,
                http: &NoHttp,
            },
            self_exe: PathBuf::from("/opt/ghoul/ghoul"),
            script_dir: self.dir.path().to_path_buf(),
            paths: LinuxPaths {
                boot_dir: self.path("boot"),
                efivars: self.path("efivars"),
                mount_base: self.path("mnt"),
                drm: self.path("drm"),
            },
            build: &build,
            efi: self.efi,
        };
        super::main_with(&machine, &words)
    }

    fn stdout(&self) -> String {
        self.sys.out.borrow().clone()
    }

    fn stderr(&self) -> String {
        self.sys.err.borrow().clone()
    }

    fn ran(&self, needle: &str) -> bool {
        self.commands
            .borrow()
            .iter()
            .any(|argv| argv.join(" ").contains(needle))
    }
}

const BUILD: &[&str] = &[
    "--no-config",
    "--resolution",
    "1920x1080",
    "--bluetooth",
    "off",
    "--cpu",
    "CPU X",
    "--output-dir",
];

fn with_out<'a>(base: &[&'a str], out: &'a str) -> Vec<&'a str> {
    base.iter().copied().chain([out]).collect()
}

#[test]
fn build_only_builds_and_never_deploys() {
    for platform in ["Linux", "Windows"] {
        let rig = Rig::new(platform);
        let out = rig.path("out");
        let out = out.to_str().unwrap();
        let mut args = with_out(BUILD, out);
        args.extend(["--build-only", "--install"]);
        assert_eq!(rig.run(&args), 0, "{platform}: {}", rig.stderr());
        let stdout = rig.stdout();
        assert!(stdout.starts_with("[1/5] fake build\n"), "{stdout}");
        assert!(
            stdout.ends_with(&format!("ghoul-cyber ready: {out}\n")),
            "{stdout}"
        );
        assert!(!rig.ran("RunAs") && !rig.ran("efibootmgr"), "{platform}");
        assert!(rig.sys.subprocesses.borrow().is_empty());
        let seen = rig.builds.borrow();
        assert_eq!(seen[0].resolution, "1920x1080");
        assert_eq!(seen[0].cpu, "CPU X");
        assert_eq!(seen[0].skin, None);
        assert!(seen[0].output_dir.ends_with("out"));
    }
}

#[test]
fn linux_deploys_unless_build_only() {
    // not UEFI: the deployment is reached and stops with its own message
    let rig = Rig::new("Linux");
    let out = rig.path("out");
    let args = with_out(BUILD, out.to_str().unwrap());
    assert_eq!(rig.run(&args), 2);
    assert!(rig.stdout().contains("[1/5] fake build"));
    assert!(!rig.stdout().contains("ghoul-cyber ready"));
    assert!(
        rig.stderr()
            .starts_with("ghoul-cyber: this PC was started in legacy BIOS (CSM) mode;"),
        "{}",
        rig.stderr()
    );
    // UEFI, tools missing, --dry-run: the option reaches the deployment
    let mut rig = Rig::new("Linux");
    rig.sys.uefi = true;
    let mut args = with_out(BUILD, rig.leak("out"));
    args.push("--dry-run");
    assert_eq!(rig.run(&args), 2);
    assert!(
        rig.stderr().starts_with(
            "ghoul-cyber: dry run: efibootmgr, lsblk would be installed first; nothing was changed."
        ),
        "{}",
        rig.stderr()
    );
    // with --build-only the same machine only builds
    let mut args = with_out(BUILD, rig.leak("out2"));
    args.push("--build-only");
    rig.sys.err.borrow_mut().clear();
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    assert!(rig.stdout().contains("ghoul-cyber ready:"));
}

#[test]
fn windows_installs_only_with_install() {
    let rig = Rig::new("Windows");
    let args = with_out(BUILD, rig.leak("out"));
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    assert!(!rig.ran("RunAs"), "no elevation without --install");
    assert!(!rig.stdout().contains("Restart the PC"));

    // --install without administrator rights asks Windows for them and starts this very program
    let mut rig = Rig::new("Windows");
    rig.reply = Box::new(|argv| {
        let text = argv.join(" ");
        if text.contains("RunAs") {
            Ok(CommandOutput::ok(""))
        } else {
            Err(io::Error::other("no such program"))
        }
    });
    let mut args = with_out(BUILD, rig.leak("out"));
    args.push("--install");
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    let commands = rig.commands.borrow();
    let elevation = commands
        .iter()
        .map(|argv| argv.join(" "))
        .find(|text| text.contains("RunAs"))
        .expect("the elevation script ran");
    assert!(elevation.contains("--_windows-install"), "{elevation}");
    assert!(elevation.contains("/opt/ghoul/ghoul"), "{elevation}");
    assert!(elevation.contains("--_log"), "{elevation}");
    drop(commands);
    assert!(
        rig.stdout()
            .contains("asking Windows for administrator rights")
    );
    assert!(rig.stdout().ends_with(&format!(
        "Restart the PC to see the new boot screen.\nghoul-cyber ready: {}\n",
        rig.path("out").display()
    )));

    // a dry run elevates too (the child reports) but says nothing about restarting
    let mut rig = Rig::new("Windows");
    rig.reply = Box::new(|_| Ok(CommandOutput::ok("")));
    let mut args = with_out(BUILD, rig.leak("out"));
    args.extend(["--install", "--dry-run"]);
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    assert!(rig.ran("--dry-run"));
    assert!(!rig.stdout().contains("Restart the PC"));
}

#[test]
fn remove_refind_is_for_windows() {
    let rig = Rig::new("Linux");
    assert_eq!(rig.run(&["--remove-refind"]), 2);
    assert_eq!(
        rig.stderr(),
        "ghoul-cyber: --remove-refind is for Windows; on Linux remove the refind package instead\n"
    );
    // on Windows without administrator rights it elevates this program with --_windows-remove
    let mut rig = Rig::new("Windows");
    rig.reply = Box::new(|_| Ok(CommandOutput::ok("")));
    assert_eq!(rig.run(&["--remove-refind"]), 0, "{}", rig.stderr());
    assert!(rig.ran("--_windows-remove"));
}

#[test]
fn child_modes_log_to_the_log_file_and_map_errors() {
    // a theme folder that is not there: a ThemeError, exit 2, the message in the log only
    let rig = Rig::new("Windows");
    let log = rig.path("child.log");
    let missing = rig.path("no-such-theme");
    let code = rig.run(&[
        "--_windows-install",
        missing.to_str().unwrap(),
        "--_log",
        log.to_str().unwrap(),
    ]);
    assert_eq!(code, 2);
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(
        text.starts_with("ghoul-cyber: invalid theme state: "),
        "{text}"
    );
    assert!(text.ends_with('\n'));
    assert_eq!((rig.stdout(), rig.stderr()), (String::new(), String::new()));

    // anything else: exit 1 with "unexpected error" in the log
    let mut rig = Rig::new("Windows");
    rig.sys.admin = true;
    rig.reply = Box::new(|_| panic!("boom"));
    let log = rig.path("child.log");
    let code = rig.run(&["--_windows-remove", "--_log", log.to_str().unwrap()]);
    assert_eq!(code, 1);
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(
        text.starts_with("ghoul-cyber: unexpected error: boom"),
        "{text}"
    );

    // no log file: the messages go to the console, as with `sys.stdout` in the original
    let rig = Rig::new("Windows");
    let missing = rig.path("no-such-theme");
    assert_eq!(
        rig.run(&["--_windows-install", missing.to_str().unwrap()]),
        2
    );
    assert!(
        rig.stdout()
            .starts_with("ghoul-cyber: invalid theme state: ")
    );
    assert_eq!(rig.stderr(), "");

    // without administrator rights the removal is a ThemeError of its own
    let rig = Rig::new("Windows");
    let log = rig.path("child.log");
    assert_eq!(
        rig.run(&["--_windows-remove", "--_log", log.to_str().unwrap()]),
        2
    );
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "ghoul-cyber: changing the EFI partition needs administrator rights
"
    );

    // a log that cannot be opened (a folder): exit 2 and nothing is run
    let rig = Rig::new("Windows");
    let folder = rig.path("folder");
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(
        rig.run(&["--_windows-remove", "--_log", folder.to_str().unwrap()]),
        2
    );
    assert!(rig.commands.borrow().is_empty());
}

fn skin_folder(rig: &Rig) {
    rig.write("themes/mine/theme.json", r##"{"accent": "#00FF99"}"##);
    rig.write("themes/mine/art.png", "x");
}

#[test]
fn theme_comes_from_the_config_unless_given_on_the_command_line() {
    let rig = Rig::new("Linux");
    skin_folder(&rig);
    let config = rig.write(
        "cfg.json",
        r#"{"version": 1, "theme": "mine", "layout": {"resolution": "1920x1080"}}"#,
    );
    let config = config.to_str().unwrap();
    let out = rig.path("out");
    let common = [
        "--build-only",
        "--bluetooth",
        "off",
        "--output-dir",
        out.to_str().unwrap(),
    ];
    // from the configuration
    let mut args = vec!["--config", config];
    args.extend(common);
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    assert_eq!(rig.builds.borrow()[0].skin.as_deref(), Some("mine"));
    assert!(
        rig.stdout()
            .starts_with(&format!("using customisation: {config}\n"))
    );
    // given on the command line: the configuration does not win (`--theme` and `--theme=x` alike)
    for given in [
        ["--theme", "ghoul-cyber"].as_slice(),
        ["--theme=ghoul-cyber"].as_slice(),
    ] {
        let mut args = vec!["--config", config];
        args.extend(common);
        args.extend(given);
        assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
        assert_eq!(rig.builds.borrow().last().unwrap().skin, None);
    }
    // an unknown theme from the configuration is a ThemeError
    let bad = rig.write("bad.json", r#"{"version": 1, "theme": "nope"}"#);
    let mut args = vec![
        "--config",
        bad.to_str().unwrap(),
        "--resolution",
        "1920x1080",
    ];
    args.extend(common);
    assert_eq!(rig.run(&args), 2);
    assert!(
        rig.stderr()
            .contains("ghoul-cyber: unknown theme 'nope'; available: ghoul-cyber, mine")
    );
}

#[test]
fn default_config_sits_next_to_the_program_and_no_config_ignores_it() {
    let rig = Rig::new("Linux");
    rig.write(
        "boot-config.json",
        r#"{"version": 1, "layout": {"resolution": "2560x1440"}}"#,
    );
    let out = rig.path("out");
    let out = out.to_str().unwrap();
    assert_eq!(
        rig.run(&["--build-only", "--bluetooth", "off", "--output-dir", out]),
        0
    );
    assert!(rig.stdout().starts_with("using customisation: "));
    assert_eq!(rig.builds.borrow()[0].resolution, "2560x1440");
    let rig2 = Rig::new("Linux");
    rig2.write("boot-config.json", r#"{"version": 1}"#);
    let args = [
        "--build-only",
        "--no-config",
        "--resolution",
        "1920x1080",
        "--bluetooth",
        "off",
        "--output-dir",
        out,
    ];
    assert_eq!(rig2.run(&args), 0);
    assert!(!rig2.stdout().contains("using customisation"));
}

#[test]
fn list_themes_and_usage_errors() {
    let rig = Rig::new("Linux");
    skin_folder(&rig);
    std::fs::create_dir_all(rig.path("themes/not-a-skin")).unwrap();
    assert_eq!(rig.run(&["--list-themes"]), 0);
    assert_eq!(rig.stdout(), "ghoul-cyber\nmine\n");
    let rig = Rig::new("Linux");
    assert_eq!(rig.run(&["--bogus"]), 2);
    assert!(
        rig.stderr()
            .ends_with("build_and_deploy_theme.py: error: unrecognized arguments: --bogus\n")
    );
    assert_eq!(rig.run(&["--help"]), 0);
    assert!(rig.stdout().starts_with("usage: build_and_deploy_theme.py"));
}

#[test]
fn explicit_font_is_validated_before_anything_else_is_printed() {
    let rig = Rig::new("Linux");
    let out = rig.path("out");
    let mut args = with_out(BUILD, out.to_str().unwrap());
    args.extend(["--font", "dir//nope.ttf"]);
    assert_eq!(rig.run(&args), 2);
    let expected = if cfg!(windows) {
        r"dir\nope.ttf"
    } else {
        "dir/nope.ttf"
    };
    assert_eq!(
        rig.stderr(),
        format!("ghoul-cyber: --font {expected}: no such file\n")
    );
    assert_eq!(rig.stdout(), "");
    assert!(rig.builds.borrow().is_empty());
    // a file that is not a font
    let rig = Rig::new("Linux");
    let junk = rig.write("junk.ttf", "this is not a font");
    let mut args = with_out(BUILD, rig.leak("out"));
    args.extend(["--font", junk.to_str().unwrap()]);
    assert_eq!(rig.run(&args), 2);
    assert!(
        rig.stderr()
            .contains("not a readable TrueType/OpenType font ("),
        "{}",
        rig.stderr()
    );
    // --check-config does not need a font
    let rig = Rig::new("Linux");
    let args = [
        "--check-config",
        "--no-config",
        "--resolution",
        "1920x1080",
        "--bluetooth",
        "off",
        "--font",
        "nope.ttf",
    ];
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    assert!(rig.stdout().ends_with("configuration OK\n"));
}

#[test]
fn the_screen_is_detected_when_nothing_names_a_resolution() {
    let rig = Rig::new("Linux");
    rig.write("drm/card0-eDP-1/status", "connected\n");
    rig.write("drm/card0-eDP-1/modes", "1920x1080\n1280x720\n");
    assert_eq!(
        rig.run(&["--check-config", "--no-config", "--bluetooth", "off"]),
        0,
        "{}",
        rig.stderr()
    );
    assert!(rig.stdout().starts_with(
        "screen: 1920x1080 (detected; use --resolution to change it)\ntheme: ghoul-cyber   resolution: 1920x1080"
    ));
    // no screen: the option default, said so
    let rig = Rig::new("Linux");
    assert_eq!(
        rig.run(&["--check-config", "--no-config", "--bluetooth", "off"]),
        0
    );
    assert!(rig.stdout().starts_with(
        "screen: could not detect the screen, using 3840x2160 (choose another with --resolution or layout.resolution in the configuration)\n"
    ));
    // a configured resolution is not detected and not announced
    let rig = Rig::new("Linux");
    rig.write("drm/card0-eDP-1/status", "connected\n");
    rig.write("drm/card0-eDP-1/modes", "1920x1080\n");
    let config = rig.write(
        "c.json",
        r#"{"version": 1, "layout": {"resolution": "2560x1440"}}"#,
    );
    let args = [
        "--check-config",
        "--config",
        config.to_str().unwrap(),
        "--bluetooth",
        "off",
    ];
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    assert!(!rig.stdout().contains("screen:"));
    assert!(rig.stdout().contains("resolution: 2560x1440"));
}

#[test]
fn apply_plan_child_reads_the_plan_and_reports_os_errors() {
    let rig = Rig::new("Linux");
    // the font is not needed for a plan, and a missing plan is an OSError
    assert_eq!(
        rig.run(&["--_apply-plan", "no-such-plan.json", "--font", "nope.ttf"]),
        2
    );
    assert_eq!(
        rig.stderr(),
        "ghoul-cyber: [Errno 2] No such file or directory: 'no-such-plan.json'\n"
    );
    // a plan that is not valid: the deployment is refused, nothing is applied
    let rig = Rig::new("Linux");
    let plan = rig.write("plan.json", "{}");
    assert_eq!(rig.run(&["--_apply-plan", plan.to_str().unwrap()]), 2);
    assert!(
        rig.stderr().starts_with("ghoul-cyber: "),
        "{}",
        rig.stderr()
    );
    assert!(!rig.stdout().contains("deployment completed"));
}

/// A small but complete theme folder: every owned image as a solid RGBA PNG of the size
/// `install-state.json` announces, `theme.conf` and the state with the recorded hashes.
fn small_theme(root: &Path) -> PathBuf {
    use deploy::files::{Geometry, image_sizes};
    let geometry = Geometry {
        big: 64,
        small: 32,
        selection_scale: 1.125,
    };
    let theme = root.join("theme");
    let mut hashes = serde_json::Map::new();
    for (relative, (width, height)) in image_sizes(geometry) {
        let (width, height) = if relative == "background.png" {
            (640, 360)
        } else {
            (width as u32, height as u32)
        };
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![9u8; (width * height) as usize * 4])
            .unwrap();
        drop(writer);
        let target = theme.join(&relative);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, &bytes).unwrap();
        hashes.insert(relative, deploy::util::sha256_bytes(&bytes).into());
    }
    let conf = b"banner themes/ghoul-cyber/background.png\n";
    std::fs::write(theme.join("theme.conf"), conf).unwrap();
    hashes.insert("theme.conf".into(), deploy::util::sha256_bytes(conf).into());
    let state = serde_json::json!({
        "format_version": 1,
        "resolution": "640x360",
        "geometry": {"big": 64, "small": 32, "selection_scale": 1.125},
        "sha256": hashes,
    });
    std::fs::write(theme.join("install-state.json"), state.to_string()).unwrap();
    theme
}

#[test]
fn apply_plan_child_copies_the_theme_and_reports_completion() {
    use deploy::adapt::{BootTarget, DeploymentPlan, plan_to_json};
    let mut rig = Rig::new("Linux");
    rig.sys.euid = Some(0);
    let theme = small_theme(rig.dir.path());
    let refind = rig.path("esp/EFI/refind");
    rig.write("esp/EFI/refind/refind.conf", "timeout 5\n");
    rig.write("esp/EFI/refind/refind_x64.efi", "MZ");
    let mount = rig.path("cachy");
    rig.write("cachy/EFI/CachyOS/grubx64.efi", "MZ");
    let plan = DeploymentPlan {
        theme_source: theme.clone(),
        refind_dir: refind.clone(),
        targets: vec![BootTarget {
            role: "cachyos".into(),
            source_icon: theme.join("icons/os_cachyos.png"),
            device: "/dev/c".into(),
            partuuid: "c-uuid".into(),
            loader_path: r"\EFI\CachyOS\grubx64.efi".into(),
            mount_point: Some(mount.clone()),
        }],
        invoking_uid: None,
        invoking_gid: None,
        tools: Vec::new(),
    };
    let plan_file = rig.write("plan.json", &plan_to_json(&plan).unwrap());
    assert_eq!(
        rig.run(&["--_apply-plan", plan_file.to_str().unwrap()]),
        0,
        "{}",
        rig.stderr()
    );
    assert_eq!(rig.stdout(), "ghoul-cyber deployment completed\n");
    assert_eq!(rig.stderr(), "");
    // the theme is in rEFInd's folder, the icon next to the loader, the config includes the theme
    let installed = refind.join("themes/ghoul-cyber");
    assert!(installed.join("background.png").is_file());
    assert_eq!(
        std::fs::read(installed.join("icons/os_cachyos.png")).unwrap(),
        std::fs::read(theme.join("icons/os_cachyos.png")).unwrap()
    );
    assert!(mount.join("EFI/CachyOS/grubx64.png").is_file());
    let config = std::fs::read_to_string(refind.join("refind.conf")).unwrap();
    assert!(config.starts_with("timeout 5\n"), "{config}");
    assert!(
        config.contains("include themes/ghoul-cyber/theme.conf"),
        "{config}"
    );
    // everything was in place: no mount, umount or other command was needed
    assert!(
        rig.commands.borrow().is_empty(),
        "{:?}",
        rig.commands.borrow()
    );
}

#[test]
fn ghoul_lang_decides_the_prompt_language_before_the_locale_variables() {
    use deploy::sys::SystemExt;
    let with = |vars: &[(&'static str, &'static str)]| {
        let mut fake = Fake::new("Linux");
        fake.vars = vars.to_vec();
        fake.polish()
    };
    assert!(with(&[("GHOUL_LANG", "pl")]));
    assert!(with(&[("GHOUL_LANG", "PL"), ("LANG", "en_US.UTF-8")]));
    assert!(!with(&[("GHOUL_LANG", "en"), ("LANG", "pl_PL.UTF-8")]));
    // another value is ignored: the first locale variable that is set decides
    assert!(with(&[("GHOUL_LANG", "de"), ("LC_ALL", "pl_PL")]));
    assert!(!with(&[("LC_ALL", "en_GB"), ("LANG", "pl_PL")]));
    assert!(with(&[("LC_MESSAGES", "PL"), ("LANGUAGE", "en")]));
    assert!(!with(&[]));
}

#[test]
fn sudo_asks_graphically_only_when_a_launcher_provides_a_prompt() {
    use deploy::sys::SystemExt;
    let mut fake = Fake::new("Linux");
    assert_eq!(fake.sudo_prefix(), ["sudo"]);
    fake.vars = vec![("SUDO_ASKPASS", "")];
    assert_eq!(fake.sudo_prefix(), ["sudo"]);
    fake.vars = vec![("SUDO_ASKPASS", "/usr/lib/ssh/x11-ssh-askpass")];
    assert_eq!(fake.sudo_prefix(), ["sudo", "-A"]);
}

// ---- the native boot manager (--boot-manager, "boot_manager") -----------------------------------

const IMAGE: &[u8] = b"MZ-native-boot-manager";
const HELP_SENTENCE: &str = "boot manager to install: refind (default) or native (this project's own, experimental: not tested on real hardware or with Secure Boot)";

fn build_only(rig: &Rig, extra: &[&str]) -> i32 {
    let out = rig.path("out");
    let mut args = with_out(BUILD, out.to_str().unwrap());
    args.push("--build-only");
    args.extend(extra);
    rig.run(&args)
}

/// Like `build_only`, but the configuration named in `extra` is read (`BUILD` says `--no-config`).
fn build_with_config(rig: &Rig, extra: &[&str]) -> i32 {
    let out = rig.path("out");
    let mut args = vec![
        "--build-only",
        "--bluetooth",
        "off",
        "--resolution",
        "1920x1080",
        "--cpu",
        "CPU X",
        "--output-dir",
        out.to_str().unwrap(),
    ];
    args.extend(extra);
    rig.run(&args)
}

#[test]
fn the_flag_is_in_the_help_and_takes_two_names() {
    let rig = Rig::new("Linux");
    assert_eq!(rig.run(&["--help"]), 0);
    let help = rig
        .stdout()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(help.contains("--boot-manager {refind,native} "), "{help}");
    assert!(help.contains(HELP_SENTENCE), "{help}");
    let rig = Rig::new("Linux");
    assert_eq!(rig.run(&["--boot-manager", "grub"]), 2);
    assert!(
        rig.stderr().ends_with(
            "build_and_deploy_theme.py: error: argument --boot-manager: invalid choice: 'grub' (choose from refind, native)\n"
        ),
        "{}",
        rig.stderr()
    );
}

#[test]
fn refind_is_the_default_and_builds_no_esp_folder() {
    let mut rig = Rig::new("Linux");
    rig.efi = Some(IMAGE);
    rig.theme = true;
    assert_eq!(build_only(&rig, &[]), 0, "{}", rig.stderr());
    assert_eq!(
        build_only(&rig, &["--boot-manager", "refind"]),
        0,
        "{}",
        rig.stderr()
    );
    assert!(!rig.path("out/esp").exists());
}

#[test]
fn build_only_native_writes_everything_the_esp_folder_needs() {
    let mut rig = Rig::new("Linux");
    rig.efi = Some(IMAGE);
    rig.theme = true;
    assert_eq!(
        build_only(&rig, &["--boot-manager", "native"]),
        0,
        "{}",
        rig.stderr()
    );
    let ghoul = rig.path("out/esp/EFI/ghoul");
    assert_eq!(std::fs::read(ghoul.join("ghoulx64.efi")).unwrap(), IMAGE);
    let conf = std::fs::read_to_string(ghoul.join("theme.conf")).unwrap();
    assert!(
        conf.contains("    icon /EFI/ghoul/themes/ghoul-cyber/icons/os_win.png\n"),
        "{conf}"
    );
    assert!(!conf.contains("/EFI/refind"), "{conf}");
    assert!(ghoul.join("themes/ghoul-cyber/background.png").is_file());
    assert!(
        ghoul
            .join("themes/ghoul-cyber/install-state.json")
            .is_file()
    );
    // the theme folder itself is the one every mode makes, and nothing was deployed
    assert!(rig.path("out/theme.conf").is_file());
    assert!(rig.sys.subprocesses.borrow().is_empty());
    assert!(!rig.ran("efibootmgr") && !rig.ran("RunAs") && !rig.ran("bcdedit"));
    assert!(rig.stdout().ends_with(&format!(
        "ghoul-cyber ready: {}\n",
        rig.path("out").display()
    )));
}

#[test]
fn native_without_an_image_is_refused_before_the_build() {
    let rig = Rig::new("Linux");
    assert_eq!(build_only(&rig, &["--boot-manager", "native"]), 2);
    assert_eq!(
        rig.stderr(),
        format!("ghoul-cyber: {}\n", deploy::native::NO_IMAGE)
    );
    assert!(rig.builds.borrow().is_empty(), "nothing was built");
    assert!(!rig.stdout().contains("[1/5]"));
}

#[test]
fn the_config_key_chooses_and_the_command_line_wins() {
    let mut rig = Rig::new("Linux");
    rig.efi = Some(IMAGE);
    rig.theme = true;
    let native = rig.write("native.json", r#"{"version": 1, "boot_manager": "native"}"#);
    let native = native.to_str().unwrap();
    assert_eq!(
        build_with_config(&rig, &["--config", native]),
        0,
        "{}",
        rig.stderr()
    );
    assert!(rig.path("out/esp/EFI/ghoul/ghoulx64.efi").is_file());
    assert_eq!(
        rig.stderr(),
        "",
        "the key is known: no 'unknown option' warning"
    );
    std::fs::remove_dir_all(rig.path("out")).unwrap();
    assert_eq!(
        build_with_config(&rig, &["--config", native, "--boot-manager", "refind"]),
        0,
        "{}",
        rig.stderr()
    );
    assert!(
        !rig.path("out/esp").exists(),
        "--boot-manager refind beats the configuration"
    );
    // and the other way round
    let refind = rig.write("refind.json", r#"{"version": 1, "boot_manager": "refind"}"#);
    assert_eq!(
        build_with_config(
            &rig,
            &[
                "--config",
                refind.to_str().unwrap(),
                "--boot-manager",
                "native"
            ]
        ),
        0,
        "{}",
        rig.stderr()
    );
    assert!(rig.path("out/esp/EFI/ghoul/ghoulx64.efi").is_file());
}

#[test]
fn a_bad_config_value_is_an_error_like_the_other_options() {
    let rig = Rig::new("Linux");
    for value in [r#""grub""#, "true", "1", "null", r#""Native""#] {
        let config = rig.write(
            "bad.json",
            &format!(r#"{{"version": 1, "boot_manager": {value}}}"#),
        );
        let code = rig.run(&["--check-config", "--config", config.to_str().unwrap()]);
        assert_eq!(code, 2, "{value}");
    }
    let err = rig.stderr();
    assert!(err.contains("invalid configuration "), "{err}");
    assert!(
        err.contains("\n  - boot_manager: must be one of refind, native"),
        "{err}"
    );
    // a good value passes the check and changes nothing in its output
    let rig = Rig::new("Linux");
    let plain = rig.write("plain.json", r#"{"version": 1}"#);
    assert_eq!(
        rig.run(&["--check-config", "--config", plain.to_str().unwrap()]),
        0
    );
    let without = rig.stdout().replace(plain.to_str().unwrap(), "CONFIG");
    let rig = Rig::new("Linux");
    let good = rig.write("good.json", r#"{"version": 1, "boot_manager": "native"}"#);
    assert_eq!(
        rig.run(&["--check-config", "--config", good.to_str().unwrap()]),
        0
    );
    assert_eq!(rig.stderr(), "");
    assert_eq!(
        rig.stdout().replace(good.to_str().unwrap(), "CONFIG"),
        without
    );
}

#[test]
fn windows_install_asks_uac_to_start_the_child_with_the_flag() {
    let mut rig = Rig::new("Windows");
    rig.efi = Some(IMAGE);
    rig.reply = Box::new(|argv| {
        if argv.join(" ").contains("RunAs") {
            Ok(CommandOutput::ok(""))
        } else {
            Err(io::Error::other("no such program"))
        }
    });
    let out = rig.path("out");
    let mut args = with_out(BUILD, out.to_str().unwrap());
    args.extend(["--install", "--boot-manager", "native"]);
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    let commands = rig.commands.borrow();
    let elevation = commands
        .iter()
        .map(|argv| argv.join(" "))
        .find(|text| text.contains("RunAs"))
        .expect("the elevation script ran");
    assert!(elevation.contains("--_windows-install"), "{elevation}");
    assert!(elevation.contains("--boot-manager native"), "{elevation}");
    // the default does not pass it on
    drop(commands);
    let rig = Rig::new("Windows");
    let args = with_out(BUILD, rig.leak("out"));
    let mut args = args;
    args.push("--install");
    let _ = rig.run(&args);
    assert!(
        !rig.commands
            .borrow()
            .iter()
            .any(|argv| argv.join(" ").contains("--boot-manager"))
    );
}

#[test]
fn apply_plan_child_installs_the_native_boot_manager() {
    use deploy::native::{NativeEntry, NativePlan, plan_to_json};
    let mut rig = Rig::new("Linux");
    rig.sys.euid = Some(0);
    rig.efi = Some(IMAGE);
    rig.reply = Box::new(|argv| match argv.get(1).map(String::as_str) {
        Some("-v") => Ok(CommandOutput::ok("BootOrder: 0001\n")),
        _ => Ok(CommandOutput::ok("created\n")),
    });
    let theme = small_theme(rig.dir.path());
    let esp = rig.path("esp");
    std::fs::create_dir_all(esp.join("EFI")).unwrap();
    let plan = NativePlan {
        theme_source: theme,
        esp_root: esp.clone(),
        esp_device: "/dev/nvme0n1p1".into(),
        esp_partuuid: "77777777-7777-7777-7777-777777777777".into(),
        entries: vec![NativeEntry {
            label: "CachyOS".into(),
            role: "cachyos".into(),
            partuuid: "77777777-7777-7777-7777-777777777777".into(),
            loader_path: r"\EFI\CachyOS\grubx64.efi".into(),
        }],
    };
    let file = rig.write("plan.json", &plan_to_json(&plan));
    let args = [
        "--_apply-plan",
        file.to_str().unwrap(),
        "--boot-manager",
        "native",
    ];
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
    assert_eq!(rig.stdout(), "ghoul-cyber deployment completed\n");
    assert_eq!(
        std::fs::read(esp.join("EFI/ghoul/ghoulx64.efi")).unwrap(),
        IMAGE
    );
    let conf = std::fs::read_to_string(esp.join("EFI/ghoul/theme.conf")).unwrap();
    assert!(conf.contains("menuentry \"CachyOS\" {"), "{conf}");
    assert!(
        rig.ran("efibootmgr --create --disk /dev/nvme0n1 --part 1 --label Ghoul Cyber --loader")
    );
    // the plan says what it is: without the flag the same file is still a native plan, and this
    // build has no image to install (the rEFInd parser is never tried on it)
    let rig = Rig::new("Linux");
    let file = rig.write("plan.json", &plan_to_json(&plan));
    assert_eq!(rig.run(&["--_apply-plan", file.to_str().unwrap()]), 2);
    assert!(
        rig.stderr().contains("native boot manager image"),
        "{}",
        rig.stderr()
    );
}

/// A rig of the root child with a complete native plan (as JSON; the ESP is `esp`).
fn native_plan_rig() -> (Rig, serde_json::Value, PathBuf) {
    use deploy::native::{NativeEntry, NativePlan, plan_to_json};
    let mut rig = Rig::new("Linux");
    rig.sys.euid = Some(0);
    rig.efi = Some(IMAGE);
    rig.reply = Box::new(|argv| match argv.get(1).map(String::as_str) {
        Some("-v") => Ok(CommandOutput::ok("BootOrder: 0001\n")),
        _ => Ok(CommandOutput::ok("created\n")),
    });
    let theme = small_theme(rig.dir.path());
    let esp = rig.path("esp");
    std::fs::create_dir_all(esp.join("EFI")).unwrap();
    let plan = NativePlan {
        theme_source: theme,
        esp_root: esp.clone(),
        esp_device: "/dev/nvme0n1p1".into(),
        esp_partuuid: "77777777-7777-7777-7777-777777777777".into(),
        entries: vec![NativeEntry {
            label: "CachyOS".into(),
            role: "cachyos".into(),
            partuuid: "77777777-7777-7777-7777-777777777777".into(),
            loader_path: r"\EFI\CachyOS\grubx64.efi".into(),
        }],
    };
    (
        rig,
        serde_json::from_str(&plan_to_json(&plan)).unwrap(),
        esp,
    )
}

#[test]
fn the_native_plan_is_parsed_as_native_whatever_the_child_config_says() {
    let (rig, plan, esp) = native_plan_rig();
    // the configuration the root child finds next to the program asks for rEFInd
    rig.write("boot-config.json", r#"{"boot_manager": "refind"}"#);
    let file = rig.write("plan.json", &plan.to_string());
    assert_eq!(
        rig.run(&["--_apply-plan", file.to_str().unwrap()]),
        0,
        "{}",
        rig.stderr()
    );
    assert!(esp.join("EFI/ghoul/ghoulx64.efi").is_file());
}

#[test]
fn the_refind_plan_is_parsed_as_refind_whatever_the_child_config_says() {
    use deploy::adapt::{BootTarget, DeploymentPlan, plan_to_json};
    let mut rig = Rig::new("Linux");
    rig.sys.euid = Some(0);
    rig.efi = Some(IMAGE);
    let theme = small_theme(rig.dir.path());
    let refind = rig.path("esp/EFI/refind");
    rig.write("esp/EFI/refind/refind.conf", "timeout 5\n");
    rig.write("esp/EFI/refind/refind_x64.efi", "MZ");
    let plan = DeploymentPlan {
        theme_source: theme,
        refind_dir: refind.clone(),
        targets: Vec::<BootTarget>::new(),
        invoking_uid: None,
        invoking_gid: None,
        tools: Vec::new(),
    };
    // the configuration the root child finds next to the program asks for the native manager
    rig.write("boot-config.json", r#"{"boot_manager": "native"}"#);
    let file = rig.write("plan.json", &plan_to_json(&plan).unwrap());
    assert_eq!(
        rig.run(&["--_apply-plan", file.to_str().unwrap()]),
        0,
        "{}",
        rig.stderr()
    );
    assert!(refind.join("themes/ghoul-cyber/background.png").is_file());
    assert!(!rig.path("esp/EFI/ghoul").exists());
}

#[test]
fn a_plan_that_fits_neither_parser_or_leaves_its_paths_is_refused() {
    let (rig, plan, esp) = native_plan_rig();
    let outside = rig.path("outside");
    std::fs::create_dir_all(outside.join("EFI")).unwrap();
    let escaping = format!("{}/../outside", esp.to_string_lossy());
    let cases = [
        ("boot_manager", serde_json::json!("grub")),
        ("boot_manager", serde_json::json!(7)),
        ("esp_root", serde_json::json!(escaping)),
    ];
    for (key, value) in cases {
        let mut edited = plan.clone();
        edited[key] = value;
        let file = rig.write("plan.json", &edited.to_string());
        assert_eq!(rig.run(&["--_apply-plan", file.to_str().unwrap()]), 2);
        assert!(
            rig.stderr().contains("invalid privileged deployment plan"),
            "{key}: {}",
            rig.stderr()
        );
    }
    assert!(!outside.join("EFI/ghoul").exists());
    assert!(!esp.join("EFI/ghoul").exists());
    // no discriminator and no rEFInd fields: it fits neither
    let mut bare = plan.clone();
    bare.as_object_mut().unwrap().remove("boot_manager");
    let file = rig.write("plan.json", &bare.to_string());
    assert_eq!(rig.run(&["--_apply-plan", file.to_str().unwrap()]), 2);
    assert!(!esp.join("EFI/ghoul").exists());
}

#[test]
fn the_native_plan_does_not_write_through_a_link_on_the_esp() {
    let (rig, plan, esp) = native_plan_rig();
    let elsewhere = rig.path("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    #[cfg(windows)]
    let linked =
        std::os::windows::fs::symlink_dir(&elsewhere, esp.join("EFI/ghoul")).or_else(|_| {
            // a junction needs no privilege
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(esp.join("EFI").join("ghoul"))
                .arg(&elsewhere)
                .output()?;
            if made.status.success() {
                Ok(())
            } else {
                Err(io::Error::other("no junction"))
            }
        });
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&elsewhere, esp.join("EFI/ghoul"));
    if linked.is_err() {
        return; // symlinks are not available on this system
    }
    let file = rig.write("plan.json", &plan.to_string());
    assert_eq!(rig.run(&["--_apply-plan", file.to_str().unwrap()]), 2);
    assert!(
        rig.stderr()
            .contains("is a link, refusing to write through it"),
        "{}",
        rig.stderr()
    );
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn an_argument_that_is_not_utf8_is_refused_instead_of_rewritten() {
    use std::ffi::OsString;
    let fine: Vec<OsString> = vec!["--output-dir".into(), "caf\u{e9}".into()];
    assert_eq!(
        super::utf8_words(&fine).unwrap(),
        ["--output-dir", "caf\u{e9}"]
    );
    #[cfg(unix)]
    let broken = {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(b"caf\xe9".to_vec())
    };
    #[cfg(windows)]
    let broken = {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[0x63, 0xD800, 0x66])
    };
    let words = vec!["--output-dir".into(), broken];
    let message = super::utf8_words(&words).unwrap_err();
    assert!(
        message.starts_with("ghoul-cyber: argument 2 is not valid UTF-8"),
        "{message}"
    );
}

const SAME_FOLDER: &str = "ghoul-cyber: --output-dir is the source folder; choose another folder so the source images are not overwritten\n";

#[test]
fn an_output_folder_that_is_the_source_folder_is_refused_before_rendering() {
    let rig = Rig::new("Linux");
    let source = rig.path("art");
    std::fs::create_dir_all(&source).unwrap();
    let source = source.to_str().unwrap();
    let mut args = BUILD.to_vec();
    args.extend([source, "--source-dir", source, "--build-only"]);
    assert_eq!(rig.run(&args), 2);
    assert_eq!(rig.stderr(), SAME_FOLDER);
    assert!(rig.builds.borrow().is_empty());
    // the default source folder is the program's own
    let rig = Rig::new("Linux");
    let own = rig.dir.path().to_str().unwrap().to_string();
    let mut args = BUILD.to_vec();
    args.extend([own.as_str(), "--build-only"]);
    assert_eq!(rig.run(&args), 2);
    assert_eq!(rig.stderr(), SAME_FOLDER);
}

#[test]
fn the_same_folder_is_found_through_dots_and_letter_case() {
    let rig = Rig::new("Linux");
    let source = rig.path("art");
    std::fs::create_dir_all(&source).unwrap();
    let roundabout = format!("{}/other/../art", rig.dir.path().to_str().unwrap());
    let mut args = BUILD.to_vec();
    args.extend([
        roundabout.as_str(),
        "--source-dir",
        source.to_str().unwrap(),
        "--build-only",
    ]);
    assert_eq!(rig.run(&args), 2);
    assert_eq!(rig.stderr(), SAME_FOLDER);
    // Windows names folders without regard to case
    if cfg!(windows) {
        let rig = Rig::new("Windows");
        let source = rig.path("art");
        std::fs::create_dir_all(&source).unwrap();
        let shouting = source.to_str().unwrap().to_uppercase();
        let mut args = BUILD.to_vec();
        args.extend([
            shouting.as_str(),
            "--source-dir",
            source.to_str().unwrap(),
            "--build-only",
        ]);
        assert_eq!(rig.run(&args), 2);
        assert_eq!(rig.stderr(), SAME_FOLDER);
    }
    // a sibling or a child is another folder
    let rig = Rig::new("Linux");
    let child = rig.path("art/dist");
    let art = rig.path("art");
    let mut args = BUILD.to_vec();
    args.extend([
        child.to_str().unwrap(),
        "--source-dir",
        art.to_str().unwrap(),
        "--build-only",
    ]);
    assert_eq!(rig.run(&args), 0, "{}", rig.stderr());
}

/// The engine repository (assets, skins, `ai_icons`) the hidden `--_preview` renders from.
fn engine_repo() -> &'static str {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let repo = std::fs::canonicalize(repo).unwrap();
    Box::leak(
        repo.to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string()
            .into_boxed_str(),
    )
}

#[test]
fn hidden_preview_writes_a_1280_wide_png_and_prints_nothing() {
    let rig = Rig::new("Linux");
    let png = rig.path("made/preview.png");
    let code = rig.run(&[
        "--no-config",
        "--source-dir",
        engine_repo(),
        "--_preview",
        png.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{}", rig.stderr());
    assert_eq!((rig.stdout(), rig.stderr()), (String::new(), String::new()));
    // no build, no machine probing
    assert!(rig.builds.borrow().is_empty() && rig.sys.subprocesses.borrow().is_empty());
    let bytes = std::fs::read(&png).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let be = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!((be(16), be(20)), (1280, 720));

    let wide = rig.path("wide.png");
    let code = rig.run(&[
        "--no-config",
        "--source-dir",
        engine_repo(),
        "--theme",
        "night-city",
        "--_preview-width",
        "640",
        "--_preview",
        wide.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{}", rig.stderr());
    let bytes = std::fs::read(&wide).unwrap();
    let be = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!((be(16), be(20)), (640, 360));
}

#[test]
fn hidden_preview_errors_exit_one() {
    let rig = Rig::new("Linux");
    let png = rig.path("never.png");
    let png = png.to_str().unwrap();
    let source = ["--no-config", "--source-dir", engine_repo()];
    let mut args = source.to_vec();
    args.extend(["--theme", "no-such-skin", "--_preview", png]);
    assert_eq!(rig.run(&args), 1);
    assert!(
        rig.stderr()
            .starts_with("ghoul-cyber: unknown theme 'no-such-skin'"),
        "{}",
        rig.stderr()
    );
    let mut args = source.to_vec();
    args.extend(["--_preview-width", "wide", "--_preview", png]);
    assert_eq!(rig.run(&args), 1);
    assert!(
        rig.stderr()
            .contains("--_preview-width: expected a whole number")
    );
    assert!(!Path::new(png).exists());
}
