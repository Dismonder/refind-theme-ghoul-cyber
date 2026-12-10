//! `create_parser` of the original (`build_and_deploy_theme.py:1288`) run by Python 3.12.10's
//! `argparse`: the same option table, the same abbreviation, `--opt=value` and error rules, in the
//! same order. The parser has no positional argument, so every plain word ends up as "unrecognized".

use deploy::native::BootManager;
use serde_json::Value;

use super::help_text::{HELP, USAGE};
use super::pyrepr::repr;

/// What the original names itself in argparse messages (`os.path.basename(sys.argv[0])`).
const PROG: &str = "build_and_deploy_theme.py";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Help,
    Flag,
    Text,
    Resolution,
    Choice(&'static [&'static str]),
}

struct Action {
    options: &'static [&'static str],
    dest: &'static str,
    kind: Kind,
}

const BLUETOOTH_MODES: &[&str] = &["auto", "on", "off"];

const fn act(options: &'static [&'static str], dest: &'static str, kind: Kind) -> Action {
    Action {
        options,
        dest,
        kind,
    }
}

/// In the order `create_parser` adds them: it fixes the order of the "could match" list.
const ACTIONS: &[Action] = &[
    act(&["-h", "--help"], "help", Kind::Help),
    act(&["--resolution"], "resolution", Kind::Resolution),
    act(&["--theme"], "theme", Kind::Text),
    act(&["--list-themes"], "list_themes", Kind::Flag),
    act(&["--config"], "config", Kind::Text),
    act(&["--no-config"], "no_config", Kind::Flag),
    act(&["--check-config"], "check_config", Kind::Flag),
    act(&["--source-dir"], "source_dir", Kind::Text),
    act(&["--output-dir"], "output_dir", Kind::Text),
    act(&["--refind-dir"], "refind_dir", Kind::Text),
    act(&["--font"], "font", Kind::Text),
    act(&["--cpu"], "cpu", Kind::Text),
    act(&["--ram"], "ram", Kind::Text),
    act(&["--gpu"], "gpu", Kind::Text),
    act(&["--nvme"], "nvme", Kind::Text),
    act(&["--uefi-version"], "uefi_version", Kind::Text),
    act(
        &["--secure-boot"],
        "secure_boot",
        Kind::Choice(&["auto", "on", "off"]),
    ),
    act(&["--bluetooth"], "bluetooth", Kind::Choice(BLUETOOTH_MODES)),
    act(&["--build-only"], "build_only", Kind::Flag),
    act(&["--dry-run"], "dry_run", Kind::Flag),
    act(&["--non-interactive"], "non_interactive", Kind::Flag),
    act(&["--install-refind"], "install_refind", Kind::Flag),
    act(&["--install"], "install", Kind::Flag),
    act(&["--refind-zip"], "refind_zip", Kind::Text),
    act(&["--remove-refind"], "remove_refind", Kind::Flag),
    act(&["--remove-native"], "remove_native", Kind::Flag),
    act(
        &["--boot-manager"],
        "boot_manager",
        Kind::Choice(BootManager::CHOICES),
    ),
    act(&["--_apply-plan"], "apply_plan", Kind::Text),
    act(&["--_windows-install"], "windows_install", Kind::Text),
    act(&["--_windows-remove"], "windows_remove", Kind::Flag),
    act(&["--_log"], "log", Kind::Text),
    act(&["--_preview"], "preview", Kind::Text),
    act(&["--_preview-width"], "preview_width", Kind::Text),
];

/// The `Namespace` of the original's `parse_args`.
#[derive(Default)]
pub struct Parsed {
    /// `Resolution` as the port encodes it, `None` until `--resolution` is given.
    pub resolution: Option<Value>,
    pub theme: String,
    pub list_themes: bool,
    pub config: Option<String>,
    pub no_config: bool,
    pub check_config: bool,
    pub source_dir: Option<String>,
    pub output_dir: Option<String>,
    pub refind_dir: Option<String>,
    pub font: Option<String>,
    pub cpu: Option<String>,
    pub ram: Option<String>,
    pub gpu: Option<String>,
    pub nvme: Option<String>,
    pub uefi_version: String,
    pub secure_boot: String,
    pub bluetooth: Option<String>,
    pub build_only: bool,
    pub dry_run: bool,
    pub non_interactive: bool,
    pub install_refind: bool,
    pub install: bool,
    pub refind_zip: Option<String>,
    pub remove_refind: bool,
    pub remove_native: bool,
    /// `None` until `--boot-manager` is given (the configuration may choose, then rEFInd).
    pub boot_manager: Option<BootManager>,
    pub apply_plan: Option<String>,
    pub windows_install: Option<String>,
    pub windows_remove: bool,
    pub log: Option<String>,
    /// Hidden, for Theme Studio: write the preview PNG of the theme here and exit.
    pub preview: Option<String>,
    pub preview_width: Option<String>,
}

pub enum Parse {
    Run(Box<Parsed>),
    /// argparse ended the run: `--help` (exit 0) or a usage error (exit 2).
    Exit {
        stdout: String,
        stderr: String,
        code: i32,
    },
}

#[derive(Clone)]
struct Found {
    action: Option<usize>,
    option_string: String,
    sep: Option<String>,
    explicit: Option<String>,
}

struct ArgError {
    action: Option<usize>,
    message: String,
}

enum Stop {
    Error(ArgError),
    Help,
    Unsure,
}

fn failure(action: Option<usize>, message: impl Into<String>) -> Stop {
    Stop::Error(ArgError {
        action,
        message: message.into(),
    })
}

/// `_option_string_actions`: option string to action index, in registration order.
fn table() -> impl Iterator<Item = (&'static str, usize)> {
    ACTIONS
        .iter()
        .enumerate()
        .flat_map(|(i, a)| a.options.iter().map(move |o| (*o, i)))
}

fn lookup(option_string: &str) -> Option<usize> {
    table().find(|(o, _)| *o == option_string).map(|(_, i)| i)
}

fn takes_value(action: usize) -> bool {
    !matches!(ACTIONS[action].kind, Kind::Help | Kind::Flag)
}

/// `_negative_number_matcher` (`^-\d+$|^-\d*\.\d+$`); `None` when a non-ASCII digit makes `\d` matter.
fn negative_number(text: &str) -> Option<bool> {
    let Some(rest) = text.strip_prefix('-') else {
        return Some(false);
    };
    if rest.chars().any(|c| !c.is_ascii() && c.is_numeric()) {
        return None;
    }
    // `$` also matches before one final newline.
    let rest = rest.strip_suffix('\n').unwrap_or(rest);
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let plain = !rest.is_empty() && digits(rest);
    let fraction = rest
        .split_once('.')
        .is_some_and(|(whole, part)| digits(whole) && !part.is_empty() && digits(part));
    Some(plain || fraction)
}

/// `_get_option_tuples`.
fn option_tuples(arg: &str) -> Vec<Found> {
    let mut found = Vec::new();
    let mut chars = arg.chars();
    let (first, second) = (chars.next(), chars.next());
    let (prefix, sep, explicit) = match arg.split_once('=') {
        Some((p, e)) => (p, Some("=".to_string()), Some(e.to_string())),
        None => (arg, None, None),
    };
    if first == Some('-') && second == Some('-') {
        for (option_string, action) in table() {
            if option_string.starts_with(prefix) {
                found.push(Found {
                    action: Some(action),
                    option_string: option_string.to_string(),
                    sep: sep.clone(),
                    explicit: explicit.clone(),
                });
            }
        }
    } else if first == Some('-') {
        let short: String = arg.chars().take(2).collect();
        let short_explicit: String = arg.chars().skip(2).collect();
        for (option_string, action) in table() {
            if option_string == short {
                found.push(Found {
                    action: Some(action),
                    option_string: option_string.to_string(),
                    sep: Some(String::new()),
                    explicit: Some(short_explicit.clone()),
                });
            } else if option_string.starts_with(prefix) {
                found.push(Found {
                    action: Some(action),
                    option_string: option_string.to_string(),
                    sep: sep.clone(),
                    explicit: explicit.clone(),
                });
            }
        }
    }
    found
}

/// `_parse_optional`: `None` for a plain word, else what the word could mean.
fn parse_optional(arg: &str) -> Result<Option<Vec<Found>>, Stop> {
    if !arg.starts_with('-') {
        return Ok(None);
    }
    if let Some(action) = lookup(arg) {
        return Ok(Some(vec![Found {
            action: Some(action),
            option_string: arg.to_string(),
            sep: None,
            explicit: None,
        }]));
    }
    if arg.chars().count() == 1 {
        return Ok(None);
    }
    if let Some((option_string, explicit)) = arg.split_once('=')
        && let Some(action) = lookup(option_string)
    {
        return Ok(Some(vec![Found {
            action: Some(action),
            option_string: option_string.to_string(),
            sep: Some("=".to_string()),
            explicit: Some(explicit.to_string()),
        }]));
    }
    let found = option_tuples(arg);
    if !found.is_empty() {
        return Ok(Some(found));
    }
    match negative_number(arg) {
        None => return Err(Stop::Unsure),
        Some(true) => return Ok(None),
        Some(false) => {}
    }
    if arg.contains(' ') {
        return Ok(None);
    }
    Ok(Some(vec![Found {
        action: None,
        option_string: arg.to_string(),
        sep: None,
        explicit: None,
    }]))
}

struct Run<'a> {
    args: &'a [String],
    /// `arg_strings_pattern`: `A` word, `O` option, `-` for `--`.
    pattern: Vec<u8>,
    options: Vec<Option<Vec<Found>>>,
    extras: Vec<String>,
    parsed: Parsed,
}

impl Run<'_> {
    /// `_match_argument`: how many of the following words the option takes.
    fn match_argument(&self, action: usize, from: usize) -> Result<usize, Stop> {
        if !takes_value(action) {
            return Ok(0);
        }
        if self.pattern.get(from) == Some(&b'A') {
            Ok(1)
        } else {
            Err(failure(Some(action), "expected one argument"))
        }
    }

    /// `_get_values` and the action: convert, check the choices, store.
    fn take_action(&mut self, action: usize, values: &[String]) -> Result<(), Stop> {
        let spec = &ACTIONS[action];
        match spec.kind {
            Kind::Help => return Err(Stop::Help),
            Kind::Flag => {
                match spec.dest {
                    "list_themes" => self.parsed.list_themes = true,
                    "no_config" => self.parsed.no_config = true,
                    "check_config" => self.parsed.check_config = true,
                    "build_only" => self.parsed.build_only = true,
                    "dry_run" => self.parsed.dry_run = true,
                    "non_interactive" => self.parsed.non_interactive = true,
                    "install_refind" => self.parsed.install_refind = true,
                    "install" => self.parsed.install = true,
                    "remove_refind" => self.parsed.remove_refind = true,
                    "remove_native" => self.parsed.remove_native = true,
                    "windows_remove" => self.parsed.windows_remove = true,
                    _ => {}
                }
                return Ok(());
            }
            _ => {}
        }
        let Some(value) = values.first() else {
            return Ok(());
        };
        match spec.kind {
            Kind::Resolution => match builder_core::port::parse_resolution(value.clone()) {
                Ok(resolution) => self.parsed.resolution = Some(resolution),
                Err(_) => {
                    return Err(failure(
                        Some(action),
                        format!("invalid parse_resolution value: {}", repr(value)),
                    ));
                }
            },
            Kind::Choice(choices) => {
                if !choices.contains(&value.as_str()) {
                    return Err(failure(
                        Some(action),
                        format!(
                            "invalid choice: {} (choose from {})",
                            repr(value),
                            choices.join(", ")
                        ),
                    ));
                }
                match spec.dest {
                    "bluetooth" => self.parsed.bluetooth = Some(value.clone()),
                    "secure_boot" => self.parsed.secure_boot.clone_from(value),
                    "boot_manager" => self.parsed.boot_manager = BootManager::parse(value),
                    _ => {}
                }
            }
            _ => {
                let text = Some(value.clone());
                match spec.dest {
                    "theme" => self.parsed.theme.clone_from(value),
                    "uefi_version" => self.parsed.uefi_version.clone_from(value),
                    "config" => self.parsed.config = text,
                    "source_dir" => self.parsed.source_dir = text,
                    "output_dir" => self.parsed.output_dir = text,
                    "refind_dir" => self.parsed.refind_dir = text,
                    "font" => self.parsed.font = text,
                    "cpu" => self.parsed.cpu = text,
                    "ram" => self.parsed.ram = text,
                    "gpu" => self.parsed.gpu = text,
                    "nvme" => self.parsed.nvme = text,
                    "refind_zip" => self.parsed.refind_zip = text,
                    "apply_plan" => self.parsed.apply_plan = text,
                    "windows_install" => self.parsed.windows_install = text,
                    "log" => self.parsed.log = text,
                    "preview" => self.parsed.preview = text,
                    "preview_width" => self.parsed.preview_width = text,
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// `consume_optional`: the index after the words the option at `start` used.
    fn consume_optional(&mut self, start: usize) -> Result<usize, Stop> {
        let found = self.options[start].clone().unwrap_or_default();
        if found.len() > 1 {
            let matches: Vec<&str> = found.iter().map(|f| f.option_string.as_str()).collect();
            return Err(failure(
                None,
                format!(
                    "ambiguous option: {} could match {}",
                    self.args[start],
                    matches.join(", ")
                ),
            ));
        }
        let Some(first) = found.into_iter().next() else {
            return Err(Stop::Unsure);
        };
        let Found {
            mut action,
            mut option_string,
            mut sep,
            mut explicit,
        } = first;
        let mut taken: Vec<(usize, Vec<String>)> = Vec::new();
        let stop;
        loop {
            let Some(current) = action else {
                self.extras.push(self.args[start].clone());
                return Ok(start + 1);
            };
            if let Some(text) = explicit.clone() {
                let count = usize::from(takes_value(current));
                let second = option_string.chars().nth(1);
                if count == 0 && second != Some('-') && !text.is_empty() {
                    if sep.as_deref().is_some_and(|s| !s.is_empty()) || text.starts_with('-') {
                        return Err(failure(
                            Some(current),
                            format!("ignored explicit argument {}", repr(&text)),
                        ));
                    }
                    taken.push((current, Vec::new()));
                    let mut tail = text.chars();
                    let (Some(head), Some(prefix)) = (tail.next(), option_string.chars().next())
                    else {
                        return Err(Stop::Unsure);
                    };
                    option_string = format!("{prefix}{head}");
                    if let Some(next) = lookup(&option_string) {
                        action = Some(next);
                        let rest: String = tail.collect();
                        if rest.is_empty() {
                            sep = None;
                            explicit = None;
                        } else if let Some(after) = rest.strip_prefix('=') {
                            sep = Some("=".to_string());
                            explicit = Some(after.to_string());
                        } else {
                            sep = Some(String::new());
                            explicit = Some(rest);
                        }
                    } else {
                        self.extras.push(format!("{prefix}{text}"));
                        stop = start + 1;
                        break;
                    }
                } else if count == 1 {
                    stop = start + 1;
                    taken.push((current, vec![text]));
                    break;
                } else {
                    return Err(failure(
                        Some(current),
                        format!("ignored explicit argument {}", repr(&text)),
                    ));
                }
            } else {
                let from = start + 1;
                let count = self.match_argument(current, from)?;
                stop = from + count;
                taken.push((current, self.args[from..stop].to_vec()));
                break;
            }
        }
        for (current, values) in taken {
            self.take_action(current, &values)?;
        }
        Ok(stop)
    }
}

fn run(args: &[String]) -> Result<Parsed, Stop> {
    let mut pattern = Vec::with_capacity(args.len());
    let mut options = Vec::with_capacity(args.len());
    let mut words = args.iter().enumerate();
    while let Some((_, arg)) = words.next() {
        if arg == "--" {
            pattern.push(b'-');
            options.push(None);
            for _ in words.by_ref() {
                pattern.push(b'A');
                options.push(None);
            }
            break;
        }
        let found = parse_optional(arg)?;
        pattern.push(if found.is_some() { b'O' } else { b'A' });
        options.push(found);
    }
    let mut run = Run {
        args,
        pattern,
        options,
        extras: Vec::new(),
        parsed: Parsed {
            theme: "ghoul-cyber".to_string(),
            uefi_version: "2.9".to_string(),
            secure_boot: "auto".to_string(),
            ..Parsed::default()
        },
    };
    let last_option = run.options.iter().rposition(Option::is_some);
    let mut start = 0;
    while let Some(last) = last_option
        && start <= last
    {
        let next = (start..=last).find(|&i| run.options[i].is_some());
        let Some(next) = next else {
            return Err(Stop::Unsure);
        };
        if run.options[start].is_none() {
            let skipped = run.args[start..next].to_vec();
            run.extras.extend(skipped);
            start = next;
        }
        start = run.consume_optional(start)?;
    }
    let tail = run.args.get(start..).unwrap_or_default().to_vec();
    run.extras.extend(tail);
    if run.extras.is_empty() {
        Ok(run.parsed)
    } else {
        Err(failure(
            None,
            format!("unrecognized arguments: {}", run.extras.join(" ")),
        ))
    }
}

fn exit_for(stop: Stop, args: &[String]) -> Parse {
    match stop {
        // a word whose class `argparse` decides with Unicode tables this port lacks: reported as
        // what it most likely is, an unknown option
        Stop::Unsure => Parse::Exit {
            stdout: String::new(),
            stderr: format!(
                "{USAGE}{PROG}: error: unrecognized arguments: {}\n",
                args.join(" ")
            ),
            code: 2,
        },
        Stop::Help => Parse::Exit {
            stdout: HELP.to_string(),
            stderr: String::new(),
            code: 0,
        },
        Stop::Error(error) => {
            let message = match error.action {
                Some(action) => format!(
                    "argument {}: {}",
                    ACTIONS[action].options.join("/"),
                    error.message
                ),
                None => error.message,
            };
            Parse::Exit {
                stdout: String::new(),
                stderr: format!("{USAGE}{PROG}: error: {message}\n"),
                code: 2,
            }
        }
    }
}

pub fn parse(args: &[String]) -> Parse {
    match run(args) {
        Ok(parsed) => Parse::Run(Box::new(parsed)),
        Err(stop) => exit_for(stop, args),
    }
}

#[cfg(test)]
mod tests {
    use super::{Parse, parse};

    fn error_of(args: &[&str]) -> String {
        let words: Vec<String> = args.iter().map(ToString::to_string).collect();
        match parse(&words) {
            Parse::Exit {
                stderr, code: 2, ..
            } => stderr
                .lines()
                .last()
                .unwrap_or_default()
                .trim_start_matches("build_and_deploy_theme.py: error: ")
                .to_string(),
            Parse::Exit { code, .. } => format!("exit {code}"),
            Parse::Run(_) => "run".to_string(),
        }
    }

    #[test]
    fn follows_argparse() {
        assert_eq!(error_of(&["--check-config", "--no-config"]), "run");
        assert_eq!(error_of(&["--check", "--res", "1920x1080"]), "run");
        assert_eq!(
            error_of(&["--re"]),
            "ambiguous option: --re could match --resolution, --refind-dir, --refind-zip, --remove-refind, --remove-native"
        );
        assert_eq!(
            error_of(&["--insta"]),
            "ambiguous option: --insta could match --install-refind, --install"
        );
        assert_eq!(error_of(&["--install"]), "run");
        assert_eq!(error_of(&["-hx"]), "exit 0");
        assert_eq!(error_of(&["--bogus", "word", "--help"]), "exit 0");
        assert_eq!(
            error_of(&["--bogus", "word"]),
            "unrecognized arguments: --bogus word"
        );
        assert_eq!(
            error_of(&["--theme"]),
            "argument --theme: expected one argument"
        );
        assert_eq!(
            error_of(&["--theme", "--list-themes"]),
            "argument --theme: expected one argument"
        );
        assert_eq!(
            error_of(&["--no-config=1"]),
            "argument --no-config: ignored explicit argument '1'"
        );
        assert_eq!(
            error_of(&["--bluetooth", "x y"]),
            "argument --bluetooth: invalid choice: 'x y' (choose from auto, on, off)"
        );
        assert_eq!(
            error_of(&["--resolution=4:3"]),
            "argument --resolution: invalid parse_resolution value: '4:3'"
        );
        assert_eq!(
            error_of(&["-h=x"]),
            "argument -h/--help: ignored explicit argument 'x'"
        );
        assert_eq!(error_of(&["--theme", "-5"]), "run");
        assert_eq!(error_of(&["--", "x"]), "unrecognized arguments: -- x");
    }
}
