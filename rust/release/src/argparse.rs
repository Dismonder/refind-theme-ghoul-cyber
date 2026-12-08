//! `tools/make_release.py`'s parser (`main`, `:112`) run by Python 3.12.10's `argparse`: the same
//! option table, abbreviations, `--opt=value`, `nargs="*"` and error rules, in the same order as
//! the builder's port in `../app/src/units/builder/argparse.rs` (this is its small sibling).
//! The parser has no positional argument, so every plain word that no option takes is "unrecognized".

use crate::pyrepr::repr;

/// What the original names itself in argparse messages (`os.path.basename(sys.argv[0])`).
pub const PROG: &str = "make_release.py";
pub const USAGE: &str = include_str!("usage.txt");
pub const HELP: &str = include_str!("help.txt");

pub const RESOLUTION_NAMES: [&str; 3] = ["4k", "1440p", "1080p"];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Help,
    Flag,
    /// One word (`--version`, `--out`).
    Text,
    /// `type=int`.
    Int,
    /// `nargs="*"`; the words must be one of the choices when there are any.
    Many(Option<&'static [&'static str]>),
}

struct Action {
    options: &'static [&'static str],
    dest: &'static str,
    kind: Kind,
}

/// In the order `main` adds them: it fixes the order of the "could match" list.
const ACTIONS: &[Action] = &[
    Action {
        options: &["-h", "--help"],
        dest: "help",
        kind: Kind::Help,
    },
    Action {
        options: &["--version"],
        dest: "version",
        kind: Kind::Text,
    },
    Action {
        options: &["--out"],
        dest: "out",
        kind: Kind::Text,
    },
    Action {
        options: &["--themes"],
        dest: "themes",
        kind: Kind::Many(None),
    },
    Action {
        options: &["--resolutions"],
        dest: "resolutions",
        kind: Kind::Many(Some(&RESOLUTION_NAMES)),
    },
    Action {
        options: &["--jobs"],
        dest: "jobs",
        kind: Kind::Int,
    },
    Action {
        options: &["--no-prebuilt"],
        dest: "no_prebuilt",
        kind: Kind::Flag,
    },
];

/// The `Namespace` of the original's `parse_args`; `None` means "the default applies".
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub version: Option<String>,
    pub out: Option<String>,
    pub themes: Option<Vec<String>>,
    pub resolutions: Option<Vec<String>>,
    pub jobs: Option<i64>,
    pub no_prebuilt: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parse {
    Run(Args),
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
    /// A word whose class argparse decides with Unicode tables (a non-ASCII digit after `-`).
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

/// `int(text)` as `type=int` calls it: surrounding white space, one sign, digits with single
/// underscores between them. A value beyond `i64` saturates (the original then fails in
/// `ProcessPoolExecutor` for any such number anyway); digits other than ASCII are not accepted.
fn python_int(text: &str) -> Option<i64> {
    let body = text.trim();
    let (negative, digits) = match body.as_bytes().first()? {
        b'-' => (true, &body[1..]),
        b'+' => (false, &body[1..]),
        _ => (false, body),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
        || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'_')
    {
        return None;
    }
    let clean: String = digits.chars().filter(|c| *c != '_').collect();
    let magnitude: i128 = clean.parse().unwrap_or(i128::MAX);
    let value = if negative { -magnitude } else { magnitude };
    Some(i64::try_from(value).unwrap_or(if negative { i64::MIN } else { i64::MAX }))
}

struct Run<'a> {
    args: &'a [String],
    /// `arg_strings_pattern`: `A` word, `O` option, `-` for `--`.
    pattern: Vec<u8>,
    options: Vec<Option<Vec<Found>>>,
    extras: Vec<String>,
    parsed: Args,
}

impl Run<'_> {
    /// `_match_argument`: how many of the following words the option takes.
    fn match_argument(&self, action: usize, from: usize) -> Result<usize, Stop> {
        match ACTIONS[action].kind {
            Kind::Help | Kind::Flag => Ok(0),
            Kind::Many(_) => Ok(self.pattern[from.min(self.pattern.len())..]
                .iter()
                .take_while(|c| **c == b'A')
                .count()),
            Kind::Text | Kind::Int => {
                if self.pattern.get(from) == Some(&b'A') {
                    Ok(1)
                } else {
                    Err(failure(Some(action), "expected one argument"))
                }
            }
        }
    }

    /// `_get_values` and the action: convert, check the choices, store.
    fn take_action(&mut self, action: usize, values: &[String]) -> Result<(), Stop> {
        let spec = &ACTIONS[action];
        match spec.kind {
            Kind::Help => Err(Stop::Help),
            Kind::Flag => {
                self.parsed.no_prebuilt = true;
                Ok(())
            }
            Kind::Text => {
                let value = values.first().cloned();
                match spec.dest {
                    "version" => self.parsed.version = value,
                    _ => self.parsed.out = value,
                }
                Ok(())
            }
            Kind::Int => {
                let value = values.first().map_or("", String::as_str);
                let Some(number) = python_int(value) else {
                    return Err(failure(
                        Some(action),
                        format!("invalid int value: {}", repr(value)),
                    ));
                };
                self.parsed.jobs = Some(number);
                Ok(())
            }
            Kind::Many(choices) => {
                if let Some(choices) = choices
                    && let Some(bad) = values.iter().find(|v| !choices.contains(&v.as_str()))
                {
                    return Err(failure(
                        Some(action),
                        format!(
                            "invalid choice: {} (choose from {})",
                            repr(bad),
                            choices.join(", ")
                        ),
                    ));
                }
                let list = Some(values.to_vec());
                match spec.dest {
                    "themes" => self.parsed.themes = list,
                    _ => self.parsed.resolutions = list,
                }
                Ok(())
            }
        }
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

fn run(args: &[String]) -> Result<Args, Stop> {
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
        parsed: Args::default(),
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

/// What `parser.error(message)` prints: the usage and `make_release.py: error: <message>`, exit 2.
pub fn usage_error(message: &str) -> Parse {
    Parse::Exit {
        stdout: String::new(),
        stderr: format!("{USAGE}{PROG}: error: {message}\n"),
        code: 2,
    }
}

fn exit_for(stop: Stop, args: &[String]) -> Parse {
    match stop {
        // a word whose class argparse decides with Unicode tables this port lacks: reported as
        // what it most likely is, an unknown option
        Stop::Unsure => usage_error(&format!("unrecognized arguments: {}", args.join(" "))),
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
            usage_error(&message)
        }
    }
}

pub fn parse(args: &[String]) -> Parse {
    match run(args) {
        Ok(parsed) => Parse::Run(parsed),
        Err(stop) => exit_for(stop, args),
    }
}

#[cfg(test)]
mod tests {
    use super::{Args, Parse, parse};

    fn words(args: &[&str]) -> Vec<String> {
        args.iter().map(ToString::to_string).collect()
    }

    fn error_of(args: &[&str]) -> String {
        match parse(&words(args)) {
            Parse::Exit {
                stderr, code: 2, ..
            } => stderr
                .lines()
                .last()
                .unwrap_or_default()
                .trim_start_matches("make_release.py: error: ")
                .to_string(),
            Parse::Exit { code, .. } => format!("exit {code}"),
            Parse::Run(_) => "run".to_string(),
        }
    }

    fn args_of(args: &[&str]) -> Args {
        match parse(&words(args)) {
            Parse::Run(args) => args,
            Parse::Exit { stderr, .. } => panic!("exit: {stderr}"),
        }
    }

    #[test]
    fn defaults_and_values() {
        assert_eq!(args_of(&[]), Args::default());
        let parsed = args_of(&[
            "--version",
            "v2.0.0",
            "--out=release",
            "--themes",
            "a",
            "b",
            "--resolutions",
            "4k",
            "--jobs",
            "3",
            "--no-prebuilt",
        ]);
        assert_eq!(parsed.version.as_deref(), Some("v2.0.0"));
        assert_eq!(parsed.out.as_deref(), Some("release"));
        assert_eq!(parsed.themes, Some(words(&["a", "b"])));
        assert_eq!(parsed.resolutions, Some(words(&["4k"])));
        assert_eq!(parsed.jobs, Some(3));
        assert!(parsed.no_prebuilt);
    }

    #[test]
    fn star_options_take_every_plain_word_and_may_be_empty() {
        let parsed = args_of(&["--themes", "--resolutions", "--no-prebuilt"]);
        assert_eq!(parsed.themes, Some(Vec::new()));
        assert_eq!(parsed.resolutions, Some(Vec::new()));
        // `--themes=a` is one value, the next word is not taken
        assert_eq!(error_of(&["--themes=a", "b"]), "unrecognized arguments: b");
        assert_eq!(args_of(&["--themes", "-5"]).themes, Some(words(&["-5"])));
    }

    #[test]
    fn abbreviations_and_errors_follow_argparse() {
        assert_eq!(args_of(&["--th", "x", "--no"]).themes, Some(words(&["x"])));
        assert_eq!(
            error_of(&["--j", "x"]),
            "argument --jobs: invalid int value: 'x'"
        );
        assert_eq!(
            error_of(&["--out"]),
            "argument --out: expected one argument"
        );
        assert_eq!(
            error_of(&["--out", "--jobs", "2"]),
            "argument --out: expected one argument"
        );
        assert_eq!(
            error_of(&["--resolutions", "4k", "8k"]),
            "argument --resolutions: invalid choice: '8k' (choose from 4k, 1440p, 1080p)"
        );
        assert_eq!(error_of(&["--bogus"]), "unrecognized arguments: --bogus");
        assert_eq!(error_of(&["x", "--jobs", "1"]), "unrecognized arguments: x");
        assert_eq!(
            error_of(&["--no-prebuilt=1"]),
            "argument --no-prebuilt: ignored explicit argument '1'"
        );
        assert_eq!(error_of(&["-hx"]), "exit 0");
        assert_eq!(error_of(&["--help", "--bogus"]), "exit 0");
        assert_eq!(args_of(&["--jobs", " +1_0 "]).jobs, Some(10));
        assert_eq!(args_of(&["--jobs", "-1"]).jobs, Some(-1));
        assert_eq!(
            error_of(&["--jobs", "1__0"]),
            "argument --jobs: invalid int value: '1__0'"
        );
    }
}
