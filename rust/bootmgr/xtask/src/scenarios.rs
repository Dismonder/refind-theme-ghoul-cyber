//! The QEMU scenarios of `cargo xtask proof` and the disks they boot.

use std::path::Path;
use std::sync::OnceLock;

use crate::builder;
use crate::disk::{self, PartSpec};
use crate::{Res, artifact, dist_theme, out_dir};

/// GPT partition GUID of the second partition (the tests name it in `volume`).
macro_rules! p2 {
    () => {
        "b2c5a1d0-7e3f-4a6b-8c9d-0e1f2a3b4c5d"
    };
}
macro_rules! esp {
    () => {
        "6d7c1c4a-0b8d-4f4e-9a8a-0d5f1d3a0001"
    };
}
macro_rules! ghoul_icons {
    () => {
        r"icon \EFI\ghoul\themes\ghoul-cyber\icons\"
    };
}
const ESP_GUID: &str = esp!();
const P2_GUID: &str = p2!();

#[derive(Clone, Copy)]
pub enum Fw {
    Normal,
    Secure,
}

pub enum Step {
    /// Send a key, wait for the next redraw ("drawn selection" line).
    Key(&'static str),
    /// Send a key without waiting (the key boots something).
    KeyNow(&'static str),
    /// Wait for a quiet log, then take a screendump `target/<name>.png`.
    Shot(&'static str),
    /// Screendump right away (for pictures that keep changing, like the countdown).
    ShotNow(&'static str),
    /// Wait until the serial log holds the text (case-insensitive).
    Expect(&'static str),
    ExpectN(&'static str, usize),
    /// Wait this many seconds, then the text must not be in the log.
    Absent(&'static str, u64),
    /// The first text must come before the second one.
    Order(&'static str, &'static str),
    /// Wait until the log stops growing.
    Settle,
    /// QEMU must exit by itself.
    Exit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Normal,
    Broken,
}

/// One QEMU boot.
pub struct Run {
    pub timeout: i32,
    pub default_selection: Option<&'static str>,
    pub theme: Theme,
    /// `menuentry` blocks (`{P2}` is replaced by the second partition's GUID).
    pub entries: &'static str,
    /// Dummy loaders copied onto the ESP / onto the second partition.
    pub esp_loaders: &'static [&'static str],
    pub p2_loaders: Option<&'static [&'static str]>,
    /// Extra files on the ESP (e.g. a file that is not a PE image).
    pub junk: Vec<(&'static str, Vec<u8>)>,
    pub steps: Vec<Step>,
    /// Number of `CHAINLOAD OK` lines / `BOOTMGR START` banners expected at the end.
    pub loads: usize,
    pub starts: usize,
    /// Tap a key until this serial line appears (a key held while the manager starts).
    pub spam_key_until: Option<&'static str>,
    /// The ESP folder `EFI/ghoul` comes from the Rust builder instead of the hand-made `EFI/BOOT`.
    pub builder: Option<BuilderRun>,
    /// Boot the self-test image (it fails an allocation on purpose) from the UEFI shell, which
    /// then starts the dummy loader: proves the panic handler hands control back to the firmware.
    pub panic_test: bool,
}

/// How the Rust builder is run for a scenario: `--no-config`, or a config with a timeout, a default
/// and two manual entries on the ESP.
#[derive(Clone, Copy)]
pub struct BuilderRun {
    pub name: &'static str,
    /// `(timeout, default_selection)` of a `boot-config.json`; `None` runs `--no-config`.
    pub config: Option<(i32, &'static str)>,
}

impl BuilderRun {
    fn config_text(&self) -> Option<String> {
        self.config.map(|(timeout, default)| {
            let default = if default.is_empty() {
                String::new()
            } else {
                format!(r#", "default_selection": "{default}""#)
            };
            format!(
                r#"{{"version": 1, "refind": {{"timeout": {timeout}{default}}},
 "entries": [
  {{"label": "Alpha", "card": "win_dev", "loader": "\\EFI\\alpha\\loader.efi", "volume": "{ESP_GUID}", "options": "ARG-ALPHA"}},
  {{"label": "Beta", "card": "cachyos", "loader": "\\EFI\\beta\\loader.efi", "volume": "{ESP_GUID}", "options": "ARG-BETA two words"}}]}}"#
            )
        })
    }
}

impl Run {
    fn new(timeout: i32, steps: Vec<Step>) -> Run {
        Run {
            timeout,
            default_selection: None,
            theme: Theme::Normal,
            entries: ALPHA_BETA,
            esp_loaders: &[
                "EFI/alpha/loader.efi",
                "EFI/beta/loader.efi",
                "EFI/ubuntu/grubx64.efi",
            ],
            p2_loaders: None,
            junk: Vec::new(),
            steps,
            loads: 1,
            starts: 1,
            spam_key_until: None,
            builder: None,
            panic_test: false,
        }
    }

    fn built(mut self, name: &'static str, config: Option<(i32, &'static str)>) -> Run {
        self.builder = Some(BuilderRun { name, config });
        self
    }

    fn default_sel(mut self, d: &'static str) -> Run {
        self.default_selection = Some(d);
        self
    }

    fn loads(mut self, n: usize) -> Run {
        self.loads = n;
        self
    }
}

pub struct Scenario {
    pub name: &'static str,
    pub fw: Fw,
    pub vga_mb: u32,
    pub no_reboot: bool,
    /// Print the per-phase timing table of the first run.
    pub timing: bool,
    /// QEMU without a video device: the firmware has no Graphics Output Protocol.
    pub no_gop: bool,
    /// Several boots share one firmware variable store.
    pub runs: Vec<Run>,
}

impl Scenario {
    fn new(name: &'static str, runs: Vec<Run>) -> Scenario {
        Scenario {
            name,
            fw: Fw::Normal,
            vga_mb: 64,
            no_reboot: true,
            timing: false,
            no_gop: false,
            runs,
        }
    }

    pub fn run_name(&self, idx: usize) -> String {
        if self.runs.len() > 1 {
            format!("{}-run{}", self.name, idx + 1)
        } else {
            self.name.to_string()
        }
    }
}

const ALPHA_BETA: &str = "\nmenuentry \"Alpha\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_win_dev.png\n    loader \\EFI\\alpha\\loader.efi\n    options \"ARG-ALPHA\"\n}\n\
\nmenuentry \"Beta\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_cachyos.png\n    loader \\EFI\\beta\\loader.efi\n    options \"ARG-BETA two words\"\n}\n";

const GPT_ENTRIES: &str = "\nmenuentry \"ByGuid\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_linux.png\n    volume \"{P2}\"\n    loader \\EFI\\other\\loader.efi\n    options \"ARG-GUID\"\n}\n\
\nmenuentry \"ByLabel\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_arch.png\n    volume data2\n    loader /EFI/other/loader.efi\n    options \"ARG-LABEL\"\n}\n";

const FAIL_ENTRIES: &str = "\nmenuentry \"Missing\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_win_dev.png\n    loader \\EFI\\missing\\none.efi\n}\n\
\nmenuentry \"BadPE\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_arch.png\n    loader \\EFI\\bad\\bad.efi\n}\n\
\nmenuentry \"Good\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_cachyos.png\n    loader \\EFI\\alpha\\loader.efi\n    options \"ARG-GOOD\"\n}\n";

const LAST_FAIL_ENTRIES: &str = "\nmenuentry \"Alpha\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_win_dev.png\n    loader \\EFI\\alpha\\loader.efi\n    options \"ARG-ALPHA\"\n}\n\
\nmenuentry \"Failing\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_arch.png\n    loader \\EFI\\alpha\\loader.efi\n    options \"RETURN-ERROR\"\n}\n\
\nmenuentry \"Missing\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_cachyos.png\n    loader \\EFI\\missing\\none.efi\n}\n";

/// A theme.conf full of damage: junk lines, unbalanced braces, absurd and repeated values, an
/// unterminated entry, a missing selection image, bytes that are not UTF-8.
fn broken_conf() -> Vec<u8> {
    let mut c: Vec<u8> = Vec::new();
    c.extend_from_slice(b"this is not a key\n}}} {{{\n# comment with bad bytes: ");
    c.extend_from_slice(&[0xFF, 0xFE, 0x80, b'\n']);
    c.extend_from_slice(
        b"banner themes/ghoul-cyber/background.png\n\
selection_big themes/ghoul-cyber/selection_big.png\n\
selection_small themes/ghoul-cyber/MISSING.png\n\
big_icon_size 0\nbig_icon_size 768\nsmall_icon_size abc\nsmall_icon_size 240\n\
icons_dir themes/ghoul-cyber/icons\nresolution 0 0\ntimeout 0\n\
menuentry \"TruncatedIcon\" {\n    icon /EFI/BOOT/themes/ghoul-cyber/icons/os_win_dev.png\n    loader \\EFI\\alpha\\loader.efi\n    options \"ARG-TRUNC\"\n}\n\
menuentry \"NoIconAnywhere\" {\n    icon /nonexistent/x.png\n    loader \\EFI\\alpha\\loader.efi\n    options \"ARG-NOICON\"\n}\n\
menuentry \"Unterminated\" {\n    loader \\EFI\\alpha\\loader.efi\n",
    );
    c
}

#[allow(clippy::vec_init_then_push)]
pub fn all() -> Vec<Scenario> {
    use Step::*;
    let mut v = Vec::new();

    // Gap 5/6: the timeout ends and the default (title substring) boots.
    v.push(Scenario::new(
        "timeout-default",
        vec![Run::new(3, vec![Expect("CHAINLOAD OK ARG-BETA two words")]).default_sel("Beta")],
    ));

    // Menu picture, key navigation (also the timing run).
    let mut keys = Scenario::new(
        "keys",
        vec![Run::new(
            0,
            vec![
                Key("right"),
                Shot("menu"),
                Key("right"),
                Key("right"),
                KeyNow("ret"),
                Expect("CHAINLOAD OK ARG-ALPHA"),
            ],
        )],
    );
    keys.timing = true;
    v.push(keys);

    // Gap 6: the countdown is shown, any key cancels it, nothing boots by itself afterwards.
    v.push(Scenario::new(
        "countdown",
        vec![
            Run::new(
                12,
                vec![
                    Expect("countdown Some(10)"),
                    ShotNow("countdown"),
                    Key("right"),
                    Expect("countdown cancelled by a key"),
                    Shot("countdown-cancelled"),
                    Absent("CHAINLOAD", 9),
                    KeyNow("ret"),
                    Expect(concat!(
                        "CHAINLOAD AT ",
                        esp!(),
                        r" \EFI\ubuntu\grubx64.efi"
                    )),
                ],
            )
            .default_sel("Beta"),
        ],
    ));

    // Gap 2: missing loader, not a PE image; both return to the menu, a good one still boots.
    let mut fail = Run::new(
        0,
        vec![
            Key("ret"),
            Expect("Missing: loader file not found"),
            Shot("fail-missing"),
            Key("right"),
            Key("ret"),
            Expect("BadPE: not a valid EFI image"),
            Shot("fail-badpe"),
            Key("right"),
            KeyNow("ret"),
            Expect("CHAINLOAD OK ARG-GOOD"),
            Expect("returned to the menu"),
        ],
    );
    fail.entries = FAIL_ENTRIES;
    fail.esp_loaders = &["EFI/alpha/loader.efi"];
    fail.junk = vec![(
        "EFI/bad/bad.efi",
        b"this is plain text, not an MZ/PE executable".repeat(8),
    )];
    v.push(Scenario::new("fail", vec![fail]));

    // Gap 3: reboot (a second banner on the serial port), shutdown (QEMU exits), firmware setup.
    let mut reboot = Scenario::new(
        "reboot",
        vec![
            Run::new(
                0,
                vec![
                    Key("down"),
                    KeyNow("ret"),
                    Expect("tool: Reboot"),
                    ExpectN("BOOTMGR START", 2),
                ],
            )
            .loads(0),
        ],
    );
    reboot.runs[0].starts = 2;
    reboot.no_reboot = false;
    v.push(reboot);
    v.push(Scenario::new(
        "shutdown",
        vec![
            Run::new(
                0,
                vec![
                    Key("down"),
                    Key("right"),
                    KeyNow("ret"),
                    Expect("tool: Shutdown"),
                    Exit,
                ],
            )
            .loads(0),
        ],
    ));
    v.push(Scenario::new(
        "firmware",
        vec![
            Run::new(
                0,
                vec![
                    Key("down"),
                    Key("right"),
                    Key("right"),
                    KeyNow("ret"),
                    Expect("tool: Firmware setup"),
                    Expect("OsIndications written: 0x1"),
                    Exit,
                ],
            )
            .loads(0),
        ],
    ));

    // Gap 4: GPT disk with two partitions; detection, volume by GUID and by label, options.
    let mut gpt = Run::new(
        0,
        vec![
            Expect(concat!("volume 1: guid Some(\"", p2!(), "\") label \"DATA2\"")),
            Expect("\"Windows\" volume 1 \\EFI\\Microsoft\\Boot\\bootmgfw.efi icon \\EFI\\BOOT\\themes\\ghoul-cyber\\icons\\os_win.png"),
            Key("right"),
            Key("right"),
            Shot("gpt-menu"),
            KeyNow("ret"),
            Expect(concat!("CHAINLOAD AT ", p2!(), " \\EFI\\Microsoft\\Boot\\bootmgfw.efi")),
            Expect("returned to the menu"),
            Settle,
            Key("left"),
            KeyNow("ret"),
            Expect("CHAINLOAD OK ARG-LABEL"),
            Expect(concat!("CHAINLOAD AT ", p2!(), " \\EFI\\other\\loader.efi")),
            Settle,
            Key("left"),
            KeyNow("ret"),
            Expect("CHAINLOAD OK ARG-GUID"),
            Settle,
            Key("right"),
            Key("right"),
            Key("right"),
            KeyNow("ret"),
            Expect(concat!("CHAINLOAD AT ", p2!(), r" \EFI\ubuntu\grubx64.efi")),
        ],
    )
    .loads(4);
    gpt.entries = GPT_ENTRIES;
    gpt.esp_loaders = &[];
    gpt.p2_loaders = Some(&[
        "EFI/Microsoft/Boot/bootmgfw.efi",
        "EFI/ubuntu/grubx64.efi",
        "EFI/other/loader.efi",
    ]);
    v.push(Scenario::new("gpt", vec![gpt]));

    // Gap 5: "+" = the entry booted last time, kept in an own NVRAM variable shared by the boots.
    let mut r1 = Run::new(
        0,
        vec![
            Expect("last boot None"),
            Key("right"),
            KeyNow("ret"),
            Expect("last boot saved \"Beta\""),
            Expect("CHAINLOAD OK ARG-BETA two words"),
        ],
    )
    .default_sel("+");
    r1.loads = 1;
    let r2 = Run::new(
        3,
        vec![
            Expect("default entry 1,"),
            Expect("last boot Some(\"Beta\")"),
            Expect("CHAINLOAD OK ARG-BETA two words"),
            Expect("last boot \"Beta\" unchanged, not written"),
        ],
    )
    .default_sel("+");
    let r3 = Run::new(
        3,
        vec![
            Expect("default entry 2,"),
            Expect("last boot saved \"ubuntu\""),
            Expect(concat!(
                "CHAINLOAD AT ",
                esp!(),
                r" \EFI\ubuntu\grubx64.efi"
            )),
        ],
    )
    .default_sel("zzz,3");
    v.push(Scenario::new("last-boot", vec![r1, r2, r3]));

    // A launch that returns an error (the dummy loader does for `RETURN-ERROR`) must not become
    // the "+" default: the old value is written back (a load that fails writes nothing).
    let mut f1 = Run::new(
        0,
        vec![
            Key("ret"),
            Expect("last boot saved \"Alpha\""),
            Expect("CHAINLOAD OK ARG-ALPHA"),
            Key("right"),
            KeyNow("ret"),
            Expect("last boot saved \"Failing\""),
            Expect("Failing: loader returned status"),
            Expect("last boot restored \"Alpha\""),
            Settle,
            Key("right"),
            KeyNow("ret"),
            Expect("Missing: loader file not found"),
        ],
    )
    .default_sel("+")
    .loads(2);
    f1.entries = LAST_FAIL_ENTRIES;
    f1.esp_loaders = &["EFI/alpha/loader.efi"];
    let mut f2 = Run::new(
        3,
        vec![
            Expect("last boot Some(\"Alpha\")"),
            Expect("default entry 0,"),
            Expect("CHAINLOAD OK ARG-ALPHA"),
            Expect("last boot \"Alpha\" unchanged, not written"),
        ],
    )
    .default_sel("+");
    f2.entries = LAST_FAIL_ENTRIES;
    f2.esp_loaders = &["EFI/alpha/loader.efi"];
    v.push(Scenario::new("last-boot-fail", vec![f1, f2]));

    // Gap 6: timeout -1 boots the default at once, unless a key is held.
    let a = Run::new(
        -1,
        vec![
            Expect("timeout -1: no key pressed, booting the default entry now"),
            Order("CHAINLOAD OK ARG-BETA two words", "MENU READY"),
        ],
    )
    .default_sel("Beta");
    let mut b = Run::new(
        -1,
        vec![
            Expect("timeout -1: key pressed (or nothing to boot), showing the menu"),
            Expect("MENU READY"),
            Expect("countdown None"),
            Absent("CHAINLOAD OK", 8),
            Absent("countdown Some", 0),
        ],
    )
    .default_sel("Beta")
    .loads(0);
    b.spam_key_until = Some("default entry");
    v.push(Scenario::new("timeout-neg", vec![a, b]));

    // Gap 8: broken theme directory.
    let mut broken = Run::new(
        0,
        vec![
            Expect("PNG decode failed"),
            Expect("image not available"),
            Expect("MENU READY"),
            Shot("broken-theme"),
            KeyNow("ret"),
            Expect("CHAINLOAD OK ARG-TRUNC"),
        ],
    );
    broken.theme = Theme::Broken;
    v.push(Scenario::new("broken-theme", vec![broken]));

    // Gap 8: a screen smaller than the theme's resolution (VRAM only allows up to 1920x1080).
    let mut small = Scenario::new(
        "smallscreen",
        vec![Run::new(
            0,
            vec![
                Expect("shrink x2"),
                Key("right"),
                Shot("smallscreen"),
                KeyNow("ret"),
                Expect("CHAINLOAD OK ARG-BETA two words"),
            ],
        )],
    );
    small.vga_mb = 16;
    v.push(small);

    // Gap 8: nothing to boot: a message and the tools row (which still works).
    let mut empty = Run::new(
        0,
        vec![
            Expect("0 boot entries"),
            Expect("status Some(\"No boot entries found\")"),
            Shot("empty"),
            Key("right"),
            KeyNow("ret"),
            Expect("tool: Shutdown"),
            Exit,
        ],
    )
    .loads(0);
    empty.entries = "";
    empty.esp_loaders = &[];
    v.push(Scenario::new("empty", vec![empty]));

    // Gap 7: the Secure Boot firmware build; the state is logged, the usual boot still works.
    let mut secure = Scenario::new(
        "secure",
        vec![
            Run::new(
                3,
                vec![
                    Expect("secure boot: SecureBoot="),
                    Expect("CHAINLOAD OK ARG-BETA two words"),
                ],
            )
            .default_sel("Beta"),
        ],
    );
    secure.fw = Fw::Secure;
    v.push(secure);

    // No Graphics Output Protocol: the text menu. The countdown boots the default; keys walk the
    // list and a digit boots an entry.
    let mut t1 = Scenario::new(
        "no-gop-timeout",
        vec![
            Run::new(
                3,
                vec![
                    Expect("no usable graphics"),
                    Expect("MENU READY (text console)"),
                    Expect("countdown Some(3)"),
                    Expect("CHAINLOAD OK ARG-BETA two words"),
                ],
            )
            .default_sel("Beta"),
        ],
    );
    t1.no_gop = true;
    v.push(t1);
    let mut t2 = Scenario::new(
        "no-gop-keys",
        vec![
            Run::new(
                0,
                vec![
                    Expect("no usable graphics"),
                    Key("down"),
                    Key("up"),
                    Key("down"),
                    KeyNow("ret"),
                    Expect("CHAINLOAD OK ARG-BETA two words"),
                    Expect("returned to the menu"),
                    Settle,
                    KeyNow("1"),
                    Expect("CHAINLOAD OK ARG-ALPHA"),
                ],
            )
            .loads(2),
        ],
    );
    t2.no_gop = true;
    v.push(t2);

    // A failed allocation (a panic) hands control back to the firmware: the shell goes on with the
    // next line of startup.nsh and starts the dummy loader. Nothing shuts the machine down.
    let mut pt = Run::new(
        0,
        vec![
            Expect("[PANIC]"),
            Expect("returning to the firmware"),
            Expect("CHAINLOAD OK"),
        ],
    );
    pt.panic_test = true;
    pt.esp_loaders = &["EFI/alpha/loader.efi"];
    v.push(Scenario::new("panic-exit", vec![pt]));

    // The ESP folder is made by the Rust builder (`--build-only --boot-manager native`), nothing
    // hand-written but the dummy loaders at the paths the generated entries name. The firmware
    // entry the installer would create is replaced by the UEFI shell running `startup.nsh`.
    const IMAGE: &str = r"image \EFI\ghoul\ghoulx64.efi, dir \EFI\ghoul";
    // --no-config: no manual entries; the boot manager scans and finds the dummy "ubuntu"
    let mut noconfig = Run::new(
        0,
        vec![
            Expect(IMAGE),
            Expect("1 boot entry"),
            Expect(concat!(ghoul_icons!(), "os_ubuntu.png")),
            // no config: the theme's own timeout (10 s) boots the only entry by itself
            Expect("default entry 0, timeout 10"),
            Expect("MENU READY"),
            ShotNow("builder-noconfig"),
            Expect(concat!(
                "CHAINLOAD AT ",
                esp!(),
                r" \EFI\ubuntu\grubx64.efi"
            )),
        ],
    )
    .built("noconfig", None);
    noconfig.esp_loaders = &["EFI/ubuntu/grubx64.efi"];
    v.push(Scenario::new("builder-noconfig", vec![noconfig]));

    // a config with entries: the timeout and the default (a label) come from the generated theme.conf
    let default = Run::new(
        3,
        vec![
            Expect(IMAGE),
            Expect(r#""Alpha" volume 0 \EFI\alpha\loader.efi"#),
            Expect(r#""Beta" volume 0 \EFI\beta\loader.efi"#),
            Expect("default entry 1, timeout 3"),
            Expect("CHAINLOAD OK ARG-BETA two words"),
        ],
    )
    .built("default", Some((3, "Beta")));
    v.push(Scenario::new("builder-default", vec![default]));

    // the same entries, chosen with the keys: Beta, back to Alpha, boot it
    let keys = Run::new(
        0,
        vec![
            Expect(IMAGE),
            Expect(concat!(ghoul_icons!(), "os_win_dev.png")),
            Expect(concat!(ghoul_icons!(), "os_cachyos.png")),
            Key("right"),
            Key("left"),
            Shot("builder-menu"),
            KeyNow("ret"),
            Expect("CHAINLOAD OK ARG-ALPHA"),
        ],
    )
    .built("keys", Some((0, "")));
    v.push(Scenario::new("builder-keys", vec![keys]));
    v
}

fn read_tree(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) -> Res<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = format!("{prefix}/{}", e.file_name().to_string_lossy());
        if e.file_type()?.is_dir() {
            read_tree(&e.path(), &name, out)?;
        } else if e.path().extension().is_some_and(|x| x == "png") {
            out.push((name, std::fs::read(e.path())?));
        }
    }
    Ok(())
}

/// The PNGs of `dist/ghoul-cyber` as (`EFI/BOOT/themes/ghoul-cyber/...`, bytes), read once.
fn theme_files() -> Res<&'static Vec<(String, Vec<u8>)>> {
    static CACHE: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    if let Some(c) = CACHE.get() {
        return Ok(c);
    }
    let mut v = Vec::new();
    read_tree(&dist_theme(), "EFI/BOOT/themes/ghoul-cyber", &mut v)?;
    Ok(CACHE.get_or_init(|| v))
}

/// The built theme.conf minus its own timeout/default/menuentry lines, plus the test values.
fn normal_conf(run: &Run) -> Res<String> {
    let text = std::fs::read_to_string(dist_theme().join("theme.conf"))?;
    let mut conf: Vec<&str> = Vec::new();
    for l in text.lines() {
        if l.starts_with("menuentry") {
            break;
        }
        if !l.starts_with("timeout") && !l.starts_with("default_selection") {
            conf.push(l);
        }
    }
    let mut conf = conf.join("\n");
    conf.push_str(&format!("\ntimeout {}\n", run.timeout));
    if let Some(d) = run.default_selection {
        conf.push_str(&format!("default_selection \"{d}\"\n"));
    }
    conf.push_str(&run.entries.replace("{P2}", P2_GUID));
    Ok(conf)
}

/// The disk of a builder scenario: the ESP folder the builder made, the dummy loaders, and the
/// `startup.nsh` that stands in for the firmware boot entry (the UEFI shell runs it).
fn build_builder_disk(run: &Run, b: &BuilderRun, dummy: &[u8], path: &Path) -> Res<()> {
    let tree = builder::esp_tree(b.name, b.config_text().as_deref())?;
    let mut esp: Vec<(String, Vec<u8>)> = Vec::new();
    builder::read_files(&tree, "", &mut esp)?;
    for l in run.esp_loaders {
        esp.push(((*l).into(), dummy.to_vec()));
    }
    for (p, data) in &run.junk {
        esp.push(((*p).into(), data.clone()));
    }
    esp.push((
        "startup.nsh".into(),
        b"fs0:\\EFI\\ghoul\\ghoulx64.efi\r\n".to_vec(),
    ));
    disk::build(
        path,
        &[PartSpec {
            name: "ESP",
            label: "BOOTESP",
            guid: ESP_GUID,
            mib: 48,
            efi: true,
            files: esp,
        }],
    )
}

/// Writes the GPT disk image of `run`: the ESP (manager, theme, loaders) and optionally a second
/// FAT partition labelled DATA2.
pub fn build_disk(run: &Run, path: &Path) -> Res<()> {
    let dummy = std::fs::read(artifact("dummy-loader.efi"))?;
    if let Some(b) = &run.builder {
        return build_builder_disk(run, b, &dummy, path);
    }
    if run.panic_test {
        let mut esp = vec![
            (
                "EFI/BOOT/PANICTEST.EFI".to_string(),
                std::fs::read(out_dir().join("PANICTEST.EFI"))?,
            ),
            (
                "startup.nsh".to_string(),
                b"fs0:\\EFI\\BOOT\\PANICTEST.EFI\r\nfs0:\\EFI\\alpha\\loader.efi\r\n".to_vec(),
            ),
        ];
        for l in run.esp_loaders {
            esp.push(((*l).into(), dummy.clone()));
        }
        return disk::build(
            path,
            &[PartSpec {
                name: "ESP",
                label: "BOOTESP",
                guid: ESP_GUID,
                mib: 48,
                efi: true,
                files: esp,
            }],
        );
    }
    let mut esp: Vec<(String, Vec<u8>)> = vec![(
        "EFI/BOOT/BOOTX64.EFI".into(),
        std::fs::read(out_dir().join("BOOTX64.EFI"))?,
    )];
    for (p, data) in theme_files()? {
        let broken = run.theme == Theme::Broken;
        if broken && (p.ends_with("/selection_small.png") || p.ends_with("/icons/os_unknown.png")) {
            continue;
        }
        if broken && p.ends_with("/icons/os_win_dev.png") {
            esp.push((p.clone(), data[..3000.min(data.len())].to_vec()));
            continue;
        }
        esp.push((p.clone(), data.clone()));
    }
    let conf = match run.theme {
        Theme::Normal => normal_conf(run)?.into_bytes(),
        Theme::Broken => broken_conf(),
    };
    esp.push(("EFI/BOOT/theme.conf".into(), conf));
    for l in run.esp_loaders {
        esp.push(((*l).into(), dummy.clone()));
    }
    for (p, data) in &run.junk {
        esp.push(((*p).into(), data.clone()));
    }
    let mut parts = vec![PartSpec {
        name: "ESP",
        label: "BOOTESP",
        guid: ESP_GUID,
        mib: 48,
        efi: true,
        files: esp,
    }];
    if let Some(loaders) = run.p2_loaders {
        parts.push(PartSpec {
            name: "Data2",
            label: "DATA2",
            guid: P2_GUID,
            mib: 16,
            efi: false,
            files: loaders
                .iter()
                .map(|l| ((*l).into(), dummy.clone()))
                .collect(),
        });
    }
    disk::build(path, &parts)
}
